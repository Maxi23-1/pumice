//! Where the time goes between pressing play and the main menu.

use crate::logs;
use crate::mods::ModIndex;
use crate::stats::db as sessions;
use pumice_base::events::LogLine;
use pumice_base::prelude::*;
use pumice_base::rusqlite::OptionalExtension;
use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    /// Java itself, before the first line of the log.
    Jvm,
    /// The mod loader looks for mods and checks them.
    LoaderDiscovery,
    /// Mods change the code of the game.
    Transform,
    /// Blocks, items and the start-up code of the mods.
    Registries,
    /// Window and graphics card.
    Window,
    /// Models, languages and the other resources.
    ResourceReload,
    TextureStitching,
    SoundEngine,
    Menu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Confidence {
    /// The loader or the mod measured it.
    Measured,
    /// The slow line comes from the mod itself.
    Likely,
    /// Only a gap between two lines; the work may belong to someone else.
    Guess,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StageTime {
    pub stage: Stage,
    pub ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Gap {
    pub ms: i64,
    pub stage: Stage,
    /// Time since the start.
    pub at_ms: i64,
    /// Last line before the silence and first line after it.
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModTime {
    pub mod_id: String,
    pub name: String,
    pub ms: i64,
    pub confidence: Confidence,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StartupReport {
    pub total_ms: i64,
    /// Precision of the clock behind these numbers. Files written by the game only have seconds.
    pub resolution_ms: u32,
    /// False when the log never shows that the menu was reached.
    pub complete: bool,
    pub stages: Vec<StageTime>,
    /// Longest silences first.
    pub gaps: Vec<Gap>,
    /// Slowest first. Most loaders do not measure mods, so read `confidence`.
    pub mods: Vec<ModTime>,
    pub mod_count: u32,
}

struct Patterns {
    took_mod: Regex,
    duration: Regex,
}

static P: LazyLock<Patterns> = LazyLock::new(|| {
    let re = |s: &str| Regex::new(s).expect("built-in pattern");
    Patterns {
        // `Mod create took 1.234 s`, `create : 1234 ms`, `Loading mod create took 120ms`
        took_mod: re(
            r"(?i)\bmod(?:id)?:? '?([a-z][a-z0-9_-]+)'? (?:took|loaded in|initiali[sz]ed in|finished in)[: ]+([0-9]+(?:\.[0-9]+)?) ?(ms|s\b|seconds?|milliseconds?)",
        ),
        duration: re(r"(?i)\b(?:took|in|after)[: ]+([0-9]+(?:\.[0-9]+)?) ?(ms|s\b|seconds?|milliseconds?)"),
    }
});

fn millis(n: &str, unit: &str) -> i64 {
    let n: f64 = n.parse().unwrap_or(0.0);
    (if unit.to_ascii_lowercase().starts_with('m') { n } else { n * 1000.0 }) as i64
}

/// The stage that a line opens. Later stages never go back to an earlier one, except for the
/// ones that run side by side during the resource reload.
fn opens(msg: &str) -> Option<Stage> {
    let any = |keys: &[&str]| keys.iter().any(|k| msg.contains(k));
    Some(if any(&["-atlas", "Stitching", "Created: "]) && msg.contains("tlas") {
        Stage::TextureStitching
    } else if any(&["Sound engine started", "Starting up SoundSystem", "OpenAL initialized", "SoundSystem Author"]) {
        Stage::SoundEngine
    } else if any(&["Reloading ResourceManager", "Reloading resource manager"]) {
        Stage::ResourceReload
    } else if any(&[
        "Backend library: ",
        "LWJGL Version",
        "LWJGL version",
        "Using graphics backend",
        "OpenGL Vendor",
        "GL info",
        "Setting user: ",
    ]) {
        Stage::Window
    } else if any(&[
        "Datafixer optimizations",
        "Bootstrap",
        "Initializing mods",
        "Registering",
        "ModLoader",
        "Early Window",
        "FMLCommonSetup",
        "Constructing mods",
        "Configuring",
        "Forge mod loading, version",
        "NeoForge mod loading",
    ]) {
        Stage::Registries
    } else if any(&[
        "Compatibility level set to",
        "SpongePowered MIXIN",
        "Successfully started async appender",
        "LaunchTarget",
        "Launching target",
        "Mixing ",
        "MixinExtras",
    ]) {
        Stage::Transform
    } else if any(&[
        "Loading Minecraft ",
        "ModLauncher running",
        "ModLauncher ",
        "Loading Quilt Loader",
        "Quilt Loader",
        "FMLTweaker",
        "Found mod file",
        "Loading ",
        "mods:",
    ]) {
        Stage::LoaderDiscovery
    } else {
        return None;
    })
}

struct Entry {
    at: i64,
    src: Option<String>,
    msg: String,
}

struct Builder {
    entries: Vec<Entry>,
}

/// Lines beyond this are noise of a broken mod; the stages are clear long before.
const MAX_ENTRIES: usize = 30_000;

impl Builder {
    fn push(&mut self, at: i64, src: Option<&str>, msg: &str) {
        if self.entries.len() < MAX_ENTRIES && !msg.trim().is_empty() {
            self.entries.push(Entry { at, src: src.map(str::to_string), msg: msg.trim().chars().take(240).collect() });
        }
    }

    /// Times are relative to the start of the process.
    fn finish(mut self, end: Option<i64>, resolution_ms: u32, mods: &ModIndex) -> StartupReport {
        self.entries.sort_by_key(|e| e.at);
        let total = end.or(self.entries.last().map(|e| e.at)).unwrap_or(0).max(0);
        self.entries.retain(|e| e.at <= total);
        let mut times: BTreeMap<Stage, i64> = BTreeMap::new();
        let mut gaps: Vec<Gap> = vec![];
        let mut by_mod: BTreeMap<String, ModTime> = BTreeMap::new();
        let mut stage = Stage::Jvm;
        let mut last = 0;
        let mut before = String::from("(start of the process)");
        for e in &self.entries {
            let wait = e.at - last;
            // Time belongs to the stage that was open while it passed.
            *times.entry(stage).or_default() += wait;
            if wait > 0 {
                gaps.push(Gap { ms: wait, stage, at_ms: last, before: before.clone(), after: e.msg.clone() });
                gaps.sort_by_key(|g| std::cmp::Reverse(g.ms));
                gaps.truncate(8);
            }
            self::attribute(e, wait, resolution_ms, mods, &mut by_mod);
            let next = opens(&e.msg);
            stage = match next {
                Some(n) if n > stage => n,
                // Any log line means that Java is up and the loader is working.
                None if stage == Stage::Jvm => Stage::LoaderDiscovery,
                _ => stage,
            };
            last = e.at;
            before = e.msg.clone();
        }
        if total > last {
            let s = if end.is_some() && stage >= Stage::ResourceReload { Stage::Menu } else { stage };
            *times.entry(s).or_default() += total - last;
        }
        let mut mods_out: Vec<ModTime> = by_mod.into_values().filter(|m| m.ms >= 50).collect();
        mods_out.sort_by_key(|m| std::cmp::Reverse(m.ms));
        mods_out.truncate(25);
        StartupReport {
            total_ms: total,
            resolution_ms,
            complete: end.is_some(),
            stages: times.into_iter().filter(|(_, ms)| *ms > 0).map(|(stage, ms)| StageTime { stage, ms }).collect(),
            gaps,
            mods: mods_out,
            mod_count: mods.mods.iter().filter(|m| m.enabled).count() as u32,
        }
    }
}

fn attribute(e: &Entry, wait: i64, resolution: u32, mods: &ModIndex, out: &mut BTreeMap<String, ModTime>) {
    let mut add = |id: &str, name: &str, ms: i64, confidence: Confidence| {
        let m = out.entry(id.to_string()).or_insert_with(|| ModTime { mod_id: id.into(), name: name.into(), ms: 0, confidence });
        match (m.confidence == Confidence::Measured, confidence == Confidence::Measured) {
            // A measured time replaces guesses, and guesses never add to it.
            (false, true) => (m.ms, m.confidence) = (ms, confidence),
            (true, false) => {}
            _ => m.ms += ms,
        }
    };
    if let Some(c) = P.took_mod.captures(&e.msg) {
        let known = mods.resolve(&c[1]);
        add(known.map_or(&c[1], |m| &m.id), known.map_or(&c[1], |m| &m.name), millis(&c[2], &c[3]), Confidence::Measured);
        return;
    }
    // The logger is named after the mod or after one of its classes.
    let Some(src) = e.src.as_deref() else { return };
    let Some(m) = mods.resolve(src.split('/').next().unwrap_or(src)).or_else(|| mods.owner_of_class(src)) else { return };
    if m.id.is_empty() {
        return;
    }
    if let Some(c) = P.duration.captures(&e.msg) {
        add(&m.id, &m.name, millis(&c[1], &c[2]), Confidence::Measured);
    } else if wait >= 100.max(resolution as i64) {
        let confidence = if resolution < 1000 && wait >= 250 { Confidence::Likely } else { Confidence::Guess };
        add(&m.id, &m.name, wait, confidence);
    }
}

/// From lines received live, which carry milliseconds.
pub fn from_lines(batches: &[Arc<Vec<LogLine>>], spawned_at: i64, ready_at: i64, mods: &ModIndex) -> StartupReport {
    let mut b = Builder { entries: vec![] };
    for l in batches.iter().flat_map(|b| b.iter()) {
        let p = if l.msg.starts_with('[') {
            logs::parse_line(&l.msg)
        } else {
            logs::Line { time: None, level: None, thread: None, logger: None, msg: &l.msg }
        };
        if p.msg.trim_start().starts_with("at ") {
            continue;
        }
        b.push((l.t - spawned_at).max(0), p.logger.or(l.src.as_deref()), p.msg);
    }
    b.finish(Some((ready_at - spawned_at).max(0)), 1, mods)
}

/// From a log file. `spawned` is the time of day of the start of the process, when known.
pub fn from_log(reader: impl std::io::Read, spawned: Option<i64>, mods: &ModIndex) -> Result<StartupReport> {
    let mut b = Builder { entries: vec![] };
    let (mut first, mut days, mut prev) = (None, 0i64, 0i64);
    let (mut end, mut fine) = (None, false);
    logs::for_each_line(reader, |_, l| {
        let p = logs::parse_line(l);
        let Some(t) = p.time.map(|t| t as i64) else { return true };
        fine |= t % 1000 != 0;
        // The clock went past midnight.
        if t + 43_200_000 < prev {
            days += 1;
        }
        prev = t;
        let t = t + days * 86_400_000;
        let base = *first.get_or_insert_with(|| spawned.filter(|s| (0..600_000).contains(&(t - s))).unwrap_or(t));
        // A world or a server means that the menu is behind us.
        if p.msg.starts_with("Starting integrated") || p.msg.starts_with("Connecting to ") {
            return false;
        }
        b.push(t - base, p.logger.or(p.thread), p.msg);
        // The last thing that happens before the menu shows up is the end of the resource reload:
        // sounds and atlases, in an order that depends on the version.
        if p.msg.contains("Sound engine started") || p.msg.contains("-atlas") {
            end = Some(t - base);
        }
        b.entries.len() < MAX_ENTRIES
    })?;
    // Lines after the menu belong to play time, not to the start.
    Ok(b.finish(end, if fine { 1 } else { 1000 }, mods))
}

/// Compute and store the report of a run that just reached the menu.
pub fn record(ctx: &App, instance: &str, session: &str, lines: &[Arc<Vec<LogLine>>], from: i64, to: i64) -> Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    let mods = ModIndex::load(ctx, instance)?;
    let json = serde_json::to_string(&from_lines(lines, from, to, &mods))?;
    ctx.db.with(|c| Ok(c.execute("UPDATE insight_sessions SET startup = ?2 WHERE session = ?1", (session, json)).map(|_| ())?))
}

/// The stored report of a run, or one made from `latest.log`.
pub fn load(ctx: &App, instance: &str, session: Option<&str>) -> Result<StartupReport> {
    let sql = "SELECT startup FROM insight_sessions WHERE instance = ?1 AND startup IS NOT NULL AND (?2 IS NULL OR session = ?2) ORDER BY started_at DESC LIMIT 1";
    let stored: Option<String> = ctx.db.with(|c| Ok(c.query_row(sql, (instance, session), |r| r.get(0)).optional()?))?;
    if let Some(s) = stored {
        return Ok(serde_json::from_str(&s)?);
    }
    let last = sessions::latest(ctx, instance)?;
    if session.is_some_and(|s| last.as_ref().is_none_or(|l| l.session != s)) {
        return Err(Error::not_found("There is no start-up report for that run"));
    }
    let file = std::fs::File::open(ctx.paths.game_dir(instance).join("logs/latest.log"))
        .map_err(|_| Error::not_found("This instance has no log yet").hint("Start the game once."))?;
    let spawned = last.and_then(|l| l.spawned_at).map(|t| {
        use pumice_base::chrono::{Local, TimeZone, Timelike};
        Local.timestamp_millis_opt(t).earliest().map_or(0, |d| d.num_seconds_from_midnight() as i64 * 1000)
    });
    from_log(file, spawned, &ModIndex::load(ctx, instance)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::ModInfo;

    fn index() -> ModIndex {
        ModIndex {
            mods: vec![
                ModInfo {
                    path: "mods/a.jar".into(),
                    enabled: true,
                    id: "alpha".into(),
                    name: "Alpha".into(),
                    ids: vec!["alpha".into()],
                    packages: vec!["dev.alpha".into()],
                    ..Default::default()
                },
                ModInfo {
                    path: "mods/b.jar".into(),
                    enabled: true,
                    id: "beta".into(),
                    name: "Beta".into(),
                    ids: vec!["beta".into()],
                    ..Default::default()
                },
            ],
        }
    }

    #[test]
    fn stages_from_a_fabric_log() {
        let log = "[10:00:02] [main/INFO]: Loading Minecraft 1.21.1 with Fabric Loader 0.16.0\n\
[10:00:02] [main/INFO]: Loading 2 mods:\n\
[10:00:04] [main/INFO]: SpongePowered MIXIN Subsystem Version=0.8.7\n\
[10:00:09] [Datafixer Bootstrap/INFO]: 226 Datafixer optimizations took 300 milliseconds\n\
[10:00:14] [Render thread/INFO]: (alpha) Ready\n\
[10:00:15] [Render thread/INFO]: Setting user: Kid\n\
[10:00:16] [Render thread/INFO]: Backend library: LWJGL version 3.3.3\n\
[10:00:17] [Render thread/INFO]: Reloading ResourceManager: vanilla, fabric\n\
[10:00:23] [Render thread/INFO]: Created: 1024x512x4 minecraft:textures/atlas/blocks.png-atlas\n\
[10:00:25] [Render thread/INFO]: Sound engine started\n\
[10:05:00] [Render thread/INFO]: Something much later\n";
        let r = from_log(log.as_bytes(), Some(36_000_000), &index()).unwrap();
        assert!(r.complete);
        assert_eq!((r.total_ms, r.resolution_ms), (25_000, 1000));
        let get = |s| r.stages.iter().find(|x| x.stage == s).map_or(0, |x| x.ms);
        assert_eq!(get(Stage::Jvm), 2000);
        assert_eq!(get(Stage::LoaderDiscovery), 2000);
        assert_eq!(get(Stage::Transform), 5000);
        assert_eq!(get(Stage::Registries), 6000);
        assert_eq!(get(Stage::ResourceReload), 6000);
        assert_eq!(r.stages.iter().map(|s| s.ms).sum::<i64>(), r.total_ms);
        assert_eq!(r.gaps[0].ms, 6000);
        assert!(r.gaps[0].after.contains("atlas"));
        assert_eq!(r.mods, [ModTime { mod_id: "alpha".into(), name: "Alpha".into(), ms: 5000, confidence: Confidence::Guess }]);
    }

    #[test]
    fn live_lines_and_measured_mods() {
        let l = |t: i64, src: &str, msg: &str| LogLine {
            t,
            level: pumice_base::events::LogLevel::Info,
            src: Some(src.into()),
            msg: msg.into(),
        };
        let lines = Arc::new(vec![
            l(1500, "main", "Loading Minecraft 1.21.1 with Fabric Loader 0.16.0"),
            l(2000, "dev.alpha.Main", "warming up"),
            l(2600, "dev.alpha.Main", "still warming up"),
            l(3000, "main", "Mod beta took 0.9 s"),
        ]);
        let r = from_lines(&[lines], 1000, 5000, &index());
        assert_eq!((r.total_ms, r.resolution_ms, r.complete), (4000, 1, true));
        assert_eq!(r.mods[0], ModTime { mod_id: "alpha".into(), name: "Alpha".into(), ms: 1100, confidence: Confidence::Likely });
        assert_eq!(r.mods[1], ModTime { mod_id: "beta".into(), name: "Beta".into(), ms: 900, confidence: Confidence::Measured });
    }

    #[test]
    fn midnight_and_empty() {
        let r = from_log(
            &b"[23:59:59] [main/INFO]: Loading Minecraft 1.21\n[00:00:03] [Render thread/INFO]: Sound engine started\n"[..],
            None,
            &index(),
        )
        .unwrap();
        assert_eq!(r.total_ms, 4000);
        let r = from_log(&b""[..], None, &index()).unwrap();
        assert_eq!((r.total_ms, r.complete), (0, false));
    }
}
