//! Resource pack formats and the game versions that use them.
//!
//! The table is data (`data/formats.tsv`). Two things extend it without a new release of the
//! launcher: the client jar of an installed version, which states its own format, and
//! `respack-formats.json` in the data folder (`{"26.5": [110, 0]}`).

use pumice_base::prelude::*;
use serde::de::Error as _;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::LazyLock;

/// From this major version on, packs declare `min_format` and `max_format` (25w31a, 1.21.9).
pub const NEW_STYLE: u32 = 65;
/// Packs that support formats on both sides of [`NEW_STYLE`] may not go below this one.
pub const MULTI_VERSION_FLOOR: u32 = 15;
/// "Any minor version", the value the game itself uses.
pub const ANY_MINOR: u32 = i32::MAX as u32;

/// A resource pack format. Minor versions exist since format 65.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PackFormat")]
pub struct Format {
    pub major: u32,
    #[serde(default)]
    pub minor: u32,
}

impl Format {
    pub const fn new(major: u32, minor: u32) -> Self {
        Self { major, minor }
    }

    /// The smallest format after this one.
    pub fn successor(self) -> Self {
        if self.minor >= ANY_MINOR {
            Self::new(self.major.saturating_add(1), 0)
        } else {
            Self::new(self.major, self.minor + 1)
        }
    }

    /// The biggest format before this one.
    pub fn predecessor(self) -> Self {
        if self.minor == 0 {
            Self::new(self.major.saturating_sub(1), ANY_MINOR)
        } else {
            Self::new(self.major, self.minor - 1)
        }
    }
}

impl std::fmt::Display for Format {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.minor == 0 || self.minor >= ANY_MINOR {
            write!(f, "{}", self.major)
        } else {
            write!(f, "{}.{}", self.major, self.minor)
        }
    }
}

/// Inclusive range of formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "PackFormatRange")]
pub struct FormatRange {
    pub min: Format,
    /// A minor version of 2147483647 means "any minor version".
    pub max: Format,
}

impl FormatRange {
    /// One major version, whatever the minor one is.
    pub fn major(major: u32) -> Self {
        Self::majors(major, major)
    }

    pub fn majors(min: u32, max: u32) -> Self {
        Self { min: Format::new(min, 0), max: Format::new(max, ANY_MINOR) }
    }

    pub fn contains(&self, f: Format) -> bool {
        self.min <= f && f <= self.max
    }

    pub fn is_single_major(&self) -> bool {
        self.min.major == self.max.major
    }
}

/// How a pack relates to a version of the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "PackCompat")]
pub enum Compat {
    Compatible,
    /// Made for an older version of the game.
    TooOld,
    /// Made for a newer version of the game.
    TooNew,
    /// The game rejects the version information of the pack.
    Rejected,
    /// The pack does not say.
    Unknown,
}

struct Row {
    version: &'static str,
    format: Format,
}

static TABLE: LazyLock<Vec<Row>> = LazyLock::new(|| {
    include_str!("../data/formats.tsv")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .filter_map(|l| {
            let mut f = l.split('\t');
            let version = f.next()?;
            Some(Row { version, format: Format::new(f.next()?.parse().ok()?, f.next()?.parse().ok()?) })
        })
        .collect()
});

/// The format of a game version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lookup {
    pub format: Format,
    /// The version is not in the table: this is the format of the closest older one.
    pub guessed: bool,
}

/// Look a version up in the built-in table only.
pub fn lookup(version: &str) -> Option<Lookup> {
    let exact = |v: &str| TABLE.iter().find(|r| r.version == v).map(|r| Lookup { format: r.format, guessed: false });
    if let Some(hit) = exact(version) {
        return Some(hit);
    }
    if let Some(week) = weekly(version) {
        return TABLE
            .iter()
            .filter_map(|r| Some((weekly(r.version)?, r.format)))
            .filter(|(w, _)| *w <= week)
            .max_by_key(|(w, _)| *w)
            .map(|(_, format)| Lookup { format, guessed: false });
    }
    if let Some((base, n)) = version.split_once("-snapshot-") {
        let n: u32 = n.parse().ok()?;
        let hit = TABLE
            .iter()
            .filter_map(|r| {
                let (b, m) = r.version.split_once("-snapshot-")?;
                Some((b, m.parse::<u32>().ok()?, r.format))
            })
            .filter(|(b, m, _)| *b == base && *m <= n)
            .max_by_key(|(_, m, _)| *m);
        return match hit {
            Some((_, _, format)) => Some(Lookup { format, guessed: false }),
            None => nearest(base),
        };
    }
    let base = release_part(version);
    // Pre-releases carry the format of the release they lead to, with rare exceptions.
    exact(base).or_else(|| nearest(base))
}

