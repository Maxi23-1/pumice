//! What a file says about itself: mods of every loader, plugins, packs and shaders.

use crate::lenient;
use crate::ranges::Dialect;
use pumice_base::content::{ContentKind, Side};
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::io::{Cursor, Read, Seek};
use zip::ZipArchive;

/// Bump when the reader learns something new, so that cached answers are read again.
pub const READER_VERSION: i64 = 2;

const MAX_DEPTH: u8 = 4;
pub(crate) const MAX_NESTED: u64 = 128 * 1024 * 1024;
const MAX_ICON: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Depends,
    Recommends,
    Suggests,
    /// The game refuses to start with both.
    Breaks,
    /// Works badly together; only a warning.
    Conflicts,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModDep {
    pub id: String,
    pub relation: Relation,
    /// Any one of these is enough. Empty means any version.
    #[serde(default)]
    pub ranges: Vec<String>,
    #[serde(default)]
    pub dialect: Dialect,
    #[serde(default)]
    pub side: Side,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct ModMeta {
    pub id: String,
    pub name: String,
    pub version: String,
    /// `fabric`, `quilt`, `forge`, `neoforge`, `paper`, `velocity`...
    pub loader: String,
    pub authors: Vec<String>,
    pub description: String,
    pub license: Option<String>,
    pub homepage: Option<String>,
    pub issues: Option<String>,
    pub sources: Option<String>,
    pub side: Side,
    pub dependencies: Vec<ModDep>,
    /// Other ids this mod answers to.
    pub provides: Vec<String>,
    /// Languages other than Java, for example `kotlin`.
    pub language_adapters: Vec<String>,
    pub mixin_configs: Vec<String>,
    pub icon_path: Option<String>,
}

/// A jar inside the jar.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
pub struct NestedJar {
    /// Path inside its parent, joined with `!/` for deeper levels.
    pub path: String,
    pub mods: Vec<ModMeta>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct PackMeta {
    pub description: String,
    /// First and last pack format it supports.
    pub min_format: u32,
    pub max_format: u32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct ModFile {
    /// Null when the content gives no hint.
    pub kind: Option<ContentKind>,
    /// One entry per mod and loader: a jar for Fabric and NeoForge has two.
    pub mods: Vec<ModMeta>,
    pub nested: Vec<NestedJar>,
    pub pack: Option<PackMeta>,
    pub icon_path: Option<String>,
    /// Things that were wrong with the file but did not stop us.
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub icon: Option<Vec<u8>>,
}

impl ModFile {
    /// Loaders the file has metadata for.
    pub fn loaders(&self) -> Vec<String> {
        let mut v: Vec<String> = self.mods.iter().map(|m| m.loader.clone()).collect();
        v.sort();
        v.dedup();
        v
    }

    /// The mods the given loader would see, best match first; everything when none match, so that
    /// a mod for the wrong loader can still be named.
    pub fn mods_for(&self, loader: Option<&str>) -> Vec<&ModMeta> {
        let wanted = pick_loader(&self.mods, loader);
        self.mods.iter().filter(|m| wanted.is_none_or(|w| m.loader == w)).collect()
    }

    pub fn primary(&self, loader: Option<&str>) -> Option<&ModMeta> {
        self.mods_for(loader).first().copied()
    }

    /// Whether the file has metadata the loader reads. `None` when it has none at all.
    pub fn runs_on(&self, loader: &str) -> Option<bool> {
        if self.mods.is_empty() {
            return None;
        }
        Some(self.mods.iter().any(|m| accepts(loader).contains(&m.loader.as_str())))
    }
}

/// Metadata styles a loader understands, in its own order of preference.
pub fn accepts(loader: &str) -> &'static [&'static str] {
    match loader {
        "fabric" => &["fabric"],
        "quilt" => &["quilt", "fabric"],
        "forge" => &["forge"],
        // NeoForge for 1.20.1 still reads mods.toml.
        "neoforge" => &["neoforge", "forge"],
        _ => &[],
    }
}

/// Which of the loaders present applies.
pub fn pick_loader<'a>(mods: &'a [ModMeta], loader: Option<&str>) -> Option<&'a str> {
    let loader = loader?;
    accepts(loader).iter().find_map(|a| mods.iter().find(|m| m.loader == *a)).map(|m| m.loader.as_str())
}

/// Read the metadata of a jar, zip or folder. Fails only when the file cannot be opened; anything
/// odd inside ends up in `warnings`.
pub fn inspect(path: &Path) -> Result<ModFile> {
    if path.is_dir() {
        return inspect_dir(path);
    }
    let mut zip = zipx::open(path)?;
    let mut out = read(&mut zip, 0)?;
    // Newer Fabric mods and most packs have an icon; read it now, while the archive is open.
    if let Some(p) = &out.icon_path {
        out.icon = zipx::read_entry(&mut zip, p).ok().flatten().filter(|b| b.len() <= MAX_ICON);
    }
    Ok(out)
}

