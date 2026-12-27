//! `crash.*`: what went wrong and what to do about it.

pub mod engine;
pub mod hserr;
pub mod report;
mod rules;
pub mod server;

use crate::logs::{self, Trace};
use crate::mods::ModIndex;
use crate::redact::redact;
use crate::stats::db as sessions;
use engine::{Diagnosis, FixAction, Input, Scanner, Suspect, WeightedTrace};
use hserr::HsErr;
use pumice_base::prelude::*;
use pumice_base::settings::MemoryChoice;
use report::CrashReport;
use std::sync::LazyLock;

pub use engine::add_rules;

/// Crash reports are text files of a few hundred kilobytes; anything larger is not one.
const MAX_REPORT: u64 = 16 * 1024 * 1024;

#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct CrashAnalyzeParams {
    /// Instance id or name. Optional when `text` is given.
    pub instance: Option<String>,
    /// Look at one run. Without `session`, `file` or `text`, the last run is used.
    pub session: Option<String>,
    /// A log or report inside the game folder, for example `crash-reports/crash-....txt`.
    pub file: Option<String>,
    /// Pasted text: a crash report, a log or a JVM error file.
    pub text: Option<String>,
    /// Exit code, when it is known and the text does not say it.
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct KeyFacts {
    /// Class of the root exception, or the signal of a native crash.
    pub exception: Option<String>,
    pub message: Option<String>,
    /// Description line of the crash report.
    pub description: Option<String>,
    pub time: Option<String>,
    pub mc_version: Option<String>,
    pub java: Option<String>,
    pub loader: Option<String>,
    pub memory: Option<String>,
    /// Most memory the game could use.
    pub max_memory_mb: Option<u64>,
    pub gpu: Option<String>,
    pub cpu: Option<String>,
    pub os: Option<String>,
    pub exit_code: Option<i32>,
    pub mod_count: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrashAnalysis {
    pub instance: Option<String>,
    pub session: Option<String>,
    /// Files that were read, relative to the game folder.
    pub files: Vec<String>,
    /// Best explanation first. Never empty.
    pub diagnoses: Vec<Diagnosis>,
    pub facts: KeyFacts,
    /// The error with its most useful lines.
    pub stack_trace: String,
    /// Markdown without personal data, ready to paste in a forum.
    pub report: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CrashListParams {
    pub instance: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CrashFileKind {
    CrashReport,
    JvmError,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CrashFile {
    /// Pass it back as `file` to `crash.analyze`.
    pub file: String,
    pub kind: CrashFileKind,
    pub time: i64,
    pub size: u64,
    /// First words of the error.
    pub title: String,
}

pub fn register(r: &mut Registry) {
    r.add(
        "crash.analyze",
        Scope::GameLogs,
        "Explain a crash in plain language, name the suspects and offer fixes. Looks at the last run unless told otherwise.",
        |ctx, p: CrashAnalyzeParams| async move { fsx::blocking(move || analyze(&ctx, &p)).await },
    );
    r.add(
        "crash.list",
        Scope::GameLogs,
        "List crash reports and JVM error files of an instance, newest first.",
        |ctx, p: CrashListParams| async move {
            fsx::blocking(move || {
                let id = ctx.instances.find(&p.instance)?.id.clone();
                Ok(list(&ctx, &id))
            })
            .await
        },
    );
}

/// Where the last console lines of a run are kept. The JVM prints its own start-up errors there
/// and never in `latest.log`.
pub fn console_file(ctx: &App, instance: &str, session: &str) -> PathBuf {
    ctx.paths.instance(instance).join("insight/console").join(format!("{}.log", fsx::sanitize_filename(session)))
}

pub fn list(ctx: &App, instance: &str) -> Vec<CrashFile> {
    list_in(&ctx.paths.game_dir(instance))
}

/// The same for any folder that Minecraft runs in.
pub fn list_in(game: &Path) -> Vec<CrashFile> {
    let mut out = Vec::new();
    let mut take = |dir: &str, kind: CrashFileKind, fits: fn(&str) -> bool| {
        for e in std::fs::read_dir(game.join(dir)).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_file() || !fits(&name) {
                continue;
            }
            let title = title_of(&e.path(), kind);
            let file = if dir.is_empty() { name } else { format!("{dir}/{name}") };
            out.push(CrashFile { file, kind, time: fsx::mtime_ms(&e.path()).unwrap_or(0), size: meta.len(), title });
        }
    };
    take("crash-reports", CrashFileKind::CrashReport, |n| n.starts_with("crash-") && n.ends_with(".txt"));
    take("", CrashFileKind::JvmError, |n| n.starts_with("hs_err_pid") && n.ends_with(".log"));
    out.sort_by_key(|f| std::cmp::Reverse(f.time));
    out
}

fn title_of(path: &Path, kind: CrashFileKind) -> String {
    let (mut description, mut error) = (String::new(), String::new());
    let _ = logs::for_each_line_in(path, |no, l| {
        match kind {
            CrashFileKind::CrashReport => {
                if let Some(d) = l.strip_prefix("Description: ") {
                    description = d.trim().into();
                } else if !description.is_empty()
                    && let Some((class, _)) = logs::Throwable::head(l)
                {
                    error = class.rsplit('.').next().unwrap_or_default().into();
                }
            }
            CrashFileKind::JvmError => {
                let c = l.trim_start_matches('#').trim();
                if c.starts_with("EXCEPTION_") || c.starts_with("SIG") || c.contains("insufficient memory") {
                    error = c.split(" (0x").next().unwrap_or(c).chars().take(80).collect();
                }
            }
        }
        error.is_empty() && no < 40
    });
    match (description.is_empty(), error.is_empty()) {
        (false, false) => format!("{description}: {error}"),
        (false, true) => description,
        _ => error,
    }
}

/// Facts that only the log knows, collected while the rules scan it.
#[derive(Default)]
struct LogFacts {
    mc: Option<String>,
    loader: Option<String>,
    java: Option<String>,
    gpu: Option<String>,
    max_mb: Option<u64>,
}

impl LogFacts {
    fn see(&mut self, l: &str) {
        // Cheap tests first: this runs on every line.
        if self.mc.is_none()
            && let Some((_, r)) = l.split_once("Loading Minecraft ")
        {
            let (mc, rest) = r.split_once(" with ").unwrap_or((r, ""));
            self.mc = Some(mc.trim().into());
            self.loader = Some(rest.trim().replace(" Loader", "")).filter(|s| !s.is_empty());
        }
        if self.java.is_none() {
            if let Some((_, r)) = l.split_once("java version ") {
                self.java = r.split([';', ',']).next().map(|s| s.replace(" by ", ", ").trim().to_string());
            } else if let Some((_, r)) = l.split_once("Java is ") {
                self.java = Some(r.trim().into());
            }
        }
        if self.gpu.is_none() {
            if let Some((_, r)) = l.split_once("Using graphics backend ") {
                self.gpu = Some(r.trim().into());
            } else if let Some((_, r)) = l.split_once("OpenGL Renderer: ").or_else(|| l.split_once("GL info: ")) {
                self.gpu = Some(r.trim().into());
            }
        }
        if self.loader.is_none()
            && l.contains("--fml.")
            && let Some((name, r)) = l
                .split_once("--fml.neoForgeVersion, ")
                .map(|(_, r)| ("NeoForge", r))
                .or_else(|| l.split_once("--fml.forgeVersion, ").map(|(_, r)| ("Forge", r)))
        {
            self.loader = Some(format!("{name} {}", r.split([',', ']']).next().unwrap_or_default().trim()));
        }
    }
}

struct Source {
    name: String,
    content: Content,
}

enum Content {
    File(PathBuf),
    Text(String),
}

fn sources(ctx: &App, instance: &str, p: &CrashAnalyzeParams, row: Option<&sessions::SessionRow>) -> Result<Vec<Source>> {
    let game = ctx.paths.game_dir(instance);
    if let Some(f) = &p.file {
        let path = fsx::safe_join(&game, f)?;
        if !path.is_file() {
            return Err(Error::not_found(format!("There is no file called {f} in this instance")));
        }
        return Ok(vec![Source { name: f.clone(), content: Content::File(path) }]);
    }
    let mut out: Vec<Source> = Vec::new();
    // File times of the run, with a margin for clocks that round to seconds.
    let from = row.map_or(0, |r| r.started_at - 2_000);
    let to = row.and_then(|r| r.ended_at).map_or(i64::MAX, |e| e + 120_000);
    let files = list(ctx, instance);
    let fits = |t: i64| t >= from && t <= to;
    let named = row.and_then(|r| r.crash_report.as_ref()).and_then(|c| files.iter().find(|f| &f.file == c));
    let newest = files.first().map_or(0, |f| f.time);
    for kind in [CrashFileKind::CrashReport, CrashFileKind::JvmError] {
        let pick = if row.is_some() {
            named.filter(|f| f.kind == kind).or_else(|| files.iter().find(|f| f.kind == kind && fits(f.time)))
        } else {
            // No recorded run: the newest file, plus the other kind when both come from one crash.
            files.iter().find(|f| f.kind == kind && newest - f.time < 60_000)
        };
        if let Some(f) = pick {
            out.push(Source { name: f.file.clone(), content: Content::File(game.join(&f.file)) });
        }
    }
    let log = game.join("logs/latest.log");
    let log_time = fsx::mtime_ms(&log).unwrap_or(-1);
    if log_time >= 0 && (if row.is_some() { fits(log_time) } else { out.is_empty() || (log_time - newest).abs() < 300_000 }) {
        out.push(Source { name: "logs/latest.log".into(), content: Content::File(log) });
    }
    if let Some(r) = row {
        let console = console_file(ctx, instance, &r.session);
        if console.is_file() {
            out.push(Source { name: "console".into(), content: Content::File(console) });
        }
    }
    Ok(out)
}

/// The whole analysis. Blocking.
pub fn analyze(ctx: &App, p: &CrashAnalyzeParams) -> Result<CrashAnalysis> {
    let inst = match &p.instance {
        Some(i) => Some(ctx.instances.find(i)?),
        None if p.text.is_some() => None,
        None => return Err(Error::invalid("Say which instance crashed, or paste the text of the crash")),
    };
    let mut row = None;
    let files = if let Some(t) = &p.text {
        vec![Source { name: "pasted text".into(), content: Content::Text(t.clone()) }]
    } else {
        let id = &inst.as_ref().ctx("The instance is missing")?.id;
        if p.file.is_none() {
            row = match &p.session {
                Some(s) => Some(sessions::get(ctx, s)?.filter(|r| &r.instance == id).ctx("There is no record of that run")?),
                None => sessions::latest(ctx, id)?,
            };
        }
        sources(ctx, id, p, row.as_ref())?
    };
    if files.is_empty() && row.is_none() && p.exit_code.is_none() {
        return Err(Error::not_found("This instance has no crash report and no log yet")
            .hint("Start the game once, or paste the text of the crash."));
    }

    let rules = engine::rule_set(ctx)?;
    let mut input = Input {
        exit_code: p.exit_code.or(row.as_ref().and_then(|r| r.exit_code)),
        killed: row.as_ref().is_some_and(|r| r.killed),
        ..Default::default()
    };
    if let Some(i) = &inst {
        input.mods = ModIndex::load(ctx, &i.id).unwrap_or_default();
        input.loader = i.loader.as_ref().map(|l| l.kind.as_str().to_string());
    }
    let mut facts = LogFacts::default();
    for s in &files {
        read_source(&rules, &mut input, &mut facts, s)?;
    }
    distinct_traces(&mut input);

    let facts = key_facts(&input, facts, inst.as_deref());
    input.java = facts.java.as_deref().and_then(java_major);
    prepare_vars(ctx, &mut input, &facts, inst.as_deref());

    let mut diagnoses = rules.run(&input);
    for d in &mut diagnoses {
        d.fixes.iter_mut().for_each(|f| complete_overrides(f, inst.as_deref()));
        if inst.is_none() {
            // Nothing to act on: keep the advice, drop the buttons.
            d.fixes.retain(|f| !matches!(f.action, FixAction::Call { .. }));
        }
    }
    diagnoses.retain(|d| d.confidence >= 0.2);
    // People also ask about a game that closed as it should. Its log is full of harmless errors.
    if p.file.is_none() && row.as_ref().is_some_and(|r| !r.crashed && !r.killed && r.exit_code == Some(0)) {
        diagnoses.retain(|d| d.confidence >= 0.7);
        if diagnoses.is_empty() {
            diagnoses.push(ended_well(&input));
        }
    } else {
        fallback(&input, &mut diagnoses, inst.as_deref());
    }
    diagnoses.truncate(6);

    let stack_trace = stack_of(&input);
    let mut a = CrashAnalysis {
        instance: inst.map(|i| i.id.clone()),
        session: row.map(|r| r.session),
        files: files.into_iter().map(|f| f.name).collect(),
        diagnoses,
        facts,
        stack_trace,
        report: String::new(),
    };
    a.report = markdown(&a, &input);
    Ok(a)
}

/// The console repeats the log; the same error must not count as two.
fn distinct_traces(input: &mut Input) {
    let mut seen = std::collections::HashSet::new();
    input
        .traces
        .retain(|t| seen.insert(t.trace.root().map(|r| (r.class.clone(), r.message.clone(), r.frames.first().map(|f| f.raw.clone())))));
}

fn stack_of(input: &Input) -> String {
    input
        .main_trace()
        .map(|t| trim_trace(&t.trace))
        .unwrap_or_else(|| input.hs.as_ref().map(|h| h.frames.iter().take(20).cloned().collect::<Vec<_>>().join("\n")).unwrap_or_default())
}

fn read_source(rules: &engine::RuleSet, input: &mut Input, facts: &mut LogFacts, s: &Source) -> Result<()> {
    let head = match &s.content {
        Content::Text(t) => t.clone(),
        Content::File(p) => {
            // Enough to tell what the file is; logs are never loaded whole.
            let size = std::fs::metadata(p)?.len();
            let known = s.name.starts_with("crash-reports/") || s.name.contains("hs_err");
            if known && size <= MAX_REPORT { String::from_utf8_lossy(&std::fs::read(p)?).into_owned() } else { first_bytes(p, 64 * 1024)? }
        }
    };
    let whole = |head: &str| -> Result<String> {
        match &s.content {
            Content::Text(_) => Ok(head.to_string()),
            Content::File(p) if std::fs::metadata(p)?.len() <= MAX_REPORT => Ok(String::from_utf8_lossy(&std::fs::read(p)?).into_owned()),
            Content::File(_) => Ok(head.to_string()),
        }
    };
    let mut is_log = true;
    if CrashReport::looks_like(&head) && input.report.is_none() {
        let text = whole(&head)?;
        let r = CrashReport::parse(&text);
        if !r.trace.chain.is_empty() {
            input.traces.push(WeightedTrace { trace: r.trace.clone(), file: s.name.clone(), weight: 1.0 });
        }
        input.report = Some(r);
        // A launcher log may hold a report between other lines; a report file holds nothing else.
        is_log = !head.trim_start().starts_with("---- Minecraft");
    } else if HsErr::looks_like(&head) && input.hs.is_none() {
        input.hs = Some(HsErr::parse(&whole(&head)?));
        is_log = !head.trim_start().starts_with('#');
    }
    let mut scanner = Scanner { rules, input };
    match &s.content {
        Content::Text(t) => scanner.feed(&s.name, t.as_bytes(), is_log, |l| facts.see(l)),
        Content::File(p) => scanner.feed(&s.name, std::fs::File::open(p)?, is_log, |l| facts.see(l)),
    }
}

fn first_bytes(p: &Path, n: u64) -> Result<String> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(p)?.take(n).read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

/// `17` from `17.0.8, Microsoft`, `8` from `1.8.0_51`.
pub fn java_major(v: &str) -> Option<u32> {
    let mut n = v.trim().split(|c: char| !c.is_ascii_digit()).map(|s| s.parse::<u32>().ok());
    match n.next()?? {
        1 => n.next()?,
        n => Some(n),
    }
}

fn key_facts(input: &Input, log: LogFacts, inst: Option<&Instance>) -> KeyFacts {
    let r = input.report.as_ref();
    let hs = input.hs.as_ref();
    let get = |k: &str| r.and_then(|r| r.detail(k)).filter(|s| !s.is_empty()).map(str::to_string);
    let root = input.main_trace().and_then(|t| t.trace.root());
    let gpu = r
        .and_then(|r| {
            r.sections
                .iter()
                .flat_map(|s| &s.details)
                .find(|(k, _)| k.starts_with("Graphics card #") && k.ends_with("name"))
                .map(|(_, v)| v.clone())
        })
        .or_else(|| get("Backend API"))
        .or(log.gpu);
    let count = r.map(|r| r.mods.len()).filter(|n| *n > 0).unwrap_or(input.mods.mods.iter().filter(|m| m.enabled).count());
    static XMX: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"-Xmx([0-9]+)([kKmMgG]?)").expect("built-in pattern"));
    let xmx = |s: &str| {
        let c = XMX.captures(s)?;
        let n: u64 = c[1].parse().ok()?;
        Some(match &c[2] {
            "g" | "G" => n * 1024,
            "m" | "M" => n,
            "k" | "K" => n / 1024,
            _ => n / 1024 / 1024,
        })
    };
    let memory = get("Memory");
    let up_to = memory.as_deref().and_then(|m| m.rsplit_once('(')?.1.split(['M', ' ']).next()?.trim().parse().ok());
    KeyFacts {
        exception: root.map(|t| t.class.clone()).or_else(|| hs.map(|h| h.signal.clone()).filter(|s| !s.is_empty())),
        message: root.map(|t| engine::clip(&t.message)).filter(|m| !m.is_empty()),
        description: r.map(|r| r.description.clone()).filter(|s| !s.is_empty()),
        time: r.map(|r| r.time.clone()).filter(|s| !s.is_empty()),
        mc_version: get("Minecraft Version").or(log.mc).or_else(|| inst.map(|i| i.mc_version.clone())),
        java: get("Java Version").or_else(|| hs.and_then(|h| h.java.clone())).or(log.java),
        loader: log
            .loader
            .or_else(|| inst.and_then(|i| i.loader.as_ref()).map(|l| format!("{} {}", l.kind.as_str(), l.version).trim().to_string())),
        max_memory_mb: up_to
            .or_else(|| get("JVM Flags").as_deref().and_then(xmx))
            .or_else(|| hs.and_then(|h| xmx(&h.command)))
            .or(log.max_mb),
        memory,
        gpu,
        cpu: get("Processor Name").or_else(|| hs.and_then(|h| h.cpu.clone())),
        os: get("Operating System").or_else(|| hs.and_then(|h| h.os.clone())),
        exit_code: input.exit_code,
        mod_count: (count > 0).then_some(count as u32),
    }
}

fn total_ram_mb() -> u64 {
    static RAM: LazyLock<u64> = LazyLock::new(|| {
        // Unknown memory means that no size is proposed.
        let Ok(mut s) = sysinfo::System::new() else { return 0 };
        s.refresh_memory();
        s.total_memory() / 1024 / 1024
    });
    *RAM
}

/// Memory limits to propose: `(more, less)`. `None` when there is no sensible value.
fn memory_steps(current: u64, ram: u64) -> (Option<u64>, Option<u64>) {
    let round = |v: u64| (v / 512 * 512).max(1024);
    // The system, the graphics driver and the JVM itself also need room.
    let ceiling = round(ram * 6 / 10);
    let more = round(current * 3 / 2).max(4096).min(ceiling);
    let less = round(current * 6 / 10).min(round(ram / 2));
    ((more > current).then_some(more), (less < current).then_some(less))
}

fn prepare_vars(ctx: &App, input: &mut Input, facts: &KeyFacts, inst: Option<&Instance>) {
    let v = &mut input.vars;
    let Some(i) = inst else { return };
    v.insert("instance".into(), i.id.clone());
    let set = i.overrides.memory.clone().unwrap_or_else(|| ctx.settings.get().game.memory.clone());
    let current = facts.max_memory_mb.or(match set {
        MemoryChoice::Fixed { max_mb, .. } => Some(max_mb as u64),
        MemoryChoice::Auto => None,
    });
    if let Some(cur) = current.filter(|_| total_ram_mb() > 0) {
        let (more, less) = memory_steps(cur, total_ram_mb());
        more.and_then(|m| v.insert("moreMemoryMb".into(), m.to_string()));
        less.and_then(|m| v.insert("lessMemoryMb".into(), m.to_string()));
    }
    // The world that was open, for world fixes.
    if let Some(w) = sessions::last_world(ctx, &i.id) {
        v.insert("world".into(), w);
    }
}

/// `instances.update` replaces all overrides at once, so a fix has to carry the current ones.
fn complete_overrides(f: &mut engine::Fix, inst: Option<&Instance>) {
    let (FixAction::Call { method, params }, Some(i)) = (&mut f.action, inst) else { return };
    if method != "instances.update" {
        return;
    }
    if let Some(patch) = params.get("overrides").cloned()
        && let Ok(mut full) = serde_json::to_value(&i.overrides)
    {
        if let (Some(full), Some(patch)) = (full.as_object_mut(), patch.as_object()) {
            full.extend(patch.clone());
        }
        params["overrides"] = full;
    }
}

/// Without a convincing rule, the stack trace itself is the best lead.
fn ended_well(input: &Input) -> Diagnosis {
    let rule = engine::Rule {
        id: "no-crash".into(),
        confidence: 0.9,
        all: vec![],
        any: vec![],
        none: vec![],
        title: text!("crash.none.title", "The last game ended normally"),
        explanation: text!(
            "crash.none.why",
            "Nothing went wrong when it closed. If something else bothers you, look at the log or at an older run."
        ),
        suspects: vec![],
        fixes: vec![],
        beats: vec![],
    };
    engine::finish_rule(&rule, input, vec![])
}

/// Mods that the report or the main stack trace name.
fn suspects_of(input: &Input) -> Vec<Suspect> {
    let mut suspects: Vec<Suspect> = engine::reported(input);
    if let Some(t) = input.main_trace() {
        for s in engine::from_stack(input, &t.trace) {
            if !suspects.iter().any(|x| x.mod_id == s.mod_id) {
                suspects.push(s);
            }
        }
    }
    suspects.truncate(4);
    suspects
}

fn fallback(input: &Input, out: &mut Vec<Diagnosis>, inst: Option<&Instance>) {
    if out.first().is_some_and(|d| d.confidence >= 0.5) {
        return;
    }
    let suspects = suspects_of(input);
    let known = !suspects.is_empty();
    let rule = engine::Rule {
        id: if known { "mod-in-trace" } else { "unknown" }.into(),
        confidence: if known { 0.55 } else { 0.2 },
        all: vec![],
        any: vec![],
        none: vec![],
        title: if known {
            text!("crash.modInTrace.title", "{mod} probably caused it")
        } else {
            text!("crash.unknown.title", "The cause is not clear")
        },
        explanation: if known {
            text!(
                "crash.modInTrace.why",
                "The code of {mod} was running when the game stopped. That makes it the first suspect, although another mod may have confused it."
            )
        } else {
            text!(
                "crash.unknown.why",
                "This crash does not look like any that the launcher knows. If you use mods, let the launcher look for the guilty one. If not, repair the game files."
            )
        },
        suspects: vec![],
        fixes: {
            let mut f = vec![];
            if known {
                f.push(rules::disable_mod());
            }
            if input.mods.mods.iter().filter(|m| m.enabled).count() > 1 {
                f.push(rules::bisect());
            }
            f
        },
        beats: vec![],
    };
    let mut d = engine::finish_rule(&rule, input, suspects);
    if inst.is_none() {
        d.fixes.retain(|f| !matches!(f.action, FixAction::Call { .. }));
    }
    let at = if known { 0 } else { out.len() };
    out.insert(at, d);
}

fn trim_trace(t: &Trace) -> String {
    let mut out = String::new();
    for (i, e) in t.chain.iter().enumerate() {
        if i > 0 {
            out.push_str("Caused by: ");
        }
        out.push_str(&e.class);
        if !e.message.is_empty() {
            out.push_str(": ");
            out.push_str(&engine::clip(&e.message));
        }
        out.push('\n');
        // The last cause gets the most room: it is where the error really happened.
        let keep = if i + 1 == t.chain.len() { 14 } else { 5 };
        for f in e.frames.iter().take(keep) {
            out.push_str("    ");
            out.push_str(&f.raw);
            out.push('\n');
        }
        if e.frames.len() > keep {
            out.push_str(&format!("    ... {} more\n", e.frames.len() - keep));
        }
    }
    out.trim_end().to_string()
}

fn markdown(a: &CrashAnalysis, input: &Input) -> String {
    let mut s = String::from("# Minecraft crash\n\n");
    for d in a.diagnoses.iter().take(3) {
        s.push_str(&format!("**{}** ({}%, `{}`)\n\n{}\n\n", d.title.en, (d.confidence * 100.0).round(), d.rule_id, d.explanation.en));
        if !d.suspects.is_empty() {
            let names: Vec<String> = d.suspects.iter().map(|m| format!("{} (`{}`)", m.name, m.mod_id)).collect();
            s.push_str(&format!("Suspects: {}\n\n", names.join(", ")));
        }
    }
    s.push_str("| | |\n| --- | --- |\n");
    let f = &a.facts;
    let rows = [
        ("Error", f.exception.clone()),
        ("Description", f.description.clone()),
        ("Minecraft", f.mc_version.clone()),
        ("Loader", f.loader.clone()),
        ("Java", f.java.clone()),
        ("Memory", f.memory.clone().or(f.max_memory_mb.map(|m| format!("{m} MB")))),
        ("Graphics", f.gpu.clone()),
        ("Processor", f.cpu.clone()),
        ("System", f.os.clone()),
        ("Exit code", f.exit_code.map(|c| c.to_string())),
        ("Mods", f.mod_count.map(|c| c.to_string())),
    ];
    for (k, v) in rows {
        if let Some(v) = v {
            s.push_str(&format!("| {k} | {} |\n", v.replace(['\n', '|'], " ")));
        }
    }
    let evidence: Vec<_> = a.diagnoses.iter().take(3).flat_map(|d| &d.evidence).collect();
    if !evidence.is_empty() {
        s.push_str("\n## Evidence\n\n```\n");
        for e in evidence.iter().take(12) {
            s.push_str(&format!("{}:{}: {}\n", e.file, e.line, e.text.replace("```", "'''")));
        }
        s.push_str("```\n");
    }
    if !a.stack_trace.is_empty() {
        s.push_str(&format!("\n## Stack trace\n\n```\n{}\n```\n", a.stack_trace.replace("```", "'''")));
    }
    let mut mods: Vec<String> = input.mods.mods.iter().filter(|m| m.enabled).map(|m| format!("{} {}", m.name, m.version)).collect();
    if mods.is_empty() {
        mods = input.report.iter().flat_map(|r| &r.mods).map(|m| format!("{} {}", m.name, m.version)).collect();
    }
    if !mods.is_empty() {
        s.push_str(&format!(
            "\n<details><summary>{} mods</summary>\n\n{}\n\n</details>\n",
            mods.len(),
            mods.iter().take(400).map(|m| format!("- {m}")).collect::<Vec<_>>().join("\n")
        ));
    }
    redact(&s)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod server_tests;
