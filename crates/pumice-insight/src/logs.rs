//! Reading game logs: line formats of every loader, stack traces, and a reader that never holds
//! more than one line in memory.

use pumice_base::Result;
use pumice_base::events::LogLevel;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

/// Longer lines are cut: nothing useful sits past this point and some mods print whole JSON trees.
const MAX_LINE: usize = 32 * 1024;

/// One parsed line. `None` fields were not printed by that log format.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line<'a> {
    /// Milliseconds since midnight, as printed.
    pub time: Option<u32>,
    pub level: Option<LogLevel>,
    pub thread: Option<&'a str>,
    pub logger: Option<&'a str>,
    pub msg: &'a str,
}

/// Understands vanilla, Fabric, Quilt, Forge, NeoForge and the pre-1.7 format. Anything else comes
/// back whole in `msg`, which is what stack traces and JVM messages need.
pub fn parse_line(raw: &str) -> Line<'_> {
    let plain = Line { time: None, level: None, thread: None, logger: None, msg: raw };
    let mut rest = raw;
    let time;
    if let Some(r) = raw.strip_prefix('[') {
        // `[12:34:56]`, `[12:34:56.789]` or `[27Dec2026 12:34:56.789]`
        let Some((stamp, r)) = r.split_once(']') else { return plain };
        let Some(t) = clock(stamp.rsplit(' ').next().unwrap_or(stamp)) else { return plain };
        time = Some(t);
        rest = r.trim_start();
    } else if raw.len() > 20 && raw.as_bytes()[4] == b'-' && raw.as_bytes()[0].is_ascii_digit() {
        // `2013-07-01 12:34:56 [INFO] message`
        let (Some(t), Some(r)) = (raw.get(11..19).and_then(clock), raw.get(19..)) else { return plain };
        time = Some(t);
        rest = r.trim_start();
    } else {
        time = None;
    }
    if time.is_none() {
        return plain;
    }
    let (mut level, mut thread, mut logger) = (None, None, None);
    if let Some((inside, r)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
        let (name, lvl) = inside.rsplit_once('/').unwrap_or(("", inside));
        if let Some(l) = parse_level(lvl) {
            level = Some(l);
            thread = (!name.is_empty()).then_some(name);
            rest = r.trim_start();
        }
    }
    if level.is_some() {
        if let Some((inside, r)) = rest.strip_prefix('[').and_then(|r| r.split_once("]:")) {
            // Forge appends the marker: `[logger/MARKER]:`
            logger = Some(inside.rsplit_once('/').map_or(inside, |(l, _)| l));
            rest = r;
        } else if let Some((inside, r)) = rest.strip_prefix('(').and_then(|r| r.split_once(") ")) {
            logger = Some(inside);
            rest = r;
        } else if let Some(r) = rest.strip_prefix(':') {
            rest = r;
            // Fabric keeps the logger name inside the message: `: (sodium) message`.
            if let Some((inside, r)) = rest.trim_start().strip_prefix('(').and_then(|r| r.split_once(") "))
                && !inside.contains(' ')
            {
                logger = Some(inside);
                rest = r;
            }
        }
    }
    Line { time, level, thread, logger, msg: rest.strip_prefix(' ').unwrap_or(rest) }
}

fn clock(s: &str) -> Option<u32> {
    let b = s.as_bytes();
    if b.len() < 8 || b[2] != b':' || b[5] != b':' {
        return None;
    }
    let two = |i: usize| -> Option<u32> {
        (b[i].is_ascii_digit() && b[i + 1].is_ascii_digit()).then(|| ((b[i] - b'0') * 10 + b[i + 1] - b'0') as u32)
    };
    let (h, m, sec) = (two(0)?, two(3)?, two(6)?);
    let ms = match b.get(8) {
        Some(b'.' | b',') => s.get(9..12).and_then(|d| d.parse().ok()).unwrap_or(0),
        _ => 0,
    };
    (h < 24 && m < 60 && sec < 61).then_some(((h * 60 + m) * 60 + sec) * 1000 + ms)
}

fn parse_level(s: &str) -> Option<LogLevel> {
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

/// Call `f(line number, text)` for every line, reusing one buffer. Return false to stop.
pub fn for_each_line(reader: impl Read, mut f: impl FnMut(u32, &str) -> bool) -> Result<()> {
    let mut r = BufReader::with_capacity(128 * 1024, reader);
    let mut buf: Vec<u8> = Vec::with_capacity(512);
    let mut no = 0u32;
    loop {
        buf.clear();
        let mut seen = false;
        loop {
            let chunk = r.fill_buf()?;
            if chunk.is_empty() {
                break;
            }
            seen = true;
            let end = chunk.iter().position(|b| *b == b'\n');
            let part = &chunk[..end.unwrap_or(chunk.len())];
            let room = MAX_LINE.saturating_sub(buf.len());
            buf.extend_from_slice(&part[..part.len().min(room)]);
            let used = end.map_or(chunk.len(), |e| e + 1);
            r.consume(used);
            if end.is_some() {
                break;
            }
        }
        if !seen {
            return Ok(());
        }
        no = no.saturating_add(1);
        if buf.last() == Some(&b'\r') {
            buf.pop();
        }
        if !f(no, &String::from_utf8_lossy(&buf)) {
            return Ok(());
        }
    }
}

pub fn for_each_line_in(path: &Path, f: impl FnMut(u32, &str) -> bool) -> Result<()> {
    for_each_line(std::fs::File::open(path)?, f)
}

/// One `at ...` line.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Frame {
    pub class: String,
    pub method: String,
    /// Jar named by Forge and NeoForge at the end of the frame.
    pub jar: Option<String>,
    pub raw: String,
}

