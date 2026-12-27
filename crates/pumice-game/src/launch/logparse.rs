//! Turn the raw output of the game into log lines.
//!
//! Vanilla's logging file makes the game print XML events; loaders print plain lines; the JVM
//! prints whatever it likes. All three arrive mixed and cut at arbitrary points.

use pumice_base::events::{LogLevel, LogLine};

/// A message longer than this is cut. Some mods print whole files.
const MAX_LINE: usize = 64 * 1024;
const OPEN: &str = "<log4j:Event";
const CLOSE: &str = "</log4j:Event>";

#[derive(Default)]
pub struct Parser {
    buf: Vec<u8>,
    /// Event text collected so far, while inside one.
    event: Option<String>,
    /// Level of the last line with a header: stack traces have none of their own.
    last: Option<(LogLevel, Option<String>)>,
}

impl Parser {
    /// Feed bytes as they come. `now` stamps lines that carry no usable time.
    pub fn push(&mut self, bytes: &[u8], now: i64, out: &mut Vec<LogLine>) {
        self.buf.extend_from_slice(bytes);
        let mut start = 0;
        while let Some(n) = self.buf[start..].iter().position(|b| *b == b'\n') {
            let line = decode(&self.buf[start..start + n]);
            start += n + 1;
            self.line(line.trim_end_matches('\r'), now, out);
        }
        self.buf.drain(..start);
        // Output without line breaks must not grow forever.
        if self.buf.len() > 4 * MAX_LINE {
            let line = decode(&std::mem::take(&mut self.buf));
            self.line(&line, now, out);
        }
    }

    /// The process ended: what is left is the last line.
    pub fn finish(&mut self, now: i64, out: &mut Vec<LogLine>) {
        let rest = decode(&std::mem::take(&mut self.buf));
        if !rest.is_empty() {
            self.line(&rest, now, out);
        }
        if let Some(e) = self.event.take() {
            for l in e.lines().filter(|l| !l.trim().is_empty()) {
                out.push(raw(l, now, LogLevel::Info, None));
            }
        }
    }

    fn line(&mut self, line: &str, now: i64, out: &mut Vec<LogLine>) {
        if let Some(e) = &mut self.event {
            if e.len() < 4 * MAX_LINE {
                e.push('\n');
                e.push_str(line);
            }
            if let Some(end) = line.find(CLOSE) {
                let rest = line[end + CLOSE.len()..].to_string();
                let e = self.event.take().unwrap_or_default();
                self.event(&e, now, out);
                if !rest.trim().is_empty() {
                    self.line(&rest, now, out);
                }
            }
            return;
        }
        if let Some(at) = line.find(OPEN) {
            let before = line[..at].trim();
            if !before.is_empty() {
                self.plain(before, now, out);
            }
            let body = &line[at..];
            if let Some(end) = body.find(CLOSE) {
                let end = end + CLOSE.len();
                self.event(&body[..end], now, out);
                if !body[end..].trim().is_empty() {
                    self.line(&body[end..], now, out);
                }
            } else {
                self.event = Some(body.to_string());
            }
            return;
        }
        // Empty lines between events are formatting, not content.
        if !line.trim().is_empty() {
            self.plain(line, now, out);
        }
    }

    fn event(&mut self, xml: &str, now: i64, out: &mut Vec<LogLine>) {
        let head = xml.split_once('>').map_or(xml, |(h, _)| h);
        let level = attr(head, "level").and_then(|l| parse_level(&l)).unwrap_or(LogLevel::Info);
        let src = attr(head, "thread").filter(|s| !s.is_empty());
        let t = attr(head, "timestamp").and_then(|t| t.parse().ok()).unwrap_or(now);
        let mut msg = element(xml, "Message").unwrap_or_default();
        // Mods log under a short name. Class names of the game say nothing to a player.
        if let Some(l) = attr(head, "logger").filter(|l| !l.is_empty() && !l.contains('.') && l.len() > 4) {
            msg = format!("({l}) {msg}");
        }
        self.last = Some((level, src.clone()));
        let mut lines = msg.lines();
        out.push(LogLine { t, level, src: src.clone(), msg: clip(lines.next().unwrap_or_default()) });
        out.extend(lines.map(|l| raw(l, t, level, None)));
        if let Some(trace) = element(xml, "Throwable") {
            out.extend(trace.lines().filter(|l| !l.trim().is_empty()).map(|l| raw(l, t, level, None)));
        }
    }

