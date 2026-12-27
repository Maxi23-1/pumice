//! Pictures for the UI: icons inside jars, and remote images fetched and cached here so that the
//! webview never talks to the internet itself.

use crate::source;
use crate::state::State;
use crate::{mixins, modfile};
use image::{DynamicImage, ImageFormat, ImageReader, Limits, imageops::FilterType};
use parking_lot::Mutex;
use pumice_base::assets::{Asset, AssetRegistry, AssetRequest};
use pumice_base::content::ContentLock;
use pumice_base::net::PublicDns;
use pumice_base::prelude::*;
use pumice_base::reqwest::{Client, header, redirect};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use url::Url;
use url::form_urlencoded::byte_serialize;

const ICON_PX: u32 = 96;
const MAX_BYTES: usize = 16 * 1024 * 1024;
const MAX_SIDE: u32 = 8192;
/// Remote images are looked at again after a month.
const KEEP: Duration = Duration::from_secs(30 * 24 * 3600);

fn enc(s: &str) -> String {
    // Paths need %20, not the plus sign of forms.
    byte_serialize(s.as_bytes()).collect::<String>().replace('+', "%20")
}

/// Address of the picture inside an installed file.
pub fn local_url(instance: &str, sha1: &str) -> String {
    format!("/mod-icon/{}/{sha1}", enc(instance))
}

/// Address of a remote picture, `w` pixels wide.
pub fn remote_url(url: &str, w: u32) -> String {
    format!("/remote-icon?u={}&w={w}", enc(url))
}

pub fn register(a: &mut AssetRegistry) {
    a.add("mod-icon", local);
    a.add("remote-icon", remote);
}

/// Decode with limits: a small file can claim to be a picture of a million pixels a side.
fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    let mut r = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(300 * 1024 * 1024);
    r.limits(limits);
    r.decode().map_err(|e| Error::corrupt(format!("The picture cannot be read: {e}")))
}

/// Shrink to `w`, never enlarge. Photos become JPEG, anything with transparency PNG.
fn shrink(bytes: &[u8], w: u32) -> Result<(&'static str, Vec<u8>)> {
    let img = decode(bytes)?;
    let img = if img.width() > w {
        let h = (img.height() as u64 * w as u64 / img.width() as u64).clamp(1, MAX_SIDE as u64) as u32;
        // Halving first keeps huge pictures quick; the last step decides the quality.
        let img = if img.width() > w * 4 { img.thumbnail_exact(w * 2, h * 2) } else { img };
        img.resize_exact(w, h, FilterType::CatmullRom)
    } else {
        img
    };
    let mut out = Cursor::new(Vec::new());
    let big = img.width() > 200;
    if big && !img.color().has_alpha() {
        img.to_rgb8()
            .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85))
            .map_err(|e| Error::internal(e.to_string()))?;
        return Ok(("image/jpeg", out.into_inner()));
    }
    img.to_rgba8().write_to(&mut out, ImageFormat::Png).map_err(|e| Error::internal(e.to_string()))?;
    Ok(("image/png", out.into_inner()))
}

async fn local(ctx: Ctx, r: AssetRequest) -> Result<Asset> {
    let inst = ctx.instances.find(r.seg(0)?)?;
    let sha1 = r.seg(1)?.to_string();
    if !pumice_base::store::is_sha1(&sha1) {
        return Err(Error::invalid("Not a file hash"));
    }
    fsx::blocking(move || {
        let png = ctx.paths.cache().join("mod-icons").join(format!("{sha1}.png"));
        let asset = |bytes: Vec<u8>| {
            // An empty file remembers that the picture is missing or broken.
            if bytes.is_empty() {
                Err(Error::not_found("This file has no picture"))
            } else {
                Ok(Asset { mime: "image/png", bytes, immutable: true })
            }
        };
        if let Ok(b) = std::fs::read(&png) {
            return asset(b);
        }
        let lock = ContentLock::load(&ctx, &inst.id)?;
        let entry = lock.entries.iter().find(|e| e.sha1.eq_ignore_ascii_case(&sha1)).ctx("This file is not in the instance")?;
        let disk = mixins::file_on_disk(&ctx.paths.game_dir(&inst.id), &entry.path);
        let state = ctx.ext::<State>();
        state.ready(&ctx)?;
        let bytes = match state.meta(&ctx, &sha1)? {
            Some(m) => m.icon_path.as_deref().map(|p| modfile::read_icon(&disk, p)).transpose()?.flatten(),
            None => modfile::inspect(&disk)?.icon,
        };
        let small = bytes.and_then(|b| {
            let img = decode(&b).ok()?;
            // Pixel art looks wrong when it is smoothed up, so small icons stay as they are.
            let img = if img.width().max(img.height()) > ICON_PX { img.resize(ICON_PX, ICON_PX, FilterType::CatmullRom) } else { img };
            let mut out = Cursor::new(Vec::new());
            img.to_rgba8().write_to(&mut out, ImageFormat::Png).ok()?;
            Some(out.into_inner())
        });
        let small = small.unwrap_or_default();
        fsx::write_atomic(&png, &small)?;
        asset(small)
    })
    .await
}

