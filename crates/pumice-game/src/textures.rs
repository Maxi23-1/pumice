//! `/game-texture/<path>`: textures from the newest game jar on this computer.
//!
//! They belong to Mojang and are never shipped with Pumice. This only shows the user files that
//! are already on their disk.

use parking_lot::Mutex;
use pumice_base::assets::{Asset, AssetRegistry, AssetRequest};
use pumice_base::prelude::*;
use pumice_base::zipx::{self, FileArchive};
use std::collections::HashMap;

/// Total size of remembered textures. Block and item textures take less than a kilobyte each.
const CACHE_BYTES: usize = 4 * 1024 * 1024;

/// Bytes in use, and the files by path.
type Cache = (usize, HashMap<String, Arc<Vec<u8>>>);

#[derive(Default)]
struct Textures {
    open: Mutex<Option<(PathBuf, FileArchive)>>,
    cache: Mutex<Cache>,
}

/// Only what a theme can use, and only images.
fn allowed(path: &str) -> bool {
    const FOLDERS: [&str; 5] = ["gui/", "block/", "item/", "blocks/", "items/"];
    path.ends_with(".png")
        && FOLDERS.iter().any(|f| path.starts_with(f))
        && !path.contains("..")
        && path.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-./".contains(c))
}

/// The jar of the newest version that is installed.
fn newest_jar(ctx: &Ctx, order: Option<&crate::meta::Manifest>) -> Option<PathBuf> {
    let have = crate::versions::installed(ctx);
    let jar = |id: &str| ctx.paths.versions().join(id).join(format!("{id}.jar"));
    let by_date = order.and_then(|m| m.versions.iter().find(|v| have.contains(&v.id))).map(|v| jar(&v.id));
    // Without the version list, the file written last is a good guess.
    by_date.or_else(|| have.iter().map(|id| jar(id)).max_by_key(|p| fsx::mtime_ms(p)))
}

/// Before 1.13 the folders had other names, and most files too. Only the folder is translated.
fn candidates(path: &str) -> Vec<String> {
    let mut v = vec![format!("assets/minecraft/textures/{path}")];
    if let Some(r) = path.strip_prefix("block/") {
        v.push(format!("assets/minecraft/textures/blocks/{r}"));
    } else if let Some(r) = path.strip_prefix("item/") {
        v.push(format!("assets/minecraft/textures/items/{r}"));
    }
    v
}

async fn serve(ctx: Ctx, req: AssetRequest) -> Result<Asset> {
    let path = req.rest(0);
    if !allowed(&path) {
        return Err(Error::denied("Only block, item and interface textures are available"));
    }
    let state = ctx.ext::<Textures>();
    let hit = state.cache.lock().1.get(&path).cloned();
    if let Some(b) = hit {
        return Ok(asset(&b));
    }
    let manifest = crate::meta::manifest(&ctx).await.ok();
    fsx::blocking(move || {
        let mut open = state.open.lock();
        if open.as_ref().is_none_or(|(p, _)| !p.exists()) {
            let jar = newest_jar(&ctx, manifest.as_deref())
                .ok_or_else(|| Error::not_found("No game is installed yet").hint("Install any Minecraft version to use its textures."))?;
            *open = Some((jar.clone(), zipx::open(&jar)?));
        }
        let (_, zip) = open.as_mut().ctx("Opening the game's textures")?;
        for name in candidates(&path) {
            if let Some(bytes) = zipx::read_entry(zip, &name)? {
                let bytes = Arc::new(bytes);
                let mut cache = state.cache.lock();
                if cache.0 + bytes.len() > CACHE_BYTES {
                    *cache = Default::default();
                }
                cache.0 += bytes.len();
                cache.1.insert(path, bytes.clone());
                return Ok(asset(&bytes));
            }
        }
        Err(Error::not_found(format!("This version of the game has no texture {path}")))
    })
    .await
}

fn asset(bytes: &[u8]) -> Asset {
    // The same address shows another picture after a newer version is installed.
    Asset { mime: "image/png", bytes: bytes.to_vec(), immutable: false }
}

pub fn register(a: &mut AssetRegistry) {
    a.add("game-texture", serve);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn serves_only_allowed_textures_from_the_newest_jar() {
        let d = tempfile::tempdir().unwrap();
        let ctx = pumice_base::App::for_tests(d.path());
        crate::meta::set_manifest(&ctx, crate::meta::sample_manifest());
        for (v, body) in [("1.12.2", "old"), ("1.20.1", "new")] {
            let mut w = zipx::Writer::create(&ctx.paths.versions().join(v).join(format!("{v}.jar"))).unwrap();
            w.add_bytes("assets/minecraft/textures/block/stone.png", body.as_bytes()).unwrap();
            w.add_bytes("assets/minecraft/textures/entity/creeper.png", b"x").unwrap();
            w.finish().unwrap();
        }
        let mut a = AssetRegistry::default();
        register(&mut a);
        for _ in 0..2 {
            assert_eq!(a.serve(&ctx, "/game-texture/block/stone.png").await.unwrap().bytes, b"new");
        }
        for bad in [
            "/game-texture/entity/creeper.png",
            "/game-texture/block/stone.json",
            "/game-texture/gui/%2e%2e/entity/creeper.png",
            "/game-texture/../x.png",
        ] {
            assert!(a.serve(&ctx, bad).await.is_err(), "{bad}");
        }
        assert_eq!(a.serve(&ctx, "/game-texture/item/none.png").await.unwrap_err().code, ErrorCode::NotFound);
    }

    #[test]
    fn old_folder_names() {
        assert_eq!(candidates("block/stone.png").len(), 2);
        assert_eq!(candidates("gui/icons.png").len(), 1);
    }
}
