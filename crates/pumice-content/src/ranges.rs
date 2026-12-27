//! Version comparison and version ranges, in the two dialects mods use.
//!
//! * Fabric and Quilt: semantic versions with any number of components, and predicates such as
//!   `>=1.20 <1.21`, `~1.20.1`, `^2`, `1.20.x`.
//! * Forge and NeoForge: Maven ranges such as `[47,)`, `(,1.0],[2.0,)`.
//!
//! Every check returns `Option<bool>`. `None` means "cannot tell", and callers stay silent then: a
//! false alarm about a working mod is worse than a missed one.

use std::cmp::Ordering;

/// A Fabric semantic version. Build metadata is ignored, as the loader does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    parts: Vec<u64>,
    pre: Option<String>,
}

impl SemVer {
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let s = s.split('+').next()?;
        let (core, pre) = match s.split_once('-') {
            Some((c, p)) => (c, Some(p.to_string())),
            None => (s, None),
        };
        let parts = core.split('.').map(|p| p.parse::<u64>().ok()).collect::<Option<Vec<_>>>()?;
        Some(Self { parts, pre })
    }

    fn part(&self, i: usize) -> u64 {
        self.parts.get(i).copied().unwrap_or(0)
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, o: &Self) -> Ordering {
        for i in 0..self.parts.len().max(o.parts.len()) {
            match self.part(i).cmp(&o.part(i)) {
                Ordering::Equal => {}
                x => return x,
            }
        }
        match (&self.pre, &o.pre) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Greater,
            (Some(_), None) => Ordering::Less,
            (Some(a), Some(b)) => cmp_pre(a, b),
        }
    }
}

fn cmp_pre(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.split('.').filter(|s| !s.is_empty()), b.split('.').filter(|s| !s.is_empty()));
    loop {
        return match (a.next(), b.next()) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (Some(x), Some(y)) => match (x.parse::<u64>(), y.parse::<u64>()) {
                (Ok(x), Ok(y)) if x == y => continue,
                (Ok(x), Ok(y)) => x.cmp(&y),
                (Ok(_), Err(_)) => Ordering::Less,
                (Err(_), Ok(_)) => Ordering::Greater,
                _ if x == y => continue,
                _ => x.cmp(y),
            },
        };
    }
}

/// Which rules a range is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Dialect {
    #[default]
    Fabric,
    /// Like Fabric, but a bare version means "this or a compatible newer one".
    Quilt,
    Maven,
}

/// Does `version` satisfy at least one of `ranges`? No ranges means "any version".
pub fn satisfies(dialect: Dialect, version: &str, ranges: &[String]) -> Option<bool> {
    if ranges.is_empty() {
        return Some(true);
    }
    let mut unsure = false;
    for r in ranges {
        let one = match dialect {
            Dialect::Maven => maven(version, r),
            d => predicate(version, r, d == Dialect::Quilt),
        };
        match one {
            Some(true) => return Some(true),
            Some(false) => {}
            None => unsure = true,
        }
    }
    if unsure { None } else { Some(false) }
}

/// All space-separated terms must hold.
fn predicate(version: &str, range: &str, bare_is_caret: bool) -> Option<bool> {
    let mut unsure = false;
    for term in range.split([' ', ',']).filter(|t| !t.is_empty()) {
        match predicate_term(version, term, bare_is_caret) {
            Some(true) => {}
            Some(false) => return Some(false),
            None => unsure = true,
        }
    }
    if unsure { None } else { Some(true) }
}

