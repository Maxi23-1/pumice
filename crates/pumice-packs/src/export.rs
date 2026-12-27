//! `packs.exportPreview` and `packs.export`: turning an instance into a file others can use.

use crate::formats::{curseforge, manifest, mrpack};
use crate::privacy::{self, PrivacyRisk};
use crate::share::{LeftOut, LeftOutReason, yes};
use crate::stage::par_map;
use crate::util::{content_kind, matches_any, split_disabled};
use pumice_base::content::{ContentEntry, ContentKind, DISABLED, Side};
use pumice_base::instance::LoaderKind;
use pumice_base::net::{Hash, hash_file};
use pumice_base::prelude::*;
use pumice_base::settings::MemoryChoice;
use pumice_base::store::sha1_file;
use pumice_base::tasks::Unit;
use pumice_content::{modfile, scan, source as catalogue};
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, HashMap};
use std::io::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    /// Modrinth `.mrpack`, readable by most launchers.
    Mrpack,
    /// CurseForge zip.
    Curseforge,
    /// Pumice's own `.pumice`, which rebuilds the instance exactly.
    Pumice,
    /// For Prism and MultiMC. Holds the mods themselves, so it is for your own use.
    Multimc,
}

impl ExportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Mrpack => "mrpack",
            Self::Pumice => "pumice",
            Self::Curseforge | Self::Multimc => "zip",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportGroupKind {
    Mods,
    Resourcepacks,
    Shaderpacks,
    Datapacks,
    Configs,
    /// `options.txt`, the server list and other files next to the folders.
    GameFiles,
    Worlds,
    Screenshots,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportItem {
    /// Use this in `include`.
    pub path: String,
    pub name: String,
    /// A folder that is offered as one thing.
    pub folder: bool,
    pub files: u32,
    pub size: u64,
    /// Suggested choice.
    pub selected: bool,
    pub enabled: bool,
    /// Catalogue the file is downloaded from instead of being inside the export.
    pub reference: Option<String>,
    /// False when the file would have to be inside and its licence does not say that is fine.
    pub may_embed: bool,
    pub licence: Option<String>,
    pub risks: Vec<PrivacyRisk>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportGroup {
    pub kind: ExportGroupKind,
    pub size: u64,
    pub items: Vec<ExportItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportPreview {
    pub groups: Vec<ExportGroup>,
    /// Suggested file name.
    pub file_name: String,
    /// Bytes inside the file with the suggested choice, before compression.
    pub embedded_size: u64,
    /// Files that would be downloaded by whoever installs it.
    pub referenced: u32,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PreviewParams {
    pub instance: String,
    pub format: ExportFormat,
    /// Look up files of unknown origin first. Needs the network.
    #[serde(default = "yes")]
    pub identify: bool,
}

/// One file of the game folder.
#[derive(Debug, Clone)]
struct Item {
    /// Without `.disabled`.
    path: String,
    disk: PathBuf,
    size: u64,
    entry: Option<ContentEntry>,
    enabled: bool,
}

fn group_of(path: &str) -> ExportGroupKind {
    use ExportGroupKind::*;
    match path.split_once('/').map(|(top, _)| top) {
        None => GameFiles,
        Some("mods" | "plugins") => Mods,
        Some("resourcepacks" | "texturepacks") => Resourcepacks,
        Some("shaderpacks") => Shaderpacks,
        Some("datapacks") => Datapacks,
        Some("config" | "defaultconfigs" | "kubejs" | "scripts" | "configureddefaults" | "global_packs" | "paxi" | "openloader") => Configs,
        Some("saves") => Worlds,
        Some("screenshots") => Screenshots,
        Some(_) => Other,
    }
}

/// Every file worth looking at, sorted by path.
fn walk(game: &Path) -> Result<Vec<(String, PathBuf, u64)>> {
    let mut out = vec![];
    if !game.is_dir() {
        return Ok(out);
    }
    let mut it = walkdir::WalkDir::new(game).min_depth(1).into_iter();
    while let Some(e) = it.next() {
        let e = e?;
        let Some(rel) = fsx::rel_str(game, e.path()) else { continue };
        if privacy::is_junk(&rel) {
            if e.file_type().is_dir() {
                it.skip_current_dir();
            }
            continue;
        }
        // Links could lead anywhere on this computer.
        if e.file_type().is_file() {
            out.push((rel, e.path().to_path_buf(), e.metadata()?.len()));
        }
    }
    out.sort();
    Ok(out)
}

/// Files that are neither mods and packs nor worlds: what a share code or a manifest may carry.
pub fn plain_files(game: &Path) -> Result<Vec<(String, PathBuf)>> {
    use ExportGroupKind::*;
    Ok(walk(game)?
        .into_iter()
        .filter(|(p, ..)| content_kind(p).is_none() && !matches!(group_of(p), Worlds | Screenshots))
        .map(|(p, d, _)| (p, d))
        .collect())
}

fn collect(game: &Path, entries: &[ContentEntry]) -> Result<Vec<Item>> {
    let by_path: HashMap<&str, &ContentEntry> = entries.iter().map(|e| (e.path.as_str(), e)).collect();
    Ok(walk(game)?
        .into_iter()
        .map(|(rel, disk, size)| {
            let (path, enabled) = split_disabled(&rel);
            let entry = by_path.get(path.as_str()).filter(|_| content_kind(&path).is_some()).map(|e| (*e).clone());
            Item { path, disk, size, entry, enabled }
        })
        .collect())
}

/// Licences that let anybody pass the file on. Unknown words count as "no".
fn is_free(licence: &str) -> bool {
    let lower = licence.to_ascii_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.contains(&"cc") && words.contains(&"by") {
        return !words.contains(&"nd");
    }
    let whole = ["mit", "isc", "zlib", "wtfpl", "unlicense", "cc0", "0bsd", "artistic", "osl"];
    let family = ["gpl", "lgpl", "agpl", "apache", "bsd", "mpl", "mozilla", "epl", "eupl"];
    words.iter().any(|w| whole.contains(w) || family.iter().any(|f| w.starts_with(f))) || lower.contains("public domain")
}

fn reference(e: &ContentEntry, format: ExportFormat) -> Option<String> {
    let o = e.origin.as_ref()?;
    match format {
        ExportFormat::Mrpack => (o.provider == "modrinth").then(|| o.provider.clone()),
        ExportFormat::Curseforge => (o.provider == "curseforge" && o.version_id.parse::<u32>().is_ok()).then(|| o.provider.clone()),
        ExportFormat::Pumice => Some(o.provider.clone()),
        ExportFormat::Multimc => None,
    }
}

fn licence(disk: &Path, kind: ContentKind) -> Option<String> {
    matches!(kind, ContentKind::Mod | ContentKind::Plugin).then(|| modfile::inspect(disk).ok()?.primary(None)?.license.clone())?
}

fn default_choice(i: &Item, risks: &[PrivacyRisk]) -> bool {
    use ExportGroupKind::*;
    let quiet = !risks
        .iter()
        .any(|r| matches!(r, PrivacyRisk::Credential | PrivacyRisk::Secret | PrivacyRisk::Personal | PrivacyRisk::ServerAddress));
    quiet && i.enabled && matches!(group_of(&i.path), Mods | Resourcepacks | Shaderpacks | Datapacks | Configs)
}

fn risks(i: &Item) -> Vec<PrivacyRisk> {
    if i.entry.is_some() || matches!(group_of(&i.path), ExportGroupKind::Worlds | ExportGroupKind::Screenshots) {
        return vec![];
    }
    // Large files are data, not settings.
    let bytes = if i.size <= 2 * 1024 * 1024 { std::fs::read(&i.disk).unwrap_or_default() } else { vec![0] };
    privacy::risks_in(&i.path, &bytes)
}

async fn gather(ctx: &Ctx, inst: &Instance, identify: bool) -> Result<Vec<Item>> {
    let mut entries = scan::scan(ctx, &inst.id).await?.entries;
    if identify && entries.iter().any(|e| e.origin.is_none()) {
        entries = crate::share::identify(ctx, inst).await;
    }
    let game = ctx.paths.game_dir(&inst.id);
    fsx::blocking(move || collect(&game, &entries)).await
}

pub async fn preview(ctx: &Ctx, p: PreviewParams) -> Result<ExportPreview> {
    let inst = ctx.instances.find(&p.instance)?;
    let items = gather(ctx, &inst, p.identify).await?;
    let format = p.format;
    let name = format!("{}.{}", fsx::sanitize_filename(&inst.name), format.extension());
    fsx::blocking(move || {
        let rows = par_map(&items, |i| {
            let risks = risks(i);
            let reference = i.entry.as_ref().and_then(|e| reference(e, format));
            let licence = i.entry.as_ref().filter(|_| reference.is_none()).and_then(|e| licence(&i.disk, e.kind));
            let may_embed =
                i.entry.is_none() || reference.is_some() || format == ExportFormat::Multimc || licence.as_deref().is_some_and(is_free);
            ExportItem {
                selected: default_choice(i, &risks),
                path: i.path.clone(),
                name: i.entry.as_ref().map_or_else(|| i.path.rsplit('/').next().unwrap_or(&i.path).to_string(), |e| e.name.clone()),
                folder: false,
                files: 1,
                size: i.size,
                enabled: i.enabled,
                reference,
                may_embed,
                licence,
                risks,
            }
        });
        let embedded_size = rows.iter().filter(|r| r.selected && r.reference.is_none() && r.may_embed).map(|r| r.size).sum();
        let referenced = rows.iter().filter(|r| r.selected && r.reference.is_some()).count() as u32;
        let mut groups: BTreeMap<ExportGroupKind, BTreeMap<String, ExportItem>> = BTreeMap::new();
        for r in rows {
            let kind = group_of(&r.path);
            // A world has thousands of files and is one thing.
            let depth = match kind {
                ExportGroupKind::Worlds => 2,
                ExportGroupKind::Screenshots | ExportGroupKind::Other => 1,
                _ => 0,
            };
            let parts: Vec<&str> = r.path.split('/').collect();
            let folder = depth > 0 && parts.len() > depth;
            let path = if folder { parts[..depth].join("/") } else { r.path.clone() };
            let slot = groups.entry(kind).or_default().entry(path.clone());
            slot.and_modify(|x| {
                x.files += 1;
                x.size += r.size;
                x.selected &= r.selected;
                x.risks.extend(&r.risks);
                x.risks.sort_unstable();
                x.risks.dedup();
            })
            .or_insert_with(|| {
                let name = if folder { path.rsplit('/').next().unwrap_or(&path).to_string() } else { r.name.clone() };
                ExportItem { path, name, folder, ..r }
            });
        }
        let groups = groups
            .into_iter()
            .map(|(kind, items)| {
                let items: Vec<ExportItem> = items.into_values().collect();
                ExportGroup { kind, size: items.iter().map(|i| i.size).sum(), items }
            })
            .collect();
        Ok(ExportPreview { groups, file_name: name, embedded_size, referenced })
    })
    .await
}

// ---------------------------------------------------------------- packs.export

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportParams {
    pub instance: String,
    pub format: ExportFormat,
    /// Paths, folders or globs (`config/**`). Empty takes the suggested choice of the preview.
    #[serde(default)]
    pub include: Vec<String>,
    /// Defaults to the name of the instance.
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    /// File to write.
    pub path: PathBuf,
    /// Mods whoever installs the pack may leave out, by path.
    #[serde(default)]
    pub optional_mods: Vec<String>,
    /// Put these files inside although their licence does not say so. Only for files you have
    /// permission to share.
    #[serde(default)]
    pub embed: Vec<String>,
    /// Also hand over the notes of the instance, in the formats that have room for them.
    #[serde(default)]
    pub notes: bool,
    #[serde(default = "yes")]
    pub identify: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EmbeddedFile {
    pub path: String,
    pub name: String,
    pub licence: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub path: PathBuf,
    pub size: u64,
    pub sha1: String,
    /// Mods and packs that are downloaded on install.
    pub referenced: u32,
    /// Mods and packs that are inside the file. Settings are not listed.
    pub embedded: Vec<EmbeddedFile>,
    pub left_out: Vec<LeftOut>,
}

/// What goes where, before a format gives it shape.
#[derive(Default)]
struct Plan {
    refs: Vec<Item>,
    /// `(item, licence)` of mods and packs, no licence for plain files.
    inside: Vec<(Item, Option<String>)>,
    left: Vec<LeftOut>,
}

fn choose(items: Vec<Item>, include: &[String], embed: &[String], format: ExportFormat) -> Plan {
    let looked = par_map(&items, |i| {
        let chosen = if include.is_empty() { default_choice(i, &risks(i)) } else { matches_any(include, &i.path) };
        if !chosen {
            return None;
        }
        let referenced = i.entry.as_ref().is_some_and(|e| reference(e, format).is_some());
        let licence = i.entry.as_ref().filter(|_| !referenced).and_then(|e| licence(&i.disk, e.kind));
        Some((referenced, licence))
    });
    let mut plan = Plan::default();
    for (i, seen) in items.into_iter().zip(looked) {
        let Some((referenced, licence)) = seen else { continue };
        let left = |reason| LeftOut { path: i.path.clone(), name: i.entry.as_ref().map_or(i.path.clone(), |e| e.name.clone()), reason };
        if privacy::is_credential(&i.path) {
            // Not even when asked: nobody means to publish a login.
            plan.left.push(left(LeftOutReason::Private));
        } else if referenced {
            plan.refs.push(i);
        } else if i.entry.is_none()
            || format == ExportFormat::Multimc
            || licence.as_deref().is_some_and(is_free)
            || matches_any(embed, &i.path)
        {
            plan.inside.push((i, licence));
        } else {
            plan.left.push(left(LeftOutReason::Licence));
        }
    }
    plan
}

pub fn export(ctx: &Ctx, p: ExportParams) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&p.instance)?;
    if !p.path.is_absolute() || p.path.is_dir() {
        return Err(Error::invalid("Choose the file to write"));
    }
    if p.path.starts_with(ctx.paths.instance(&inst.id)) {
        return Err(Error::invalid("Save the file outside the instance").hint("Otherwise the next export would contain this one."));
    }
    let spec = TaskSpec::new("packs.export", text!("task.packs.export", "Exporting {name}", name = inst.name)).subject(&inst.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, task| async move { export_now(&ctx, &inst, p, &task).await }))
}

pub async fn export_now(ctx: &Ctx, inst: &Instance, p: ExportParams, task: &TaskCtx) -> Result<ExportResult> {
    task.stage(text!("task.packs.collect", "Collecting files"));
    let items = gather(ctx, inst, p.identify).await?;
    let (format, include, embed) = (p.format, p.include.clone(), p.embed.clone());
    let mut plan = fsx::blocking(move || Ok(choose(items, &include, &embed, format))).await?;
    if plan.refs.is_empty() && plan.inside.is_empty() {
        return Err(Error::invalid("There is nothing to export").hint("Choose at least one file."));
    }
    if format != ExportFormat::Curseforge {
        find_addresses(ctx, &mut plan).await?;
    }
    let java = crate::game::required_java(ctx, &inst.mc_version).await;
    let (mut inst, dir, t) = (inst.clone(), ctx.paths.instance(&inst.id), task.clone());
    if !p.notes {
        inst.notes.clear();
    }
    task.stage(text!("task.packs.write", "Writing the file"));
    fsx::blocking(move || {
        let name = p.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).unwrap_or(&inst.name).to_string();
        let head = Head {
            name,
            version: p.version.clone().unwrap_or_else(|| "1.0.0".into()),
            summary: p.summary.clone().unwrap_or_default(),
            java,
        };
        // Beside the target: a cancelled export must not destroy an older file.
        let tmp = p.path.with_file_name(format!(".{}.part", p.path.file_name().unwrap_or_default().to_string_lossy()));
        let written = (|| {
            let mut z = Zip::create(&tmp)?;
            t.total(plan.inside.iter().map(|(i, _)| i.size).sum(), Unit::Bytes);
            match p.format {
                ExportFormat::Mrpack => write_mrpack(&mut z, &inst, &head, &plan, &p.optional_mods, &t)?,
                ExportFormat::Curseforge => write_curseforge(&mut z, &inst, &head, &plan, &p.optional_mods, &t)?,
                ExportFormat::Pumice => write_pumice(&mut z, &inst, &head, &plan, &p.optional_mods, &dir, &t)?,
                ExportFormat::Multimc => write_multimc(&mut z, &inst, &head, &plan, &dir, &t)?,
            }
            z.finish()?;
            fsx::rename_retry(&tmp, &p.path).with_ctx(|| format!("Writing {}", p.path.display()))
        })();
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        written?;
        let (sha1, size) = sha1_file(&p.path)?;
        Ok(ExportResult {
            path: p.path,
            size,
            sha1,
            referenced: plan.refs.len() as u32,
            embedded: plan
                .inside
                .into_iter()
                .filter_map(|(i, licence)| i.entry.map(|e| EmbeddedFile { path: i.path, name: e.name, licence }))
                .collect(),
            left_out: plan.left,
        })
    })
    .await
}

/// Modrinth's address of each referenced file, for entries that were saved without one.
async fn find_addresses(ctx: &Ctx, plan: &mut Plan) -> Result<()> {
    let missing: Vec<(String, String)> = plan
        .refs
        .iter()
        .filter_map(|i| i.entry.as_ref()?.origin.as_ref())
        .filter(|o| o.provider == "modrinth" && o.url.is_none())
        .map(|o| (o.project_id.clone(), o.version_id.clone()))
        .collect();
    if missing.is_empty() {
        return Ok(());
    }
    let found: HashMap<String, _> =
        catalogue::get(ctx, "modrinth")?.exact(ctx, &missing).await?.into_iter().map(|v| (v.id.clone(), v)).collect();
    for i in &mut plan.refs {
        let Some(e) = &mut i.entry else { continue };
        let Some(o) = e.origin.as_mut().filter(|o| o.provider == "modrinth" && o.url.is_none()) else { continue };
        let file = found
            .get(&o.version_id)
            .and_then(|v| v.files.iter().find(|f| f.sha1.as_deref().is_some_and(|h| h.eq_ignore_ascii_case(&e.sha1))));
        o.url = file.and_then(|f| f.url.clone());
    }
    // Withdrawn from Modrinth: whoever installs the pack could not get it.
    let (ok, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut plan.refs)
        .into_iter()
        .partition(|i| i.entry.as_ref().and_then(|e| e.origin.as_ref()).is_none_or(|o| o.provider != "modrinth" || o.url.is_some()));
    plan.refs = ok;
    plan.left.extend(gone.into_iter().map(|i| LeftOut {
        name: i.entry.map_or(i.path.clone(), |e| e.name),
        path: i.path,
        reason: LeftOutReason::NotPublic,
    }));
    Ok(())
}

struct Head {
    name: String,
    version: String,
    summary: String,
    java: Option<u32>,
}

/// A zip whose bytes depend on nothing but its content: fixed dates, fixed order.
struct Zip(zip::ZipWriter<std::io::BufWriter<std::fs::File>>);

impl Zip {
    fn create(path: &Path) -> Result<Self> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p)?;
        }
        Ok(Self(zip::ZipWriter::new(std::io::BufWriter::new(
            std::fs::File::create(path).with_ctx(|| format!("Creating {}", path.display()))?,
        ))))
    }

    fn start(&mut self, name: &str, size: u64) -> Result<()> {
        let ext = name.trim_end_matches(DISABLED).rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        let packed = matches!(ext.as_str(), "jar" | "zip" | "png" | "ogg" | "webp" | "jpg" | "gz" | "mca");
        let options = zip::write::SimpleFileOptions::default()
            .last_modified_time(zip::DateTime::default())
            .unix_permissions(0o644)
            .large_file(size >= u32::MAX as u64)
            .compression_method(if packed { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated });
        Ok(self.0.start_file(name, options)?)
    }

    fn bytes(&mut self, name: &str, b: &[u8]) -> Result<()> {
        self.start(name, b.len() as u64)?;
        Ok(self.0.write_all(b)?)
    }

    fn json<T: Serialize>(&mut self, name: &str, v: &T) -> Result<()> {
        let mut b = serde_json::to_vec_pretty(v)?;
        b.push(b'\n');
        self.bytes(name, &b)
    }

    fn file(&mut self, name: &str, i: &Item, t: &TaskCtx) -> Result<()> {
        t.check()?;
        let mut f = std::fs::File::open(&i.disk).with_ctx(|| format!("Opening {}", i.path))?;
        self.start(name, i.size)?;
        t.advance(std::io::copy(&mut f, &mut self.0)?);
        Ok(())
    }

    fn finish(self) -> Result<()> {
        self.0.finish()?.flush()?;
        Ok(())
    }
}

