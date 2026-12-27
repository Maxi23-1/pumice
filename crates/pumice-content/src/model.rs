//! One vocabulary for every catalogue.

use pumice_base::content::ContentKind;
use pumice_base::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    #[default]
    Release,
    Beta,
    Alpha,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DepKind {
    Required,
    Optional,
    Incompatible,
    /// Already inside the file; nothing to install.
    Embedded,
}

/// Where a piece of content is meant to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Environment {
    /// Useful on the client alone; servers do not need it.
    Client,
    /// Useful on the server alone; players do not need it.
    Server,
    /// Works on either side alone.
    Either,
    /// Needed on the client and on the server.
    Both,
}

impl Environment {
    pub fn runs_on_client_alone(self) -> bool {
        matches!(self, Self::Client | Self::Either)
    }
    pub fn runs_on_server_alone(self) -> bool {
        matches!(self, Self::Server | Self::Either)
    }
}

/// What a mod or shader does to the frame rate, as far as its category or our table can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceImpact {
    /// Makes the game faster.
    Improves,
    Low,
    Medium,
    High,
}

/// The copy of a search hit that is already in the instance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub path: String,
    pub version: String,
    pub version_id: Option<String>,
    pub enabled: bool,
}

/// The same project on another catalogue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Twin {
    pub provider: String,
    pub project_id: String,
    pub slug: String,
    pub url: Option<String>,
    pub downloads: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub provider: String,
    pub project_id: String,
    pub slug: String,
    pub kind: ContentKind,
    /// Every kind this project ships as; a mod can also be a data pack.
    pub kinds: Vec<ContentKind>,
    pub title: String,
    pub description: String,
    pub author: String,
    /// Remote address. Show it through `/remote-icon?u=`.
    pub icon_url: Option<String>,
    /// A wide picture for cards, when the project has one.
    pub banner_url: Option<String>,
    /// `#rrggbb` taken from the icon.
    pub color: Option<String>,
    pub categories: Vec<String>,
    pub loaders: Vec<String>,
    pub game_versions: Vec<String>,
    pub downloads: u64,
    pub follows: u64,
    pub created_at: i64,
    pub updated_at: i64,
    /// SPDX id, or the provider's own name for it.
    pub license: Option<String>,
    pub open_source: Option<bool>,
    pub environment: Option<Environment>,
    pub performance: Option<PerformanceImpact>,
    /// The heaviest preset of a shader pack that covers several levels. `performance` is then the lightest.
    pub performance_max: Option<PerformanceImpact>,
    /// Page on the provider's website.
    pub url: Option<String>,
    /// Where its code lives, when the answer says so. Tells the same project on two catalogues.
    pub source_url: Option<String>,
    /// False when the author forbids downloads outside the provider's own site.
    pub downloadable: bool,
    /// Newest version of the project, whatever game version it is for.
    pub latest_version: Option<String>,
    /// Size of the newest file, when known.
    pub size: Option<u64>,
    /// Required dependencies of the newest file, when known.
    pub required_dependencies: Option<Vec<String>>,
    /// The same project on other catalogues.
    pub also_on: Vec<Twin>,
    pub installed: Option<Installed>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    /// `source`, `issues`, `wiki`, `discord`, `donate`, `website` or `other`.
    pub kind: String,
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GalleryImage {
    pub url: String,
    /// Full-size picture.
    pub full_url: String,
    pub title: String,
    pub description: String,
    pub featured: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub name: String,
    pub role: String,
    pub avatar_url: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BodyFormat {
    #[default]
    Markdown,
    /// Must be sanitised before it is shown.
    Html,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    /// The same fields as in a search, so a card can be drawn from either.
    pub hit: SearchHit,
    pub body: String,
    pub body_format: BodyFormat,
    pub gallery: Vec<GalleryImage>,
    pub links: Vec<Link>,
    pub license_name: Option<String>,
    pub license_url: Option<String>,
    pub team: Vec<Member>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct VersionFile {
    pub name: String,
    /// Null when the author only allows downloads from the provider's site.
    pub url: Option<String>,
    pub size: u64,
    pub primary: bool,
    pub sha1: Option<String>,
    pub sha256: Option<String>,
    pub sha512: Option<String>,
    /// CurseForge's murmur2 fingerprint.
    pub fingerprint: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Dependency {
    pub kind: DepKind,
    pub project_id: Option<String>,
    pub version_id: Option<String>,
    /// Name given by the provider, when there is no project to look up.
    pub name: Option<String>,
    /// Page to open for a dependency hosted somewhere else.
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub provider: String,
    pub project_id: String,
    pub id: String,
    pub name: String,
    pub number: String,
    pub channel: Channel,
    pub published_at: i64,
    pub downloads: u64,
    pub game_versions: Vec<String>,
    /// Lowercase loader ids: `fabric`, `neoforge`, `iris`, `paper`, `datapack`...
    pub loaders: Vec<String>,
    pub environment: Option<Environment>,
    pub files: Vec<VersionFile>,
    pub dependencies: Vec<Dependency>,
    /// Only filled by `content.changelog` and by single-version lookups.
    pub changelog: Option<String>,
    /// Page on the provider's website; the way out when the file cannot be downloaded here.
    pub url: Option<String>,
}

impl Version {
    /// The file to install.
    pub fn primary(&self) -> Option<&VersionFile> {
        self.files.iter().find(|f| f.primary).or(self.files.first())
    }

    pub fn requires(&self) -> impl Iterator<Item = &Dependency> {
        self.dependencies.iter().filter(|d| d.kind == DepKind::Required)
    }
}

/// Lowercase letters and digits only: `Fabric API`, `fabric-api` and `fabric_api` become equal.
pub fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// RFC 3339 to milliseconds; 0 when it cannot be read, so that it sorts last.
pub fn parse_date(s: &str) -> i64 {
    pumice_base::chrono::DateTime::parse_from_rfc3339(s).map(|d| d.timestamp_millis()).unwrap_or(0)
}

/// Deserialize `null` as the default. Catalogues send null and leave fields out interchangeably.
pub fn nullable<'de, D, T>(d: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}