fn predicate_term(version: &str, term: &str, bare_is_caret: bool) -> Option<bool> {
    let (op, want) = [">=", "<=", ">", "<", "=", "~", "^"]
        .iter()
        .find_map(|op| term.strip_prefix(op).map(|r| (*op, r)))
        .unwrap_or((if bare_is_caret { "^" } else { "=" }, term));
    if matches!(want, "*" | "x" | "X" | "") {
        return Some(true);
    }
    let have = SemVer::parse(version);

    // Wildcards: `1.20.x` is the range from 1.20 to just before 1.21.
    let numbers = want.split(['-', '+']).next().unwrap_or(want);
    let pieces: Vec<&str> = numbers.split('.').collect();
    if let Some(i) = pieces.iter().position(|p| matches!(*p, "x" | "X" | "*")) {
        let prefix = pieces[..i].iter().map(|p| p.parse::<u64>().ok()).collect::<Option<Vec<_>>>()?;
        let have = have?;
        let same = prefix.iter().enumerate().all(|(n, p)| have.part(n) == *p);
        return Some(match op {
            ">=" | ">" | "<" | "<=" => {
                let base = SemVer { parts: prefix, pre: None };
                let ord = have.cmp(&base);
                match op {
                    ">=" => same || ord.is_ge(),
                    ">" => !same && ord.is_gt(),
                    "<" => !same && ord.is_lt(),
                    _ => same || ord.is_le(),
                }
            }
            _ => same,
        });
    }

    let (Some(have), Some(want_v)) = (have, SemVer::parse(want)) else {
        // Without numbers only equality means anything.
        return match op {
            "=" => Some(version == want),
            _ if version == want => Some(true),
            _ => None,
        };
    };
    let ord = have.cmp(&want_v);
    Some(match op {
        ">=" => ord.is_ge(),
        "<=" => ord.is_le(),
        ">" => ord.is_gt(),
        "<" => ord.is_lt(),
        "~" => ord.is_ge() && have.part(0) == want_v.part(0) && have.part(1) == want_v.part(1),
        "^" => ord.is_ge() && have.part(0) == want_v.part(0),
        _ => ord.is_eq(),
    })
}

/// Snapshots and pre-releases carry names no range can be compared with; loaders rewrite them, and
/// so do we. `1.21-pre1` becomes `1.21-beta.1`, `1.21-rc1` becomes `1.21-rc.1`.
pub fn normal_mc(version: &str) -> String {
    let v = version.trim();
    for (from, to) in [("-pre", "-beta."), (" Pre-Release ", "-beta."), ("-rc", "-rc."), ("-snapshot-", "-alpha.")] {
        if let Some((base, n)) = v.split_once(from) {
            return format!("{base}{to}{}", n.trim_start_matches(['-', '.']));
        }
    }
    v.to_string()
}

// ---------------------------------------------------------------- Maven

#[derive(Debug, Clone, PartialEq, Eq)]
struct Token {
    /// `.` before a part, or `-` before a part and at every letter/digit change.
    dot: bool,
    text: String,
}

fn tokens(v: &str) -> Vec<Token> {
    let lower = v.trim().to_ascii_lowercase();
    let mut out: Vec<Token> = Vec::new();
    let mut cur = String::new();
    let mut dot = false;
    let push = |out: &mut Vec<Token>, dot: bool, cur: &mut String| {
        let t = std::mem::take(cur);
        let text = if t.is_empty() {
            "0".to_string()
        } else if t.bytes().all(|b| b.is_ascii_digit()) {
            let t = t.trim_start_matches('0');
            if t.is_empty() { "0".into() } else { t.to_string() }
        } else {
            match t.as_str() {
                "cr" => "rc".into(),
                "ga" | "final" | "release" => String::new(),
                _ => t,
            }
        };
        out.push(Token { dot, text });
    };
    for c in lower.chars() {
        match c {
            '.' | '-' | '_' | '+' => {
                push(&mut out, dot, &mut cur);
                dot = c == '.';
            }
            c => {
                let change = cur.chars().last().is_some_and(|p| p.is_ascii_digit() != c.is_ascii_digit());
                if change {
                    // `1.0a1` abbreviates alpha, beta and milestone in front of a digit.
                    if c.is_ascii_digit() {
                        cur = match cur.as_str() {
                            "a" => "alpha".into(),
                            "b" => "beta".into(),
                            "m" => "milestone".into(),
                            _ => cur,
                        };
                    }
                    push(&mut out, dot, &mut cur);
                    dot = false;
                }
                cur.push(c);
            }
        }
    }
    push(&mut out, dot, &mut cur);

    // Trailing zeros mean nothing, at the end and before every hyphen: 1.0.0-rc equals 1-rc.
    let mut i = out.len();
    while i > 1 {
        let boundary = i == out.len() || !out[i].dot;
        if boundary && null(&out[i - 1].text) {
            out.remove(i - 1);
        }
        i -= 1;
    }
    out
}

