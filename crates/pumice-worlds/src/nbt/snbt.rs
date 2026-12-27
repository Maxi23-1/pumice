//! SNBT, the text form used by commands. The parser takes the classic syntax and the literals
//! added in 1.21.5 (hex, binary, underscores, unsigned suffixes, escapes). The printer writes
//! the classic syntax, which every version reads.

use super::{Compound, List, MAX_DEPTH, NbtStr, Tag};
use pumice_base::prelude::*;
use std::fmt::Write;

pub fn print(tag: &Tag) -> String {
    let mut out = String::new();
    write(&mut out, tag, None);
    out
}

pub fn print_pretty(tag: &Tag) -> String {
    let mut out = String::new();
    write(&mut out, tag, Some(0));
    out
}

/// At most about `max` characters, with an ellipsis. Never walks more of the tree than it shows.
pub fn preview(tag: &Tag, max: usize) -> String {
    let mut out = String::new();
    match tag {
        Tag::String(s) => out.extend(s.to_str().chars().take(max + 1)),
        Tag::Compound(c) => {
            let names: Vec<_> = c.iter().take(8).map(|(k, _)| k.to_str().into_owned()).collect();
            out = format!("{{{}{}}}", names.join(", "), if c.len() > 8 { ", …" } else { "" });
        }
        Tag::List(l) if l.items().iter().any(|t| t.child_count().is_some()) => {
            out = format!("[{} × {}]", l.len(), l.kind().label());
        }
        Tag::List(l) => {
            let head = List { kind: l.kind, items: l.items.iter().take(8).cloned().collect() };
            write(&mut out, &Tag::List(head), None);
            more(&mut out, l.len());
        }
        Tag::ByteArray(a) => {
            write(&mut out, &Tag::ByteArray(a.iter().take(8).copied().collect()), None);
            more(&mut out, a.len());
        }
        Tag::IntArray(a) => {
            write(&mut out, &Tag::IntArray(a.iter().take(8).copied().collect()), None);
            more(&mut out, a.len());
        }
        Tag::LongArray(a) => {
            write(&mut out, &Tag::LongArray(a.iter().take(8).copied().collect()), None);
            more(&mut out, a.len());
        }
        other => write(&mut out, other, None),
    }
    if out.chars().count() > max {
        out = out.chars().take(max).collect::<String>() + "…";
    }
    out
}

fn more(out: &mut String, len: usize) {
    if len > 8 {
        out.pop();
        out.push_str(", …]");
    }
}

pub(super) fn is_bare(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+')
}

