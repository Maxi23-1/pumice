//! The skin the game gives to a player who has none, chosen by the UUID like the game does.
//!
//! The pictures belong to Mojang and are never shipped with Pumice: they come out of a game that is
//! installed on this computer. Without one, [`person`] draws somebody of our own.

use crate::pack::{self, Layout};
use crate::person;
use crate::pixels;
use crate::records::SkinVariant;
use crate::state::state;
use image::RgbaImage;
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::collections::HashMap;
use uuid::Uuid;

type Jar = (PathBuf, Option<i64>);

/// The built-in skins of the newest layout that is installed.
#[derive(Default)]
pub struct Builtin {
    /// Jars and when they were written. Anything new means looking again.
    seen: Vec<Jar>,
    found: Option<(Layout, HashMap<String, RgbaImage>)>,
}

/// Client jars on this computer, the one written last first.
fn jars(ctx: &Ctx) -> Vec<Jar> {
    let mut out: Vec<_> = std::fs::read_dir(ctx.paths.versions())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some(e.path().join(format!("{}.jar", e.file_name().to_str()?))))
        .filter(|p| p.is_file())
        .map(|p| {
            let at = fsx::mtime_ms(&p);
            (p, at)
        })
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.cmp(&a.0)));
    out
}

/// All built-in skins of one jar, if they are laid out like that.
fn read(jar: &Path, layout: Layout) -> Result<Option<HashMap<String, RgbaImage>>> {
    let mut zip = zipx::open(jar)?;
    let mut out = HashMap::new();
    for path in pack::slots(layout) {
        let Some(bytes) = zipx::read_entry(&mut zip, &path)? else { return Ok(None) };
        let mut image = pixels::decode(&bytes)?;
        pixels::force_opaque(&mut image);
        out.insert(path, image);
    }
    Ok(Some(out))
}

fn search(jars: &[Jar]) -> Option<(Layout, HashMap<String, RgbaImage>)> {
    // Most players are on a version with all nine people, so an old jar only counts when it is alone.
    [Layout::Eighteen, Layout::Two, Layout::Single].into_iter().find_map(|layout| {
        jars.iter().find_map(|(jar, _)| match read(jar, layout) {
            Ok(found) => found.map(|f| (layout, f)),
            Err(e) => {
                tracing::debug!("no built-in skins in {}: {e}", jar.display());
                None
            }
        })
    })
}

/// What a player without a skin looks like. Blocking.
pub fn look(ctx: &Ctx, uuid: Uuid) -> (RgbaImage, SkinVariant) {
    let st = state(ctx);
    let mut b = st.builtin.lock();
    let jars = jars(ctx);
    if b.seen != jars {
        *b = Builtin { found: search(&jars), seen: jars };
    }
    if let Some((layout, pictures)) = &b.found {
        let slot = pack::slot(uuid, *layout);
        if let Some(image) = pictures.get(&slot.path) {
            return (image.clone(), slot.variant);
        }
    }
    // The arms are right even so: they only depend on the UUID.
    let variant = pack::slot(uuid, Layout::Eighteen).variant;
    (person::draw(uuid, variant), variant)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixels::tests::numbered;
    use image::Rgba;

    fn jar(ctx: &Ctx, version: &str, layout: Layout) {
        let mut w = zipx::Writer::create(&ctx.paths.versions().join(version).join(format!("{version}.jar"))).unwrap();
        for (n, path) in pack::slots(layout).iter().enumerate() {
            let mut image = numbered(64, 64);
            image.put_pixel(0, 0, Rgba([n as u8, layout as u8, 0, 255]));
            w.add_bytes(path, &pixels::encode(&image).unwrap()).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn follows_the_uuid_and_the_installed_game() {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let who = crate::offline_uuid;
        let mark = |name: &str| {
            let (image, variant) = look(&ctx, who(name));
            (image.get_pixel(0, 0).0[..2].to_vec(), variant)
        };
        assert_eq!(look(&ctx, who("Notch")), (person::draw(who("Notch"), SkinVariant::Slim), SkinVariant::Slim));

        jar(&ctx, "1.16.5", Layout::Two);
        // `Notch` is Steve and `Steve` is Alex before 1.19.3.
        assert_eq!(mark("Notch"), (vec![1, Layout::Two as u8], SkinVariant::Classic));
        assert_eq!(mark("Steve"), (vec![0, Layout::Two as u8], SkinVariant::Slim));

        jar(&ctx, "1.20.1", Layout::Eighteen);
        jar(&ctx, "1.8.9", Layout::Two);
        // docs/research, section 2.5: slim/makena, wide/efe and slim/sunny.
        assert_eq!(mark("Notch"), (vec![4, Layout::Eighteen as u8], SkinVariant::Slim));
        assert_eq!(mark("Steve"), (vec![11, Layout::Eighteen as u8], SkinVariant::Classic));
        assert_eq!(mark("Pumice"), (vec![7, Layout::Eighteen as u8], SkinVariant::Slim));
    }
}
