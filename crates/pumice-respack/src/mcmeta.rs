//! `pack.mcmeta`: reading every variant seen in the wild, and writing the correct one.

use crate::formats::{self, ANY_MINOR, Compat, Format, FormatRange, MULTI_VERSION_FLOOR, NEW_STYLE};
use crate::lenient;
use pumice_base::prelude::*;
use regex::{Regex, RegexBuilder};
use serde_json::Map;

/// Overlays and filters read from one pack. Real packs have a handful.
const MAX_ENTRIES: usize = 256;
/// Overlay directories exist since 23w31a.
pub(crate) const OVERLAYS_SINCE: u32 = 16;

/// A run of text with one style.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PackTextSpan")]
pub struct Span {
    pub text: String,
    /// `#rrggbb`, or null for the default colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underlined: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub strikethrough: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub obfuscated: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A directory that is laid over the pack for some formats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Overlay {
    pub dir: String,
    /// `formats`, read by versions before 1.21.9.
    old: Option<FormatRange>,
    /// `min_format` and `max_format`.
    new: Option<FormatRange>,
}

impl Overlay {
    pub fn range(&self) -> Option<FormatRange> {
        self.new.or(self.old)
    }

    /// Formats where the answer of [`Overlay::applies`] may change.
    pub fn bounds(&self) -> impl Iterator<Item = Format> {
        self.old.into_iter().chain(self.new).flat_map(|r| [r.min, r.max.successor()])
    }

    pub fn applies(&self, target: Format) -> bool {
        let range = if target.major >= NEW_STYLE { self.new.or(self.old) } else { self.old.or(self.new) };
        target.major >= OVERLAYS_SINCE && range.is_some_and(|r| r.contains(target))
    }
}

/// One entry of the `filter` block: hides matching files of the packs below.
#[derive(Debug, Clone)]
pub struct Filter {
    namespace: Option<Regex>,
    path: Option<Regex>,
    raw: Value,
}

impl Filter {
    fn parse(v: &Value) -> Result<Self> {
        let compile = |key: &str| -> Result<Option<Regex>> {
            let Some(p) = v[key].as_str() else { return Ok(None) };
            Ok(Some(
                RegexBuilder::new(p)
                    .size_limit(1 << 20)
                    .build()
                    .map_err(|e| Error::invalid(format!("Bad filter pattern {p}: {e}")))?,
            ))
        };
        Ok(Self { namespace: compile("namespace")?, path: compile("path")?, raw: v.clone() })
    }

    /// `path` is a path inside the pack. Patterns may match anywhere in the text, like in the game.
    pub fn hides(&self, path: &str) -> bool {
        let Some((ns, rest)) = path.strip_prefix("assets/").and_then(|p| p.split_once('/')) else { return false };
        self.namespace.as_ref().is_none_or(|r| r.is_match(ns)) && self.path.as_ref().is_none_or(|r| r.is_match(rest))
    }
}

/// Everything `pack.mcmeta` says that matters here.
#[derive(Debug, Clone, Default)]
pub struct PackMeta {
    pub description: Vec<Span>,
    pack_format: Option<u32>,
    supported: Option<FormatRange>,
    range: Option<FormatRange>,
    pub overlays: Vec<Overlay>,
    pub filters: Vec<Filter>,
    pub languages: Map<String, Value>,
    pub features: Vec<String>,
    /// Sections such as `fabric:overlays` that depend on installed mods.
    pub conditional_overlays: Vec<String>,
    /// Parts that were unreadable, in plain English.
    pub problems: Vec<String>,
}