/// Only the picture, for a file inspected before.
pub fn read_icon(path: &Path, icon_path: &str) -> Result<Option<Vec<u8>>> {
    if path.is_dir() {
        let p = fsx::safe_join(path, icon_path)?;
        return Ok(p.is_file().then(|| std::fs::read(p)).transpose()?.filter(|b| b.len() <= MAX_ICON));
    }
    Ok(zipx::read_entry(&mut zipx::open(path)?, icon_path)?.filter(|b| b.len() <= MAX_ICON))
}

fn inspect_dir(dir: &Path) -> Result<ModFile> {
    let mut out = ModFile::default();
    if dir.join("level.dat").is_file() {
        out.kind = Some(ContentKind::World);
        return Ok(out);
    }
    if dir.join("shaders").is_dir() {
        out.kind = Some(ContentKind::Shaderpack);
        return Ok(out);
    }
    if let Ok(b) = std::fs::read(dir.join("pack.mcmeta")) {
        out.pack = pack_meta(&b, &mut out.warnings);
        let data_only = dir.join("data").is_dir() && !dir.join("assets").is_dir();
        out.kind = Some(if data_only { ContentKind::Datapack } else { ContentKind::Resourcepack });
        if dir.join("pack.png").is_file() {
            out.icon_path = Some("pack.png".into());
            out.icon = read_icon(dir, "pack.png")?;
        }
    }
    Ok(out)
}

/// What the names inside an archive reveal.
#[derive(Default)]
struct Shape {
    assets: bool,
    data: bool,
    shaders: bool,
    classes: bool,
    level: bool,
    launcher_pack: bool,
    optifine: bool,
}

fn shape<R: Read + Seek>(zip: &ZipArchive<R>) -> Shape {
    let mut s = Shape::default();
    for raw in zip.file_names_raw() {
        s.assets |= raw.starts_with(b"assets/");
        s.data |= raw.starts_with(b"data/");
        s.classes |= raw.ends_with(b".class");
        s.optifine |= raw.starts_with(b"optifine/") || raw.starts_with(b"net/optifine/") || raw.starts_with(b"notch/net/optifine/");
        // Many zips wrap everything in one folder.
        let first = raw.iter().position(|b| *b == b'/').map(|i| &raw[i + 1..]).unwrap_or_default();
        for name in [raw, first] {
            s.shaders |= name.starts_with(b"shaders/");
            s.level |= name == b"level.dat";
            s.launcher_pack |= name == b"mmc-pack.json" || name == b"instance.cfg";
        }
    }
    s
}

/// The jar itself without the ones inside it, and where those are.
pub(crate) fn describe<R: Read + Seek>(zip: &mut ZipArchive<R>) -> (ModFile, Vec<String>) {
    let mut out = ModFile::default();
    let mut jars: Vec<String> = Vec::new();

    let manifest = entry(zip, "META-INF/MANIFEST.MF", &mut out.warnings).map(|b| manifest(&b)).unwrap_or_default();
    let man = |k: &str| manifest.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str());

    if let Some(v) = doc(zip, "quilt.mod.json", &mut out.warnings) {
        quilt(&v, &mut out, &mut jars);
    }
    if let Some(v) = doc(zip, "fabric.mod.json", &mut out.warnings) {
        // A few jars hold several mods as a list.
        for v in v.as_array().map(Vec::as_slice).unwrap_or(std::slice::from_ref(&v)) {
            fabric(v, &mut out, &mut jars);
        }
    }
    for (file, loader) in [("META-INF/neoforge.mods.toml", "neoforge"), ("META-INF/mods.toml", "forge")] {
        if let Some(b) = entry(zip, file, &mut out.warnings) {
            forge_toml(&b, file, loader, man("Implementation-Version"), &mut out);
        }
    }
    if !out.mods.iter().any(|m| m.loader == "forge")
        && let Some(v) = doc(zip, "mcmod.info", &mut out.warnings)
    {
        mcmod(&v, &mut out);
    }
    // Forge names its mixin configs in the manifest, and so do NeoForge mods from before 2023.
    if let Some(list) = man("MixinConfigs") {
        for m in out.mods.iter_mut().filter(|m| m.loader == "forge" || m.loader == "neoforge") {
            for c in list.split(',').map(str::trim).filter(|c| !c.is_empty()) {
                push_new(&mut m.mixin_configs, c);
            }
        }
    }
    if let Some(v) = doc(zip, "META-INF/jarjar/metadata.json", &mut out.warnings) {
        jars.extend(list(&v["jars"]).iter().filter_map(|j| str_of(&j["path"])));
    }
    // Sinytra Connector for 1.20.1 brings its mod in its own way.
    jars.extend(man("Embedded-Dependencies-Mod").map(str::to_string));
    for (file, loader) in [("paper-plugin.yml", "paper"), ("plugin.yml", "bukkit"), ("bungee.yml", "bungeecord")] {
        if loader == "bukkit" && out.mods.iter().any(|m| m.loader == "paper") {
            continue;
        }
        if let Some(b) = entry(zip, file, &mut out.warnings) {
            plugin(&lenient::yaml(&b), loader, &mut out);
        }
    }
    if let Some(v) = doc(zip, "velocity-plugin.json", &mut out.warnings) {
        velocity(&v, &mut out);
    }

    let shape = shape(zip);
    if let Some(b) = entry(zip, "pack.mcmeta", &mut out.warnings) {
        out.pack = pack_meta(&b, &mut out.warnings);
    }
    if out.mods.is_empty() && shape.optifine {
        let version = entry(zip, "changelog.txt", &mut out.warnings)
            .and_then(|b| {
                String::from_utf8_lossy(&b[..b.len().min(200)]).lines().next().map(|l| l.replace("OptiFine", "").trim().to_string())
            })
            .unwrap_or_default();
        out.mods.push(ModMeta {
            id: "optifine".into(),
            name: "OptiFine".into(),
            version,
            loader: "forge".into(),
            authors: vec!["sp614x".into()],
            side: Side::Client,
            ..Default::default()
        });
    }

    let is_plugin = |m: &ModMeta| matches!(m.loader.as_str(), "paper" | "bukkit" | "bungeecord" | "velocity");
    out.kind = if out.mods.iter().any(|m| !is_plugin(m)) {
        Some(ContentKind::Mod)
    } else if !out.mods.is_empty() {
        Some(ContentKind::Plugin)
    } else if zip.index_for_name("modrinth.index.json").is_some() || shape.launcher_pack || is_curse_pack(zip) {
        Some(ContentKind::Modpack)
    } else if shape.level {
        Some(ContentKind::World)
    } else if shape.shaders && !shape.classes {
        // Before packs: some shaders ship a pack.mcmeta too.
        Some(ContentKind::Shaderpack)
    } else if out.pack.is_some() && !shape.classes {
        Some(if shape.data && !shape.assets { ContentKind::Datapack } else { ContentKind::Resourcepack })
    } else if shape.classes {
        Some(ContentKind::Mod)
    } else {
        None
    };

    let candidates = out.mods.iter().filter_map(|m| m.icon_path.clone()).chain(["pack.png".into(), "logo.png".into()]);
    out.icon_path =
        candidates.map(|p| p.trim_start_matches("./").trim_start_matches('/').to_string()).find(|p| zip.index_for_name(p).is_some());
    jars.sort();
    jars.dedup();
    (out, jars)
}

