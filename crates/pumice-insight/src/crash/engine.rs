//! The rule engine. Rules are data: the built-in ones live in `rules.rs`, plugins add theirs as
//! JSON with [`add_rules`].

use crate::crash::hserr::HsErr;
use crate::crash::report::CrashReport;
use crate::logs::{self, Trace, TraceBuilder};
use crate::mods::{ModIndex, is_common_package};
use pumice_base::events::LogLevel;
use pumice_base::prelude::*;
use regex::{Regex, RegexSet};
use serde_json::Map;
use std::collections::{BTreeMap, HashMap};
use std::sync::{LazyLock, OnceLock};

/// One test. Named groups of its patterns become `{placeholders}` in the texts and fixes.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Cond {
    /// An exception anywhere in the cause chain. `class` is matched against the full class name.
    Exception {
        class: String,
        #[serde(default)]
        message: Option<String>,
    },
    /// A frame of a stack trace.
    Frame {
        pattern: String,
    },
    /// Any line of any file.
    Line {
        pattern: String,
    },
    /// The code the process ended with.
    ExitCode {
        codes: Vec<i32>,
    },
    /// One of these mod ids is installed and enabled.
    Mod {
        ids: Vec<String>,
    },
    /// Two different files are enabled, one from each list. Gives `{a}` and `{b}`.
    Together {
        a: Vec<String>,
        b: Vec<String>,
    },
    Loader {
        kinds: Vec<String>,
    },
    Java {
        #[serde(default)]
        min: Option<u32>,
        #[serde(default)]
        max: Option<u32>,
    },
    /// The user stopped the game.
    Killed,
    /// There is neither a crash report nor a stack trace nor a JVM error file.
    NoTrace,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum FixAction {
    /// Call an API method.
    Call {
        method: String,
        params: Value,
    },
    Link {
        url: String,
    },
    /// Only the player can do it; `detail` explains how.
    Manual,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FixTemplate {
    pub id: String,
    pub label: Text,
    pub detail: Text,
    /// Strings may hold `{name}`; a string that is exactly `{#name}` becomes a number. A fix that
    /// needs a value nobody captured is left out.
    pub action: FixAction,
    #[serde(default)]
    pub safe: bool,
    #[serde(default)]
    pub auto: bool,
    /// Offer the fix once per suspect, with `{mod}`, `{modId}` and `{path}`.
    #[serde(default)]
    pub per_suspect: bool,
}

/// Where the guilty mod can be read from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "from", rename_all = "camelCase")]
pub enum SuspectFrom {
    /// A capture that holds a mod id, name, jar, mixin config or class.
    Var { name: String },
    /// The first mod frames of the stack trace.
    Stack,
    /// The "Suspected Mods" list of the report.
    Reported,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    /// 0 to 1: how sure the diagnosis is when the rule matches on the main error.
    pub confidence: f32,
    #[serde(default)]
    pub all: Vec<Cond>,
    #[serde(default)]
    pub any: Vec<Cond>,
    #[serde(default)]
    pub none: Vec<Cond>,
    pub title: Text,
    pub explanation: Text,
    #[serde(default)]
    pub suspects: Vec<SuspectFrom>,
    #[serde(default)]
    pub fixes: Vec<FixTemplate>,
    /// Less specific rules that this one makes redundant.
    #[serde(default)]
    pub beats: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Evidence {
    pub file: String,
    pub line: u32,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Suspect {
    pub mod_id: String,
    pub name: String,
    /// Path inside the game folder, when the file is installed.
    pub file: Option<String>,
    pub why: Text,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Fix {
    pub id: String,
    pub label: Text,
    pub detail: Text,
    pub action: FixAction,
    /// Reversible, and does not touch worlds or settings the player made.
    pub safe: bool,
    /// Can be applied with one click, without any choice.
    pub auto: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Diagnosis {
    pub rule_id: String,
    pub confidence: f32,
    pub title: Text,
    /// Plain language, no jargon.
    pub explanation: Text,
    pub evidence: Vec<Evidence>,
    pub suspects: Vec<Suspect>,
    pub fixes: Vec<Fix>,
}

pub type Vars = BTreeMap<String, String>;

#[derive(Debug, Clone)]
pub(crate) struct LineHit {
    evidence: Evidence,
    vars: Vars,
}

/// A stack trace and how much it is worth: 1 for the crash itself, less for errors that were
/// only logged on the way.
#[derive(Debug, Clone)]
pub struct WeightedTrace {
    pub trace: Trace,
    pub file: String,
    pub weight: f32,
}

/// Everything known about one crash.
#[derive(Default)]
pub struct Input {
    pub report: Option<CrashReport>,
    pub hs: Option<HsErr>,
    pub traces: Vec<WeightedTrace>,
    pub mods: ModIndex,
    pub exit_code: Option<i32>,
    pub killed: bool,
    pub java: Option<u32>,
    pub loader: Option<String>,
    /// Values that fixes may use, such as `instance` and `moreMemoryMb`.
    pub vars: Vars,
    pub(crate) hits: HashMap<usize, Vec<LineHit>>,
}

impl Input {
    /// Best trace first.
    pub fn main_trace(&self) -> Option<&WeightedTrace> {
        self.traces.iter().rev().max_by(|a, b| a.weight.total_cmp(&b.weight))
    }
}

/// Rules with their patterns compiled.
pub struct RuleSet {
    pub rules: Vec<Rule>,
    set: RegexSet,
    lines: Vec<String>,
    compiled: Vec<OnceLock<Regex>>,
    line_index: HashMap<String, usize>,
    others: HashMap<String, Regex>,
}

fn compile(p: &str) -> Result<Regex> {
    Regex::new(p).map_err(|e| Error::invalid(format!("Bad pattern in a crash rule: {e}")))
}

impl RuleSet {
    pub fn new(rules: Vec<Rule>) -> Result<Self> {
        let mut lines: Vec<String> = vec![];
        let mut line_index = HashMap::new();
        let mut others = HashMap::new();
        for r in &rules {
            for c in r.all.iter().chain(&r.any).chain(&r.none) {
                match c {
                    Cond::Line { pattern } if !line_index.contains_key(pattern) => {
                        line_index.insert(pattern.clone(), lines.len());
                        lines.push(pattern.clone());
                    }
                    Cond::Exception { class, message } => {
                        for p in [Some(class), message.as_ref()].into_iter().flatten() {
                            others.insert(p.clone(), compile(p)?);
                        }
                    }
                    Cond::Frame { pattern } => {
                        others.insert(pattern.clone(), compile(pattern)?);
                    }
                    _ => {}
                }
            }
        }
        let set = RegexSet::new(&lines).map_err(|e| Error::invalid(format!("Bad pattern in a crash rule: {e}")))?;
        let compiled = lines.iter().map(|_| OnceLock::new()).collect();
        Ok(Self { rules, set, lines, compiled, line_index, others })
    }

    /// Test one line. The set answers "no pattern" in a single pass, which is what keeps large
    /// logs fast.
    fn scan_line(&self, input: &mut Input, file: &str, no: u32, text: &str) {
        for i in self.set.matches(text).iter() {
            let hits = input.hits.entry(i).or_default();
            // The first match is usually the cause and the rest are repetitions.
            if hits.len() >= 4 {
                continue;
            }
            let re = self.compiled[i].get_or_init(|| Regex::new(&self.lines[i]).expect("compiled once in the set"));
            let mut vars = Vars::new();
            if let Some(c) = re.captures(text) {
                for n in re.capture_names().flatten() {
                    if let Some(m) = c.name(n) {
                        vars.insert(n.to_string(), m.as_str().trim().to_string());
                    }
                }
            }
            hits.push(LineHit { evidence: Evidence { file: file.into(), line: no, text: clip(text) }, vars });
        }
    }

    pub fn run(&self, input: &Input) -> Vec<Diagnosis> {
        let mut out: Vec<(Diagnosis, &Rule)> = Vec::new();
        for r in &self.rules {
            let mut vars = input.vars.clone();
            let mut evidence = Vec::new();
            let mut weight = 1f32;
            let mut ok = true;
            for c in &r.all {
                match self.test(c, input) {
                    Some(h) => {
                        weight = weight.min(h.weight);
                        evidence.extend(h.evidence);
                        merge(&mut vars, h.vars);
                    }
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok || r.none.iter().any(|c| self.test(c, input).is_some()) {
                continue;
            }
            if !r.any.is_empty() {
                let hits: Vec<Hit> = r.any.iter().filter_map(|c| self.test(c, input)).collect();
                let Some(best) = hits.iter().map(|h| h.weight).max_by(f32::total_cmp) else { continue };
                weight = weight.min(best);
                for h in hits {
                    evidence.extend(h.evidence);
                    merge(&mut vars, h.vars);
                }
            }
            derive(&mut vars);
            let mut suspects = find_suspects(r, input, &vars);
            // The message had a readable name and nothing else knows the mod.
            if let (Some(name), Some(id)) = (vars.get("mod"), vars.get("modId"))
                && let Some(s) = suspects.iter_mut().find(|s| &s.mod_id == id && s.name == s.mod_id)
            {
                s.name = name.clone();
            }
            if let Some(s) = suspects.first() {
                vars.insert("mod".into(), s.name.clone());
            } else if let Some(m) = vars.get("mod").cloned()
                && let Some(known) = input.mods.resolve(&m)
            {
                vars.insert("mod".into(), known.name.clone());
            }
            dedup(&mut evidence);
            evidence.truncate(6);
            out.push((
                Diagnosis {
                    rule_id: r.id.clone(),
                    confidence: (r.confidence * weight * 100.0).round() / 100.0,
                    title: fill(&r.title, &vars),
                    explanation: fill(&r.explanation, &vars),
                    fixes: r.fixes.iter().flat_map(|f| build_fix(f, &vars, &suspects)).collect(),
                    evidence,
                    suspects,
                },
                r,
            ));
        }
        let beaten: Vec<String> = out.iter().filter(|(d, _)| d.confidence >= 0.5).flat_map(|(_, r)| r.beats.iter().cloned()).collect();
        let mut out: Vec<Diagnosis> = out.into_iter().map(|(d, _)| d).filter(|d| !beaten.contains(&d.rule_id)).collect();
        out.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
        out
    }

    fn test(&self, c: &Cond, input: &Input) -> Option<Hit> {
        let yes = || Some(Hit { weight: 1.0, evidence: vec![], vars: Vars::new() });
        match c {
            Cond::Line { pattern } => {
                let hits = input.hits.get(self.line_index.get(pattern)?)?;
                let mut vars = Vars::new();
                hits.iter().for_each(|h| merge(&mut vars, h.vars.clone()));
                Some(Hit { weight: 1.0, evidence: hits.iter().map(|h| h.evidence.clone()).collect(), vars })
            }
            Cond::Exception { class, message } => {
                let class = self.others.get(class)?;
                let message = message.as_ref().and_then(|m| self.others.get(m));
                let mut best: Option<Hit> = None;
                for t in &input.traces {
                    if best.as_ref().is_some_and(|b| b.weight >= t.weight) {
                        continue;
                    }
                    for e in t.trace.chain.iter().rev() {
                        let Some(c1) = class.captures(&e.class) else { continue };
                        let mut vars = named(class, &c1);
                        if let Some(m) = message {
                            let Some(c2) = m.captures(&e.message) else { continue };
                            merge(&mut vars, named(m, &c2));
                        }
                        let text = if e.message.is_empty() { e.class.clone() } else { format!("{}: {}", e.class, e.message) };
                        let evidence = vec![Evidence { file: t.file.clone(), line: e.line, text: clip(&text) }];
                        best = Some(Hit { weight: t.weight, evidence, vars });
                        break;
                    }
                }
                best
            }
            Cond::Frame { pattern } => {
                let re = self.others.get(pattern)?;
                let mut best: Option<Hit> = None;
                for t in &input.traces {
                    if best.as_ref().is_some_and(|b| b.weight >= t.weight) {
                        continue;
                    }
                    if let Some((line, f, c)) = t
                        .trace
                        .chain
                        .iter()
                        .flat_map(|e| e.frames.iter().map(move |f| (e.line, f)))
                        .find_map(|(l, f)| re.captures(&f.raw).map(|c| (l, f, c)))
                    {
                        let evidence = vec![Evidence { file: t.file.clone(), line, text: clip(&f.raw) }];
                        best = Some(Hit { weight: t.weight, evidence, vars: named(re, &c) });
                    }
                }
                best
            }
            Cond::ExitCode { codes } => {
                let code = input.exit_code.filter(|c| codes.contains(c))?;
                Some(Hit { weight: 1.0, evidence: vec![], vars: Vars::from([("exitCode".into(), code.to_string())]) })
            }
            Cond::Mod { ids } => {
                let m = input.mods.mods.iter().find(|m| m.enabled && m.ids.iter().any(|i| ids.contains(i)));
                let listed = || input.report.as_ref()?.mods.iter().find(|m| ids.contains(&m.id));
                (m.is_some() || listed().is_some()).then(yes)?
            }
            Cond::Together { a, b } => {
                let of = |ids: &[String], not: Option<&str>| {
                    input.mods.mods.iter().find(|m| m.enabled && Some(m.path.as_str()) != not && m.ids.iter().any(|i| ids.contains(i)))
                };
                // One jar may answer to both names, so the other one has to be a different file.
                let (x, y) = of(a, None)
                    .and_then(|x| Some((x, of(b, Some(&x.path))?)))
                    .or_else(|| of(b, None).and_then(|y| Some((of(a, Some(&y.path))?, y))))?;
                let vars = Vars::from([("a".into(), x.name.clone()), ("b".into(), y.name.clone())]);
                let evidence = [x, y].map(|m| Evidence { file: m.path.clone(), line: 0, text: format!("{} {}", m.name, m.version) });
                Some(Hit { weight: 1.0, evidence: evidence.into(), vars })
            }
            Cond::Loader { kinds } => input.loader.as_ref().filter(|l| kinds.contains(l)).and_then(|_| yes()),
            Cond::Java { min, max } => {
                let j = input.java?;
                (min.is_none_or(|m| j >= m) && max.is_none_or(|m| j <= m)).then(yes)?
            }
            Cond::Killed => input.killed.then(yes)?,
            Cond::NoTrace => (input.report.is_none() && input.hs.is_none() && input.traces.is_empty()).then(yes)?,
        }
    }
}

struct Hit {
    weight: f32,
    evidence: Vec<Evidence>,
    vars: Vars,
}

fn named(re: &Regex, c: &regex::Captures) -> Vars {
    re.capture_names().flatten().filter_map(|n| Some((n.to_string(), c.name(n)?.as_str().trim().to_string()))).collect()
}

/// The first value wins: conditions are written from the most to the least telling.
fn merge(into: &mut Vars, from: Vars) {
    for (k, v) in from {
        into.entry(k).or_insert(v);
    }
}

fn dedup(ev: &mut Vec<Evidence>) {
    let mut seen = std::collections::HashSet::new();
    ev.retain(|e| seen.insert(e.text.clone()));
}

pub fn clip(s: &str) -> String {
    let first = s.trim().lines().take(6).collect::<Vec<_>>().join("\n");
    if first.chars().count() > 400 { first.chars().take(400).chain(['…']).collect() } else { first }
}

/// Values computed from captures.
fn derive(vars: &mut Vars) {
    // Class file version 52 is Java 8, and both have moved together ever since.
    for (from, to) in [("classFile", "java"), ("classFileMax", "javaHave")] {
        if let Some(n) = vars.get(from).and_then(|v| v.split('.').next()?.parse::<u32>().ok()).filter(|n| *n > 44) {
            vars.insert(to.into(), (n - 44).to_string());
        }
    }
    if let Some(id) = vars.get("needs").map(|s| s.to_ascii_lowercase()) {
        // Ids that differ from the name of the project that provides them.
        let project = match id.as_str() {
            "fabric" => "fabric-api",
            "quilted_fabric_api" | "quilt_base" => "qsl",
            "cloth-config2" | "cloth_config" => "cloth-config",
            "architectury" => "architectury-api",
            "yet_another_config_lib_v3" | "yet-another-config-lib" => "yacl",
            "kotlinforforge" | "thedarkcolour.kotlinforforge" => "kotlin-for-forge",
            "geckolib3" => "geckolib",
            "player-animator" | "playeranimator" => "playeranimator",
            "forgeconfigapiport" => "forge-config-api-port",
            other => other,
        };
        vars.insert("needsProject".into(), project.to_string());
    }
}

/// Replace `{name}` in a text and keep the value as an argument for translations.
pub fn fill(t: &Text, vars: &Vars) -> Text {
    let mut out = t.clone();
    for (k, v) in vars {
        let hole = format!("{{{k}}}");
        if out.en.contains(&hole) {
            out.en = out.en.replace(&hole, v);
            out.args.insert(k.clone(), Value::String(v.clone()));
        }
    }
    if out.en.contains('{') {
        static HOLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{([a-zA-Z]+)\}").expect("built-in pattern"));
        for c in HOLE.captures_iter(&out.en.clone()) {
            // Nothing was captured: a neutral word reads better than a hole.
            let word = match &c[1] {
                "mod" | "modId" => "A mod",
                "needs" | "other" | "a" | "b" => "another mod",
                "range" => "another version",
                "lib" => "a system file",
                "file" => "one of the files",
                "entity" | "block" => "something",
                "seconds" => "many",
                "java" => "another version",
                _ => "unknown",
            };
            out.args.insert(c[1].to_string(), Value::String(word.into()));
            out.en = out.en.replace(&c[0], word);
        }
    }
    out
}

fn fill_value(v: &Value, vars: &Vars) -> Option<Value> {
    Some(match v {
        Value::String(s) => {
            if let Some(k) = s.strip_prefix("{#").and_then(|s| s.strip_suffix('}')) {
                return vars.get(k)?.parse::<i64>().ok().map(Value::from);
            }
            let mut out = s.clone();
            for (k, v) in vars {
                out = out.replace(&format!("{{{k}}}"), v);
            }
            if s.contains('{') && s.contains('}') && out.contains('{') {
                return None;
            }
            Value::String(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| fill_value(x, vars)).collect::<Option<_>>()?),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| Some((k.clone(), fill_value(x, vars)?))).collect::<Option<Map<_, _>>>()?),
        other => other.clone(),
    })
}

fn build_fix(f: &FixTemplate, vars: &Vars, suspects: &[Suspect]) -> Vec<Fix> {
    let one = |vars: &Vars, id: String| {
        let action = match &f.action {
            FixAction::Call { method, params } => FixAction::Call { method: method.clone(), params: fill_value(params, vars)? },
            FixAction::Link { url } => FixAction::Link { url: fill_value(&Value::String(url.clone()), vars)?.as_str()?.to_string() },
            FixAction::Manual => FixAction::Manual,
        };
        Some(Fix { id, label: fill(&f.label, vars), detail: fill(&f.detail, vars), action, safe: f.safe, auto: f.auto })
    };
    if !f.per_suspect {
        return one(vars, f.id.clone()).into_iter().collect();
    }
    suspects
        .iter()
        .filter_map(|s| {
            let mut v = vars.clone();
            v.insert("mod".into(), s.name.clone());
            v.insert("modId".into(), s.mod_id.clone());
            v.remove("path");
            if let Some(p) = &s.file {
                v.insert("path".into(), p.clone());
            }
            one(&v, format!("{}:{}", f.id, s.mod_id))
        })
        .collect()
}

/// A diagnosis for a rule that did not go through matching.
pub fn finish_rule(r: &Rule, input: &Input, suspects: Vec<Suspect>) -> Diagnosis {
    let mut vars = input.vars.clone();
    if let Some(s) = suspects.first() {
        vars.insert("mod".into(), s.name.clone());
    }
    Diagnosis {
        rule_id: r.id.clone(),
        confidence: r.confidence,
        title: fill(&r.title, &vars),
        explanation: fill(&r.explanation, &vars),
        evidence: vec![],
        fixes: r.fixes.iter().flat_map(|f| build_fix(f, &vars, &suspects)).collect(),
        suspects,
    }
}

fn find_suspects(r: &Rule, input: &Input, vars: &Vars) -> Vec<Suspect> {
    let mut out: Vec<Suspect> = Vec::new();
    let mut add = |s: Suspect| {
        if out.len() < 5 && !out.iter().any(|o| o.mod_id == s.mod_id) {
            out.push(s);
        }
    };
    for from in &r.suspects {
        match from {
            SuspectFrom::Var { name } => {
                if let Some(s) = vars.get(name).and_then(|v| suspect_from_token(input, v)) {
                    add(s);
                }
            }
            SuspectFrom::Reported => reported(input).into_iter().for_each(&mut add),
            SuspectFrom::Stack => {
                if let Some(t) = input.main_trace() {
                    from_stack(input, &t.trace).into_iter().take(3).for_each(&mut add);
                }
            }
        }
    }
    out
}

fn suspect_from_token(input: &Input, token: &str) -> Option<Suspect> {
    let token = token.trim().trim_matches(['\'', '"', '.']);
    if token.is_empty() || crate::crash::report::is_platform(token) {
        return None;
    }
    if let Some(m) = input.mods.resolve(token).or_else(|| input.mods.owner_of_class(token)) {
        return Some(Suspect {
            mod_id: if m.id.is_empty() { m.file().to_string() } else { m.id.clone() },
            name: m.name.clone(),
            file: Some(m.path.clone()),
            why: text!("crash.why.named", "The error message names it"),
        });
    }
    if let Some(m) = input.report.as_ref().and_then(|r| {
        r.mods.iter().find(|m| m.id.eq_ignore_ascii_case(token) || m.file.as_deref() == Some(token) || m.name.eq_ignore_ascii_case(token))
    }) {
        return Some(Suspect {
            mod_id: m.id.clone(),
            name: m.name.clone(),
            file: None,
            why: text!("crash.why.named", "The error message names it"),
        });
    }
    // A class nobody owns says nothing, but an id or a mixin config still names the mod.
    let id = crate::mods::mixin_owner(token).unwrap_or_else(|| token.to_string());
    let plain = id.len() < 64 && !id.contains(['/', ' ', '\\']) && (id.matches('.').count() < 2 || id.ends_with(".jar"));
    plain.then(|| Suspect { mod_id: id.clone(), name: id, file: None, why: text!("crash.why.named", "The error message names it") })
}

pub fn reported(input: &Input) -> Vec<Suspect> {
    let Some(r) = &input.report else { return vec![] };
    r.suspected
        .iter()
        .map(|(name, id)| {
            let m = input.mods.resolve(id);
            Suspect {
                mod_id: id.clone(),
                name: if name.is_empty() { m.map_or(id.clone(), |m| m.name.clone()) } else { name.clone() },
                file: m.map(|m| m.path.clone()),
                why: text!("crash.why.reported", "The crash report lists it as a suspect"),
            }
        })
        .collect()
}

/// Mods found in the frames, the closest to the error first.
pub fn from_stack(input: &Input, trace: &Trace) -> Vec<Suspect> {
    // Mixin names injected methods `handler$abc123$modid$name`.
    static INJECTED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:handler|redirect|modify|localvar|constant|args|wrapOperation|wrapWithCondition|modifyExpressionValue|modifyReturnValue|modifyReceiver|wrapMethod)\$[a-z0-9]{6}\$([a-z][a-z0-9_-]*)\$")
            .expect("built-in pattern")
    });
    let mut out: Vec<Suspect> = Vec::new();
    let mut add = |mod_id: String, name: String, file: Option<String>, frame: &str| {
        if !crate::crash::report::is_platform(&mod_id) && !out.iter().any(|s| s.mod_id == mod_id) {
            let why = text!("crash.why.frame", "Its code was running when the game stopped: {frame}", frame = frame);
            out.push(Suspect { mod_id, name, file, why });
        }
    };
    for f in trace.frames() {
        let frame = format!("{}.{}", f.class, f.method);
        let mut found = INJECTED.captures(&f.method).and_then(|c| input.mods.resolve(&c[1]));
        if found.is_none() && !is_common_package(&f.class) {
            found = f.jar.as_ref().and_then(|j| input.mods.resolve(j)).or_else(|| input.mods.owner_of_class(&f.class));
        }
        if let Some(m) = found {
            add(if m.id.is_empty() { m.file().into() } else { m.id.clone() }, m.name.clone(), Some(m.path.clone()), &frame);
            continue;
        }
        if let Some(c) = INJECTED.captures(&f.method) {
            add(c[1].to_string(), c[1].to_string(), None, &frame);
        } else if !is_common_package(&f.class)
            && let Some(jar) = &f.jar
        {
            let listed = input.report.as_ref().and_then(|r| r.mods.iter().find(|m| m.file.as_ref() == Some(jar)));
            match listed {
                Some(m) => add(m.id.clone(), m.name.clone(), None, &frame),
                None => add(jar.clone(), jar.trim_end_matches(".jar").into(), None, &frame),
            }
        }
    }
    out
}

/// Feeds files line by line into an [`Input`].
pub struct Scanner<'a> {
    pub rules: &'a RuleSet,
    pub input: &'a mut Input,
}

/// Logged errors kept from one file. The last ones matter most.
const KEEP_TRACES: usize = 24;

impl Scanner<'_> {
    /// `log` files also give stack traces; crash reports are parsed separately. `each` sees every
    /// line, so callers can collect facts in the same pass.
    pub fn feed(&mut self, file: &str, reader: impl std::io::Read, log: bool, mut each: impl FnMut(&str)) -> Result<()> {
        let mut builder = TraceBuilder::default();
        let mut found: Vec<Trace> = Vec::new();
        let mut keep = |t: Trace| {
            if found.len() == KEEP_TRACES {
                // Fatal errors are never pushed out by later noise.
                let i = found.iter().position(|t| t.level != Some(LogLevel::Fatal)).unwrap_or(0);
                found.remove(i);
            }
            found.push(t);
        };
        let (rules, input) = (self.rules, &mut *self.input);
        logs::for_each_line(reader, |no, raw| {
            rules.scan_line(input, file, no, raw);
            if log && let Some(t) = builder.push(no, raw) {
                keep(t);
            }
            each(raw);
            true
        })?;
        if let Some(t) = builder.finish() {
            keep(t);
        }
        let last = found.len().saturating_sub(1);
        for (i, trace) in found.into_iter().enumerate() {
            let head = trace.context.as_str();
            let loud = head.contains("Unreported exception")
                || head.contains("Reported exception")
                || head.contains("Failed to start")
                || head.contains("crash");
            let weight: f32 = match trace.level {
                Some(LogLevel::Fatal) => 0.95,
                // No log prefix before it: the JVM printed it while dying.
                None => 0.9,
                Some(LogLevel::Error) if loud || i == last => 0.9,
                Some(LogLevel::Error) => 0.6,
                _ => 0.4,
            };
            self.input.traces.push(WeightedTrace { trace, file: file.into(), weight });
        }
        Ok(())
    }
}

