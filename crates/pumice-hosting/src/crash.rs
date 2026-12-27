//! Explain why a server ended, and get a new one to start.
//!
//! A server made from the mods of an instance often fails at first: some mod only works in the game,
//! and nobody wrote that down. While such a server never ran, Pumice reads the crash, switches the
//! guilty mod off and tries again.

use crate::live::{self, Live};
use crate::model::{Server, ServerPhase, TakenOut};
use crate::properties::Properties;
use crate::{backup, content, flags, ports, store};
use pumice_base::content::ContentEntry;
use pumice_base::events::LogLevel;
use pumice_base::prelude::*;
use pumice_game::tuning::hardware::Hardware;
use pumice_insight::crash::CrashAnalysis;
use pumice_insight::crash::engine::{Fix, FixAction};
use pumice_insight::crash::server::{ServerCase, analyze_server, culprits};
use std::collections::{BTreeMap, HashSet};

/// Starts in a row that may fail before a person has to look.
pub const MAX_TRIES: usize = 8;
/// A mod that so many others need is not the problem, whatever the log says.
const MAX_FOLLOWERS: usize = 6;
/// Logs are read whole only up to here, to find what the console has beyond them.
const MAX_LOG: u64 = 8 * 1024 * 1024;

/// What the console said that `latest.log` does not hold: errors of Java itself.
fn only_on_console(live: &Live, log: &Path) -> String {
    let known = std::fs::metadata(log).is_ok_and(|m| m.len() <= MAX_LOG).then(|| std::fs::read(log).ok()).flatten().unwrap_or_default();
    let known = String::from_utf8_lossy(&known);
    let written: HashSet<&str> = known.lines().map(|l| l.split_once("]: ").map_or(l, |(_, m)| m).trim()).collect();
    let since = live.state.lock().started_at.unwrap_or(0);
    let (lines, _) = live.lines(0, 4000);
    let ours = |l: &live::HostLogLine| l.src.as_deref() == Some("Pumice") || l.src.as_deref() == Some("console");
    let new = lines.iter().filter(|l| l.t >= since && !ours(l) && !written.contains(l.msg.trim()));
    new.map(|l| l.msg.as_str()).collect::<Vec<_>>().join("\n")
}

/// Everything the rules and their fixes need to know. Blocking.
fn case(ctx: &App, s: &Server) -> ServerCase {
    let dir = store::dir(ctx, &s.id);
    let live = live::of(ctx, &s.id);
    let (phase, exit_code, started) = {
        let st = live.state.lock();
        (st.phase, st.exit_code, st.started_at)
    };
    let hw = Hardware::read(false);
    let max = flags::max_mb(&hw) / 256 * 256;
    let more = (s.memory_mb / 2 * 3 / 256 * 256).min(max);
    let less = (s.memory_mb / 3 * 2 / 256 * 256).max(1024);
    let view = Properties::load(&dir.join("server.properties")).ok().and_then(|p| p.get("view-distance")?.trim().parse::<u32>().ok());
    let mut vars = BTreeMap::from([
        ("server".to_string(), s.id.clone()),
        ("port".into(), s.port.to_string()),
        ("build".into(), s.build.clone().unwrap_or_default()),
    ]);
    let mut add = |k: &str, v: Option<String>| v.and_then(|v| vars.insert(k.into(), v));
    add("moreMemoryMb", (more > s.memory_mb).then(|| more.to_string()));
    add("lessMemoryMb", (less < s.memory_mb).then(|| less.to_string()));
    add("lowerView", Some(view.unwrap_or(10)).filter(|v| *v > 5).map(|v| (v * 2 / 3).max(5).to_string()));
    add("backup", backup::list(ctx, &s.id).first().map(|b| b.id.clone()));
    let others: Vec<u16> = store::list(ctx).into_iter().map(|o| o.port).collect();
    add("freePort", ports::pick(&others, ports::is_free).ok().map(|p| p.to_string()));
    let build = s.build.as_ref().map(|b| format!(" ({b})")).unwrap_or_default();
    ServerCase {
        console: only_on_console(&live, &dir.join("logs/latest.log")),
        dir,
        software: format!("{} {}{build}", s.software.name(), s.mc_version),
        loader: s.software.loader().map(|l| l.as_str().to_string()),
        mc_version: s.mc_version.clone(),
        memory_mb: s.memory_mb,
        since: started.or(s.last_started).unwrap_or(0),
        exit_code,
        crashed: phase == ServerPhase::Crashed,
        vars,
    }
}

/// An installed file that is switched off and answers to an id.
fn switched_off<'a>(s: &'a Server, id: &str) -> Option<&'a ContentEntry> {
    s.content.iter().find(|e| !e.enabled && e.mod_ids.iter().any(|i| i.eq_ignore_ascii_case(id)))
}

