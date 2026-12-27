//! Everyday commands. Each one is a short name for a method of the API plus a readable way to
//! print its answer; with `--json` the answer is printed as it is.

use crate::out::{self, Mode, field};
use clap::{Args, Subcommand, ValueEnum};
use pumice_core::Pumice;
use pumice_core::base::events::{Event, GamePhase, GameState};
use pumice_core::base::prelude::*;

type F<'a> = &'a dyn Fn(&Value) -> String;

/// Print the raw answer with `--json`, or hand it to `human`.
fn show(v: Value, mode: Mode, human: impl FnOnce(&Value)) -> Result<()> {
    if mode.json {
        out::pretty(&v)
    } else {
        human(&v)
    }
    Ok(())
}

fn rows(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn loader(v: &Value) -> String {
    match &v["loader"] {
        Value::Null => "vanilla".into(),
        l => format!("{} {}", field("kind")(l), field("version")(l)).trim_end().to_string(),
    }
}

/// Refuse to delete without `--yes`: programs must say it, and people get told what would go.
fn sure(yes: bool, what: String) -> Result<()> {
    if yes { Ok(()) } else { Err(Error::conflict(what).hint("Add --yes to go ahead.")) }
}

// ---- instances -------------------------------------------------------------------------------

#[derive(Subcommand)]
pub enum InstanceCmd {
    /// List instances, most recently played first.
    #[command(alias = "ls")]
    List,
    /// Show one instance.
    Show { instance: String },
    /// Create an instance and install the game.
    Create {
        name: String,
        /// Minecraft version, `latest` or `latest-snapshot`.
        #[arg(long = "version", short = 'v', default_value = "latest")]
        mc_version: String,
        /// fabric, quilt, forge or neoforge, with an optional version: `fabric` or `fabric@0.17.2`.
        #[arg(long, short)]
        loader: Option<String>,
        #[arg(long)]
        group: Option<String>,
        /// Only write the record. The first launch downloads the game.
        #[arg(long)]
        no_install: bool,
    },
    /// Download what is missing, or with --repair check every file.
    Install {
        instance: String,
        #[arg(long)]
        repair: bool,
    },
    /// Change the Minecraft version or the loader.
    Change {
        instance: String,
        #[arg(long = "version", short = 'v')]
        mc_version: Option<String>,
        #[arg(long, short)]
        loader: Option<String>,
        /// Go back to vanilla.
        #[arg(long)]
        remove_loader: bool,
    },
    /// Copy an instance.
    Duplicate {
        instance: String,
        name: String,
        /// Leave out worlds, screenshots and logs.
        #[arg(long)]
        clean: bool,
    },
    /// Change the name. The id and the folder stay.
    Rename { instance: String, name: String },
    /// Move an instance, worlds included, to the system trash.
    Delete {
        instance: String,
        #[arg(long)]
        yes: bool,
        /// Delete it for good, for when the trash does not take it.
        #[arg(long)]
        permanent: bool,
    },
    /// Print the game folder.
    Path { instance: String },
    /// Show how much space an instance uses.
    Size { instance: String },
}

fn parse_loader(s: &str) -> Value {
    let (kind, version) = s.split_once('@').map_or((s, None), |(k, v)| (k, Some(v)));
    json!({ "kind": kind.to_ascii_lowercase(), "version": version })
}

pub async fn instance(p: &Pumice, c: InstanceCmd, mode: Mode) -> Result<()> {
    let summary = |v: &Value| out::text(format!("{}  {} {}", field("id")(v), field("mcVersion")(v), loader(v)));
    match c {
        InstanceCmd::List => {
            let v = out::call(p, "instances.list", json!({}), mode).await?;
            show(v, mode, |v| {
                let played = |v: &Value| v["playTimeSecs"].as_u64().filter(|s| *s > 0).map_or(String::new(), out::duration);
                out::table(
                    rows(v),
                    &[
                        ("ID", &field("id") as F),
                        ("NAME", &field("name")),
                        ("VERSION", &field("mcVersion")),
                        ("LOADER", &loader),
                        ("STATE", &field("state")),
                        ("PLAYED", &played),
                    ],
                );
            })
        }
        InstanceCmd::Show { instance } => {
            let v = out::call(p, "instances.get", json!({ "id": instance }), Mode { json: true, ..mode }).await?;
            out::pretty(&v);
            Ok(())
        }
        InstanceCmd::Create { name, mc_version, loader, group, no_install } => {
            let v = json!({ "name": name, "mcVersion": mc_version, "loader": loader.as_deref().map(parse_loader), "group": group, "install": !no_install });
            show(out::call(p, "game.create", v, mode).await?, mode, summary)
        }
        InstanceCmd::Install { instance, repair } => {
            show(out::call(p, "game.install", json!({ "instance": instance, "repair": repair }), mode).await?, mode, |_| {
                eprintln!("Everything is in place.")
            })
        }
        InstanceCmd::Change { instance, mc_version, loader, remove_loader } => {
            let v = json!({ "instance": instance, "mcVersion": mc_version, "loader": loader.as_deref().map(parse_loader), "removeLoader": remove_loader });
            show(out::call(p, "game.changeVersion", v, mode).await?, mode, summary)
        }
        InstanceCmd::Duplicate { instance, name, clean } => show(
            out::call(p, "instances.duplicate", json!({ "id": instance, "name": name, "withoutPersonalData": clean }), mode).await?,
            mode,
            summary,
        ),
        InstanceCmd::Rename { instance, name } => {
            show(out::call(p, "instances.update", json!({ "id": instance, "name": name }), mode).await?, mode, summary)
        }
        InstanceCmd::Delete { instance, yes, permanent } => {
            let name = p.ctx.instances.find(&instance)?.name.clone();
            let (what, done) = if permanent {
                (format!("This deletes \"{name}\" and its worlds for good"), format!("Deleted \"{name}\"."))
            } else {
                (format!("This moves \"{name}\" and its worlds to the trash"), format!("Moved \"{name}\" to the trash."))
            };
            sure(yes, what)?;
            let v = out::call(p, "instances.delete", json!({ "id": instance, "permanent": permanent }), mode).await.map_err(|e| {
                if e.code == ErrorCode::TrashUnavailable {
                    e.hint("Nothing was deleted. Add --permanent to delete it for good.")
                } else {
                    e
                }
            })?;
            show(v, mode, |_| eprintln!("{done}"))
        }
        InstanceCmd::Path { instance } => {
            let dir = p.ctx.paths.game_dir(&p.ctx.instances.find(&instance)?.id);
            show(json!({ "path": dir }), mode, |_| out::text(dir.to_string_lossy()))
        }
        InstanceCmd::Size { instance } => {
            let v = out::call(p, "instances.diskUsage", json!({ "id": instance }), mode).await?;
            show(v, mode, |v| {
                let size = |v: &Value| out::bytes(v["bytes"].as_u64().unwrap_or(0));
                out::table(rows(&v["folders"]), &[("FOLDER", &field("name") as F), ("SIZE", &size)]);
                out::text(format!("Total {}", out::bytes(v["instanceBytes"].as_u64().unwrap_or(0))));
            })
        }
    }
}

// ---- launching -------------------------------------------------------------------------------

#[derive(Args)]
pub struct LaunchArgs {
    instance: String,
    /// Go straight into a world, by folder name.
    #[arg(long, conflicts_with = "server")]
    world: Option<String>,
    /// Go straight into a server.
    #[arg(long)]
    server: Option<String>,
    /// Account id or name. The active one by default.
    #[arg(long)]
    account: Option<String>,
    /// Prepare everything and print the command instead of starting it. Nothing secret is printed.
    #[arg(long)]
    dry_run: bool,
    /// Return as soon as the game is up. By default the command ends when the game does.
    #[arg(long)]
    no_wait: bool,
    /// Also print the output of the game.
    #[arg(long)]
    log: bool,
    /// Start a second copy of an instance that is already running.
    #[arg(long)]
    allow_second: bool,
}

pub async fn launch(p: &Pumice, a: LaunchArgs, mode: Mode) -> Result<()> {
    let target = match (&a.world, &a.server) {
        (Some(folder), _) => json!({ "type": "world", "folder": folder }),
        (_, Some(address)) => json!({ "type": "server", "address": address }),
        _ => Value::Null,
    };
    let params = json!({ "instance": a.instance, "target": target, "account": a.account, "allowSecond": a.allow_second });
    if a.dry_run {
        let v = out::call(p, "game.launchCommand", params, mode).await?;
        return show(v, mode, |v| {
            out::text(field("line")(&v["command"]));
        });
    }
    let mut rx = p.ctx.events.subscribe();
    let first: GameState = serde_json::from_value(p.call("game.launch", params).await?)?;
    let session = first.session.clone();
    loop {
        use tokio::sync::broadcast::error::RecvError;
        let event = tokio::select! {
            e = rx.recv() => e,
            // The first Ctrl+C asks the game to close and save; the wait goes on until it has.
            _ = tokio::signal::ctrl_c() => {
                eprintln!("Closing the game");
                p.call("game.kill", json!({ "session": session })).await?;
                continue;
            }
        };
        match event {
            Ok(Event::GameLog { session: s, lines, .. }) if a.log && s == session => {
                lines.iter().for_each(|l| if mode.json { out::line(l) } else { out::text(&l.msg) });
            }
            Ok(Event::Task { task }) if !mode.quiet && task.subject.as_deref() == Some(&first.instance) && !mode.json => {
                if let Some(stage) = &task.stage {
                    eprintln!("{stage}");
                }
            }
            Ok(Event::Game { state }) if state.session == session => {
                if mode.json {
                    out::line(&state);
                } else if !mode.quiet {
                    eprintln!("{}", phase(state.phase));
                }
                match state.phase {
                    GamePhase::Running if a.no_wait => {
                        // The note for other launchers on this folder is written right after the event.
                        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                        return Ok(());
                    }
                    GamePhase::Exited => return Ok(()),
                    GamePhase::Crashed => {
                        return Err(Error::external("The game crashed").hint(format!("Run `pumice crash {}` to see why.", state.instance)));
                    }
                    _ => {}
                }
            }
            Err(RecvError::Closed) => return Ok(()),
            _ => {}
        }
    }
}

fn phase(p: GamePhase) -> &'static str {
    match p {
        GamePhase::Preparing => "Preparing",
        GamePhase::Starting => "Starting Java",
        GamePhase::Running => "Running",
        GamePhase::Exited => "Closed",
        GamePhase::Crashed => "Crashed",
    }
}

