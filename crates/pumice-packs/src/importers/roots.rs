//! Finding launchers. Only directory listings and small text files, so that it stays quick.

use super::{DetectedLauncher, Launcher, launchers, prism};
use crate::stage::par_map;
use pumice_base::prelude::*;

/// Folders of this computer where launchers put things.
#[derive(Debug, Clone, Default)]
pub struct Env {
    pub home: PathBuf,
    /// Roaming, Application Support or `~/.local/share`.
    pub data: PathBuf,
    /// Roaming, Application Support or `~/.config`.
    pub config: PathBuf,
    /// Local app data on Windows.
    pub local: PathBuf,
    pub documents: PathBuf,
    /// Folders named by environment variables of the launchers themselves.
    pub named: Vec<(Launcher, PathBuf)>,
}

impl Env {
    pub fn system() -> Self {
        let Some(b) = directories::BaseDirs::new() else { return Self::default() };
        let documents = directories::UserDirs::new().and_then(|u| u.document_dir().map(Path::to_path_buf));
        let var = |n: &str, l| std::env::var_os(n).map(|v| (l, PathBuf::from(v)));
        Self {
            home: b.home_dir().to_path_buf(),
            data: b.data_dir().to_path_buf(),
            config: b.config_dir().to_path_buf(),
            local: b.data_local_dir().to_path_buf(),
            documents: documents.unwrap_or_else(|| b.home_dir().join("Documents")),
            named: [var("PRISMLAUNCHER_DATA_DIR", Launcher::Prism), var("THESEUS_CONFIG_DIR", Launcher::ModrinthApp)]
                .into_iter()
                .flatten()
                .collect(),
        }
    }

    /// Every folder inside one, for tests.
    pub fn at(root: &Path) -> Self {
        let d = |n: &str| root.join(n);
        Self { home: d("home"), data: d("data"), config: d("data"), local: d("local"), documents: d("documents"), named: vec![] }
    }
}

/// Which launcher keeps its things in this folder.
pub fn identify(dir: &Path) -> Option<Launcher> {
    use Launcher::*;
    let has = |n: &str| dir.join(n).exists();
    let name = dir.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    Some(match () {
        _ if has("prismlauncher.cfg") => Prism,
        _ if has("polymc.cfg") => Polymc,
        _ if has("multimc.cfg") => Multimc,
        _ if prism::fork_config(dir).is_some() => PrismFork,
        _ if has("app.db") && has("profiles") => ModrinthApp,
        _ if has("configs/ATLauncher.json") || (has("instances") && has("configs") && name.contains("atlauncher")) => Atlauncher,
        _ if has("data/instances") || has("runtime_path_override") || has("gdl_conf.db") => Gdlauncher,
        _ if name == "gdlauncher_next" && (has("instances") || has("override.data")) => GdlauncherLegacy,
        _ if has("info_v1.json") => return None,
        _ if name.contains("pandora") && has("instances") => Pandora,
        _ if has("Instances") && launchers::has_child_with(&dir.join("Instances"), "minecraftinstance.json") => Curseforge,
        _ if launchers::has_child_with(dir, "minecraftinstance.json") => Curseforge,
        _ if has("installedPacks") => Technic,
        _ if has("storage/settings.json") || name == ".ftba" && has("instances") => Ftb,
        _ if name.contains("lunarclient") => Lunar,
        _ if name == ".feather" => Feather,
        _ if name == ".dawn" => Dawn,
        _ if name == "horizon-launcher" && has("instances.json") => Horizon,
        _ if has("instances.json") && (has("root") || name.contains("xmcl")) => Xmcl,
        _ if has("launcher_profiles.json") || has("launcher_profiles_microsoft_store.json") => Official,
        // Launchers without files of their own work inside the game's folder.
        _ if matches!(name.as_str(), ".minecraft" | "minecraft") && (has("versions") || has("saves")) => Official,
        _ => return None,
    })
}