/// What the first diagnosis says is missing.
fn missing(a: &CrashAnalysis) -> Option<String> {
    let d = a.diagnoses.first()?;
    let asks = d.fixes.iter().any(|f| matches!(f.id.as_str(), "install-dependency" | "enable-mod"));
    asks.then(|| d.title.args.get("needs").or(d.explanation.args.get("needs"))?.as_str().map(str::to_string)).flatten()
}

/// Why it ended, or what is wrong while it runs. Blocking.
pub fn explain(ctx: &App, s: &Server) -> Result<CrashAnalysis> {
    let mut a = analyze_server(ctx, &case(ctx, s))?;
    // What is missing may lie there, switched off.
    if let Some(e) = missing(&a).and_then(|id| switched_off(s, &id))
        && let Some(f) = a.diagnoses.first_mut().and_then(|d| d.fixes.iter_mut().find(|f| f.id == "install-dependency"))
    {
        *f = Fix {
            id: "enable-mod".into(),
            label: text!("hosting.fix.enable", "Turn on {name} again", name = e.name),
            detail: text!("hosting.fix.enable.detail", "It is already here, only switched off."),
            action: FixAction::Call {
                method: "hosting.content.toggle".into(),
                params: json!({ "server": s.id, "paths": [e.path], "enabled": true }),
            },
            safe: true,
            auto: true,
        };
    }
    Ok(a)
}

/// `first` and all that cannot load without it.
fn with_followers(ctx: &App, s: &Server, first: &str) -> Vec<String> {
    let dir = store::dir(ctx, &s.id);
    let Ok(index) = pumice_insight::mods::ModIndex::load_dir(ctx, &dir, &["mods"], &Default::default()) else {
        return vec![first.into()];
    };
    let mut out = vec![first.to_string()];
    let mut at = 0;
    while let Some(m) = out.get(at).and_then(|p| index.mods.iter().find(|m| &m.path == p)) {
        for other in index.mods.iter().filter(|o| o.enabled) {
            // Another file may bring the same library.
            let lost =
                |id: &String| m.ids.contains(id) && !index.mods.iter().any(|x| x.enabled && !out.contains(&x.path) && x.ids.contains(id));
            if !out.contains(&other.path) && other.depends.iter().any(|d| lost(&d.id)) {
                out.push(other.path.clone());
            }
        }
        at += 1;
    }
    out
}

/// Change something so that the next start may work. False when a person has to decide.
pub(crate) async fn mend(ctx: &Ctx, live: &Live, task: &TaskCtx) -> Result<bool> {
    let s = store::get(ctx, &live.id)?;
    if !s.proving || live.phase() != ServerPhase::Crashed {
        return Ok(false);
    }
    let (c, r) = (ctx.clone(), s.clone());
    let a = fsx::blocking(move || explain(&c, &r)).await?;
    let say = |level, msg: String| live.log(level, Some("Pumice".into()), msg, now_ms());

    // Something was taken out that turns out to be needed.
    if let Some(e) = missing(&a).and_then(|id| switched_off(&s, &id))
        && s.taken_out.get(&e.path).is_some_and(|t| !t.by_start)
    {
        say(LogLevel::Warn, format!("{} is needed after all, so it is switched on again.", e.name));
        task.stage(text!("hosting.stage.putBack", "Putting {name} back and trying again", name = e.name));
        content::toggle(ctx, &s, vec![e.path.clone()], true).await?;
        return Ok(true);
    }

    let on = |p: &String| s.content.iter().any(|e| e.enabled && &e.path == p);
    for first in culprits(&a).into_iter().filter(on) {
        let (c, r) = (ctx.clone(), s.clone());
        let paths = fsx::blocking(move || Ok(with_followers(&c, &r, &first))).await?;
        if paths.len() > MAX_FOLLOWERS {
            continue;
        }
        let name = |p: &str| s.content.iter().find(|e| e.path == p).map_or(p.to_string(), |e| e.name.clone());
        let names: Vec<String> = paths.iter().map(|p| name(p)).collect();
        let why = a.diagnoses[0].title.clone();
        say(LogLevel::Warn, format!("{}. Switching off {} and trying again.", why.en, names.join(", ")));
        task.stage(text!("hosting.stage.takeOut", "Taking out {name} and trying again", name = names[0]));
        content::toggle(ctx, &s, paths.clone(), false).await?;
        let first_name = names[0].clone();
        store::update(ctx, &s.id, |s| {
            for (i, p) in paths.into_iter().enumerate() {
                let reason = if i == 0 {
                    why.clone()
                } else {
                    text!("hosting.mod.needsTaken", "It needs {name}, which was taken out.", name = first_name)
                };
                s.taken_out.insert(p, TakenOut { at: now_ms(), reason, by_start: true });
            }
        })?;
        return Ok(true);
    }
    Ok(false)
}
