//! The `pumice` command.

mod out;
mod serve;

use clap::{Parser, Subcommand};
use pumice_core::Pumice;
use pumice_core::base::paths::Paths;
use pumice_core::base::prelude::*;

#[derive(Parser)]
#[command(name = "pumice", version, about = "Pumice, a performance-first launcher for Minecraft: Java Edition")]
struct Cli {
    /// Use another data folder.
    #[arg(long, global = true, env = "PUMICE_HOME")]
    home: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Explore the API that the interface, the CLI and plugins share.
    #[command(subcommand)]
    Api(Api),
    /// Call an API method directly.
    Call {
        method: String,
        /// JSON parameters.
        #[arg(default_value = "{}")]
        params: String,
    },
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
    /// Print the whole schema.
    Export,
}

fn main() {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("PUMICE_LOG").unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("the async runtime starts");
    if let Err(e) = rt.block_on(run(cli)) {
        eprintln!("{}", serde_json::to_string(&e).unwrap_or_else(|_| e.to_string()));
        std::process::exit(e.code.exit_code());
    }
}

async fn run(cli: Cli) -> Result<()> {
    if let Command::Api(api) = &cli.command {
        let r = pumice_core::registry();
        match api {
            Api::List => r.iter().for_each(|m| println!("{:<28} {}", m.name, m.doc)),
            Api::Export => out::pretty(&r.export()),
        }
        return Ok(());
    }
    let p = Pumice::open(Paths::resolve(cli.home))?;
    p.init();
    match cli.command {
        Command::Api(_) => unreachable!("handled above"),
        Command::Call { method, params } => {
            let params = serde_json::from_str(&params).ctx("Parameters")?;
            out::pretty(&p.call(&method, params).await?);
        }
        Command::Serve { port, token, origin } => serve::run(p, port, token, origin).await?,
    }
    Ok(())
}
