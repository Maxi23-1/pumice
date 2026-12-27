//! Changing single files of a draft: saving a painted texture, taking a picture from the disk,
//! going back to the original, and working together with another program.

use super::draft;
use super::vanilla::Layers;
use crate::{lenient, paths, png};
use image::imageops::FilterType;
use image::{DynamicImage, ImageFormat, ImageReader, Limits, RgbaImage};
use pumice_base::prelude::*;
use pumice_game::icons::Files;
use std::collections::BTreeMap;
use std::io::Cursor;

/// The largest side of a texture that is still useful in the game.
const MAX_SIDE: u32 = 8192;
/// Pictures from the disk become at most this wide, unless the original is wider.
const MAX_IMPORT: u32 = 512;
/// How many times "back to the original" can be undone after leaving the page.
const KEEP_UNDO: usize = 10;

/// Settings of an animated texture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudioAnimation")]
pub struct Animation {
    /// How long each picture stays, in game ticks. There are 20 in a second.
    pub frametime: u32,
    /// Blend from one picture to the next.
    #[serde(default)]
    pub interpolate: bool,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StudioTexture")]
pub struct Texture {
    pub path: String,
    pub changed: bool,
    pub width: u32,
    pub height: u32,
    /// Size in the game. Null for textures that only this pack has.
    pub original: Option<[u32; 2]>,
    pub animation: Option<Animation>,
    /// Order of the pictures when it is not simply one after the other.
    pub frames: Vec<u32>,
    pub frame_height: u32,
    /// Time of the last change, for addresses.
    pub stamp: String,
    pub uses: Vec<super::uses::Use>,
}

/// Only names the game can read, and only inside the pack.
pub fn check_path(path: &str, end: &str) -> Result<()> {
    let icon = path == "pack.png" && end == ".png";
    let ok =
        path.starts_with("assets/") && path.ends_with(end) && paths::is_valid_location(path) && paths::clean(path).as_deref() == Some(path);
    if ok || icon { Ok(()) } else { Err(Error::invalid(format!("{path} is not a file of a resource pack"))) }
}

pub fn decode(bytes: &[u8]) -> Result<RgbaImage> {
    let mut r = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(512 * 1024 * 1024);
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    r.limits(limits);
    let img = r.decode().map_err(|e| Error::corrupt("This picture cannot be read").hint(format!("Use a PNG, JPG or WebP file. ({e})")))?;
    Ok(img.to_rgba8())
}

pub fn encode(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).map_err(|e| Error::internal(format!("Encoding a picture: {e}")))?;
    Ok(out.into_inner())
}

/// Colours under full transparency do not count.
fn same_picture(a: &RgbaImage, b: &RgbaImage) -> bool {
    a.dimensions() == b.dimensions() && a.pixels().zip(b.pixels()).all(|(a, b)| a == b || (a.0[3] == 0 && b.0[3] == 0))
}

fn meta_path(path: &str) -> String {
    format!("{path}.mcmeta")
}

fn is_strip(w: u32, h: u32) -> bool {
    h > w && h.is_multiple_of(w.max(1))
}

pub fn texture(ctx: &Ctx, l: &Layers, path: &str) -> Result<Texture> {
    check_path(path, ".png")?;
    let own = l.own(path);
    let was = l.was(path);
    let bytes = own.as_ref().or(was.as_ref()).ok_or_else(|| Error::not_found(format!("There is no {path} in this version")))?;
    let (width, height) = png::size(bytes).ok_or_else(|| Error::corrupt("This is not a PNG image"))?;
    let meta = l.read(&meta_path(path)).unwrap_or_default();
    let frame = png::frame_size(&meta, width, height);
    let json = lenient::parse(&meta).unwrap_or(Value::Null);
    let animation = frame.is_some().then(|| Animation {
        frametime: json.pointer("/animation/frametime").and_then(crate::formats::int).unwrap_or(1).max(1),
        interpolate: json.pointer("/animation/interpolate").and_then(Value::as_bool).unwrap_or(false),
    });
    let frames = json.pointer("/animation/frames").and_then(Value::as_array).into_iter().flatten();
    let frames = frames.filter_map(|f| crate::formats::int(f.get("index").unwrap_or(f))).take(4096).collect();
    let stamp = fsx::safe_join(&l.folder, path).ok().and_then(|p| fsx::mtime_ms(&p)).unwrap_or(0);
    Ok(Texture {
        changed: own.is_some() || l.own(&meta_path(path)).is_some(),
        width,
        height,
        original: was.as_deref().and_then(png::size).map(|(w, h)| [w, h]),
        animation,
        frames,
        frame_height: frame.map_or(height, |f| f.1),
        stamp: format!("{stamp:x}"),
        uses: l.vanilla.as_ref().map(|v| super::uses::of(ctx, &v.files, path)).unwrap_or_default(),
        path: path.to_string(),
    })
}

