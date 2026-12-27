//! Prism, MultiMC, PolyMC and whatever else was made from them.

use super::{Found, GlobalSettings, Icon};
use crate::formats::mmc::{self, Cfg, Components};
use crate::privacy;
use pumice_base::prelude::*;
use std::collections::HashMap;

/// `<Folder>/<folder>.cfg` next to an `instances` folder.
pub fn fork_config(dir: &Path) -> Option<PathBuf> {
    let name = dir.file_name()?.to_str()?.to_ascii_lowercase();
    let file = dir.join(format!("{name}.cfg"));
    (file.is_file() && (dir.join("instances").is_dir() || matches!(name.as_str(), "prismlauncher" | "polymc" | "multimc"))).then_some(file)
}

fn config(root: &Path) -> Cfg {
    ["prismlauncher.cfg", "polymc.cfg", "multimc.cfg"]
        .iter()
        .map(|f| root.join(f))
        .find(|p| p.is_file())
        .or_else(|| fork_config(root))
        .and_then(|p| std::fs::read(p).ok())
        .map(|b| Cfg::parse(&String::from_utf8_lossy(&b)))
        .unwrap_or_default()
}

fn dir_setting(root: &Path, cfg: &Cfg, key: &str, default: &str) -> PathBuf {
    // Joining an absolute path replaces the base, which is what the launchers do.
    root.join(cfg.get(key).unwrap_or(default))
}

pub fn instance_dirs(root: &Path) -> Vec<PathBuf> {
    let cfg = config(root);
    let mut v = vec![dir_setting(root, &cfg, "InstanceDir", "instances")];
    if let Some(more) = cfg.get("AdditionalInstanceDirs").and_then(|s| serde_json::from_str::<Vec<String>>(s).ok()) {
        v.extend(more.iter().map(|d| root.join(d)));
    }
    v.dedup();
    v
}

#[derive(Deserialize)]
struct Groups {
    #[serde(default)]
    groups: HashMap<String, Group>,
}

#[derive(Deserialize)]
struct Group {
    #[serde(default)]
    instances: Vec<String>,
}

pub fn list(root: &Path) -> Result<Vec<Found>> {
    let cfg = config(root);
    let icons = dir_setting(root, &cfg, "IconsDir", "icons");
    let mut out: Vec<Found> = vec![];
    for dir in instance_dirs(root) {
        // Since Prism 12 the file sits in the data folder; before, among the instances.
        let groups = [root.join("instgroups.json"), dir.join("instgroups.json")]
            .iter()
            .find_map(|p| fsx::read_json::<Groups>(p).ok())
            .map(|g| g.groups)
            .unwrap_or_default();
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let path = e.path();
            let folder = e.file_name().to_string_lossy().into_owned();
            // `.LAUNCHER_TEMP` holds half-made instances.
            if folder.starts_with('.') || folder.starts_with("_LAUNCHER_TEMP") || !path.join("instance.cfg").is_file() {
                continue;
            }
            match read(&path, &folder, &icons) {
                Ok(mut f) => {
                    f.group = groups.iter().find(|(_, g)| g.instances.contains(&folder)).map(|(n, _)| n.clone()).filter(|n| !n.is_empty());
                    if out.iter().any(|o| o.id == f.id) {
                        f.id = path.display().to_string();
                    }
                    out.push(f);
                }
                Err(e) => tracing::warn!("skipping an instance: {e}"),
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn read(dir: &Path, folder: &str, icons: &Path) -> Result<Found> {
    let cfg = Cfg::parse(&String::from_utf8_lossy(&std::fs::read(dir.join("instance.cfg"))?));
    let components: Option<Components> = fsx::read_json(&dir.join("mmc-pack.json")).ok();
    let plain = dir.join("minecraft");
    let game = if plain.is_dir() { plain } else { dir.join(".minecraft") };
    let mut f = Found::new(folder, cfg.get("name").unwrap_or(folder), game.clone());
    let (mc, loader, other) = mmc::versions(&cfg, components.as_ref());
    (f.mc_version, f.loader) = (mc, loader);
    let (setup, left) = mmc::setup(&cfg);
    f.notes = setup.notes.clone();
    f.setup = setup;
    f.warnings.extend(mmc::left_out(&left));
    if !other.is_empty() {
        f.warnings.push(text!(
            "packs.warn.components",
            "These parts of the instance cannot be reproduced: {list}",
            list = other.join(", ")
        ));
    }
    if dir.join("patches").is_dir() && std::fs::read_dir(dir.join("patches")).is_ok_and(|mut d| d.next().is_some()) {
        f.warnings.push(text!("packs.warn.patches", "The instance has hand-edited version files, which are not used"));
    }
    if cfg.flag("OverrideJavaLocation") {
        f.java = cfg.get("JavaPath").map(PathBuf::from);
    }
    f.last_played = cfg.number::<i64>("lastLaunchTime").filter(|t| *t > 0);
    f.play_secs = cfg.number("totalTimePlayed").unwrap_or(0);
    f.pack = mmc::link(&cfg, &f.name);
    f.icon = cfg.get("iconKey").filter(|k| !k.contains(['/', '\\', ':'])).and_then(|k| {
        ["png", "jpg", "jpeg", "webp", "gif"].iter().map(|x| icons.join(format!("{k}.{x}"))).find(|p| p.is_file()).map(Icon::File)
    });
    for sub in ["mods", "resourcepacks", "shaderpacks"] {
        origins(&game.join(sub).join(".index"), &mut f);
    }
    Ok(f)
}

/// `<mod>.pw.toml` files say which project and version each mod is.
fn origins(index: &Path, f: &mut Found) {
    let Ok(dir) = std::fs::read_dir(index) else { return };
    for e in dir.flatten() {
        if !e.file_name().to_string_lossy().ends_with(".pw.toml") {
            continue;
        }
        let Some(t) = std::fs::read_to_string(e.path()).ok().and_then(|s| toml::from_str::<toml::Table>(&s).ok()) else { continue };
        let file = t.get("filename").and_then(|v| v.as_str()).unwrap_or_default().to_string();
        let Some(update) = t.get("update").and_then(|u| u.as_table()) else { continue };
        let text = |v: Option<&toml::Value>| v.map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_string)).unwrap_or_default();
        if let Some(m) = update.get("modrinth").and_then(|m| m.as_table()) {
            f.origin(&file, "modrinth", text(m.get("mod-id")), text(m.get("version")));
        } else if let Some(c) = update.get("curseforge").and_then(|m| m.as_table()) {
            f.origin(&file, "curseforge", text(c.get("project-id")), text(c.get("file-id")));
        }
    }
}

pub fn settings(root: &Path) -> GlobalSettings {
    let cfg = config(root);
    let (kept, mut left) = privacy::safe_jvm_args(privacy::split_args(cfg.get("JvmArgs").unwrap_or_default()));
    let (memory, jvm_args) = privacy::split_memory(kept);
    left.extend(["PreLaunchCommand", "WrapperCommand", "PostExitCommand"].iter().filter(|k| cfg.get(k).is_some()).map(|k| k.to_string()));
    GlobalSettings {
        min_mb: cfg.number("MinMemAlloc").or(memory.map(|m| m.0)),
        max_mb: cfg.number("MaxMemAlloc").or(memory.map(|m| m.1)),
        width: cfg.number("MinecraftWinWidth"),
        height: cfg.number("MinecraftWinHeight"),
        fullscreen: None,
        jvm_args,
        left_out: left,
        applied: false,
    }
}
