//! The `pumice` command.

mod cmds;
mod mcp;
mod out;
mod serve;

use clap::{CommandFactory, Parser, Subcommand};
use out::Mode;
use pumice_core::Pumice;
use pumice_core::base::paths::Paths;
use pumice_core::base::prelude::*;

#[derive(Parser)]
#[command(name = "pumice", version, about = "Pumice, a performance-first launcher for Minecraft: Java Edition")]
struct Cli {
    /// Use another data folder.
    #[arg(long, global = true, env = "PUMICE_HOME")]
    home: Option<PathBuf>,
    /// Print JSON: results on stdout, progress and errors as JSON lines on stderr.
    #[arg(long, global = true, env = "PUMICE_JSON", value_parser = clap::builder::FalseyValueParser::new())]
    json: bool,
    /// No progress.
    #[arg(long, short, global = true)]
    quiet: bool,
    /// Start long operations and return at once with the task. Useful only with a running `serve` or `mcp`.
    #[arg(long, global = true, hide = true)]
    detach: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create, list and change instances.
    #[command(subcommand, visible_alias = "i")]
    Instance(cmds::InstanceCmd),
    /// Start an instance.
    Launch(cmds::LaunchArgs),
    /// List running games.
    Ps,
    /// Close a running game.
    Kill {
        /// Session or instance.
        session: String,
        /// End it at once, without giving it time to save.
        #[arg(long)]
        force: bool,
    },
    /// Explain the last crash of an instance.
    Crash {
        instance: String,
        /// A crash report or log to read instead of the newest one.
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Say whether the mods of an instance work together, without starting the game.
    ///
    /// Ends with 0 when it should start, and with 20 when it will crash.
    Check(cmds::CheckArgs),
    /// Search mods, packs, shaders and plugins.
    Search(cmds::SearchArgs),
    /// Add projects or files to an instance, with everything they need.
    Add {
        instance: String,
        /// `sodium`, `curseforge:394468`, `modrinth:sodium@<version id>` or a file.
        #[arg(required = true)]
        items: Vec<String>,
        /// Only show the plan.
        #[arg(long)]
        dry_run: bool,
        /// Go ahead although the plan has serious problems.
        #[arg(long)]
        force: bool,
    },
    /// Manage the mods, packs and shaders of an instance.
    #[command(subcommand)]
    Content(cmds::ContentCmd),
    /// Install, update, export and share modpacks.
    #[command(subcommand)]
    Pack(cmds::PackCmd),
    /// Go back in time: every change of an instance is recorded.
    #[command(subcommand)]
    Timeline(cmds::TimelineCmd),
    /// Back up, restore and export worlds.
    #[command(subcommand)]
    World(cmds::WorldCmd),
    /// Add and switch accounts.
    #[command(subcommand)]
    Account(cmds::AccountCmd),
    /// Bring instances over from other launchers.
    #[command(subcommand)]
    Import(cmds::ImportCmd),
    /// Manage Java runtimes.
    #[command(subcommand)]
    Java(cmds::JavaCmd),
    /// List Minecraft versions.
    Versions {
        /// Include snapshots, betas and alphas.
        #[arg(long)]
        all: bool,
        /// List the mod loaders of this version instead.
        #[arg(long)]
        loaders: Option<String>,
    },
    /// Explore the API that the interface, the CLI and plugins share.
    #[command(subcommand)]
    Api(Api),
    /// Call an API method directly. Always prints JSON.
    Call {
        method: String,
        /// JSON parameters, or `-` to read them from standard input.
        #[arg(default_value = "{}")]
        params: String,
    },
    /// Serve AI assistants over the Model Context Protocol (stdio).
    Mcp {
        /// What the assistant may do.
        #[arg(long, value_enum, default_value = "write")]
        access: mcp::Access,
    },
    /// Print launcher events as JSON lines until interrupted. Only sees work done by this process.
    #[command(hide = true)]
    Events,
    /// Print a completion script for your shell.
    Completions { shell: clap_complete::Shell },
    /// Serve the API over HTTP on 127.0.0.1.
    Serve {
        #[arg(long, default_value_t = 4777)]
        port: u16,
        /// Fixed token instead of a random one.
        #[arg(long, env = "PUMICE_TOKEN")]
        token: Option<String>,
        /// Browser origin allowed to connect, for example http://localhost:5183.
        #[arg(long)]
        origin: Option<String>,
    },
}

#[derive(Subcommand)]
enum Api {
    /// List every method.
    List,
    /// Show the parameters and the result of one method.
    Describe { method: String },
    /// Print the whole schema.
    Export,
}

/// A game started here would inherit our output pipes, and whoever reads them would then wait until
/// the game ends instead of until this program does.
#[cfg(windows)]
fn keep_pipes_private() {
    use std::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
    }
    const INHERIT: u32 = 1;
    for h in [std::io::stdin().as_raw_handle(), std::io::stdout().as_raw_handle(), std::io::stderr().as_raw_handle()] {
        // SAFETY: the call only reads its arguments. A missing handle is refused and changes nothing.
        unsafe { SetHandleInformation(h, INHERIT, 0) };
    }
}