// ---------------------------------------------------------------- remote

#[derive(Default)]
struct Remote {
    client: OnceLock<Client>,
    /// CurseForge does not allow its data to be stored, so its pictures live in memory only.
    memory: Mutex<HashMap<String, (&'static str, Vec<u8>)>>,
}

const MAX_MEMORY: usize = 24 * 1024 * 1024;

fn allowed(ctx: &Ctx) -> Vec<String> {
    source::all(ctx).iter().flat_map(|s| s.image_hosts()).collect()
}

/// Old descriptions name pictures with http; nearly every host has them on https as well.
fn https(url: &str) -> String {
    match url.strip_prefix("http://") {
        Some(rest) if !rest.starts_with("127.0.0.1") => format!("https://{rest}"),
        _ => url.to_string(),
    }
}

/// Descriptions show pictures from anywhere, so every public https site is fine. The request
/// carries no cookies and no referrer, and `PublicDns` keeps it off the local network.
fn may_load(url: &str, hosts: &[String]) -> bool {
    source::host_allowed(url, hosts)
        || Url::parse(url).is_ok_and(|u| {
            u.scheme() == "https"
                && u.username().is_empty()
                && u.password().is_none()
                && u.port().is_none()
                && matches!(u.host(), Some(url::Host::Domain(d)) if d.contains('.') && !d.ends_with(".local"))
        })
}

async fn remote(ctx: Ctx, r: AssetRequest) -> Result<Asset> {
    let url = https(r.param("u").ctx("No picture address")?);
    let w: u32 = r.param("w").and_then(|w| w.parse().ok()).unwrap_or(ICON_PX).clamp(16, 1920);
    let hosts = allowed(&ctx);
    if !may_load(&url, &hosts) {
        return Err(Error::denied("Pictures from this address are not loaded"));
    }
    let store = !url.contains("forgecdn.net/");
    let key = hex::encode(Sha1::digest(format!("{w} {url}")));
    let state = ctx.ext::<Remote>();
    if let Some((mime, bytes)) = state.memory.lock().get(&key).cloned() {
        return Ok(Asset { mime, bytes, immutable: true });
    }
    let file = ctx.paths.cache().join("images").join(&key[..2]).join(&key);
    let f = file.clone();
    let cached = fsx::blocking(move || {
        let age = std::fs::metadata(&f).ok().and_then(|m| m.modified().ok()?.elapsed().ok());
        Ok(std::fs::read(&f).ok().map(|b| (b, age.is_some_and(|a| a < KEEP))))
    })
    .await?;
    if let Some((b, true)) = &cached {
        return Ok(Asset { mime: sniff(b), bytes: b.clone(), immutable: true });
    }
    let fresh = match fetch(&state, &url, &hosts).await {
        Ok(raw) => fsx::blocking(move || if sniff(&raw) == "image/gif" { Ok(("image/gif", raw)) } else { shrink(&raw, w) }).await,
        Err(e) => Err(e),
    };
    match (fresh, cached) {
        (Ok((mime, bytes)), _) => {
            if store {
                let b = bytes.clone();
                fsx::blocking(move || fsx::write_atomic(&file, &b)).await?;
            } else {
                let mut mem = state.memory.lock();
                if mem.values().map(|(_, b)| b.len()).sum::<usize>() + bytes.len() > MAX_MEMORY {
                    mem.clear();
                }
                mem.insert(key, (mime, bytes.clone()));
            }
            Ok(Asset { mime, bytes, immutable: true })
        }
        // Old is better than nothing when offline.
        (Err(_), Some((b, _))) => Ok(Asset { mime: sniff(&b), bytes: b, immutable: false }),
        (Err(e), None) => Err(e),
    }
}

/// Follow redirects by hand, checking every stop against the list of hosts.
async fn fetch(state: &Remote, url: &str, hosts: &[String]) -> Result<Vec<u8>> {
    let client = match state.client.get() {
        Some(c) => c,
        None => {
            let c = Client::builder()
                .user_agent(pumice_base::USER_AGENT)
                .redirect(redirect::Policy::none())
                .dns_resolver(Arc::new(PublicDns))
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(30))
                .build()?;
            state.client.get_or_init(|| c)
        }
    };
    let mut url = url.to_string();
    for _ in 0..4 {
        if !may_load(&url, hosts) {
            return Err(Error::denied("The picture moved to a site that is not allowed"));
        }
        let mut r = client.get(&url).send().await?;
        if r.status().is_redirection() {
            let next = r.headers().get(header::LOCATION).and_then(|l| l.to_str().ok()).ctx("The server sent an empty redirect")?;
            url = Url::parse(&url)?.join(next)?.into();
            continue;
        }
        if !r.status().is_success() {
            return Err(Error::network(format!("The picture is not available ({})", r.status())));
        }
        let mut out = Vec::new();
        while let Some(chunk) = r.chunk().await? {
            if out.len() + chunk.len() > MAX_BYTES {
                return Err(Error::unsupported("The picture is too large"));
            }
            out.extend_from_slice(&chunk);
        }
        return Ok(out);
    }
    Err(Error::network("The picture address redirects too many times"))
}

