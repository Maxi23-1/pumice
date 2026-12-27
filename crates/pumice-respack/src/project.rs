//! A merge project: which packs, in which order, with which exceptions.

use crate::formats::{self, Format, FormatRange};
use crate::paths::Patterns;
use pumice_base::content::DISABLED;
use pumice_base::prelude::*;
use pumice_base::store::sha1_file;

/// What the merged pack is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackTarget")]
pub struct Target {
    /// Game version, when the target was chosen by version.
    #[serde(default)]
    pub mc_version: Option<String>,
    pub format: Format,
    /// The version is newer than what this launcher knows, so the format is an estimate.
    #[serde(default)]
    pub guessed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackSource")]
pub struct SourceRef {
    /// Stable id used by overrides. Survives reordering.
    pub id: String,
    /// Absolute path of the zip or folder.
    pub path: PathBuf,
    pub name: String,
    /// Null for folders.
    pub sha1: Option<String>,
    pub size: u64,
    /// Time of the last change of the file when it was added.
    pub modified_at: i64,
    /// The file is gone. Never stored.
    #[serde(default, skip_deserializing)]
    pub missing: bool,
}

/// Take matching files from one pack, whatever the order says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackRule")]
pub struct OverrideRule {
    /// Exact path (`assets/minecraft/textures/block/stone.png`), folder (`assets/minecraft/textures/block/`)
    /// or pattern with `*`, `**` and `?`. An exact path beats patterns; among patterns the last one wins.
    pub pattern: String,
    /// Id of the source to use.
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "RespackOverlayMode")]
pub enum OverlayMode {
    /// One set of files, correct for the target version.
    #[default]
    Flatten,
    /// Keep the differences between versions, so that the result works on all of them.
    Keep,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[schemars(rename = "RespackOutput")]
pub struct OutputSettings {
    /// File name without `.zip`. Empty uses the name of the project.
    pub file_name: String,
    /// Shown in the pack list of the game. Empty lists the merged packs.
    pub description: String,
    /// Id of the source whose `pack.png` is used. Null takes the first one that has it.
    pub icon: Option<String>,
    pub overlays: OverlayMode,
    /// Formats declared as supported. Null means the target only, or everything the sources
    /// support when overlays are kept.
    pub formats: Option<FormatRange>,
    /// Normal, specular and emissive maps, and the tiles of connected textures, come from the
    /// same pack as the texture they belong to.
    pub keep_companions: bool,
    /// Combine custom item models of several packs. The game alone would only use the top one.
    pub combine_items: bool,
    /// Use the splash texts of all packs. The game alone would only use the top one.
    pub combine_splashes: bool,
    pub strip_junk: bool,
    pub minify_json: bool,
    /// Compress PNG files again, without loss. Slow on large packs.
    pub optimize_png: bool,
    /// Leave out files that are identical to the ones in the game. Needs the target version to be
    /// installed.
    pub drop_vanilla_copies: bool,
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            file_name: String::new(),
            description: String::new(),
            icon: None,
            overlays: OverlayMode::Flatten,
            formats: None,
            keep_companions: true,
            combine_items: true,
            combine_splashes: true,
            strip_junk: true,
            minify_json: true,
            optimize_png: false,
            drop_vanilla_copies: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackProject")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub target: Target,
    /// Highest priority first, like the list of selected packs in the game.
    #[serde(default)]
    pub sources: Vec<SourceRef>,
    #[serde(default)]
    pub overrides: Vec<OverrideRule>,
    /// Files left out of the result: exact paths, folders or patterns.
    #[serde(default)]
    pub excluded: Vec<String>,
    #[serde(default)]
    pub output: OutputSettings,
    /// Instance the project was made for.
    #[serde(default)]
    pub instance: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Project {
    /// File name of the result, with `.zip`.
    pub fn file_name(&self) -> String {
        let wanted = self.output.file_name.trim();
        let wanted = if wanted.is_empty() { &self.name } else { wanted };
        let stem = if wanted.to_ascii_lowercase().ends_with(".zip") { &wanted[..wanted.len() - 4] } else { wanted };
        format!("{}.zip", fsx::sanitize_filename(stem))
    }

    pub(crate) fn source_index(&self, id: &str) -> Option<usize> {
        self.sources.iter().position(|s| s.id == id)
    }

    fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(Error::invalid("The project needs a name"));
        }
        for o in &self.overrides {
            if self.source_index(&o.source).is_none() {
                return Err(Error::invalid(format!("The rule for {} points to a pack that is not in the project", o.pattern)));
            }
        }
        if let Some(icon) = &self.output.icon
            && self.source_index(icon).is_none()
        {
            return Err(Error::invalid("The chosen icon belongs to a pack that is not in the project"));
        }
        if let Some(r) = &self.output.formats
            && (r.min > r.max || r.min.major == 0)
        {
            return Err(Error::invalid("The range of supported formats is upside down"));
        }
        Patterns::new(self.overrides.iter().map(|o| o.pattern.as_str()))?;
        Patterns::new(self.excluded.iter().map(String::as_str))?;
        Ok(())
    }
}