pub(super) fn quote(out: &mut String, s: &str) {
    let q = if s.contains('"') && !s.contains('\'') { '\'' } else { '"' };
    out.push(q);
    for c in s.chars() {
        if c == q || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push(q);
}

fn write(out: &mut String, tag: &Tag, indent: Option<usize>) {
    match tag {
        Tag::List(l) => {
            // Short lists of plain values stay on one line.
            let inner = indent.filter(|_| l.items().iter().any(|t| t.child_count().is_some()));
            block(out, '[', ']', l.items().iter(), inner, write);
        }
        Tag::Compound(c) => block(out, '{', '}', c.iter(), indent, |out, (k, v), i| {
            write_key(out, k, i.is_some());
            write(out, v, i);
        }),
        leaf => write_leaf(out, leaf),
    }
}

fn write_key(out: &mut String, k: &NbtStr, space: bool) {
    let k = k.to_str();
    if !k.is_empty() && k.chars().all(is_bare) {
        out.push_str(&k)
    } else {
        quote(out, &k)
    }
    out.push_str(if space { ": " } else { ":" });
}

/// Apart from the recursive function, which must use little stack per level.
#[inline(never)]
fn write_leaf(out: &mut String, tag: &Tag) {
    // Writing to a String cannot fail.
    let _ = match tag {
        Tag::Byte(v) => write!(out, "{v}b"),
        Tag::Short(v) => write!(out, "{v}s"),
        Tag::Int(v) => write!(out, "{v}"),
        Tag::Long(v) => write!(out, "{v}L"),
        Tag::Float(v) => write!(out, "{v:?}f"),
        Tag::Double(v) => write!(out, "{v:?}d"),
        Tag::ByteArray(a) => array(out, 'B', "b", a),
        Tag::IntArray(a) => array(out, 'I', "", a),
        Tag::LongArray(a) => array(out, 'L', "L", a),
        Tag::String(s) => {
            quote(out, &s.to_str());
            Ok(())
        }
        Tag::List(_) | Tag::Compound(_) => {
            write(out, tag, None);
            Ok(())
        }
    };
}

fn array<T: std::fmt::Display>(out: &mut String, kind: char, suffix: &str, a: &[T]) -> std::fmt::Result {
    write!(out, "[{kind};")?;
    for (i, v) in a.iter().enumerate() {
        write!(out, "{}{v}{suffix}", if i > 0 { "," } else { "" })?;
    }
    out.push(']');
    Ok(())
}

fn block<'a, T: 'a>(
    out: &mut String,
    open: char,
    close: char,
    items: impl ExactSizeIterator<Item = &'a T>,
    indent: Option<usize>,
    each: impl Fn(&mut String, &T, Option<usize>),
) {
    let empty = items.len() == 0;
    out.push(open);
    for (i, item) in items.enumerate() {
        if i > 0 {
            out.push(',');
        }
        if let Some(n) = indent {
            newline(out, n + 1);
        }
        each(out, item, indent.map(|n| n + 1));
    }
    if let (Some(n), false) = (indent, empty) {
        newline(out, n);
    }
    out.push(close);
}

fn newline(out: &mut String, n: usize) {
    out.push('\n');
    out.extend(std::iter::repeat_n("  ", n));
}

pub fn parse(text: &str) -> Result<Tag> {
    let mut p = Parser { src: text, at: 0 };
    let tag = p.value(0)?;
    p.ws();
    if p.at < text.len() {
        return Err(p.err("There is text after the value"));
    }
    Ok(tag)
}

struct Parser<'a> {
    src: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn err(&self, what: impl std::fmt::Display) -> Error {
        let col = self.src[..self.at].chars().count() + 1;
        Error::invalid(format!("{what} (character {col})")).key("error.nbt.snbt").details(json!({ "at": col }))
    }
    fn peek(&self) -> Option<char> {
        self.src[self.at..].chars().next()
    }
    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.at += c.len_utf8();
        Some(c)
    }
    fn eat(&mut self, c: char) -> bool {
        self.ws();
        let hit = self.peek() == Some(c);
        if hit {
            self.at += c.len_utf8();
        }
        hit
    }
    fn ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.next();
        }
    }
    fn bare(&mut self) -> &str {
        let start = self.at;
        while self.peek().is_some_and(is_bare) {
            self.at += 1;
        }
        &self.src[start..self.at]
    }

    fn value(&mut self, depth: usize) -> Result<Tag> {
        if depth > MAX_DEPTH {
            return Err(self.err("Nested too deeply"));
        }
        self.ws();
        match self.peek() {
            None => Err(self.err("A value is missing")),
            Some('{') => self.compound(depth),
            Some('[') => self.list(depth),
            Some(q @ ('"' | '\'')) => Ok(Tag::String(NbtStr::from(&*self.quoted(q)?))),
            Some(c) if is_bare(c) => {
                let start = self.at;
                let word = self.bare().to_string();
                scalar(&word).map_err(|m| {
                    self.at = start;
                    self.err(m)
                })
            }
            Some(c) => Err(self.err(format!("Unexpected \"{c}\""))),
        }
    }

    fn compound(&mut self, depth: usize) -> Result<Tag> {
        self.next();
        let mut out = Compound::new();
        loop {
            if self.eat('}') {
                return Ok(Tag::Compound(out));
            }
            self.ws();
            let key = match self.peek() {
                Some(q @ ('"' | '\'')) => self.quoted(q)?,
                _ => self.bare().to_string(),
            };
            if key.is_empty() && !self.src[..self.at].ends_with(['"', '\'']) {
                return Err(self.err("A name is missing"));
            }
            if !self.eat(':') {
                return Err(self.err(format!("\":\" is missing after \"{key}\"")));
            }
            out.set(&key, self.value(depth + 1)?);
            if !self.eat(',') {
                if self.eat('}') {
                    return Ok(Tag::Compound(out));
                }
                return Err(self.err("\",\" or \"}\" is missing"));
            }
        }
    }

    fn list(&mut self, depth: usize) -> Result<Tag> {
        self.next();
        self.ws();
        let rest = &self.src[self.at..];
        for kind in ['B', 'I', 'L'] {
            if rest.strip_prefix(kind).is_some_and(|r| r.trim_start().starts_with(';')) {
                self.next();
                self.eat(';');
                return self.array(kind);
            }
        }
        let mut out = List::default();
        loop {
            if self.eat(']') {
                return Ok(Tag::List(out));
            }
            let item = self.value(depth + 1)?;
            out.push(item).map_err(|e| self.err(e.message))?;
            if !self.eat(',') {
                if self.eat(']') {
                    return Ok(Tag::List(out));
                }
                return Err(self.err("\",\" or \"]\" is missing"));
            }
        }
    }

    fn array(&mut self, kind: char) -> Result<Tag> {
        let mut v: Vec<i64> = vec![];
        while !self.eat(']') {
            let item = self.value(MAX_DEPTH)?;
            let n = item.as_i64().ok_or_else(|| self.err("Arrays only hold whole numbers"))?;
            let fits = match kind {
                'B' => i8::try_from(n).is_ok(),
                'I' => i32::try_from(n).is_ok(),
                _ => true,
            };
            if !fits {
                return Err(self.err(format!("{n} does not fit in this array")));
            }
            v.push(n);
            if !self.eat(',') {
                if self.eat(']') {
                    break;
                }
                return Err(self.err("\",\" or \"]\" is missing"));
            }
        }
        Ok(match kind {
            'B' => Tag::ByteArray(v.into_iter().map(|n| n as i8).collect()),
            'I' => Tag::IntArray(v.into_iter().map(|n| n as i32).collect()),
            _ => Tag::LongArray(v),
        })
    }

    pub(super) fn quoted(&mut self, q: char) -> Result<String> {
        self.next();
        let mut out = String::new();
        loop {
            match self.next() {
                None => return Err(self.err("A closing quote is missing")),
                Some(c) if c == q => return Ok(out),
                Some('\\') => {
                    let c = self.next().ok_or_else(|| self.err("A closing quote is missing"))?;
                    out.push(match c {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        's' => ' ',
                        'b' => '\u{8}',
                        'f' => '\u{c}',
                        '0' => '\0',
                        'x' => self.hex(2)?,
                        'u' => self.hex(4)?,
                        'U' => self.hex(8)?,
                        '\\' | '"' | '\'' => c,
                        other => return Err(self.err(format!("Unknown escape \"\\{other}\""))),
                    });
                }
                Some(c) => out.push(c),
            }
        }
    }

    fn hex(&mut self, n: usize) -> Result<char> {
        let digits = self.src.get(self.at..self.at + n).unwrap_or("");
        let c = u32::from_str_radix(digits, 16).ok().filter(|_| digits.len() == n).and_then(char::from_u32);
        let c = c.ok_or_else(|| self.err("Bad character code"))?;
        self.at += n;
        Ok(c)
    }
}

