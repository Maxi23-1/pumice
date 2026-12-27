//! JSON the way the game reads it: byte order marks, comments and trailing commas are accepted.

use pumice_base::prelude::*;
use std::borrow::Cow;

/// JSON files above this size are not real pack files.
pub const MAX_JSON: u64 = 32 * 1024 * 1024;

/// Parse strictly first, because almost every file is valid, then with the usual mistakes repaired.
pub fn parse(bytes: &[u8]) -> Result<Value> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if let Ok(v) = serde_json::from_slice(bytes) {
        return Ok(v);
    }
    let cleaned = repair(&decode(bytes));
    // Only the first value counts: the game ignores whatever follows it.
    let mut de = serde_json::Deserializer::from_str(&cleaned);
    Ok(Value::deserialize(&mut de)?)
}

/// UTF-8, or UTF-16 when a Windows editor saved the file that way.
pub fn decode(bytes: &[u8]) -> Cow<'_, str> {
    let wide = |f: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| f(*c)).collect();
        Cow::Owned(String::from_utf16_lossy(&units))
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest),
        _ => String::from_utf8_lossy(bytes),
    }
}

fn repair(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    // A comma is held back until something other than a closing bracket follows it.
    let mut comma = false;
    while let Some(c) = it.next() {
        match c {
            '/' if it.peek() == Some(&'/') => while it.next_if(|c| *c != '\n').is_some() {},
            '#' => while it.next_if(|c| *c != '\n').is_some() {},
            '/' if it.peek() == Some(&'*') => {
                it.next();
                let mut star = false;
                for c in it.by_ref() {
                    if star && c == '/' {
                        break;
                    }
                    star = c == '*';
                }
            }
            c if c.is_whitespace() => out.push(' '),
            ',' => {
                if comma {
                    out.push(',');
                }
                comma = true;
            }
            c => {
                if comma && c != '}' && c != ']' {
                    out.push(',');
                }
                comma = false;
                out.push(c);
                if c == '"' {
                    string(&mut it, &mut out);
                }
            }
        }
    }
    out
}

/// Copy the rest of a string, escaping raw line breaks and tabs.
fn string(it: &mut std::iter::Peekable<std::str::Chars<'_>>, out: &mut String) {
    while let Some(c) = it.next() {
        match c {
            '\\' => match it.next() {
                Some('\'') => out.push('\''),
                Some(e) => out.extend(['\\', e]),
                None => return,
            },
            '"' => {
                out.push('"');
                return;
            }
            c if (c as u32) < 0x20 => {
                let _ = std::fmt::Write::write_fmt(out, format_args!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
}

/// Remove the whitespace of a valid document without touching numbers, key order or duplicates.
/// `None` when the document is not strictly valid, in which case it must be left alone.
pub fn minify(bytes: &[u8]) -> Option<Vec<u8>> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    serde_json::from_slice::<serde::de::IgnoredAny>(bytes).ok()?;
    let mut out = Vec::with_capacity(bytes.len());
    let (mut inside, mut escaped) = (false, false);
    for &b in bytes {
        if inside {
            out.push(b);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                inside = false;
            }
        } else if !matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
            inside = b == b'"';
            out.push(b);
        }
    }
    Some(out)
}

/// ASCII-only JSON text. Old versions of the game read `options.txt` in the system's code page.
pub fn ascii(v: &Value) -> String {
    let mut out = String::new();
    for c in v.to_string().chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("\\u{unit:04x}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_common_mistakes() {
        let text = "\u{feff}{ // pack\n \"a\": [1, 2, /* x, */ ], # old\n \"b\": \"line\nbreak // not a comment, \\\" ok\",\n}\n trailing";
        assert_eq!(parse(text.as_bytes()).unwrap(), json!({"a": [1, 2], "b": "line\nbreak // not a comment, \" ok"}));
        let utf16: Vec<u8> =
            [0xff, 0xfe].into_iter().chain("{\"a\":\"ñ\"}".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(parse(&utf16).unwrap()["a"], "ñ");
        for bad in ["", "{", "{\"a\"", "/*", "\"\\", "{,}"] {
            let _ = parse(bad.as_bytes());
        }
        assert!(parse(b"{\"a\":").is_err());
        assert!(parse("[".repeat(100_000).as_bytes()).is_err(), "deep nesting must not overflow the stack");
    }

    #[test]
    fn minify_keeps_numbers_and_strings() {
        let doc = b"{ \"a\" : 1.0000000000000000001 ,\r\n\t\"b \\\" c\" : [ 1e5, \" x \" ] }";
        assert_eq!(minify(doc).unwrap(), b"{\"a\":1.0000000000000000001,\"b \\\" c\":[1e5,\" x \"]}");
        assert!(minify(b"{ \"a\": 1, }").is_none());
    }

    #[test]
    fn ascii_escapes() {
        assert_eq!(ascii(&json!(["file/§aÑ😀.zip"])), r#"["file/\u00a7a\u00d1\ud83d\ude00.zip"]"#);
    }
}