/// Write a texture. One that looks like the original again is not a change any more.
pub fn save(l: &Layers, path: &str, img: &RgbaImage) -> Result<()> {
    check_path(path, ".png")?;
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err(Error::invalid("The picture is too large"));
    }
    let file = fsx::safe_join(&l.folder, path)?;
    let meta = fsx::safe_join(&l.folder, &meta_path(path))?;
    let was = l.was(path).and_then(|b| decode(&b).ok());
    let was_meta = l.was(&meta_path(path));
    if was.as_ref().is_some_and(|o| same_picture(o, img)) {
        let own = std::fs::read(&meta).ok();
        let same = own.is_none()
            || own.as_deref().and_then(|b| lenient::parse(b).ok()) == was_meta.as_deref().and_then(|b| lenient::parse(b).ok());
        if same {
            for f in [&file, &meta] {
                if f.exists() {
                    std::fs::remove_file(f)?;
                }
            }
            prune(&l.folder, &file);
            return Ok(());
        }
    }
    // The game only looks for the animation next to the picture.
    if !meta.exists()
        && let Some(m) = was_meta
        && (is_strip(w, h) || lenient::parse(&m).is_ok_and(|v| v.get("animation").is_none()))
    {
        let scale = was.as_ref().map_or(1.0, |o| f64::from(w) / f64::from(o.width()));
        fsx::write_atomic(&meta, &scaled(&m, scale))?;
    }
    fsx::write_atomic(&file, &encode(img)?)
}

/// An animation can give the size of its pictures, which grows with the texture.
fn scaled(meta: &[u8], by: f64) -> Vec<u8> {
    let Ok(mut v) = lenient::parse(meta) else { return meta.to_vec() };
    let mut touched = false;
    for k in ["width", "height"] {
        if let Some(n) = v.pointer_mut(&format!("/animation/{k}")) {
            *n = json!((n.as_f64().unwrap_or(16.0) * by).round() as u64);
            touched = true;
        }
    }
    if touched && by != 1.0 { serde_json::to_vec_pretty(&v).unwrap_or_else(|_| meta.to_vec()) } else { meta.to_vec() }
}

/// Remove folders that became empty, up to the root of the pack.
fn prune(root: &Path, file: &Path) {
    let mut dir = file.parent();
    while let Some(d) = dir.filter(|d| *d != root && d.starts_with(root)) {
        if std::fs::remove_dir(d).is_err() {
            break;
        }
        dir = d.parent();
    }
}

