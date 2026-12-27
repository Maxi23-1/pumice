//! User themes: format v1, validation, storage, import and export.
//!
//! Layout: `themes/<id>/theme.json` plus the images and fonts it uses. `theme.json` keeps the CSS as
//! the author wrote it, so the editor can show it; it is cleaned every time it is handed out.

use crate::check::{Check, Issue, is_slug};
use crate::css::{self, Removed};
use crate::{index, package};
use pumice_base::assets::{Asset, AssetRequest, mime_of};
use pumice_base::prelude::*;
use serde_json::Map;
use std::collections::BTreeMap;

pub const FORMAT: u64 = 1;
const JSON_EXT: &str = "pumice-theme.json";
const ZIP_EXT: &str = "pumicetheme";
/// Limit for a whole theme package, images and fonts included.
pub const MAX_PACKAGE: u64 = 24 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Dark,
    Light,
}

/// Structural style, implemented by the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ThemeStyle {
    #[default]
    Classic,
    Blocks,
}

/// What the palette is derived from. Tokens override the result one by one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ThemeSeed {
    /// `#rrggbb`.
    pub accent: String,
    /// How much of the hue leaks into the greys, 0 to 1.
    pub tint: f64,
    /// Separation between surfaces and strength of text, 0 to 1.
    pub contrast: f64,
    /// Hue of the greys in degrees, when it should not follow the accent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hue: Option<f64>,
    /// True black background in dark mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub black: Option<bool>,
}

/// `--p-*` custom properties. `dark` and `light` win over `all`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ThemeTokens {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub all: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dark: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub light: BTreeMap<String, String>,
}

/// A font file inside the theme package.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ThemeFont {
    pub family: String,
    /// Relative path of a woff2, woff, ttf or otf file.
    pub file: String,
    /// `400`, or a range such as `100 900` for variable fonts.
    #[serde(default = "normal_weight")]
    pub weight: String,
    #[serde(default)]
    pub italic: bool,
}