impl PackMeta {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let root = lenient::parse(bytes).ctx("Reading pack.mcmeta")?;
        let pack = &root["pack"];
        if !pack.is_object() {
            return Err(Error::corrupt("pack.mcmeta has no \"pack\" section"));
        }
        let mut meta = PackMeta {
            description: spans(&pack["description"]),
            pack_format: formats::int(&pack["pack_format"]),
            supported: old_range(&pack["supported_formats"]),
            range: new_range(pack),
            ..Default::default()
        };
        for e in root["overlays"]["entries"].as_array().into_iter().flatten().take(MAX_ENTRIES) {
            let dir = e["directory"].as_str().unwrap_or_default().trim_end_matches('/');
            let valid = !dir.is_empty()
                && !dir.bytes().all(|b| b == b'.')
                && dir.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b));
            let overlay = Overlay { dir: dir.into(), old: old_range(&e["formats"]), new: new_range(e) };
            if valid && overlay.range().is_some() {
                meta.overlays.push(overlay);
            } else {
                meta.problems.push(format!("The overlay \"{dir}\" is not declared correctly"));
            }
        }
        for f in root["filter"]["block"].as_array().into_iter().flatten().take(MAX_ENTRIES) {
            match Filter::parse(f) {
                Ok(f) => meta.filters.push(f),
                Err(e) => meta.problems.push(e.message),
            }
        }
        if let Some(l) = root["language"].as_object() {
            meta.languages = l.clone();
        }
        let flags = root["features"]["enabled"].as_array().into_iter().flatten();
        meta.features = flags.filter_map(|v| v.as_str().map(str::to_owned)).collect();
        meta.conditional_overlays = root
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, _)| k.clone())
            .filter(|k| k.ends_with(":overlays"))
            .collect();
        Ok(meta)
    }

    /// The range of formats the pack says it supports.
    pub fn declared(&self) -> Option<FormatRange> {
        self.range.or(self.supported).or(self.pack_format.map(FormatRange::major))
    }

    /// What the game with format `target` makes of this pack.
    pub fn compat(&self, target: Format) -> Compat {
        let against = |r: FormatRange| {
            if r.min > r.max {
                Compat::Rejected
            } else if r.max < target {
                Compat::TooOld
            } else if r.min > target {
                Compat::TooNew
            } else {
                Compat::Compatible
            }
        };
        let last_old = NEW_STYLE - 1;
        if target.major < NEW_STYLE {
            let range = self.supported.filter(|_| target.major >= OVERLAYS_SINCE);
            return match range.or(self.pack_format.map(FormatRange::major)) {
                Some(r) => against(r),
                None => {
                    self.range.map_or(Compat::Unknown, |r| if r.max < target { Compat::TooOld } else { Compat::TooNew })
                }
            };
        }
        match (self.range, self.supported) {
            (Some(r), old) => {
                let reaches_back = r.min.major <= last_old;
                let consistent = match old {
                    Some(o) => reaches_back && o.min.major == r.min.major && o.max.major == r.max.major,
                    None => !reaches_back,
                };
                let multi_ok = !reaches_back || r.max.major <= last_old || r.min.major >= MULTI_VERSION_FLOOR;
                let main_ok = match self.pack_format {
                    Some(f) => (r.min.major..=r.max.major).contains(&f),
                    None => !reaches_back,
                };
                if consistent && multi_ok && main_ok { against(r) } else { Compat::Rejected }
            }
            (None, Some(o)) if o.max.major > last_old => Compat::Rejected,
            (None, Some(o)) => against(o),
            (None, None) => match self.pack_format {
                Some(f) if f > last_old => Compat::Rejected,
                Some(f) => against(FormatRange::major(f)),
                None => Compat::Unknown,
            },
        }
    }
}

/// `min_format` and `max_format`. A lone major version includes every minor one on the upper end.
fn new_range(v: &Value) -> Option<FormatRange> {
    Some(FormatRange {
        min: formats::parse_version(&v["min_format"], 0)?,
        max: formats::parse_version(&v["max_format"], ANY_MINOR)?,
    })
}

/// `42`, `[42, 45]` or `{"min_inclusive": 42, "max_inclusive": 45}`.
fn old_range(v: &Value) -> Option<FormatRange> {
    let (min, max) = match v {
        Value::Array(a) => (formats::int(a.first()?)?, formats::int(a.get(1).or(a.first())?)?),
        Value::Object(o) => (formats::int(o.get("min_inclusive")?)?, formats::int(o.get("max_inclusive")?)?),
        one => (formats::int(one)?, formats::int(one)?),
    };
    Some(FormatRange::majors(min, max))
}

const COLORS: [(&str, &str); 16] = [
    ("black", "#000000"),
    ("dark_blue", "#0000aa"),
    ("dark_green", "#00aa00"),
    ("dark_aqua", "#00aaaa"),
    ("dark_red", "#aa0000"),
    ("dark_purple", "#aa00aa"),
    ("gold", "#ffaa00"),
    ("gray", "#aaaaaa"),
    ("dark_gray", "#555555"),
    ("blue", "#5555ff"),
    ("green", "#55ff55"),
    ("aqua", "#55ffff"),
    ("red", "#ff5555"),
    ("light_purple", "#ff55ff"),
    ("yellow", "#ffff55"),
    ("white", "#ffffff"),
];