fn read<R: Read + Seek>(zip: &mut ZipArchive<R>, depth: u8) -> Result<ModFile> {
    let (mut out, jars) = describe(zip);
    if depth < MAX_DEPTH {
        for path in jars {
            let small = zip.by_name(&path).is_ok_and(|e| e.size() <= MAX_NESTED);
            let inner = small
                .then(|| zipx::read_entry(zip, &path).ok().flatten())
                .flatten()
                .and_then(|b| ZipArchive::new(Cursor::new(b)).ok())
                .and_then(|mut z| read(&mut z, depth + 1).ok());
            match inner {
                Some(f) => {
                    out.nested.push(NestedJar { path: path.clone(), mods: f.mods });
                    out.nested.extend(f.nested.into_iter().map(|n| NestedJar { path: format!("{path}!/{}", n.path), ..n }));
                }
                // i18n-texts
                None => out.warnings.push(format!("The bundled file {path} is missing or damaged")),
            }
        }
    }
    Ok(out)
}

fn entry<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str, warnings: &mut Vec<String>) -> Option<Vec<u8>> {
    zipx::read_entry(zip, name).unwrap_or_else(|e| {
        warnings.push(format!("{name}: {e}"));
        None
    })
}

fn doc<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str, warnings: &mut Vec<String>) -> Option<Value> {
    let bytes = entry(zip, name, warnings)?;
    lenient::json(&bytes).map_err(|e| warnings.push(format!("{name}: {e}"))).ok()
}

fn is_curse_pack<R: Read + Seek>(zip: &mut ZipArchive<R>) -> bool {
    doc(zip, "manifest.json", &mut vec![]).is_some_and(|v| v["manifestType"] == "minecraftModpack")
}

/// Main section of a jar manifest. Long lines continue with a leading space.
pub(crate) fn manifest(bytes: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(bytes);
    let mut out: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if line.is_empty() {
            break;
        }
        if let Some(more) = line.strip_prefix(' ') {
            if let Some(last) = out.last_mut() {
                last.1.push_str(more);
            }
        } else if let Some((k, v)) = line.split_once(':') {
            out.push((k.trim().to_string(), v.trim_start().to_string()));
        }
    }
    out
}

fn str_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// A single value or a list of them.
fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().filter_map(str_of).collect(),
        other => str_of(other).into_iter().collect(),
    }
}

fn push_new(v: &mut Vec<String>, s: &str) {
    if !v.iter().any(|x| x == s) {
        v.push(s.to_string());
    }
}