fn normal_weight() -> String {
    "400".into()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub pumice_theme: u64,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub homepage: String,
    pub modes: Vec<ThemeMode>,
    pub style: ThemeStyle,
    pub seed: ThemeSeed,
    pub tokens: ThemeTokens,
    /// Suggested layout defaults. Owned by the UI.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub layout: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fonts: Vec<ThemeFont>,
    /// CSS as written by the author. Never put this in a page: use `ThemeDetail.css`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub css: String,
    /// Image inside the package shown in the theme list.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ThemeReport {
    pub ok: bool,
    /// Problems that stop the theme from loading.
    pub errors: Vec<Issue>,
    pub warnings: Vec<Issue>,
    /// Parts of the custom CSS that were left out.
    pub css_removed: Vec<Removed>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSummary {
    /// Pass this to `themes.get`. Themes of plugins look like `<plugin id>:<theme id>`.
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    pub modes: Vec<ThemeMode>,
    pub style: ThemeStyle,
    pub seed: ThemeSeed,
    pub tokens: ThemeTokens,
    pub has_css: bool,
    /// Asset path of the preview image, for `assetUrl()`.
    pub preview: Option<String>,
    /// Id of the plugin that brings this theme. Such themes are read-only.
    pub plugin: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ThemeList {
    pub themes: Vec<ThemeSummary>,
    /// Theme folders that could not be read.
    pub broken: Vec<BrokenTheme>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BrokenTheme {
    pub id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ThemeDetail {
    pub theme: Theme,
    /// Cleaned CSS with font faces, ready for a style sheet. Empty when the theme has none.
    pub css: String,
    pub report: ThemeReport,
    /// Files next to `theme.json`.
    pub files: Vec<String>,
    pub plugin: Option<String>,
}

// ---- validation -------------------------------------------------------------------------------

const KEYS: &[&str] = &[
    "pumiceTheme",
    "id",
    "name",
    "author",
    "version",
    "description",
    "license",
    "homepage",
    "modes",
    "style",
    "seed",
    "tokens",
    "layout",
    "fonts",
    "css",
    "preview",
    "$schema",
];

/// Read a theme from untrusted JSON. The theme is `None` when there is any error.
pub fn validate(v: &Value) -> (Option<Theme>, Check) {
    let mut c = Check::default();
    let Some(o) = v.as_object() else {
        c.error("", "a theme is a JSON object");
        return (None, c);
    };
    c.unknown_keys(o, "", KEYS);
    match o.get("pumiceTheme").and_then(Value::as_u64) {
        Some(FORMAT) => {}
        Some(n) if n > FORMAT => c.error("pumiceTheme", "this theme was made for a newer version of Pumice"),
        _ => c.error("pumiceTheme", "expected 1; this may not be a Pumice theme"),
    }
    let id = c.text(o, "id", 48, true);
    if !id.is_empty() && !is_slug(&id) {
        c.error("id", "use lowercase letters, digits and dashes");
    }
    let name = c.text(o, "name", 60, true);
    let author = c.text(o, "author", 80, false);
    let version = c.text(o, "version", 40, false);
    let description = c.text(o, "description", 500, false);
    let license = c.text(o, "license", 60, false);
    let homepage = c.https(o, "homepage");
    let modes = match o.get("modes") {
        None => vec![ThemeMode::Dark, ThemeMode::Light],
        Some(m) => match serde_json::from_value::<Vec<ThemeMode>>(m.clone()) {
            Ok(m) if !m.is_empty() => m,
            _ => {
                c.error("modes", "expected a list with \"dark\", \"light\" or both");
                vec![]
            }
        },
    };
    let style = match o.get("style") {
        None => ThemeStyle::Classic,
        Some(s) => serde_json::from_value(s.clone()).unwrap_or_else(|_| {
            c.error("style", "expected \"classic\" or \"blocks\"");
            ThemeStyle::Classic
        }),
    };
    let seed = seed(o.get("seed"), &mut c);
    let tokens = tokens(o.get("tokens"), &mut c);
    let layout = match o.get("layout") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(l)) if serde_json::to_string(l).is_ok_and(|s| s.len() <= 32 * 1024) => l.clone(),
        Some(Value::Object(_)) => {
            c.error("layout", "this is larger than 32 KB");
            Map::new()
        }
        Some(_) => {
            c.error("layout", "expected an object");
            Map::new()
        }
    };
    let fonts = fonts(o.get("fonts"), &mut c);
    let css = match o.get("css") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => {
            c.error("css", "expected text");
            String::new()
        }
    };
    let preview = c.text(o, "preview", 120, false);
    if !preview.is_empty() && (!is_image(&preview) || fsx::safe_join(Path::new("x"), &preview).is_err()) {
        c.error("preview", "expected a PNG, JPEG, WebP or GIF file of the theme package");
    }
    readable(&tokens, &mut c);
    let theme = Theme {
        pumice_theme: FORMAT,
        id,
        name,
        author,
        version,
        description,
        license,
        homepage,
        modes,
        style,
        seed,
        tokens,
        layout,
        fonts,
        css,
        preview,
    };
    (c.issues.is_empty().then_some(theme), c)
}

fn seed(v: Option<&Value>, c: &mut Check) -> ThemeSeed {
    let mut out = ThemeSeed { accent: "#4c9dff".into(), tint: 0.35, contrast: 0.5, hue: None, black: None };
    let Some(v) = v else {
        c.error("seed", "this field is required");
        return out;
    };
    let Some(o) = v.as_object() else {
        c.error("seed", "expected an object");
        return out;
    };
    c.unknown_keys(o, "seed.", &["accent", "tint", "contrast", "hue", "black"]);
    match o.get("accent").and_then(Value::as_str) {
        Some(a) if a.len() == 7 && a.starts_with('#') && a[1..].bytes().all(|b| b.is_ascii_hexdigit()) => {
            out.accent = a.to_ascii_lowercase()
        }
        _ => c.error("seed.accent", "expected a colour such as #4c9dff"),
    }
    let mut num = |key: &str, max: f64| match o.get(key) {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_f64() {
            Some(n) if (0.0..=max).contains(&n) => Some(n),
            _ => {
                c.error(format!("seed.{key}"), format!("expected a number from 0 to {max}"));
                None
            }
        },
    };
    out.tint = num("tint", 1.0).unwrap_or(out.tint);
    out.contrast = num("contrast", 1.0).unwrap_or(out.contrast);
    out.hue = num("hue", 360.0);
    match o.get("black") {
        None | Some(Value::Null) => {}
        Some(Value::Bool(b)) => out.black = Some(*b),
        Some(_) => c.error("seed.black", "expected true or false"),
    }
    out
}

fn tokens(v: Option<&Value>, c: &mut Check) -> ThemeTokens {
    let mut out = ThemeTokens::default();
    let Some(v) = v else { return out };
    let Some(o) = v.as_object() else {
        c.error("tokens", "expected an object with \"all\", \"dark\" and \"light\"");
        return out;
    };
    for (group, values) in o {
        let target = match group.as_str() {
            "all" => &mut out.all,
            "dark" => &mut out.dark,
            "light" => &mut out.light,
            _ => {
                c.error(format!("tokens.{group}"), "expected \"all\", \"dark\" or \"light\"");
                continue;
            }
        };
        let Some(values) = values.as_object() else {
            c.error(format!("tokens.{group}"), "expected an object");
            continue;
        };
        for (name, value) in values {
            let text = match value {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => {
                    c.error(format!("tokens.{group}.{name}"), "expected text or a number");
                    continue;
                }
            };
            match css::token_value(name, &text) {
                Ok(v) => {
                    target.insert(name.clone(), v);
                }
                Err(why) => c.error(format!("tokens.{group}.{name}"), why),
            }
        }
    }
    out
}

fn fonts(v: Option<&Value>, c: &mut Check) -> Vec<ThemeFont> {
    let list = match v {
        None | Some(Value::Null) => return vec![],
        Some(Value::Array(a)) if a.len() <= 12 => a,
        Some(_) => {
            c.error("fonts", "expected a list of up to 12 fonts");
            return vec![];
        }
    };
    let mut out = vec![];
    for (i, f) in list.iter().enumerate() {
        let path = format!("fonts[{i}]");
        let font: ThemeFont = match serde_json::from_value(f.clone()) {
            Ok(f) => f,
            Err(e) => {
                c.error(path, e.to_string());
                continue;
            }
        };
        if css::token_value("--p-font", &format!("\"{}\"", font.family)).is_err() || font.family.contains('"') {
            c.error(format!("{path}.family"), "use letters, digits, spaces and dashes");
        }
        if !is_font(&font.file) || fsx::safe_join(Path::new("x"), &font.file).is_err() {
            c.error(format!("{path}.file"), "expected a woff2, woff, ttf or otf file of the theme package");
        }
        let weights: Vec<_> = font.weight.split(' ').map(|w| w.parse::<u32>()).collect();
        if weights.len() > 2 || !weights.iter().all(|w| matches!(w, Ok(1..=1000))) {
            c.error(format!("{path}.weight"), "expected a weight such as 400, or a range such as 100 900");
        }
        out.push(font);
    }
    out
}

/// Warn about text that would be hard to read. Only plain hex colours are compared.
fn readable(t: &ThemeTokens, c: &mut Check) {
    for (group, own) in [("dark", &t.dark), ("light", &t.light)] {
        let get = |name: &str| own.get(name).or_else(|| t.all.get(name)).and_then(|v| luminance(v));
        for (ink, on) in [("--p-ink", "--p-bg"), ("--p-ink", "--p-card"), ("--p-ink-2", "--p-card"), ("--p-accent-ink", "--p-accent")] {
            if let (Some(a), Some(b)) = (get(ink), get(on)) {
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                if ratio < 4.5 {
                    c.warn(
                        format!("tokens.{group}.{ink}"),
                        format!("contrast with {on} is {ratio:.1}:1; 4.5:1 is the minimum for comfortable reading"),
                    );
                }
            }
        }
    }
}

fn luminance(hex: &str) -> Option<f64> {
    let h = hex.strip_prefix('#')?;
    let full: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.to_string() };
    if full.len() != 6 {
        return None;
    }
    let ch = |i: usize| -> Option<f64> {
        let v = u8::from_str_radix(full.get(i..i + 2)?, 16).ok()? as f64 / 255.0;
        Some(if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) })
    };
    Some(0.2126 * ch(0)? + 0.7152 * ch(2)? + 0.0722 * ch(4)?)
}

fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

fn is_image(name: &str) -> bool {
    matches!(ext(name).as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif")
}

fn is_font(name: &str) -> bool {
    matches!(ext(name).as_str(), "woff2" | "woff" | "ttf" | "otf")
}

/// Images and fonts whose content is what the name says. SVG is refused: it can carry scripts.
fn is_theme_file(name: &str, bytes: &[u8]) -> bool {
    match ext(name).as_str() {
        "png" => bytes.starts_with(b"\x89PNG"),
        "jpg" | "jpeg" => bytes.starts_with(b"\xff\xd8\xff"),
        "gif" => bytes.starts_with(b"GIF8"),
        "webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        "woff2" => bytes.starts_with(b"wOF2"),
        "woff" => bytes.starts_with(b"wOFF"),
        "otf" => bytes.starts_with(b"OTTO"),
        "ttf" => bytes.starts_with(&[0, 1, 0, 0]) || bytes.starts_with(b"true"),
        _ => false,
    }
}

// ---- storage ----------------------------------------------------------------------------------

struct Located {
    dir: PathBuf,
    file: PathBuf,
    plugin: Option<String>,
}

fn locate(ctx: &Ctx, id: &str) -> Result<Located> {
    let missing = || Error::not_found(format!("There is no theme called \"{id}\""));
    if let Some((plugin, theme)) = id.split_once(':') {
        return crate::store::contributed_themes(ctx)
            .into_iter()
            .filter(|(p, _)| p == plugin)
            .find(|(_, f)| fsx::read_json::<Value>(f).is_ok_and(|v| v["id"] == theme))
            .map(|(p, file)| Located { dir: file.parent().map(Path::to_path_buf).unwrap_or_default(), file, plugin: Some(p) })
            .ok_or_else(missing);
    }
    if !is_slug(id) {
        return Err(missing());
    }
    let dir = ctx.paths.themes().join(id);
    let file = dir.join("theme.json");
    if file.is_file() { Ok(Located { dir, file, plugin: None }) } else { Err(missing()) }
}

fn read(at: &Located, id: &str) -> Result<(Theme, Check)> {
    let v: Value = fsx::read_json(&at.file)?;
    let (theme, check) = validate(&v);
    match theme {
        Some(t) => Ok((t, check)),
        None => {
            check.into_result(&format!("The theme \"{id}\" is damaged"))?;
            Err(Error::corrupt(format!("The theme \"{id}\" is damaged")))
        }
    }
}

fn list(ctx: &Ctx) -> Result<ThemeList> {
    let mut out = ThemeList { themes: vec![], broken: vec![] };
    let mut ids: Vec<String> = std::fs::read_dir(ctx.paths.themes())
        .map(|d| {
            d.flatten().filter(|e| e.path().join("theme.json").is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()
        })
        .unwrap_or_default();
    ids.sort();
    for (plugin, file) in crate::store::contributed_themes(ctx) {
        match fsx::read_json::<Value>(&file) {
            Ok(v) => ids.push(format!("{plugin}:{}", v["id"].as_str().unwrap_or_default())),
            Err(e) => out.broken.push(BrokenTheme { id: plugin, reason: e.message }),
        }
    }
    for id in ids {
        match locate(ctx, &id).and_then(|at| read(&at, &id).map(|(t, _)| (t, at.plugin))) {
            Ok((t, plugin)) => out.themes.push(ThemeSummary {
                preview: (!t.preview.is_empty()).then(|| format!("/theme/{id}/{}", t.preview)),
                has_css: !t.css.is_empty(),
                id,
                name: t.name,
                author: t.author,
                version: t.version,
                description: t.description,
                modes: t.modes,
                style: t.style,
                seed: t.seed,
                tokens: t.tokens,
                plugin,
            }),
            Err(e) => out.broken.push(BrokenTheme { id, reason: e.message }),
        }
    }
    Ok(out)
}

/// `{path}` stands for `theme/<id>/<file>`. The template ends up inside `url("...")`.
fn check_template(t: &str) -> Result<()> {
    let ok = t.len() < 300
        && t.contains("{path}")
        && t.chars().all(|c| c.is_ascii_alphanumeric() || "/:.-_?=&%{}~".contains(c))
        && ["/", "http://pumice-asset.localhost/", "pumice-asset://", "http://127.0.0.1:", "http://localhost:"]
            .iter()
            .any(|p| t.starts_with(p));
    if ok { Ok(()) } else { Err(Error::invalid("The asset address template is not valid")) }
}

fn render(theme: &Theme, id: &str, files: &[String], template: &str) -> (String, Vec<Removed>) {
    let address = |file: &str| -> Option<String> {
        let file = file.strip_prefix("./").unwrap_or(file);
        let known = files.iter().any(|f| f == file) && (is_image(file) || is_font(file));
        known.then(|| {
            // The URL standard keeps every other character of a file name readable.
            let enc: String = url::form_urlencoded::byte_serialize(file.as_bytes()).collect();
            template.replace("{path}", &format!("theme/{id}/{}", enc.replace("%2F", "/").replace('+', "%20")))
        })
    };
    let mut out = String::new();
    let mut removed = vec![];
    for f in &theme.fonts {
        match address(&f.file) {
            Some(u) => out.push_str(&format!(
                "@font-face{{font-family:\"{}\";src:url(\"{u}\");font-weight:{};font-style:{};font-display:swap}}\n",
                f.family,
                f.weight,
                if f.italic { "italic" } else { "normal" }
            )),
            None => removed.push(Removed { what: f.file.clone(), reason: "the font file is missing".into() }),
        }
    }
    if !theme.css.is_empty() {
        let s = css::sanitize(&theme.css, &|u| address(u).filter(|_| is_image(u)));
        out.push_str(&s.css);
        removed.extend(s.removed);
    }
    (out, removed)
}

fn detail(ctx: &Ctx, id: &str, template: Option<&str>) -> Result<ThemeDetail> {
    let template = template.unwrap_or("/{path}");
    check_template(template)?;
    let at = locate(ctx, id)?;
    let (theme, check) = read(&at, id)?;
    let files = theme_files(&at.dir);
    let (css, css_removed) = render(&theme, id, &files, template);
    let report = ThemeReport { ok: true, errors: vec![], warnings: check.warnings, css_removed };
    Ok(ThemeDetail { theme, css, report, files, plugin: at.plugin })
}

fn theme_files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = walkdir::WalkDir::new(dir)
        .max_depth(4)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| fsx::rel_str(dir, e.path()))
        .filter(|f| is_image(f) || is_font(f))
        .collect();
    v.sort();
    v
}

