//! The pack being made: its description on disk and its files.

use crate::formats::{self, Format, FormatRange};
use crate::lenient;
use crate::mcmeta::{self, Output};
use crate::pack::{Layout, Pack};
use pumice_base::prelude::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudioDraft")]
pub struct Draft {
    pub id: String,
    pub name: String,
    /// Shown below the name in the pack list of the game.
    pub description: String,
    /// Game version the pack is made for.
    pub mc_version: String,
    pub format: Format,
    /// Also declare every other version with the same kind of files.
    #[serde(default)]
    pub wide: bool,
    /// Instance it was made for.
    #[serde(default)]
    pub instance: Option<String>,
    /// File it was opened from, relative to the `resourcepacks` folder of `instance`.
    #[serde(default)]
    pub original: Option<String>,
    /// File name it got in each instance.
    #[serde(default)]
    pub installed: BTreeMap<String, String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudioDraftInfo")]
pub struct DraftInfo {
    #[serde(flatten)]
    pub draft: Draft,
    /// Number of changed files.
    pub changes: usize,
    /// Address of the icon, when it has one.
    pub icon_url: Option<String>,
}

pub fn root(ctx: &Ctx) -> PathBuf {
    ctx.paths.root().join("texture-packs")
}

pub fn dir(ctx: &Ctx, id: &str) -> Result<PathBuf> {
    let ok = !id.is_empty() && !id.starts_with('.') && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b));
    if !ok {
        return Err(Error::invalid("Not the id of a pack"));
    }
    fsx::safe_join(&root(ctx), id)
}

/// The files that go into the pack.
pub fn files(ctx: &Ctx, id: &str) -> Result<PathBuf> {
    Ok(dir(ctx, id)?.join("pack"))
}

pub fn load(ctx: &Ctx, id: &str) -> Result<Draft> {
    let d: Option<Draft> = fsx::read_json_opt(&dir(ctx, id)?.join("draft.json"))?;
    let mut d = d.ok_or_else(|| Error::not_found("This texture pack is not there any more"))?;
    d.id = id.to_string();
    Ok(d)
}

pub fn save(ctx: &Ctx, d: &mut Draft) -> Result<()> {
    if d.name.trim().is_empty() {
        return Err(Error::invalid("The pack needs a name"));
    }
    d.updated_at = now_ms();
    fsx::write_json(&dir(ctx, &d.id)?.join("draft.json"), d)?;
    write_meta(ctx, d)?;
    announce(ctx, &d.id);
    Ok(())
}

/// Note the time of the last change.
pub fn touch(ctx: &Ctx, id: &str) -> Result<()> {
    let mut d = load(ctx, id)?;
    d.updated_at = now_ms();
    fsx::write_json(&dir(ctx, id)?.join("draft.json"), &d)?;
    announce(ctx, id);
    Ok(())
}

pub fn announce(ctx: &Ctx, id: &str) {
    ctx.events.emit(Event::Custom { topic: "studio".into(), payload: json!({ "id": id }) });
}

/// Versions that read the same files. Names of textures changed in 1.13, which is format 4.
fn range(d: &Draft) -> FormatRange {
    if !d.wide {
        return FormatRange::major(d.format.major);
    }
    let wanted =
        if d.format.major < 4 { FormatRange::majors(1, 3) } else { FormatRange { min: Format::new(4, 0), max: formats::newest() } };
    Output::accepted_range(d.format, wanted)
}

/// Write `pack.mcmeta`, keeping what an opened pack had besides the version and the description.
fn write_meta(ctx: &Ctx, d: &Draft) -> Result<()> {
    let path = files(ctx, &d.id)?.join("pack.mcmeta");
    let old = std::fs::read(&path).ok().and_then(|b| lenient::parse(&b).ok()).unwrap_or(Value::Null);
    let output = Output { description: &d.description, target: d.format, range: range(d), overlays: vec![], sources: vec![] };
    let mut meta = output.render();
    let same = |v: &Value| mcmeta::plain(&mcmeta::spans(v)) == d.description;
    if let Some(text) = old.pointer("/pack/description").filter(|v| same(v)) {
        meta["pack"]["description"] = text.clone();
    }
    for (k, v) in old.as_object().into_iter().flatten().filter(|(k, _)| !matches!(k.as_str(), "pack" | "overlays")) {
        meta[k.as_str()] = v.clone();
    }
    fsx::write_json(&path, &meta)
}