fn side_of(v: &Value) -> Side {
    match v.as_str().unwrap_or("").to_ascii_lowercase().as_str() {
        "client" => Side::Client,
        "server" | "dedicated_server" => Side::Server,
        _ => Side::Both,
    }
}

/// `"icon.png"` or `{"32": "small.png", "256": "big.png"}`.
fn icon_of(v: &Value) -> Option<String> {
    match v {
        Value::Object(m) => m.iter().max_by_key(|(k, _)| k.parse::<u32>().unwrap_or(0)).and_then(|(_, v)| str_of(v)),
        v => str_of(v),
    }
}

/// Mixin configs appear as names or as `{"config": name, "environment": ...}`.
fn mixins_of(v: &Value) -> Vec<String> {
    match v {
        Value::Array(a) => a.iter().filter_map(|x| str_of(x).or_else(|| str_of(&x["config"]))).collect(),
        // Schema 0: {"client": "a.json", "common": "b.json"}
        Value::Object(m) => m.values().flat_map(strings).collect(),
        v => strings(v),
    }
}

fn fabric(v: &Value, out: &mut ModFile, jars: &mut Vec<String>) {
    let Some(id) = str_of(&v["id"]) else {
        out.warnings.push("fabric.mod.json has no id".into());
        return;
    };
    let mut dependencies = Vec::new();
    for (key, relation) in [
        ("depends", Relation::Depends),
        ("requires", Relation::Depends),
        ("recommends", Relation::Recommends),
        ("suggests", Relation::Suggests),
        ("breaks", Relation::Breaks),
        ("conflicts", Relation::Conflicts),
    ] {
        for (id, range) in v[key].as_object().into_iter().flatten() {
            dependencies.push(ModDep {
                id: id.clone(),
                relation,
                ranges: strings(range),
                dialect: Dialect::Fabric,
                side: Side::Both,
                reason: None,
            });
        }
    }
    let mut adapters: Vec<String> = v["languageAdapters"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    for e in v["entrypoints"].as_object().into_iter().flatten().flat_map(|(_, l)| list(l)) {
        if let Some(a) = str_of(&e["adapter"]) {
            push_new(&mut adapters, &a);
        }
    }
    let license = strings(&v["license"]);
    jars.extend(list(&v["jars"]).iter().filter_map(|j| str_of(&j["file"])));
    out.mods.push(ModMeta {
        name: str_of(&v["name"]).unwrap_or_else(|| id.clone()),
        version: str_of(&v["version"]).unwrap_or_default(),
        loader: "fabric".into(),
        authors: list(&v["authors"]).iter().filter_map(|a| str_of(a).or_else(|| str_of(&a["name"]))).collect(),
        description: str_of(&v["description"]).unwrap_or_default(),
        license: (!license.is_empty()).then(|| license.join(", ")),
        homepage: str_of(&v["contact"]["homepage"]),
        issues: str_of(&v["contact"]["issues"]),
        sources: str_of(&v["contact"]["sources"]),
        side: side_of(&v["environment"]),
        dependencies,
        provides: strings(&v["provides"]),
        language_adapters: adapters,
        mixin_configs: mixins_of(&v["mixins"]),
        icon_path: icon_of(&v["icon"]),
        id,
    });
}

fn quilt(v: &Value, out: &mut ModFile, jars: &mut Vec<String>) {
    let q = &v["quilt_loader"];
    let meta = &q["metadata"];
    let Some(id) = str_of(&q["id"]) else {
        out.warnings.push("quilt.mod.json has no id".into());
        return;
    };
    let mut dependencies = Vec::new();
    for (key, hard) in [("depends", Relation::Depends), ("breaks", Relation::Breaks)] {
        for d in list(&q[key]) {
            // A nested list means "any of these"; the first one is the one its author prefers.
            let d = d.as_array().and_then(|a| a.first()).unwrap_or(d);
            let Some(id) = str_of(d).or_else(|| str_of(&d["id"])) else { continue };
            let optional = d["optional"] == true;
            dependencies.push(ModDep {
                // `group:id`
                id: id.rsplit(':').next().unwrap_or(&id).to_string(),
                relation: if optional && hard == Relation::Depends { Relation::Suggests } else { hard },
                ranges: quilt_ranges(&d["versions"]),
                dialect: Dialect::Quilt,
                side: side_of(&d["environment"]),
                reason: str_of(&d["reason"]),
            });
        }
    }
    let license = match &meta["license"] {
        Value::Array(a) => a.iter().filter_map(|l| str_of(l).or_else(|| str_of(&l["id"]))).collect(),
        l => str_of(l).or_else(|| str_of(&l["id"])).into_iter().collect::<Vec<_>>(),
    };
    jars.extend(strings(&q["jars"]));
    out.mods.push(ModMeta {
        name: str_of(&meta["name"]).unwrap_or_else(|| id.clone()),
        version: str_of(&q["version"]).unwrap_or_default(),
        loader: "quilt".into(),
        authors: meta["contributors"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default(),
        description: str_of(&meta["description"]).unwrap_or_default(),
        license: (!license.is_empty()).then(|| license.join(", ")),
        homepage: str_of(&meta["contact"]["homepage"]),
        issues: str_of(&meta["contact"]["issues"]),
        sources: str_of(&meta["contact"]["sources"]),
        side: side_of(&v["minecraft"]["environment"]),
        dependencies,
        provides: list(&q["provides"]).iter().filter_map(|p| str_of(p).or_else(|| str_of(&p["id"]))).collect(),
        language_adapters: vec![],
        mixin_configs: mixins_of(&v["mixin"]),
        icon_path: icon_of(&meta["icon"]),
        id,
    });
}

/// `"1.x"`, a list (any), `{"any": [...]}` or `{"all": [...]}`.
fn quilt_ranges(v: &Value) -> Vec<String> {
    match v {
        Value::Object(m) => {
            if let Some(all) = m.get("all") {
                vec![quilt_ranges(all).join(" ")]
            } else {
                m.get("any").map(quilt_ranges).unwrap_or_default()
            }
        }
        Value::Array(a) => a.iter().flat_map(quilt_ranges).collect(),
        v => strings(v),
    }
}

fn forge_toml(bytes: &[u8], file: &str, loader: &str, jar_version: Option<&str>, out: &mut ModFile) {
    let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).into_owned();
    let v: Value = match toml::from_str::<Value>(&text) {
        Ok(v) => v,
        Err(e) => {
            out.warnings.push(format!("{file}: {}", e.message()));
            broken_toml(&text)
        }
    };
    let language = str_of(&v["modLoader"]).filter(|l| l != "javafml" && l != "lowcodefml");
    let configs = mixins_of(&v["mixins"]);
    for m in list(&v["mods"]) {
        let Some(id) = str_of(&m["modId"]) else { continue };
        let mut version = str_of(&m["version"]).unwrap_or_default();
        if version.contains("${") {
            version = jar_version.unwrap_or_default().to_string();
        }
        // Dependency tables are keyed by mod id; some files use one list for all.
        let deps = match &v["dependencies"] {
            Value::Object(o) => o.get(&id).map(list).unwrap_or_default(),
            other => list(other),
        };
        let dependencies = deps
            .iter()
            .filter_map(|d| {
                let relation = match d["type"].as_str().map(str::to_ascii_lowercase).as_deref() {
                    Some("optional") => Relation::Suggests,
                    Some("incompatible") => Relation::Breaks,
                    Some("discouraged") => Relation::Conflicts,
                    Some(_) => Relation::Depends,
                    None if d["mandatory"] == false => Relation::Suggests,
                    None => Relation::Depends,
                };
                Some(ModDep {
                    id: str_of(&d["modId"])?,
                    relation,
                    ranges: str_of(&d["versionRange"]).into_iter().collect(),
                    dialect: Dialect::Maven,
                    side: side_of(&d["side"]),
                    reason: str_of(&d["reason"]),
                })
            })
            .collect();
        // `displayTest` is only about the red cross in the server list, and says nothing about the client.
        let client_only = m["clientSideOnly"] == true || v["clientSideOnly"] == true;
        out.mods.push(ModMeta {
            name: str_of(&m["displayName"]).unwrap_or_else(|| id.clone()),
            version,
            loader: loader.into(),
            authors: match &m["authors"] {
                Value::String(s) => s.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect(),
                a => strings(a),
            },
            description: str_of(&m["description"]).unwrap_or_default(),
            license: str_of(&v["license"]),
            homepage: str_of(&m["displayURL"]),
            issues: str_of(&v["issueTrackerURL"]),
            sources: None,
            side: if client_only { Side::Client } else { Side::Both },
            dependencies,
            provides: strings(&m["provides"]),
            language_adapters: language.iter().cloned().collect(),
            mixin_configs: configs.clone(),
            icon_path: str_of(&m["logoFile"]).or_else(|| str_of(&v["logoFile"])),
            id,
        });
    }
}

/// The ids and versions of a file the TOML parser refuses.
fn broken_toml(text: &str) -> Value {
    let mut mods: Vec<Value> = Vec::new();
    let mut in_mods = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_mods = line.starts_with("[[mods]]");
            if in_mods {
                mods.push(json!({}));
            }
        } else if let (true, Some((k, v)), Some(m)) = (in_mods, line.split_once('='), mods.last_mut()) {
            let v = v.split('#').next().unwrap_or(v).trim().trim_matches(['"', '\'']);
            m[k.trim()] = json!(v);
        }
    }
    json!({ "mods": mods })
}

