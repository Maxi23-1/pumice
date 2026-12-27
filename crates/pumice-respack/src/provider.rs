//! Images for the UI, addressed as
//! * `/respack/<project>/<source index>/<path>`: a file of one source, with the overlays that apply;
//! * `/respack/<project>/merged/<path>`: the same file in the result;
//! * `/respack/_instance/<instance>/<file name>/<path>`: a pack of an instance;
//! * `/respack/_file/<token>/<path>`: a pack described with `respack.inspect` by its full path.
//!
//! `?frame=0` cuts the first frame out of an animation and `?size=64` shrinks the image.

use crate::formats::Format;
use crate::pack::Pack;
use crate::{cache, plan, png, project};
use parking_lot::Mutex;
use pumice_base::assets::{Asset, AssetRequest, mime_of};
use pumice_base::prelude::*;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

/// Packs that were inspected by path. Only those can be read through `_file`.
#[derive(Default)]
struct Tokens(Mutex<HashMap<String, PathBuf>>);

pub fn token(ctx: &Ctx, path: &Path) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut h);
    let token = format!("{:016x}", h.finish());
    ctx.ext::<Tokens>().0.lock().insert(token.clone(), path.to_path_buf());
    token
}

pub async fn serve(ctx: Ctx, r: AssetRequest) -> Result<Asset> {
    fsx::blocking(move || read(&ctx, &r)).await
}

fn read(ctx: &Ctx, r: &AssetRequest) -> Result<Asset> {
    let (pack, path, target): (Arc<Pack>, String, Option<Format>) = match r.seg(0)? {
        "_instance" => {
            let instance = ctx.instances.find(r.seg(1)?)?;
            let folder = ctx.paths.game_dir(&instance.id).join("resourcepacks");
            (cache::open(ctx, &fsx::safe_join(&folder, r.seg(2)?)?)?, r.rest(3), None)
        }
        "_file" => {
            let path = ctx.ext::<Tokens>().0.lock().get(r.seg(1)?).cloned();
            (cache::open(ctx, &path.ctx("This pack has not been opened")?)?, r.rest(2), None)
        }
        id => {
            let p = project::load(ctx, id)?;
            let (target, path) = (p.target.format, r.rest(2));
            if r.seg(1)? == "merged" {
                return merged(ctx, p, &path, r);
            }
            let source: usize = r.seg(1)?.parse().map_err(|_| Error::invalid("Not a source number"))?;
            let source = p.sources.get(source).ctx("There is no such pack in the project")?;
            let file = project::locate(ctx, source).with_ctx(|| format!("{} is missing", source.name))?;
            (cache::open(ctx, &file)?, path, Some(target))
        }
    };
    let entry = pack.resolve(&path, target).with_ctx(|| format!("{path} is not in the pack"))?;
    let settings = || pack.read(pack.resolve(&format!("{path}.mcmeta"), target)?).ok();
    finish(&path, pack.read(entry)?, settings, r)
}

/// A file of the merged pack, combined on the fly when several packs contribute.
fn merged(ctx: &Ctx, p: project::Project, path: &str, r: &AssetRequest) -> Result<Asset> {
    let plan = plan::compute(ctx, p)?;
    let resolver = plan.resolver()?;
    let bytes = |path: &str| -> Result<Vec<u8>> {
        let a = plan
            .resolved
            .find(path)
            .filter(|a| !a.is_out())
            .with_ctx(|| format!("{path} is not in the merged pack"))?;
        match a.used() {
            [one] => resolver.read(*one, a.candidate(*one).ctx("Lost the file")?.entry),
            _ => Ok(resolver.merge(a)?.bytes),
        }
    };
    finish(path, bytes(path)?, || bytes(&format!("{path}.mcmeta")).ok(), r)
}

fn finish(path: &str, bytes: Vec<u8>, settings: impl FnOnce() -> Option<Vec<u8>>, r: &AssetRequest) -> Result<Asset> {
    let number = |k: &str| r.param(k).and_then(|v| v.parse::<u32>().ok());
    let (frame, size) = (number("frame"), number("size"));
    let bytes = if path.ends_with(".png") && (frame.is_some() || size.is_some()) {
        let settings = frame.and_then(|_| settings());
        png::preview(&bytes, settings.as_deref(), frame, size)?
    } else {
        bytes
    };
    // Active content from a pack must never run inside the app.
    let mime = match mime_of(path) {
        "image/svg+xml" | "text/html" | "text/javascript" | "text/css" => "text/plain; charset=utf-8",
        _ if path.ends_with(".mcmeta") => "application/json",
        m => m,
    };
    Ok(Asset { mime, bytes, immutable: r.param("v").is_some() })
}