fn save(ctx: &Ctx, v: &Value) -> Result<String> {
    let (theme, check) = validate(v);
    let Some(theme) = theme else {
        check.into_result("The theme has a problem")?;
        return Err(Error::invalid("The theme has a problem"));
    };
    fsx::write_json(&ctx.paths.themes().join(&theme.id).join("theme.json"), &theme)?;
    ctx.events.emit(Event::ThemesChanged);
    Ok(theme.id)
}

/// Install a theme from the bytes of a `.pumice-theme.json` or a `.pumicetheme` file.
pub fn install_bytes(ctx: &Ctx, bytes: Vec<u8>, overwrite: bool) -> Result<String> {
    let zipped = bytes.starts_with(b"PK");
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    let json: Value = if zipped {
        for (name, data) in package::unzip_all(bytes, MAX_PACKAGE)? {
            if name != "theme.json" && !is_theme_file(&name, &data) {
                // Notes and licences are welcome in a package but have no use here.
                if matches!(ext(&name).as_str(), "md" | "txt" | "") {
                    continue;
                }
                return Err(Error::invalid(format!("{name} is not an image or a font that themes can use")));
            }
            files.push((name, data));
        }
        let (_, data) = files.iter().find(|(n, _)| n == "theme.json").ctx("The package has no theme.json")?;
        serde_json::from_slice(data).ctx("Reading theme.json")?
    } else {
        let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        serde_json::from_slice(text).ctx("Reading the theme")?
    };
    let (theme, check) = validate(&json);
    let Some(theme) = theme else {
        check.into_result("This theme cannot be used")?;
        return Err(Error::invalid("This theme cannot be used"));
    };
    let dir = ctx.paths.themes().join(&theme.id);
    if dir.exists() {
        if !overwrite {
            return Err(Error::conflict(format!("A theme called \"{}\" is already installed", theme.id))
                .hint("Replace it, or change the id of the new one."));
        }
        fsx::trash_or_remove(&dir)?;
    }
    for (name, data) in files.iter().filter(|(n, _)| n != "theme.json") {
        fsx::write_atomic(&fsx::safe_join(&dir, name)?, data)?;
    }
    fsx::write_json(&dir.join("theme.json"), &theme)?;
    ctx.events.emit(Event::ThemesChanged);
    Ok(theme.id)
}

