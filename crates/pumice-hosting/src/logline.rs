//! Understand what a server prints.

use pumice_base::events::LogLevel;

/// Mods can print whole files; the console does not need them.
const MAX_LINE: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub level: LogLevel,
    /// Thread, or logger when that is more telling.
    pub src: Option<String>,
    pub msg: String,
    /// False for stack traces and other lines without a header.
    pub header: bool,
}

/// What a line means.
#[derive(Debug, Clone, PartialEq)]
pub enum Signal {
    /// `Done (3.2s)! For help, type "help"`
    Ready {
        seconds: f32,
    },
    Uuid {
        name: String,
        uuid: String,
    },
    Joined(String),
    Left(String),
    /// Everything was written after `save-all`.
    Saved,
    Tps(f32),
    Mspt(f32),
    Stopping,
}

pub fn level(s: &str) -> Option<LogLevel> {
    Some(match s {
        "TRACE" | "FINEST" | "FINER" => LogLevel::Trace,
        "DEBUG" | "FINE" => LogLevel::Debug,
        "INFO" | "CONFIG" => LogLevel::Info,
        "WARN" | "WARNING" => LogLevel::Warn,
        "ERROR" | "SEVERE" => LogLevel::Error,
        "FATAL" => LogLevel::Fatal,
        _ => return None,
    })
}

/// Remove terminal colours and other control sequences.
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for c in it.by_ref() {
                    if ('@'..='~').contains(&c) {
                        break;
                    }
                }
            }
        } else if c == '§' {
            it.next();
        } else if !c.is_control() || c == '\t' {
            out.push(c);
        }
    }
    out
}

/// Split off the headers of the known formats:
///
/// * vanilla: `[12:00:01] [Server thread/INFO]: text`
/// * Paper: `[12:00:01 INFO]: text`, plugins add `[Plugin]`
/// * Forge: `[27Dec2026 12:00:01.123] [Server thread/INFO] [net.minecraft.Foo/]: text`
/// * 1.6 and older: `2013-01-01 12:00:01 [INFO] text`
pub fn parse(line: &str, previous: LogLevel) -> Parsed {
    let line = clip(line.trim_end());
    if let Some(p) = bracketed(line).or_else(|| dated(line)) {
        return p;
    }
    let continues = line.starts_with(['\t', ' ']) || line.starts_with("Caused by:") || line.starts_with("java.");
    let level = if line.starts_with("Error:") || line.starts_with("Error occurred") || line.starts_with("Exception in") {
        LogLevel::Error
    } else if line.starts_with("WARNING:") {
        LogLevel::Warn
    } else if continues {
        previous
    } else {
        LogLevel::Info
    };
    Parsed { level, src: None, msg: line.to_string(), header: false }
}

fn clip(s: &str) -> &str {
    if s.len() <= MAX_LINE { s } else { &s[..(0..=MAX_LINE).rev().find(|i| s.is_char_boundary(*i)).unwrap_or(0)] }
}

fn bracketed(line: &str) -> Option<Parsed> {
    let mut rest = line;
    let mut found: Option<(LogLevel, Option<String>)> = None;
    let mut logger = None;
    let mut first = true;
    while let Some(r) = rest.strip_prefix('[') {
        let (inside, after) = r.split_once(']')?;
        if first {
            // The first group always holds the time.
            if !inside.contains(':') || !inside.starts_with(|c: char| c.is_ascii_digit()) {
                return None;
            }
            first = false;
            if let Some((_, l)) = inside.rsplit_once(' ')
                && let Some(l) = level(l)
            {
                found = Some((l, None));
            }
        } else if found.is_none() {
            let (thread, l) = inside.rsplit_once('/')?;
            found = Some((level(l)?, Some(thread.to_string())));
        } else {
            logger = Some(inside.trim_end_matches('/').rsplit(['.', '/']).next().unwrap_or(inside).to_string());
        }
        if let Some(text) = after.strip_prefix(':') {
            let (level, thread) = found?;
            let text = text.strip_prefix(' ').unwrap_or(text);
            // Minecraft 26.3 marks everything the game itself says this way, joins included.
            let text = text.strip_prefix("System chat: ").unwrap_or(text);
            return Some(Parsed { level, src: logger.or(thread), msg: text.to_string(), header: true });
        }
        rest = after.trim_start();
    }
    None
}

fn dated(line: &str) -> Option<Parsed> {
    let b = line.as_bytes();
    if b.len() < 22 || b[4] != b'-' || b[7] != b'-' || b[13] != b':' || !b[0].is_ascii_digit() {
        return None;
    }
    let (l, msg) = line.get(20..)?.strip_prefix('[')?.split_once(']')?;
    Some(Parsed { level: level(l)?, src: None, msg: msg.trim_start().to_string(), header: true })
}