/// Fit a picture from the disk to a texture: cut to its shape, at a size the game likes.
pub fn fit(img: RgbaImage, original: Option<(u32, u32)>) -> RgbaImage {
    let (w, h) = img.dimensions();
    let (ow, oh) = original.unwrap_or((16, 16));
    // An animation is replaced by another strip, or by one picture that stays still.
    let (ow, oh) = if is_strip(ow, oh) && !is_strip(w, h) { (ow, ow) } else { (ow, oh) };
    let strip = is_strip(w, h) && is_strip(ow, oh);
    let (cw, ch) = if strip {
        (w, h)
    } else if u64::from(w) * u64::from(oh) > u64::from(h) * u64::from(ow) {
        ((u64::from(h) * u64::from(ow) / u64::from(oh)).max(1) as u32, h)
    } else {
        (w, (u64::from(w) * u64::from(oh) / u64::from(ow)).max(1) as u32)
    };
    let img = DynamicImage::ImageRgba8(img).crop_imm((w - cw) / 2, (h - ch) / 2, cw, ch);
    let mut width = ow;
    while width * 2 <= cw && width * 2 <= MAX_IMPORT.max(ow) {
        width *= 2;
    }
    let height = if strip { width * (ch / cw) } else { (u64::from(width) * u64::from(oh) / u64::from(ow)) as u32 };
    if (cw, ch) == (width, height) {
        return img.to_rgba8();
    }
    let filter = if width > cw || cw.is_multiple_of(width) && looks_like_pixels(&img, cw / width) {
        FilterType::Nearest
    } else {
        FilterType::Triangle
    };
    img.resize_exact(width, height, filter).to_rgba8()
}

/// Pixel art that was saved larger: every square of `n` by `n` has one colour.
fn looks_like_pixels(img: &DynamicImage, n: u32) -> bool {
    let i = img.to_rgba8();
    n > 0 && i.enumerate_pixels().step_by(7).all(|(x, y, p)| i.get_pixel(x / n * n, y / n * n) == p)
}

pub fn import(l: &Layers, path: &str, file: &Path) -> Result<()> {
    check_path(path, ".png")?;
    let img = decode(&std::fs::read(file).with_ctx(|| format!("Opening {}", file.display()))?)?;
    if path == "pack.png" {
        return icon(l, &img);
    }
    let original = l.was(path).or_else(|| l.own(path)).and_then(|b| png::size(&b));
    let img = fit(img, original);
    if !is_strip(img.width(), img.height()) {
        // A still picture must not keep the settings of the animation it replaces.
        let meta = fsx::safe_join(&l.folder, &meta_path(path))?;
        if meta.exists() {
            std::fs::remove_file(meta)?;
        }
    }
    save(l, path, &img)
}

pub fn icon(l: &Layers, img: &RgbaImage) -> Result<()> {
    let side = img.width().min(img.height());
    let img = DynamicImage::ImageRgba8(img.clone()).crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side);
    let filter = if side < 128 { FilterType::Nearest } else { FilterType::Triangle };
    let img = if side == 128 { img } else { img.resize_exact(128, 128, filter) };
    fsx::write_atomic(&l.folder.join("pack.png"), &encode(&img.to_rgba8())?)
}

pub fn animate(l: &Layers, path: &str, a: &Animation) -> Result<()> {
    check_path(path, ".png")?;
    let meta = l.read(&meta_path(path)).ok_or_else(|| Error::invalid("This texture does not move"))?;
    let mut v = lenient::parse(&meta)?;
    let Some(o) = v.get_mut("animation").and_then(Value::as_object_mut) else { return Err(Error::invalid("This texture does not move")) };
    let time = a.frametime.clamp(1, 1200);
    let before = o.get("frametime").and_then(crate::formats::int).unwrap_or(1).max(1);
    o.insert("frametime".into(), time.into());
    if a.interpolate {
        o.insert("interpolate".into(), true.into());
    } else {
        o.remove("interpolate");
    }
    // Pictures with a time of their own keep their share of it.
    for f in o.get_mut("frames").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(t) = f.get_mut("time") {
            let n = crate::formats::int(t).unwrap_or(before);
            *t = ((n * time + before / 2) / before).max(1).into();
        }
    }
    let file = fsx::safe_join(&l.folder, path)?;
    if !file.exists() {
        fsx::write_atomic(&file, &l.read(path).ctx("The picture of this animation is missing")?)?;
    }
    fsx::write_json(&fsx::safe_join(&l.folder, &meta_path(path))?, &v)
}

