//! `importers.*`: bringing instances over from other launchers.
//!
//! Three rules hold everywhere: nothing of the other launcher is ever changed, files that hold
//! logins are never opened, and nothing that runs a program is taken over silently.
//! On-disk formats: docs/research/importers.md.

mod copy;
mod history;
mod launchers;
mod modrinth;
mod prism;
mod roots;
mod run;

#[cfg(test)]
mod tests;

pub use history::{ImportRecord, ImportedInstance, UndoParams, UndoResult};
pub use roots::Env;
pub use run::{ImportMode, ImportOutcome, ImportParams, ImportResult};

use crate::model::Setup;
use crate::privacy;
use base64::{Engine, engine::general_purpose::STANDARD};
use pumice_base::content::DISABLED;
use pumice_base::instance::{Loader, PackLink};
use pumice_base::prelude::*;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Launcher {
    Prism,
    Multimc,
    Polymc,
    /// Another launcher built from Prism, PolyMC or MultiMC.
    PrismFork,
    Atlauncher,
    /// GDLauncher 1.x.
    GdlauncherLegacy,
    /// GDLauncher 2.x, "Carbon".
    Gdlauncher,
    ModrinthApp,
    Curseforge,
    /// Mojang's own launcher, and launchers that keep each version in its own folder there.
    Official,
    Xmcl,
    Ftb,
    Technic,
    Pandora,
    /// Mods added to Lunar Client. Its own files are never copied.
    Lunar,
    Feather,
    Dawn,
    /// Horizon launcher: names and play time only, there are no mods.
    Horizon,
}

