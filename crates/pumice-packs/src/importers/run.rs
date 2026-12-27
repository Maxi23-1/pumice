//! `importers.run`.

use super::history::{self, ImportedInstance};
use super::{Found, Icon, Launcher, copy, list, origin_key, root_of};
use crate::util::delete_instance;
use pumice_base::content::Origin;
use pumice_base::instance::JavaChoice;
use pumice_base::prelude::*;
use pumice_base::settings::MemoryChoice;
use pumice_base::tasks::Unit;
use pumice_content::scan;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImportMode {
    /// Everything but logs and caches.
    #[default]
    Copy,
    /// The same without worlds, for when disk space is short.
    WithoutWorlds,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ImportParams {
    pub launcher: Launcher,
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// Ids from `importers.scan`. Omit to import every instance not imported before.
    #[serde(default)]
    pub instances: Option<Vec<String>>,
    #[serde(default)]
    pub mode: ImportMode,
    /// Memory, Java, window size and Java arguments.
    #[serde(default = "crate::share::yes")]
    pub settings: bool,
    #[serde(default = "crate::share::yes")]
    pub playtime: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub source_id: String,
    pub name: String,
    /// The new instance, or null when it failed.
    pub instance: Option<String>,
    pub bytes: u64,
    pub warnings: Vec<Text>,
    pub error: Option<Error>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ImportResult {
    /// Id for `importers.undo`. Null when nothing was imported.
    pub id: Option<String>,
    pub instances: Vec<ImportOutcome>,
}

pub fn start(ctx: &Ctx, p: ImportParams) -> Result<TaskInfo> {
    let spec = TaskSpec::new("importers.run", text!("task.importers.run", "Importing from {name}", name = p.launcher.title()));
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, task| async move { run(&ctx, p, &task).await }))
}

pub(super) async fn run(ctx: &Ctx, p: ImportParams, task: &TaskCtx) -> Result<ImportResult> {
    let c = ctx.clone();
    let (l, path) = (p.launcher, p.path.clone());
    let (root, all) = fsx::blocking(move || {
        let root = root_of(&c, l, path)?;
        let all = list(&c, l, &root)?;
        Ok((root, all))
    })
    .await?;
    let ours = ctx.instances.list();
    let chosen: Vec<Found> = match &p.instances {
        Some(ids) => {
            if let Some(gone) = ids.iter().find(|i| !all.iter().any(|f| &f.id == *i)) {
                return Err(Error::not_found(format!("{} has no instance called \"{gone}\"", l.title())));
            }
            all.into_iter().filter(|f| ids.contains(&f.id)).collect()
        }
        None => {
            all.into_iter().filter(|f| !ours.iter().any(|i| i.imported_from.as_deref() == Some(&origin_key(l, &root, &f.id)))).collect()
        }
    };

    // Several profiles of the official launcher live in one folder; its worlds go to the first.
    let mut folders: Vec<PathBuf> = vec![];
    let mut plans = vec![];
    for f in chosen {
        let game = f.sources.first().map(|s| s.0.clone());
        let repeat = game.as_ref().is_some_and(|g| folders.contains(g));
        folders.extend(game);
        let worlds = p.mode == ImportMode::Copy && !repeat;
        let (f, plan) = fsx::blocking(move || {
            let plan = copy::plan(&f, worlds)?;
            Ok((f, plan))
        })
        .await?;
        plans.push((f, plan, repeat && p.mode == ImportMode::Copy));
    }
    task.total(plans.iter().flat_map(|(_, p, _)| p).map(|e| e.size).sum(), Unit::Bytes);

    let mut out = vec![];
    let mut made: Vec<ImportedInstance> = vec![];
    let mut shared = copy::Shared::new();
    let mut stopped = None;
    for (f, plan, without_worlds) in plans {
        task.stage(text!("task.importers.copy", "Copying {name}", name = f.name));
        let mut o = ImportOutcome {
            source_id: f.id.clone(),
            name: f.name.clone(),
            instance: None,
            bytes: 0,
            warnings: f.warnings.clone(),
            error: None,
        };
        if without_worlds {
            o.warnings.push(text!(
                "importers.sharedFolder",
                "It shares its folder with another imported instance, so the worlds were copied only once"
            ));
        }
        match one(ctx, &p, &root, f, plan, &mut shared, &mut o, task).await {
            Ok(m) => {
                o.instance = Some(m.id.clone());
                made.push(m);
            }
            Err(e) if e.is_cancelled() => {
                stopped = Some(e);
                break;
            }
            Err(e) => o.error = Some(e),
        }
        out.push(o);
    }
    let id = if made.is_empty() { None } else { Some(history::record(ctx, l, &root, made).await?) };
    // What was finished before the user stopped stays, and is in the history to be undone.
    match stopped {
        Some(e) => Err(e),
        None => Ok(ImportResult { id, instances: out }),
    }
}

