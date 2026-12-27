//! Asset providers: `head`, `skin` and `skin-body`.

use crate::catalogue;
use crate::pixels;
use crate::skins::{look_of, texture};
use crate::wardrobe;
use image::RgbaImage;
use pumice_base::assets::{Asset, AssetRegistry, AssetRequest};
use pumice_base::prelude::*;

fn png(bytes: Vec<u8>, immutable: bool) -> Asset {
    Asset { mime: "image/png", bytes, immutable }
}

fn encoded(image: &RgbaImage, immutable: bool) -> Result<Asset> {
    Ok(png(pixels::encode(image)?, immutable))
}

/// The extension is optional everywhere.
fn stem(s: &str) -> &str {
    s.strip_suffix(".png").unwrap_or(s)
}

fn size(r: &AssetRequest, default: u32) -> u32 {
    r.param("s").and_then(|s| s.parse().ok()).unwrap_or(default).clamp(8, 1024)
}

async fn head(ctx: Ctx, r: AssetRequest) -> Result<Asset> {
    let (skin, _) = look_of(&ctx, stem(r.seg(0)?)).await?;
    encoded(&pixels::head(&skin, size(&r, 64)), false)
}

async fn skin(ctx: Ctx, r: AssetRequest) -> Result<Asset> {
    match r.seg(0)? {
        "account" => encoded(&look_of(&ctx, stem(r.seg(1)?)).await?.0, false),
        "catalogue" => Ok(png(catalogue::picture(&ctx, stem(&r.rest(1))).await?, true)),
        "cape" => Ok(png(texture(&ctx, stem(r.seg(1)?), 2).await?, true)),
        sha1 => {
            let sha1 = stem(sha1).to_owned();
            fsx::blocking(move || Ok(png(wardrobe::png(&ctx, &sha1)?, true))).await
        }
    }
}

async fn body(ctx: Ctx, r: AssetRequest) -> Result<Asset> {
    let height = size(&r, 256);
    if r.seg(0)? == "account" {
        let (skin, variant) = look_of(&ctx, stem(r.seg(1)?)).await?;
        return encoded(&pixels::body(&skin, variant, height), false);
    }
    if r.seg(0)? == "catalogue" {
        let skin = pixels::decode(&catalogue::picture(&ctx, stem(&r.rest(1))).await?)?;
        let variant = pixels::detect_variant(&skin);
        return encoded(&pixels::body(&skin, variant, height), true);
    }
    let sha1 = stem(r.seg(0)?).to_owned();
    // Not immutable: the arm width can be edited.
    fsx::blocking(move || {
        let variant = wardrobe::get(&ctx, &sha1)?.variant;
        encoded(&pixels::body(&wardrobe::image(&ctx, &sha1)?, variant, height), false)
    })
    .await
}

pub fn register(a: &mut AssetRegistry) {
    a.add("head", head);
    a.add("skin", skin);
    a.add("skin-body", body);
}
