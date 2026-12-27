//! The local collection of skins: `skins/<sha1>.png` and one `skins/index.json`.

use crate::pixels::{self, Layers};
use crate::records::SkinVariant;
use crate::state::state;
use image::RgbaImage;
use pumice_base::prelude::*;
use sha1::{Digest, Sha1};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WardrobeSkin {
    /// Id of the skin, and the name of its picture: `assetUrl("/skin/<sha1>.png")`.
    pub sha1: String,
    pub name: String,
    pub variant: SkinVariant,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub favourite: bool,
    pub created_at: i64,
    #[serde(default)]
    pub last_used: Option<i64>,
    /// Outer parts that have something drawn on them.
    #[serde(default)]
    pub layers: Layers,
    /// The complete skin this one was made from with `skins.layers`.
    #[serde(default)]
    pub original: Option<String>,
    /// Ids of the accounts that wear it now.
    #[serde(default)]
    pub worn_by: Vec<String>,
}

#[derive(Default, Serialize, Deserialize)]
struct Index {
    #[serde(default)]
    skins: Vec<WardrobeSkin>,
}

/// What is known about a skin when it is added.
pub struct Draft {
    pub name: String,
    pub variant: Option<SkinVariant>,
    pub tags: Vec<String>,
    pub original: Option<String>,
}

impl Draft {
    pub fn named(name: impl Into<String>, variant: Option<SkinVariant>) -> Self {
        Self { name: name.into(), variant, tags: vec![], original: None }
    }
}

fn dir(ctx: &Ctx) -> PathBuf {
    ctx.paths.root().join("skins")
}

/// Path of a picture. Ids come from callers, so their shape is checked before they touch the disk.
fn file(ctx: &Ctx, sha1: &str) -> Result<PathBuf> {
    if sha1.len() == 40 && sha1.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(dir(ctx).join(format!("{sha1}.png")))
    } else {
        Err(unknown())
    }
}

fn unknown() -> Error {
    Error::not_found("This skin is not in the wardrobe").key("error.skins.unknown")
}

fn load(ctx: &Ctx) -> Result<Index> {
    let path = dir(ctx).join("index.json");
    let mut index = match fsx::read_json_opt::<Index>(&path) {
        Ok(i) => i.unwrap_or_default(),
        Err(e) if e.code == ErrorCode::Corrupt => {
            tracing::error!("the wardrobe index is unreadable, rebuilding it: {e}");
            fsx::rename_retry(&path, &path.with_extension("json.broken"))?;
            rebuild(ctx)
        }
        Err(e) => return Err(e),
    };
    index.skins.retain(|s| file(ctx, &s.sha1).is_ok_and(|p| p.is_file()));
    Ok(index)
}

/// The pictures are what matters. Names and tags are lost, the skins are not.
fn rebuild(ctx: &Ctx) -> Index {
    let mut index = Index::default();
    for entry in std::fs::read_dir(dir(ctx)).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(sha1) = name.strip_suffix(".png").filter(|s| file(ctx, s).is_ok()) else { continue };
        if let Ok(image) = std::fs::read(entry.path()).map_err(Error::from).and_then(|b| pixels::decode(&b)) {
            index.skins.push(describe(sha1.to_owned(), &image, Draft::named(format!("Skin {}", &sha1[..6]), None)));
        }
    }
    index
}

fn describe(sha1: String, image: &RgbaImage, d: Draft) -> WardrobeSkin {
    WardrobeSkin {
        sha1,
        name: d.name,
        variant: d.variant.unwrap_or_else(|| pixels::detect_variant(image)),
        tags: d.tags,
        favourite: false,
        created_at: now_ms(),
        last_used: None,
        layers: pixels::used_layers(image),
        original: d.original,
        worn_by: vec![],
    }
}

fn edit<T>(ctx: &Ctx, f: impl FnOnce(&mut Index) -> Result<T>) -> Result<T> {
    let st = state(ctx);
    let _one = st.wardrobe.lock();
    let mut index = load(ctx)?;
    let out = f(&mut index)?;
    fsx::write_json(&dir(ctx).join("index.json"), &index)?;
    drop(_one);
    ctx.events.emit(Event::Custom { topic: "skinsChanged".into(), payload: Value::Null });
    Ok(out)
}

pub fn list(ctx: &Ctx) -> Result<Vec<WardrobeSkin>> {
    let st = state(ctx);
    let mut skins = {
        let _one = st.wardrobe.lock();
        load(ctx)?.skins
    };
    let accounts = st.records.get()?;
    for s in &mut skins {
        let wears = |r: &&crate::records::Record| r.skin.as_ref().is_some_and(|w| w.sha1.as_ref() == Some(&s.sha1));
        s.worn_by = accounts.accounts.iter().filter(wears).map(|r| r.id.clone()).collect();
    }
    skins.sort_by_key(|s| std::cmp::Reverse(s.last_used.unwrap_or(s.created_at)));
    Ok(skins)
}

pub fn get(ctx: &Ctx, sha1: &str) -> Result<WardrobeSkin> {
    list(ctx)?.into_iter().find(|s| s.sha1 == sha1).ok_or_else(unknown)
}

/// Add a picture. The same picture is only kept once, with the details it already has.
pub fn add(ctx: &Ctx, image: &RgbaImage, draft: Draft) -> Result<WardrobeSkin> {
    // Always written by us: no metadata of the source file, and equal pictures get equal ids.
    let bytes = pixels::encode(image)?;
    let sha1 = hex::encode(Sha1::digest(&bytes));
    let path = file(ctx, &sha1)?;
    if !path.exists() {
        fsx::write_atomic(&path, &bytes)?;
    }
    edit(ctx, |index| {
        if let Some(s) = index.skins.iter().find(|s| s.sha1 == sha1) {
            return Ok(s.clone());
        }
        let s = describe(sha1, image, draft);
        index.skins.push(s.clone());
        Ok(s)
    })
}

pub fn change(ctx: &Ctx, sha1: &str, f: impl FnOnce(&mut WardrobeSkin)) -> Result<()> {
    edit(ctx, |index| {
        f(index.skins.iter_mut().find(|s| s.sha1 == sha1).ok_or_else(unknown)?);
        Ok(())
    })
}

/// To the trash, or for good when `permanent`. The file goes first, so that a skin that has to stay
/// stays in the wardrobe.
pub fn delete(ctx: &Ctx, sha1: &str, permanent: bool) -> Result<()> {
    let path = file(ctx, sha1)?;
    get(ctx, sha1)?;
    fsx::dispose(&path, permanent)?;
    edit(ctx, |index| {
        index.skins.retain(|s| s.sha1 != sha1);
        Ok(())
    })
}

pub fn png(ctx: &Ctx, sha1: &str) -> Result<Vec<u8>> {
    std::fs::read(file(ctx, sha1)?).map_err(|_| unknown())
}

pub fn image(ctx: &Ctx, sha1: &str) -> Result<RgbaImage> {
    pixels::decode(&png(ctx, sha1)?)
}