fn null(t: &str) -> bool {
    t.is_empty() || t == "0"
}

fn rank(t: &Token) -> (u8, u8) {
    // Letters sort below numbers; "-1" sorts below ".1".
    if t.text.starts_with(|c: char| c.is_ascii_digit()) {
        return (if t.dot { 2 } else { 1 }, 0);
    }
    let q = match t.text.as_str() {
        "alpha" => 0,
        "beta" => 1,
        "milestone" => 2,
        "rc" => 3,
        "snapshot" => 4,
        "" => 5,
        "sp" => 6,
        _ => 7,
    };
    (0, q)
}

/// Order of Maven's `ComparableVersion`.
pub fn cmp_maven(a: &str, b: &str) -> Ordering {
    let (a, b) = (tokens(a), tokens(b));
    for i in 0..a.len().max(b.len()) {
        // A missing part counts as the neutral value of the same shape as the other side.
        let pad = |o: &Token| Token {
            dot: o.dot,
            text: if o.text.starts_with(|c: char| c.is_ascii_digit()) { "0".into() } else { String::new() },
        };
        let (x, y) = match (a.get(i), b.get(i)) {
            (Some(x), Some(y)) => (x.clone(), y.clone()),
            (Some(x), None) => (x.clone(), pad(x)),
            (None, Some(y)) => (pad(y), y.clone()),
            (None, None) => return Ordering::Equal,
        };
        let (rx, ry) = (rank(&x), rank(&y));
        let ord = rx.cmp(&ry).then_with(|| match rx.0 {
            0 if rx.1 == 7 => x.text.cmp(&y.text),
            0 => Ordering::Equal,
            // Longer digit strings are larger; avoids overflow on dates and hashes.
            _ => x.text.len().cmp(&y.text.len()).then_with(|| x.text.cmp(&y.text)),
        });
        if ord != Ordering::Equal {
            return ord;
        }
    }
    Ordering::Equal
}

/// A Maven range. A version without brackets is only a recommendation and accepts everything.
fn maven(version: &str, spec: &str) -> Option<bool> {
    let spec = spec.trim();
    if version.is_empty() || version.contains("${") || spec.contains("${") {
        return None;
    }
    if !spec.starts_with(['[', '(']) {
        return Some(true);
    }
    let mut rest = spec;
    while let Some(open) = rest.chars().next().filter(|c| matches!(c, '[' | '(')) {
        let end = rest.find([']', ')'])?;
        let body = &rest[1..end];
        let close = rest[end..].chars().next()?;
        let ok = match body.split_once(',') {
            None => cmp_maven(version, body.trim()).is_eq(),
            Some((lo, hi)) => {
                let (lo, hi) = (lo.trim(), hi.trim());
                let above = lo.is_empty() || {
                    let o = cmp_maven(version, lo);
                    if open == '[' { o.is_ge() } else { o.is_gt() }
                };
                let below = hi.is_empty() || {
                    let o = cmp_maven(version, hi);
                    if close == ']' { o.is_le() } else { o.is_lt() }
                };
                above && below
            }
        };
        if ok {
            return Some(true);
        }
        rest = rest[end + 1..].trim_start_matches([',', ' ']);
    }
    Some(false)
}