fn export(ctx: &Ctx, id: &str, dest: &Path) -> Result<PathBuf> {
    let at = locate(ctx, id)?;
    let (theme, _) = read(&at, id)?;
    let files = theme_files(&at.dir);
    let dest = if dest.is_dir() {
        dest.join(format!("{}.{}", theme.id, if files.is_empty() { JSON_EXT } else { ZIP_EXT }))
    } else {
        dest.to_path_buf()
    };
    if ext(&dest.to_string_lossy()) == "json" {
        if !files.is_empty() {
            return Err(Error::invalid("This theme has images or fonts, so it needs a .pumicetheme file"));
        }
        fsx::write_json(&dest, &theme)?;
        return Ok(dest);
    }
    let tmp = dest.with_extension("part");
    let mut w = pumice_base::zipx::Writer::create(&tmp)?;
    w.add_bytes("theme.json", &serde_json::to_vec_pretty(&theme)?)?;
    for f in &files {
        w.add_file(f, &fsx::safe_join(&at.dir, f)?)?;
    }
    w.finish()?;
    fsx::rename_retry(&tmp, &dest)?;
    Ok(dest)
}

fn add_file(ctx: &Ctx, id: &str, path: &Path, name: Option<String>) -> Result<String> {
    let at = locate(ctx, id)?;
    if at.plugin.is_some() {
        return Err(Error::denied("Themes that come with a plugin cannot be changed").hint("Save a copy with another id."));
    }
    if std::fs::metadata(path)?.len() > MAX_PACKAGE {
        return Err(Error::invalid("The file is too large for a theme"));
    }
    let bytes = std::fs::read(path)?;
    let name = name.unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let name = fsx::sanitize_filename(&name);
    if !is_theme_file(&name, &bytes) {
        return Err(Error::invalid("Use a PNG, JPEG, WebP or GIF image, or a font file"));
    }
    fsx::write_atomic(&fsx::safe_join(&at.dir, &name)?, &bytes)?;
    ctx.events.emit(Event::ThemesChanged);
    Ok(name)
}

