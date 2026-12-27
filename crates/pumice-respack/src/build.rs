//! Writing the merged pack.
//!
//! The same input always gives the same bytes: files are sorted, dates are fixed and nothing
//! about the machine is stored.

use crate::formats::{Compat, Format, FormatRange, NEW_STYLE};
use crate::mcmeta::{self, OVERLAYS_SINCE, Output};
use crate::pack::{Pack, crc32};
use crate::paths::ITEM_DEFINITIONS_SINCE;
use crate::plan::{self, Plan};
use crate::project::{self, OverlayMode, Project};
use crate::resolve::{Asset, Outcome, Resolved, Resolver};
use crate::{cache, lenient, options, par, png, undo};
use pumice_base::hooks;
use pumice_base::prelude::*;
use pumice_base::store::sha1_file;
use pumice_base::tasks::Unit;
use serde_json::Map;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::time::Instant;
use zip::CompressionMethod;
use zip::write::{PreparedZipFile, SimpleFileOptions, ZipWriter};

/// Name of the file that records where every asset comes from.
pub const PROVENANCE: &str = "pumice-merge.json";
/// Files held in memory at once.
const WINDOW_FILES: usize = 512;
const WINDOW_BYTES: u64 = 48 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackBuildParams")]
pub struct BuildParams {
    /// Project id.
    pub project: String,
    /// Put the pack in the `resourcepacks` folder of this instance.
    #[serde(default)]
    pub instance: Option<String>,
    /// Write it here instead: an existing folder, or a file ending in `.zip`.
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Select the merged pack in the game's options and deselect the packs it replaces. Needs an
    /// instance. The game must be closed, because it rewrites its options when it exits.
    #[serde(default)]
    pub enable: bool,
    /// Replace a file that was not made by this function.
    #[serde(default)]
    pub overwrite: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackSkippedFile")]
pub struct SkippedFile {
    pub path: String,
    pub reason: String,
}

/// Result of the `respack.build` task.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RespackBuildReport")]
pub struct BuildReport {
    pub path: PathBuf,
    pub size: u64,
    pub sha1: String,
    pub files: usize,
    /// Files combined from several packs.
    pub merged: usize,
    /// Bytes saved by compressing images again.
    pub saved: u64,
    /// Overlay folders written, when they are kept.
    pub overlays: Vec<String>,
    /// Files that could not be read. For combined files the reason names the pack that was left
    /// out; the others are missing in the result.
    pub skipped: Vec<SkippedFile>,
    /// The pack is selected in the options of the instance.
    pub enabled: bool,
    /// The game version of the instance does not match the pack, so the game would deselect it.
    pub wrong_version: bool,
    pub took_ms: u64,
    /// Pass it to `respack.undo` to take the pack out of the instance again.
    pub undo: Option<String>,
}

struct Destination {
    file: PathBuf,
    instance: Option<Arc<Instance>>,
}

/// Start the build of a project.
pub async fn start(ctx: Ctx, p: BuildParams) -> Result<TaskInfo> {
    let c = ctx.clone();
    let id = p.project.clone();
    let project = fsx::blocking(move || project::load(&c, &id)).await?;
    if ctx.tasks.busy("respack.build", &project.id) {
        return Err(Error::conflict("This pack is already being built"));
    }
    let dest = destination(&ctx, &project, &p)?;
    if p.enable && dest.instance.is_none() {
        return Err(Error::invalid("Only a pack placed in an instance can be enabled"));
    }
    let spec =
        TaskSpec::new("respack.build", text!("task.respack.build", "Building {name}", name = project.name)).subject(project.id.clone());
    Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move { run(ctx, project, dest, p, t).await }))
}

fn destination(ctx: &Ctx, project: &Project, p: &BuildParams) -> Result<Destination> {
    if let Some(path) = &p.path {
        let path = std::path::absolute(path)?;
        let file = if path.is_dir() { path.join(project.file_name()) } else { path };
        let is_zip = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !is_zip {
            return Err(Error::invalid("The merged pack must be saved as a .zip file"));
        }
        return Ok(Destination { file, instance: None });
    }
    let id = p.instance.as_deref().or(project.instance.as_deref());
    let id = id.ok_or_else(|| Error::invalid("Choose where to save the merged pack").hint("Give an instance or a path."))?;
    let instance = ctx.instances.find(id)?;
    let file = ctx.paths.game_dir(&instance.id).join("resourcepacks").join(project.file_name());
    Ok(Destination { file, instance: Some(instance) })
}

