//! Pictures and sounds of a draft:
//! * `/studio/<id>/now/<path>`: the file as the pack has it, or that of the game;
//! * `/studio/<id>/was/<path>`: the file of the game;
//! * `/studio/<id>/item/<namespace>/<item>` and `/studio/<id>/model/<namespace>/<model>`: drawn with the pack.
//!
//! `?frame=0` cuts the first picture out of an animation, `?size=64` shrinks and `?s=128` draws at a size.

use super::draft;
use super::vanilla::{self, Layers, Objects};
use crate::png;
use pumice_base::assets::{Asset, AssetRequest, mime_of};
use pumice_base::prelude::*;
use pumice_game::icons::{self, Files, Item};

pub async fn serve(ctx: Ctx, r: AssetRequest) -> Result<Asset> {
    let order = vanilla::order(&ctx).await;
    fsx::blocking(move || {
        let d = draft::load(&ctx, r.seg(0)?)?;
        let l = Layers::of(&ctx, &d, order.as_deref())?;
        read(&l, &r)
    })
    .await
}

fn read(l: &Layers, r: &AssetRequest) -> Result<Asset> {
    let number = |k: &str| r.param(k).and_then(|v| v.parse::<u32>().ok());
    let immutable = r.param("v").is_some();
    let path = r.rest(2);
    let missing = || Error::not_found(format!("There is no {path} in this version"));
    let bytes = match r.seg(1)? {
        "item" | "model" => {
            let size = number("s").unwrap_or(128).clamp(16, 512);
            let (ns, id) = (r.seg(2)?, r.rest(3));
            let image = if r.seg(1)? == "model" {
                icons::model(l, &format!("{ns}:{id}"), size)
            } else {
                icons::item(&[l], &Item { namespace: ns.into(), id, ..Default::default() }, size)
            };
            return Ok(Asset { mime: "image/png", bytes: icons::png(&image.ok_or_else(missing)?)?, immutable });
        }
        "now" => l.read(&path),
        "was" => l.was(&path),
        _ => return Err(Error::invalid("Not an address of a texture pack")),
    };
    let object = || Objects::of(&l.vanilla.as_ref()?.jar)?.read(path.strip_prefix("assets/")?);
    let bytes = bytes.or_else(object).ok_or_else(missing)?;
    let (frame, size) = (number("frame"), number("size"));
    let bytes = if path.ends_with(".png") && (frame.is_some() || size.is_some()) {
        let meta = frame.and_then(|_| l.read(&format!("{path}.mcmeta")));
        // Only real animations are cut: a tall texture of a door or a mob is one picture.
        png::preview(&bytes, meta.as_deref(), frame.filter(|_| meta.is_some()), size)?
    } else {
        bytes
    };
    let mime = match mime_of(&path) {
        m @ ("image/png" | "audio/ogg") => m,
        _ => "text/plain; charset=utf-8",
    };
    Ok(Asset { mime, bytes, immutable })
}