pub async fn serve(ctx: Ctx, req: AssetRequest) -> Result<Asset> {
    let id = req.seg(0)?.to_string();
    let rest = req.rest(1);
    fsx::blocking(move || {
        let at = locate(&ctx, &id)?;
        let bytes = std::fs::read(fsx::safe_join(&at.dir, &rest)?)?;
        if !is_theme_file(&rest, &bytes) {
            return Err(Error::denied("Only images and fonts of themes are served here"));
        }
        let mime = match ext(&rest).as_str() {
            "woff" => "font/woff",
            "ttf" => "font/ttf",
            "otf" => "font/otf",
            _ => mime_of(&rest),
        };
        Ok(Asset { mime, bytes, immutable: false })
    })
    .await
}

// ---- methods ----------------------------------------------------------------------------------

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ThemeGet {
    id: String,
    /// Address the UI loads files from, with `{path}` where the path goes: `assetUrl("{path}")`.
    /// Leave it out to get addresses that start with `/theme/`.
    asset_template: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ThemeDocument {
    /// A theme in format v1.
    theme: Value,
}

#[derive(Deserialize, JsonSchema)]
struct ThemeImport {
    /// A `.pumice-theme.json` or `.pumicetheme` file, or an https address of one.
    source: String,
    /// Replace an installed theme with the same id.
    #[serde(default)]
    overwrite: bool,
}

#[derive(Deserialize, JsonSchema)]
struct ThemeExport {
    id: String,
    /// Target file, or a folder to pick the name automatically.
    path: PathBuf,
}

#[derive(Serialize, JsonSchema)]
struct ThemeExported {
    path: PathBuf,
}

#[derive(Deserialize, JsonSchema)]
struct ThemeAddFile {
    id: String,
    /// Image or font to copy into the theme.
    path: PathBuf,
    /// Name inside the theme. Defaults to the name of the file.
    name: Option<String>,
}

#[derive(Serialize, JsonSchema)]
struct ThemeFileAdded {
    /// Use it in the CSS as `url(<name>)`, or in `preview` and `fonts`.
    name: String,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(rename = "ThemeGalleryParams")]
struct GalleryParams {
    /// Ask the server again even when the saved copy is recent.
    #[serde(default)]
    refresh: bool,
}

#[derive(Deserialize, JsonSchema)]
struct ThemeInstall {
    /// Id of an entry of `themes.gallery`.
    id: String,
    /// Defaults to the newest version.
    version: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
struct ThemeDelete {
    id: String,
    /// Delete for good instead of using the trash. Only after a person agreed to it.
    #[serde(default)]
    permanent: bool,
}

pub fn register(r: &mut Registry) {
    let s = Scope::Themes;
    r.add(
        "themes.list",
        s,
        "List user themes and themes that come with enabled plugins. Built-in themes live in the UI.",
        |ctx, _: NoParams| async move { fsx::blocking(move || list(&ctx)).await },
    );
    r.add("themes.get", s, "Read one theme with its cleaned CSS.", |ctx, p: ThemeGet| async move {
        fsx::blocking(move || detail(&ctx, &p.id, p.asset_template.as_deref())).await
    });
    r.add("themes.save", s, "Create or update a user theme. Files of the theme stay.", |ctx, p: ThemeDocument| async move {
        fsx::blocking(move || {
            let id = save(&ctx, &p.theme)?;
            detail(&ctx, &id, None)
        })
        .await
    });
    r.add("themes.delete", s, "Move a user theme to the system trash.", |ctx, p: ThemeDelete| async move {
        fsx::blocking(move || {
            let at = locate(&ctx, &p.id)?;
            if at.plugin.is_some() {
                return Err(Error::denied("This theme comes with a plugin").hint("Disable the plugin instead."));
            }
            fsx::dispose(&at.dir, p.permanent)?;
            ctx.events.emit(Event::ThemesChanged);
            Ok(Ok_::Yes)
        })
        .await
    })
    .destructive();
    r.add("themes.import", s, "Install a theme from a file or an https address.", |ctx, p: ThemeImport| async move {
        let bytes = if p.source.starts_with("https://") || p.source.starts_with("http://") {
            package::download(&ctx, &p.source, MAX_PACKAGE).await?
        } else {
            let path = PathBuf::from(&p.source);
            fsx::blocking(move || package::read_limited(&path, MAX_PACKAGE)).await?
        };
        fsx::blocking(move || {
            let id = install_bytes(&ctx, bytes, p.overwrite)?;
            detail(&ctx, &id, None)
        })
        .await
    });
    r.add("themes.export", s, "Write a theme to a file that others can import.", |ctx, p: ThemeExport| async move {
        fsx::blocking(move || Ok(ThemeExported { path: export(&ctx, &p.id, &p.path)? })).await
    });
    r.add("themes.addFile", s, "Copy an image or a font into a user theme.", |ctx, p: ThemeAddFile| async move {
        fsx::blocking(move || Ok(ThemeFileAdded { name: add_file(&ctx, &p.id, &p.path, p.name)? })).await
    });
    r.add("themes.validate", s, "Check a theme without saving it.", |_ctx, p: ThemeDocument| async move {
        let (theme, check) = validate(&p.theme);
        let css_removed = theme
            // Files cannot be checked here, so any plausible name is accepted.
            .map(|t| css::sanitize(&t.css, &|u| (is_image(u) && fsx::safe_join(Path::new("x"), u).is_ok()).then(String::new)).removed)
            .unwrap_or_default();
        Ok(ThemeReport { ok: check.issues.is_empty(), errors: check.issues, warnings: check.warnings, css_removed })
    });
    r.add("themes.gallery", s, "Read the community theme index.", |ctx, p: GalleryParams| async move {
        index::load::<index::ThemeEntry>(&ctx, index::Kind::Themes, p.refresh).await
    });
    r.add("themes.install", s, "Install a theme from the gallery, replacing an older copy.", |ctx, p: ThemeInstall| async move {
        let idx = index::load::<index::ThemeEntry>(&ctx, index::Kind::Themes, false).await?;
        idx.status.usable()?;
        let e = idx.items.iter().find(|e| e.id == p.id).with_ctx(|| format!("The gallery has no theme called \"{}\"", p.id))?;
        let v = index::pick(&e.versions, p.version.as_deref())?;
        idx.check_revoked(&e.id, v)?;
        let bytes = index::fetch_package(&ctx, v, e.author_key.as_deref(), MAX_PACKAGE).await?;
        let want = p.id.clone();
        fsx::blocking(move || {
            let id = install_bytes(&ctx, bytes, true)?;
            if id != want {
                return Err(Error::corrupt("The downloaded theme is not the one the gallery describes"));
            }
            detail(&ctx, &id, None)
        })
        .await
    });
}
