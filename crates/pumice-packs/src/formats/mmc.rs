//! Instances of Prism, MultiMC and their relatives: `instance.cfg` and `mmc-pack.json`.

use crate::model::*;
use crate::privacy::{safe_jvm_args, split_args, split_memory};
use pumice_base::instance::{Loader, LoaderKind};
use pumice_base::prelude::*;
use pumice_base::zipx::{self, FileArchive};
use std::collections::HashMap;

/// An INI file with one section, or none in old MultiMC files.
#[derive(Debug, Default, Clone)]
pub struct Cfg(HashMap<String, String>);

impl Cfg {
    pub fn parse(text: &str) -> Self {
        let text = text.trim_start_matches('\u{feff}');
        // Files written by Qt say so; older ones escape differently.
        let qt = text.lines().any(|l| l.trim().eq_ignore_ascii_case("[general]"));
        let mut map = HashMap::new();
        let mut inside = true;
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                inside = line.eq_ignore_ascii_case("[general]");
                continue;
            }
            if !inside || line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_string(), unescape(v.trim(), qt));
            }
        }
        Self(map)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str).filter(|v| !v.is_empty())
    }
    pub fn flag(&self, key: &str) -> bool {
        self.get(key).is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1")
    }
    pub fn number<T: std::str::FromStr>(&self, key: &str) -> Option<T> {
        self.get(key)?.parse().ok()
    }
}

fn unescape(v: &str, qt: bool) -> String {
    let v = if qt && v.len() >= 2 && v.starts_with('"') && v.ends_with('"') { &v[1..v.len() - 1] } else { v };
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('x') if qt => {
                let mut hex = String::new();
                while hex.len() < 4 && it.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                    hex.extend(it.next());
                }
                out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
            }
            Some(c @ ('\\' | '"' | '#' | ';' | '=')) => out.push(c),
            // A Windows path written without escapes.
            Some(c) => out.extend(['\\', c]),
            None => out.push('\\'),
        }
    }
    out
}

#[derive(Debug, Deserialize)]
pub struct Components {
    #[serde(default)]
    pub components: Vec<Component>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub uid: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub cached_version: Option<String>,
    #[serde(default)]
    pub disabled: bool,
}

/// `(minecraft, loader, components we cannot reproduce)`
pub fn versions(cfg: &Cfg, pack: Option<&Components>) -> (String, Option<Loader>, Vec<String>) {
    let mut mc = String::new();
    let mut loader = None;
    let mut other = vec![];
    if let Some(pack) = pack {
        let version = |c: &Component| c.version.clone().or(c.cached_version.clone()).unwrap_or_default();
        if let Some(c) = pack.components.iter().find(|c| c.uid == "net.minecraft") {
            mc = version(c);
        }
        for c in pack.components.iter().filter(|c| !c.disabled) {
            let kind = match c.uid.as_str() {
                "net.minecraft" | "org.lwjgl" | "org.lwjgl3" | "net.fabricmc.intermediary" | "org.quiltmc.hashed" => continue,
                "net.fabricmc.fabric-loader" => LoaderKind::Fabric,
                "org.quiltmc.quilt-loader" => LoaderKind::Quilt,
                "net.neoforged" => LoaderKind::Neoforge,
                "net.minecraftforge" => LoaderKind::Forge,
                u if u.contains(".java") => continue,
                u => {
                    other.push(u.to_string());
                    continue;
                }
            };
            loader = Some(crate::util::loader(kind, &mc, &version(c)));
        }
    } else {
        // Before components existed.
        mc = cfg.get("IntendedVersion").or(cfg.get("MinecraftVersion")).unwrap_or_default().to_string();
        loader = cfg.get("ForgeVersion").map(|v| crate::util::loader(LoaderKind::Forge, &mc, v));
    }
    (mc, loader, other)
}

/// Settings that apply, which is only those whose override switch is on. Also returns the names of
/// what was left out because it runs programs.
pub fn setup(cfg: &Cfg) -> (Setup, Vec<String>) {
    let mut s = Setup { notes: cfg.get("notes").unwrap_or_default().to_string(), ..Default::default() };
    let mut left = vec![];
    if cfg.flag("OverrideMemory")
        && let Some(max) = cfg.number("MaxMemAlloc")
    {
        s.memory = Some((cfg.number("MinMemAlloc").unwrap_or(512).min(max), max));
    }
    if cfg.flag("OverrideJavaArgs") || cfg.flag("OverrideJava") {
        let (kept, refused) = safe_jvm_args(split_args(cfg.get("JvmArgs").unwrap_or_default()));
        let (memory, kept) = split_memory(kept);
        s.memory = s.memory.or(memory);
        s.jvm_args = kept;
        left.extend(refused);
    }
    if cfg.flag("OverrideWindow") {
        (s.width, s.height) = (cfg.number("MinecraftWinWidth"), cfg.number("MinecraftWinHeight"));
    }
    if cfg.flag("OverrideCommands") {
        left.extend(
            ["PreLaunchCommand", "WrapperCommand", "PostExitCommand"].iter().filter(|k| cfg.get(k).is_some()).map(|k| k.to_string()),
        );
    }
    (s, left)
}

