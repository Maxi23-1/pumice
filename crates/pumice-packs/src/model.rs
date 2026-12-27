//! A pack of any format, once it has been read.

use pumice_base::content::{ContentKind, Origin};
use pumice_base::instance::{GameKind, Loader, Look, PackLink};
use pumice_base::prelude::*;
use pumice_content::model::Version;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PackFormat {
    /// Modrinth `.mrpack`.
    Mrpack,
    /// CurseForge zip with a `manifest.json`.
    Curseforge,
    /// Pumice's own format, also used by followed instances.
    Pumice,
    /// Exported by Prism, MultiMC and their relatives.
    Multimc,
    Atlauncher,
    /// A share code.
    Share,
    /// A plain zip of a game folder.
    Folder,
}

/// Settings a pack suggests for the instance made from it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Setup {
    pub game: GameKind,
    /// `(min, max)` in MiB.
    pub memory: Option<(u32, u32)>,
    pub jvm_args: Vec<String>,
    pub jvm_preset: Option<String>,
    pub game_args: Vec<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub look: Look,
    pub notes: String,
    pub tags: Vec<String>,
}

/// One file the pack wants, from the network, from the archive or written in the manifest.
#[derive(Debug, Clone, Default)]
pub struct PackFile {
    /// Clean path inside the game folder. Empty until a catalogue tells the file name.
    pub path: String,
    pub name: String,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
    pub size: Option<u64>,
    pub urls: Vec<String>,
    pub optional: bool,
    pub enabled: bool,
    pub origin: Option<Origin>,
    pub kind: Option<ContentKind>,
    /// Ways to recognise the same project in another version of the pack.
    pub keys: Vec<String>,
    /// Bytes written in the manifest itself.
    pub inline: Option<Vec<u8>>,
    /// Name of the entry inside the archive.
    pub embedded: Option<String>,
    /// Set when a catalogue knows the file; it says how to download it.
    pub version: Option<Version>,
    /// The file cannot be fetched by us: why, and the page to get it from.
    pub blocked: Option<Blocked>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlockReason {
    /// The author only allows downloads from the website.
    AuthorForbids,
    /// The catalogue does not have it any more.
    Gone,
}

#[derive(Debug, Clone)]
pub struct Blocked {
    pub reason: BlockReason,
    pub page: Option<String>,
}

pub fn key(provider: &str, project: &str) -> String {
    format!("{provider}:{project}")
}

impl PackFile {
    pub fn new(path: String) -> Self {
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        Self { path, name, enabled: true, ..Default::default() }
    }

    pub fn with_origin(mut self, provider: &str, project: &str, version: &str) -> Self {
        if !project.is_empty() {
            self.keys.push(key(provider, project));
        }
        self.origin =
            Some(Origin { provider: provider.into(), project_id: project.into(), version_id: version.into(), slug: None, url: None });
        self
    }
}

#[derive(Debug, Clone)]
pub struct Pack {
    pub format: PackFormat,
    pub name: String,
    pub version: Option<String>,
    pub summary: String,
    /// Empty when the pack does not say.
    pub mc_version: String,
    pub loader: Option<Loader>,
    pub java_major: Option<u32>,
    pub files: Vec<PackFile>,
    /// Folders of the archive that are copied over the game folder, in order.
    pub layers: Vec<String>,
    /// Paths relative to a layer that are not part of the game folder.
    pub exclude: Vec<String>,
    pub setup: Setup,
    /// Extension and bytes.
    pub icon: Option<(String, Vec<u8>)>,
    pub warnings: Vec<Text>,
    pub link: PackLink,
}

impl Pack {
    pub fn new(format: PackFormat, name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            format,
            version: None,
            summary: String::new(),
            mc_version: String::new(),
            loader: None,
            java_major: None,
            files: vec![],
            layers: vec![],
            exclude: vec![],
            setup: Setup::default(),
            icon: None,
            warnings: vec![],
            link: PackLink {
                provider: "file".into(),
                project_id: None,
                version_id: None,
                name: name.clone(),
                version: None,
                follow_url: None,
            },
            name,
        }
    }
}
