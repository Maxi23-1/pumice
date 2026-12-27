//! Launchers whose instances take one small parser each.

use super::modrinth::open_copy;
use super::{Found, GlobalSettings, Icon};
use crate::formats::folder::AtlInstance;
use crate::privacy::{safe_jvm_args, split_args, split_memory};
use crate::util::{loader, parse_loader_id};
use base64::{Engine, engine::general_purpose::STANDARD};
use pumice_base::content::DISABLED;
use pumice_base::instance::{GameKind, Loader, LoaderKind, PackLink};
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::collections::BTreeMap;

pub fn has_child_with(dir: &Path, file: &str) -> bool {
    std::fs::read_dir(dir).is_ok_and(|d| d.flatten().any(|e| e.path().join(file).is_file()))
}

/// Subfolders that hold `file`, with their names, sorted.
fn children(dir: &Path, file: &str) -> Vec<(PathBuf, String)> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter(|e| e.path().join(file).is_file())
                .map(|e| (e.path(), e.file_name().to_string_lossy().into_owned()))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Read each instance; one broken file must not hide the others.
fn each(dirs: Vec<(PathBuf, String)>, read: impl Fn(&Path, &str) -> Result<Option<Found>>) -> Result<Vec<Found>> {
    Ok(dirs
        .into_iter()
        .filter_map(|(p, n)| {
            read(&p, &n).unwrap_or_else(|e| {
                tracing::warn!("skipping an instance: {e}");
                None
            })
        })
        .collect())
}

/// Dates come as RFC 3339, as seconds, as milliseconds, and as text around either.
fn date(v: &Value) -> Option<i64> {
    let ms = match v {
        Value::Number(n) => {
            let n = n.as_i64().or_else(|| n.as_f64().map(|f| f as i64))?;
            // Seconds until the year 5138, milliseconds since 1973.
            if n < 100_000_000_000 { n * 1000 } else { n }
        }
        Value::String(s) => {
            let s = s.trim();
            pumice_base::chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp_millis()).or_else(|| {
                let t = s.trim_end_matches('Z').split('.').next()?;
                pumice_base::chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S").ok().map(|d| d.and_utc().timestamp_millis())
            })?
        }
        _ => return None,
    };
    // The year 0001 and 1970 mean "never".
    (ms > 1_000_000_000_000 / 2).then_some(ms)
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

fn u32_of(v: &Value) -> Option<u32> {
    v.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0)
}

/// Read a text file that holds the path of the real folder.
fn redirect(file: &Path) -> Option<PathBuf> {
    let s = std::fs::read_to_string(file).ok()?;
    let p = PathBuf::from(s.trim());
    p.is_absolute().then_some(p)
}

fn link(provider: &str, project: String, version: String, name: &str) -> Option<PackLink> {
    (!project.is_empty() && project != "0").then(|| PackLink {
        provider: provider.into(),
        project_id: Some(project),
        version_id: Some(version).filter(|v| !v.is_empty() && v != "0"),
        name: name.into(),
        version: None,
        follow_url: None,
    })
}

// ---------------------------------------------------------------- ATLauncher

pub fn atlauncher(root: &Path) -> Result<Vec<Found>> {
    each(children(&root.join("instances"), "instance.json"), |dir, folder| {
        let i: AtlInstance = fsx::read_json(&dir.join("instance.json"))?;
        let l = i.launcher;
        let mut f = Found::new(folder, l.name.clone(), dir.to_path_buf());
        f.exclude = ["instance.json", "instance.png", "disabledmods/**"].map(String::from).to_vec();
        f.sources.push((dir.join("disabledmods"), "mods".into()));
        f.disabled.push(dir.join("disabledmods"));
        f.loader = l.loader_version.and_then(|v| Some(loader(LoaderKind::parse(&v.kind)?, &i.id, &v.version)));
        f.mc_version = i.id;
        f.icon = Some(Icon::File(dir.join("instance.png")));
        f.last_played = l.last_played.as_ref().and_then(date);
        f.launches = l.num_plays.unwrap_or(0);
        f.setup.memory = l.maximum_memory.filter(|m| *m >= 256).map(|m| (512.min(m), m));
        f.java = l.java_path.filter(|p| !p.is_empty()).map(PathBuf::from);
        f.jvm_args(split_args(&l.java_arguments.unwrap_or_default()));
        let on = |c: &Option<String>| l.enable_commands == Some(true) && c.as_ref().is_some_and(|c| !c.is_empty());
        f.commands(&[
            ("preLaunchCommand", on(&l.pre_launch_command)),
            ("wrapperCommand", on(&l.wrapper_command)),
            ("postExitCommand", on(&l.post_exit_command)),
        ]);
        let id = |v: &Option<Value>| v.as_ref().map(|v| text(&v["id"])).unwrap_or_default();
        let title = l.pack.unwrap_or_else(|| f.name.clone());
        f.pack = link("modrinth", id(&l.modrinth_project), id(&l.modrinth_version), &title)
            .or_else(|| link("curseforge", id(&l.curse_forge_project), id(&l.curse_forge_file), &title));
        if let Some(p) = &mut f.pack {
            p.version = l.version;
        }
        for m in &l.mods {
            let file = text(&m["file"]);
            f.origin(&file, "modrinth", text(&m["modrinthProject"]["id"]), text(&m["modrinthVersion"]["id"]));
            for (p, v) in [("curseForgeProjectId", "curseForgeFileId"), ("curseModId", "curseFileId")] {
                f.origin(&file, "curseforge", text(&m[p]), text(&m[v]));
            }
        }
        Ok(Some(f))
    })
}