impl Frame {
    pub fn parse(line: &str) -> Option<Self> {
        let raw = line.trim();
        let body = raw.strip_prefix("at ")?;
        let open = body.find('(')?;
        let (path, tail) = body.split_at(open);
        // `TRANSFORMER/create@0.5.1/com.foo.Bar.baz`, `knot//com.foo.Bar.baz`, `java.base/java...`
        let path = path.rsplit('/').next().unwrap_or(path);
        let (class, method) = path.rsplit_once('.')?;
        let jar = tail.split_once('[').and_then(|(_, r)| {
            let name = r.split([']', ':', '%', '!']).next()?;
            let name = name.rsplit(['/', '\\']).next()?;
            name.ends_with(".jar").then(|| name.to_string())
        });
        Some(Self { class: class.into(), method: method.into(), jar, raw: raw.into() })
    }
}

/// One exception with its frames. A chain is a list, outermost first.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Throwable {
    pub class: String,
    pub message: String,
    pub frames: Vec<Frame>,
    pub line: u32,
}

impl Throwable {
    /// Parse `Caused by: a.b.CException: message`, `Exception in thread "x" a.b.C: message`, ...
    pub fn head(line: &str) -> Option<(String, String)> {
        let mut s = line.trim_start();
        for prefix in ["Caused by: ", "Suppressed: ", "Reported exception thrown!", "Exception: "] {
            s = s.strip_prefix(prefix).unwrap_or(s);
        }
        if let Some(r) = s.strip_prefix("Exception in thread \"") {
            s = r.split_once("\" ")?.1;
        }
        let end = s.find([':', ' ']).unwrap_or(s.len());
        let class = &s[..end];
        let last = class.rsplit('.').next()?;
        let looks = class.contains('.')
            && !class.ends_with('.')
            && class.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'$' | b'/'))
            && ["Exception", "Error", "Throwable", "Failure", "Crash", "Death"].iter().any(|k| last.contains(k));
        if !looks || !(s[end..].is_empty() || s[end..].starts_with(':')) {
            return None;
        }
        let class = class.rsplit('/').next().unwrap_or(class);
        Some((class.to_string(), s[end..].trim_start_matches(':').trim().to_string()))
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Trace {
    /// Outermost first, root cause last.
    pub chain: Vec<Throwable>,
    pub level: Option<LogLevel>,
    /// The log message printed just before the exception.
    pub context: String,
}

impl Trace {
    pub fn root(&self) -> Option<&Throwable> {
        self.chain.last()
    }
    pub fn frames(&self) -> impl Iterator<Item = &Frame> {
        // The root cause is the most telling, so its frames come first.
        self.chain.iter().rev().flat_map(|t| t.frames.iter())
    }
}

const MAX_FRAMES: usize = 250;
const MAX_CHAIN: usize = 24;

/// Rebuilds stack traces from consecutive lines. Feed every line in order.
#[derive(Default)]
pub struct TraceBuilder {
    current: Option<Trace>,
    last: (Option<LogLevel>, String),
    /// Lines after the head that may still belong to a multi-line message.
    slack: u8,
}

impl TraceBuilder {
    /// Returns a trace once a line shows that it has ended.
    pub fn push(&mut self, no: u32, raw: &str) -> Option<Trace> {
        let line = parse_line(raw);
        let text = line.msg;
        let headed = line.time.is_some();
        if !headed {
            let t = text.trim_start();
            if let Some(cur) = &mut self.current {
                if let Some(f) = Frame::parse(t) {
                    if let Some(top) = cur.chain.last_mut()
                        && top.frames.len() < MAX_FRAMES
                    {
                        top.frames.push(f);
                    }
                    self.slack = 0;
                    return None;
                }
                if t.starts_with("... ") || t.starts_with("Suppressed: ") || (t.starts_with('[') && t.contains("CIRCULAR")) {
                    return None;
                }
                if t.starts_with("Caused by: ") {
                    if let Some((class, message)) = Throwable::head(t)
                        && cur.chain.len() < MAX_CHAIN
                    {
                        cur.chain.push(Throwable { class, message, frames: vec![], line: no });
                        self.slack = 12;
                    }
                    return None;
                }
                if self.slack > 0 && Throwable::head(t).is_none() {
                    // Fabric and Forge put whole explanations in the exception message.
                    self.slack -= 1;
                    if let Some(top) = cur.chain.last_mut().filter(|c| c.frames.is_empty() && c.message.len() < 4096) {
                        top.message.push('\n');
                        top.message.push_str(text.trim_end());
                    }
                    return None;
                }
            }
        }
        let done = self.finish();
        if let Some((class, message)) = Throwable::head(text) {
            let (level, context) = if headed { (line.level, String::new()) } else { self.last.clone() };
            self.current = Some(Trace { chain: vec![Throwable { class, message, frames: vec![], line: no }], level, context });
            self.slack = 12;
        }
        if headed {
            self.last = (line.level, text.chars().take(300).collect());
        }
        done
    }