async fn run(ctx: Ctx, project: Project, dest: Destination, p: BuildParams, t: TaskCtx) -> Result<BuildReport> {
    if let Some(i) = &dest.instance {
        hooks::before_change(&ctx, &i.id, text!("respack.reason.build", "Before adding the merged pack {name}", name = project.name)).await;
    }
    let c = ctx.clone();
    let (instance, report) = fsx::blocking(move || {
        t.stage(text!("task.respack.plan", "Comparing the packs"));
        let plan = plan::compute(&c, project::refresh(&c, project)?)?;
        plan.require_all()?;
        let before = dest.instance.as_ref().map(|i| undo::before(&c, &i.id, &dest.file)).transpose()?;
        let mut report = write(&c, &plan, &dest.file, p.overwrite, &t)?;
        if let Some(i) = &dest.instance {
            let format = crate::formats::format_of(&c, &i.mc_version)?.format;
            let fits = Pack::open(&dest.file)?.meta.compat(format) == Compat::Compatible;
            report.wrong_version = !fits;
            if p.enable {
                enable(&c, i, &plan, &dest.file, format.major)?;
                report.enabled = true;
            }
        }
        report.undo = before.map(|b| undo::after(&c, b));
        Ok((dest.instance, report))
    })
    .await?;
    if let Some(i) = instance {
        ctx.events.emit(Event::ContentChanged { instance: i.id.clone() });
    }
    Ok(report)
}

/// Select the result in `options.txt` in place of its sources.
fn enable(ctx: &Ctx, instance: &Instance, plan: &Plan, file: &Path, major: u32) -> Result<()> {
    let game = ctx.paths.game_dir(&instance.id);
    let folder = game.join("resourcepacks");
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let sources: Vec<String> = plan
        .project
        .sources
        .iter()
        .filter(|s| s.path.parent().is_some_and(|d| same_file(d, &folder)))
        .filter_map(|s| name(&s.path))
        .collect();
    let path = game.join("options.txt");
    let before = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(Error::from(e).context("Reading options.txt")),
    };
    let after = options::enable(&before, major, &name(file).unwrap_or_default(), &sources);
    if after != before {
        fsx::write_atomic(&path, &after)?;
    }
    Ok(())
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Where the bytes of one output file come from.
enum Content<'a> {
    Copy { source: usize, entry: usize },
    Merge(&'a Asset),
    Bytes(Vec<u8>),
}

struct OutFile<'a> {
    path: String,
    content: Content<'a>,
}

/// Files that apply to a range of formats.
struct Layer {
    dir: String,
    range: FormatRange,
    resolved: Resolved,
}