/// Flatten a text component, or a string with `§` codes, into styled runs.
pub fn spans(v: &Value) -> Vec<Span> {
    let mut out = Vec::new();
    component(v, &Span::default(), &mut out);
    out.retain(|s| !s.text.is_empty());
    out
}

pub fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

/// A name without `§` codes.
pub fn strip_codes(name: &str) -> String {
    plain(&spans(&name.into())).trim().to_string()
}

fn component(v: &Value, style: &Span, out: &mut Vec<Span>) {
    match v {
        Value::String(s) => legacy(s, style, out),
        Value::Array(a) => {
            let Some((first, rest)) = a.split_first() else { return };
            let inherited = first.as_object().map_or_else(|| style.clone(), |o| restyle(o, style));
            component(first, style, out);
            rest.iter().for_each(|c| component(c, &inherited, out));
        }
        Value::Object(o) => {
            let style = restyle(o, style);
            let text = ["text", "fallback", "translate", "keybind"].iter().find_map(|k| o.get(*k)?.as_str());
            legacy(text.unwrap_or_default(), &style, out);
            o.get("extra").and_then(Value::as_array).into_iter().flatten().for_each(|c| component(c, &style, out));
        }
        Value::Null => {}
        other => legacy(&other.to_string(), style, out),
    }
}

fn restyle(o: &Map<String, Value>, base: &Span) -> Span {
    let mut s = Span { text: String::new(), ..base.clone() };
    if let Some(c) = o.get("color").and_then(Value::as_str) {
        let hex = c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit());
        let named = COLORS.iter().find(|(n, _)| *n == c).map(|(_, h)| h.to_string());
        s.color = if hex { Some(c.to_ascii_lowercase()) } else { named };
    }
    let flag = |k: &str, old: bool| o.get(k).and_then(Value::as_bool).unwrap_or(old);
    s.bold = flag("bold", s.bold);
    s.italic = flag("italic", s.italic);
    s.underlined = flag("underlined", s.underlined);
    s.strikethrough = flag("strikethrough", s.strikethrough);
    s.obfuscated = flag("obfuscated", s.obfuscated);
    s
}

fn legacy(text: &str, base: &Span, out: &mut Vec<Span>) {
    let mut cur = Span { text: String::new(), ..base.clone() };
    let mut it = text.chars();
    while let Some(c) = it.next() {
        if c != '§' {
            cur.text.push(c);
            continue;
        }
        let Some(code) = it.next().map(|c| c.to_ascii_lowercase()) else { break };
        let mut next = Span { text: String::new(), ..cur.clone() };
        match code {
            // A colour code also resets the style.
            '0'..='9' | 'a'..='f' => {
                let i = code.to_digit(16).unwrap_or(15) as usize;
                next = Span { color: Some(COLORS[i].1.into()), ..Default::default() };
            }
            'k' => next.obfuscated = true,
            'l' => next.bold = true,
            'm' => next.strikethrough = true,
            'n' => next.underlined = true,
            'o' => next.italic = true,
            'r' => next = Span { text: String::new(), ..base.clone() },
            _ => continue,
        }
        out.push(std::mem::replace(&mut cur, next));
    }
    out.push(cur);
}

/// What goes into the `pack.mcmeta` of a merged pack.
pub(crate) struct Output<'a> {
    pub description: &'a str,
    pub target: Format,
    pub range: FormatRange,
    /// Directory and the formats it applies to, lowest priority first.
    pub overlays: Vec<(String, FormatRange)>,
    pub sources: Vec<&'a PackMeta>,
}