pub async fn running(p: &Pumice, mode: Mode) -> Result<()> {
    let v = out::call(p, "game.running", json!({}), mode).await?;
    show(v, mode, |v| {
        out::table(
            rows(v),
            &[("SESSION", &field("session") as F), ("INSTANCE", &field("instance")), ("PHASE", &field("phase")), ("PID", &field("pid"))],
        )
    })
}

pub async fn kill(p: &Pumice, session: String, force: bool, mode: Mode) -> Result<()> {
    // Accept an instance too: that is what people remember.
    let all = p.call("game.running", json!({})).await?;
    let known = rows(&all).iter().find(|s| s["session"] == session.as_str() || s["instance"] == session.as_str());
    let id = known.map_or(session.clone(), field("session"));
    let done = out::call(p, "game.kill", json!({ "session": id, "force": force }), mode).await?;
    // The game gets time to save, and this process is the one that ends it when it takes too long.
    let start = std::time::Instant::now();
    while rows(&p.call("game.running", json!({})).await?).iter().any(|s| s["session"] == id.as_str()) {
        if start.elapsed().as_secs() > 45 {
            return Err(Error::external("The game does not close").hint("Try again with --force."));
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    show(done, mode, |_| eprintln!("Closed."))
}

pub async fn crash(p: &Pumice, instance: String, file: Option<PathBuf>, mode: Mode) -> Result<()> {
    let v = out::call(p, "crash.analyze", json!({ "instance": instance, "file": file }), mode).await?;
    show(v, mode, |v| {
        let found = rows(&v["diagnoses"]);
        if found.is_empty() {
            return out::text("Nothing in the logs explains a crash.");
        }
        for f in found {
            out::text(field("title")(f));
            out::text(format!("  {}", field("explanation")(f)));
            for x in rows(&f["fixes"]) {
                let action = &x["action"];
                let how = match action["type"].as_str() {
                    Some("call") => format!(": pumice call {} '{}'", field("method")(action), action["params"]),
                    Some("link") => format!(": {}", field("url")(action)),
                    _ => String::new(),
                };
                out::text(format!("  - {}{how}", field("label")(x)));
            }
        }
    })
}

#[derive(Args)]
pub struct CheckArgs {
    instance: String,
    /// Tell the reasons as well.
    #[arg(long, short)]
    why: bool,
    /// Solve what stops the game from starting, then check again.
    #[arg(long)]
    fix: bool,
}

/// The exit code when the game will crash. Smaller ones are errors of the program itself.
const WILL_CRASH: i32 = 20;

/// A text of the backend.
fn said(v: &Value) -> &str {
    v["en"].as_str().unwrap_or_default()
}

pub async fn check(p: &Pumice, a: CheckArgs, mode: Mode) -> Result<i32> {
    let v = if a.fix {
        let r = out::call(p, "compat.fix", json!({ "instance": a.instance }), mode).await?;
        // The state afterwards, and what was done to get there.
        let mut v = r["report"].clone();
        (v["fixed"], v["changes"]) = (r["done"].clone(), r["changes"].clone());
        v
    } else {
        out::call(p, "compat.check", json!({ "instance": a.instance }), mode).await?
    };
    let code = if v["verdict"] == "will_crash" { WILL_CRASH } else { 0 };
    show(v, mode, |v| {
        rows(&v["fixed"]).iter().for_each(|d| out::text(said(d)));
        for f in rows(&v["findings"]) {
            let sure = match f["certainty"].as_str() {
                Some("will_crash") => "will crash",
                Some("probably") => "probably",
                Some("may_misbehave") => "maybe",
                _ => "note",
            };
            out::text(format!("[{sure}] {}", said(&f["message"])));
            if a.why {
                rows(&f["evidence"]).iter().for_each(|e| out::text(format!("    {}", said(e))));
            }
            if let Some(x) = rows(&f["fixes"]).first() {
                out::text(format!("  - {}: pumice call {} '{}'", said(&x["label"]), field("method")(x), x["params"]));
            }
        }
        out::text(match v["verdict"].as_str() {
            Some("will_crash") => "The game will not start like this.",
            Some("careful") => "The game should start.",
            _ => "Ready to play.",
        });
    })?;
    Ok(code)
}

// ---- content ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, ValueEnum)]
#[value(rename_all = "lower")]
pub enum Kind {
    Mod,
    Modpack,
    Resourcepack,
    #[value(alias = "shader")]
    Shaderpack,
    Datapack,
    Plugin,
}

impl Kind {
    fn api(self) -> String {
        format!("{self:?}").to_lowercase()
    }
}

#[derive(Args)]
pub struct SearchArgs {
    query: Vec<String>,
    #[arg(long, short, value_enum, default_value = "mod")]
    kind: Kind,
    /// Only things that work in this instance.
    #[arg(long, short)]
    instance: Option<String>,
    #[arg(long = "version", short = 'v')]
    mc_version: Vec<String>,
    #[arg(long, short)]
    loader: Vec<String>,
    /// modrinth, curseforge, hangar. All that are ready by default.
    #[arg(long)]
    source: Vec<String>,
    #[arg(long)]
    open_source: bool,
    #[arg(long, default_value_t = 20)]
    limit: u32,
}

pub async fn search(p: &Pumice, a: SearchArgs, mode: Mode) -> Result<()> {
    let v = json!({
        "query": a.query.join(" "), "kind": a.kind.api(), "instance": a.instance, "matchInstance": a.instance.is_some(),
        "gameVersions": a.mc_version, "loaders": a.loader, "providers": a.source, "openSource": a.open_source, "limit": a.limit,
    });
    show(out::call(p, "content.search", v, mode).await?, mode, |v| {
        let id = |v: &Value| {
            format!("{}:{}", field("provider")(v), if v["slug"].is_string() { field("slug")(v) } else { field("projectId")(v) })
        };
        out::table(
            rows(&v["hits"]),
            &[("PROJECT", &id as F), ("NAME", &field("title")), ("DOWNLOADS", &field("downloads")), ("SUMMARY", &field("description"))],
        );
    })
}

/// `sodium`, `modrinth:sodium` or `modrinth:sodium@<version id>`.
fn project(s: &str) -> Value {
    let (s, version) = s.rsplit_once('@').map_or((s, None), |(a, b)| (a, Some(b)));
    let (provider, id) = s.split_once(':').unwrap_or(("modrinth", s));
    json!({ "provider": provider, "projectId": id, "versionId": version })
}

/// What was added: the plan of projects, the outcome of each file, or a list with both.
fn added(v: &Value) {
    for s in rows(&v["plan"]["steps"]) {
        out::text(format!("{} {}", field("title")(s), field("version")(s)).trim_end());
    }
    for x in rows(v) {
        if x["outcome"].is_string() {
            let e = &x["entry"];
            let name = if e.is_object() { format!("{} {}", field("name")(e), field("version")(e)) } else { field("path")(x) };
            out::text(format!("{} {}", name.trim_end(), field("error.message")(x)).trim_end());
        } else {
            added(x);
        }
    }
}

pub async fn add(p: &Pumice, instance: String, items: Vec<String>, dry_run: bool, force: bool, mode: Mode) -> Result<()> {
    let (files, projects): (Vec<_>, Vec<_>) = items.into_iter().partition(|i| Path::new(i).is_file());
    let mut all = vec![];
    if !files.is_empty() {
        let files = files.iter().map(std::path::absolute).collect::<std::io::Result<Vec<_>>>()?;
        all.push(out::call(p, "content.installFiles", json!({ "instance": instance, "paths": files }), mode).await?);
    }
    if !projects.is_empty() {
        let items: Vec<Value> = projects.iter().map(|s| project(s)).collect();
        all.push(
            out::call(p, "content.install", json!({ "instance": instance, "items": items, "dryRun": dry_run, "force": force }), mode)
                .await?,
        );
    }
    let v = if all.len() == 1 { all.remove(0) } else { Value::Array(all) };
    show(v, mode, added)
}

#[derive(Subcommand)]
pub enum ContentCmd {
    /// List what is installed.
    #[command(alias = "ls")]
    List {
        instance: String,
        #[arg(long, short, value_enum)]
        kind: Option<Kind>,
    },
    /// Move files to the trash. Tells first when a world would lose blocks.
    Remove {
        instance: String,
        /// Paths as shown by `list`.
        paths: Vec<String>,
        #[arg(long)]
        yes: bool,
    },
    Enable {
        instance: String,
        paths: Vec<String>,
    },
    Disable {
        instance: String,
        paths: Vec<String>,
    },
    /// Look for updates, and with --apply install them.
    Update {
        instance: String,
        /// Only these. Everything that is not pinned by default.
        paths: Vec<String>,
        #[arg(long)]
        apply: bool,
    },
    /// Missing dependencies, conflicts and wrong versions.
    Check {
        instance: String,
    },
    /// What worlds would lose if these mods were removed.
    Impact {
        instance: String,
        paths: Vec<String>,
    },
}

fn impact_text(v: &Value) {
    if rows(&v["worlds"]).is_empty() {
        return out::text("No world would lose anything.");
    }
    for w in rows(&v["worlds"]) {
        let some: Vec<String> = rows(&w["blocks"]).iter().chain(rows(&w["items"])).take(4).map(field("id")).collect();
        out::text(format!("{}: {} chunks, {} players ({})", field("folder")(w), w["chunks"], w["players"], some.join(", ")));
    }
}

pub async fn content(p: &Pumice, c: ContentCmd, mode: Mode) -> Result<()> {
    match c {
        ContentCmd::List { instance, kind } => {
            let mut v = out::call(p, "content.list", json!({ "instance": instance }), mode).await?;
            if let (Some(k), Some(list)) = (kind, v.as_array_mut()) {
                list.retain(|e| e["entry"]["kind"] == k.api().as_str());
            }
            show(v, mode, |v| {
                let on = |v: &Value| if v["entry"]["enabled"] == false { "off".to_string() } else { "on".into() };
                out::table(
                    rows(v),
                    &[("PATH", &field("entry.path") as F), ("NAME", &field("entry.name")), ("VERSION", &field("entry.version")), ("", &on)],
                );
            })
        }
        ContentCmd::Remove { instance, paths, yes } => {
            if !yes {
                let v =
                    out::call(p, "worlds.impact", json!({ "instance": instance, "paths": paths }), Mode { quiet: true, ..mode }).await?;
                if !mode.json {
                    impact_text(&v);
                }
                return Err(Error::conflict("Nothing was removed").hint("Add --yes to go ahead.").details(v));
            }
            show(out::call(p, "content.remove", json!({ "instance": instance, "paths": paths }), mode).await?, mode, |_| {
                eprintln!("Moved to the trash.")
            })
        }
        ContentCmd::Enable { instance, paths } => show(
            out::call(p, "content.toggle", json!({ "instance": instance, "paths": paths, "enabled": true }), mode).await?,
            mode,
            |_| eprintln!("Done."),
        ),
        ContentCmd::Disable { instance, paths } => show(
            out::call(p, "content.toggle", json!({ "instance": instance, "paths": paths, "enabled": false }), mode).await?,
            mode,
            |_| eprintln!("Done."),
        ),
        ContentCmd::Update { instance, paths, apply } => {
            if apply {
                let v = out::call(p, "content.update", json!({ "instance": instance, "paths": paths }), mode).await?;
                return show(v, mode, |v| {
                    rows(&v["installed"]).iter().for_each(|e| out::text(format!("{} {}", field("name")(e), field("version")(e))))
                });
            }
            show(out::call(p, "content.checkUpdates", json!({ "instance": instance, "paths": paths }), mode).await?, mode, |v| {
                out::table(
                    rows(&v["updates"]),
                    &[("NAME", &field("name") as F), ("NOW", &field("current")), ("NEW", &field("version.number"))],
                );
            })
        }
        ContentCmd::Check { instance } => show(out::call(p, "content.graph", json!({ "instance": instance }), mode).await?, mode, |v| {
            let all = rows(&v["problems"]);
            if all.is_empty() {
                out::text("No problems found.");
            }
            all.iter().for_each(|x| out::text(field("message")(x)));
        }),
        ContentCmd::Impact { instance, paths } => {
            show(out::call(p, "worlds.impact", json!({ "instance": instance, "paths": paths }), mode).await?, mode, impact_text)
        }
    }
}

// ---- packs and sharing -----------------------------------------------------------------------

/// A file, an https address, a share code or `provider:project[@version]`.
fn pack_source(s: &str) -> Value {
    if Path::new(s).exists() {
        json!({ "path": std::path::absolute(s).unwrap_or_else(|_| s.into()) })
    } else if s.starts_with("https://") {
        json!({ "url": s })
    } else if s.starts_with("PMC") || s.starts_with("pumice://") {
        json!({ "code": s })
    } else {
        let mut v = project(s);
        v["project"] = v["projectId"].take();
        v["version"] = v["versionId"].take();
        v
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum PackFormat {
    Mrpack,
    Curseforge,
    Pumice,
    Multimc,
}

#[derive(Subcommand)]
pub enum PackCmd {
    /// See what a pack contains without installing it.
    Inspect {
        /// File, https address, share code or `modrinth:project`.
        source: String,
    },
    /// Create an instance from a pack.
    Install {
        source: String,
        #[arg(long)]
        name: Option<String>,
        /// Allow downloads from these extra hosts.
        #[arg(long)]
        allow_host: Vec<String>,
    },
    /// Move an instance to the newest version of its pack, keeping your changes.
    Update {
        instance: String,
        #[arg(long)]
        version: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Write an instance to a pack file.
    Export {
        instance: String,
        path: PathBuf,
        #[arg(long, short, value_enum, default_value = "mrpack")]
        format: PackFormat,
        /// Paths or globs. A sensible choice is made when left out.
        #[arg(long)]
        include: Vec<String>,
        /// Also hand over the notes of the instance.
        #[arg(long)]
        notes: bool,
    },
    /// Turn an instance into a code that needs no server.
    Share { instance: String },
}

pub async fn pack(p: &Pumice, c: PackCmd, mode: Mode) -> Result<()> {
    match c {
        PackCmd::Inspect { source } => {
            out::pretty(&out::call(p, "packs.inspect", pack_source(&source), mode).await?);
            Ok(())
        }
        PackCmd::Install { source, name, allow_host } => {
            let mut v = pack_source(&source);
            v["name"] = json!(name);
            v["allowHosts"] = json!(allow_host);
            show(out::call(p, "packs.install", v, mode).await?, mode, |v| out::text(field("id")(v)))
        }
        PackCmd::Update { instance, version, dry_run } => {
            out::pretty(&out::call(p, "packs.update", json!({ "instance": instance, "version": version, "dryRun": dry_run }), mode).await?);
            Ok(())
        }
        PackCmd::Export { instance, path, format, include, notes } => {
            let path = std::path::absolute(path)?;
            let v = json!({ "instance": instance, "path": path, "format": format!("{format:?}").to_lowercase(), "include": include, "notes": notes });
            show(out::call(p, "packs.export", v, mode).await?, mode, |_| out::text(path.to_string_lossy()))
        }
        PackCmd::Share { instance } => {
            show(out::call(p, "share.create", json!({ "instance": instance }), mode).await?, mode, |v| out::text(field("code")(v)))
        }
    }
}

// ---- accounts --------------------------------------------------------------------------------

#[derive(Subcommand)]
pub enum AccountCmd {
    #[command(alias = "ls")]
    List,
    /// Sign in with a Microsoft account. Prints an address and a code to type there.
    Login,
    /// Add an offline account. Needs a computer where the game was bought.
    Offline { name: String },
    /// Choose the account used by default.
    Use { account: String },
    Remove {
        account: String,
        #[arg(long)]
        yes: bool,
    },
}

pub async fn account(p: &Pumice, c: AccountCmd, mode: Mode) -> Result<()> {
    match c {
        AccountCmd::List => show(out::call(p, "accounts.list", json!({}), mode).await?, mode, |v| {
            let active = |v: &Value| if v["active"] == true { "*".to_string() } else { String::new() };
            out::table(
                rows(v),
                &[
                    ("", &active as F),
                    ("NAME", &field("name")),
                    ("KIND", &field("kind")),
                    ("STATUS", &field("status")),
                    ("ID", &field("id")),
                ],
            );
        }),
        AccountCmd::Login => {
            let v = p.call("accounts.login", json!({ "flow": "device" })).await?;
            if mode.json {
                eprintln!("{v}")
            } else {
                eprintln!("Open {} and type {}", field("url")(&v), field("userCode")(&v))
            }
            let task = p.ctx.tasks.get(&field("loginId")(&v))?;
            let done = out::finish(p, task, Mode { quiet: true, ..mode }).await?;
            show(done, mode, |v| eprintln!("Signed in as {}.", field("name")(v)))
        }
        AccountCmd::Offline { name } => {
            show(out::call(p, "accounts.addOffline", json!({ "name": name }), mode).await?, mode, |v| out::text(field("id")(v)))
        }
        AccountCmd::Use { account } => {
            show(out::call(p, "accounts.setActive", json!({ "account": account }), mode).await?, mode, |_| eprintln!("Done."))
        }
        AccountCmd::Remove { account, yes } => {
            sure(yes, "This removes the account from this computer".into())?;
            show(out::call(p, "accounts.remove", json!({ "account": account }), mode).await?, mode, |_| eprintln!("Removed."))
        }
    }
}

// ---- worlds, timeline, Java, import ----------------------------------------------------------

#[derive(Subcommand)]
pub enum WorldCmd {
    #[command(alias = "ls")]
    List {
        instance: String,
    },
    Backup {
        instance: String,
        world: String,
    },
    Backups {
        instance: String,
        world: String,
    },
    /// Put a backup back. The present state is backed up first.
    Restore {
        instance: String,
        world: String,
        backup: String,
    },
    Export {
        instance: String,
        world: String,
        dest: PathBuf,
    },
}

pub async fn world(p: &Pumice, c: WorldCmd, mode: Mode) -> Result<()> {
    match c {
        WorldCmd::List { instance } => show(out::call(p, "worlds.list", json!({ "instance": instance }), mode).await?, mode, |v| {
            out::table(
                rows(v),
                &[
                    ("FOLDER", &field("folder") as F),
                    ("NAME", &field("name")),
                    ("MODE", &field("gameMode")),
                    ("VERSION", &field("version")),
                ],
            );
        }),
        WorldCmd::Backup { instance, world } => {
            show(out::call(p, "worlds.backup", json!({ "instance": instance, "world": world }), mode).await?, mode, |v| {
                out::text(field("id")(v))
            })
        }
        WorldCmd::Backups { instance, world } => {
            show(out::call(p, "worlds.backups", json!({ "instance": instance, "world": world }), mode).await?, mode, |v| {
                let size = |v: &Value| out::bytes(v["size"].as_u64().unwrap_or(0));
                out::table(rows(v), &[("ID", &field("id") as F), ("REASON", &field("reason")), ("SIZE", &size)]);
            })
        }
        WorldCmd::Restore { instance, world, backup } => show(
            out::call(p, "worlds.restoreBackup", json!({ "instance": instance, "world": world, "backup": backup }), mode).await?,
            mode,
            |_| eprintln!("Restored."),
        ),
        WorldCmd::Export { instance, world, dest } => show(
            out::call(p, "worlds.export", json!({ "instance": instance, "world": world, "dest": std::path::absolute(dest)? }), mode)
                .await?,
            mode,
            |v| out::text(field("path")(v)),
        ),
    }
}

#[derive(Subcommand)]
pub enum TimelineCmd {
    /// Every recorded change of an instance, newest first.
    #[command(alias = "ls")]
    List { instance: String },
    /// Record the present state.
    Snapshot {
        instance: String,
        #[arg(long)]
        label: Option<String>,
    },
    /// Compare two points. The second one is the present by default.
    Diff { instance: String, from: String, to: Option<String> },
    /// Go back to a point. The present is recorded first, so this can be undone.
    Restore { instance: String, snapshot: String },
    /// Undo the last change.
    Undo { instance: String },
    /// Create a new instance from a point in the past.
    Fork { instance: String, snapshot: String, name: String },
}

pub async fn timeline(p: &Pumice, c: TimelineCmd, mode: Mode) -> Result<()> {
    let (method, params) = match c {
        TimelineCmd::List { instance } => {
            let v = out::call(p, "timeline.list", json!({ "instance": instance }), mode).await?;
            return show(v, mode, |v| {
                let what = |v: &Value| {
                    rows(&v["changes"]["headline"]).iter().map(|t| t["en"].as_str().unwrap_or_default()).collect::<Vec<_>>().join(", ")
                };
                out::table(
                    rows(&v["entries"]),
                    &[("ID", &field("id") as F), ("WHY", &field("reason")), ("CHANGES", &what), ("LABEL", &field("label"))],
                );
            });
        }
        TimelineCmd::Snapshot { instance, label } => ("timeline.snapshot", json!({ "instance": instance, "label": label })),
        TimelineCmd::Diff { instance, from, to } => {
            ("timeline.diff", json!({ "instance": instance, "from": from, "to": to.unwrap_or_else(|| "current".into()) }))
        }
        TimelineCmd::Restore { instance, snapshot } => ("timeline.restore", json!({ "instance": instance, "snapshot": snapshot })),
        TimelineCmd::Undo { instance } => ("timeline.undo", json!({ "instance": instance })),
        TimelineCmd::Fork { instance, snapshot, name } => {
            ("timeline.fork", json!({ "instance": instance, "snapshot": snapshot, "name": name }))
        }
    };
    out::pretty(&out::call(p, method, params, mode).await?);
    Ok(())
}

#[derive(Subcommand)]
pub enum JavaCmd {
    #[command(alias = "ls")]
    List,
    /// Download a Java runtime for Pumice only.
    Install { major: u32 },
    /// Remove a runtime that Pumice downloaded. Others are never touched.
    Remove { major: u32 },
}

pub async fn java(p: &Pumice, c: JavaCmd, mode: Mode) -> Result<()> {
    match c {
        JavaCmd::List => show(out::call(p, "java.list", json!({}), mode).await?, mode, |v| {
            out::table(
                rows(v),
                &[
                    ("MAJOR", &field("major") as F),
                    ("VERSION", &field("version")),
                    ("VENDOR", &field("vendor")),
                    ("ARCH", &field("arch")),
                    ("PATH", &field("path")),
                ],
            );
        }),
        JavaCmd::Install { major } => {
            show(out::call(p, "java.install", json!({ "major": major }), mode).await?, mode, |v| out::text(field("path")(v)))
        }
        JavaCmd::Remove { major } => {
            let all = p.call("java.list", json!({})).await?;
            let own = rows(&all).iter().find(|r| r["major"] == major && r["managed"] == true);
            let path = &own.ok_or_else(|| Error::not_found(format!("Pumice has not downloaded Java {major}")))?["path"];
            show(out::call(p, "java.remove", json!({ "path": path }), mode).await?, mode, |_| eprintln!("Removed."))
        }
    }
}

#[derive(Subcommand)]
pub enum ImportCmd {
    /// Find other launchers on this computer.
    Detect,
    /// List the instances of one launcher.
    Scan {
        launcher: String,
        #[arg(long)]
        path: Option<PathBuf>,
    },
    /// Copy instances over. The other launcher is never changed.
    Run {
        launcher: String,
        #[arg(long)]
        path: Option<PathBuf>,
        /// Instance ids from `scan`. All by default.
        instances: Vec<String>,
    },
}

pub async fn import(p: &Pumice, c: ImportCmd, mode: Mode) -> Result<()> {
    let v = match c {
        ImportCmd::Detect => {
            return show(out::call(p, "importers.detect", json!({}), mode).await?, mode, |v| {
                out::table(
                    rows(v),
                    &[
                        ("LAUNCHER", &field("launcher") as F),
                        ("NAME", &field("name")),
                        ("INSTANCES", &field("instances")),
                        ("PATH", &field("path")),
                    ],
                );
            });
        }
        ImportCmd::Scan { launcher, path } => out::call(p, "importers.scan", json!({ "launcher": launcher, "path": path }), mode).await?,
        ImportCmd::Run { launcher, path, instances } => {
            let only = (!instances.is_empty()).then_some(instances);
            out::call(p, "importers.run", json!({ "launcher": launcher, "path": path, "instances": only }), mode).await?
        }
    };
    out::pretty(&v);
    Ok(())
}

pub async fn versions(p: &Pumice, all: bool, loaders: Option<String>, mode: Mode) -> Result<()> {
    if let Some(v) = loaders {
        let v = out::call(p, "versions.loaders", json!({ "mcVersion": v }), mode).await?;
        return show(v, mode, |v| out::table(rows(v), &[("LOADER", &field("kind") as F), ("RECOMMENDED", &field("recommended"))]));
    }
    let kinds = if all { json!([]) } else { json!(["release"]) };
    let v = out::call(p, "versions.list", json!({ "kinds": kinds }), mode).await?;
    show(v, mode, |v| out::table(rows(v), &[("VERSION", &field("id") as F), ("KIND", &field("kind")), ("JAVA", &field("java"))]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_and_loaders() {
        assert_eq!(project("sodium"), json!({ "provider": "modrinth", "projectId": "sodium", "versionId": null }));
        assert_eq!(project("curseforge:394468@123"), json!({ "provider": "curseforge", "projectId": "394468", "versionId": "123" }));
        assert_eq!(parse_loader("Fabric@0.17.2"), json!({ "kind": "fabric", "version": "0.17.2" }));
        assert_eq!(pack_source("https://a.b/c.mrpack"), json!({ "url": "https://a.b/c.mrpack" }));
        assert_eq!(pack_source("modrinth:fabulously-optimized")["project"], "fabulously-optimized");
    }
}