#[derive(Default)]
struct Extra {
    rules: parking_lot::Mutex<BTreeMap<String, Vec<Rule>>>,
    built: parking_lot::Mutex<Option<Arc<RuleSet>>>,
}

/// Rules contributed by a plugin, as JSON. Replaces what the same owner added before; an empty
/// list removes them. A rule with a bad pattern rejects the whole list.
pub fn add_rules(ctx: &App, owner: &str, rules: &Value) -> Result<usize> {
    let rules: Vec<Rule> = serde_json::from_value(rules.clone()).map_err(|e| Error::invalid(format!("Invalid crash rules: {e}")))?;
    if let Some(r) = rules.iter().find(|r| r.all.is_empty() && r.any.is_empty()) {
        return Err(Error::invalid(format!("The crash rule {} would match everything", r.id)));
    }
    RuleSet::new(rules.clone())?;
    let extra = ctx.ext::<Extra>();
    let n = rules.len();
    extra.rules.lock().insert(owner.to_string(), rules);
    *extra.built.lock() = None;
    Ok(n)
}

/// Built-in rules plus those of plugins, compiled on first use.
pub fn rule_set(ctx: &App) -> Result<Arc<RuleSet>> {
    let extra = ctx.ext::<Extra>();
    let mut built = extra.built.lock();
    if let Some(s) = &*built {
        return Ok(s.clone());
    }
    let mut rules = super::rules::builtin();
    for (owner, more) in extra.rules.lock().iter() {
        rules.extend(more.iter().cloned().map(|mut r| {
            r.id = format!("{owner}:{}", r.id);
            r
        }));
    }
    let s = Arc::new(RuleSet::new(rules)?);
    *built = Some(s.clone());
    Ok(s)
}
