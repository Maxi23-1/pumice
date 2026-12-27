//! The `resourcePacks` line of `options.txt`. Nothing else in the file is touched.

use crate::lenient;
use pumice_base::prelude::*;

const KEY: &[u8] = b"resourcePacks:";
/// Packs in the folder are written as `file/<name>` since 1.13 (format 4).
const PREFIX_SINCE: u32 = 4;

/// Active packs, lowest priority first as in the file. Empty when the game never wrote it.
pub fn active(options: &[u8]) -> Vec<String> {
    line(options)
        .and_then(|(from, to)| lenient::parse(&options[from..to]).ok())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// Range of the value of the key.
fn line(options: &[u8]) -> Option<(usize, usize)> {
    let mut start = 0;
    for l in options.split_inclusive(|b| *b == b'\n') {
        if l.starts_with(KEY) {
            let end = l.iter().rposition(|b| !matches!(b, b'\n' | b'\r')).map_or(0, |i| i + 1);
            return Some((start + KEY.len(), start + end.max(KEY.len())));
        }
        start += l.len();
    }
    None
}

/// File name of a pack from the `resourcepacks` folder. `None` for built-in packs and those of mods.
pub fn file_name(id: &str, major: u32) -> Option<&str> {
    match id.strip_prefix("file/") {
        Some(name) => Some(name),
        None if major < PREFIX_SINCE && id != "vanilla" => Some(id),
        None => None,
    }
}

/// Put `enable` where the highest of `disable` was, or on top, and remove `disable`.
pub fn enable(options: &[u8], major: u32, enable: &str, disable: &[String]) -> Vec<u8> {
    let id = if major < PREFIX_SINCE { enable.to_string() } else { format!("file/{enable}") };
    let current = active(options);
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let mut next: Vec<String> = Vec::with_capacity(current.len() + 1);
    let mut place = None;
    for old in current {
        let name = file_name(&old, major).unwrap_or("").to_string();
        let gone = !name.is_empty() && (same(&name, enable) || disable.iter().any(|d| same(d, &name)));
        if gone {
            place = Some(next.len());
        } else {
            next.push(old);
        }
    }
    if next.is_empty() && major >= PREFIX_SINCE {
        next.push("vanilla".into());
        place = None;
    }
    next.insert(place.unwrap_or(next.len()), id);

    let value = lenient::ascii(&json!(next)).into_bytes();
    let mut out = Vec::with_capacity(options.len() + value.len() + 32);
    match line(options) {
        Some((from, to)) => {
            out.extend_from_slice(&options[..from]);
            out.extend_from_slice(&value);
            out.extend_from_slice(&options[to..]);
        }
        None => {
            out.extend_from_slice(options);
            let eol: &[u8] = if options.windows(2).any(|w| w == b"\r\n") { b"\r\n" } else { b"\n" };
            if !options.is_empty() && !options.ends_with(b"\n") {
                out.extend_from_slice(eol);
            }
            out.extend_from_slice(KEY);
            out.extend_from_slice(&value);
            out.extend_from_slice(eol);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_key_changes() {
        let before = b"version:3955\r\nfov:0.5\r\nresourcePacks:[\"vanilla\",\"fabric\",\"file/A.zip\",\"file/\\u00a7lB.zip\",\"file/C.zip\"]\r\nincompatibleResourcePacks:[\"file/A.zip\"]\r\nlang:es_es\xff\r\n";
        assert_eq!(active(before), ["vanilla", "fabric", "file/A.zip", "file/§lB.zip", "file/C.zip"]);
        let after = enable(before, 46, "Mix ñ.zip", &["a.zip".into(), "§lB.zip".into()]);
        let expected = b"version:3955\r\nfov:0.5\r\nresourcePacks:[\"vanilla\",\"fabric\",\"file/Mix \\u00f1.zip\",\"file/C.zip\"]\r\nincompatibleResourcePacks:[\"file/A.zip\"]\r\nlang:es_es\xff\r\n";
        assert_eq!(String::from_utf8_lossy(&after), String::from_utf8_lossy(expected));
        assert_eq!(enable(&after, 46, "Mix ñ.zip", &[]), after, "enabling twice changes nothing");
    }

    #[test]
    fn missing_file_or_key() {
        assert_eq!(enable(b"", 46, "M.zip", &[]), b"resourcePacks:[\"vanilla\",\"file/M.zip\"]\n");
        assert_eq!(enable(b"fov:1", 3, "M.zip", &[]), b"fov:1\nresourcePacks:[\"M.zip\"]\n");
        assert_eq!(enable(b"resourcePacks:\nx:1\n", 3, "M.zip", &[]), b"resourcePacks:[\"M.zip\"]\nx:1\n");
        assert_eq!(
            enable(b"resourcePacks:[\"A.zip\",\"B.zip\"]", 1, "M.zip", &["B.zip".into()]),
            b"resourcePacks:[\"A.zip\",\"M.zip\"]"
        );
        assert_eq!(file_name("programmer_art", 46), None);
    }
}
