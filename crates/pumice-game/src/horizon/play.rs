//! Starting the game.

use super::builds::{self, Choice, Move, Record};
use super::{Owner, mods, owner, supported, tool};
use crate::launch::session::Session;
use crate::launch::{BeforeLaunch, Extra, LaunchRequest};
use futures_util::future::BoxFuture;
use pumice_accounts::LaunchAccount;
use pumice_base::events::{LogLevel, QuickPlay};
use pumice_base::prelude::*;
use std::time::Duration;

/// Backs up worlds, given the instance and their folders. The crate that can do it is above this
/// one, so the core registers it with `ctx.set_ext(BackUpWorlds(...))`.
#[derive(Clone)]
pub struct BackUpWorlds(pub Arc<BackUp>);
type BackUp = dyn Fn(Ctx, String, Vec<String>) -> BoxFuture<'static, Result<()>> + Send + Sync;

impl Default for BackUpWorlds {
    fn default() -> Self {
        Self(Arc::new(|_, _, _| Box::pin(async { Ok(()) })))
    }
}

/// Start the game. Called by `launch::launch`, which owns the session.
pub async fn start(ctx: &Ctx, inst: &Arc<Instance>, req: &LaunchRequest, account: Option<LaunchAccount>, s: &Arc<Session>) -> Result<()> {
    supported()?;
    let wanted = req.account.clone().or(inst.overrides.account.clone());
    let account = match account {
        Some(a) => a,
        None => pumice_accounts::for_launch(ctx, wanted.as_deref()).await?,
    };
    let own = owner(&account);
    s.set_account(ctx, &account);
    let (choice, record) = ready(ctx, inst, own, s).await?;
    let build = choice.build.clone().ctx("The installation did not finish")?;
    let (args, session) = command(ctx, inst, &build, &record, req, &account);
    if req.dry_run {
        return Ok(());
    }
    let game_dir = ctx.paths.game_dir(&inst.id);
    std::fs::create_dir_all(&game_dir)?;
    let hook = ctx.ext::<BeforeLaunch>().0.clone();
    hook(ctx.clone(), inst.id.clone()).await?;
    protect_worlds(ctx, inst, &game_dir).await?;
    let mut cmd = std::process::Command::new(program(ctx, &choice, &build, &game_dir)?);
    cmd.args(args).current_dir(&game_dir);
    tool::quiet(&mut cmd);
    if session.is_none() {
        cmd.env("HORIZON_PLAYER_NAME", &account.name);
    }
    let priority = inst.overrides.high_priority.unwrap_or(ctx.settings.get().game.high_priority);
    crate::launch::run(ctx, s, cmd, Extra { input: session, priority, rust: true, ..Extra::default() }).await
}

/// The game with the compiled mods, or the plain one when none of them is switched on.
fn program(ctx: &Ctx, c: &Choice, build: &str, game: &Path) -> Result<PathBuf> {
    let client = builds::exe("horizon-client");
    if let Some(m) = &c.made
        && mods::native_enabled(game)?.keys().any(|id| m.mods.contains_key(id))
    {
        let p = fsx::safe_join(&builds::builds_dir(ctx), &m.folder)?.join(&client);
        if p.is_file() {
            return Ok(p);
        }
    }
    Ok(builds::builds_dir(ctx).join(build).join(client))
}