impl Launcher {
    pub fn title(self) -> &'static str {
        match self {
            Self::Prism => "Prism Launcher",
            Self::Multimc => "MultiMC",
            Self::Polymc => "PolyMC",
            Self::PrismFork => "Prism Launcher fork",
            Self::Atlauncher => "ATLauncher",
            Self::GdlauncherLegacy => "GDLauncher (legacy)",
            Self::Gdlauncher => "GDLauncher",
            Self::ModrinthApp => "Modrinth App",
            Self::Curseforge => "CurseForge",
            Self::Official => "Minecraft Launcher",
            Self::Xmcl => "X Minecraft Launcher",
            Self::Ftb => "FTB App",
            Self::Technic => "Technic Launcher",
            Self::Pandora => "Pandora",
            Self::Lunar => "Lunar Client",
            Self::Feather => "Feather Client",
            Self::Dawn => "Dawn",
            Self::Horizon => "Horizon",
        }
    }

    fn id(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Icon {
    File(PathBuf),
    Bytes(String, Vec<u8>),
}

impl Icon {
    /// Extension and bytes of a picture small enough to be one.
    pub fn read(&self) -> Option<(String, Vec<u8>)> {
        match self {
            Icon::Bytes(e, b) => Some((e.clone(), b.clone())),
            Icon::File(p) => {
                let ext = p.extension()?.to_str()?.to_ascii_lowercase();
                let known = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif");
                (known && std::fs::metadata(p).ok()?.len() < 4 << 20).then(|| Some((ext, std::fs::read(p).ok()?)))?
            }
        }
    }
}

/// An instance of another launcher, as its files describe it.
#[derive(Debug, Clone)]
pub struct Found {
    /// Stable inside the launcher: usually the folder name.
    pub id: String,
    pub name: String,
    /// Empty when it could not be worked out.
    pub mc_version: String,
    pub loader: Option<Loader>,
    /// Folders to copy, and where in the game folder each one goes.
    pub sources: Vec<(PathBuf, String)>,
    /// Paths of a source that belong to the launcher, not to the game. Globs.
    pub exclude: Vec<String>,
    /// Files in these target folders are switched off.
    pub disabled: Vec<PathBuf>,
    pub icon: Option<Icon>,
    pub notes: String,
    pub group: Option<String>,
    pub created: Option<i64>,
    pub last_played: Option<i64>,
    pub play_secs: u64,
    pub launches: u32,
    pub setup: Setup,
    pub java: Option<PathBuf>,
    pub pack: Option<PackLink>,
    /// Lower-case file name to `(provider, project, version)`, where the launcher wrote it down.
    pub origins: HashMap<String, (String, String, String)>,
    pub warnings: Vec<Text>,
}

impl Found {
    pub fn new(id: impl Into<String>, name: impl Into<String>, game: PathBuf) -> Self {
        let id = id.into();
        let name = name.into();
        Self {
            name: if name.trim().is_empty() { id.clone() } else { name },
            id,
            mc_version: String::new(),
            loader: None,
            sources: vec![(game, String::new())],
            exclude: vec![],
            disabled: vec![],
            icon: None,
            notes: String::new(),
            group: None,
            created: None,
            last_played: None,
            play_secs: 0,
            launches: 0,
            setup: Setup::default(),
            java: None,
            pack: None,
            origins: HashMap::new(),
            warnings: vec![],
        }
    }

    fn origin(&mut self, file: &str, provider: &str, project: String, version: String) {
        if !file.is_empty() && !project.is_empty() && project != "0" && !version.is_empty() && version != "0" {
            let file = file.to_ascii_lowercase();
            let file = file.strip_suffix(DISABLED).unwrap_or(&file).to_string();
            self.origins.entry(file).or_insert((provider.into(), project, version));
        }
    }

    /// Arguments written by hand: memory is taken out, and what can run programs stays behind.
    fn jvm_args(&mut self, args: Vec<String>) {
        let (kept, refused) = privacy::safe_jvm_args(args);
        let (memory, kept) = privacy::split_memory(kept);
        self.setup.memory = self.setup.memory.or(memory);
        self.setup.jvm_args = kept;
        self.warnings.extend(crate::formats::mmc::left_out(&refused));
    }

    fn commands(&mut self, list: &[(&str, bool)]) {
        let used: Vec<String> = list.iter().filter(|(_, on)| *on).map(|(n, _)| n.to_string()).collect();
        self.warnings.extend(crate::formats::mmc::left_out(&used));
    }
}

/// How an instance remembers where it came from.
fn origin_key(l: Launcher, root: &Path, id: &str) -> String {
    format!("{}:{}#{id}", l.id(), root.display())
}

/// Read every instance of a launcher. Blocking.
fn list(ctx: &Ctx, l: Launcher, root: &Path) -> Result<Vec<Found>> {
    match l {
        Launcher::Prism | Launcher::Multimc | Launcher::Polymc | Launcher::PrismFork => prism::list(root),
        Launcher::Atlauncher => launchers::atlauncher(root),
        Launcher::GdlauncherLegacy => launchers::gdlauncher_legacy(root),
        Launcher::Gdlauncher => launchers::gdlauncher(ctx, root),
        Launcher::ModrinthApp => modrinth::list(ctx, root),
        Launcher::Curseforge => launchers::curseforge(root),
        Launcher::Official => launchers::official(root),
        Launcher::Xmcl => launchers::xmcl(root),
        Launcher::Ftb => launchers::ftb(root),
        Launcher::Technic => launchers::technic(root),
        Launcher::Pandora => launchers::pandora(root),
        Launcher::Lunar => launchers::lunar(root),
        Launcher::Feather => launchers::feather(root),
        Launcher::Dawn => Ok(vec![]),
        Launcher::Horizon => launchers::horizon(root),
    }
}

// ---------------------------------------------------------------- importers.detect

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(default)]
pub struct DetectParams {
    /// Look only in this folder, chosen by the user. Portable launchers can be anywhere.
    pub path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DetectedLauncher {
    pub launcher: Launcher,
    pub name: String,
    pub path: PathBuf,
    pub instances: u32,
    /// What to do when there is nothing to import from it here.
    pub note: Option<Text>,
}

pub async fn detect(ctx: &Ctx, p: DetectParams) -> Result<Vec<DetectedLauncher>> {
    let env = ctx.ext_with(Env::system);
    fsx::blocking(move || Ok(roots::detect(&env, p.path.as_deref()))).await
}

fn root_of(ctx: &Ctx, l: Launcher, path: Option<PathBuf>) -> Result<PathBuf> {
    let env = ctx.ext_with(Env::system);
    let found = roots::detect(&env, path.as_deref());
    match (path, found.into_iter().find(|d| d.launcher == l)) {
        (_, Some(d)) => Ok(d.path),
        (Some(p), None) => Err(Error::not_found(format!("{} does not belong to {}", p.display(), l.title()))
            .hint("Choose the folder that holds its settings.")),
        (None, None) => Err(Error::not_found(format!("{} was not found on this computer", l.title())).hint("Choose its folder by hand.")),
    }
}

// ---------------------------------------------------------------- importers.scan

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ScanParams {
    pub launcher: Launcher,
    /// Folder of the launcher, from `importers.detect`.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Measure the size of each instance, which takes longer.
    #[serde(default = "crate::share::yes")]
    pub sizes: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SourceInstance {
    /// Pass this to `importers.run`.
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    /// Null when it could not be worked out; such an instance cannot be imported.
    pub mc_version: Option<String>,
    pub loader: Option<Loader>,
    /// Bytes that would be copied, without logs, caches and the like.
    pub size: Option<u64>,
    pub mods: u32,
    pub worlds: u32,
    pub last_played: Option<i64>,
    pub play_time_secs: u64,
    /// Small picture as a `data:` address.
    pub icon: Option<String>,
    pub notes: String,
    pub group: Option<String>,
    pub pack: Option<PackLink>,
    /// Id of the instance here, when it was imported before.
    pub imported: Option<String>,
    /// Other instances that use the same game folder. Its worlds are copied only once.
    pub shares_with: Vec<String>,
    pub warnings: Vec<Text>,
}

pub async fn scan(ctx: &Ctx, p: ScanParams) -> Result<Vec<SourceInstance>> {
    let c = ctx.clone();
    fsx::blocking(move || {
        let root = root_of(&c, p.launcher, p.path)?;
        let all = list(&c, p.launcher, &root)?;
        let ours = c.instances.list();
        let folders: Vec<(String, PathBuf)> =
            all.iter().map(|f| (f.id.clone(), f.sources.first().map(|s| s.0.clone()).unwrap_or_default())).collect();
        Ok(crate::stage::par_map(&all, |f| {
            let game = f.sources.first().map(|s| s.0.clone()).unwrap_or_default();
            let here = origin_key(p.launcher, &root, &f.id);
            SourceInstance {
                id: f.id.clone(),
                name: f.name.clone(),
                mc_version: Some(f.mc_version.clone()).filter(|v| !v.is_empty()),
                loader: f.loader.clone(),
                size: p.sizes.then(|| copy::plan(f, true).map(|l| l.iter().map(|e| e.size).sum()).unwrap_or(0)),
                mods: f.sources.iter().map(|(dir, to)| count_mods(&if to == "mods" { dir.clone() } else { dir.join("mods") })).sum(),
                worlds: count(&game.join("saves"), |p| p.join("level.dat").is_file()),
                last_played: f.last_played,
                play_time_secs: f.play_secs,
                icon: f.icon.as_ref().and_then(Icon::read).filter(|(_, b)| b.len() <= 256 * 1024).map(|(ext, b)| {
                    let mime = if ext == "jpg" { "jpeg".to_string() } else { ext };
                    format!("data:image/{mime};base64,{}", STANDARD.encode(b))
                }),
                notes: f.notes.clone(),
                group: f.group.clone(),
                pack: f.pack.clone(),
                imported: ours.iter().find(|i| i.imported_from.as_deref() == Some(&here)).map(|i| i.id.clone()),
                shares_with: folders
                    .iter()
                    .filter(|(id, g)| *id != f.id && !game.as_os_str().is_empty() && *g == game)
                    .map(|(id, _)| id.clone())
                    .collect(),
                warnings: f.warnings.clone(),
                path: game,
            }
        }))
    })
    .await
}

fn count(dir: &Path, keep: impl Fn(&Path) -> bool) -> u32 {
    std::fs::read_dir(dir).map(|d| d.flatten().filter(|e| keep(&e.path())).count() as u32).unwrap_or(0)
}

fn count_mods(dir: &Path) -> u32 {
    count(dir, |p| {
        let n = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        n.strip_suffix(DISABLED).unwrap_or(&n).ends_with(".jar")
    })
}

// ---------------------------------------------------------------- importers.settings

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct SettingsParams {
    pub launcher: Launcher,
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Save them as this launcher's defaults. Without it they are only shown.
    #[serde(default)]
    pub apply: bool,
}

/// Defaults another launcher uses for every instance. Null where it has none.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GlobalSettings {
    pub min_mb: Option<u32>,
    pub max_mb: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fullscreen: Option<bool>,
    pub jvm_args: Vec<String>,
    /// Things that were seen and left behind because they can run programs.
    pub left_out: Vec<String>,
    pub applied: bool,
}

pub async fn settings(ctx: &Ctx, p: SettingsParams) -> Result<GlobalSettings> {
    let c = ctx.clone();
    let (root, mut g) = fsx::blocking(move || {
        let root = root_of(&c, p.launcher, p.path)?;
        let g = match p.launcher {
            Launcher::Prism | Launcher::Multimc | Launcher::Polymc | Launcher::PrismFork => prism::settings(&root),
            Launcher::ModrinthApp => modrinth::settings(&c, &root)?,
            Launcher::Atlauncher => launchers::atlauncher_settings(&root),
            Launcher::Lunar => launchers::lunar_settings(&root),
            _ => GlobalSettings::default(),
        };
        Ok((root, g))
    })
    .await?;
    if p.apply {
        history::apply_settings(ctx, p.launcher, &root, &g)?;
        g.applied = true;
    }
    Ok(g)
}

pub fn register(r: &mut Registry) {
    use Scope::{InstancesRead, System};
    r.add("importers.detect", System, "Other launchers on this computer and how many instances they have.", |c, p| async move {
        detect(&c, p).await
    });
    r.add("importers.scan", System, "Instances of another launcher.", |c, p| async move { scan(&c, p).await });
    r.add("importers.run", System, "Copy instances of another launcher. The originals are never changed.", |c, p| async move {
        run::start(&c, p)
    });
    r.add(
        "importers.settings",
        System,
        "Read the default memory, window size and Java arguments of another launcher, and use them here if asked.",
        |c, p| async move { settings(&c, p).await },
    );
    r.add("importers.history", InstancesRead, "Earlier imports, newest first.", |c, _: NoParams| async move { history::list(&c).await });
    r.add(
        "importers.undo",
        System,
        "Take back an import: its instances go to the trash.",
        |c, p| async move { history::undo(&c, p).await },
    )
    .destructive();
}