fn main() {
    #[cfg(windows)]
    keep_pipes_private();
    let cli = Cli::parse();
    pumice_core::init_logging(None);
    let json = cli.json;
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("the async runtime starts");
    let result = rt.block_on(run(cli));
    // Background listeners must not keep the process alive.
    rt.shutdown_background();
    let e = match result {
        Ok(code) => std::process::exit(code),
        Err(e) => e,
    };
    {
        if json {
            eprintln!("{}", serde_json::to_string(&json!({ "error": e })).unwrap_or_else(|_| e.to_string()));
        } else {
            eprintln!("error: {}", e.message);
            if let Some(h) = &e.hint {
                eprintln!("  {h}");
            }
        }
        std::process::exit(e.code.exit_code());
    }
}

/// Gives back the exit code.
async fn run(cli: Cli) -> Result<i32> {
    let mode = Mode { json: cli.json, quiet: cli.quiet, detach: cli.detach };
    // These need no data folder.
    match &cli.command {
        Command::Api(api) => return explore(api, mode).map(|()| 0),
        Command::Completions { shell } => {
            clap_complete::generate(*shell, &mut Cli::command(), "pumice", &mut std::io::stdout());
            return Ok(0);
        }
        _ => {}
    }
    let p = Pumice::open(Paths::resolve(cli.home))?;
    p.init();
    let done = execute(&p, cli.command, mode).await;
    // Also after an error: a server that was started here has to save its world.
    p.shutdown().await;
    done
}

async fn execute(p: &Pumice, command: Command, mode: Mode) -> Result<i32> {
    match command {
        Command::Api(_) | Command::Completions { .. } => unreachable!("handled above"),
        Command::Call { method, params } => {
            let params = if params == "-" { std::io::read_to_string(std::io::stdin())? } else { params };
            let params = serde_json::from_str(&params).map_err(|e| Error::invalid(format!("The parameters are not JSON: {e}")))?;
            out::pretty(&out::call(p, &method, params, Mode { json: true, ..mode }).await?);
        }
        Command::Instance(c) => cmds::instance(p, c, mode).await?,
        Command::Launch(a) => cmds::launch(p, a, mode).await?,
        Command::Ps => cmds::running(p, mode).await?,
        Command::Kill { session, force } => cmds::kill(p, session, force, mode).await?,
        Command::Crash { instance, file } => cmds::crash(p, instance, file, mode).await?,
        Command::Check(a) => return cmds::check(p, a, mode).await,
        Command::Search(a) => cmds::search(p, a, mode).await?,
        Command::Add { instance, items, dry_run, force } => cmds::add(p, instance, items, dry_run, force, mode).await?,
        Command::Content(c) => cmds::content(p, c, mode).await?,
        Command::Pack(c) => cmds::pack(p, c, mode).await?,
        Command::Timeline(c) => cmds::timeline(p, c, mode).await?,
        Command::World(c) => cmds::world(p, c, mode).await?,
        Command::Account(c) => cmds::account(p, c, mode).await?,
        Command::Import(c) => cmds::import(p, c, mode).await?,
        Command::Java(c) => cmds::java(p, c, mode).await?,
        Command::Versions { all, loaders } => cmds::versions(p, all, loaders, mode).await?,
        Command::Mcp { access } => mcp::run(p.clone(), access).await?,
        Command::Events => {
            let mut rx = p.ctx.events.subscribe();
            while let Ok(e) = rx.recv().await {
                out::line(&e);
            }
        }
        Command::Serve { port, token, origin } => serve::run(p.clone(), port, token, origin).await?,
    }
    Ok(0)
}

fn explore(api: &Api, mode: Mode) -> Result<()> {
    let r = pumice_core::registry();
    match api {
        Api::List if mode.json => out::pretty(&r.iter().map(|m| json!({ "method": m.name, "doc": m.doc })).collect::<Vec<_>>()),
        Api::List => r.iter().for_each(|m| out::text(format!("{:<28} {}", m.name, m.doc))),
        Api::Export => out::pretty(&r.export()),
        Api::Describe { method } => {
            let m = r.get(method).ok_or_else(|| Error::not_found(format!("Unknown method {method}")).hint("Run `pumice api list`."))?;
            out::pretty(&json!({
                "method": m.name, "doc": m.doc, "permission": m.scope, "destructive": m.destructive, "longRunning": m.task,
                "params": m.params_schema(), "result": m.result_schema(),
            }));
        }
    }
    Ok(())
}
