//! Parser for `crash-reports/crash-*.txt`.

use crate::logs::{Frame, Throwable, Trace, TraceBuilder};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListedMod {
    pub id: String,
    pub name: String,
    pub version: String,
    pub file: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Section {
    pub title: String,
    pub line: u32,
    pub details: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct CrashReport {
    pub time: String,
    pub description: String,
    pub trace: Trace,
    /// `(name, id)` as written by the loader or a crash helper mod.
    pub suspected: Vec<(String, String)>,
    pub sections: Vec<Section>,
    pub mods: Vec<ListedMod>,
}

pub const HEADER: &str = "---- Minecraft Crash Report ----";

impl CrashReport {
    pub fn looks_like(text: &str) -> bool {
        text.contains(HEADER) || (text.contains("-- System Details --") && text.contains("Description: "))
    }

    pub fn parse(text: &str) -> Self {
        let mut r = Self::default();
        let mut builder = TraceBuilder::default();
        let mut in_head = true;
        let mut list = List::None;
        let mut suspects = false;
        for (i, raw) in text.lines().enumerate() {
            let no = i as u32 + 1;
            let line = raw.trim_end();
            let t = line.trim_start();
            if let Some(title) = t.strip_prefix("-- ").and_then(|s| s.strip_suffix(" --")) {
                in_head = false;
                suspects = false;
                list = List::None;
                r.sections.push(Section { title: title.into(), line: no, details: vec![] });
                continue;
            }
            if let Some(v) = t.strip_prefix("Suspected Mods:").or_else(|| t.strip_prefix("Suspected Mod:")) {
                suspects = v.trim().is_empty();
                r.add_suspects(v);
                continue;
            }
            if suspects {
                // The nested form lists one mod per line and then details about it.
                if raw.starts_with(['\t', ' ']) && !t.is_empty() {
                    if !t.starts_with("at ") && !t.contains("URL") {
                        r.add_suspects(t.split(", Version:").next().unwrap_or(t));
                    }
                    continue;
                }
                suspects = false;
            }
            if in_head {
                if let Some(v) = t.strip_prefix("Time: ") {
                    r.time = v.into();
                } else if let Some(v) = t.strip_prefix("Description: ") {
                    r.description = v.into();
                } else if !r.description.is_empty()
                    && r.trace.chain.is_empty()
                    && let Some(done) = builder.push(no, line)
                {
                    r.trace = done;
                }
                continue;
            }
            let indent = raw.len() - raw.trim_start_matches(['\t', ' ']).len();
            match list {
                List::Table if t.contains('|') => {
                    let c: Vec<&str> = t.split('|').map(str::trim).collect();
                    // Two layouts exist: `file|name|id|version|...` and the older `state|id|version|file|...`.
                    if c.len() >= 4 && c[0].ends_with(".jar") {
                        r.mods.push(ListedMod { id: c[2].into(), name: c[1].into(), version: c[3].into(), file: Some(c[0].into()) });
                    } else if c.len() >= 6 && c.iter().any(|x| x.ends_with(".jar")) {
                        let file = c.iter().find(|x| x.ends_with(".jar")).map(|s| s.to_string());
                        r.mods.push(ListedMod { id: c[2].into(), name: c[2].into(), version: c[3].into(), file });
                    }
                    continue;
                }
                List::Fabric(base) if indent > base => {
                    if let Some((id, rest)) = t.split_once(": ") {
                        let (name, version) = rest.rsplit_once(' ').unwrap_or((rest, ""));
                        r.mods.push(ListedMod { id: id.into(), name: name.into(), version: version.into(), file: None });
                    }
                    continue;
                }
                List::Table if t.is_empty() => continue,
                _ => {}
            }
            let Some((k, v)) = t.split_once(':') else { continue };
            list = match k {
                "Mod List" | "Mods" => List::Table,
                "Fabric Mods" | "Quilt Mods" => List::Fabric(indent),
                _ => List::None,
            };
            if t.starts_with("at ") || k == "Stacktrace" || k == "Details" {
                continue;
            }
            if let Some(s) = r.sections.last_mut()
                && s.details.len() < 400
            {
                s.details.push((k.trim().into(), v.trim().into()));
            }
        }
        if r.trace.chain.is_empty() {
            r.trace = builder.finish().unwrap_or_default();
        }
        if r.trace.chain.is_empty() {
            // A report may hold an exception that has no frames at all.
            let head = text.lines().enumerate().skip_while(|(_, l)| !l.starts_with("Description: ")).skip(1).take(4);
            for (i, l) in head {
                if let Some((class, message)) = Throwable::head(l) {
                    r.trace.chain.push(Throwable { class, message, frames: vec![], line: i as u32 + 1 });
                    break;
                }
            }
        }
        r
    }

    fn add_suspects(&mut self, text: &str) {
        let mut rest = text;
        while let Some(open) = rest.find('(') {
            let Some(close) = rest[open..].find(')') else { break };
            let name = rest[..open].trim_matches([',', ' ', '-', '\t']).to_string();
            let id = rest[open + 1..open + close].trim().to_string();
            rest = &rest[open + close + 1..];
            let good = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'));
            if good && !is_platform(&id) && !self.suspected.iter().any(|s| s.1 == id) {
                self.suspected.push((name, id));
            }
        }
    }

    pub fn detail(&self, key: &str) -> Option<&str> {
        self.sections.iter().flat_map(|s| &s.details).find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn section(&self, title: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.title.eq_ignore_ascii_case(title))
    }

    /// Frames of the main trace, root cause first.
    pub fn frames(&self) -> impl Iterator<Item = &Frame> {
        self.trace.frames()
    }
}

enum List {
    None,
    Table,
    Fabric(usize),
}

/// Ids that are the game, the runtime or the loader rather than a mod.
pub fn is_platform(id: &str) -> bool {
    matches!(
        id,
        "minecraft"
            | "java"
            | "fabricloader"
            | "fabric-loader"
            | "quilt_loader"
            | "forge"
            | "neoforge"
            | "fml"
            | "mcp"
            | "mixinextras"
            | "javafml"
            | "lowcodefml"
    )
}