pub fn atlauncher_settings(root: &Path) -> GlobalSettings {
    // Never `accounts.json`, which sits next to it.
    let v: Value = fsx::read_json(&root.join("configs/ATLauncher.json")).unwrap_or_default();
    let (kept, mut left_out) = safe_jvm_args(split_args(v["javaParameters"].as_str().unwrap_or_default()));
    let (memory, jvm_args) = split_memory(kept);
    let on = v["enableCommands"] == true;
    left_out.extend(
        ["preLaunchCommand", "wrapperCommand", "postExitCommand"].iter().filter(|c| on && !text(&v[**c]).is_empty()).map(|c| c.to_string()),
    );
    GlobalSettings {
        min_mb: None,
        max_mb: u32_of(&v["maximumMemory"]).or(memory.map(|m| m.1)),
        width: u32_of(&v["windowWidth"]),
        height: u32_of(&v["windowHeight"]),
        fullscreen: v["maximiseMinecraft"].as_bool(),
        jvm_args,
        left_out,
        applied: false,
    }
}

// ---------------------------------------------------------------- GDLauncher

pub fn gdl_legacy_data(root: &Path) -> PathBuf {
    redirect(&root.join("override.data")).unwrap_or_else(|| root.to_path_buf())
}

pub fn gdlauncher_legacy(root: &Path) -> Result<Vec<Found>> {
    each(children(&gdl_legacy_data(root).join("instances"), "config.json"), |dir, folder| {
        let v: Value = fsx::read_json(&dir.join("config.json"))?;
        let l = &v["loader"];
        let mut f = Found::new(folder, folder, dir.to_path_buf());
        f.exclude = ["config.json", "natives/**"].map(String::from).to_vec();
        f.mc_version = text(&l["mcVersion"]);
        f.loader = l["loaderType"]
            .as_str()
            .and_then(LoaderKind::parse)
            .map(|k| loader(k, &f.mc_version, l["loaderVersion"].as_str().unwrap_or_default()));
        // Minutes, unlike everybody else.
        f.play_secs = v["timePlayed"].as_u64().unwrap_or(0) * 60;
        f.last_played = date(&v["lastPlayed"]);
        f.icon = v["background"].as_str().and_then(|b| fsx::safe_join(dir, b).ok()).map(Icon::File);
        f.setup.memory = u32_of(&v["javaMemory"]).map(|m| (512.min(m), m));
        f.java = v["customJavaPath"].as_str().filter(|p| !p.is_empty()).map(PathBuf::from);
        f.jvm_args(match &v["javaArgs"] {
            Value::Array(a) => a.iter().map(text).collect(),
            other => split_args(&text(other)),
        });
        (f.setup.width, f.setup.height) = (u32_of(&v["resolution"]["width"]), u32_of(&v["resolution"]["height"]));
        if l["source"] == "curseforge" {
            f.pack = link("curseforge", text(&l["projectID"]), text(&l["fileID"]), l["sourceName"].as_str().unwrap_or(folder));
        }
        for m in v["mods"].as_array().into_iter().flatten() {
            f.origin(&text(&m["fileName"]), "curseforge", text(&m["projectID"]), text(&m["fileID"]));
        }
        Ok(Some(f))
    })
}

pub fn gdl_data(root: &Path) -> PathBuf {
    redirect(&root.join("runtime_path_override")).unwrap_or_else(|| root.join("data"))
}