fn mcmod(v: &Value, out: &mut ModFile) {
    let mods = v.as_array().map(Vec::as_slice).unwrap_or_else(|| list(&v["modList"]));
    for m in mods {
        let Some(id) = str_of(&m["modid"]) else { continue };
        let mut dependencies = Vec::new();
        for (key, relation) in [("requiredMods", Relation::Depends), ("dependencies", Relation::Suggests)] {
            for d in strings(&m[key]) {
                // `jei@[4.0,)`
                let (id, range) = d.split_once('@').unwrap_or((&d, ""));
                dependencies.push(ModDep {
                    id: id.to_string(),
                    relation,
                    ranges: (!range.is_empty()).then(|| range.to_string()).into_iter().collect(),
                    dialect: Dialect::Maven,
                    side: Side::Both,
                    reason: None,
                });
            }
        }
        let authors = if m["authorList"].is_null() { &m["authors"] } else { &m["authorList"] };
        out.mods.push(ModMeta {
            name: str_of(&m["name"]).unwrap_or_else(|| id.clone()),
            version: str_of(&m["version"]).filter(|v| !v.contains("${")).unwrap_or_default(),
            loader: "forge".into(),
            authors: strings(authors),
            description: str_of(&m["description"]).unwrap_or_default(),
            homepage: str_of(&m["url"]),
            dependencies,
            icon_path: str_of(&m["logoFile"]),
            id,
            ..Default::default()
        });
    }
}