/// Closest older release, for versions newer than the table.
fn nearest(version: &str) -> Option<Lookup> {
    let wanted = numbers(version)?;
    TABLE
        .iter()
        .filter_map(|r| Some((numbers(r.version)?, r.format)))
        .filter(|(v, _)| *v <= wanted)
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, format)| Lookup { format, guessed: true })
}

fn release_part(version: &str) -> &str {
    let end =
        ["-pre", "-rc", " Pre-", " Release"].iter().filter_map(|p| version.find(p)).min().unwrap_or(version.len());
    &version[..end]
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|p| p.parse().ok()).collect()
}

/// `25w31a` as a sortable value.
fn weekly(version: &str) -> Option<(u32, u32, u8)> {
    let b = version.as_bytes();
    if b.len() != 6 || b[2] != b'w' || !b[5].is_ascii_alphabetic() {
        return None;
    }
    Some((version.get(..2)?.parse().ok()?, version.get(3..5)?.parse().ok()?, b[5]))
}

/// Values learnt while running, so that a jar is opened once.
#[derive(Default)]
struct Learnt(parking_lot::Mutex<HashMap<String, Lookup>>);

/// The format of a version: the installed client jar first, then the user's file, then the table.
/// Blocking.
pub fn format_of(ctx: &Ctx, version: &str) -> Result<Lookup> {
    let learnt = ctx.ext::<Learnt>();
    if let Some(hit) = learnt.0.lock().get(version) {
        return Ok(*hit);
    }
    let table = lookup(version);
    let certain = table.is_some_and(|l| !l.guessed) && TABLE.iter().any(|r| r.version == version);
    let hit = if certain { table } else { user_format(ctx, version).or_else(|| jar_format(ctx, version)).or(table) };
    let hit = hit.ok_or_else(|| {
        Error::unsupported(format!("Minecraft {version} does not use resource packs"))
            .hint("Resource packs exist since 1.6.1. Older versions use texture packs.")
    })?;
    if !hit.guessed {
        learnt.0.lock().insert(version.to_string(), hit);
    }
    Ok(hit)
}

fn user_format(ctx: &Ctx, version: &str) -> Option<Lookup> {
    let map: HashMap<String, Loose> = match fsx::read_json_opt(&ctx.paths.root().join("respack-formats.json")) {
        Ok(m) => m?,
        Err(e) => {
            tracing::warn!("ignoring respack-formats.json: {e}");
            return None;
        }
    };
    map.get(version).map(|l| Lookup { format: l.0, guessed: false })
}

/// Where the client jar of a version lives once it is installed.
pub(crate) fn client_jar(ctx: &Ctx, version: &str) -> Option<PathBuf> {
    let dir = fsx::safe_join(&ctx.paths.versions(), version).ok()?;
    let jar = dir.join(format!("{version}.jar"));
    jar.is_file().then_some(jar)
}

fn jar_format(ctx: &Ctx, version: &str) -> Option<Lookup> {
    let mut zip = pumice_base::zipx::open(&client_jar(ctx, version)?).ok()?;
    let v: Value = pumice_base::zipx::read_json(&mut zip, "version.json").ok()??;
    let p = &v["pack_version"];
    let n = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    let format = match n(p).or_else(|| n(&p["resource"])) {
        Some(major) => Format::new(major, 0),
        None => Format::new(n(&p["resource_major"])?, n(&p["resource_minor"]).unwrap_or(0)),
    };
    Some(Lookup { format, guessed: false })
}

/// A format written as `65`, `[65]` or `[65, 1]`.
#[derive(Debug, Clone, Copy)]
struct Loose(Format);

impl<'de> Deserialize<'de> for Loose {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        parse_version(&v, 0).map(Self).ok_or_else(|| D::Error::custom("expected a format such as 65 or [65, 1]"))
    }
}

/// `65`, `[65]` or `[65, 1]`. `open_minor` is the minor version when none is given.
pub(crate) fn parse_version(v: &Value, open_minor: u32) -> Option<Format> {
    match v {
        Value::Array(a) => match a.as_slice() {
            [one] => Some(Format::new(int(one)?, open_minor)),
            [major, minor, ..] => Some(Format::new(int(major)?, int(minor)?)),
            [] => None,
        },
        one => Some(Format::new(int(one)?, open_minor)),
    }
}

