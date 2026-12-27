//! `/item-icon/<namespace>/<id>.png`: items as the inventory of the game shows them, drawn from the
//! game files and mods of the user.
//!
//! The files belong to Mojang and to the authors of the mods. They are never shipped with Pumice;
//! this only shows what is already on the disk.

pub mod jars;
pub mod model;
mod old;
mod raster;
mod special;
mod tint;

pub use jars::{Archive, GameFiles, Jar};
pub use model::{Files, Item};

use image::{ImageFormat, RgbaImage};
use model::Scene;
use parking_lot::Mutex;
use pumice_base::assets::{Asset, AssetRegistry, AssetRequest};
use pumice_base::prelude::*;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Cursor;
use std::time::{Duration, Instant};

/// Raise it when pictures come out differently, so that old ones are not used any more.
const DRAWN: u32 = 1;
const CACHE_BYTES: usize = 4 * 1024 * 1024;
/// How long a look at the disk for jars is trusted.
const FRESH: Duration = Duration::from_secs(5);

/// The jars for one world or instance, best first.
#[derive(Clone)]
struct Choice {
    jars: Arc<Vec<Jar>>,
    revision: u64,
    at: Instant,
}

/// A version and an instance, as asked for.
type Asked = (Option<String>, Option<String>);
type Pictures = HashMap<u64, Option<Arc<Vec<u8>>>>;

#[derive(Default)]
struct State {
    choices: Mutex<HashMap<Asked, Choice>>,
    /// Bytes in use, and pictures by key. `None` for items these files do not know.
    pictures: Mutex<(usize, Pictures)>,
}

fn hash(v: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

fn stamp(p: &Path) -> (Option<i64>, u64) {
    (fsx::mtime_ms(p), std::fs::metadata(p).map_or(0, |m| m.len()))
}

/// The jar of the wanted version if it is here, then the newest one. Blocking.
fn choose(ctx: &Ctx, version: Option<&str>, instance: Option<&str>, order: Option<&crate::meta::Manifest>) -> Choice {
    let state = ctx.ext::<State>();
    let key = (version.map(str::to_owned), instance.map(str::to_owned));
    if let Some(c) = state.choices.lock().get(&key).filter(|c| c.at.elapsed() < FRESH) {
        return c.clone();
    }
    let own = instance.and_then(|i| ctx.instances.find(i).ok());
    let mut all = jars::all(ctx, order);
    let mut picked: Vec<Jar> = Vec::new();
    for wanted in [version, own.as_ref().map(|i| i.mc_version.as_str())].into_iter().flatten() {
        if let Some(at) = all.iter().position(|j| j.version == wanted) {
            picked.push(all.remove(at));
        }
    }
    if !all.is_empty() {
        picked.push(all.remove(0));
    }
    let mods = own.as_ref().map(|i| fsx::mtime_ms(&ctx.paths.game_dir(&i.id).join("mods")));
    let revision = hash((DRAWN, picked.iter().map(|j| (&j.path, stamp(&j.path))).collect::<Vec<_>>(), mods));
    let choice = Choice { jars: Arc::new(picked), revision, at: Instant::now() };
    let mut choices = state.choices.lock();
    choices.retain(|_, c| c.at.elapsed() < FRESH);
    choices.insert(key, choice.clone());
    choice
}

/// The best client jar for a version, and whether it is exactly that one. Blocking.
pub fn jar_for(ctx: &Ctx, version: &str, order: Option<&crate::meta::Manifest>) -> Option<(Jar, bool)> {
    let jar = choose(ctx, Some(version), None, order).jars.first()?.clone();
    let exact = jar.version == version;
    Some((jar, exact))
}

/// Draw an item with the first files that know it.
pub fn item(files: &[&dyn Files], item: &Item, size: u32) -> Option<RgbaImage> {
    let scenes: Vec<Scene> = files.iter().map(|f| Scene::new(*f)).collect();
    let tries = scenes.iter().map(|s| s.item(item)).chain(scenes.iter().map(|s| s.guess(item)));
    tries.filter(|q| !q.is_empty()).map(|q| raster::draw(&q, size)).find(|i| i.pixels().any(|p| p.0[3] > 0))
}

/// Draw a model by its id, such as `minecraft:block/furnace`.
pub fn model(files: &dyn Files, id: &str, size: u32) -> Option<RgbaImage> {
    let (namespace, path) = model::split(id);
    let name = path.rsplit('/').next().unwrap_or(path);
    let item = Item { namespace: namespace.into(), id: name.into(), ..Default::default() };
    let quads = Scene::new(files).by_model(id, &item, name);
    Some(raster::draw(&quads, size)).filter(|i| i.pixels().any(|p| p.0[3] > 0))
}

pub fn png(img: &RgbaImage) -> Result<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).map_err(|e| Error::internal(format!("Encoding a picture: {e}")))?;
    Ok(out.into_inner())
}