/// Every draft, last edited first.
pub fn list(ctx: &Ctx) -> Vec<DraftInfo> {
    let mut out: Vec<DraftInfo> = std::fs::read_dir(root(ctx))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| load(ctx, e.file_name().to_str()?).inspect_err(|e| tracing::warn!("skipping a texture pack: {e}")).ok())
        .map(|d| info(ctx, d))
        .collect();
    out.sort_by_key(|d| std::cmp::Reverse(d.draft.updated_at));
    out
}

pub fn info(ctx: &Ctx, draft: Draft) -> DraftInfo {
    let folder = files(ctx, &draft.id).unwrap_or_default();
    let icon = fsx::mtime_ms(&folder.join("pack.png"));
    DraftInfo {
        changes: changed(&folder).iter().filter(|p| !p.ends_with(".mcmeta")).count(),
        icon_url: icon.map(|t| format!("/studio/{}/now/pack.png?v={t:x}", draft.id)),
        draft,
    }
}

/// Paths of all files under `assets/`, sorted.
pub fn changed(folder: &Path) -> Vec<String> {
    let mut out: Vec<String> = walkdir::WalkDir::new(folder.join("assets"))
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| fsx::rel_str(folder, e.path()))
        .collect();
    out.sort();
    out
}

/// What a new draft starts with.
pub struct Start {
    pub name: String,
    pub description: String,
    pub mc_version: String,
    pub instance: Option<String>,
}

pub fn create(ctx: &Ctx, s: Start) -> Result<Draft> {
    let format = formats::format_of(ctx, &s.mc_version)?.format;
    let base = fsx::slug(&s.name);
    let id = (1..)
        .map(|n| if n == 1 { base.clone() } else { format!("{base}-{n}") })
        .find(|id| !root(ctx).join(id).exists())
        .ok_or_else(|| Error::internal("No free id"))?;
    let now = now_ms();
    let mut d = Draft {
        id,
        name: s.name.trim().to_string(),
        description: s.description.trim().to_string(),
        mc_version: s.mc_version,
        format,
        wide: false,
        instance: s.instance,
        original: None,
        installed: BTreeMap::new(),
        created_at: now,
        updated_at: now,
    };
    save(ctx, &mut d)?;
    Ok(d)
}

/// Copy a pack into a new draft. The pack itself stays as it is.
pub fn import(ctx: &Ctx, file: &Path, mut s: Start) -> Result<Draft> {
    let pack = Pack::open(file)?;
    if pack.layout != Layout::Resource {
        return Err(Error::unsupported("This is not a resource pack").hint("Choose a .zip file or a folder with a pack.mcmeta inside."));
    }
    if s.name.trim().is_empty() {
        s.name = mcmeta::strip_codes(&pack.name());
    }
    let format = formats::format_of(ctx, &s.mc_version)?.format;
    s.description = mcmeta::plain(&pack.meta.description);
    let mut d = create(ctx, s)?;
    let copy = || -> Result<()> {
        let folder = files(ctx, &d.id)?;
        // What the chosen version sees becomes the only set of files, so that a change is never
        // hidden by a variant for other versions.
        let seen = pack.view(Some(format)).into_iter().map(|(p, i)| (p.to_string(), i));
        let overlay = |p: &str| pack.meta.overlays.iter().any(|o| p.strip_prefix(o.dir.as_str()).is_some_and(|r| r.starts_with('/')));
        let rest = pack.entries().iter().enumerate().filter(|(_, e)| !e.path.starts_with("assets/") && !overlay(&e.path));
        for (path, i) in seen.chain(rest.map(|(i, e)| (e.path.to_string(), i))) {
            // Names that this system cannot store are left out.
            let Ok(to) = fsx::safe_join(&folder, &path) else { continue };
            if !crate::paths::is_junk(&path) {
                fsx::write_atomic(&to, &pack.read(i)?)?;
            }
        }
        Ok(())
    };
    let done = copy().and_then(|()| {
        d.wide = pack.meta.declared().is_some_and(|r| !r.is_single_major());
        save(ctx, &mut d)
    });
    if let Err(e) = done {
        let _ = fsx::remove_all(&dir(ctx, &d.id)?);
        return Err(e);
    }
    Ok(d)
}

pub fn delete(ctx: &Ctx, id: &str, permanent: bool) -> Result<()> {
    load(ctx, id)?;
    fsx::dispose(&dir(ctx, id)?, permanent)?;
    announce(ctx, id);
    Ok(())
}