/// Packs in the wild write numbers as strings or as `15.0`.
pub(crate) fn int(v: &Value) -> Option<u32> {
    let n = match v {
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))?,
        Value::String(s) => s.trim().parse().ok()?,
        _ => return None,
    };
    Some(n.min(u64::from(ANY_MINOR)) as u32)
}

/// One pack format and the releases that use it.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(rename = "PackFormatInfo")]
pub struct FormatInfo {
    pub format: Format,
    /// Releases only, oldest first.
    pub versions: Vec<String>,
}

/// Formats used by at least one release, newest first.
pub fn releases() -> Vec<FormatInfo> {
    let mut out: Vec<FormatInfo> = Vec::new();
    for r in TABLE.iter().filter(|r| numbers(r.version).is_some()) {
        match out.iter_mut().find(|i| i.format == r.format) {
            Some(i) => i.versions.push(r.version.into()),
            None => out.push(FormatInfo { format: r.format, versions: vec![r.version.into()] }),
        }
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.format));
    out
}

/// `1.21.2 - 1.21.4`, or nothing when no release falls in the range.
pub fn versions_text(range: &FormatRange) -> Option<String> {
    let mut hits: Vec<_> = TABLE
        .iter()
        .filter(|r| range.contains(r.format))
        .filter_map(|r| Some((numbers(r.version)?, r.version)))
        .collect();
    hits.sort();
    let (first, last) = (hits.first()?.1, hits.last()?.1);
    Some(match first.cmp(last) {
        Ordering::Equal => first.to_string(),
        _ if range.max.major > newest().major => format!("{first}+"),
        _ => format!("{first} - {last}"),
    })
}

/// The newest format this build knows.
pub fn newest() -> Format {
    TABLE.iter().map(|r| r.format).max().unwrap_or(Format::new(1, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(v: &str) -> (u32, u32, bool) {
        let l = lookup(v).unwrap();
        (l.format.major, l.format.minor, l.guessed)
    }

    #[test]
    fn versions_map_to_formats() {
        assert_eq!(f("1.6.1"), (1, 0, false));
        assert_eq!(f("1.12.2"), (3, 0, false));
        assert_eq!(f("1.16.1"), (5, 0, false));
        assert_eq!(f("1.16.2"), (6, 0, false));
        assert_eq!(f("1.21.4"), (46, 0, false));
        assert_eq!(f("1.21.9"), (69, 0, false));
        assert_eq!(f("26.3"), (97, 1, false));
        assert_eq!(f("26.4.1"), (104, 0, false));
        // Snapshots between two listed ones take the older one's format.
        assert_eq!(f("25w34b"), (66, 0, false));
        assert_eq!(f("25w33a"), (65, 2, false));
        assert_eq!(f("26.1-snapshot-9"), (81, 1, false));
        assert_eq!(f("1.21.9-rc1"), (69, 0, false));
        // Unknown future versions fall back to the closest one and say so.
        assert_eq!(f("26.4.7"), (104, 0, true));
        assert_eq!(f("27.1-snapshot-1"), (104, 0, true));
        assert!(lookup("1.5.2").is_none());
        assert!(lookup("not a version").is_none());
    }

    #[test]
    fn ranges_read_like_versions() {
        assert_eq!(versions_text(&FormatRange::major(34)).unwrap(), "1.21 - 1.21.1");
        assert_eq!(versions_text(&FormatRange::major(46)).unwrap(), "1.21.4");
        assert_eq!(versions_text(&FormatRange::majors(15, 999)).unwrap(), "1.20+");
        assert!(versions_text(&FormatRange::major(10)).is_none());
        assert_eq!(Format::new(97, 1).to_string(), "97.1");
        assert_eq!(Format::new(69, ANY_MINOR).successor(), Format::new(70, 0));
    }

    #[test]
    fn jar_and_user_file_extend_the_table() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        assert!(format_of(&ctx, "26.9").unwrap().guessed);
        let jar = ctx.paths.versions().join("26.9/26.9.jar");
        let mut w = pumice_base::zipx::Writer::create(&jar).unwrap();
        w.add_bytes("version.json", br#"{"pack_version":{"resource_major":120,"resource_minor":3}}"#).unwrap();
        w.finish().unwrap();
        assert_eq!(format_of(&ctx, "26.9").unwrap(), Lookup { format: Format::new(120, 3), guessed: false });
        fsx::write_json(&ctx.paths.root().join("respack-formats.json"), &json!({"27.0": [130, 1], "27.1": 131}))
            .unwrap();
        assert_eq!(format_of(&ctx, "27.0").unwrap().format, Format::new(130, 1));
        assert_eq!(format_of(&ctx, "27.1").unwrap().format, Format::new(131, 0));
    }
}