/// The project and version a managed instance follows.
pub fn link(cfg: &Cfg, name: &str) -> Option<pumice_base::instance::PackLink> {
    if !cfg.flag("ManagedPack") {
        return None;
    }
    let provider = match cfg.get("ManagedPackType")? {
        "modrinth" => "modrinth",
        "flame" => "curseforge",
        _ => return None,
    };
    Some(pumice_base::instance::PackLink {
        provider: provider.into(),
        project_id: Some(cfg.get("ManagedPackID")?.to_string()),
        version_id: cfg.get("ManagedPackVersionID").map(str::to_string),
        name: cfg.get("ManagedPackName").unwrap_or(name).to_string(),
        version: cfg.get("ManagedPackVersionName").map(str::to_string),
        follow_url: None,
    })
}

pub fn left_out(names: &[String]) -> Option<Text> {
    (!names.is_empty()).then(|| text!("packs.warn.commands", "Left out because they can run programs: {list}", list = names.join(", ")))
}

pub fn read_zip(zip: &mut FileArchive, root: &str, stem: &str) -> Result<Pack> {
    let cfg = match zipx::read_entry(zip, &format!("{root}instance.cfg"))? {
        Some(b) => Cfg::parse(&String::from_utf8_lossy(&b)),
        None => Cfg::default(),
    };
    let components: Option<Components> = zipx::read_json(zip, &format!("{root}mmc-pack.json"))?;
    let folder = root.trim_end_matches('/').rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(stem);
    let mut p = Pack::new(PackFormat::Multimc, cfg.get("name").unwrap_or(folder));
    let (mc, loader, other) = versions(&cfg, components.as_ref());
    (p.mc_version, p.loader) = (mc, loader);
    let (setup, left) = setup(&cfg);
    p.setup = setup;
    p.warnings.extend(left_out(&left));
    if !other.is_empty() {
        p.warnings.push(text!(
            "packs.warn.components",
            "These parts of the instance cannot be reproduced: {list}",
            list = other.join(", ")
        ));
    }
    let names: Vec<String> = zip.file_names().filter_map(|n| n.ok().map(|n| n.replace('\\', "/"))).collect();
    if names.iter().any(|n| n.starts_with(&format!("{root}patches/"))) {
        p.warnings.push(text!("packs.warn.patches", "The instance has hand-edited version files, which are not used"));
    }
    // `.minecraft` counts only when there is no `minecraft`.
    let plain = format!("{root}minecraft/");
    p.layers = vec![if names.iter().any(|n| n.starts_with(&plain)) { plain } else { format!("{root}.minecraft/") }];
    if let Some(l) = link(&cfg, &p.name) {
        p.link = l;
    }
    if let Some(key) = cfg.get("iconKey").filter(|k| !k.contains(['/', '\\'])) {
        for ext in ["png", "jpg", "jpeg", "webp", "gif"] {
            if let Some(b) = zipx::read_entry(zip, &format!("{root}{key}.{ext}"))?.filter(|b| b.len() < 4 << 20) {
                p.icon = Some((ext.into(), b));
                break;
            }
        }
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_dialects() {
        let qt = Cfg::parse("[General]\nConfigVersion=1.3\nname=\"A; B\"\nnotes=\"one\\ntwo \\x263a\"\nJavaPath=C:/x\n[Other]\nname=no\n");
        assert_eq!((qt.get("name"), qt.get("notes")), (Some("A; B"), Some("one\ntwo ☺")));
        let old = Cfg::parse(
            "name=Old\\# one\nnotes=a\\nb\nIntendedVersion=1.7.10\nForgeVersion=10.13.4.1614\nOverrideMemory=true\nMaxMemAlloc=2048\n",
        );
        assert_eq!((old.get("name"), old.get("notes")), (Some("Old# one"), Some("a\nb")));
        let (mc, l, _) = versions(&old, None);
        assert_eq!((mc.as_str(), l.unwrap().version.as_str()), ("1.7.10", "10.13.4.1614"));
        assert_eq!(setup(&old).0.memory, Some((512, 2048)));
    }

    #[test]
    fn overrides_need_their_switch() {
        let c = Cfg::parse("[General]\nMaxMemAlloc=9999\nJvmArgs=-Dx=1\nOverrideCommands=true\nPreLaunchCommand=calc.exe\n");
        let (s, left) = setup(&c);
        assert_eq!((s.memory, s.jvm_args.len()), (None, 0));
        assert_eq!(left, ["PreLaunchCommand"], "commands are named, never kept");
    }
}