pub fn gdlauncher(ctx: &Ctx, root: &Path) -> Result<Vec<Found>> {
    let data = gdl_data(root);
    let db = [root.join("gdl_conf.db"), data.join("gdl_conf.db")].into_iter().find(|p| p.is_file());
    // Only group names come from the database, so a problem with it is not worth failing for.
    let groups: BTreeMap<String, String> = db
        .and_then(|db| {
            open_copy(ctx, &db, |c| {
                let mut s = c.prepare("SELECT i.shortpath, g.name FROM Instance i JOIN InstanceGroup g ON g.id = i.groupId")?;
                let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                Ok(rows.collect::<std::result::Result<_, _>>()?)
            })
            .ok()
        })
        .unwrap_or_default();
    each(children(&data.join("instances"), "instance.json"), |dir, folder| {
        let v: Value = fsx::read_json(&dir.join("instance.json"))?;
        let g = &v["game_configuration"];
        let mut f = Found::new(folder, text(&v["name"]), dir.join("instance"));
        let version = &g["version"];
        f.mc_version = version.as_str().map(str::to_string).unwrap_or_else(|| text(&version["release"]));
        f.loader = version["modloaders"]
            .as_array()
            .and_then(|m| m.first())
            .and_then(|m| Some(loader(LoaderKind::parse(m["type"].as_str()?)?, &f.mc_version, m["version"].as_str().unwrap_or_default())));
        f.icon = v["icon"].as_str().and_then(|i| fsx::safe_join(dir, i).ok()).map(Icon::File);
        f.created = date(&v["created_at"]);
        f.last_played = date(&v["last_played"]);
        f.play_secs = v["seconds_played"].as_u64().unwrap_or(0);
        f.notes = text(&v["notes"]);
        f.group = groups.get(folder).filter(|g| *g != "localize➽default").cloned();
        f.setup.memory = u32_of(&g["memory"]["max_mb"]).map(|m| (u32_of(&g["memory"]["min_mb"]).unwrap_or(512).min(m), m));
        f.jvm_args(split_args(&text(&g["extra_java_args"])));
        if let Some((w, h)) = g["game_resolution"].as_str().and_then(|r| r.split(':').next_back()?.split_once('x')) {
            (f.setup.width, f.setup.height) = (w.parse().ok(), h.parse().ok());
        }
        let on = |k: &str| v[k].as_str().is_some_and(|s| !s.is_empty());
        f.commands(&[
            ("pre_launch_hook", on("pre_launch_hook")),
            ("wrapper_command", on("wrapper_command")),
            ("post_exit_hook", on("post_exit_hook")),
        ]);
        let m = &v["modpack"];
        f.pack = match m["platform"].as_str() {
            Some("Modrinth") => link("modrinth", text(&m["project_id"]), text(&m["version_id"]), &f.name),
            Some("Curseforge") => link("curseforge", text(&m["project_id"]), text(&m["file_id"]), &f.name),
            _ => None,
        };
        Ok(Some(f))
    })
}