fn plain(s: &str) -> bool {
    !s.is_empty() && !s.contains("..") && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-./".contains(&b))
}

fn wanted(r: &AssetRequest) -> Result<Item> {
    let (namespace, id) = (r.seg(0)?.to_string(), r.rest(1));
    let id = id.strip_suffix(".png").unwrap_or(&id).to_string();
    let text = |k: &str| r.param(k).filter(|v| v.len() < 80 && v.split(':').all(plain)).map(str::to_owned);
    if !plain(&namespace) || namespace.contains('/') || !plain(&id) {
        return Err(Error::invalid("Not the name of an item"));
    }
    let damage = r.param("damage").and_then(|v| v.parse().ok()).unwrap_or(0);
    let old_potion = (id == "373" || id == "potion").then(|| old::potion(damage)).flatten().map(str::to_owned);
    let patterns = r.param("patterns").unwrap_or("").split(',').filter_map(|p| p.rsplit_once('.'));
    Ok(Item {
        namespace,
        damage,
        color: r.param("color").and_then(|v| u32::from_str_radix(v, 16).ok()),
        potion: text("potion").or(old_potion),
        trim: text("trim"),
        patterns: patterns.filter(|(p, c)| p.split(':').all(plain) && plain(c)).map(|(p, c)| (p.into(), c.into())).take(16).collect(),
        base: text("base"),
        id,
    })
}

async fn serve(ctx: Ctx, r: AssetRequest) -> Result<Asset> {
    let what = wanted(&r)?;
    let size = r.param("s").and_then(|v| v.parse().ok()).unwrap_or(64u32).clamp(16, 256);
    let instance = r.param("instance").and_then(|i| ctx.instances.find(i).ok()).map(|i| i.id.clone());
    let version = r.param("version").map(str::to_owned);
    // With a revision the address changes together with the picture.
    let immutable = r.param("r").is_some();
    let order = crate::meta::manifest(&ctx).await.ok();
    fsx::blocking(move || {
        let choice = choose(&ctx, version.as_deref(), instance.as_deref(), order.as_deref());
        if choice.jars.is_empty() {
            return Err(Error::not_found("No game is installed yet").hint("Install any Minecraft version to use its textures."));
        }
        let key = hash((choice.revision, &what, size));
        let state = ctx.ext::<State>();
        let missing = || Error::not_found(format!("There is no picture of {}:{}", what.namespace, what.id));
        let ready = |bytes: &[u8]| Ok(Asset { mime: "image/png", bytes: bytes.to_vec(), immutable });
        let hit = state.pictures.lock().1.get(&key).cloned();
        if let Some(hit) = hit {
            return hit.map_or_else(|| Err(missing()), |b| ready(&b));
        }
        let file = ctx.paths.cache().join("item-icons").join(format!("{:02x}", key >> 56)).join(format!("{key:016x}.png"));
        let bytes = match std::fs::read(&file) {
            Ok(b) if b.starts_with(b"\x89PNG") => Some(b),
            _ => {
                let files = choice.jars.iter().filter_map(|j| GameFiles::open(&ctx, &j.path, instance.as_deref()).ok()).collect::<Vec<_>>();
                let files: Vec<&dyn Files> = files.iter().map(|f| f as &dyn Files).collect();
                let bytes = item(&files, &what, size).map(|i| png(&i)).transpose()?;
                if let Some(b) = &bytes {
                    let _ = fsx::write_atomic(&file, b);
                }
                bytes
            }
        }
        .map(Arc::new);
        let mut pictures = state.pictures.lock();
        let more = bytes.as_ref().map_or(16, |b| b.len());
        if pictures.0 + more > CACHE_BYTES {
            *pictures = Default::default();
        }
        pictures.0 += more;
        pictures.1.insert(key, bytes.clone());
        drop(pictures);
        bytes.map_or_else(|| Err(missing()), |b| ready(&b))
    })
    .await
}