/// Parse a quoted key at the start of `s`; returns it and the number of bytes used.
pub(super) fn quoted_prefix(s: &str) -> Result<(String, usize)> {
    let mut p = Parser { src: s, at: 0 };
    let q = p.peek().unwrap_or('"');
    let v = p.quoted(q)?;
    Ok((v, p.at))
}

/// An unquoted word: a number, a boolean, or a plain string.
fn scalar(word: &str) -> std::result::Result<Tag, String> {
    match word {
        "true" => return Ok(Tag::Byte(1)),
        "false" => return Ok(Tag::Byte(0)),
        _ => {}
    }
    let range = || format!("{word} is out of range");
    let (neg, body) = match word.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, word.strip_prefix('+').unwrap_or(word)),
    };
    let lower = body.to_ascii_lowercase();
    // `0b` alone is the byte zero, `0b101` is binary.
    let based = lower
        .strip_prefix("0x")
        .map(|d| (d, 16))
        .or_else(|| lower.strip_prefix("0b").filter(|d| d.starts_with(['0', '1'])).map(|d| (d, 2)));
    let (digits, radix) = based.unwrap_or((&lower, 10));

    let mut num = digits;
    let mut kind = ' ';
    let mut unsigned = false;
    // In hexadecimal, `b`, `d` and `f` are digits, not suffixes.
    let last = num.chars().last().unwrap_or(' ');
    let suffixes: &[char] = if radix == 16 { &['s', 'i', 'l'] } else { &['b', 's', 'i', 'l', 'f', 'd'] };
    if suffixes.contains(&last) {
        kind = last;
        num = &num[..num.len() - 1];
        if let Some(n) = num.strip_suffix(['u', 's']).filter(|_| !matches!(kind, 'f' | 'd')) {
            unsigned = num.ends_with('u');
            num = n;
        }
    }
    let grouped = num.contains('_') && !num.starts_with('_') && !num.ends_with('_');
    let clean = if grouped { num.replace('_', "") } else { num.to_string() };
    let whole = !clean.is_empty() && clean.chars().all(|c| c.is_digit(radix));
    if whole && !matches!(kind, 'f' | 'd') {
        let v = i128::from_str_radix(&clean, radix).map_err(|_| range())?;
        let v = if neg { -v } else { v };
        let bits: u32 = match kind {
            'b' => 8,
            's' => 16,
            'l' => 64,
            _ => 32,
        };
        // Hexadecimal and binary literals may spell the bit pattern.
        let top = if unsigned || radix != 10 { 1i128 << bits } else { 1i128 << (bits - 1) };
        if v >= top || v < -(1i128 << (bits - 1)) {
            return Err(if kind == ' ' { format!("{word} is out of range, add L for a long number") } else { range() });
        }
        return Ok(match kind {
            'b' => Tag::Byte(v as i8),
            's' => Tag::Short(v as i16),
            'l' => Tag::Long(v as i64),
            _ => Tag::Int(v as i32),
        });
    }
    let floaty = radix == 10
        && matches!(kind, ' ' | 'f' | 'd')
        && clean.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        && clean.contains(|c: char| c.is_ascii_digit())
        && clean.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | 'e' | '-' | '+'));
    if floaty && let Ok(v) = clean.parse::<f64>() {
        let v = if neg { -v } else { v };
        if !v.is_finite() {
            return Err(range());
        }
        // Parse floats directly: going through f64 can round twice.
        return Ok(if kind == 'f' {
            let f: f32 = clean.parse().map_err(|_| range())?;
            Tag::Float(if neg { -f } else { f })
        } else {
            Tag::Double(v)
        });
    }
    // The printer writes these for special values; the game itself has no syntax for them.
    match lower.as_str() {
        "nanf" => return Ok(Tag::Float(f32::NAN)),
        "nand" => return Ok(Tag::Double(f64::NAN)),
        "inff" => return Ok(Tag::Float(if neg { f32::NEG_INFINITY } else { f32::INFINITY })),
        "infd" => return Ok(Tag::Double(if neg { f64::NEG_INFINITY } else { f64::INFINITY })),
        _ => {}
    }
    Ok(Tag::from(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalars() {
        let ok = |s: &str, t: Tag| assert_eq!(parse(s).unwrap(), t, "{s}");
        ok("1b", Tag::Byte(1));
        ok("0b", Tag::Byte(0));
        ok("0b101", Tag::Int(5));
        ok("true", Tag::Byte(1));
        ok("-32768s", Tag::Short(i16::MIN));
        ok("-2147483648", Tag::Int(i32::MIN));
        ok("9223372036854775807L", Tag::Long(i64::MAX));
        ok("0xFF", Tag::Int(255));
        ok("0xFFFFFFFF", Tag::Int(-1));
        ok("255ub", Tag::Byte(-1));
        ok("1_000", Tag::Int(1000));
        ok("1.5", Tag::Double(1.5));
        ok("1.5f", Tag::Float(1.5));
        ok("3d", Tag::Double(3.0));
        ok(".5", Tag::Double(0.5));
        ok("-1e3", Tag::Double(-1000.0));
        ok("hello", Tag::from("hello"));
        ok("1.20.1", Tag::from("1.20.1"));
        ok("2020-01-01", Tag::from("2020-01-01"));
        ok("minecraft.stone", Tag::from("minecraft.stone"));
        ok(r#""a\n\u00f1\x41""#, Tag::from("a\nñA"));
        ok("'it\"s'", Tag::from("it\"s"));
        for bad in
            ["", "300b", "3000000000", "{a}", "{a:1", "[1,2b]", "[I;1.5]", "[B;300]", "1 2", "\"open", "{:1}", "minecraft:stone", "\"\\q\""]
        {
            assert!(parse(bad).is_err(), "{bad} should fail");
        }
        assert!(parse(&"[".repeat(100_000)).is_err());
    }

    #[test]
    fn print_then_parse() {
        let src = r#"{a:[1b,2b],"odd key":{x:-0.1f,y:1.0E-10d},s:'say "hi"',e:[],c:{},arr:[L;1L,-2L],t:"line
two\\"}"#;
        let tag = parse(src).unwrap();
        assert_eq!(parse(&print(&tag)).unwrap(), tag);
        assert_eq!(parse(&print_pretty(&tag)).unwrap(), tag);
        for f in [f32::MIN_POSITIVE, f32::MAX, 0.1, 1e10, f32::INFINITY] {
            assert_eq!(parse(&print(&Tag::Float(f))).unwrap(), Tag::Float(f));
        }
        assert_eq!(parse("{a:1,}").unwrap(), parse("{a:1}").unwrap());
    }

    #[test]
    fn previews_are_short() {
        assert_eq!(preview(&Tag::IntArray((0..100).collect()), 60), "[I;0,1,2,3,4,5,6,7, …]");
        assert_eq!(preview(&Tag::from("abcdef"), 3), "abc…");
        assert_eq!(preview(&parse("[{},{}]").unwrap(), 60), "[2 × compound]");
    }
}