// ---------------------------------------------------------------- CurseForge

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfInstance {
    #[serde(default)]
    name: String,
    #[serde(default)]
    game_version: Option<String>,
    #[serde(default)]
    base_mod_loader: Option<CfLoader>,
    #[serde(default)]
    is_memory_override: bool,
    #[serde(default)]
    allocated_memory: Option<u32>,
    #[serde(default)]
    java_args_override: Option<String>,
    #[serde(default)]
    last_played: Value,
    #[serde(default)]
    played_count: Option<u32>,
    #[serde(default)]
    profile_image_path: Option<String>,
    #[serde(default, rename = "projectID")]
    project_id: Option<u32>,
    #[serde(default, rename = "fileID")]
    file_id: Option<u32>,
    #[serde(default)]
    installed_addons: Vec<CfAddon>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfLoader {
    #[serde(default)]
    name: String,
    #[serde(default)]
    forge_version: Option<String>,
    #[serde(default)]
    minecraft_version: Option<String>,
}

#[derive(Deserialize)]
struct CfAddon {
    #[serde(default, rename = "addonID", alias = "addonId")]
    addon: u32,
    #[serde(default, rename = "installedFile")]
    file: Option<CfFile>,
}

#[derive(Deserialize)]
struct CfFile {
    #[serde(default)]
    id: u32,
    #[serde(default, rename = "fileName", alias = "FileName")]
    name: String,
    #[serde(default, rename = "FileNameOnDisk", alias = "fileNameOnDisk")]
    on_disk: Option<String>,
}

pub fn curse_dir(root: &Path) -> PathBuf {
    let sub = root.join("Instances");
    if sub.is_dir() { sub } else { root.to_path_buf() }
}

pub fn curseforge(root: &Path) -> Result<Vec<Found>> {
    each(children(&curse_dir(root), "minecraftinstance.json"), |dir, folder| {
        // Tens of megabytes at times, so unknown fields are skipped while reading.
        let i: CfInstance = fsx::read_json(&dir.join("minecraftinstance.json"))?;
        let mut f = Found::new(folder, i.name, dir.to_path_buf());
        f.exclude =
            ["minecraftinstance.json", ".curseclient", "manifest.json", "modlist.html", "profileImage/**"].map(String::from).to_vec();
        f.mc_version = i.game_version.unwrap_or_default();
        if let Some(l) = i.base_mod_loader {
            if let Some(mc) = l.minecraft_version.filter(|v| !v.is_empty()) {
                f.mc_version = mc;
            }
            f.loader = parse_loader_id(&l.name, Some(&f.mc_version))
                .map(|(x, _)| x)
                .map(|x| if x.version.is_empty() { loader(x.kind, &f.mc_version, &l.forge_version.unwrap_or_default()) } else { x });
        }
        if i.is_memory_override {
            f.setup.memory = i.allocated_memory.filter(|m| *m >= 256).map(|m| (512.min(m), m));
        }
        f.jvm_args(split_args(&i.java_args_override.unwrap_or_default()));
        f.last_played = date(&i.last_played);
        f.launches = i.played_count.unwrap_or(0);
        f.icon = i.profile_image_path.filter(|p| !p.is_empty()).map(|p| Icon::File(p.into()));
        f.pack = link("curseforge", i.project_id.unwrap_or(0).to_string(), i.file_id.unwrap_or(0).to_string(), &f.name);
        for a in i.installed_addons {
            let Some(x) = a.file else { continue };
            for n in [x.on_disk.as_deref().unwrap_or_default(), &x.name] {
                f.origin(n, "curseforge", a.addon.to_string(), x.id.to_string());
            }
        }
        Ok(Some(f))
    })
}

// ---------------------------------------------------------------- the official launcher

#[derive(Deserialize)]
struct Profiles {
    // Older files also hold logins. Nothing but this field is kept.
    #[serde(default)]
    profiles: BTreeMap<String, Profile>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    created: Value,
    #[serde(default)]
    last_used: Value,
    #[serde(default)]
    icon: Option<String>,
    #[serde(default)]
    last_version_id: Option<String>,
    #[serde(default)]
    game_dir: Option<String>,
    #[serde(default)]
    java_dir: Option<String>,
    #[serde(default)]
    java_args: Option<String>,
    #[serde(default)]
    resolution: Option<Value>,
}

/// Things of the launcher inside `.minecraft`, which is also a game folder.
const OFFICIAL_OWN: &[&str] = &[
    "assets/**",
    "libraries/**",
    "versions/**",
    "runtime/**",
    "bin/**",
    "jre/**",
    "staging/**",
    "launcher/**",
    "launcher_*",
    "launcher-*",
    "webcache*/**",
    "quickPlay/**",
    "treatment_tags.json",
    "updateSourceCache.json",
    "version_index.json",
    "software_index.json",
    "updateLog.txt",
    "clientId.txt",
    "*.cfg.bak",
    "PCL/**",
    "hmcl*",
    // Data of clients that share the folder.
    "feather/**",
    "LabyMod/**",
    "labymod-neo/**",
    "OptiFine/**",
    ".lunarclient/**",
];

pub fn official(root: &Path) -> Result<Vec<Found>> {
    let mut all: BTreeMap<String, Profile> = BTreeMap::new();
    for file in ["launcher_profiles.json", "launcher_profiles_microsoft_store.json"] {
        if let Some(p) = fsx::read_json_opt::<Profiles>(&root.join(file)).unwrap_or(None) {
            all.extend(p.profiles);
        }
    }
    let latest: Value = fsx::read_json(&root.join("versions/version_manifest_v2.json")).unwrap_or_default();
    let mut out = vec![];
    for (id, p) in all {
        let wanted = p.last_version_id.unwrap_or_default();
        let version = match (p.kind.as_deref(), wanted.as_str()) {
            (Some("latest-release"), _) | (_, "latest-release") => text(&latest["latest"]["release"]),
            (Some("latest-snapshot"), _) | (_, "latest-snapshot") => text(&latest["latest"]["snapshot"]),
            _ => wanted,
        };
        let (mc, loader) = version_of(root, &version);
        let name = p.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| match p.kind.as_deref() {
            Some("latest-release") => "Latest release".into(),
            Some("latest-snapshot") => "Latest snapshot".into(),
            _ => version.clone(),
        });
        let game = p.game_dir.filter(|d| !d.is_empty()).map_or_else(|| root.to_path_buf(), PathBuf::from);
        let mut f = Found::new(id, name, game);
        (f.mc_version, f.loader) = (mc, loader);
        f.exclude = OFFICIAL_OWN.iter().map(|s| s.to_string()).collect();
        f.created = date(&p.created);
        f.last_played = date(&p.last_used);
        f.java = p.java_dir.filter(|d| !d.is_empty()).map(PathBuf::from);
        f.jvm_args(split_args(&p.java_args.unwrap_or_default()));
        if let Some(r) = p.resolution {
            (f.setup.width, f.setup.height) = (u32_of(&r["width"]), u32_of(&r["height"]));
        }
        f.icon = p
            .icon
            .as_deref()
            .and_then(|i| i.strip_prefix("data:image/png;base64,"))
            .and_then(|b| STANDARD.decode(b).ok())
            .map(|b| Icon::Bytes("png".into(), b));
        out.push(f);
    }
    // HMCL and PCL2 give each version a game folder of its own.
    for e in std::fs::read_dir(root.join("versions")).into_iter().flatten().flatten() {
        let (dir, id) = (e.path(), e.file_name().to_string_lossy().into_owned());
        if !["mods", "saves", "options.txt"].iter().any(|m| dir.join(m).exists()) || out.iter().any(|f| f.sources[0].0 == dir) {
            continue;
        }
        let mut f = Found::new(format!("versions/{id}"), id.clone(), dir);
        (f.mc_version, f.loader) = version_of(root, &id);
        f.exclude = [
            format!("{id}.json"),
            format!("{id}.jar"),
            "natives*/**".into(),
            "PCL/**".into(),
            "hmclversion.cfg".into(),
            "*-natives/**".into(),
        ]
        .to_vec();
        out.push(f);
    }
    Ok(out)
}