fn plugin(v: &Value, loader: &str, out: &mut ModFile) {
    let Some(name) = str_of(&v["name"]) else { return };
    let dep = |id: &str, relation| ModDep {
        id: id.to_string(),
        relation,
        ranges: vec![],
        dialect: Dialect::Fabric,
        side: Side::Both,
        reason: None,
    };
    let mut dependencies = Vec::new();
    for key in ["depend", "depends"] {
        dependencies.extend(strings(&v[key]).iter().map(|d| dep(d, Relation::Depends)));
    }
    for key in ["softdepend", "softDepends"] {
        dependencies.extend(strings(&v[key]).iter().map(|d| dep(d, Relation::Suggests)));
    }
    for (id, d) in v["dependencies"]["server"].as_object().into_iter().flatten() {
        // Paper treats a dependency as required unless it says otherwise.
        dependencies.push(dep(id, if d["required"] == false { Relation::Suggests } else { Relation::Depends }));
    }
    let mut authors = strings(&v["author"]);
    for a in strings(&v["authors"]) {
        push_new(&mut authors, &a);
    }
    out.mods.push(ModMeta {
        id: name.clone(),
        name,
        version: str_of(&v["version"]).unwrap_or_default(),
        loader: loader.into(),
        authors,
        description: str_of(&v["description"]).unwrap_or_default(),
        homepage: str_of(&v["website"]),
        side: Side::Server,
        dependencies,
        provides: strings(&v["provides"]),
        ..Default::default()
    });
}

fn velocity(v: &Value, out: &mut ModFile) {
    let Some(id) = str_of(&v["id"]) else { return };
    out.mods.push(ModMeta {
        name: str_of(&v["name"]).unwrap_or_else(|| id.clone()),
        version: str_of(&v["version"]).unwrap_or_default(),
        loader: "velocity".into(),
        authors: strings(&v["authors"]),
        description: str_of(&v["description"]).unwrap_or_default(),
        homepage: str_of(&v["url"]),
        side: Side::Server,
        dependencies: list(&v["dependencies"])
            .iter()
            .filter_map(|d| {
                Some(ModDep {
                    id: str_of(&d["id"])?,
                    relation: if d["optional"] == true { Relation::Suggests } else { Relation::Depends },
                    ranges: vec![],
                    dialect: Dialect::Fabric,
                    side: Side::Both,
                    reason: None,
                })
            })
            .collect(),
        id,
        ..Default::default()
    });
}

fn pack_meta(bytes: &[u8], warnings: &mut Vec<String>) -> Option<PackMeta> {
    let v = lenient::json(bytes).map_err(|e| warnings.push(format!("pack.mcmeta: {e}"))).ok()?;
    let p = v.get("pack")?;
    // Formats are `15`, `[15, 18]`, `{"min_inclusive": 15, "max_inclusive": 18}`, and since 1.21.9
    // `min_format: [88, 0]`, where the second number is a minor version.
    let major = |v: &Value| v.as_u64().or_else(|| v.get(0)?.as_u64()).map(|n| n as u32);
    let single = major(&p["pack_format"]);
    let sup = &p["supported_formats"];
    let min = major(&p["min_format"]).or_else(|| major(&sup["min_inclusive"])).or_else(|| major(sup)).or(single);
    let max = major(&p["max_format"])
        .or_else(|| major(&sup["max_inclusive"]))
        .or_else(|| sup.get(1).and_then(major))
        .or_else(|| major(sup))
        .or(single);
    Some(PackMeta {
        description: strip_codes(&plain(&p["description"])),
        min_format: min.unwrap_or(0),
        max_format: max.or(min).unwrap_or(0),
    })
}

/// Flatten a Minecraft text component.
fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(plain).collect(),
        Value::Object(o) => {
            let own = ["text", "fallback", "translate"].iter().find_map(|k| o.get(*k)?.as_str()).unwrap_or("");
            own.to_string() + &o.get("extra").map(plain).unwrap_or_default()
        }
        _ => String::new(),
    }
}