fn candidates(e: &Env) -> Vec<PathBuf> {
    let (h, d, c, l) = (&e.home, &e.data, &e.config, &e.local);
    let mut v: Vec<PathBuf> = e.named.iter().map(|(_, p)| p.clone()).collect();
    v.extend([
        d.join("ModrinthApp"),
        d.join("ATLauncher"),
        d.join("atlauncher"),
        c.join("gdlauncher_next"),
        d.join("gdlauncher_carbon"),
        h.join("curseforge/minecraft"),
        e.documents.join("curseforge/minecraft"),
        c.join("xmcl"),
        l.join(".ftba"),
        d.join(".ftba"),
        h.join(".ftba"),
        d.join(".technic"),
        d.join("technic"),
        h.join(".technic"),
        d.join("PandoraLauncher"),
        d.join(".minecraft"),
        d.join("minecraft"),
        h.join(".minecraft"),
        h.join(".lunarclient"),
        d.join(".feather"),
        h.join(".feather"),
        h.join(".dawn"),
        d.join("horizon-launcher"),
        // Portable by design, so these are guesses.
        h.join("MultiMC"),
        h.join("Desktop/MultiMC"),
        h.join("Downloads/MultiMC"),
        d.join("multimc"),
        h.join(".var/app/org.prismlauncher.PrismLauncher/data/PrismLauncher"),
        h.join(".var/app/com.modrinth.ModrinthApp/data/ModrinthApp"),
        h.join(".var/app/com.mojang.Minecraft/.minecraft"),
        h.join(".var/app/com.atlauncher.ATLauncher/data"),
        h.join(".var/app/app.xmcl.voxelum/config/xmcl"),
        h.join("snap/minecraft-launcher/current/.minecraft"),
    ]);
    if cfg!(windows) && *h != PathBuf::new() && !cfg!(test) {
        v.extend(["C:/MultiMC", "C:/Program Files/MultiMC", "C:/ATLauncher"].map(PathBuf::from));
    }
    // Prism and everything made from it: `<name>/<name>.cfg`.
    for base in [d, h] {
        let Ok(dir) = std::fs::read_dir(base) else { continue };
        v.extend(
            dir.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).filter(|p| prism::fork_config(p).is_some()),
        );
    }
    v
}

pub fn detect(e: &Env, only: Option<&Path>) -> Vec<DetectedLauncher> {
    let dirs = match only {
        // People choose the instances folder as often as the one above it.
        Some(p) => [Some(p), p.parent(), p.parent().and_then(Path::parent)].into_iter().flatten().map(Path::to_path_buf).collect(),
        None => candidates(e),
    };
    let mut found: Vec<DetectedLauncher> = par_map(&dirs, |dir| {
        if !dir.is_dir() {
            return None;
        }
        let named = e.named.iter().find(|(_, p)| p == dir).map(|(l, _)| *l);
        let launcher = identify(dir).or(named)?;
        let name = match launcher {
            Launcher::PrismFork => dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            l => l.title().to_string(),
        };
        let note = (launcher == Launcher::Dawn)
            .then(|| text!("importers.dawn", "Dawn does not document how it stores instances. Export a .mrpack from it and install that."));
        Some(DetectedLauncher { launcher, name, instances: count(launcher, dir), path: dir.clone(), note })
    })
    .into_iter()
    .flatten()
    .collect();
    if only.is_some() {
        // The nearest folder that is a launcher.
        found.truncate(1);
    }
    let mut seen = std::collections::HashSet::new();
    found.retain(|f| seen.insert(std::fs::canonicalize(&f.path).unwrap_or(f.path.clone())));
    found.sort_by(|a, b| b.instances.cmp(&a.instances).then(a.launcher.cmp(&b.launcher)));
    found
}

fn count(l: Launcher, root: &Path) -> u32 {
    use Launcher::*;
    let with = |dir: PathBuf, file: &str| super::count(&dir, |p| p.join(file).is_file());
    match l {
        Prism | Multimc | Polymc | PrismFork => prism::instance_dirs(root).into_iter().map(|d| with(d, "instance.cfg")).sum(),
        Atlauncher => with(root.join("instances"), "instance.json"),
        GdlauncherLegacy => with(launchers::gdl_legacy_data(root).join("instances"), "config.json"),
        Gdlauncher => with(launchers::gdl_data(root).join("instances"), "instance.json"),
        ModrinthApp => super::count(&root.join("profiles"), |p| p.is_dir()),
        Curseforge => with(launchers::curse_dir(root), "minecraftinstance.json"),
        Official => launchers::official(root).map(|v| v.len() as u32).unwrap_or(0),
        Xmcl => launchers::xmcl_dirs(root).len() as u32,
        Ftb => with(launchers::ftb_dir(root), "instance.json"),
        Technic => launchers::technic(root).map(|v| v.len() as u32).unwrap_or(0),
        Pandora => with(root.join("instances"), "info_v1.json"),
        Lunar => launchers::lunar(root).map(|v| v.len() as u32).unwrap_or(0),
        Feather => launchers::feather(root).map(|v| v.len() as u32).unwrap_or(0),
        Dawn => 0,
        Horizon => launchers::horizon(root).map(|v| v.len() as u32).unwrap_or(0),
    }
}