impl Output<'_> {
    /// The range as the game will accept it: a pack that reaches both styles starts at format 15.
    pub fn accepted_range(target: Format, wanted: FormatRange) -> FormatRange {
        let mut r = FormatRange { min: wanted.min.min(target), max: wanted.max.max(target) };
        if r.max.major >= NEW_STYLE && r.min.major < MULTI_VERSION_FLOOR && target.major >= MULTI_VERSION_FLOOR {
            r.min = Format::new(MULTI_VERSION_FLOOR, 0);
        } else if r.max.major >= NEW_STYLE && target.major < MULTI_VERSION_FLOOR {
            r.max = Format::new(NEW_STYLE - 1, ANY_MINOR);
        }
        r
    }

    pub fn render(&self) -> Value {
        let r = self.range;
        let (new, old) = (r.max.major >= NEW_STYLE, r.min.major < NEW_STYLE);
        let mut pack = Map::new();
        pack.insert("description".into(), self.description.into());
        pack.insert("pack_format".into(), self.target.major.into());
        let majors = |r: &FormatRange| json!([r.min.major, r.max.major]);
        // `supported_formats` is an error in packs that only support the new style.
        if old && !(r.is_single_major() && !new) {
            pack.insert("supported_formats".into(), majors(&r));
        }
        if new {
            pack.insert("min_format".into(), version(r.min));
            pack.insert("max_format".into(), version(r.max));
        }
        let mut root = Map::new();
        root.insert("pack".into(), Value::Object(pack));
        if !self.overlays.is_empty() {
            let entries: Vec<Value> = self
                .overlays
                .iter()
                .map(|(dir, r)| {
                    let mut e = Map::new();
                    e.insert("directory".into(), dir.as_str().into());
                    if old {
                        e.insert("formats".into(), majors(r));
                    }
                    if new {
                        e.insert("min_format".into(), version(r.min));
                        e.insert("max_format".into(), version(r.max));
                    }
                    Value::Object(e)
                })
                .collect();
            root.insert("overlays".into(), json!({ "entries": entries }));
        }
        // Filters act on the packs below the merged one, so they are still needed.
        let mut block: Vec<&Value> = Vec::new();
        for f in self.sources.iter().flat_map(|m| &m.filters) {
            if !block.contains(&&f.raw) {
                block.push(&f.raw);
            }
        }
        if !block.is_empty() {
            root.insert("filter".into(), json!({ "block": block }));
        }
        let mut languages = Map::new();
        for m in &self.sources {
            for (code, info) in &m.languages {
                languages.entry(code.clone()).or_insert_with(|| info.clone());
            }
        }
        if !languages.is_empty() {
            root.insert("language".into(), Value::Object(languages));
        }
        let mut features: Vec<&String> = self.sources.iter().flat_map(|m| &m.features).collect();
        features.sort();
        features.dedup();
        if !features.is_empty() {
            root.insert("features".into(), json!({ "enabled": features }));
        }
        Value::Object(root)
    }
}