#[allow(clippy::too_many_arguments)]
async fn one(
    ctx: &Ctx,
    p: &ImportParams,
    root: &Path,
    f: Found,
    plan: Vec<copy::Entry>,
    shared: &mut copy::Shared,
    o: &mut ImportOutcome,
    task: &TaskCtx,
) -> Result<ImportedInstance> {
    if f.mc_version.is_empty() {
        return Err(Error::unsupported(format!("The Minecraft version of {} could not be worked out", f.name))
            .hint("Create an instance with the right version and copy its folders by hand."));
    }
    let mut i = Instance::new(String::new(), f.name.clone(), f.mc_version.clone(), f.loader.clone());
    i.game = f.setup.game;
    i.group = f.group.clone();
    i.notes = f.notes.clone();
    i.pack = f.pack.clone();
    i.created_at = f.created.unwrap_or(i.created_at);
    i.imported_from = Some(origin_key(p.launcher, root, &f.id));
    if p.playtime {
        (i.last_played, i.play_time_secs, i.launches) = (f.last_played, f.play_secs, f.launches);
    }
    if p.settings {
        let s = &f.setup;
        i.overrides.memory = s.memory.map(|(min_mb, max_mb)| MemoryChoice::Fixed { min_mb, max_mb });
        i.overrides.jvm_args = Some(s.jvm_args.clone()).filter(|a| !a.is_empty());
        (i.overrides.width, i.overrides.height) = (s.width, s.height);
        // A Java inside the other launcher disappears with it; ours is downloaded when needed.
        if let Some(j) = f.java.as_ref().filter(|j| j.is_file() && !j.starts_with(root)) {
            i.java = JavaChoice::Path { path: j.clone() };
        }
    }
    let i = ctx.instances.create(i)?;
    let done = fill(ctx, &i, &f, plan, shared, o, task).await;
    if done.is_err() {
        // Half an instance helps nobody, and the original is untouched.
        shared.retain(|_, owner| *owner != i.id);
        let _ = delete_instance(ctx, &i.id, true);
    }
    done
}

async fn fill(
    ctx: &Ctx,
    i: &Instance,
    f: &Found,
    plan: Vec<copy::Entry>,
    shared: &mut copy::Shared,
    o: &mut ImportOutcome,
    task: &TaskCtx,
) -> Result<ImportedInstance> {
    let (c, t, id) = (ctx.clone(), task.clone(), i.id.clone());
    let mut held = std::mem::take(shared);
    let (result, held) = fsx::blocking(move || {
        // Named by id: two instances may have the same name.
        let r = copy::run(&c, plan, &id, &id, &mut held, &t);
        Ok((r, held))
    })
    .await?;
    *shared = held;
    let (bytes, left) = result?;
    o.bytes = bytes;
    for (folder, owner) in left {
        let owner = ctx.instances.get(&owner).map(|i| i.name.clone()).unwrap_or(owner);
        o.warnings.push(text!(
            "importers.sharedLink",
            "The folder {folder} is shared between instances and was copied into {owner}",
            folder = folder,
            owner = owner
        ));
    }
    if let Some((ext, b)) = f.icon.as_ref().and_then(Icon::read) {
        let file = format!("icon-{}.{ext}", now_ms());
        fsx::write_atomic(&ctx.paths.instance(&i.id).join(&file), &b)?;
        ctx.instances.update(&i.id, |i| i.look.icon = Some(format!("file:{file}")))?;
    }
    // What the other launcher knew about its mods saves a lookup later.
    let mut lock = scan::scan(ctx, &i.id).await?;
    let mut changed = false;
    for e in lock.entries.iter_mut().filter(|e| e.origin.is_none()) {
        let file = e.path.rsplit('/').next().unwrap_or(&e.path).to_ascii_lowercase();
        if let Some((provider, project, version)) = f.origins.get(&file) {
            e.origin = Some(Origin {
                provider: provider.clone(),
                project_id: project.clone(),
                version_id: version.clone(),
                slug: None,
                url: None,
            });
            changed = true;
        }
    }
    if changed {
        lock.save(ctx, &i.id)?;
    }
    let game = ctx.paths.game_dir(&i.id);
    let print = fsx::blocking(move || history::fingerprint(&game)).await?;
    Ok(ImportedInstance {
        id: i.id.clone(),
        name: i.name.clone(),
        source: i.imported_from.clone().unwrap_or_default(),
        fingerprint: print,
        launches: i.launches,
    })
}