    fn plain(&mut self, line: &str, now: i64, out: &mut Vec<LogLine>) {
        match header(line) {
            Some((level, src, msg)) => {
                self.last = Some((level, src.clone()));
                out.push(LogLine { t: now, level, src, msg: clip(msg) });
            }
            None => {
                let continues = line.starts_with([' ', '\t'])
                    || line.starts_with("Caused by: ")
                    || line.starts_with("java.") && line.contains("Exception");
                let level = match &self.last {
                    Some((l, _)) if continues => *l,
                    _ if line.starts_with("Error: ")
                        || line.starts_with("Error occurred during")
                        || line.starts_with("Exception in thread") =>
                    {
                        LogLevel::Error
                    }
                    _ => LogLevel::Info,
                };
                if line.starts_with("Exception in thread") {
                    self.last = Some((LogLevel::Error, None));
                }
                out.push(raw(line, now, level, None));
            }
        }
    }
}

fn raw(line: &str, t: i64, level: LogLevel, src: Option<String>) -> LogLine {
    LogLine { t, level, src, msg: clip(line) }
}

fn clip(s: &str) -> String {
    if s.len() <= MAX_LINE {
        return s.to_string();
    }
    let end = (0..=MAX_LINE).rev().find(|i| s.is_char_boundary(*i)).unwrap_or(0);
    format!("{}...", &s[..end])
}

/// Java writes UTF-8 when asked to, but the JVM itself and old versions use the system code page.
fn decode(b: &[u8]) -> String {
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|b| *b as char).collect(),
    }
}

pub fn parse_level(s: &str) -> Option<LogLevel> {
    Some(match s.trim() {
        "TRACE" | "FINEST" | "FINER" => LogLevel::Trace,
        "DEBUG" | "FINE" | "CONFIG" => LogLevel::Debug,
        "INFO" | "STDOUT" => LogLevel::Info,
        "WARN" | "WARNING" => LogLevel::Warn,
        "ERROR" | "SEVERE" | "STDERR" => LogLevel::Error,
        "FATAL" => LogLevel::Fatal,
        _ => return None,
    })
}

/// `[12:34:56] [thread/LEVEL] [logger/MARKER]: message` and its relatives.
fn header(line: &str) -> Option<(LogLevel, Option<String>, &str)> {
    // 2013-07-01 12:34:56 [INFO] [Minecraft-Client] message
    let rest = if let Some(r) = line.strip_prefix('[') {
        let (stamp, r) = r.split_once(']')?;
        if !(stamp.contains(':') && stamp.contains(|c: char| c.is_ascii_digit())) {
            return None;
        }
        r.trim_start()
    } else if line.as_bytes().first().is_some_and(u8::is_ascii_digit)
        && line.as_bytes().get(4) == Some(&b'-')
        && line.as_bytes().get(13) == Some(&b':')
    {
        line.get(19..)?.trim_start()
    } else {
        return None;
    };
    let (inside, rest) = rest.strip_prefix('[')?.split_once(']')?;
    let (thread, level) = inside.rsplit_once('/').unwrap_or(("", inside));
    let level = parse_level(level)?;
    let mut msg = rest.trim_start();
    let mut src = (!thread.is_empty()).then(|| thread.to_string());
    match msg.strip_prefix('[').and_then(|m| m.split_once(']')) {
        // Forge and NeoForge: `[logger/MARKER]: message`.
        Some((_, m)) if m.starts_with(':') => msg = m[1..].trim_start(),
        // 1.3 to 1.6: `[INFO] [Minecraft-Client] message`.
        Some((logger, m)) if src.is_none() => {
            src = Some(logger.to_string());
            msg = m.trim_start();
        }
        _ => msg = msg.strip_prefix(':').map_or(msg, |m| m.strip_prefix(' ').unwrap_or(m)),
    }
    Some((level, src, msg))
}

fn attr(head: &str, name: &str) -> Option<String> {
    let at = head.find(&format!(" {name}=\""))? + name.len() + 3;
    let end = head[at..].find('"')?;
    Some(unescape(&head[at..at + end]))
}