/// Remove `§x` colour codes.
fn strip_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '§' {
            it.next();
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Build an archive from `(name, bytes)` pairs.
    pub fn jar(path: &Path, files: &[(&str, &[u8])]) {
        let mut w = zipx::Writer::create(path).unwrap();
        for (n, b) in files {
            w.add_bytes(n, b).unwrap();
        }
        w.finish().unwrap();
    }

    fn make(files: &[(&str, &[u8])]) -> ModFile {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.jar");
        jar(&p, files);
        inspect(&p).unwrap()
    }

    #[test]
    fn fabric_with_nested_and_broken_json() {
        let dir = tempfile::tempdir().unwrap();
        let inner = dir.path().join("i.jar");
        jar(&inner, &[("fabric.mod.json", br#"{"schemaVersion":1,"id":"lib","version":"2.0"}"#)]);
        let mid = dir.path().join("m.jar");
        jar(
            &mid,
            &[
                ("fabric.mod.json", br#"{"id":"mid","version":"1","jars":[{"file":"j/i.jar"}]}"#),
                ("j/i.jar", &std::fs::read(&inner).unwrap()),
            ],
        );
        let f = make(&[
            (
                "fabric.mod.json",
                b"{\"schemaVersion\":1,\"id\":\"sodium\",\"version\":\"0.5.8\",\"name\":\"Sodium\",\"description\":\"two\nlines\",
                \"authors\":[\"A\",{\"name\":\"B\"}],\"license\":\"LGPL-3.0\",\"environment\":\"client\",\"icon\":{\"16\":\"a.png\",\"128\":\"b.png\"},
                \"depends\":{\"minecraft\":[\"1.20.1\",\"1.20.2\"],\"fabricloader\":\">=0.12\"},\"breaks\":{\"optifabric\":\"*\"},
                \"provides\":[\"indium\"],\"mixins\":[\"s.mixins.json\",{\"config\":\"c.json\",\"environment\":\"client\"}],
                \"entrypoints\":{\"main\":[{\"adapter\":\"kotlin\",\"value\":\"X\"}]},\"jars\":[{\"file\":\"META-INF/jars/m.jar\"},{\"file\":\"gone.jar\"}],}",
            ),
            ("b.png", b"PNG"),
            ("META-INF/jars/m.jar", &std::fs::read(&mid).unwrap()),
        ]);
        assert_eq!(f.kind, Some(ContentKind::Mod));
        let m = &f.mods[0];
        assert_eq!((m.id.as_str(), m.version.as_str(), m.side), ("sodium", "0.5.8", Side::Client));
        assert_eq!(m.description, "two\nlines");
        assert_eq!(m.authors, ["A", "B"]);
        assert_eq!(m.mixin_configs, ["s.mixins.json", "c.json"]);
        assert_eq!(m.language_adapters, ["kotlin"]);
        assert_eq!(m.dependencies.len(), 3);
        assert_eq!(m.dependencies[0].ranges, ["1.20.1", "1.20.2"]);
        assert_eq!(f.icon.as_deref(), Some(&b"PNG"[..]));
        let paths: Vec<_> = f.nested.iter().map(|n| (n.path.as_str(), n.mods[0].id.as_str())).collect();
        assert_eq!(paths, [("META-INF/jars/m.jar", "mid"), ("META-INF/jars/m.jar!/j/i.jar", "lib")]);
        assert_eq!(f.warnings.len(), 1, "{:?}", f.warnings);
    }

    #[test]
    fn quilt_metadata() {
        let f = make(&[(
            "quilt.mod.json",
            br#"{"schema_version":1,"quilt_loader":{"group":"g","id":"qm","version":"1.2","provides":["old",{"id":"older"}],
            "metadata":{"name":"Q","contributors":{"Ann":"Owner"},"license":{"id":"MIT"},"icon":"i.png"},
            "depends":["quilt_base",{"id":"org:minecraft","versions":{"all":[">=1.20","<1.21"]}},[{"id":"a"},{"id":"b"}],{"id":"opt","optional":true}],
            "breaks":[{"id":"bad","versions":["1.0","2.0"],"reason":"crash"}]},"mixin":"q.mixins.json","minecraft":{"environment":"*"}}"#,
        )]);
        let m = &f.mods[0];
        assert_eq!(m.loader, "quilt");
        assert_eq!(m.provides, ["old", "older"]);
        assert_eq!(m.license.as_deref(), Some("MIT"));
        let d: Vec<_> = m.dependencies.iter().map(|d| (d.id.as_str(), d.relation, d.ranges.join("|"))).collect();
        assert_eq!(d[1], ("minecraft", Relation::Depends, ">=1.20 <1.21".into()));
        assert_eq!(d[2].0, "a");
        assert_eq!(d[3].1, Relation::Suggests);
        assert_eq!(d[4], ("bad", Relation::Breaks, "1.0|2.0".into()));
        assert_eq!(m.mixin_configs, ["q.mixins.json"]);
    }

    #[test]
    fn forge_neoforge_and_multi_mod() {
        let toml = br#"
modLoader="javafml"
loaderVersion="[47,)"
license="MIT"
[[mixins]]
config="n.mixins.json"
[[mods]]
modId="one"
version="${file.jarVersion}"
displayName="One"
authors="X, Y"
logoFile="logo.png"
[[mods]]
modId="two"
version="2"
[[dependencies.one]]
modId="minecraft"
mandatory=true
versionRange="[1.20,1.21)"
[[dependencies.one]]
modId="jei"
type="optional"
[[dependencies.one]]
modId="optifine"
type="incompatible"
reason="no"
"#;
        let f = make(&[
            (
                "META-INF/MANIFEST.MF",
                b"Manifest-Version: 1.0\r\nImplementation-Version: 3.\r\n 1\r\nMixinConfigs: a.json,n.mixins.json\r\n\r\n",
            ),
            ("META-INF/neoforge.mods.toml", toml),
            ("META-INF/mods.toml", b"[[mods]]\nmodId=\"one\" garbage\nversion=\"9\"\n"),
            ("logo.png", b"P"),
        ]);
        assert_eq!(f.loaders(), ["forge", "neoforge"]);
        let n = f.mods_for(Some("neoforge"));
        assert_eq!(n.len(), 2);
        assert_eq!((n[0].version.as_str(), n[1].version.as_str()), ("3.1", "2"));
        assert_eq!(n[0].authors, ["X", "Y"]);
        assert_eq!(n[0].mixin_configs, ["n.mixins.json", "a.json"]);
        assert_eq!(n[0].dependencies[2].relation, Relation::Breaks);
        assert_eq!(f.mods_for(Some("forge"))[0].version, "9", "a broken file still gives ids");
        assert_eq!(f.runs_on("fabric"), Some(false));
        assert_eq!(f.warnings.len(), 1);
        assert!(f.icon.is_some());
    }

    #[test]
    fn old_forge_plugins_and_packs() {
        let f = make(&[(
            "mcmod.info",
            b"[{\"modid\":\"jei\",\"name\":\"JEI\",\"version\":\"4.16\",\"authorList\":[\"mezz\"],\"requiredMods\":[\"forge@[14,)\"],}]",
        )]);
        assert_eq!(f.mods[0].dependencies[0].ranges, ["[14,)"]);
        let f = make(&[("mcmod.info", br#"{"modListVersion":2,"modList":[{"modid":"x"}]}"#)]);
        assert_eq!(f.mods[0].id, "x");

        let f = make(&[("plugin.yml", b"name: Ess\nversion: 1.0\ndepend: [Vault]\nsoftdepend:\n  - WG\nauthor: Me\n")]);
        assert_eq!(f.kind, Some(ContentKind::Plugin));
        assert_eq!(f.mods[0].dependencies.len(), 2);
        assert_eq!(f.mods[0].version, "1.0");

        let f = make(&[
            ("pack.mcmeta", br#"{"pack":{"pack_format":15,"supported_formats":{"min_inclusive":15,"max_inclusive":18},"description":[{"text":"\u00a7aHi "},"there"]}}"#),
            ("assets/x/y.json", b"{}"),
            ("pack.png", b"P"),
        ]);
        assert_eq!(f.kind, Some(ContentKind::Resourcepack));
        assert_eq!(f.pack, Some(PackMeta { description: "Hi there".into(), min_format: 15, max_format: 18 }));
        let f = make(&[("pack.mcmeta", br#"{"pack":{"min_format":[88,0],"max_format":90,"description":"d"}}"#), ("data/x/y.json", b"{}")]);
        assert_eq!(f.kind, Some(ContentKind::Datapack));
        assert_eq!(f.pack.unwrap().min_format, 88);
        assert_eq!(make(&[("Pack-1/shaders/final.fsh", b"")]).kind, Some(ContentKind::Shaderpack));
        assert_eq!(make(&[("My World/level.dat", b"")]).kind, Some(ContentKind::World));
        assert_eq!(make(&[("modrinth.index.json", b"{}")]).kind, Some(ContentKind::Modpack));
        assert_eq!(make(&[("manifest.json", br#"{"manifestType":"minecraftModpack"}"#)]).kind, Some(ContentKind::Modpack));
        assert_eq!(make(&[("readme.txt", b"")]).kind, None);
        assert_eq!(make(&[("net/optifine/Config.class", b"")]).mods[0].id, "optifine");
    }

    #[test]
    fn folders_and_garbage() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("sh/shaders")).unwrap();
        assert_eq!(inspect(&dir.path().join("sh")).unwrap().kind, Some(ContentKind::Shaderpack));
        std::fs::write(dir.path().join("x.jar"), b"not a zip").unwrap();
        assert!(inspect(&dir.path().join("x.jar")).is_err());
        assert!(inspect(&dir.path().join("none.jar")).is_err());
    }
}