fn dir(ctx: &Ctx) -> PathBuf {
    ctx.paths.root().join("respack")
}

fn file(ctx: &Ctx, id: &str) -> Result<PathBuf> {
    let ok = !id.is_empty() && !id.starts_with(['.', '_']) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b));
    if !ok {
        return Err(Error::invalid("Not a project id"));
    }
    fsx::safe_join(&dir(ctx), &format!("{id}.json"))
}

/// All projects, last edited first. Blocking.
pub fn list(ctx: &Ctx) -> Vec<Project> {
    let mut out: Vec<Project> = std::fs::read_dir(dir(ctx))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            load(ctx, e.file_name().to_str()?.strip_suffix(".json")?).inspect_err(|e| tracing::warn!("skipping merge project: {e}")).ok()
        })
        .collect();
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.id.cmp(&b.id)));
    out
}

pub fn load(ctx: &Ctx, id: &str) -> Result<Project> {
    let mut p: Project =
        fsx::read_json_opt(&file(ctx, id)?)?.ok_or_else(|| Error::not_found(format!("There is no merge project called \"{id}\"")))?;
    p.id = id.to_string();
    for s in &mut p.sources {
        s.missing = locate(ctx, s).is_none();
    }
    Ok(p)
}

pub fn save(ctx: &Ctx, p: &mut Project) -> Result<()> {
    p.validate()?;
    p.updated_at = now_ms();
    fsx::write_json(&file(ctx, &p.id)?, p)?;
    announce(ctx, &p.id);
    Ok(())
}

/// Tell every window and the command line that a project changed.
fn announce(ctx: &Ctx, id: &str) {
    ctx.events.emit(Event::Custom { topic: "respack.projects".into(), payload: json!({ "id": id }) });
}

/// To the trash, or for good when `permanent`.
pub fn delete(ctx: &Ctx, id: &str, permanent: bool) -> Result<()> {
    let f = file(ctx, id)?;
    if !f.exists() {
        return Err(Error::not_found(format!("There is no merge project called \"{id}\"")));
    }
    fsx::dispose(&f, permanent)?;
    announce(ctx, id);
    Ok(())
}

/// Where the content of a source is now: its path, or the shared store when the file was moved.
pub fn locate(ctx: &Ctx, s: &SourceRef) -> Option<PathBuf> {
    if s.path.exists() {
        return Some(s.path.clone());
    }
    // Switched off in its instance since.
    let off = s.path.with_file_name(format!("{}{DISABLED}", s.path.file_name()?.to_string_lossy()));
    if off.is_file() {
        return Some(off);
    }
    s.sha1.as_deref().filter(|h| ctx.store.has(h)).map(|h| ctx.store.path(h))
}

/// Create an empty project with a free id.
pub fn create(ctx: &Ctx, name: &str, target: Target) -> Result<Project> {
    let base = fsx::slug(name);
    let id = (1..)
        .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
        .find(|id| !dir(ctx).join(format!("{id}.json")).exists())
        .ok_or_else(|| Error::internal("No free project id"))?;
    let now = now_ms();
    let mut p = Project {
        id,
        name: name.trim().to_string(),
        target,
        sources: vec![],
        overrides: vec![],
        excluded: vec![],
        output: OutputSettings::default(),
        instance: None,
        created_at: now,
        updated_at: now,
    };
    save(ctx, &mut p)?;
    Ok(p)
}