/// Update, repair and build, when there is something to do. Then it is a task that people can watch.
async fn ready(ctx: &Ctx, inst: &Arc<Instance>, own: Owner, s: &Session) -> Result<(Choice, Record)> {
    let choice = builds::choice(inst);
    let current = async {
        let b = choice.build.as_ref()?;
        let r = builds::record(ctx, b)?;
        let native = mods::native_enabled(&ctx.paths.game_dir(&inst.id)).ok()?;
        let whole = builds::is_prepared(ctx, b, &r).await.ok()? && mods::up_to_date(ctx, &choice, &native);
        (whole && choice.pin.as_ref().is_none_or(|p| p == b)).then_some(r)
    }
    .await;
    // Being offline, or a slow server, must not keep anybody from playing.
    let newest = match (&choice.pin, &current) {
        (None, Some(_)) => tokio::time::timeout(Duration::from_secs(6), builds::newest(ctx, false)).await.ok().and_then(Result::ok),
        _ => None,
    };
    let held = |b: &str| choice.held.as_ref().is_some_and(|h| h.build == b);
    let update = newest.filter(|n| Some(&n.id) != choice.build.as_ref() && !held(&n.id));
    if let (Some(r), None) = (&current, &update) {
        return Ok((choice, r.clone()));
    }
    let title = match &update {
        Some(_) => text!("task.horizon.update", "Update Rust Edition"),
        None => text!("task.game.create", "Install {name}", name = inst.name),
    };
    let i = inst.clone();
    let spec = TaskSpec::new("instance.install", title).subject(&inst.id);
    let how = if update.is_some() { Move::Follow } else { Move::Stay };
    let task = ctx.tasks.spawn(ctx, spec, move |ctx, t| async move { builds::ready(&ctx, &i, own, how, &t).await });
    let done = tokio::select! {
        r = ctx.tasks.wait_ok(&task.id) => r,
        _ = s.stop.cancelled() => {
            let _ = ctx.tasks.cancel(&task.id);
            return Err(Error::cancelled());
        }
    };
    if let Err(e) = done {
        // A failed update is no reason not to play: what was there still works.
        let (Some(r), Some(_)) = (current, &update) else { return Err(e) };
        tracing::warn!("playing without the update: {e}");
        notice(
            ctx,
            LogLevel::Warn,
            text!("horizon.notice.updateFailed", "Rust Edition could not be updated. You are playing the version you had."),
            None,
        );
        return Ok((choice, r));
    }
    let now = builds::choice(&*ctx.instances.get(&inst.id)?);
    let r = now.build.as_ref().and_then(|b| builds::record(ctx, b)).ctx("The installation did not finish")?;
    tell(ctx, &choice, &now).await;
    Ok((now, r))
}

fn notice(ctx: &Ctx, level: LogLevel, title: Text, body: Option<Text>) {
    ctx.events.emit(Event::Notice { level, title, body, action: None });
}

/// One line about what an update changed, or why it was not taken.
async fn tell(ctx: &Ctx, before: &Choice, now: &Choice) {
    if now.held.is_some() && now.held != before.held {
        let names = now.held.iter().flat_map(|h| h.because.clone()).collect::<Vec<_>>().join(", ");
        let title =
            text!("horizon.notice.held", "Rust Edition stays on the version you had. Not ready for the new one yet: {mods}", mods = names);
        return notice(ctx, LogLevel::Info, title, None);
    }
    let (Some(old), Some(new)) = (&before.build, &now.build) else { return };
    if old == new {
        return;
    }
    let news = tokio::time::timeout(Duration::from_secs(4), builds::news(ctx, new)).await.ok().flatten();
    let body = news.map(|n| match n.highlights.first() {
        Some(h) => text!(
            "horizon.notice.news",
            "{added} new things and {fixed} fixes. For example: {example}",
            added = n.added,
            fixed = n.fixed,
            example = h
        ),
        None => text!("horizon.notice.fixes", "{fixed} fixes", fixed = n.fixed),
    });
    notice(ctx, LogLevel::Info, text!("horizon.notice.updated", "Rust Edition was updated"), body);
}

/// True when this program saved the world before. The Java Edition drops the mark when it saves.
fn saved_here(level: &Path) -> bool {
    use std::io::Read;
    let Ok(f) = std::fs::File::open(level) else { return true };
    let mut bytes = vec![];
    // Bigger ones exist only as an attack on programs that unpack them.
    let _ = flate2::read::GzDecoder::new(f).take(64 << 20).read_to_end(&mut bytes);
    let mark = b"LastSavedCommit";
    bytes.windows(mark.len()).any(|w| w == mark)
}

/// Worlds that come from the Java Edition are copied before this program changes them.
async fn protect_worlds(ctx: &Ctx, inst: &Instance, game: &Path) -> Result<()> {
    let saves = game.join("saves");
    let folders = fsx::blocking(move || {
        let list = std::fs::read_dir(&saves).into_iter().flatten().flatten();
        Ok(list
            .filter(|e| e.path().join("level.dat").is_file() && !saved_here(&e.path().join("level.dat")))
            .filter_map(|e| e.file_name().into_string().ok())
            .collect::<Vec<_>>())
    })
    .await?;
    if folders.is_empty() {
        return Ok(());
    }
    let back_up = ctx.ext::<BackUpWorlds>().0.clone();
    back_up(ctx.clone(), inst.id.clone(), folders)
        .await
        .map_err(|e| e.context("Your worlds could not be backed up before Rust Edition opens them"))
}