/// By content, never by what the server claims. SVG is not supported on purpose: it can carry scripts.
fn sniff(b: &[u8]) -> &'static str {
    match b {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modfile::tests::jar;
    use crate::scan::{self, tests::app};
    use pumice_base::instance::LoaderKind;

    fn picture(w: u32, h: u32, alpha: bool) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        let img = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([x as u8, y as u8, 9, 200])));
        let img = if alpha { img } else { DynamicImage::ImageRgb8(img.to_rgb8()) };
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[tokio::test]
    async fn icon_from_a_jar() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Fabric));
        let mods = ctx.paths.game_dir("i").join("mods");
        jar(
            &mods.join("a.jar"),
            &[("fabric.mod.json", br#"{"id":"a","version":"1","icon":"i.png"}"#), ("i.png", &picture(400, 200, true))],
        );
        jar(&mods.join("b.jar"), &[("fabric.mod.json", br#"{"id":"b","version":"1"}"#)]);
        let lock = scan::scan(&ctx, "i").await.unwrap();
        let mut assets = AssetRegistry::default();
        register(&mut assets);
        let url = local_url("i", &lock.entries[0].sha1);
        for _ in 0..2 {
            let a = assets.serve(&ctx, &url).await.unwrap();
            let img = decode(&a.bytes).unwrap();
            assert_eq!((a.mime, img.width(), img.height()), ("image/png", 96, 48));
        }
        for _ in 0..2 {
            assert!(assets.serve(&ctx, &local_url("i", &lock.entries[1].sha1)).await.is_err());
        }
        assert!(assets.serve(&ctx, "/mod-icon/i/..%2f..%2fx").await.is_err());
    }

    #[tokio::test]
    async fn remote_stays_off_the_local_network() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), None);
        let mut assets = AssetRegistry::default();
        register(&mut assets);
        for bad in [
            "https://192.168.0.1/x.png",
            "https://[::1]/x.png",
            "https://localhost/x.png",
            "https://printer.local/x.png",
            "https://user@example.com/x.png",
            "https://example.com:8443/x.png",
            "http://127.0.0.1:1/x",
            "file:///c:/x",
        ] {
            let e = assets.serve(&ctx, &remote_url(bad, 96)).await.unwrap_err();
            assert_eq!(e.code, ErrorCode::PermissionDenied, "{bad}");
        }
        assert!(may_load("https://i.imgur.com/x.png", &[]));
        assert_eq!(https("http://i.imgur.com/x.png"), "https://i.imgur.com/x.png");
    }

    #[test]
    fn shrinking() {
        let (mime, b) = shrink(&picture(1000, 500, false), 480).unwrap();
        let img = decode(&b).unwrap();
        assert_eq!((mime, img.width(), img.height()), ("image/jpeg", 480, 240));
        let (mime, b) = shrink(&picture(50, 50, true), 480).unwrap();
        assert_eq!((mime, decode(&b).unwrap().width()), ("image/png", 50), "never enlarged");
        assert!(shrink(b"<svg/>", 96).is_err());
        assert_eq!(remote_url("https://a/b c?d=1&e", 96), "/remote-icon?u=https%3A%2F%2Fa%2Fb%20c%3Fd%3D1%26e&w=96");
    }
}