fn version(f: Format) -> Value {
    if f.minor == 0 || f.minor >= ANY_MINOR { f.major.into() } else { json!([f.major, f.minor]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(v: Value) -> PackMeta {
        PackMeta::parse(v.to_string().as_bytes()).unwrap()
    }
    fn f(major: u32) -> Format {
        Format::new(major, 0)
    }

    #[test]
    fn every_way_to_declare_formats() {
        let m = meta(json!({"pack": {"pack_format": 34, "description": "x"}}));
        assert_eq!(m.declared(), Some(FormatRange::major(34)));
        assert_eq!(
            (m.compat(f(34)), m.compat(f(46)), m.compat(f(15))),
            (Compat::Compatible, Compat::TooOld, Compat::TooNew)
        );
        assert_eq!(m.compat(f(69)), Compat::TooOld);

        for s in [json!([34, 46]), json!({"min_inclusive": 34, "max_inclusive": 46})] {
            let m = meta(json!({"pack": {"pack_format": "34", "supported_formats": s, "description": ""}}));
            assert_eq!(m.compat(f(42)), Compat::Compatible);
            assert_eq!(m.compat(f(46)), Compat::Compatible);
            assert_eq!(m.compat(f(55)), Compat::TooOld);
        }
        assert_eq!(
            meta(json!({"pack": {"pack_format": 18, "supported_formats": 18}})).compat(f(18)),
            Compat::Compatible
        );

        let m = meta(json!({"pack": {"min_format": 69, "max_format": [84, 0], "description": ""}}));
        assert_eq!(m.compat(Format::new(75, 3)), Compat::Compatible);
        assert_eq!(m.compat(Format::new(84, 1)), Compat::TooOld);
        assert_eq!(m.compat(f(64)), Compat::TooNew);
        let m = meta(json!({"pack": {"min_format": [65, 1], "max_format": 65}}));
        assert_eq!(m.compat(Format::new(65, 0)), Compat::TooNew);
        assert_eq!(m.compat(Format::new(65, 9)), Compat::Compatible);
    }

    #[test]
    fn declarations_the_game_rejects() {
        let bad = [
            json!({"pack_format": 69}),
            json!({"pack_format": 34, "supported_formats": [34, 9999]}),
            json!({"pack_format": 69, "supported_formats": [65, 75], "min_format": 65, "max_format": 75}),
            json!({"min_format": 34, "max_format": 75}),
            json!({"pack_format": 34, "supported_formats": [34, 69], "min_format": 34, "max_format": 75}),
            json!({"pack_format": 9, "supported_formats": [9, 75], "min_format": 9, "max_format": 75}),
            json!({"min_format": 80, "max_format": 70}),
        ];
        for p in bad {
            assert_eq!(meta(json!({"pack": p.clone()})).compat(f(69)), Compat::Rejected, "{p}");
        }
        let good = json!({"pack_format": 34, "supported_formats": [34, 75], "min_format": 34, "max_format": 75});
        assert_eq!(meta(json!({"pack": good})).compat(f(69)), Compat::Compatible);
    }

    #[test]
    fn overlays_and_filters() {
        let m = meta(json!({
            "pack": {"pack_format": 34, "description": ""},
            "overlays": {"entries": [
                {"directory": "old", "formats": [18, 34]},
                {"directory": "new", "formats": [42, 75], "min_format": 42, "max_format": [75, 0]},
                {"directory": "../evil", "formats": 34},
                {"directory": "..", "formats": 34},
                {"directory": "nothing"},
            ]},
            "filter": {"block": [{"namespace": "minecraft", "path": "textures/gui/.*\\.png"}, {"path": "("}]},
            "fabric:overlays": {"entries": []},
        }));
        assert_eq!(m.overlays.len(), 2);
        assert_eq!(m.problems.len(), 4);
        assert!(m.overlays[0].applies(f(34)) && !m.overlays[1].applies(f(34)));
        assert!(!m.overlays[0].applies(f(15)));
        assert!(m.overlays[1].applies(f(75)) && !m.overlays[1].applies(Format::new(75, 1)));
        assert!(m.filters[0].hides("assets/minecraft/textures/gui/icons.png"));
        assert!(!m.filters[0].hides("assets/other/textures/gui/icons.png"));
        assert_eq!(m.conditional_overlays, ["fabric:overlays"]);
    }

    #[test]
    fn descriptions() {
        let s = spans(&json!("§6Gold §lbold§r plain"));
        assert_eq!(plain(&s), "Gold bold plain");
        assert_eq!(s[0].color.as_deref(), Some("#ffaa00"));
        assert!(s[1].bold && s[1].color.is_some());
        assert_eq!(s[2], Span { text: " plain".into(), ..Default::default() });
        let s = spans(
            &json!([{"text": "A", "color": "#FF00ff", "italic": true}, "B", {"translate": "k", "fallback": "C", "color": "red"}, 5]),
        );
        assert_eq!(plain(&s), "ABC5");
        assert_eq!(s[1].color.as_deref(), Some("#ff00ff"));
        assert_eq!(s[2].color.as_deref(), Some("#ff5555"));
        assert!(spans(&Value::Null).is_empty());
        assert_eq!(plain(&spans(&json!("broken §"))), "broken ");
        assert!(PackMeta::parse(b"{}").is_err());
    }

    #[test]
    fn written_metadata_is_accepted_by_the_game_rules() {
        let render = |target: u32, min: u32, max: u32| {
            let range = Output::accepted_range(f(target), FormatRange::majors(min, max));
            let overlays = vec![("o".to_string(), range)];
            Output { description: "d", target: f(target), range, overlays, sources: vec![] }.render()
        };
        let v = render(46, 46, 46);
        assert_eq!(v["pack"], json!({"description": "d", "pack_format": 46}));
        assert_eq!(v["overlays"]["entries"][0], json!({"directory": "o", "formats": [46, 46]}));
        assert_eq!(render(46, 34, 55)["pack"]["supported_formats"], json!([34, 55]));
        let v = render(84, 84, 84);
        assert_eq!(v["pack"], json!({"description": "d", "pack_format": 84, "min_format": 84, "max_format": 84}));
        assert!(v["overlays"]["entries"][0].get("formats").is_none());
        for (t, min, max) in [(84, 84, 84), (69, 34, 84), (64, 9, 104), (69, 1, 104), (104, 65, 104), (46, 46, 69)] {
            let m = meta(render(t, min, max));
            assert_eq!(m.compat(f(t)), Compat::Compatible, "{t} {min} {max}");
            assert_eq!(m.compat(f(69)) == Compat::Compatible, min <= 69 && max >= 69, "{t} {min} {max}");
        }
        assert_eq!(render(4, 1, 104)["pack"]["supported_formats"], json!([1, 64]));
    }
}