pub fn register_assets(a: &mut AssetRegistry) {
    a.add("item-icon", serve);
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default, rename_all = "camelCase")]
#[schemars(rename = "TextureStatusParams")]
pub struct StatusParams {
    /// Version of the world or pack. Defaults to that of the instance.
    pub version: Option<String>,
    pub instance: Option<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "TextureStatus")]
pub struct Status {
    /// Version of the game whose pictures are used. Null when there is no game on this computer.
    pub version: Option<String>,
    /// It is the version that was asked for.
    pub exact: bool,
    /// The files belong to another launcher.
    pub elsewhere: bool,
    /// Add it to addresses of pictures as `r`, so that they can be kept for good.
    pub revision: String,
    /// Version that `textures.download` would get.
    pub offer: Option<String>,
}

async fn status(ctx: Ctx, p: StatusParams) -> Result<Status> {
    let order = crate::meta::manifest(&ctx).await.ok();
    fsx::blocking(move || {
        let instance = p.instance.as_deref().and_then(|i| ctx.instances.find(i).ok());
        let choice = choose(&ctx, p.version.as_deref(), instance.as_ref().map(|i| i.id.as_str()), order.as_deref());
        let wanted = p.version.or_else(|| instance.map(|i| i.mc_version.clone()));
        let best = choice.jars.first();
        let known = |v: &String| order.as_ref().is_some_and(|m| m.find(v).is_some());
        Ok(Status {
            version: best.map(|j| j.version.clone()),
            exact: best.is_some_and(|j| wanted.as_ref().is_none_or(|w| *w == j.version)),
            elsewhere: best.is_some_and(|j| j.elsewhere),
            revision: format!("{:x}", choice.revision),
            offer: wanted.filter(known).or_else(|| order.as_ref().map(|m| m.latest.release.clone())),
        })
    })
    .await
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(default)]
#[schemars(rename = "TextureDownloadParams")]
pub struct DownloadParams {
    /// Defaults to the newest release.
    pub version: Option<String>,
}

async fn download(ctx: Ctx, p: DownloadParams) -> Result<TaskInfo> {
    let m = crate::meta::manifest(&ctx).await?;
    let version = m.resolve(p.version.as_deref().unwrap_or(&m.latest.release))?.id.clone();
    if ctx.tasks.busy("textures.download", &version) {
        return Err(Error::conflict("These pictures are already being downloaded"));
    }
    let title = text!("task.textures.download", "Download the pictures of Minecraft {version}", version = version);
    let spec = TaskSpec::new("textures.download", title).subject(&version);
    Ok(ctx.tasks.spawn(&ctx, spec, move |ctx, t| async move {
        let json = crate::meta::version_json(&ctx, &version).await?;
        ctx.net.fetch_all(vec![crate::install::client_download(&ctx, &json)?], &t).await?;
        ctx.ext::<State>().choices.lock().clear();
        Ok(Ok_::Yes)
    }))
}

pub fn register(r: &mut Registry) {
    r.add("textures.status", Scope::Basic, "Which game files the pictures of items come from.", status);
    r.add(
        "textures.download",
        Scope::ContentWrite,
        "Download the client of a Minecraft version from Mojang, only for the pictures inside it.",
        download,
    );
}

#[cfg(test)]
mod tests;
