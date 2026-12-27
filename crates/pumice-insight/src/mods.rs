//! What each jar in `mods/` is: ids, dependencies, mixin configs and Java packages. Used to name
//! the mod behind a stack frame and to keep libraries enabled while bisecting.

use crate::crash::report::is_platform;
use pumice_base::content::{ContentLock, DISABLED};
use pumice_base::prelude::*;
use pumice_base::rusqlite::OptionalExtension;
use pumice_base::zipx;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Cursor, Read, Seek};
use zip::ZipArchive;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModDep {
    pub id: String,
    pub range: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModInfo {
    /// `mods/foo.jar`, never with the `.disabled` suffix.
    pub path: String,
    pub enabled: bool,
    pub id: String,
    pub name: String,
    pub version: String,
    /// Every id this file answers to: its own, `provides`, and jars packed inside.
    pub ids: Vec<String>,
    /// Ids that must be present, platform ids excluded.
    pub depends: Vec<ModDep>,
    pub packages: Vec<String>,
    pub mixins: Vec<String>,
    pub loaders: Vec<String>,
    /// The file is not a readable archive.
    pub broken: bool,
}

impl ModInfo {
    pub fn file(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

#[derive(Debug, Clone, Default)]
pub struct ModIndex {
    pub mods: Vec<ModInfo>,
}

impl ModIndex {
    /// Read `mods/` of an instance.
    pub fn load(ctx: &App, instance: &str) -> Result<Self> {
        let lock = ContentLock::load(ctx, instance).unwrap_or_default();
        Self::load_dir(ctx, &ctx.paths.game_dir(instance), &["mods"], &lock)
    }

    /// Read some folders of an instance or a server. Jars already seen come from the cache, so this
    /// costs one directory listing plus one query on later calls.
    pub fn load_dir(ctx: &App, root: &Path, folders: &[&str], lock: &ContentLock) -> Result<Self> {
        crate::store::ensure(ctx)?;
        let mut mods = Vec::new();
        let found = folders.iter().flat_map(|f| std::fs::read_dir(root.join(f)).into_iter().flatten().flatten().map(move |e| (f, e)));
        for (folder, e) in found {
            let file = e.file_name().to_string_lossy().into_owned();
            let (clean, enabled) = match file.strip_suffix(DISABLED) {
                Some(c) => (c.to_string(), false),
                None => (file, true),
            };
            if !clean.to_ascii_lowercase().ends_with(".jar") {
                continue;
            }
            let Ok(meta) = e.metadata() else { continue };
            let key = format!("{clean}|{}|{}", meta.len(), pumice_base::fsx::mtime_ms(&e.path()).unwrap_or(0));
            let cached = ctx.db.with(|c| {
                Ok(c.query_row("SELECT info FROM insight_jars WHERE key = ?1", [&key], |r| r.get::<_, String>(0)).optional()?)
            })?;
            let mut info = match cached.and_then(|s| serde_json::from_str::<ModInfo>(&s).ok()) {
                Some(i) => i,
                None => {
                    let i = inspect(&e.path());
                    let json = serde_json::to_string(&i)?;
                    ctx.db.with(|c| Ok(c.execute("INSERT OR REPLACE INTO insight_jars(key, info) VALUES(?1, ?2)", (&key, json))?))?;
                    i
                }
            };
            info.path = format!("{folder}/{clean}");
            info.enabled = enabled;
            if let Some(l) = lock.get(&info.path) {
                if info.id.is_empty() {
                    info.ids.extend(l.mod_ids.iter().cloned());
                    info.id = l.mod_ids.first().cloned().unwrap_or_default();
                }
                if info.name.is_empty() {
                    info.name = l.name.clone();
                }
            }
            if info.name.is_empty() {
                info.name = clean.trim_end_matches(".jar").to_string();
            }
            mods.push(info);
        }
        mods.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Self { mods })
    }

    /// Accepts a mod id, a display name, a jar name or a mixin config name.
    pub fn resolve(&self, token: &str) -> Option<&ModInfo> {
        let t = token.trim().trim_matches(['\'', '"']);
        if t.is_empty() {
            return None;
        }
        let file = t.rsplit(['/', '\\']).next().unwrap_or(t);
        let same = |a: &str| a.eq_ignore_ascii_case(t);
        self.mods
            .iter()
            .find(|m| same(&m.id))
            .or_else(|| self.mods.iter().find(|m| m.ids.iter().any(|i| same(i))))
            .or_else(|| self.mods.iter().find(|m| m.file().eq_ignore_ascii_case(file) || same(&m.name)))
            .or_else(|| self.mods.iter().find(|m| m.mixins.iter().any(|x| same(x))))
            .or_else(|| {
                let guess = mixin_owner(t)?;
                self.mods.iter().find(|m| m.ids.iter().any(|i| i.eq_ignore_ascii_case(&guess)))
            })
    }

    /// The only mod whose jar holds the package of `class`. `None` when several ship it.
    pub fn owner_of_class(&self, class: &str) -> Option<&ModInfo> {
        if is_common_package(class) {
            return None;
        }
        let mut best: (usize, Vec<&ModInfo>) = (0, vec![]);
        for m in self.mods.iter().filter(|m| m.enabled) {
            let hit =
                m.packages.iter().filter(|p| class.strip_prefix(p.as_str()).is_some_and(|r| r.starts_with('.'))).map(String::len).max();
            match hit {
                Some(n) if n > best.0 => best = (n, vec![m]),
                Some(n) if n == best.0 => best.1.push(m),
                _ => {}
            }
        }
        if let [one] = best.1[..] { Some(one) } else { None }
    }
}

/// `sodium` from `sodium.mixins.json`, `mixins.sodium.json`, `sodium-common.mixins.json`.
pub fn mixin_owner(config: &str) -> Option<String> {
    let s = config.rsplit('/').next()?.split(':').next()?.strip_suffix(".json")?;
    let parts: Vec<&str> = s.split('.').filter(|p| !matches!(*p, "mixins" | "mixin" | "common" | "client" | "main")).collect();
    let id = parts.first()?;
    let id = ["-common", "-client", "-fabric", "-forge", "-neoforge", "-mixins"].iter().fold(*id, |a, s| a.strip_suffix(s).unwrap_or(a));
    (!id.is_empty()).then(|| id.to_string())
}

/// Packages that belong to the game, Java, the loaders or libraries that many mods bundle.
pub fn is_common_package(class: &str) -> bool {
    const ROOTS: &[&str] = &[
        "net.minecraft.",
        "com.mojang.",
        "java.",
        "javax.",
        "jdk.",
        "sun.",
        "com.sun.",
        "org.lwjgl.",
        "io.netty.",
        "com.google.",
        "net.fabricmc.",
        "org.spongepowered.",
        "com.llamalad7.mixinextras.",
        "net.minecraftforge.",
        "net.neoforged.",
        "cpw.mods.",
        "org.quiltmc.",
        "it.unimi.",
        "org.apache.",
        "kotlin.",
        "kotlinx.",
        "org.objectweb.",
        "oshi.",
        "joptsimple.",
        "org.slf4j.",
        "org.joml.",
        "com.electronwill.",
        "scala.",
        "com.ibm.",
        "org.jetbrains.",
    ];
    !class.contains('.') || ROOTS.iter().any(|r| class.starts_with(r))
}

/// Read a mod file. Never fails: an unreadable file is reported as `broken`.
pub fn inspect(path: &Path) -> ModInfo {
    match zipx::open(path) {
        Ok(mut z) => inspect_archive(&mut z, 0),
        Err(_) => ModInfo { broken: true, ..Default::default() },
    }
}

fn inspect_archive<R: Read + Seek>(zip: &mut ZipArchive<R>, depth: u8) -> ModInfo {
    let mut m = ModInfo::default();
    let names: Vec<String> = zip.file_names().flatten().map(|n| n.into_owned()).collect();
    if depth == 0 {
        m.packages = packages(&names);
    }
    if let Some(v) = json(zip, "fabric.mod.json") {
        m.loaders.push("fabric".into());
        m.id = str_of(&v["id"]);
        m.name = str_of(&v["name"]);
        m.version = str_of(&v["version"]);
        m.ids.extend(v["provides"].as_array().into_iter().flatten().map(str_of));
        for (id, r) in v["depends"].as_object().into_iter().flatten() {
            let range = r.as_array().map(|a| a.iter().map(str_of).collect::<Vec<_>>().join(" || ")).unwrap_or_else(|| str_of(r));
            m.depends.push(ModDep { id: id.clone(), range });
        }
        m.mixins.extend(v["mixins"].as_array().into_iter().flatten().map(|x| str_of(if x.is_object() { &x["config"] } else { x })));
    }
    if let Some(v) = json(zip, "quilt.mod.json") {
        let q = &v["quilt_loader"];
        m.loaders.push("quilt".into());
        if m.id.is_empty() {
            m.id = str_of(&q["id"]);
            m.name = str_of(&q["metadata"]["name"]);
            m.version = str_of(&q["version"]);
            for d in q["depends"].as_array().into_iter().flatten() {
                let optional = d["optional"].as_bool().unwrap_or(false);
                let id = str_of(if d.is_object() { &d["id"] } else { d });
                if !optional {
                    m.depends.push(ModDep { id: id.rsplit(':').next().unwrap_or(&id).into(), range: str_of(&d["versions"]) });
                }
            }
            match &v["mixin"] {
                Value::Array(a) => m.mixins.extend(a.iter().map(str_of)),
                Value::String(s) => m.mixins.push(s.clone()),
                _ => {}
            }
        }
        m.ids.extend(q["provides"].as_array().into_iter().flatten().map(|p| str_of(if p.is_object() { &p["id"] } else { p })));
    }
    for (file, loader) in [("META-INF/neoforge.mods.toml", "neoforge"), ("META-INF/mods.toml", "forge")] {
        let Some(t) = read_text(zip, file).and_then(|s| s.parse::<toml::Table>().ok()) else { continue };
        m.loaders.push(loader.into());
        let get = |t: &toml::Table, k: &str| t.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let tables = |v: Option<&toml::Value>| -> Vec<toml::Table> {
            v.and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_table().cloned()).collect()
        };
        for (i, e) in tables(t.get("mods")).iter().enumerate() {
            if i == 0 && m.id.is_empty() {
                m.id = get(e, "modId");
                m.name = get(e, "displayName");
                m.version = get(e, "version");
            }
            m.ids.push(get(e, "modId"));
        }
        for owner in t.get("dependencies").and_then(|d| d.as_table()).into_iter().flat_map(|d| d.values()) {
            for d in tables(Some(owner)) {
                let required = match d.get("type").and_then(|v| v.as_str()) {
                    Some(kind) => kind.eq_ignore_ascii_case("required"),
                    None => d.get("mandatory").and_then(|v| v.as_bool()).unwrap_or(true),
                };
                if required {
                    m.depends.push(ModDep { id: get(&d, "modId"), range: get(&d, "versionRange") });
                }
            }
        }
        m.mixins.extend(tables(t.get("mixins")).iter().map(|x| get(x, "config")));
    }
    if let Some(mf) = read_text(zip, "META-INF/MANIFEST.MF") {
        let mf = mf.replace("\r\n", "\n").replace("\n ", "");
        for l in mf.lines() {
            if let Some(v) = l.strip_prefix("MixinConfigs:") {
                m.mixins.extend(v.split(',').map(|s| s.trim().to_string()));
            } else if let Some(v) = l.strip_prefix("Implementation-Version:")
                && m.version.contains("${")
            {
                m.version = v.trim().into();
            }
        }
    }
    if m.id.is_empty()
        && let Some(v) = json(zip, "mcmod.info")
    {
        let first = v.as_array().and_then(|a| a.first()).or_else(|| v["modList"].as_array().and_then(|a| a.first())).cloned();
        if let Some(e) = first {
            m.loaders.push("forge".into());
            m.id = str_of(&e["modid"]);
            m.name = str_of(&e["name"]);
            m.version = str_of(&e["version"]);
        }
    }
    // Plugins of servers: `name: Shop`, one line each.
    if m.id.is_empty()
        && let Some(y) = ["paper-plugin.yml", "plugin.yml"].iter().find_map(|f| read_text(zip, f))
    {
        let get = |key: &str| {
            let v = y.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':'));
            v.unwrap_or_default().split(" #").next().unwrap_or_default().trim().trim_matches(['\'', '"']).to_string()
        };
        m.loaders.push("bukkit".into());
        m.id = get("name");
        m.name = m.id.clone();
        m.version = get("version");
    }
    if depth < 2 {
        let inner = names.iter().filter(|n| n.ends_with(".jar") && (n.starts_with("META-INF/jars/") || n.starts_with("META-INF/jarjar/")));
        for n in inner.take(200) {
            let Ok(Some(bytes)) = zipx::read_entry(zip, n) else { continue };
            if let Ok(mut z) = ZipArchive::new(Cursor::new(bytes)) {
                let sub = inspect_archive(&mut z, depth + 1);
                m.mixins.extend(sub.mixins);
                m.ids.extend(sub.ids);
            }
        }
    }
    if !m.id.is_empty() {
        m.ids.push(m.id.clone());
    }
    let tidy = |v: &mut Vec<String>| {
        let set: BTreeSet<String> = v.drain(..).filter(|s| !s.is_empty()).collect();
        v.extend(set);
    };
    tidy(&mut m.ids);
    tidy(&mut m.mixins);
    let own = m.ids.clone();
    let mut seen = BTreeSet::new();
    m.depends.retain(|d| !d.id.is_empty() && !is_platform(&d.id) && !own.contains(&d.id) && seen.insert(d.id.clone()));
    m
}

