//! Turning a draft into a `.zip`, for a friend or for an instance.

use super::draft::{self, Draft};
use crate::formats::{Compat, format_of};
use crate::pack::Pack;
use crate::{cache, options, paths, undo};
use pumice_base::hooks;
use pumice_base::prelude::*;
use pumice_base::tasks::Unit;
use pumice_base::zipx;

/// Tells which draft a zip was made from, so that a newer one may take its place.
const MARK: &str = "pumice-pack.json";

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudioBuilt")]
pub struct Built {
    pub path: PathBuf,
    pub size: u64,
    pub files: usize,
    /// Name inside `resourcepacks`, when it went into an instance.
    pub file: Option<String>,
    pub enabled: bool,
    /// The instance has another version of the game, which may complain about the pack.
    pub wrong_version: bool,
    /// Pass it to `respack.undo` to take the pack out again.
    pub undo: Option<String>,
}

fn write(ctx: &Ctx, d: &Draft, to: &Path, t: &TaskCtx) -> Result<Built> {
    let folder = draft::files(ctx, &d.id)?;
    let mut files: Vec<String> = walkdir::WalkDir::new(&folder)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| fsx::rel_str(&folder, e.path()))
        .filter(|p| !paths::is_junk(p) && p != MARK)
        .collect();
    // The description first: some programs only look at the start.
    files.sort_by_key(|p| (p != "pack.mcmeta", p != "pack.png", p.clone()));
    t.total(files.len() as u64, Unit::Items);
    let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let tmp = to.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let pack = || -> Result<()> {
        let mut w = zipx::Writer::create(&tmp)?;
        for p in &files {
            t.check()?;
            w.add_file(p, &fsx::safe_join(&folder, p)?)?;
            t.advance(1);
        }
        w.add_bytes(MARK, json!({ "draft": d.id, "madeWith": "Pumice" }).to_string().as_bytes())?;
        w.finish()
    };
    let done = pack().and_then(|()| {
        cache::forget(ctx, to);
        fsx::rename_retry(&tmp, to).map_err(|e| {
            Error::from(e).context(format!("Saving {name}")).hint("If the game is open with this pack, close it and try again.")
        })
    });
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let size = std::fs::metadata(to)?.len();
    Ok(Built { path: to.into(), size, files: files.len(), file: None, enabled: false, wrong_version: false, undo: None })
}

pub async fn to_file(ctx: Ctx, id: String, path: PathBuf) -> Result<TaskInfo> {
    if !path.is_absolute() || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
        return Err(Error::invalid("The pack must be saved as a .zip file"));
    }
    let c = ctx.clone();
    let d = fsx::blocking(move || draft::load(&c, &id)).await?;
    let spec = TaskSpec::new("studio.export", text!("task.studio.export", "Save {name}", name = d.name)).subject(&d.id);
    Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move { fsx::blocking(move || write(&ctx, &d, &path, &t)).await }))
}

fn made_from(file: &Path, id: &str) -> bool {
    let mark = || zipx::read_json::<_, Value>(&mut zipx::open(file).ok()?, MARK).ok()?;
    mark().is_some_and(|v| v["draft"] == id)
}

/// The file it had last time, or the first free name.
fn file_name(d: &Draft, folder: &Path, instance: &str) -> String {
    let stem = fsx::sanitize_filename(&d.name);
    let free = |n: &str| {
        let f = folder.join(n);
        !folder.join(format!("{n}.disabled")).exists() && (!f.exists() || made_from(&f, &d.id))
    };
    let last = d.installed.get(instance).filter(|n| made_from(&folder.join(n), &d.id) && n.starts_with(&stem));
    last.cloned().unwrap_or_else(|| {
        (1u32..).map(|n| if n == 1 { format!("{stem}.zip") } else { format!("{stem} ({n}).zip") }).find(|n| free(n)).unwrap_or(stem)
    })
}

pub async fn install(ctx: Ctx, id: String, instance: String, enable: bool) -> Result<TaskInfo> {
    let inst = ctx.instances.find(&instance)?;
    let c = ctx.clone();
    let d = fsx::blocking(move || draft::load(&c, &id)).await?;
    if ctx.tasks.busy("studio.install", &d.id) {
        return Err(Error::conflict("This pack is already being saved"));
    }
    let title = text!("task.studio.install", "Put {name} into {instance}", name = d.name, instance = inst.name);
    let spec = TaskSpec::new("studio.install", title).subject(&d.id);
    Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
        hooks::before_change(&ctx, &inst.id, text!("respack.reason.studio", "Before adding the texture pack {name}", name = d.name)).await;
        let c = ctx.clone();
        let i = inst.clone();
        let built = fsx::blocking(move || place(&c, d, &i, enable, &t)).await?;
        ctx.events.emit(Event::ContentChanged { instance: inst.id.clone() });
        Ok(built)
    }))
}

fn place(ctx: &Ctx, mut d: Draft, inst: &Instance, enable: bool, t: &TaskCtx) -> Result<Built> {
    let game = ctx.paths.game_dir(&inst.id);
    let folder = game.join("resourcepacks");
    std::fs::create_dir_all(&folder)?;
    let name = file_name(&d, &folder, &inst.id);
    let file = folder.join(&name);
    let before = undo::before(ctx, &inst.id, &file)?;
    let mut built = write(ctx, &d, &file, t)?;
    let format = format_of(ctx, &inst.mc_version)?.format;
    built.wrong_version = Pack::open(&file)?.meta.compat(format) != Compat::Compatible;
    let last = d.installed.insert(inst.id.clone(), name.clone()).filter(|l| *l != name);
    if enable {
        let path = game.join("options.txt");
        let now = std::fs::read(&path).unwrap_or_default();
        // It takes the place of the pack it was made from, and of its own older file.
        let replaces: Vec<String> = d.original.iter().filter(|_| d.instance.as_deref() == Some(&inst.id)).chain(&last).cloned().collect();
        let next = options::enable(&now, format.major, &name, &replaces);
        if next != now {
            fsx::write_atomic(&path, &next)?;
        }
        built.enabled = true;
    }
    // The pack got another name since: the old file would be a second copy.
    if let Some(old) = last.map(|l| folder.join(l)).filter(|f| made_from(f, &d.id)) {
        cache::forget(ctx, &old);
        fsx::trash_or_remove(&old)?;
    }
    fsx::write_json(&draft::dir(ctx, &d.id)?.join("draft.json"), &d)?;
    draft::announce(ctx, &d.id);
    built.file = Some(name);
    built.undo = Some(undo::after(ctx, before));
    Ok(built)
}