/// Follow `versions/<id>/<id>.json` down to the game version, and find the loader on the way.
fn version_of(root: &Path, id: &str) -> (String, Option<Loader>) {
    if id.is_empty() || fsx::safe_join(root, &format!("versions/{id}")).is_err() {
        return (String::new(), None);
    }
    let json: Value = fsx::read_json(&root.join("versions").join(id).join(format!("{id}.json"))).unwrap_or_default();
    let named = parse_loader_id(id, json["inheritsFrom"].as_str());
    let mc = json["inheritsFrom"]
        .as_str()
        .map(str::to_string)
        .or_else(|| text_opt(&json["clientVersion"]))
        .or_else(|| named.as_ref().and_then(|(_, m)| m.clone()));
    let mc = mc.unwrap_or_else(|| text_opt(&json["id"]).unwrap_or_else(|| id.to_string()));
    let loader = from_libraries(&json, &mc).or(named.map(|(l, _)| l));
    (mc, loader)
}

fn text_opt(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// The libraries of a version name its loader more reliably than its id.
fn from_libraries(json: &Value, mc: &str) -> Option<Loader> {
    // NeoForge and new Forge only write their version among the arguments.
    let args: Vec<&str> = json["arguments"]["game"].as_array().into_iter().flatten().filter_map(|a| a.as_str()).collect();
    let after = |name: &str| args.iter().position(|a| *a == name).and_then(|i| args.get(i + 1)).copied();
    if let Some(v) = after("--fml.neoForgeVersion") {
        return Some(loader(LoaderKind::Neoforge, mc, v));
    }
    let neo = args.contains(&"net.neoforged") || after("--fml.forgeGroup") == Some("net.neoforged");
    if let Some(v) = after("--fml.forgeVersion") {
        return Some(loader(if neo { LoaderKind::Neoforge } else { LoaderKind::Forge }, mc, v));
    }
    json["libraries"].as_array()?.iter().find_map(|l| {
        let mut parts = l["name"].as_str()?.split(':');
        let (group, artifact, version) = (parts.next()?, parts.next()?, parts.next()?);
        let kind = match (group, artifact) {
            ("net.fabricmc", "fabric-loader") => LoaderKind::Fabric,
            ("org.quiltmc", "quilt-loader") => LoaderKind::Quilt,
            ("net.neoforged", "neoforge") => LoaderKind::Neoforge,
            ("net.minecraftforge", "forge" | "minecraftforge" | "fmlloader") => LoaderKind::Forge,
            _ => return None,
        };
        Some(loader(kind, mc, version))
    })
}

// ---------------------------------------------------------------- X Minecraft Launcher

pub fn xmcl_dirs(root: &Path) -> Vec<PathBuf> {
    let v: Value = fsx::read_json(&root.join("instances.json")).unwrap_or_default();
    let base = redirect(&root.join("root"));
    let mut out: Vec<PathBuf> = v["instances"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p.as_str())
        .map(|p| base.as_ref().map_or_else(|| PathBuf::from(p), |b| b.join("instances").join(p)))
        .filter(|p| p.join("instance.json").is_file())
        .collect();
    if out.is_empty()
        && let Some(b) = base
    {
        out = children(&b.join("instances"), "instance.json").into_iter().map(|(p, _)| p).collect();
    }
    out
}

pub fn xmcl(root: &Path) -> Result<Vec<Found>> {
    let dirs = xmcl_dirs(root).into_iter().map(|p| (p.clone(), p.display().to_string())).collect();
    each(dirs, |dir, id| {
        let v: Value = fsx::read_json(&dir.join("instance.json"))?;
        if v["edition"] == "bedrock" {
            return Ok(None);
        }
        let folder = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let name = Some(text(&v["name"])).filter(|n| !n.is_empty()).unwrap_or(folder);
        let mut f = Found::new(id, name, dir.to_path_buf());
        f.exclude = ["instance.json", ".install-profile", "instance-lock.json"].map(String::from).to_vec();
        let r = &v["runtime"];
        f.mc_version = text(&r["minecraft"]);
        f.loader = [
            ("neoForged", LoaderKind::Neoforge),
            ("forge", LoaderKind::Forge),
            ("fabricLoader", LoaderKind::Fabric),
            ("quiltLoader", LoaderKind::Quilt),
        ]
        .into_iter()
        .find_map(|(k, kind)| Some(loader(kind, &f.mc_version, &text_opt(&r[k])?)));
        f.notes = text(&v["description"]);
        f.created = date(&v["creationDate"]);
        f.last_played = date(&v["lastPlayedDate"]);
        f.play_secs = v["playtime"].as_u64().unwrap_or(0) / 1000;
        if v["assignMemory"] == true {
            f.setup.memory = u32_of(&v["maxMemory"]).map(|m| (u32_of(&v["minMemory"]).unwrap_or(512).min(m), m));
        }
        f.java = text_opt(&v["java"]).map(PathBuf::from);
        f.jvm_args(v["vmOptions"].as_array().into_iter().flatten().map(text).collect());
        (f.setup.width, f.setup.height) = (u32_of(&v["resolution"]["width"]), u32_of(&v["resolution"]["height"]));
        f.commands(&[
            ("prependCommand", text_opt(&v["prependCommand"]).is_some()),
            ("preExecuteCommand", text_opt(&v["preExecuteCommand"]).is_some()),
        ]);
        let u = &v["upstream"];
        f.pack = match u["type"].as_str() {
            Some("modrinth-modpack") => link("modrinth", text(&u["projectId"]), text(&u["versionId"]), &f.name),
            Some("curseforge-modpack") => link("curseforge", text(&u["modId"]), text(&u["fileId"]), &f.name),
            _ => None,
        };
        Ok(Some(f))
    })
}

// ---------------------------------------------------------------- FTB App

pub fn ftb_dir(root: &Path) -> PathBuf {
    ["storage/settings.json", "bin/settings.json"]
        .iter()
        .filter_map(|p| fsx::read_json::<Value>(&root.join(p)).ok())
        .find_map(|v| text_opt(&v["instanceLocation"]).map(PathBuf::from).filter(|p| p.is_dir()))
        .unwrap_or_else(|| root.join("instances"))
}

pub fn ftb(root: &Path) -> Result<Vec<Found>> {
    let base = ftb_dir(root);
    let names: Value = fsx::read_json(&base.join("categories.json")).unwrap_or_default();
    each(children(&base, "instance.json"), |dir, folder| {
        let v: Value = fsx::read_json(&dir.join("instance.json"))?;
        let mut f = Found::new(folder, text(&v["name"]), dir.to_path_buf());
        f.exclude = ["instance.json", ".ftbapp/**", "folder.jpg", "version.json", "ftb-installer*", "modpack.json", "*.installer"]
            .map(String::from)
            .to_vec();
        f.mc_version = text(&v["mcVersion"]);
        f.loader = parse_loader_id(&text(&v["modLoader"]), Some(&f.mc_version)).map(|(l, _)| l);
        f.setup.memory = u32_of(&v["memory"]).map(|m| (512.min(m), m));
        f.jvm_args(split_args(&text(&v["jvmArgs"])));
        f.commands(&[("shellArgs", text_opt(&v["shellArgs"]).is_some())]);
        if v["embeddedJre"] == false {
            f.java = text_opt(&v["jrePath"]).map(PathBuf::from);
        }
        (f.setup.width, f.setup.height) = (u32_of(&v["width"]), u32_of(&v["height"]));
        f.play_secs = v["totalPlayTime"].as_u64().unwrap_or(0) / 1000;
        f.last_played = date(&v["lastPlayed"]);
        f.group = names
            .as_array()
            .into_iter()
            .flatten()
            .find(|c| c["uuid"] == v["categoryId"] && c["uuid"].is_string())
            .and_then(|c| text_opt(&c["name"]))
            .filter(|n| n != "Default");
        if v["packType"] == 1 {
            f.pack = link("curseforge", text(&v["id"]), text(&v["versionId"]), &f.name);
        }
        f.icon = ftb_icon(dir);
        Ok(Some(f))
    })
}

/// The picture has one byte in front that tells its type.
fn ftb_icon(dir: &Path) -> Option<Icon> {
    if let Ok(b) = std::fs::read(dir.join(".ftbapp/logo"))
        && let Some((kind, rest)) = b.split_first()
    {
        let ext = ["png", "jpg", "gif", "webp"].get(*kind as usize)?;
        return Some(Icon::Bytes(ext.to_string(), rest.to_vec()));
    }
    Some(dir.join("folder.jpg")).filter(|p| p.is_file()).map(Icon::File)
}

// ---------------------------------------------------------------- Technic

pub fn technic(root: &Path) -> Result<Vec<Found>> {
    let v: Value = fsx::read_json(&root.join("installedPacks"))?;
    let mut out = vec![];
    for (slug, p) in v["installedPacks"].as_object().into_iter().flatten() {
        let raw = p["directory"].as_str().unwrap_or("%MODPACKS%").replace('\\', "/");
        let dir = if let Some(rest) = raw.strip_prefix("%MODPACKS%") {
            let rest = rest.trim_start_matches('/');
            let rest = if rest.is_empty() { slug.as_str() } else { rest };
            match fsx::safe_join(&root.join("modpacks"), rest) {
                Ok(d) => d,
                Err(_) => continue,
            }
        } else if let Some(rest) = raw.strip_prefix("launcher/") {
            root.join(rest)
        } else {
            PathBuf::from(&raw)
        };
        if !dir.is_dir() {
            continue;
        }
        let mut f = Found::new(slug.clone(), p["displayName"].as_str().unwrap_or(slug), dir.clone());
        f.exclude = ["bin/**", "installed", "cache/**"].map(String::from).to_vec();
        f.icon = Some(Icon::File(root.join("assets/packs").join(slug).join("icon.png")));
        let json: Value = fsx::read_json(&dir.join("bin/version.json")).unwrap_or_else(|_| {
            zipx::open(&dir.join("bin/modpack.jar"))
                .and_then(|mut z| zipx::read_json(&mut z, "version.json"))
                .ok()
                .flatten()
                .unwrap_or_default()
        });
        let id = text(&json["id"]);
        let named = parse_loader_id(&id, json["inheritsFrom"].as_str());
        f.mc_version = text_opt(&json["inheritsFrom"])
            .or_else(|| text_opt(&json["jar"]))
            .or_else(|| named.as_ref().and_then(|(_, m)| m.clone()))
            .or_else(|| Some(id.clone()).filter(|i| crate::util::is_mc(i)))
            .unwrap_or_default();
        f.loader = from_libraries(&json, &f.mc_version).or(named.map(|(l, _)| l));
        if f.mc_version.is_empty() {
            f.warnings.push(text!("importers.technic.old", "This pack is too old to say which version of the game it needs"));
        }
        out.push(f);
    }
    Ok(out)
}

// ---------------------------------------------------------------- Pandora

pub fn pandora(root: &Path) -> Result<Vec<Found>> {
    each(children(&root.join("instances"), "info_v1.json"), |dir, folder| {
        let v: Value = fsx::read_json(&dir.join("info_v1.json"))?;
        let stats: Value = fsx::read_json(&dir.join("stats_v1.json")).unwrap_or_default();
        let mut f = Found::new(folder, folder, dir.join(".minecraft"));
        f.mc_version = text(&v["minecraft_version"]);
        f.loader = v["loader"]
            .as_str()
            .and_then(LoaderKind::parse)
            .map(|k| loader(k, &f.mc_version, v["preferred_loader_version"].as_str().unwrap_or_default()));
        f.icon = Some(Icon::File(dir.join("icon.png")));
        f.group = text_opt(&v["group"]);
        f.play_secs = stats["total_playtime_secs"].as_u64().unwrap_or(0);
        f.last_played = date(&stats["last_played_unix_ms"]);
        f.launches = u32_of(&stats["session_count"]).unwrap_or(0);
        let on = |k: &str| v[k]["enabled"] == true;
        if on("memory") {
            f.setup.memory = u32_of(&v["memory"]["max"]).map(|m| (u32_of(&v["memory"]["min"]).unwrap_or(512).min(m), m));
        }
        if on("jvm_flags") {
            f.jvm_args(split_args(&text(&v["jvm_flags"]["flags"])));
        }
        if on("jvm_binary") {
            f.java = text_opt(&v["jvm_binary"]["path"]).map(PathBuf::from);
        }
        f.commands(&[("wrapper_command", on("wrapper_command"))]);
        Ok(Some(f))
    })
}

// ---------------------------------------------------------------- Lunar, Feather, Horizon

/// Mods people added to a client that is not a launcher of instances.
fn client_mods(id: String, client: &str, mc: &str, dir: PathBuf) -> Option<Found> {
    let any = std::fs::read_dir(&dir).ok()?.flatten().any(|e| {
        let n = e.file_name().to_string_lossy().to_ascii_lowercase();
        n.strip_suffix(DISABLED).unwrap_or(&n).ends_with(".jar")
    });
    any.then(|| {
        let mut f = Found::new(id, format!("{client} mods {mc}"), dir.clone());
        f.sources = vec![(dir, "mods".into())];
        f.mc_version = mc.to_string();
        f.loader = Some(Loader { kind: LoaderKind::Fabric, version: String::new() });
        f.warnings.push(text!(
            "importers.clientMods",
            "Only the mods you added are copied. The client's own features stay in {name}",
            name = client
        ));
        f
    })
}

pub fn lunar(root: &Path) -> Result<Vec<Found>> {
    let mut out = vec![];
    for v in std::fs::read_dir(root.join("profiles/lunar")).into_iter().flatten().flatten() {
        for m in std::fs::read_dir(v.path().join("mods")).into_iter().flatten().flatten() {
            let name = m.file_name().to_string_lossy().into_owned();
            if let Some(mc) = name.strip_prefix("fabric-") {
                out.extend(client_mods(format!("{}/{name}", v.file_name().to_string_lossy()), "Lunar Client", mc, m.path()));
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

pub fn lunar_settings(root: &Path) -> GlobalSettings {
    let v: Value = fsx::read_json(&root.join("settings/launcher.json")).unwrap_or_default();
    GlobalSettings { max_mb: u32_of(&v["settings"]["allocatedMemory"]).filter(|m| *m >= 256), ..Default::default() }
}

pub fn feather(root: &Path) -> Result<Vec<Found>> {
    let mut out = vec![];
    for m in std::fs::read_dir(root.join("user-mods")).into_iter().flatten().flatten() {
        let name = m.file_name().to_string_lossy().into_owned();
        if let Some(mc) = name.strip_suffix("-fabric") {
            out.extend(client_mods(name.clone(), "Feather Client", mc, m.path()));
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

pub fn horizon(root: &Path) -> Result<Vec<Found>> {
    // `accounts.json` sits next to this file.
    let v: Value = fsx::read_json(&root.join("instances.json"))?;
    Ok(v["instances"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(id, i)| {
            let mut f = Found::new(id.clone(), text(&i["name"]), PathBuf::new());
            f.sources.clear();
            f.setup.game = GameKind::Horizon;
            f.mc_version = text(&i["version"]);
            f.play_secs = i["played_secs"].as_u64().unwrap_or(0);
            f.last_played = date(&i["last_played"]);
            f
        })
        .collect())
}
