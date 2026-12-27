//! Differences between two versions of a text file: by setting when the format is known, by line
//! otherwise. The same line blocks drive three-way merges and the search inside a guilty file.

use pumice_base::prelude::*;
use std::collections::BTreeMap;
use std::ops::Range;

/// Files larger than this are only compared by hash.
pub const MAX_BYTES: u64 = 512 * 1024;
/// Cells of the comparison table; two files of 2000 different lines fit.
const MAX_CELLS: usize = 4_000_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct KeyChange {
    /// Dotted path of the setting, such as `render.shadows.distance`.
    pub key: String,
    /// Null when the setting was not there.
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LineOp {
    Same,
    Added,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LineChange {
    pub op: LineOp,
    /// Line number in the new file, or in the old one for removed lines. Starts at 1.
    pub line: u32,
    pub text: String,
}

/// How a text file changed. Settings when the format is understood, lines otherwise.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TextChange {
    pub keys: Vec<KeyChange>,
    pub lines: Vec<LineChange>,
    /// There is more than what is listed.
    pub truncated: bool,
}

/// Lines `a` of the old text became lines `b` of the new one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hunk {
    pub a: Range<usize>,
    pub b: Range<usize>,
}

pub fn lines(s: &str) -> Vec<&str> {
    s.split_inclusive('\n').collect()
}

/// Text if the bytes look like text of a reasonable size.
pub fn as_text(bytes: Vec<u8>) -> Option<String> {
    (bytes.len() as u64 <= MAX_BYTES && !bytes.contains(&0)).then(|| String::from_utf8(bytes).ok()).flatten()
}