/// Arguments, and the session that goes to standard input. Only options the build knows are passed.
/// An offline account has no session: the game then plays under the name it finds in its environment,
/// with the same id as in the Java Edition, so worlds keep the player.
fn command(ctx: &Ctx, inst: &Instance, id: &str, b: &Record, req: &LaunchRequest, a: &LaunchAccount) -> (Vec<String>, Option<Vec<u8>>) {
    let show = |p: PathBuf| p.to_string_lossy().into_owned();
    let g = &ctx.settings.get().game;
    let o = &inst.overrides;
    let game_dir = show(ctx.paths.game_dir(&inst.id));
    let mut out: Vec<String> = vec![];
    let mut add = |name: &str, value: Option<String>| {
        if b.options.iter().any(|o| o == name) {
            out.push(name.into());
            out.extend(value);
        }
    };
    add("--resources", Some(show(builds::prepared_dir(ctx, id, b))));
    add("--game-dir", Some(game_dir.clone()));
    add("--home", Some(game_dir));
    if o.fullscreen.unwrap_or(g.fullscreen) {
        add("--fullscreen", None);
    } else {
        add("--width", Some(o.width.unwrap_or(g.width).to_string()));
        add("--height", Some(o.height.unwrap_or(g.height).to_string()));
    }
    match &req.target {
        Some(QuickPlay::World { folder }) => add("--quickPlaySingleplayer", Some(folder.clone())),
        Some(QuickPlay::Server { address }) => add("--quickPlayMultiplayer", Some(address.clone())),
        _ => {}
    }
    if a.user_type != "msa" {
        return (out, None);
    }
    add("--session-stdin", None);
    let mut session = json!({ "name": a.name, "uuid": a.uuid, "access_token": a.access_token, "user_type": "msa" });
    if !a.xuid.is_empty() {
        session["xuid"] = json!(a.xuid);
    }
    (out, Some(session.to_string().into_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_goes_to_stdin_and_unknown_options_are_left_out() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let inst = Instance::new("h".into(), "H".into(), "26.4.1".into(), None);
        let b = Record {
            minecraft: "26.4.1".into(),
            options: ["--resources", "--game-dir", "--width", "--height", "--session-stdin", "--quickPlaySingleplayer"]
                .map(String::from)
                .into(),
            ..Default::default()
        };
        let mut a = LaunchAccount {
            id: "1".into(),
            name: "Alex".into(),
            uuid: "069a79f4".into(),
            access_token: "SECRET".into(),
            user_type: "msa".into(),
            xuid: "2535".into(),
            client_id: "c".into(),
            offline: false,
        };
        let req = LaunchRequest { instance: "h".into(), target: Some(QuickPlay::World { folder: "W".into() }), ..Default::default() };
        let (args, session) = command(&ctx, &inst, "nightly-2026-12-25-0342a42", &b, &req, &a);
        assert!(!args.iter().any(|a| a.contains("SECRET") || a == "--home"));
        assert_eq!(args.last().unwrap(), "--session-stdin");
        assert!(args.windows(2).any(|w| w == ["--quickPlaySingleplayer", "W"]));
        let v: Value = serde_json::from_slice(&session.unwrap()).unwrap();
        assert_eq!((v["access_token"].as_str(), v["xuid"].as_str()), (Some("SECRET"), Some("2535")));

        a.user_type = "legacy".into();
        let (args, session) = command(&ctx, &inst, "nightly-2026-12-25-0342a42", &b, &req, &a);
        assert!(session.is_none() && !args.iter().any(|a| a == "--session-stdin"), "an offline account has nothing to hand over");
    }

    #[test]
    fn worlds_of_the_java_edition_are_recognised() {
        use std::io::Write;
        let d = tempfile::tempdir().unwrap();
        let save = |name: &str, body: &[u8]| {
            let mut z = flate2::write::GzEncoder::new(vec![], flate2::Compression::fast());
            z.write_all(body).unwrap();
            let p = d.path().join(name);
            std::fs::write(&p, z.finish().unwrap()).unwrap();
            p
        };
        assert!(!saved_here(&save("java", b"\x0a\0\0DataVersion")));
        assert!(saved_here(&save("rust", b"\x0a\0\0horizon.LastSavedCommit0342")));
    }
}
