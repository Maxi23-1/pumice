//! Making servers, changing them, and taking them away.

use crate::model::*;
use crate::properties::Properties;
use crate::{backup, eula, flags, live, ports, process, schema, software, store, tunnels};
use pumice_base::content::{ContentEntry, ContentKind, Side};
use pumice_base::instance::JavaChoice;
use pumice_base::prelude::*;
use pumice_content::model::Environment;
use pumice_content::{modfile, modrinth, scan};
use pumice_game::tuning::hardware::Hardware;
use pumice_worlds::worlds::{self, World};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorldRef {
    /// Id or exact name.
    pub instance: String,
    /// Folder name inside `saves`.
    pub world: String,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct CreateServerParams {
    pub name: String,
    /// Not needed with `fromInstance`.
    pub software: Option<Software>,
    /// Not needed with `fromInstance` or `world`. Accepts `latest`.
    pub mc_version: Option<String>,
    /// Build number, or version of the loader. Left out: the newest finished one.
    pub build: Option<String>,
    pub memory_mb: Option<u32>,
    pub port: Option<u16>,
    /// Make a server that matches this instance: the same version, loader and server-side mods.
    pub from_instance: Option<String>,
    /// Copy this world, to play it with friends. The original is not touched.
    pub world: Option<WorldRef>,
    /// The user read and accepts <https://www.minecraft.net/eula>. Never set it without asking.
    pub accept_eula: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CopiedMod {
    pub name: String,
    pub path: String,
    pub reason: Text,
}

/// Result of the task of `hosting.create`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct CreatedServer {
    pub server: String,
    /// The software has no finished build for this version yet, so a test version was installed.
    pub experimental: bool,
    pub mods: Vec<CopiedMod>,
    /// Left out because they only work in the game.
    pub skipped: Vec<CopiedMod>,
    /// Copied, but nobody says whether they work on a server.
    pub unsure: Vec<CopiedMod>,
}

pub fn free_port(ctx: &App, except: Option<&str>) -> Result<u16> {
    let taken: Vec<u16> = store::list(ctx).into_iter().filter(|s| Some(s.id.as_str()) != except).map(|s| s.port).collect();
    ports::pick(&taken, ports::is_free)
}

pub fn apply_install(s: &mut Server, software: Software, i: software::Installed) {
    s.software = software;
    s.mc_version = i.mc_version;
    s.build = i.build;
    s.experimental = i.experimental;
    s.java_major = i.java_major;
    s.launch_args = i.launch_args;
    s.recommended_flags = i.flags;
}

pub async fn create(ctx: &Ctx, p: CreateServerParams) -> Result<TaskInfo> {
    if !p.accept_eula {
        return Err(eula::required());
    }
    let inst = p.from_instance.as_deref().map(|i| ctx.instances.find(i)).transpose()?;
    let world = match &p.world {
        Some(w) => {
            let i = ctx.instances.find(&w.instance)?;
            Some((World::find(ctx, &i.id, &w.world)?, i))
        }
        None => None,
    };
    if inst.as_ref().is_some_and(|i| i.game != pumice_base::instance::GameKind::Java) {
        return Err(Error::unsupported("Servers can only be made from instances of Minecraft: Java Edition"));
    }
    let software = match (p.software, &inst) {
        (Some(s), _) => s,
        (None, Some(i)) => Software::of_loader(i.loader.as_ref().map(|l| l.kind))?,
        // A world alone: what it was played with decides, so that nothing in it gets lost.
        (None, None) => match &world {
            Some((_, i)) => Software::of_loader(i.loader.as_ref().map(|l| l.kind))?,
            None => Software::Paper,
        },
    };
    let mc = p
        .mc_version
        .clone()
        .or_else(|| inst.as_ref().map(|i| i.mc_version.clone()))
        .or_else(|| world.as_ref().map(|(_, i)| i.mc_version.clone()))
        .ok_or_else(|| Error::invalid("Pick a Minecraft version for the server"))?;
    if let Some((w, _)) = &world {
        let info = worlds::level::info(w);
        if let Some(v) = &info.version
            && schema::older(&mc, v)
        {
            return Err(Error::conflict(format!("The world was last played with Minecraft {v} and cannot go back to {mc}"))
                .key("error.hosting.worldNewer")
                .hint(format!("Make the server with Minecraft {v} or newer.")));
        }
    }
    // The same loader version as the instance, when both are of the same kind.
    let build = p.build.clone().or_else(|| {
        let l = inst.as_ref().or(world.as_ref().map(|(_, i)| i))?.loader.as_ref()?;
        (software.loader() == Some(l.kind) && !l.version.is_empty()).then(|| l.version.clone())
    });

    let c = ctx.clone();
    let hw = Hardware::read(false);
    let wanted_port = p.port;
    let port = fsx::blocking(move || match wanted_port {
        Some(0) => Err(Error::invalid("The port must be 1 to 65535")),
        Some(p) => Ok(p),
        None => free_port(&c, None),
    })
    .await?;
    let mods = inst.as_ref().map_or(0, |i| std::fs::read_dir(ctx.paths.game_dir(&i.id).join("mods")).map_or(0, |d| d.count() as u32));
    let memory_mb = p.memory_mb.unwrap_or_else(|| flags::suggested_mb(&hw, software, mods));
    flags::check_memory(&hw, memory_mb)?;
    let name = match p.name.trim() {
        "" => world
            .as_ref()
            .map(|(w, _)| w.folder.clone())
            .or(inst.as_ref().map(|i| i.name.clone()))
            .ok_or_else(|| Error::invalid("The server needs a name"))?,
        n => n.chars().take(80).collect(),
    };

    let id = store::free_id(ctx, &name);
    let dir = store::dir(ctx, &id);
    std::fs::create_dir_all(&dir)?;
    eula::accept(&dir)?;
    let record = Server {
        id: id.clone(),
        name: name.clone(),
        software,
        mc_version: mc,
        build,
        experimental: false,
        java_major: 0,
        java: JavaChoice::Auto,
        memory_mb,
        jvm_preset: JvmPreset::Auto,
        jvm_args: vec![],
        recommended_flags: vec![],
        launch_args: vec![],
        port,
        auto_restart: true,
        keep_running: false,
        backups: BackupPolicy::default(),
        content: vec![],
        icon: None,
        notes: String::new(),
        created_at: now_ms(),
        last_started: None,
        from_instance: inst.as_ref().map(|i| i.id.clone()),
        startups: vec![],
    };
    store::save(ctx, &record)?;
    let spec = TaskSpec::new("hosting.files.create", text!("hosting.task.create", "Creating the server {name}", name = name)).subject(&id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, t| async move {
        let r = fill(&ctx, &record, inst.as_deref(), world.as_ref().map(|(w, _)| w), &t).await;
        if r.as_ref().is_err_and(|e| e.is_cancelled()) {
            // Nothing of the user is in there yet, only copies.
            let c = ctx.clone();
            let _ = fsx::blocking(move || fsx::remove_all(&store::dir(&c, &record.id))).await;
            ctx.events.emit(Event::HostingChanged { server: id });
        }
        r
    }))
}