/// Best-effort order for version strings of unknown style, newest last.
pub fn cmp_any(a: &str, b: &str) -> Ordering {
    match (SemVer::parse(a), SemVer::parse(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        _ => cmp_maven(a, b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fab(v: &str, r: &str) -> Option<bool> {
        satisfies(Dialect::Fabric, v, &[r.to_string()])
    }
    fn mvn(v: &str, r: &str) -> Option<bool> {
        satisfies(Dialect::Maven, v, &[r.to_string()])
    }

    #[test]
    fn fabric_predicates() {
        for (v, r, want) in [
            ("1.20.1", ">=1.20 <1.21", true),
            ("1.21", ">=1.20 <1.21", false),
            ("1.21-beta.1", "<1.21", true),
            ("1.21-beta.1", "<1.21-", false),
            ("1.21-beta.1", ">=1.21-", true),
            ("1.20.4", "1.20.x", true),
            ("1.21", "1.20.x", false),
            ("1.20", "~1.20", true),
            ("1.20.6", "~1.20.1", true),
            ("1.21", "~1.20.1", false),
            ("2.9", "^2.1.0", true),
            ("3.0", "^2.1.0", false),
            ("2.0", "^2.1.0", false),
            ("0.92.2+1.20.1", ">=0.92.0", true),
            ("1.0", "1.0.0", true),
            ("1.0.1", "1.0.0", false),
            ("26.4.1", ">=26.4", true),
            ("anything", "*", true),
            ("1.0.0-rc.2", ">1.0.0-rc.1", true),
            ("1.0.0-rc.10", ">1.0.0-rc.9", true),
            ("1.0.0-1", "<1.0.0-alpha", true),
        ] {
            assert_eq!(fab(v, r), Some(want), "{v} in {r}");
        }
        assert_eq!(fab("weird", ">=1"), None);
        assert_eq!(fab("weird", "weird"), Some(true));
        assert_eq!(satisfies(Dialect::Fabric, "1.5", &["1.4".into(), "1.5.x".into()]), Some(true));
        assert_eq!(satisfies(Dialect::Quilt, "1.5", &["1.4".into()]), Some(true));
    }

    #[test]
    fn maven_order() {
        let sorted =
            ["1-alpha", "1-beta-1", "1-milestone1", "1-rc1", "1-snapshot", "1", "1-sp", "1-foo", "1-1", "1.0.1", "1.1", "1.10", "2"];
        for w in sorted.windows(2) {
            assert_eq!(cmp_maven(w[0], w[1]), Ordering::Less, "{} < {}", w[0], w[1]);
            assert_eq!(cmp_maven(w[1], w[0]), Ordering::Greater);
        }
        for (a, b) in [("1.0.0", "1"), ("1.0-ga", "1"), ("1.0.0-rc1", "1-cr1"), ("1a1", "1-alpha-1"), ("1.0-0", "1")] {
            assert_eq!(cmp_maven(a, b), Ordering::Equal, "{a} = {b}");
        }
    }

    #[test]
    fn maven_ranges() {
        for (v, r, want) in [
            ("47.2.0", "[47,)", true),
            ("46.9", "[47,)", false),
            ("1.20.1", "[1.20,1.21)", true),
            ("1.21", "[1.20,1.21)", false),
            ("1.21", "[1.20,1.21]", true),
            ("1.0", "[1.0]", true),
            ("1.1", "[1.0]", false),
            ("3", "(,1.0],[2.0,)", true),
            ("1.5", "(,1.0],[2.0,)", false),
            ("1.5", "1.0", true),
            ("0.5", "1.0", true),
            ("5", "", true),
        ] {
            assert_eq!(mvn(v, r), Some(want), "{v} in {r}");
        }
        assert_eq!(mvn("${file.jarVersion}", "[1,)"), None);
        assert_eq!(mvn("1", "[1,"), None);
    }

    #[test]
    fn minecraft_names() {
        assert_eq!(normal_mc("1.21-pre2"), "1.21-beta.2");
        assert_eq!(normal_mc("1.21-rc1"), "1.21-rc.1");
        assert_eq!(normal_mc("26.4.1"), "26.4.1");
    }
}