/// Names that the game, and proxies for Bedrock players (`.Name`, `*Name`), can produce.
fn player(s: &str) -> Option<&str> {
    let body = s.strip_prefix(['.', '*']).unwrap_or(s);
    let ok = !body.is_empty() && s.len() <= 32 && body.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    ok.then_some(s)
}

/// Apart from tick times, only lines with a header count, so text printed by a plugin cannot pass for the game.
/// Chat cannot either: its lines start with `<name>`, `[name]` or `* name`.
pub fn signal(p: &Parsed) -> Option<Signal> {
    // Newer versions mark chat that is not signed.
    let m = p.msg.strip_prefix("[Not Secure] ").unwrap_or(&p.msg).trim();
    if m.starts_with('<') {
        return None;
    }
    if !p.header {
        // The answer to `tick query` is one message with several lines.
        return ticks(m);
    }
    if let Some(r) = m.strip_prefix("Done (")
        && let Some((t, after)) = r.split_once(')')
        && after.starts_with('!')
    {
        // Some systems print a decimal comma.
        return Some(Signal::Ready { seconds: number(t).unwrap_or(0.0) });
    }
    if let Some(r) = m.strip_prefix("UUID of player ") {
        let (name, uuid) = r.split_once(" is ")?;
        return Some(Signal::Uuid { name: player(name)?.into(), uuid: uuid.trim().into() });
    }
    if let Some(name) = m.strip_suffix(" joined the game") {
        let name = name.split(" (formerly known as ").next()?;
        return player(name).map(|n| Signal::Joined(n.into()));
    }
    if let Some(name) = m.strip_suffix(" left the game") {
        return player(name).map(|n| Signal::Left(n.into()));
    }
    // Join messages can be changed by plugins; these two come from the network code.
    if let Some((who, _)) = m.split_once("] logged in with entity id ") {
        return player(who.split_once('[')?.0).map(|n| Signal::Joined(n.into()));
    }
    if let Some((who, _)) = m.split_once(" lost connection: ") {
        return player(who.split_once(" (/").map_or(who, |w| w.0)).map(|n| Signal::Left(n.into()));
    }
    if m.starts_with("Saved the game") || m.starts_with("Saved the world") {
        return Some(Signal::Saved);
    }
    if m.starts_with("Stopping the server") || m == "Stopping server" {
        return Some(Signal::Stopping);
    }
    ticks(m)
}

fn number(s: &str) -> Option<f32> {
    let s: String =
        s.trim_start_matches(|c: char| !c.is_ascii_digit()).chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',')).collect();
    s.trim_end_matches([',', '.']).replace(',', ".").parse().ok()
}

fn ticks(m: &str) -> Option<Signal> {
    // Paper: TPS from last 5s, 1m, 5m, 15m: 20.0, 20.0, 20.0, 20.0
    if let Some(r) = m.strip_prefix("TPS from last ") {
        return number(r.split_once(": ")?.1.split(", ").next()?).map(Signal::Tps);
    }
    // Paper, the line after "Server tick times (avg/min/max)": ◴ 0.5/0.3/1.2, 0.5/0.3/2.0, ...
    if m.starts_with('◴') {
        return number(m).map(Signal::Mspt);
    }
    // Vanilla since 1.20.3: Average time per tick: 0.5ms (Target: 50.0ms)
    if let Some(r) = m.strip_prefix("Average time per tick: ") {
        return number(r).map(Signal::Mspt);
    }
    // Forge: Overall: Mean tick time: 0.500 ms. Mean TPS: 20.000
    // NeoForge: Overall: 20.000 TPS (0.500 ms/tick)
    if let Some(r) = m.strip_prefix("Overall: ").or_else(|| m.strip_prefix("Overall : ")) {
        return match r.split_once("Mean TPS: ") {
            Some((_, t)) => number(t).map(Signal::Tps),
            None => number(r).map(Signal::Tps),
        };
    }
    None
}

/// Lines that answer a question the launcher asked, not the user.
pub fn is_measurement(msg: &str) -> bool {
    let m = msg.trim();
    ticks(m).is_some()
        || ["Server tick times", "The game is running", "Target tick rate", "Percentiles: ", "Dimension ", "Dim ", "Dim"]
            .iter()
            .any(|p| m.starts_with(p))
        || m.contains(" TPS (") && m.contains("ms/tick")
}