/// Write the pack to `file`. Blocking.
pub fn write(ctx: &Ctx, plan: &Plan, file: &Path, overwrite: bool, t: &TaskCtx) -> Result<BuildReport> {
    let started = Instant::now();
    let replace = check_destination(plan, file, overwrite)?;
    let resolver = plan.resolver()?;
    let target = plan.project.target.format;
    let keep = plan.project.output.overlays == OverlayMode::Keep;
    let wanted =
        plan.project.output.formats.unwrap_or_else(|| {
            if keep { shared_range(plan) } else { FormatRange { min: target, max: FormatRange::major(target.major).max } }
        });
    let range = Output::accepted_range(target, wanted);

    let base;
    let (resolved, layers) = if keep {
        base = resolver.resolve(None)?;
        let layers = layers(&resolver, plan, range)?;
        (&base, layers)
    } else {
        (&plan.resolved, vec![])
    };
    let mut files = Vec::with_capacity(resolved.assets.len() + 16);
    add_layer(&mut files, "", resolved, None, plan);
    let mut overlays = Vec::new();
    for l in &layers {
        let before = files.len();
        add_layer(&mut files, &format!("{}/", l.dir), &l.resolved, Some(resolved), plan);
        if files.len() > before {
            overlays.push((l.dir.clone(), l.range));
        }
    }
    let overlay_names = overlays.iter().map(|(d, _)| d.clone()).collect();
    root_files(&mut files, plan, range, overlays)?;
    files.sort_by(|a, b| a.path.cmp(&b.path));

    let parent = file.parent().ok_or_else(|| Error::invalid("Not a file"))?;
    std::fs::create_dir_all(parent).with_ctx(|| format!("Creating {}", parent.display()))?;
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let tmp = parent.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = pack_files(&resolver, plan, &files, &tmp, t).and_then(|mut report| {
        verify(&tmp, report.files, target)?;
        t.check()?;
        cache::forget(ctx, file);
        if replace {
            fsx::trash_or_remove(file)?;
        }
        fsx::rename_retry(&tmp, file).map_err(|e| {
            Error::from(e).context(format!("Saving {name}")).hint("If the game is open with this pack, close it and try again.")
        })?;
        let (sha1, size) = sha1_file(file)?;
        report = BuildReport {
            path: file.to_path_buf(),
            sha1,
            size,
            overlays: overlay_names,
            took_ms: started.elapsed().as_millis() as u64,
            ..report
        };
        Ok(report)
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// True when an existing file has to go to the trash first.
fn check_destination(plan: &Plan, file: &Path, overwrite: bool) -> Result<bool> {
    if plan.project.sources.iter().any(|s| same_file(&s.path, file)) {
        return Err(Error::conflict("The merged pack would replace one of its own sources").hint("Choose another file name."));
    }
    if file.is_dir() {
        return Err(Error::conflict(format!("{} is a folder", file.display())));
    }
    if !file.exists() {
        return Ok(false);
    }
    // An earlier build can be made again at any time, so it is replaced without asking.
    let ours = Pack::open(file).is_ok_and(|p| p.find(PROVENANCE).is_some());
    if !ours && !overwrite {
        return Err(Error::conflict(format!("{} already exists", file.display())).hint("Choose another name or allow replacing it."));
    }
    Ok(!ours)
}

/// Formats supported by every source at once, always including the target.
fn shared_range(plan: &Plan) -> FormatRange {
    let target = plan.project.target.format;
    let mut out = FormatRange { min: Format::new(1, 0), max: FormatRange::major(u32::MAX).max };
    let mut any = false;
    for r in plan.packs.iter().flatten().filter_map(|p| p.meta.declared()).filter(|r| r.contains(target)) {
        out = FormatRange { min: out.min.max(r.min), max: out.max.min(r.max) };
        any = true;
    }
    if any { out } else { FormatRange { min: target, max: FormatRange::major(target.major).max } }
}

/// Split the range where the set of overlays changes, and resolve each part.
fn layers(resolver: &Resolver<'_>, plan: &Plan, range: FormatRange) -> Result<Vec<Layer>> {
    let packs = || plan.packs.iter().flatten();
    let rules_change = [OVERLAYS_SINCE, ITEM_DEFINITIONS_SINCE, NEW_STYLE].map(|major| Format::new(major, 0));
    let mut starts: Vec<Format> = packs().flat_map(|p| &p.meta.overlays).flat_map(|o| o.bounds()).chain(rules_change).collect();
    starts.retain(|f| range.min < *f && *f <= range.max);
    starts.push(range.min);
    starts.sort();
    starts.dedup();
    // Item models are combined differently before and after 1.21.4, which only matters when more
    // than one pack has them.
    let with_items = packs().filter(|p| p.entries().iter().any(|e| e.path.contains("/models/item/"))).count();
    let items_matter = with_items > 1 && plan.project.output.combine_items;
    let old_items = |f: Format| items_matter && f.major < ITEM_DEFINITIONS_SINCE;
    let shape = |f: Format| (packs().map(|p| p.overlays_for(f)).collect::<Vec<_>>(), old_items(f));
    let mut parts: Vec<FormatRange> = Vec::new();
    for (i, &min) in starts.iter().enumerate() {
        let max = starts.get(i + 1).map_or(range.max, |n| n.predecessor());
        match parts.last_mut() {
            Some(last) if shape(last.min) == shape(min) => last.max = max,
            _ => parts.push(FormatRange { min, max }),
        }
    }
    let same_items = |f: Format| old_items(f) == old_items(plan.project.target.format);
    parts.retain(|r| r.min.major >= OVERLAYS_SINCE && (!same_items(r.min) || shape(r.min).0.iter().any(|o| !o.is_empty())));
    parts
        .into_iter()
        .map(|range| {
            let dir = format!("formats_{}_{}", range.min, range.max);
            Ok(Layer { dir, range, resolved: resolver.resolve(Some(range.min))? })
        })
        .collect()
}

/// Add the files of a layer, leaving out those that are the same in the layer below.
fn add_layer<'a>(files: &mut Vec<OutFile<'a>>, prefix: &str, r: &'a Resolved, below: Option<&Resolved>, plan: &Plan) {
    for a in &r.assets {
        if below.and_then(|b| b.find(&a.path)).is_some_and(|b| same_output(plan, a, b)) {
            continue;
        }
        let content = match &a.outcome {
            Outcome::Out(_) => continue,
            Outcome::Merged(_) => Content::Merge(a),
            Outcome::One(s) => match a.candidate(*s) {
                Some(c) => Content::Copy { source: *s, entry: c.entry },
                None => continue,
            },
        };
        files.push(OutFile { path: format!("{prefix}{}", a.path), content });
    }
    for m in &r.moved {
        if below.is_none_or(|b| !b.moved.contains(m)) {
            files.push(OutFile { path: format!("{prefix}{}", m.to), content: Content::Copy { source: m.source, entry: m.entry } });
        }
    }
}

fn same_output(plan: &Plan, a: &Asset, b: &Asset) -> bool {
    let entries = |x: &Asset| x.used().iter().filter_map(|s| Some((*s, x.candidate(*s)?.entry))).collect::<Vec<_>>();
    let (ea, eb) = (entries(a), entries(b));
    if ea == eb && a.kind == b.kind {
        return true;
    }
    let content = |e: &[(usize, usize)]| match e {
        [(s, i)] => plan.packs[*s].as_ref().map(|p| p.entry(*i)).and_then(|e| Some((e.size, e.crc?))),
        _ => None,
    };
    content(&ea).is_some() && content(&ea) == content(&eb)
}

/// `pack.mcmeta`, the icon, credits and the provenance file.
fn root_files(files: &mut Vec<OutFile<'_>>, plan: &Plan, range: FormatRange, overlays: Vec<(String, FormatRange)>) -> Result<()> {
    let project = &plan.project;
    let names: Vec<String> = project.sources.iter().map(|s| mcmeta::strip_codes(&s.name)).collect();
    let description = match project.output.description.trim() {
        "" => format!("Merged with Pumice: {}", names.join(", ")),
        d => d.to_string(),
    };
    let metas = plan.packs.iter().flatten().map(|p| &p.meta).collect();
    let meta = Output { description: &description, target: project.target.format, range, overlays, sources: metas }.render();
    files.push(OutFile { path: "pack.mcmeta".into(), content: Content::Bytes(serde_json::to_vec_pretty(&meta)?) });

    let icon_of = |s: usize| Some((s, plan.packs[s].as_ref()?.find("pack.png")?));
    let chosen = project.output.icon.as_ref().and_then(|id| project.source_index(id)).and_then(icon_of);
    if let Some((source, entry)) = chosen.or_else(|| (0..plan.packs.len()).find_map(icon_of)) {
        files.push(OutFile { path: "pack.png".into(), content: Content::Copy { source, entry } });
    }

    let mut sources = Vec::new();
    for (i, (s, pack)) in project.sources.iter().zip(&plan.packs).enumerate() {
        let Some(pack) = pack else { continue };
        let mut credits = Vec::new();
        for (entry, e) in pack.credits() {
            let path = format!("credits/{}/{}", s.id, e.path);
            credits.push(path.clone());
            files.push(OutFile { path, content: Content::Copy { source: i, entry } });
        }
        sources.push(json!({
            "name": names[i],
            "file": s.path.file_name().map(|n| n.to_string_lossy()),
            "sha1": s.sha1,
            "description": mcmeta::plain(&pack.meta.description),
            "credits": credits,
        }));
    }
    let mut assets = Map::new();
    for f in files.iter().filter(|f| f.path.contains("assets/")) {
        let from = match &f.content {
            Content::Copy { source, .. } => (*source).into(),
            Content::Merge(a) => json!(a.used()),
            Content::Bytes(_) => continue,
        };
        assets.insert(f.path.clone(), from);
    }
    assets.sort_keys();
    let provenance = json!({
        "generator": "Pumice",
        "version": 1,
        "note": "Every texture, sound and model belongs to the author of the pack it comes from. The numbers are positions in the list of sources.",
        "name": project.name,
        "minecraft": project.target.mc_version,
        "sources": sources,
        "assets": assets,
    });
    files.push(OutFile { path: PROVENANCE.into(), content: Content::Bytes(serde_json::to_vec(&provenance)?) });
    Ok(())
}

struct Ready {
    file: PreparedZipFile,
    saved: u64,
    merged: bool,
    /// Sources left out of a combined file, and why.
    broken: Vec<(usize, String)>,
}

fn pack_files(resolver: &Resolver<'_>, plan: &Plan, files: &[OutFile<'_>], tmp: &Path, t: &TaskCtx) -> Result<BuildReport> {
    let mut report = BuildReport {
        path: PathBuf::new(),
        size: 0,
        sha1: String::new(),
        files: 0,
        merged: 0,
        saved: 0,
        overlays: vec![],
        skipped: vec![],
        enabled: false,
        wrong_version: false,
        took_ms: 0,
        undo: None,
    };
    t.stage(text!("task.respack.write", "Writing the pack"));
    t.total(files.len() as u64, Unit::Items);
    let threads = if plan.project.output.optimize_png { par::workers() } else { par::readers() };
    let out = File::create(tmp).with_ctx(|| format!("Creating {}", tmp.display()))?;
    let mut zip = ZipWriter::new(BufWriter::with_capacity(1 << 20, out));
    let mut rest = files;
    while !rest.is_empty() {
        t.check()?;
        let mut bytes = 0;
        let count = rest
            .iter()
            .take(WINDOW_FILES)
            .take_while(|f| {
                let fits = bytes < WINDOW_BYTES;
                if let Content::Copy { source, entry } = f.content {
                    bytes += plan.packs[source].as_ref().map_or(0, |p| p.entry(entry).size);
                }
                fits
            })
            .count()
            .max(1);
        let (window, after) = rest.split_at(count);
        rest = after;
        // Chunks of one keep the threads busy when a few images are much slower than the rest.
        let chunk = if plan.project.output.optimize_png { 1 } else { 8 };
        for (f, ready) in window
            .iter()
            .zip(par::map(window, threads, chunk, |f| if t.is_cancelled() { Err(Error::cancelled()) } else { produce(resolver, plan, f) }))
        {
            match ready {
                Ok(r) => {
                    zip.add_prepared_file(r.file)?;
                    report.files += 1;
                    report.saved += r.saved;
                    report.merged += usize::from(r.merged);
                    report.skipped.extend(r.broken.into_iter().map(|(source, why)| SkippedFile {
                        path: f.path.clone(),
                        reason: format!("{}: {why}", plan.project.sources[source].name),
                    }));
                }
                Err(e) if e.is_cancelled() => return Err(e),
                Err(e) => report.skipped.push(SkippedFile { path: f.path.clone(), reason: e.message }),
            }
        }
        t.advance(count as u64);
    }
    let mut out = zip.finish()?;
    out.flush()?;
    out.get_ref().sync_data()?;
    Ok(report)
}

/// Read, combine, clean and compress one file.
fn produce(resolver: &Resolver<'_>, plan: &Plan, f: &OutFile<'_>) -> Result<Ready> {
    let settings = &plan.project.output;
    let mut was_deflated = false;
    let mut broken = Vec::new();
    let mut bytes = match &f.content {
        Content::Copy { source, entry } => {
            let e = plan.packs[*source].as_ref().map(|p| p.entry(*entry));
            was_deflated = e.is_some_and(|e| e.packed * 20 < e.size * 19);
            resolver.read(*source, *entry)?
        }
        Content::Merge(a) => {
            let m = resolver.merge(a)?;
            broken = m.broken;
            m.bytes
        }
        Content::Bytes(b) => b.clone(),
    };
    let ext = f.path.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();
    let mut saved = 0;
    if settings.minify_json
        && matches!(ext.as_str(), "json" | "mcmeta")
        && !matches!(f.content, Content::Bytes(_))
        && let Some(small) = lenient::minify(&bytes)
    {
        bytes = small;
    }
    if settings.optimize_png
        && ext == "png"
        && let Some(small) = png::optimize(&bytes, plan.project.target.format.major < 4)
    {
        saved = (bytes.len() - small.len()) as u64;
        was_deflated = false;
        bytes = small;
    }
    // Images and sounds are compressed already. Deflating them again only helps the few that
    // their own pack could compress.
    let packed = matches!(ext.as_str(), "png" | "ogg" | "jpg" | "jpeg" | "ttf" | "otf" | "zip") && !was_deflated;
    let options = |method, level| {
        SimpleFileOptions::default()
            .compression_method(method)
            .compression_level(level)
            .last_modified_time(zip::DateTime::default())
            .unix_permissions(0o644)
            .system(zip::System::Unix)
    };
    let stored = || PreparedZipFile::from_data(&f.path, options(CompressionMethod::Stored, None), &bytes);
    let mut file =
        if packed { stored()? } else { PreparedZipFile::from_data(&f.path, options(CompressionMethod::Deflated, Some(9)), &bytes)? };
    if !packed && file.compressed_size() >= file.uncompressed_size() {
        file = stored()?;
    }
    debug_assert_eq!(file.crc32(), crc32(&bytes));
    Ok(Ready { file, saved, merged: matches!(f.content, Content::Merge(_)), broken })
}

/// Open the result like the game would before it replaces anything.
fn verify(tmp: &Path, files: usize, target: Format) -> Result<()> {
    let p = Pack::open(tmp)?;
    if p.entries().len() != files || p.meta.compat(target) != Compat::Compatible {
        return Err(Error::internal("The merged pack did not pass its own check, so it was not saved"));
    }
    Ok(())
}
