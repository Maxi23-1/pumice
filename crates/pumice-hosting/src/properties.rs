//! `server.properties`: the file, keeping comments and order, and a description of its settings.

use crate::schema::{self, PropertyKind};
use pumice_base::prelude::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
enum Line {
    /// A comment, an empty line, or something unreadable. Written back as it was.
    Other(String),
    Pair {
        raw: String,
        key: String,
        value: String,
    },
}

/// A file in the format of `java.util.Properties`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Properties(Vec<Line>);

impl Properties {
    pub fn parse(text: &str) -> Self {
        let mut out = vec![];
        let mut lines = text.lines();
        while let Some(first) = lines.next() {
            let mut raw = first.to_string();
            let trimmed = first.trim_start();
            if trimmed.is_empty() || trimmed.starts_with(['#', '!']) {
                out.push(Line::Other(raw));
                continue;
            }
            let mut logical = trimmed.to_string();
            // An odd number of backslashes at the end continues on the next line.
            while logical.chars().rev().take_while(|c| *c == '\\').count() % 2 == 1 {
                logical.pop();
                let Some(next) = lines.next() else { break };
                raw.push('\n');
                raw.push_str(next);
                logical.push_str(next.trim_start());
            }
            let (key, value) = split(&logical);
            out.push(Line::Pair { raw, key, value });
        }
        Self(out)
    }

    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read(path) {
            // Old servers write Latin-1, newer ones UTF-8.
            Ok(b) => Ok(Self::parse(&String::from_utf8(b).unwrap_or_else(|e| e.into_bytes().iter().map(|b| *b as char).collect()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        fsx::write_atomic(path, self.text().as_bytes())
    }

    /// The last entry wins, as in Java.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().rev().find_map(|l| match l {
            Line::Pair { key: k, value, .. } if k == key => Some(value.as_str()),
            _ => None,
        })
    }

    pub fn set(&mut self, key: &str, value: &str) {
        if self.get(key) == Some(value) {
            return;
        }
        let line = Line::Pair { raw: format!("{}={}", escape(key, true), escape(value, false)), key: key.into(), value: value.into() };
        match self.0.iter().rposition(|l| matches!(l, Line::Pair { key: k, .. } if k == key)) {
            Some(i) => self.0[i] = line,
            None => self.0.push(line),
        }
    }

    /// Without the line, the server goes back to its default.
    pub fn remove(&mut self, key: &str) {
        self.0.retain(|l| !matches!(l, Line::Pair { key: k, .. } if k == key));
    }

    pub fn pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().filter_map(|l| match l {
            Line::Pair { key, value, .. } => Some((key.as_str(), value.as_str())),
            Line::Other(_) => None,
        })
    }

    pub fn text(&self) -> String {
        self.0
            .iter()
            .map(|l| match l {
                Line::Other(s) | Line::Pair { raw: s, .. } => format!("{s}\n"),
            })
            .collect()
    }

    pub fn flag(&self, key: &str, default: bool) -> bool {
        self.get(key).map_or(default, |v| v.trim().eq_ignore_ascii_case("true"))
    }
}

/// Key and value of a logical line, without escapes.
fn split(line: &str) -> (String, String) {
    let mut escaped = false;
    let end = line
        .char_indices()
        .find(|(_, c)| {
            let stop = !escaped && (matches!(c, '=' | ':') || c.is_whitespace());
            escaped = *c == '\\' && !escaped;
            stop
        })
        .map_or(line.len(), |(i, _)| i);
    let rest = line[end..].trim_start();
    let rest = rest.strip_prefix(['=', ':']).unwrap_or(rest).trim_start();
    (unescape(&line[..end]), unescape(rest))
}

fn unescape(s: &str) -> String {
    let mut units: Vec<u16> = vec![];
    let mut it = s.chars();
    let mut buf = [0; 2];
    while let Some(c) = it.next() {
        let c = if c != '\\' {
            c
        } else {
            match it.next() {
                Some('u') => {
                    let hex: String = it.by_ref().take(4).collect();
                    // Surrogate pairs arrive as two escapes, so collect units, not characters.
                    units.push(u16::from_str_radix(&hex, 16).unwrap_or(0xFFFD));
                    continue;
                }
                Some('n') => '\n',
                Some('t') => '\t',
                Some('r') => '\r',
                Some('f') => '\u{c}',
                Some(c) => c,
                None => break,
            }
        };
        units.extend_from_slice(c.encode_utf16(&mut buf));
    }
    String::from_utf16_lossy(&units)
}

fn escape(s: &str, key: bool) -> String {
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ' ' if key || i == 0 => out.push_str("\\ "),
            '=' | ':' | '#' | '!' => out.extend(['\\', c]),
            ' '..='~' => out.push(c),
            // Readable for servers that expect Latin-1 as well as for those that expect UTF-8.
            c => c.encode_utf16(&mut [0; 2]).iter().for_each(|u| out.push_str(&format!("\\u{u:04X}"))),
        }
    }
    out
}

// ---------------------------------------------------------------- the form

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PropertyView {
    #[serde(flatten)]
    pub property: schema::Property,
    pub value: String,
    /// Different from the default.
    pub changed: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct OtherProperty {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PropertiesView {
    /// Settings that exist in this version, in the order of their categories.
    pub items: Vec<PropertyView>,
    /// Lines of the file that Pumice knows nothing about. They are kept.
    pub other: Vec<OtherProperty>,
    /// Changes wait for the next start.
    pub restart_needed: bool,
}

pub fn view(p: &Properties, mc: &str, restart_needed: bool) -> PropertiesView {
    let known = schema::for_version(mc);
    let other = p
        .pairs()
        .filter(|(k, _)| !schema::is_known(k))
        // Passwords of remote access are nobody's business on a screen that gets shared.
        .filter(|(k, _)| !schema::is_secret(k))
        .map(|(k, v)| OtherProperty { key: k.into(), value: v.into() })
        .collect();
    let items = known
        .into_iter()
        .map(|property| {
            let value = p.get(&property.key).map_or_else(|| property.default.clone(), |v| friendly(&property, v));
            PropertyView { changed: value != property.default, value, property }
        })
        .collect();
    PropertiesView { items, other, restart_needed }
}

/// Before 1.14 choices were numbers.
fn friendly(p: &schema::Property, v: &str) -> String {
    match (&p.kind, v.trim().parse::<usize>()) {
        (PropertyKind::Choice { options }, Ok(n)) if schema::was_numbered(&p.key) => options.get(n).map_or(v, |o| &o.value).to_string(),
        (PropertyKind::Text { .. }, _) => v.to_string(),
        _ => v.trim().to_string(),
    }
}

/// Check and apply changes. `None` puts the default back.
pub fn apply(p: &mut Properties, mc: &str, changes: &BTreeMap<String, Option<String>>) -> Result<()> {
    let known = schema::for_version(mc);
    for (key, value) in changes {
        if key.trim().is_empty() || key.contains(|c: char| c.is_control()) {
            return Err(Error::invalid("That is not a valid setting name"));
        }
        let Some(value) = value else {
            p.remove(key);
            continue;
        };
        match known.iter().find(|s| s.key == *key) {
            Some(s) => {
                s.check(value)?;
                let numbered = schema::was_numbered(key) && schema::older(mc, "1.14");
                match &s.kind {
                    PropertyKind::Choice { options } if numbered => {
                        let n = options.iter().position(|o| o.value == *value).unwrap_or(0);
                        p.set(key, &n.to_string());
                    }
                    _ => p.set(key, value),
                }
            }
            None => p.set(key, value),
        }
    }
    Ok(())
}