async fn fill(ctx: &Ctx, s: &Server, inst: Option<&Instance>, world: Option<&World>, task: &TaskCtx) -> Result<CreatedServer> {
    let dir = store::dir(ctx, &s.id);
    let mut out = CreatedServer { server: s.id.clone(), ..Default::default() };
    if let Some(w) = world {
        task.stage(text!("hosting.stage.world", "Copying the world"));
        copy_world(ctx, w, &dir).await?;
    }
    let installed = software::install(ctx, &dir, s.software, &s.mc_version, s.build.as_deref(), &task.phase(0.05, 0.85)).await?;
    out.experimental = installed.experimental;
    task.check()?;
    let mut content = vec![];
    if let (Some(i), Extends::Mods) = (inst, s.software.extends()) {
        task.stage(text!("hosting.stage.mods", "Copying the mods that belong on a server"));
        content = copy_mods(ctx, i, &dir, &mut out).await?;
    }
    task.check()?;
    store::update(ctx, &s.id, |r| {
        apply_install(r, s.software, installed);
        r.content = content;
    })?;
    Ok(out)
}

async fn copy_world(ctx: &Ctx, w: &World, dir: &Path) -> Result<()> {
    let (ctx, w, dir) = (ctx.clone(), w.clone(), dir.to_path_buf());
    fsx::blocking(move || {
        // Refuses a world that is open in the game: half of it would still be in memory.
        let _lock = w.lock(&ctx)?;
        fsx::copy_dir_filtered(&w.dir, &dir.join("world"), &|p| p != Path::new("session.lock"))?;
        let info = worlds::level::info(&w);
        let file = dir.join("server.properties");
        let mut p = Properties::load(&file)?;
        p.set("level-name", "world");
        let word = |v: Value| v.as_str().map(str::to_string);
        if let Some(m) = info.game_mode.and_then(|m| word(json!(m))) {
            p.set("gamemode", &m);
        }
        if let Some(d) = info.difficulty.and_then(|d| word(json!(d))) {
            p.set("difficulty", &d);
        }
        p.set("hardcore", if info.hardcore { "true" } else { "false" });
        p.save(&file)
    })
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerSide {
    Yes,
    No,
    Unsure,
}

/// Whether a mod belongs on a server. `own` is what its file says, `catalogue` what Modrinth says.
pub fn server_side(own: Side, catalogue: Option<Environment>) -> ServerSide {
    match (own, catalogue) {
        // The loader itself would refuse to load it.
        (Side::Client, _) => ServerSide::No,
        (_, Some(Environment::Client)) => ServerSide::No,
        (Side::Server, _) | (_, Some(_)) => ServerSide::Yes,
        // "Both" is also what files say that never thought about it.
        (Side::Both, None) => ServerSide::Unsure,
    }
}

async fn copy_mods(ctx: &Ctx, inst: &Instance, dir: &Path, out: &mut CreatedServer) -> Result<Vec<ContentEntry>> {
    let lock = scan::scan(ctx, &inst.id).await?;
    let mods: Vec<ContentEntry> = lock.entries.into_iter().filter(|e| e.kind == ContentKind::Mod && e.enabled).collect();
    let hashes: Vec<String> = mods.iter().map(|m| m.sha1.clone()).collect();
    let known = if hashes.is_empty() {
        Default::default()
    } else {
        // Without the catalogue the files still say something.
        modrinth::by_sha1(ctx, &hashes).await.unwrap_or_else(|e| {
            tracing::warn!("Modrinth did not say which mods belong on a server: {e}");
            Default::default()
        })
    };
    let loader = inst.loader.as_ref().map(|l| l.kind.as_str().to_string());
    let (game, dir) = (ctx.paths.game_dir(&inst.id), dir.to_path_buf());
    let (kept, mods, skipped, unsure) = fsx::blocking(move || {
        let (mut kept, mut yes, mut no, mut unsure) = (vec![], vec![], vec![], vec![]);
        for mut e in mods {
            let from = fsx::safe_join(&game, &e.path)?;
            let own = modfile::inspect(&from).ok().and_then(|m| m.primary(loader.as_deref()).map(|m| m.side)).unwrap_or(e.side);
            let env = known.get(&e.sha1.to_ascii_lowercase()).and_then(|v| v.environment);
            let verdict = server_side(own, env);
            let note = |reason| CopiedMod { name: e.name.clone(), path: e.path.clone(), reason };
            match verdict {
                ServerSide::No if own == Side::Client => {
                    no.push(note(text!("hosting.mod.clientOnly", "Its file says that it only works in the game.")));
                    continue;
                }
                ServerSide::No => {
                    no.push(note(text!("hosting.mod.clientCatalogue", "Modrinth lists it as only useful in the game.")));
                    continue;
                }
                ServerSide::Yes => yes.push(note(text!("hosting.mod.server", "Works on servers."))),
                ServerSide::Unsure => {
                    unsure.push(note(text!(
                        "hosting.mod.unsure",
                        "Nothing says whether it works on a server. If the server does not start, switch it off first."
                    )));
                }
            }
            let to = fsx::safe_join(&dir, &e.path)?;
            if let Some(p) = to.parent() {
                std::fs::create_dir_all(p)?;
            }
            fsx::copy_file(&from, &to)?;
            e.side = own;
            kept.push(e);
        }
        // Mods must be set up alike on both sides, or players cannot join.
        for folder in ["config", "defaultconfigs", "kubejs", "scripts"] {
            let from = game.join(folder);
            if from.is_dir() && !kept.is_empty() {
                fsx::copy_dir(&from, &dir.join(folder))?;
            }
        }
        Ok((kept, yes, no, unsure))
    })
    .await?;
    (out.mods, out.skipped, out.unsure) = (mods, skipped, unsure);
    Ok(kept)
}

// ---------------------------------------------------------------- change

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct UpdateServerParams {
    pub server: String,
    pub name: Option<String>,
    /// Empty removes it.
    pub icon: Option<String>,
    pub notes: Option<String>,
    pub memory_mb: Option<u32>,
    pub port: Option<u16>,
    pub java: Option<JavaChoice>,
    /// Java version to use with the automatic choice.
    pub java_major: Option<u32>,
    pub jvm_preset: Option<JvmPreset>,
    pub jvm_args: Option<Vec<String>>,
    pub auto_restart: Option<bool>,
    /// Go on when the launcher closes. Takes effect on the next start.
    pub keep_running: Option<bool>,
    pub backups: Option<BackupPolicy>,
}

pub async fn update(ctx: &Ctx, p: UpdateServerParams) -> Result<Server> {
    let s = store::find(ctx, &p.server)?;
    if let Some(mb) = p.memory_mb {
        flags::check_memory(&Hardware::read(false), mb)?;
    }
    if p.port == Some(0) {
        return Err(Error::invalid("The port must be 1 to 65535"));
    }
    if p.java_major.is_some_and(|v| !(8..100).contains(&v)) {
        return Err(Error::invalid("That is not a Java version"));
    }
    if p.jvm_args.iter().flatten().any(|a| a.contains(['\n', '\r', '\0'])) {
        return Err(Error::invalid("Java options cannot contain line breaks"));
    }
    if let Some(port) = p.port {
        set_properties(ctx, &s, BTreeMap::from([("server-port".to_string(), Some(port.to_string()))])).await?;
    }
    store::try_update(ctx, &s.id, |s| {
        if let Some(n) = p.name {
            let n = n.trim();
            if n.is_empty() {
                return Err(Error::invalid("The server needs a name"));
            }
            s.name = n.chars().take(80).collect();
        }
        if let Some(i) = p.icon {
            s.icon = Some(i).filter(|i| !i.is_empty());
        }
        macro_rules! take {
            ($($f:ident),*) => { $(if let Some(v) = p.$f { s.$f = v; })* };
        }
        take!(notes, memory_mb, java, java_major, jvm_preset, jvm_args, auto_restart, keep_running, backups);
        Ok(())
    })
}

/// Write settings, now and, when the server runs, again after it stopped: it writes its own copy.
pub async fn set_properties(ctx: &Ctx, s: &Server, changes: BTreeMap<String, Option<String>>) -> Result<bool> {
    process::attach(ctx, s).await;
    let port = match changes.get("server-port") {
        Some(Some(p)) => {
            Some(p.trim().parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| Error::invalid("The port must be 1 to 65535"))?)
        }
        Some(None) => Some(ports::DEFAULT),
        None => None,
    };
    let dir = store::dir(ctx, &s.id);
    let (mc, c) = (s.mc_version.clone(), changes.clone());
    fsx::blocking(move || process::change_properties(&dir, &mc, &c)).await?;
    if let Some(port) = port {
        store::update(ctx, &s.id, |s| s.port = port)?;
    }
    let live = live::of(ctx, &s.id);
    let waiting = live.is_active();
    if waiting {
        live.state.lock().pending.extend(changes);
    }
    ctx.events.emit(Event::HostingChanged { server: s.id.clone() });
    Ok(waiting)
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct ChangeVersionParams {
    pub server: String,
    /// Left out: the version it has.
    pub mc_version: Option<String>,
    /// Left out: the kind it has.
    pub software: Option<Software>,
    /// Left out: the newest finished build.
    pub build: Option<String>,
    /// Go to an older version although the world may not survive it.
    pub allow_older: bool,
}

/// Update, switch or repair the software. Makes a backup first.
pub async fn change_version(ctx: &Ctx, p: ChangeVersionParams) -> Result<TaskInfo> {
    let s = store::find(ctx, &p.server)?;
    process::ensure_stopped(ctx, &s).await?;
    process::ensure_free(ctx, &s)?;
    let mc = p.mc_version.unwrap_or_else(|| s.mc_version.clone());
    let software = p.software.unwrap_or(s.software);
    let dir = store::dir(ctx, &s.id);
    let has_world = process::world_of(&dir, &Properties::load(&dir.join("server.properties"))?).is_some_and(|w| w.dir.is_dir());
    if has_world && !p.allow_older && schema::older(&mc, &s.mc_version) {
        return Err(Error::conflict(format!("The world was made with Minecraft {} and cannot be opened by {mc}", s.mc_version))
            .key("error.hosting.older")
            .hint("Restore a backup from before the update, or make a new server.")
            .details(json!({ "needs": "allowOlder" })));
    }
    let spec = TaskSpec::new(
        "hosting.files.version",
        text!(
            "hosting.task.version",
            "Installing {software} {version} for {name}",
            software = software.name(),
            version = mc,
            name = s.name
        ),
    )
    .subject(&s.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, t| async move {
        if has_world {
            backup::create(&ctx, &s, backup::HostBackupReason::BeforeUpdate, None, &t.phase(0.0, 0.3)).await?;
        }
        let i = software::install(&ctx, &store::dir(&ctx, &s.id), software, &mc, p.build.as_deref(), &t.phase(0.3, 1.0)).await?;
        store::update(&ctx, &s.id, |s| apply_install(s, software, i))
    }))
}