/// Put files back to how the game has them. The changes are kept aside for a while.
pub fn reset(ctx: &Ctx, id: &str, list: &[String]) -> Result<String> {
    let folder = draft::files(ctx, id)?;
    let undo = draft::dir(ctx, id)?.join("undo");
    let token = format!("{:x}", now_ms());
    for path in list {
        for path in [path.clone(), meta_path(path)] {
            let from = fsx::safe_join(&folder, &path)?;
            if !path.starts_with("assets/") || !from.is_file() {
                continue;
            }
            let to = fsx::safe_join(&undo.join(&token), &path)?;
            std::fs::create_dir_all(to.parent().unwrap_or(&undo))?;
            fsx::rename_retry(&from, &to)?;
            prune(&folder, &from);
        }
    }
    let mut old: Vec<PathBuf> = std::fs::read_dir(&undo).into_iter().flatten().flatten().map(|e| e.path()).collect();
    old.sort_by_key(|p| fsx::mtime_ms(p));
    let extra = old.len().saturating_sub(KEEP_UNDO);
    for p in &old[..extra] {
        fsx::trash_or_remove(p)?;
    }
    Ok(token)
}

pub fn restore(ctx: &Ctx, id: &str, token: &str) -> Result<()> {
    let folder = draft::files(ctx, id)?;
    let kept = fsx::safe_join(&draft::dir(ctx, id)?.join("undo"), token)?;
    if !kept.is_dir() {
        return Err(Error::not_found("This can no longer be undone"));
    }
    for path in draft::changed(&kept) {
        let to = fsx::safe_join(&folder, &path)?;
        std::fs::create_dir_all(to.parent().unwrap_or(&folder))?;
        fsx::rename_retry(&fsx::safe_join(&kept, &path)?, &to)?;
    }
    fsx::remove_all(&kept)
}

// ---- another program -----------------------------------------------------------------------------

/// Copies that are open in another program, with the time they were written here.
type Outside = BTreeMap<String, i64>;

fn outside(ctx: &Ctx, id: &str) -> Result<(PathBuf, Outside)> {
    let dir = draft::dir(ctx, id)?.join("external");
    let list = fsx::read_json_opt(&dir.join("open.json"))?.unwrap_or_default();
    Ok((dir, list))
}

/// Write a copy for another program. The pack only changes when that program saves something else.
pub fn lend(ctx: &Ctx, l: &Layers, id: &str, path: &str) -> Result<PathBuf> {
    check_path(path, ".png")?;
    let (dir, mut list) = outside(ctx, id)?;
    let file = fsx::safe_join(&dir, path)?;
    fsx::write_atomic(&file, &l.read(path).ctx("There is no such texture")?)?;
    list.insert(path.to_string(), fsx::mtime_ms(&file).unwrap_or(0));
    fsx::write_json(&dir.join("open.json"), &list)?;
    Ok(file)
}

/// Keep the copy of another program up to date with what is painted here.
pub fn refresh_lent(ctx: &Ctx, l: &Layers, id: &str, path: &str) -> Result<()> {
    if outside(ctx, id)?.1.contains_key(path) {
        lend(ctx, l, id, path)?;
    }
    Ok(())
}

/// Take over what another program saved. False when there is nothing new.
pub fn take_back(ctx: &Ctx, l: &Layers, id: &str, path: &str) -> Result<bool> {
    let (dir, mut list) = outside(ctx, id)?;
    let Some(known) = list.get(path).copied() else { return Ok(false) };
    let file = fsx::safe_join(&dir, path)?;
    let Some(now) = fsx::mtime_ms(&file).filter(|t| *t != known) else { return Ok(false) };
    // A program may still be writing. The next look gets the whole file.
    let Some(img) = std::fs::read(&file).ok().and_then(|b| decode(&b).ok()) else { return Ok(false) };
    list.insert(path.to_string(), now);
    fsx::write_json(&dir.join("open.json"), &list)?;
    if l.read(path).and_then(|b| decode(&b).ok()).is_some_and(|have| same_picture(&have, &img)) {
        return Ok(false);
    }
    save(l, path, &img)?;
    Ok(true)
}