    /// A head without any frame is only kept when it has a cause: plain log lines often mention
    /// exception names.
    pub fn finish(&mut self) -> Option<Trace> {
        self.slack = 0;
        let mut t = self.current.take()?;
        for c in &mut t.chain {
            c.message.truncate(c.message.trim_end().len());
        }
        (t.chain.iter().any(|c| !c.frames.is_empty())).then_some(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_of_every_loader() {
        let l = parse_line("[12:34:56] [Render thread/INFO]: Setting user: X");
        assert_eq!((l.time, l.level, l.thread, l.msg), (Some(45_296_000), Some(LogLevel::Info), Some("Render thread"), "Setting user: X"));
        let l = parse_line("[12:34:56] [main/WARN]: (sodium) Oh no");
        assert_eq!((l.logger, l.msg), (Some("sodium"), "Oh no"));
        let l = parse_line("[12:34:56] [main/INFO] (FabricLoader/GameProvider) Loading Minecraft 1.21.1");
        assert_eq!((l.logger, l.msg), (Some("FabricLoader/GameProvider"), "Loading Minecraft 1.21.1"));
        let l = parse_line("[27Dec2026 12:34:56.789] [main/ERROR] [cpw.mods.modlauncher.Launcher/MODLAUNCHER]: Bad");
        assert_eq!((l.time, l.logger, l.msg), (Some(45_296_789), Some("cpw.mods.modlauncher.Launcher"), "Bad"));
        let l = parse_line("[12:34:56] [Client thread/INFO] [FML]: Loading");
        assert_eq!((l.logger, l.msg), (Some("FML"), "Loading"));
        let l = parse_line("2013-07-01 12:34:56 [INFO] [Minecraft-Client] Hi");
        assert_eq!((l.level, l.msg), (Some(LogLevel::Info), "[Minecraft-Client] Hi"));
        for odd in ["\tat a.b.c(D.java)", "[", "[x] y", "", "2013", "[12:34", "ñandú ñandú ñandú ñandú", "1234-ñññññññññññññññññ"]
        {
            assert_eq!(parse_line(odd).msg, odd);
        }
    }

    #[test]
    fn frames() {
        let f = Frame::parse("\tat TRANSFORMER/create@0.5.1/com.simibubi.create.Foo.tick(Foo.java:12) ~[create-1.20.1-0.5.1.jar%23210!/:0.5.1] {re:classloading}").unwrap();
        assert_eq!(
            (f.class.as_str(), f.method.as_str(), f.jar.as_deref()),
            ("com.simibubi.create.Foo", "tick", Some("create-1.20.1-0.5.1.jar"))
        );
        let f = Frame::parse("at knot//net.minecraft.class_310.method_1574(class_310.java:1)").unwrap();
        assert_eq!(f.class, "net.minecraft.class_310");
        assert!(Frame::parse("at home").is_none());
    }

    #[test]
    fn traces_from_a_log() {
        let log = "[10:00:00] [main/ERROR]: Could not do it\njava.lang.RuntimeException: outer\n\tat a.B.c(B.java:1)\n\t... 3 more\nCaused by: java.lang.IllegalStateException: line one\nline two\n\tat d.E.f(E.java:2)\n[10:00:01] [main/INFO]: java.lang.Exception: mentioned only\n[10:00:02] [main/INFO]: fine";
        let mut b = TraceBuilder::default();
        let mut got = vec![];
        for_each_line(log.as_bytes(), |n, l| {
            got.extend(b.push(n, l));
            true
        })
        .unwrap();
        got.extend(b.finish());
        assert_eq!(got.len(), 1);
        let t = &got[0];
        assert_eq!((t.level, t.context.as_str()), (Some(LogLevel::Error), "Could not do it"));
        assert_eq!(t.root().unwrap().message, "line one\nline two");
        assert_eq!(t.frames().next().unwrap().class, "d.E");
    }

    #[test]
    fn huge_and_broken_input_is_streamed() {
        let mut data = vec![b'x'; MAX_LINE * 3];
        data.extend_from_slice(b"\r\n\xff\xfe bad utf8\r\nlast");
        let mut lens = vec![];
        for_each_line(&data[..], |n, l| {
            lens.push((n, l.len()));
            true
        })
        .unwrap();
        assert_eq!(lens[0], (1, MAX_LINE));
        assert_eq!((lens.len(), lens[2]), (3, (3, 4)));
    }
}