/// Replace the list of sources, keeping the ids of those that stay.
pub fn set_sources(p: &mut Project, paths: &[PathBuf]) -> Result<()> {
    let mut next: Vec<SourceRef> = Vec::with_capacity(paths.len());
    if paths.len() > usize::from(u8::MAX) {
        return Err(Error::invalid("A project can hold up to 255 packs"));
    }
    for path in paths {
        let path = std::path::absolute(path)?;
        if next.iter().any(|s| s.path == path) {
            return Err(Error::invalid(format!("{} is in the list twice", path.display())));
        }
        let known = p.sources.iter().find(|s| s.path == path);
        let modified_at = fsx::mtime_ms(&path);
        if let Some(k) = known
            && modified_at.is_none_or(|m| m == k.modified_at)
        {
            next.push(k.clone());
            continue;
        }
        let modified_at = modified_at.ok_or_else(|| Error::not_found(format!("{} does not exist", path.display())))?;
        let pack = crate::pack::Pack::open(&path)?;
        let sha1 = if path.is_dir() { None } else { Some(sha1_file(&path)?.0) };
        let name = pack.name();
        let id = known.map(|k| k.id.clone()).unwrap_or_else(|| {
            let base: String = fsx::slug(&name).chars().take(24).collect();
            let base = base.trim_matches(['-', '.']).to_string();
            let taken = |id: &str| next.iter().chain(&p.sources).any(|s| s.id == id);
            (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") }).find(|id| !taken(id)).unwrap_or(base.clone())
        });
        next.push(SourceRef { id, path, name, sha1, size: pack.size, modified_at, missing: false });
    }
    // Rules about packs that left the project go with them.
    p.overrides.retain(|o| next.iter().any(|s| s.id == o.source));
    if p.output.icon.as_ref().is_some_and(|i| !next.iter().any(|s| s.id == *i)) {
        p.output.icon = None;
    }
    p.sources = next;
    Ok(())
}

/// Take note of packs that were updated since they were added, so that the recorded checksums are
/// those of the files really used.
pub(crate) fn refresh(ctx: &Ctx, mut p: Project) -> Result<Project> {
    let changed = |s: &SourceRef| fsx::mtime_ms(&s.path).is_some_and(|m| m != s.modified_at);
    if p.sources.iter().any(changed) {
        let paths: Vec<PathBuf> = p.sources.iter().map(|s| s.path.clone()).collect();
        set_sources(&mut p, &paths)?;
        save(ctx, &mut p)?;
    }
    Ok(p)
}

/// Resolve a target given as a version or as a format. Blocking.
pub fn target(ctx: &Ctx, mc_version: Option<&str>, format: Option<Format>) -> Result<Target> {
    match (mc_version, format) {
        (v, Some(format)) if format.major > 0 => Ok(Target { mc_version: v.map(str::to_owned), format, guessed: false }),
        (Some(v), _) => {
            let l = formats::format_of(ctx, v)?;
            Ok(Target { mc_version: Some(v.into()), format: l.format, guessed: l.guessed })
        }
        _ => Err(Error::invalid("Choose the game version of the merged pack")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::fixture::{meta, zip};

    #[test]
    fn projects_live_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        assert!(list(&ctx).is_empty());
        let t = target(&ctx, Some("1.21.4"), None).unwrap();
        assert_eq!(t.format, Format::new(46, 0));
        let mut p = create(&ctx, "My Mix!", t.clone()).unwrap();
        assert_eq!(create(&ctx, "My mix", t).unwrap().id, "my-mix-2");
        assert_eq!(p.file_name(), "My Mix!.zip");
        p.output.file_name = "../a:b.ZIP".into();
        assert_eq!(p.file_name(), "_a_b.zip");

        let (a, b) = (dir.path().join("Same.zip"), dir.path().join("x/Same.zip"));
        zip(&a, &[("pack.mcmeta", &meta(46))]);
        zip(&b, &[("pack.mcmeta", &meta(46)), ("assets/minecraft/a", b"1")]);
        set_sources(&mut p, &[a.clone(), b.clone()]).unwrap();
        assert_eq!((p.sources[0].id.as_str(), p.sources[1].id.as_str()), ("same", "same-2"));
        p.overrides = vec![OverrideRule { pattern: "assets/**".into(), source: "same-2".into() }];
        save(&ctx, &mut p).unwrap();
        set_sources(&mut p, &[b.clone(), a.clone()]).unwrap();
        assert_eq!(p.sources[0].id, "same-2", "ids survive reordering");
        assert_eq!(p.overrides.len(), 1);
        assert!(set_sources(&mut p, &[a.clone(), a.clone()]).is_err());
        std::fs::remove_file(&b).unwrap();
        let loaded = load(&ctx, "my-mix").unwrap();
        assert!(loaded.sources[1].missing && !loaded.sources[0].missing);
        set_sources(&mut p, &[a]).unwrap();
        assert!(p.overrides.is_empty());

        p.overrides = vec![OverrideRule { pattern: "x".into(), source: "gone".into() }];
        assert!(save(&ctx, &mut p).is_err());
        for bad in ["../x", "", "_file", "a/b", "nul"] {
            assert!(load(&ctx, bad).is_err());
        }
        fsx::TRASH_REFUSES.lock().push(ctx.paths.root().to_path_buf());
        assert_eq!(delete(&ctx, "my-mix", false).unwrap_err().code, ErrorCode::TrashUnavailable);
        assert!(load(&ctx, "my-mix").is_ok());
        delete(&ctx, "my-mix", true).unwrap();
        assert!(load(&ctx, "my-mix").is_err());
    }
}