/// The packages that identify a jar, at most four levels deep.
fn packages(names: &[String]) -> Vec<String> {
    let mut depth = 4;
    loop {
        let mut set: BTreeMap<String, u32> = BTreeMap::new();
        for n in names.iter().filter(|n| n.ends_with(".class") && !n.starts_with("META-INF/")) {
            let Some((dir, _)) = n.rsplit_once('/') else { continue };
            let p = dir.split('/').take(depth).collect::<Vec<_>>().join(".");
            *set.entry(p).or_default() += 1;
        }
        set.retain(|p, _| !is_common_package(&format!("{p}.X")));
        if set.len() <= 80 || depth == 2 {
            return set.into_keys().take(400).collect();
        }
        depth -= 1;
    }
}

fn read_text<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Option<String> {
    zipx::read_entry(zip, name).ok()?.map(|b| String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string())
}

fn json<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Option<Value> {
    let text = read_text(zip, name)?;
    serde_json::from_str(&text)
        .or_else(|_| {
            // Several published mods hold raw line breaks inside strings; the loaders accept them.
            serde_json::from_str(&text.replace(['\n', '\r', '\t'], " "))
        })
        .ok()
}

fn str_of(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Write a small jar for tests of the whole crate.
    pub(crate) fn jar(path: &Path, files: &[(&str, &str)]) {
        let mut w = zipx::Writer::create(path).unwrap();
        for (n, b) in files {
            w.add_bytes(n, b.as_bytes()).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn reads_every_loader_format() {
        let d = tempfile::tempdir().unwrap();
        let inner = d.path().join("inner.jar");
        jar(&inner, &[("fabric.mod.json", r#"{"id":"innerlib","version":"1"}"#)]);
        let p = d.path().join("a.jar");
        let mut w = zipx::Writer::create(&p).unwrap();
        w.add_bytes(
            "fabric.mod.json",
            b"{\"id\":\"alpha\",\"name\":\"Alpha\",\"description\":\"two\nlines\",\"version\":\"1.0\",\"provides\":[\"alfa\"],\"depends\":{\"minecraft\":\"1.21\",\"cloth-config\":[\">=1\",\"<9\"],\"innerlib\":\"*\"},\"mixins\":[\"alpha.mixins.json\",{\"config\":\"alpha-client.mixins.json\"}]}",
        )
        .unwrap();
        w.add_bytes("dev/alpha/core/deep/er/Main.class", b"x").unwrap();
        w.add_bytes("org/apache/commons/X.class", b"x").unwrap();
        w.add_file("META-INF/jars/inner.jar", &inner).unwrap();
        w.finish().unwrap();
        let m = inspect(&p);
        assert_eq!(m.ids, ["alfa", "alpha", "innerlib"]);
        assert_eq!(m.depends, [ModDep { id: "cloth-config".into(), range: ">=1 || <9".into() }]);
        assert_eq!(m.packages, ["dev.alpha.core.deep"]);
        assert_eq!(m.mixins.len(), 2);

        let p = d.path().join("b.jar");
        jar(
            &p,
            &[
                (
                    "META-INF/neoforge.mods.toml",
                    "[[mods]]\nmodId=\"beta\"\ndisplayName=\"Beta\"\nversion=\"${file.jarVersion}\"\n[[mixins]]\nconfig=\"beta.mixins.json\"\n[[dependencies.beta]]\nmodId=\"neoforge\"\ntype=\"required\"\n[[dependencies.beta]]\nmodId=\"curios\"\ntype=\"required\"\nversionRange=\"[9,)\"\n[[dependencies.beta]]\nmodId=\"jei\"\ntype=\"optional\"",
                ),
                ("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\r\nImplementation-Version: 2.5\r\n"),
            ],
        );
        let m = inspect(&p);
        assert_eq!((m.id.as_str(), m.version.as_str(), m.loaders.as_slice()), ("beta", "2.5", &["neoforge".to_string()][..]));
        assert_eq!(m.depends, [ModDep { id: "curios".into(), range: "[9,)".into() }]);

        std::fs::write(d.path().join("c.jar"), b"not a zip").unwrap();
        assert!(inspect(&d.path().join("c.jar")).broken);
    }

    #[test]
    fn resolves_and_attributes() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let mods = ctx.paths.game_dir("x").join("mods");
        jar(
            &mods.join("alpha.jar"),
            &[("fabric.mod.json", r#"{"id":"alpha","name":"Alpha Mod"}"#), ("dev/alpha/A.class", ""), ("shared/lib/L.class", "")],
        );
        jar(&mods.join("beta.jar.disabled"), &[("fabric.mod.json", r#"{"id":"beta"}"#), ("dev/beta/B.class", "")]);
        jar(&mods.join("gamma.jar"), &[("fabric.mod.json", r#"{"id":"gamma"}"#), ("shared/lib/L.class", "")]);
        for _ in 0..2 {
            let i = ModIndex::load(&ctx, "x").unwrap();
            assert_eq!(
                i.mods.iter().map(|m| (m.path.as_str(), m.enabled)).collect::<Vec<_>>(),
                [("mods/alpha.jar", true), ("mods/beta.jar", false), ("mods/gamma.jar", true)]
            );
            for t in ["ALPHA", "Alpha Mod", "alpha.jar", "alpha.mixins.json", "mixins.alpha.json", "alpha-common.mixins.json:FooMixin"] {
                assert_eq!(i.resolve(t).map(|m| m.id.as_str()), Some("alpha"), "{t}");
            }
            assert_eq!(i.owner_of_class("dev.alpha.sub.X").unwrap().id, "alpha");
            assert!(i.owner_of_class("shared.lib.L").is_none(), "shaded by two mods");
            assert!(i.owner_of_class("dev.beta.B").is_none(), "disabled");
            assert!(i.owner_of_class("net.minecraft.class_1").is_none());
        }
    }
}
