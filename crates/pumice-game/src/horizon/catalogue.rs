//! The project's own collection of mods, packs and shaders, from its signed index.

use super::lists;
use super::mods::HorizonKind;
use parking_lot::Mutex;
use pumice_base::prelude::*;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Default, Deserialize)]
pub(super) struct Index {
    pub(super) projects: Vec<Project>,
    #[serde(default)]
    revoked: Vec<Revoked>,
    #[serde(skip)]
    by_id: HashMap<String, usize>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct Project {
    pub id: String,
    kind: String,
    pub name: String,
    pub summary: String,
    pub(super) description: String,
    pub authors: Vec<String>,
    pub(super) license: String,
    pub source: String,
    pub icon: Option<String>,
    pub(super) categories: Vec<String>,
    tags: Vec<String>,
    pub(super) screenshots: Vec<String>,
    pub(super) companion_of: Option<String>,
    pub(super) downloads: u64,
    pub(super) updated: Option<String>,
    pub(super) versions: Vec<Version>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct Version {
    pub(super) version: String,
    pub(super) published: String,
    pub(super) changelog: String,
    /// For mods with full access `native-1/<commit of the build>/<another>`.
    api: String,
    pub(super) game: String,
    side: String,
    pub(super) file: VersionFile,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct VersionFile {
    pub(super) name: String,
    pub(super) sha256: String,
    pub(super) size: u64,
}

#[derive(Debug, Deserialize)]
struct Revoked {
    id: String,
    sha256: Option<String>,
    #[serde(default)]
    reason: String,
}

impl Project {
    /// `None` for things Pumice does not install, such as data packs, and for kinds that are new.
    pub fn kind(&self) -> Option<HorizonKind> {
        Some(match self.kind.as_str() {
            "mod" | "native-mod" => HorizonKind::Mod,
            "resourcepack" => HorizonKind::Resourcepack,
            "shader" | "shaderpack" => HorizonKind::Shader,
            "modpack" => HorizonKind::Modpack,
            _ => return None,
        })
    }

    /// It comes as source, is compiled here and runs without limits.
    pub fn full_access(&self) -> bool {
        self.kind == "native-mod"
    }

    pub fn newer_than(&self, installed: &str) -> Option<String> {
        let newest = &self.versions.first()?.version;
        (newest != installed && !installed.is_empty()).then(|| newest.clone())
    }

    /// How sure it is that a version works with a build, before anything is downloaded.
    pub(super) fn fit(&self, build: Option<&str>) -> HorizonFit {
        let Some(number) = build.and_then(|b| b.rsplit('-').next()).filter(|_| self.full_access()) else {
            return HorizonFit::Works;
        };
        let made = |v: &Version| v.api.split('/').nth(1).is_some_and(|commit| commit.starts_with(number));
        if self.versions.iter().any(made) { HorizonFit::Works } else { HorizonFit::Checked }
    }
}

impl Index {
    fn read(file: &Path) -> Result<Self> {
        let mut i: Index = fsx::read_json(file).ctx("Reading the catalogue of Rust Edition")?;
        i.projects.retain(|p| p.kind().is_some() && !p.versions.is_empty());
        i.by_id = i.projects.iter().enumerate().map(|(n, p)| (p.id.clone(), n)).collect();
        Ok(i)
    }

    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.get(*self.by_id.get(id)?)
    }

    /// Why a file was taken down, if it was.
    pub fn revoked(&self, id: &str, checksum: Option<&str>) -> Option<String> {
        let sha = checksum.and_then(|c| c.strip_prefix("SHA-256:")).unwrap_or_default();
        let hit = self.revoked.iter().find(|r| r.id == id && r.sha256.as_deref().is_none_or(|s| s.eq_ignore_ascii_case(sha)))?;
        Some(hit.reason.clone())
    }
}

/// The index last read, with its file. Reading six megabytes for every key press is too slow.
#[derive(Default)]
struct Kept(Mutex<Option<(PathBuf, Arc<Index>)>>);

pub(super) async fn index(ctx: &Ctx, task: &TaskCtx) -> Result<Arc<Index>> {
    let file = lists::index_file(ctx, task).await?;
    let kept = ctx.ext::<Kept>();
    if let Some((f, i)) = kept.0.lock().as_ref()
        && *f == file
    {
        return Ok(i.clone());
    }
    let f = file.clone();
    let i = Arc::new(fsx::blocking(move || Index::read(&f)).await?);
    *kept.0.lock() = Some((file, i.clone()));
    Ok(i)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum HorizonSort {
    #[default]
    Popular,
    Updated,
    Name,
}

/// Whether a project works with the build of the instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum HorizonFit {
    Works,
    /// Made for another build. Adding it checks whether it works here, and says so if not.
    Checked,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct HorizonSearch {
    pub query: String,
    pub kind: HorizonKind,
    pub category: Option<String>,
    pub sort: HorizonSort,
    /// Only what was made for the build of this instance, or works with every one.
    pub ready_only: bool,
    /// Instance to compare with.
    pub instance: Option<String>,
    pub offset: usize,
    /// 40 by default, 500 at most.
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonHit {
    pub id: String,
    pub kind: HorizonKind,
    pub name: String,
    pub summary: String,
    pub authors: Vec<String>,
    /// Made by the Horizon project itself.
    pub official: bool,
    /// Remote pictures. Show them through `/remote-icon?u=`.
    pub icon: Option<String>,
    pub picture: Option<String>,
    pub categories: Vec<String>,
    pub downloads: u64,
    /// Day of the newest version, as `2026-12-25`.
    pub updated: Option<String>,
    pub version: String,
    /// It is compiled on this computer and can do anything a program can do.
    pub full_access: bool,
    pub fit: HorizonFit,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct HorizonCategory {
    pub id: String,
    pub count: usize,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct HorizonPage {
    pub items: Vec<HorizonHit>,
    pub total: usize,
    /// Categories of this kind, the biggest first.
    pub categories: Vec<HorizonCategory>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonVersion {
    pub version: String,
    pub published: String,
    pub changelog: String,
    /// Minecraft version it was made for.
    pub game: String,
    pub size: u64,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonProject {
    #[serde(flatten)]
    pub hit: HorizonHit,
    /// Markdown.
    pub description: String,
    pub license: String,
    /// Source code and place for reports.
    pub source: String,
    pub page: String,
    pub screenshots: Vec<String>,
    pub tags: Vec<String>,
    /// `client`, `server` or `both`.
    pub side: Option<String>,
    /// The newest ones.
    pub versions: Vec<HorizonVersion>,
}

fn hit(p: &Project, build: Option<&str>) -> HorizonHit {
    HorizonHit {
        id: p.id.clone(),
        kind: p.kind().unwrap_or_default(),
        name: p.name.clone(),
        summary: p.summary.clone(),
        authors: p.authors.clone(),
        official: p.authors == ["Horizon"] && p.source.starts_with("https://github.com/horizon-rust/"),
        icon: p.icon.clone(),
        picture: p.screenshots.first().cloned(),
        categories: p.categories.clone(),
        downloads: p.downloads,
        updated: p.updated.clone().or_else(|| p.versions.first().map(|v| v.published.clone())),
        version: p.versions.first().map(|v| v.version.clone()).unwrap_or_default(),
        full_access: p.full_access(),
        fit: p.fit(build),
    }
}

/// How well a project answers the words. `None` when one of them is nowhere.
pub(super) fn score(p: &Project, words: &[String]) -> Option<u32> {
    let (name, id) = (p.name.to_lowercase(), p.id.to_lowercase());
    let rest = format!("{} {} {}", p.summary, p.tags.join(" "), p.authors.join(" ")).to_lowercase();
    let mut sum = 0;
    for w in words {
        sum += match () {
            () if name == *w || id == *w => 100,
            () if name.starts_with(w.as_str()) => 40,
            () if name.contains(w.as_str()) || id.contains(w.as_str()) => 20,
            () if rest.contains(w.as_str()) => 5,
            () => return None,
        };
    }
    Some(sum)
}

pub(super) fn search(i: &Index, s: &HorizonSearch, build: Option<&str>) -> HorizonPage {
    let words: Vec<String> = s.query.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let found: Vec<(u32, &Project)> = i
        .projects
        .iter()
        .filter(|p| p.kind() == Some(s.kind) && p.companion_of.is_none())
        .filter(|p| !s.ready_only || p.fit(build) == HorizonFit::Works)
        .filter_map(|p| Some((score(p, &words)?, p)))
        .collect();
    let mut categories: BTreeMap<&str, usize> = BTreeMap::new();
    for c in found.iter().flat_map(|(_, p)| &p.categories) {
        *categories.entry(c).or_default() += 1;
    }
    let mut categories: Vec<_> = categories.into_iter().map(|(id, count)| HorizonCategory { id: id.into(), count }).collect();
    categories.sort_by_key(|c| std::cmp::Reverse(c.count));
    let mut found: Vec<_> = found.into_iter().filter(|(_, p)| s.category.as_ref().is_none_or(|c| p.categories.contains(c))).collect();
    found.sort_by(|(x, a), (y, b)| {
        let order = match s.sort {
            HorizonSort::Popular => b.downloads.cmp(&a.downloads),
            HorizonSort::Updated => b.updated.cmp(&a.updated),
            HorizonSort::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        };
        y.cmp(x).then(order).then_with(|| a.id.cmp(&b.id))
    });
    HorizonPage {
        total: found.len(),
        items: found.into_iter().skip(s.offset).take(s.limit.unwrap_or(40).min(500)).map(|(_, p)| hit(p, build)).collect(),
        categories,
    }
}

pub(super) fn details(i: &Index, id: &str, build: Option<&str>) -> Result<HorizonProject> {
    let p = i.project(id).ok_or_else(|| Error::not_found("This is not in the catalogue of Rust Edition"))?;
    Ok(HorizonProject {
        hit: hit(p, build),
        description: p.description.clone(),
        license: p.license.clone(),
        source: p.source.clone(),
        page: format!("https://playhorizon.dev/mods/{}", p.id),
        screenshots: p.screenshots.clone(),
        tags: p.tags.clone(),
        side: p.versions.first().map(|v| v.side.clone()).filter(|s| !s.is_empty()),
        versions: p
            .versions
            .iter()
            .take(20)
            .map(|v| HorizonVersion {
                version: v.version.clone(),
                published: v.published.clone(),
                changelog: v.changelog.clone(),
                game: v.game.clone(),
                size: v.file.size,
            })
            .collect(),
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn sample() -> Index {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("i.json");
        let p = |id: &str, kind: &str, name: &str, downloads: u64, api: &str, cat: &str| {
            json!({"id": id, "kind": kind, "name": name, "summary": "A thing", "downloads": downloads, "categories": [cat], "source": "https://x",
                "versions": [{"version": "2", "published": "2026-12-01", "api": api, "file": {"size": 1}}]})
        };
        let v = json!({"schema": 1, "projects": [
            p("zoom", "mod", "Zoom", 10, "0.2", "utility"),
            p("minimap", "native-mod", "Minimap", 90, "native-1/0342a42bd/e5", "utility"),
            p("old", "native-mod", "Old Zoomer", 5, "native-1/ffffffff/e5", "mobs"),
            p("sun", "shader", "Sun", 1, "0.2", "shadows"),
            p("world", "datapack", "World", 1, "9", "x"),
            p("later", "something-new", "Later", 1, "9", "x"),
        ], "revoked": [{"id": "old", "sha256": "AB", "reason": "Bad"}, {"id": "zoom", "reason": "All"}]});
        std::fs::write(&f, v.to_string()).unwrap();
        Index::read(&f).unwrap()
    }

    #[test]
    fn searching() {
        let i = sample();
        let build = Some("nightly-2026-12-25-0342a42");
        let ids = |s: HorizonSearch| search(&i, &s, build).items.into_iter().map(|h| h.id).collect::<Vec<_>>();
        assert_eq!(ids(HorizonSearch::default()), ["minimap", "zoom", "old"]);
        assert_eq!(ids(HorizonSearch { query: "ZOOM".into(), ..Default::default() }), ["zoom", "old"]);
        assert_eq!(ids(HorizonSearch { ready_only: true, ..Default::default() }), ["minimap", "zoom"]);
        assert_eq!(ids(HorizonSearch { category: Some("mobs".into()), ..Default::default() }), ["old"]);
        assert_eq!(ids(HorizonSearch { kind: HorizonKind::Shader, ..Default::default() }), ["sun"]);
        assert!(ids(HorizonSearch { query: "nothing like it".into(), ..Default::default() }).is_empty());
        let page = search(&i, &HorizonSearch { limit: Some(1), ..Default::default() }, build);
        assert_eq!((page.total, page.items.len(), page.categories[0].count), (3, 1, 2));
        assert_eq!(page.items[0].fit, HorizonFit::Works);
        assert_eq!(details(&i, "old", build).unwrap().hit.fit, HorizonFit::Checked);
        assert!(details(&i, "world", build).is_err(), "not something we install");
    }

    #[test]
    fn versions_and_files_that_were_taken_down() {
        let i = sample();
        let z = i.project("zoom").unwrap();
        assert_eq!((z.newer_than("1").as_deref(), z.newer_than("2"), z.newer_than("")), (Some("2"), None, None));
        assert_eq!(i.revoked("old", Some("SHA-256:ab")).as_deref(), Some("Bad"));
        assert_eq!(i.revoked("old", Some("SHA-256:cd")), None);
        assert_eq!(i.revoked("zoom", None).as_deref(), Some("All"));
    }
}
