//! Archives without a manifest: a zipped game folder, or an ATLauncher instance.

use crate::model::*;
use crate::util::is_mc;
use pumice_base::instance::{Loader, LoaderKind};
use pumice_base::prelude::*;
use pumice_base::zipx::{self, FileArchive};
use std::collections::BTreeMap;

const MARKS: &[&str] =
    &["mods/", "config/", "saves/", "resourcepacks/", "shaderpacks/", "options.txt", "versions/", "kubejs/", "defaultconfigs/"];

/// Find the game folder inside: at the root, or one or two folders down.
fn game_root(names: &[String]) -> Option<String> {
    let mut score: BTreeMap<&str, u32> = BTreeMap::new();
    for n in names {
        for m in MARKS {
            for (at, _) in n.match_indices(m) {
                let root = &n[..at];
                if (root.is_empty() || root.ends_with('/')) && root.matches('/').count() <= 2 {
                    // `mods/` anywhere counts more than a stray `config/` inside a mod's data.
                    *score.entry(root).or_default() |= 1 << MARKS.iter().position(|x| x == m).unwrap_or(0);
                }
            }
        }
    }
    score.into_iter().max_by_key(|(r, s)| (s.count_ones(), std::cmp::Reverse(r.matches('/').count()))).map(|(r, _)| r.to_string())
}

pub fn read(zip: &mut FileArchive, names: &[String], stem: &str) -> Result<Pack> {
    let root = game_root(names).ok_or_else(|| {
        Error::unsupported("This archive is not a modpack this launcher knows")
            .hint("Use a .mrpack, a CurseForge zip, an exported instance or a zipped game folder.")
    })?;
    let mut p = Pack::new(PackFormat::Folder, stem.trim());
    if p.name.is_empty() {
        p.name = "Imported folder".into();
    }
    let (mc, kind) = guess(zip, names, &root);
    p.mc_version = mc.unwrap_or_default();
    p.loader = kind.map(|kind| Loader { kind, version: String::new() });
    p.warnings.push(text!("packs.warn.guessed", "The archive does not say which versions it needs, so check the guess before installing"));
    p.exclude = [
        "versions/**",
        "assets/**",
        "libraries/**",
        "runtime/**",
        "bin/**",
        "launcher_*",
        "minecraftinstance.json",
        "instance.json",
        "*.bat",
        "*.sh",
        "*.exe",
    ]
    .map(String::from)
    .to_vec();
    p.layers = vec![root];
    Ok(p)
}

/// Read the versions off the names of the mods, and the loader from inside a few of them.
fn guess(zip: &mut FileArchive, names: &[String], root: &str) -> (Option<String>, Option<LoaderKind>) {
    let mods: Vec<&String> =
        names.iter().filter(|n| n.strip_prefix(root).is_some_and(|r| r.starts_with("mods/")) && n.ends_with(".jar")).collect();
    let mut votes: BTreeMap<String, u32> = BTreeMap::new();
    for m in &mods {
        let file = m.rsplit('/').next().unwrap_or(m).trim_end_matches(".jar");
        for word in file.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
            let word = word.trim_matches('.');
            if is_mc(word) && word.split('.').nth(1).and_then(|m| m.parse::<u32>().ok()).is_some_and(|m| m >= 7 || !word.starts_with("1."))
            {
                *votes.entry(word.to_string()).or_default() += 1;
            }
        }
    }
    let mc = votes.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(a.0.len().cmp(&b.0.len()))).map(|(v, _)| v);
    let mut loaders: BTreeMap<&str, u32> = BTreeMap::new();
    for m in mods.iter().take(12) {
        let Ok(Some(bytes)) = zipx::read_entry(zip, m) else { continue };
        let Ok(jar) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else { continue };
        for (mark, id) in [
            ("META-INF/neoforge.mods.toml", "neoforge"),
            ("META-INF/mods.toml", "forge"),
            ("mcmod.info", "forge"),
            ("quilt.mod.json", "quilt"),
            ("fabric.mod.json", "fabric"),
        ] {
            if jar.file_names().any(|n| n.is_ok_and(|n| n == mark)) {
                *loaders.entry(id).or_default() += 1;
            }
        }
    }
    let kind = loaders.into_iter().max_by_key(|(_, n)| *n).and_then(|(id, _)| LoaderKind::parse(id));
    (mc, kind)
}

/// The part of ATLauncher's `instance.json` that describes the instance.
#[derive(Debug, Deserialize)]
pub struct AtlInstance {
    pub id: String,
    pub launcher: AtlLauncher,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AtlLauncher {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub pack: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub loader_version: Option<AtlLoader>,
    #[serde(default)]
    pub maximum_memory: Option<u32>,
    #[serde(default)]
    pub java_path: Option<String>,
    #[serde(default)]
    pub java_arguments: Option<String>,
    /// A date in text, or what older versions wrote.
    #[serde(default)]
    pub last_played: Option<Value>,
    #[serde(default)]
    pub num_plays: Option<u32>,
    #[serde(default)]
    pub enable_commands: Option<bool>,
    #[serde(default)]
    pub pre_launch_command: Option<String>,
    #[serde(default)]
    pub wrapper_command: Option<String>,
    #[serde(default)]
    pub post_exit_command: Option<String>,
    #[serde(default)]
    pub modrinth_project: Option<Value>,
    #[serde(default)]
    pub modrinth_version: Option<Value>,
    #[serde(default)]
    pub curse_forge_project: Option<Value>,
    #[serde(default)]
    pub curse_forge_file: Option<Value>,
    #[serde(default)]
    pub mods: Vec<Value>,
}

#[derive(Debug, Deserialize)]
pub struct AtlLoader {
    #[serde(default)]
    pub version: String,
    #[serde(default, rename = "type")]
    pub kind: String,
}

pub fn read_atlauncher(zip: &mut FileArchive, _names: &[String], root: &str) -> Result<Option<Pack>> {
    let Ok(Some(i)) = zipx::read_json::<_, AtlInstance>(zip, &format!("{root}instance.json")) else { return Ok(None) };
    let mut p = Pack::new(PackFormat::Atlauncher, if i.launcher.name.is_empty() { "ATLauncher instance".into() } else { i.launcher.name });
    p.version = i.launcher.version;
    p.link.version = p.version.clone();
    p.loader = i.launcher.loader_version.and_then(|l| Some(crate::util::loader(LoaderKind::parse(&l.kind)?, &i.id, &l.version)));
    p.mc_version = i.id;
    p.exclude = ["instance.json", "instance.png", "disabledmods/**", "bin/**"].map(String::from).to_vec();
    p.layers = vec![root.to_string()];
    p.icon = zipx::read_entry(zip, &format!("{root}instance.png"))?.map(|b| ("png".into(), b));
    Ok(Some(p))
}