pub async fn duplicate(ctx: &Ctx, server: &str, name: Option<String>) -> Result<TaskInfo> {
    let s = store::find(ctx, server)?;
    process::ensure_stopped(ctx, &s).await?;
    process::ensure_free(ctx, &s)?;
    let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("{} (2)", s.name));
    let id = store::free_id(ctx, &name);
    let spec = TaskSpec::new("hosting.files.duplicate", text!("hosting.task.duplicate", "Copying {name}", name = s.name)).subject(&s.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, _| async move {
        fsx::blocking(move || {
            let (from, to) = (store::dir(&ctx, &s.id), store::dir(&ctx, &id));
            let keep = |p: &Path| {
                let n = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                let top = p.components().count() == 1;
                n != "session.lock" && !(top && matches!(n, "run.json" | "server.json" | "logs" | "crash-reports"))
            };
            let made = Server { id: id.clone(), name, port: free_port(&ctx, None)?, created_at: now_ms(), last_started: None, ..s };
            let copy = || -> Result<()> {
                fsx::copy_dir_filtered(&from, &to, &keep)?;
                let file = to.join("server.properties");
                let mut p = Properties::load(&file)?;
                p.set("server-port", &made.port.to_string());
                p.save(&file)?;
                store::save(&ctx, &made)
            };
            copy().inspect_err(|_| {
                let _ = fsx::remove_all(&to);
            })?;
            Ok(made)
        })
        .await
    }))
}

pub async fn delete(ctx: &Ctx, server: &str, with_backups: bool, permanent: bool) -> Result<()> {
    let s = store::find(ctx, server)?;
    process::ensure_stopped(ctx, &s).await?;
    process::ensure_free(ctx, &s)?;
    tunnels::server_stopped(ctx, &s.id, false).await;
    // Cancels a restart that is waiting.
    live::of(ctx, &s.id).state.lock().run += 1;
    let (c, id) = (ctx.clone(), s.id.clone());
    fsx::blocking(move || {
        // The backups first: when they do not fit in the trash, the server is still there to ask again.
        if with_backups {
            fsx::dispose(&backup::dir(&c, &id), permanent)?;
        }
        fsx::dispose(&store::dir(&c, &id), permanent)
    })
    .await?;
    live::forget(ctx, &s.id);
    ctx.events.emit(Event::HostingChanged { server: s.id });
    Ok(())
}
