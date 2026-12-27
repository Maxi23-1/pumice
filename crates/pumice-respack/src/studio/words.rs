//! Texts and sounds of the game.

use super::draft;
use super::vanilla::{Layers, Objects};
use crate::lenient;
use pumice_base::prelude::*;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudioTextsParams")]
pub struct TextsParams {
    pub id: String,
    /// Language such as `es_es`.
    pub language: String,
    /// Look in the text, in the change and in the internal name.
    #[serde(default)]
    pub search: String,
    /// Only texts this pack changes.
    #[serde(default)]
    pub changed: bool,
    #[serde(default)]
    pub offset: usize,
    #[serde(default = "page")]
    pub limit: usize,
}
fn page() -> usize {
    200
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(rename = "StudioText")]
pub struct TextRow {
    pub key: String,
    pub original: String,
    /// What this pack says instead.
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(rename = "StudioTexts")]
pub struct Texts {
    pub items: Vec<TextRow>,
    pub total: usize,
    /// Languages whose texts are on this computer, or that this pack changes.
    pub languages: Vec<String>,
    /// The original texts are English, because those of the language are not on this computer.
    pub english: bool,
}

/// `.lang` files hold lines such as `item.apple.name=Apple`.
fn parse(path: &str, bytes: &[u8]) -> BTreeMap<String, String> {
    if path.ends_with(".json") {
        let v = lenient::parse(bytes).unwrap_or(Value::Null);
        return v.as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
    }
    let text = String::from_utf8_lossy(bytes);
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().into(), v.trim_end().into()))
        .collect()
}

fn write(path: &str, map: &BTreeMap<String, String>) -> Result<Vec<u8>> {
    if path.ends_with(".json") {
        return serde_json::to_vec_pretty(map).map_err(|e| Error::internal(e.to_string()));
    }
    Ok(map.iter().map(|(k, v)| format!("{k}={}\n", v.replace(['\r', '\n'], " "))).collect::<String>().into_bytes())
}

/// Where a language lies in this version: the name and ending of the English file tell.
fn place(l: &Layers, language: &str) -> Result<String> {
    let ok = language.len() < 24 && language.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if !ok || language.is_empty() {
        return Err(Error::invalid("Not a language"));
    }
    let dir = "assets/minecraft/lang";
    let old = |ext: &str| l.was(&format!("{dir}/en_us.{ext}")).is_some();
    if l.was(&format!("{dir}/en_US.lang")).is_some() {
        let name = language.split_once('_').map_or(language.to_string(), |(a, b)| format!("{a}_{}", b.to_uppercase()));
        return Ok(format!("{dir}/{name}.lang"));
    }
    Ok(format!("{dir}/{language}.{}", if old("lang") { "lang" } else { "json" }))
}

pub fn texts(l: &Layers, p: &TextsParams) -> Result<Texts> {
    let path = place(l, &p.language)?;
    let objects = l.vanilla.as_ref().and_then(|v| Objects::of(&v.jar));
    let of = |path: &str| {
        let name = path.trim_start_matches("assets/");
        l.was(path).or_else(|| objects.as_ref().and_then(|o| o.read(name).or_else(|| o.read(&name.to_lowercase()))))
    };
    let found = of(&path);
    let english = found.is_none();
    let base = found.or_else(|| of(&place(l, "en_us").ok()?)).map(|b| parse(&path, &b)).unwrap_or_default();
    let mut own = l.own(&path).map(|b| parse(&path, &b)).unwrap_or_default();
    let mut rows: Vec<TextRow> = base.into_iter().map(|(key, original)| TextRow { text: own.remove(&key), key, original }).collect();
    rows.extend(own.into_iter().map(|(key, text)| TextRow { key, original: String::new(), text: Some(text) }));
    let wanted = p.search.trim().to_lowercase();
    let hit = |s: &str| s.to_lowercase().contains(&wanted);
    rows.retain(|r| {
        (!p.changed || r.text.is_some()) && (wanted.is_empty() || hit(&r.original) || hit(&r.key) || r.text.as_deref().is_some_and(hit))
    });
    if !wanted.is_empty() {
        // "diamond" should find the diamond before everything made of it.
        let rank = |r: &TextRow| (!r.original.to_lowercase().starts_with(&wanted), r.original.chars().count());
        rows.sort_by_cached_key(rank);
    }
    let mut languages: Vec<String> = objects
        .iter()
        .flat_map(|o| o.names())
        .filter_map(|n| n.strip_prefix("minecraft/lang/")?.split('.').next())
        .map(str::to_lowercase)
        .chain(
            draft::changed(&l.folder)
                .iter()
                .filter_map(|p| Some(p.strip_prefix("assets/minecraft/lang/")?.split('.').next()?.to_lowercase())),
        )
        .chain(["en_us".to_string()])
        .collect();
    languages.sort();
    languages.dedup();
    let total = rows.len();
    let items = rows.into_iter().skip(p.offset).take(p.limit.min(1000)).collect();
    Ok(Texts { items, total, languages, english })
}

/// Say something else for a text, or the original again with `None`.
pub fn set_text(l: &Layers, language: &str, key: &str, text: Option<&str>) -> Result<()> {
    let path = place(l, language)?;
    let file = fsx::safe_join(&l.folder, &path)?;
    let mut own = l.own(&path).map(|b| parse(&path, &b)).unwrap_or_default();
    match text {
        Some(t) => own.insert(key.to_string(), t.to_string()),
        None => own.remove(key),
    };
    if own.is_empty() {
        return if file.exists() { std::fs::remove_file(file).map_err(Into::into) } else { Ok(()) };
    }
    fsx::write_atomic(&file, &write(&path, &own)?)
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(rename = "StudioSounds")]
pub struct Sounds {
    /// Paths such as `assets/minecraft/sounds/dig/stone1.ogg`, sorted.
    pub items: Vec<String>,
    /// Those that this pack replaces.
    pub changed: Vec<String>,
    /// The sounds of the game are on this computer. They come with a full installation.
    pub available: bool,
}

pub fn sounds(l: &Layers) -> Sounds {
    let is = |p: &str| p.starts_with("assets/minecraft/sounds/") && p.ends_with(".ogg");
    let changed: Vec<String> = draft::changed(&l.folder).into_iter().filter(|p| is(p)).collect();
    let objects = l.vanilla.as_ref().and_then(|v| Objects::of(&v.jar));
    let mut items: Vec<String> = objects.iter().flat_map(|o| o.names()).map(|n| format!("assets/{n}")).filter(|p| is(p)).collect();
    items.extend(changed.iter().cloned());
    items.sort();
    items.dedup();
    Sounds { items, changed, available: objects.is_some() }
}

pub fn set_sound(l: &Layers, path: &str, file: &Path) -> Result<()> {
    super::edit::check_path(path, ".ogg")?;
    let bytes = std::fs::read(file).with_ctx(|| format!("Opening {}", file.display()))?;
    if !bytes.starts_with(b"OggS") {
        return Err(Error::unsupported("The game only plays .ogg sounds").hint("Convert the file first, for example with Audacity."));
    }
    fsx::write_atomic(&fsx::safe_join(&l.folder, path)?, &bytes)
}