pub fn hunks(a: &[&str], b: &[&str]) -> Vec<Hunk> {
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    let whole = Hunk { a: start..start + ma.len(), b: start..start + mb.len() };
    if ma.is_empty() && mb.is_empty() {
        return vec![];
    }
    if ma.is_empty() || mb.is_empty() || (ma.len() + 1) * (mb.len() + 1) > MAX_CELLS {
        return vec![whole];
    }
    // Longest common subsequence, from the end so that the walk below goes forwards.
    let w = mb.len() + 1;
    let mut t = vec![0u32; (ma.len() + 1) * w];
    for i in (0..ma.len()).rev() {
        for j in (0..mb.len()).rev() {
            t[i * w + j] = if ma[i] == mb[j] { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out: Vec<Hunk> = vec![];
    while i < ma.len() || j < mb.len() {
        let (i0, j0) = (i, j);
        while (i < ma.len() || j < mb.len()) && !(i < ma.len() && j < mb.len() && ma[i] == mb[j]) {
            if j == mb.len() || i < ma.len() && t[(i + 1) * w + j] >= t[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
        if i > i0 || j > j0 {
            out.push(Hunk { a: start + i0..start + i, b: start + j0..start + j });
        }
        while i < ma.len() && j < mb.len() && ma[i] == mb[j] {
            i += 1;
            j += 1;
        }
    }
    out
}

/// The old text with only some of the changes made.
pub fn apply(a: &[&str], b: &[&str], all: &[Hunk], chosen: impl Fn(usize) -> bool) -> String {
    let mut out = String::new();
    let mut at = 0;
    for (n, h) in all.iter().enumerate() {
        out.extend(a[at..h.a.start].iter().copied());
        if chosen(n) {
            out.extend(b[h.b.clone()].iter().copied())
        } else {
            out.extend(a[h.a.clone()].iter().copied())
        }
        at = h.a.end;
    }
    out.extend(a[at..].iter().copied());
    out
}

/// Result of [`merge3`].
#[derive(Debug, Clone, PartialEq)]
pub struct Merged {
    pub text: String,
    /// Places changed on both sides in different ways; the winner's version is in `text`.
    pub conflicts: usize,
}

/// Join two sets of changes made to the same `base`. Where both touched the same lines, `winner`
/// decides.
pub fn merge3(base: &str, winner: &str, other: &str) -> Merged {
    let (o, w, t) = (lines(base), lines(winner), lines(other));
    let (hw, ht) = (hunks(&o, &w), hunks(&o, &t));
    let touches = |x: &Hunk, y: &Hunk| x.a.start <= y.a.end && y.a.start <= x.a.end;
    let mut conflicts = 0;
    let mut all: Vec<(&Hunk, &[&str])> = hw.iter().map(|h| (h, &w[h.b.clone()])).collect();
    for h in &ht {
        let clash: Vec<&Hunk> = hw.iter().filter(|x| touches(x, h)).collect();
        if clash.is_empty() {
            all.push((h, &t[h.b.clone()]));
        } else if !clash.iter().any(|x| x.a == h.a && w[x.b.clone()] == t[h.b.clone()]) {
            conflicts += 1;
        }
    }
    all.sort_by_key(|(h, _)| h.a.start);
    let mut text = String::new();
    let mut at = 0;
    for (h, new) in all {
        text.extend(o[at..h.a.start].iter().copied());
        text.extend(new.iter().copied());
        at = h.a.end;
    }
    text.extend(o[at..].iter().copied());
    Merged { text, conflicts }
}

/// Settings of a file as `path -> value`, when its format is understood.
pub fn settings(path: &str, text: &str) -> Option<BTreeMap<String, String>> {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let mut out = BTreeMap::new();
    match name.rsplit_once('.').map_or("", |(_, e)| e) {
        "json" | "json5" | "mcmeta" => flatten("", &serde_json::from_str(text).ok()?, &mut out),
        "toml" => flatten("", &serde_json::to_value(text.parse::<toml::Table>().ok()?).ok()?, &mut out),
        "txt" | "properties" | "cfg" | "ini" | "conf" => pairs(text, &mut out),
        _ => return None,
    }
    Some(out)
}

pub fn flatten(prefix: &str, v: &Value, out: &mut BTreeMap<String, String>) {
    let join = |k: &str| if prefix.is_empty() { k.to_string() } else { format!("{prefix}.{k}") };
    match v {
        Value::Object(m) if !m.is_empty() => m.iter().for_each(|(k, v)| flatten(&join(k), v, out)),
        // Lists of plain values read best as one setting; lists of objects do not.
        Value::Array(a) if a.iter().any(|x| x.is_object() || x.is_array()) => {
            a.iter().enumerate().for_each(|(i, v)| flatten(&join(&i.to_string()), v, out));
        }
        Value::String(s) => drop(out.insert(prefix.to_string(), s.clone())),
        other => drop(out.insert(prefix.to_string(), other.to_string())),
    }
}

/// `key=value` and `key:value` lines, `[section]` headings and the `name { }` blocks of old Forge.
fn pairs(text: &str, out: &mut BTreeMap<String, String>) {
    let mut stack: Vec<String> = vec![];
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with(['#', ';']) || l.starts_with("//") {
            continue;
        }
        if let Some(s) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            stack = vec![s.to_string()];
        } else if let Some(s) = l.strip_suffix('{') {
            stack.push(s.trim().trim_matches('"').to_string());
        } else if l == "}" {
            stack.pop();
        } else if let Some((k, v)) = split_pair(l) {
            let mut key = stack.join(".");
            if !key.is_empty() {
                key.push('.');
            }
            key.push_str(k.trim());
            out.insert(key, v.trim().to_string());
        }
    }
}

/// Forge writes `B:"name"=value`; the game writes `key_key.jump:key.keyboard.space`.
fn split_pair(l: &str) -> Option<(&str, &str)> {
    let l = if l.as_bytes().get(1) == Some(&b':') && l.contains('=') { &l[2..] } else { l };
    l.split_once('=').filter(|(k, _)| !k.contains(':')).or_else(|| l.split_once(':')).or_else(|| l.split_once('='))
}

/// Compare for people. `limit` caps settings and lines.
pub fn compare(path: &str, before: &str, after: &str, limit: usize) -> TextChange {
    let mut out = TextChange::default();
    if let (Some(a), Some(b)) = (settings(path, before), settings(path, after)) {
        for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
            let (x, y) = (a.get(k), b.get(k));
            if x != y {
                out.keys.push(KeyChange { key: k.clone(), before: x.cloned(), after: y.cloned() });
            }
        }
    }
    if out.keys.is_empty() {
        let (a, b) = (lines(before), lines(after));
        let show = |op, n: usize, t: &str| LineChange { op, line: n as u32 + 1, text: t.trim_end_matches(['\n', '\r']).to_string() };
        for h in hunks(&a, &b) {
            // Two lines of context say where the change is.
            out.lines.extend((h.b.start.saturating_sub(2)..h.b.start).map(|i| show(LineOp::Same, i, b[i])));
            out.lines.extend(h.a.clone().map(|i| show(LineOp::Removed, i, a[i])));
            out.lines.extend(h.b.clone().map(|i| show(LineOp::Added, i, b[i])));
            if out.lines.len() > limit {
                break;
            }
        }
    }
    out.truncated = out.keys.len() > limit || out.lines.len() > limit;
    out.keys.truncate(limit);
    out.lines.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunks_apply_one_by_one() {
        let a = lines("one\ntwo\nthree\nfour\nfive\n");
        let b = lines("one\n2\nthree\nfour\nfour and a half\nfive\n");
        let h = hunks(&a, &b);
        assert_eq!(h.len(), 2);
        assert_eq!(apply(&a, &b, &h, |_| true), b.concat());
        assert_eq!(apply(&a, &b, &h, |_| false), a.concat());
        assert_eq!(apply(&a, &b, &h, |i| i == 0), "one\n2\nthree\nfour\nfive\n");
    }

    #[test]
    fn three_way() {
        let base = "a=1\n\nb=2\n\nc=3\n";
        let m = merge3(base, "a=9\n\nb=2\n\nc=3\n", "a=1\n\nb=2\n\nc=4\n");
        assert_eq!(m, Merged { text: "a=9\n\nb=2\n\nc=4\n".into(), conflicts: 0 });
        let m = merge3(base, "a=9\n\nb=2\n\nc=3\n", "a=8\n\nb=2\n\nc=4\n");
        assert_eq!(m, Merged { text: "a=9\n\nb=2\n\nc=4\n".into(), conflicts: 1 });
        let m = merge3(base, "a=9\n\nb=2\n\nc=3\n", "a=9\n\nb=2\n\nc=3\n");
        assert_eq!(m.conflicts, 0, "the same change on both sides is not a conflict");
    }

    #[test]
    fn formats() {
        let k = |p: &str, a: &str, b: &str| compare(p, a, b, 10).keys.into_iter().map(|c| (c.key, c.before, c.after)).collect::<Vec<_>>();
        let s = |x: &str| Some(x.to_string());
        assert_eq!(k("config/a.toml", "[r]\nx = 1\n", "[r]\nx = 2 # c\n"), [("r.x".into(), s("1"), s("2"))]);
        assert_eq!(k("config/a.json", r#"{"a":{"b":true}}"#, r#"{"a":{"b":true,"c":[1,2]}}"#), [("a.c".into(), None, s("[1,2]"))]);
        assert_eq!(
            k("options.txt", "fov:0.0\nkey_key.jump:key.keyboard.space\n", "fov:0.5\nkey_key.jump:key.keyboard.space\n"),
            [("fov".into(), s("0.0"), s("0.5"))]
        );
        assert_eq!(k("config/f.cfg", "general {\n  B:\"on\"=true\n}\n", "general {\n  B:\"on\"=false\n}\n").len(), 1);
        assert_eq!(k("config/iris.properties", "shaderPack=a:b.zip\n", "shaderPack=\n"), [("shaderPack".into(), s("a:b.zip"), s(""))]);
        let c = compare("config/a.toml", "x = 1\n", "# note\nx = 1\n", 10);
        assert!(c.keys.is_empty() && c.lines.iter().any(|l| l.op == LineOp::Added && l.text == "# note"));
    }

    #[test]
    fn long_files_do_not_explode() {
        let a: String = (0..5000).map(|i| format!("{i}\n")).collect();
        let b: String = (0..5000).map(|i| format!("{}\n", i * 2 + 1)).collect();
        assert_eq!(hunks(&lines(&a), &lines(&b)).len(), 1);
        assert!(compare("x.bin", &a, &b, 100).truncated);
    }
}
