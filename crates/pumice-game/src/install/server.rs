//! Dedicated servers, for the hosting crate.

use crate::java;
use crate::loaders::{self, fabric, forge, processors};
use crate::meta;
use crate::meta::libraries;
use crate::platform::Platform;
use pumice_base::instance::{Loader, LoaderKind};
use pumice_base::net::{Download, Hash};
use pumice_base::prelude::*;

/// Install a loader or vanilla server into `dir` and return the arguments that follow `java`,
/// ending with `nogui`. Run it with `dir` as the working directory; memory options go in front.
///
/// Accepting the EULA is up to the caller.
pub async fn install_server(ctx: &Ctx, dir: &Path, mc_version: &str, loader: Option<&Loader>, task: &TaskCtx) -> Result<Vec<String>> {
    std::fs::create_dir_all(dir)?;
    task.stage(text!("game.stage.metadata", "Reading version information"));
    let vanilla = meta::version_json(ctx, mc_version).await?;
    let mc = vanilla.id.clone();
    let Some(l) = loader else {
        server_jar(ctx, dir, &vanilla, &task.phase(0.0, 1.0)).await?;
        return Ok(jar_args("server.jar"));
    };
    let version = loaders::resolve(ctx, l.kind, &mc, &l.version).await?;
    match l.kind {
        LoaderKind::Fabric | LoaderKind::Quilt => {
            let (_, profile) = fabric::profile(ctx, l.kind, &mc, &version, true).await?;
            let mut sel = libraries::select(&profile.libraries, Platform::current())?;
            super::find_hashes(ctx, &mut sel).await;
            let libs = dir.join("libraries");
            let downloads = sel.classpath.iter().map(|f| f.download(&libs)).collect::<Result<Vec<_>>>()?;
            task.stage(text!("game.stage.server", "Downloading the server files"));
            ctx.net.fetch_all(downloads, &task.phase(0.0, 0.3)).await?;
            server_jar(ctx, dir, &vanilla, &task.phase(0.3, 0.98)).await?;
            let (dir, kind) = (dir.to_path_buf(), l.kind);
            let jar = fsx::blocking(move || fabric::write_server_jar(&dir, kind, &profile)).await?;
            Ok(jar_args(&jar))
        }
        LoaderKind::Forge | LoaderKind::Neoforge => {
            let runtime = java::ensure(ctx, meta::java_of(&vanilla), &task.phase(0.0, 0.3)).await?;
            task.stage(text!("game.stage.loader", "Downloading {name}", name = loaders::display_name(l.kind)));
            let installer = forge::installer(ctx, l.kind, &mc, &version, &task.phase(0.3, 0.4)).await?;
            task.stage(text!("game.stage.serverInstall", "Installing the {name} server", name = loaders::display_name(l.kind)));
            // The official installer can set up servers for every version, the oldest included, and
            // writes the start files that other tools expect.
            let args = vec![
                "-Djava.awt.headless=true".to_string(),
                "-jar".into(),
                installer.to_string_lossy().into_owned(),
                "--installServer".into(),
                dir.to_string_lossy().into_owned(),
            ];
            processors::run_java(&runtime.path, &args, dir, task)
                .await
                .map_err(|e| e.context(format!("Installing the {} server", loaders::display_name(l.kind))))?;
            task.finish_phase();
            let dir = dir.to_path_buf();
            fsx::blocking(move || forge_args(&dir)).await
        }
        LoaderKind::Optifine => Err(Error::unsupported("OptiFine has no server")),
    }
}

fn jar_args(jar: &str) -> Vec<String> {
    vec!["-jar".into(), jar.into(), "nogui".into()]
}

async fn server_jar(ctx: &Ctx, dir: &Path, v: &meta::model::VersionJson, task: &TaskCtx) -> Result<()> {
    let s = v.downloads.as_ref().and_then(|d| d.get("server")).ok_or_else(|| {
        Error::unsupported(format!("Mojang does not offer a server for Minecraft {}", v.id)).hint("Servers exist from version 1.2.5 on.")
    })?;
    task.stage(text!("game.stage.server", "Downloading the server files"));
    let d = Download::new(&s.url, dir.join("server.jar")).size(s.size).hash(s.sha1.clone().map(Hash::Sha1));
    ctx.net.fetch_all_with(vec![d], task, true).await
}

/// Find out how the installed server starts: an argument file since 1.17, a jar before.
fn forge_args(dir: &Path) -> Result<Vec<String>> {
    let wanted = if cfg!(windows) { "win_args.txt" } else { "unix_args.txt" };
    let mut newest: Option<(i64, String)> = None;
    for base in ["libraries/net/neoforged/neoforge", "libraries/net/neoforged/forge", "libraries/net/minecraftforge/forge"] {
        let Ok(rd) = std::fs::read_dir(dir.join(base)) else { continue };
        for e in rd.flatten() {
            let file = e.path().join(wanted);
            // After an update several versions are there. The one just written is the right one.
            if let (Some(t), Some(rel)) = (fsx::mtime_ms(&file), fsx::rel_str(dir, &file))
                && newest.as_ref().is_none_or(|(old, _)| t > *old)
            {
                newest = Some((t, rel));
            }
        }
    }
    if let Some((_, rel)) = newest {
        let mut args = vec![];
        if dir.join("user_jvm_args.txt").is_file() {
            args.push("@user_jvm_args.txt".into());
        }
        args.push(format!("@{rel}"));
        args.push("nogui".into());
        return Ok(args);
    }
    let mut jars: Vec<(i64, String)> = std::fs::read_dir(dir)?
        .flatten()
        .filter_map(|e| Some((fsx::mtime_ms(&e.path())?, e.file_name().into_string().ok()?)))
        .filter(|(_, n)| {
            n.ends_with(".jar")
                && (n.starts_with("forge-") || n.starts_with("minecraftforge-") || n.starts_with("neoforge-"))
                && !n.contains("installer")
        })
        .collect();
    jars.sort();
    let (_, jar) = jars.pop().ok_or_else(|| Error::external("The installer finished, but left no server to start"))?;
    Ok(jar_args(&jar))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_start_arguments() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("forge-1.12.2-14.23.5.2860.jar"), b"").unwrap();
        std::fs::write(d.path().join("forge-1.12.2-14.23.5.2860-installer.jar"), b"").unwrap();
        std::fs::write(d.path().join("minecraft_server.1.12.2.jar"), b"").unwrap();
        assert_eq!(forge_args(d.path()).unwrap(), ["-jar", "forge-1.12.2-14.23.5.2860.jar", "nogui"]);

        let base = d.path().join("libraries/net/neoforged/neoforge/21.1.269");
        std::fs::create_dir_all(&base).unwrap();
        for f in ["win_args.txt", "unix_args.txt"] {
            std::fs::write(base.join(f), b"").unwrap();
        }
        std::fs::write(d.path().join("user_jvm_args.txt"), b"").unwrap();
        let args = forge_args(d.path()).unwrap();
        assert_eq!(args[0], "@user_jvm_args.txt");
        assert!(args[1].starts_with("@libraries/net/neoforged/neoforge/21.1.269/"));
        assert_eq!(args[2], "nogui");
    }
}