/// Name on disk, with `.disabled` when it is switched off.
fn real_path(i: &Item) -> String {
    if i.enabled { i.path.clone() } else { format!("{}{DISABLED}", i.path) }
}

fn sha512(i: &Item) -> Result<String> {
    match i.entry.as_ref().and_then(|e| e.sha512.clone()) {
        Some(h) if h.len() == 128 => Ok(h.to_ascii_lowercase()),
        _ => hash_file(&i.disk, &Hash::Sha512(String::new())),
    }
}

fn write_mrpack(z: &mut Zip, inst: &Instance, head: &Head, plan: &Plan, optional: &[String], t: &TaskCtx) -> Result<()> {
    let mut dependencies = BTreeMap::from([("minecraft".to_string(), inst.mc_version.clone())]);
    if let Some(l) = &inst.loader {
        let key = match l.kind {
            LoaderKind::Fabric => "fabric-loader",
            LoaderKind::Quilt => "quilt-loader",
            LoaderKind::Forge => "forge",
            LoaderKind::Neoforge => "neoforge",
            LoaderKind::Optifine => {
                return Err(
                    Error::unsupported("This format cannot describe an instance with OptiFine alone").hint("Export it as a .pumice file.")
                );
            }
        };
        dependencies.insert(key.into(), exact(&l.version)?);
    }
    let files = plan
        .refs
        .iter()
        .map(|i| {
            let e = i.entry.as_ref().ctx("The file has no origin")?;
            let url = e.origin.as_ref().and_then(|o| o.url.clone()).with_ctx(|| format!("{} has no download address", i.path))?;
            let need = if matches_any(optional, &i.path) { "optional" } else { "required" };
            Ok(mrpack::IndexFile {
                path: real_path(i),
                hashes: mrpack::Hashes { sha1: e.sha1.clone(), sha512: sha512(i)? },
                env: Some(mrpack::Env { client: need.into(), server: if e.side == Side::Client { "unsupported" } else { need }.into() }),
                downloads: vec![url],
                file_size: i.size,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let summary = Some(head.summary.clone()).filter(|s| !s.is_empty());
    z.json(
        mrpack::INDEX,
        &mrpack::Index {
            format_version: 1,
            game: "minecraft".into(),
            version_id: head.version.clone(),
            name: head.name.clone(),
            summary,
            files,
            dependencies,
        },
    )?;
    plan.inside.iter().try_for_each(|(i, _)| z.file(&format!("overrides/{}", real_path(i)), i, t))
}

fn exact(version: &str) -> Result<String> {
    if version.is_empty() {
        return Err(Error::invalid("The loader has no exact version yet").hint("Start or repair the instance once, then export it."));
    }
    Ok(version.to_string())
}

fn write_curseforge(z: &mut Zip, inst: &Instance, head: &Head, plan: &Plan, optional: &[String], t: &TaskCtx) -> Result<()> {
    let mod_loaders = match &inst.loader {
        None => vec![],
        Some(l) if l.kind == LoaderKind::Optifine => return Err(Error::unsupported("CurseForge packs cannot use OptiFine alone")),
        Some(l) => {
            let v = exact(&l.version)?;
            // The first NeoForge builds carried the game version.
            let v = if l.kind == LoaderKind::Neoforge && inst.mc_version == "1.20.1" { format!("1.20.1-{v}") } else { v };
            vec![curseforge::ModLoader { id: format!("{}-{v}", l.kind.as_str()), primary: true }]
        }
    };
    let ids = |i: &Item| {
        let o = i.entry.as_ref()?.origin.as_ref()?;
        Some((o.project_id.parse::<u32>().ok()?, o.version_id.parse::<u32>().ok()?))
    };
    let files = plan
        .refs
        .iter()
        .filter_map(|i| {
            let (project_id, file_id) = ids(i)?;
            Some(curseforge::File { project_id, file_id, required: !matches_any(optional, &i.path) && i.enabled })
        })
        .collect();
    let recommended_ram = match inst.overrides.memory {
        Some(MemoryChoice::Fixed { max_mb, .. }) => Some(max_mb),
        _ => None,
    };
    z.json(
        "manifest.json",
        &curseforge::Manifest {
            minecraft: curseforge::Minecraft { version: inst.mc_version.clone(), mod_loaders, recommended_ram },
            manifest_type: "minecraftModpack".into(),
            manifest_version: 1,
            name: head.name.clone(),
            version: head.version.clone(),
            author: String::new(),
            files,
            overrides: "overrides".into(),
        },
    )?;
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let list: String = plan
        .refs
        .iter()
        .filter_map(|i| {
            Some(format!(
                "<li><a href=\"https://www.curseforge.com/projects/{}\">{}</a></li>\n",
                ids(i)?.0,
                escape(&i.entry.as_ref()?.name)
            ))
        })
        .collect();
    z.bytes("modlist.html", format!("<ul>\n{list}</ul>\n").as_bytes())?;
    plan.inside.iter().try_for_each(|(i, _)| z.file(&format!("overrides/{}", real_path(i)), i, t))
}

/// The description of an instance, without anything that only makes sense on this computer.
pub fn spec(inst: &Instance, java: Option<u32>) -> manifest::Spec {
    let o = &inst.overrides;
    manifest::Spec {
        game: inst.game,
        mc_version: inst.mc_version.clone(),
        loader: inst.loader.clone(),
        java_major: java,
        memory: match o.memory {
            Some(MemoryChoice::Fixed { min_mb, max_mb }) => Some((min_mb, max_mb)),
            _ => None,
        },
        jvm_preset: o.jvm_preset.clone(),
        jvm_args: privacy::safe_jvm_args(o.jvm_args.iter().flatten()).0,
        game_args: vec![],
        width: o.width,
        height: o.height,
        icon: inst.look.icon.clone().filter(|i| i.starts_with("block:") || i.starts_with("https://")),
        color: inst.look.color.clone(),
        notes: inst.notes.clone(),
        tags: inst.tags.clone(),
    }
}

fn describe(i: &Item, optional: bool) -> Result<manifest::File> {
    let e = i.entry.as_ref();
    // The lock may be older than the file.
    let sha1 = match e {
        Some(e) if !e.sha1.is_empty() => e.sha1.clone(),
        _ => sha1_file(&i.disk)?.0,
    };
    let origin = e.and_then(|e| e.origin.clone());
    Ok(manifest::File {
        path: i.path.clone(),
        sha1,
        sha512: e.is_some().then(|| sha512(i)).transpose()?,
        size: i.size,
        name: e.map(|e| e.name.clone()).unwrap_or_default(),
        kind: e.map(|e| e.kind),
        enabled: i.enabled,
        optional,
        urls: origin.iter().filter_map(|o| o.url.clone()).collect(),
        origin: origin.map(|o| pumice_base::content::Origin { url: None, ..o }),
        embedded: false,
        data: None,
    })
}

fn write_pumice(z: &mut Zip, inst: &Instance, head: &Head, plan: &Plan, optional: &[String], dir: &Path, t: &TaskCtx) -> Result<()> {
    let mut m = manifest::Manifest {
        format: "pumice".into(),
        format_version: 1,
        name: head.name.clone(),
        version: head.version.clone(),
        summary: head.summary.clone(),
        instance: spec(inst, head.java),
        files: vec![],
        not_included: plan.left.iter().filter(|l| l.reason != LeftOutReason::Private).map(|l| l.name.clone()).collect(),
        root_hash: String::new(),
    };
    let mut picture = None;
    if let Some(file) = inst.look.icon.as_deref().and_then(|i| i.strip_prefix("file:")) {
        let ext = file.rsplit('.').next().unwrap_or("png").to_ascii_lowercase();
        if let Ok(b) = fsx::safe_join(dir, file).and_then(|p| Ok(std::fs::read(p)?)) {
            m.instance.icon = Some(format!("file:icon.{ext}"));
            picture = Some((format!("icon.{ext}"), b));
        }
    }
    for i in &plan.refs {
        m.files.push(describe(i, matches_any(optional, &i.path))?);
    }
    for (i, _) in &plan.inside {
        m.files.push(manifest::File { embedded: true, ..describe(i, matches_any(optional, &i.path))? });
    }
    let bytes = m.seal()?;
    z.bytes(manifest::INDEX, &bytes)?;
    if let Some((name, b)) = picture {
        z.bytes(&name, &b)?;
    }
    plan.inside.iter().try_for_each(|(i, _)| z.file(&format!("{}{}", manifest::FILES, i.path), i, t))
}

fn write_multimc(z: &mut Zip, inst: &Instance, head: &Head, plan: &Plan, dir: &Path, t: &TaskCtx) -> Result<()> {
    let mut components = vec![json!({ "uid": "net.minecraft", "version": inst.mc_version, "important": true })];
    if let Some(l) = &inst.loader {
        let uid = match l.kind {
            LoaderKind::Fabric => "net.fabricmc.fabric-loader",
            LoaderKind::Quilt => "org.quiltmc.quilt-loader",
            LoaderKind::Forge => "net.minecraftforge",
            LoaderKind::Neoforge => "net.neoforged",
            LoaderKind::Optifine => return Err(Error::unsupported("Prism and MultiMC cannot use OptiFine alone")),
        };
        components.push(json!({ "uid": uid, "version": exact(&l.version)? }));
    }
    z.json("mmc-pack.json", &json!({ "formatVersion": 1, "components": components }))?;
    let quote = |s: &str| {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\r', "").replace('\n', "\\n").replace('\t', "\\t"))
    };
    let mut cfg = format!("[General]\nConfigVersion=1.3\nInstanceType=OneSix\nname={}\n", quote(&head.name));
    let notes = if head.summary.is_empty() { &inst.notes } else { &head.summary };
    if !notes.is_empty() {
        cfg += &format!("notes={}\n", quote(notes));
    }
    if let Some(MemoryChoice::Fixed { min_mb, max_mb }) = inst.overrides.memory {
        cfg += &format!("OverrideMemory=true\nMinMemAlloc={min_mb}\nMaxMemAlloc={max_mb}\n");
    }
    let args = privacy::safe_jvm_args(inst.overrides.jvm_args.iter().flatten()).0;
    if !args.is_empty() {
        let line: Vec<String> = args.iter().map(|a| if a.contains(' ') { format!("'{a}'") } else { a.clone() }).collect();
        cfg += &format!("OverrideJavaArgs=true\nJvmArgs={}\n", quote(&line.join(" ")));
    }
    let picture = inst.look.icon.as_deref().and_then(|i| i.strip_prefix("file:")).and_then(|f| {
        let ext = f.rsplit('.').next()?.to_ascii_lowercase();
        Some((format!("pumice_icon.{ext}"), std::fs::read(fsx::safe_join(dir, f).ok()?).ok()?))
    });
    if picture.is_some() {
        cfg += "iconKey=pumice_icon\n";
    }
    z.bytes("instance.cfg", cfg.as_bytes())?;
    if let Some((name, b)) = picture {
        z.bytes(&name, &b)?;
    }
    plan.refs.iter().chain(plan.inside.iter().map(|(i, _)| i)).try_for_each(|i| z.file(&format!(".minecraft/{}", real_path(i)), i, t))
}

// ---------------------------------------------------------------- manifests for followed instances

/// Inline settings files of a published manifest, all together.
const MAX_INLINE: u64 = 4 * 1024 * 1024;

/// A manifest that stands alone: mods by reference, small settings files inside.
pub async fn standalone(
    ctx: &Ctx,
    inst: &Instance,
    name: String,
    version: String,
    include: &crate::share::ShareInclude,
    identify: bool,
) -> Result<(manifest::Manifest, Vec<LeftOut>)> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let items = gather(ctx, inst, identify).await?;
    let content: Vec<Item> = items.iter().filter(|i| i.entry.is_some()).cloned().collect();
    let mut plan = Plan::default();
    for i in content {
        if i.entry.as_ref().is_some_and(|e| e.origin.is_some()) {
            plan.refs.push(i);
        } else {
            plan.left.push(LeftOut { name: i.entry.map_or(i.path.clone(), |e| e.name), path: i.path, reason: LeftOutReason::NotPublic });
        }
    }
    find_addresses(ctx, &mut plan).await?;
    let java = crate::game::required_java(ctx, &inst.mc_version).await;
    let (inst, inc, game) = (inst.clone(), include.clone(), ctx.paths.game_dir(&inst.id));
    fsx::blocking(move || {
        let mut m = manifest::Manifest {
            format: "pumice".into(),
            format_version: 1,
            name,
            version,
            summary: String::new(),
            instance: spec(&inst, java),
            files: vec![],
            not_included: vec![],
            root_hash: String::new(),
        };
        if !inc.settings {
            (m.instance.memory, m.instance.jvm_args, m.instance.jvm_preset, m.instance.width, m.instance.height) =
                (None, vec![], None, None, None);
        }
        if !inc.look {
            (m.instance.icon, m.instance.color) = (None, None);
        }
        // Notes and tags are the owner's own words to themself.
        (m.instance.notes, m.instance.tags) = (String::new(), vec![]);
        for i in &plan.refs {
            m.files.push(describe(i, false)?);
        }
        let inline = |m: &mut manifest::Manifest, path: String, b: &[u8]| -> Result<()> {
            let file = manifest::File {
                sha1: hex::encode(Sha1::digest(b)),
                path,
                sha512: None,
                size: b.len() as u64,
                name: String::new(),
                kind: None,
                enabled: true,
                optional: false,
                origin: None,
                urls: vec![],
                embedded: false,
                data: Some(STANDARD.encode(b)),
            };
            m.files.push(file);
            if m.files.iter().filter(|f| f.data.is_some()).map(|f| f.size).sum::<u64>() > MAX_INLINE {
                return Err(Error::invalid("Those settings files are too large to publish").hint("Choose fewer files."));
            }
            Ok(())
        };
        let (_, servers, _) = crate::share::small_files(&game, &crate::share::ShareInclude { configs: vec![], ..inc.clone() })?;
        if inc.options || inc.keybinds {
            let text = std::fs::read_to_string(game.join("options.txt")).unwrap_or_default();
            inline(&mut m, "options.txt".into(), crate::share::filter_options(&text, inc.options, inc.keybinds).as_bytes())?;
        }
        if !servers.is_empty() {
            inline(&mut m, "servers.dat".into(), &crate::nbt::write_servers(&servers))?;
        }
        for i in items.iter().filter(|i| i.entry.is_none() && matches_any(&inc.configs, &i.path)) {
            if matches!(i.path.as_str(), "options.txt" | "servers.dat")
                || content_kind(&i.path).is_some()
                || group_of(&i.path) == ExportGroupKind::Worlds
            {
                continue;
            }
            let left = |reason| LeftOut { path: i.path.clone(), name: i.path.rsplit('/').next().unwrap_or(&i.path).into(), reason };
            if i.size > MAX_INLINE {
                plan.left.push(left(LeftOutReason::TooLarge));
            } else if privacy::is_credential(&i.path) || !risks(i).is_empty() {
                plan.left.push(left(LeftOutReason::Private));
            } else {
                inline(&mut m, i.path.clone(), &std::fs::read(&i.disk)?)?;
            }
        }
        m.not_included = plan.left.iter().filter(|l| l.reason == LeftOutReason::NotPublic).map(|l| l.name.clone()).collect();
        m.not_included.sort();
        Ok((m, plan.left))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn licences() {
        for l in [
            "MIT",
            "LGPL-3.0-only",
            "GPL-3.0",
            "Apache-2.0",
            "MPL-2.0",
            "CC0-1.0",
            "The Unlicense",
            "CC-BY-SA-4.0",
            "GNU LGPLv3",
            "BSD-3-Clause",
            "The MIT License",
        ] {
            assert!(is_free(l), "{l}");
        }
        for l in [
            "All Rights Reserved",
            "ARR",
            "Custom",
            "",
            "CC-BY-ND-4.0",
            "CC-BY-NC-ND-4.0",
            "Proprietary",
            "Polyform Shield",
            "Limited",
            "LicenseRef-All-Rights-Reserved",
        ] {
            assert!(!is_free(l), "{l}");
        }
    }
}