/// Text of an element, joining CDATA sections: a `]]>` in a message splits it in two.
fn element(xml: &str, name: &str) -> Option<String> {
    let open = format!("<log4j:{name}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].rfind(&format!("</log4j:{name}>"))? + start;
    let mut rest = &xml[start..end];
    let mut out = String::new();
    while let Some(at) = rest.find("<![CDATA[") {
        out.push_str(&unescape(&rest[..at]));
        rest = &rest[at + 9..];
        let close = rest.find("]]>").unwrap_or(rest.len());
        out.push_str(&rest[..close]);
        rest = rest.get(close + 3..).unwrap_or("");
    }
    out.push_str(&unescape(rest.trim_end()));
    Some(out)
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(chunks: &[&[u8]]) -> Vec<LogLine> {
        let mut p = Parser::default();
        let mut out = vec![];
        for c in chunks {
            p.push(c, 7, &mut out);
        }
        p.finish(7, &mut out);
        out
    }

    const EVENTS: &str = "<log4j:Event logger=\"net.minecraft.client.Minecraft\" timestamp=\"1766800000123\" level=\"INFO\" thread=\"Render thread\">\r\n\
        \t<log4j:Message><![CDATA[Setting user: PumiceTest]]></log4j:Message>\r\n\
        </log4j:Event>\r\n\r\n\
        plain line ñ\r\n\
        <log4j:Event logger=\"sodium\" timestamp=\"1766800000200\" level=\"ERROR\" thread=\"main &amp; co\">\n\
        <log4j:Message><![CDATA[a ]]>]]&gt;<![CDATA[ b]]></log4j:Message>\n\
        <log4j:Throwable><![CDATA[java.lang.Boom: x\n\tat a.B.c(B.java:1)\n]]></log4j:Throwable>\n\
        </log4j:Event>\n";

    #[test]
    fn events_split_anywhere_give_the_same_result() {
        let whole = parse(&[EVENTS.as_bytes()]);
        let brief: Vec<_> = whole.iter().map(|l| (l.t, l.level, l.src.as_deref(), l.msg.as_str())).collect();
        assert_eq!(
            brief,
            [
                (1766800000123, LogLevel::Info, Some("Render thread"), "Setting user: PumiceTest"),
                (7, LogLevel::Info, None, "plain line ñ"),
                (1766800000200, LogLevel::Error, Some("main & co"), "(sodium) a ]]> b"),
                (1766800000200, LogLevel::Error, None, "java.lang.Boom: x"),
                (1766800000200, LogLevel::Error, None, "\tat a.B.c(B.java:1)"),
            ]
        );
        let b = EVENTS.as_bytes();
        for size in [1, 2, 3, 7, 64, 200] {
            let parts: Vec<&[u8]> = b.chunks(size).collect();
            let got = parse(&parts);
            assert_eq!(got.len(), whole.len(), "chunks of {size}");
            assert!(got.iter().zip(&whole).all(|(a, b)| a.msg == b.msg && a.level == b.level), "chunks of {size}");
        }
    }

    #[test]
    fn plain_formats() {
        let one = |s: &str| {
            let l = parse(&[s.as_bytes()]).remove(0);
            (l.level, l.src, l.msg)
        };
        assert_eq!(
            one("[12:34:56] [Render thread/INFO]: Sound engine started"),
            (LogLevel::Info, Some("Render thread".into()), "Sound engine started".into())
        );
        assert_eq!(one("[12:34:56] [main/WARN]: (sodium) hi"), (LogLevel::Warn, Some("main".into()), "(sodium) hi".into()));
        assert_eq!(
            one("[27dic.2026 05:20:31.123] [main/ERROR] [cpw.mods.modlauncher.Launcher/MODLAUNCHER]: ModLauncher running"),
            (LogLevel::Error, Some("main".into()), "ModLauncher running".into())
        );
        assert_eq!(
            one("2013-07-01 12:34:56 [INFO] [Minecraft-Client] Hello"),
            (LogLevel::Info, Some("Minecraft-Client".into()), "Hello".into())
        );
        assert_eq!(one("[LWJGL] something").2, "[LWJGL] something");
        assert_eq!(one("Error: Could not find or load main class X").0, LogLevel::Error);
        assert_eq!(one("[1:2] no level here").2, "[1:2] no level here");
    }

    #[test]
    fn traces_keep_the_level_and_endless_lines_are_cut() {
        let l = parse(&[b"[12:34:56] [main/ERROR]: Bad\n\tat a.b(C.java:1)\nCaused by: x\nnormal\n"]);
        assert_eq!(l.iter().map(|l| l.level).collect::<Vec<_>>(), [LogLevel::Error, LogLevel::Error, LogLevel::Error, LogLevel::Info]);
        let long = vec![b'a'; 5 * MAX_LINE];
        let l = parse(&[&long]);
        assert!(l[0].msg.len() <= MAX_LINE + 3);
        // Windows-1252 output of an old JVM.
        assert_eq!(parse(&[b"a\xf1o\n"])[0].msg, "año");
        // An event that never ends still shows up.
        assert_eq!(parse(&[b"<log4j:Event logger=\"x\">\nhalf\n"]).len(), 2);
    }
}
