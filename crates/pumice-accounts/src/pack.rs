//! The skin of an offline account, shown with a generated resource pack.
//!
//! Players without a session get one of the built-in skins, picked from their UUID. The pack
//! replaces exactly that picture. Nobody else can see it, and it needs no mods.

use crate::options::Options;
use crate::pixels;
use crate::records::SkinVariant;
use image::RgbaImage;
use pumice_base::instance::{GameKind, Instance};
use pumice_base::prelude::*;
use pumice_base::zipx;
use uuid::Uuid;

pub const FILE: &str = "pumice-offline-skin.zip";

/// Built-in skins since 1.19.3, in the order the game picks them.
const DEFAULTS: [&str; 18] = [
    "slim/alex",
    "slim/ari",
    "slim/efe",
    "slim/kai",
    "slim/makena",
    "slim/noor",
    "slim/steve",
    "slim/sunny",
    "slim/zuri",
    "wide/alex",
    "wide/ari",
    "wide/efe",
    "wide/kai",
    "wide/makena",
    "wide/noor",
    "wide/steve",
    "wide/sunny",
    "wide/zuri",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// Before 1.8: one 64x32 picture for everyone.
    Single,
    /// 1.8 to 1.19.2: Steve or Alex.
    Two,
    /// 1.19.3 and later.
    Eighteen,
}

/// The facts of a game version that a pack depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Target {
    layout: Layout,
    format: u32,
}

/// One built-in picture of the game, and the arms it is drawn with.
pub struct Slot {
    pub path: String,
    pub variant: SkinVariant,
}

/// Paths of all built-in skins inside a client jar.
pub fn slots(layout: Layout) -> Vec<String> {
    let texture = |name: &str| format!("assets/minecraft/textures/entity/{name}.png");
    match layout {
        Layout::Single => vec![texture("steve")],
        Layout::Two => vec![texture("alex"), texture("steve")],
        Layout::Eighteen => DEFAULTS.iter().map(|n| texture(&format!("player/{n}"))).collect(),
    }
}

/// `java.util.UUID.hashCode()`
fn java_hash(uuid: Uuid) -> i32 {
    let (hi, lo) = uuid.as_u64_pair();
    let x = hi ^ lo;
    ((x >> 32) as i32) ^ (x as i32)
}

/// The built-in skin the game picks for a player.
pub fn slot(uuid: Uuid, layout: Layout) -> Slot {
    let texture = |name: &str| format!("assets/minecraft/textures/entity/{name}.png");
    match layout {
        Layout::Single => Slot { path: texture("steve"), variant: SkinVariant::Classic },
        Layout::Two if java_hash(uuid) & 1 == 1 => Slot { path: texture("alex"), variant: SkinVariant::Slim },
        Layout::Two => Slot { path: texture("steve"), variant: SkinVariant::Classic },
        Layout::Eighteen => {
            let name = DEFAULTS[java_hash(uuid).rem_euclid(18) as usize];
            let variant = if name.starts_with("slim") { SkinVariant::Slim } else { SkinVariant::Classic };
            Slot { path: texture(&format!("player/{name}")), variant }
        }
    }
}

/// `1.20.1` -> `(1, 20, 1)`. `None` for snapshots.
pub fn release(mc: &str) -> Option<(u32, u32, u32)> {
    let mut parts = mc.split(['-', ' ']).next()?.split('.').map(|p| p.parse::<u32>());
    let major = parts.next()?.ok()?;
    let minor = parts.next()?.ok()?;
    let patch = parts.next().unwrap_or(Ok(0)).ok()?;
    Some((major, minor, patch))
}

/// Resource pack formats of versions whose jar does not name it, or is not installed yet.
fn known_format(v: (u32, u32, u32)) -> Option<u32> {
    const LAST: [((u32, u32, u32), u32); 24] = [
        ((1, 8, 9), 1),
        ((1, 10, 2), 2),
        ((1, 12, 2), 3),
        ((1, 14, 4), 4),
        ((1, 16, 1), 5),
        ((1, 16, 5), 6),
        ((1, 17, 1), 7),
        ((1, 18, 2), 8),
        ((1, 19, 2), 9),
        ((1, 19, 3), 12),
        ((1, 19, 4), 13),
        ((1, 20, 1), 15),
        ((1, 20, 2), 18),
        ((1, 20, 4), 22),
        ((1, 20, 6), 32),
        ((1, 21, 1), 34),
        ((1, 21, 3), 42),
        ((1, 21, 4), 46),
        ((1, 21, 5), 55),
        ((1, 21, 6), 63),
        ((1, 21, 8), 64),
        ((1, 21, 10), 69),
        ((1, 21, 11), 75),
        // The new numbering starts with 26; nothing between is known.
        ((25, 0, 0), 0),
    ];
    LAST.iter().find(|(last, _)| v <= *last).map(|(_, f)| *f).filter(|f| *f > 0)
}

/// `version.json` inside the client jar is the best source. It exists since 1.14.
fn format_from_jar(jar: &Path) -> Option<u32> {
    let v: Value = zipx::read_json(&mut zipx::open(jar).ok()?, "version.json").ok()??;
    let p = &v["pack_version"];
    p.as_u64().or_else(|| p["resource"].as_u64()).or_else(|| p["resource_major"].as_u64()).and_then(|n| u32::try_from(n).ok())
}

fn target(ctx: &Ctx, mc: &str) -> Result<Target> {
    let version = release(mc);
    if version.is_some_and(|v| v < (1, 6, 1)) {
        return Err(Error::unsupported(format!("Minecraft {mc} is too old for resource packs"))
            .key("error.skins.tooOld")
            .hint("Offline skins work from 1.6.1 on."));
    }
    let jar = ctx.paths.versions().join(mc).join(format!("{mc}.jar"));
    let format = format_from_jar(&jar).or_else(|| version.and_then(known_format)).ok_or_else(|| {
        Error::unsupported(format!("Pumice needs the files of Minecraft {mc} to make a pack for it"))
            .key("error.skins.notInstalled")
            .hint("Install or start this instance once, then try again.")
    })?;
    let layout = if version.is_some_and(|v| v < (1, 8, 0)) {
        Layout::Single
    } else if format >= 12 {
        Layout::Eighteen
    } else {
        Layout::Two
    };
    Ok(Target { layout, format })
}

fn mcmeta(format: u32) -> Value {
    let description = "Your offline skin, visible only on this computer. Made by Pumice.";
    // A new pair of fields replaced `pack_format` during the snapshots of format 65.
    if format >= 65 {
        json!({ "pack": { "description": description, "min_format": format, "max_format": format } })
    } else {
        json!({ "pack": { "description": description, "pack_format": format } })
    }
}

/// How the game names our pack in `options.txt`.
fn entry(format: u32) -> String {
    // 1.13 introduced the prefix.
    if format >= 4 { format!("file/{FILE}") } else { FILE.to_owned() }
}

/// Skins for one instance, most important first: two accounts can share the same built-in skin.
pub struct Wearer {
    pub uuid: Uuid,
    pub skin: RgbaImage,
    pub variant: SkinVariant,
}

fn check(inst: &Instance) -> Result<()> {
    if inst.game == GameKind::Java {
        return Ok(());
    }
    Err(Error::unsupported("Only Minecraft: Java Edition instances can show an offline skin").key("error.skins.notJava"))
}

/// Write the pack and enable it, or remove it when nobody wears anything. Blocking.
pub fn sync(ctx: &Ctx, inst: &Instance, wearers: &[Wearer]) -> Result<()> {
    check(inst)?;
    let game = ctx.paths.game_dir(&inst.id);
    let path = game.join("resourcepacks").join(FILE);
    let options_file = game.join("options.txt");
    let mut options = Options::read(&options_file)?;
    let mut enabled = options.list("resourcePacks")?;
    let before = enabled.clone();
    enabled.retain(|p| p != FILE && p.strip_prefix("file/") != Some(FILE));

    if wearers.is_empty() {
        if enabled != before {
            options.set_list("resourcePacks", &enabled);
            options.write(&options_file)?;
        }
        return fsx::remove_all(&path).map_err(in_use);
    }

    let target = target(ctx, &inst.mc_version)?;
    let tmp = path.with_extension("zip.tmp");
    let mut zip = zipx::Writer::create(&tmp)?;
    zip.add_bytes("pack.mcmeta", &serde_json::to_vec_pretty(&mcmeta(target.format))?)?;
    let mut done = std::collections::HashSet::new();
    for w in wearers {
        let slot = slot(w.uuid, target.layout);
        if !done.insert(slot.path.clone()) {
            continue;
        }
        let mut skin = pixels::convert_arms(&w.skin, w.variant, slot.variant);
        pixels::force_opaque(&mut skin);
        if target.layout == Layout::Single {
            skin = pixels::to_legacy(&skin);
        }
        zip.add_bytes(&slot.path, &pixels::encode(&skin)?)?;
    }
    zip.finish()?;
    fsx::rename_retry(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        in_use(e.into())
    })?;

    if enabled.is_empty() && target.format >= 4 {
        enabled.push("vanilla".into());
    }
    // The last pack wins.
    enabled.push(entry(target.format));
    if enabled != before {
        options.set_list("resourcePacks", &enabled);
        options.write(&options_file)?;
    }
    Ok(())
}

fn in_use(e: Error) -> Error {
    e.context("The skin pack could not be changed").hint("Close the game if this instance is running, then try again.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offline::uuid_of;
    use crate::pixels::tests::{numbered, slim_skin};

    #[test]
    fn slots_match_the_game() {
        for (name, index) in [("Notch", 4), ("jeb_", 1), ("Steve", 11), ("Player", 13), ("Pumice", 7)] {
            let want = format!("assets/minecraft/textures/entity/player/{}.png", DEFAULTS[index]);
            assert_eq!(slot(uuid_of(name), Layout::Eighteen).path, want, "{name}");
        }
        assert!(slot(uuid_of("Notch"), Layout::Two).path.ends_with("entity/steve.png"));
        assert!(slot(uuid_of("Steve"), Layout::Two).path.ends_with("entity/alex.png"));
        assert!(slot(uuid_of("Steve"), Layout::Single).path.ends_with("entity/steve.png"));
    }

    #[test]
    fn versions() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        let t = |mc| target(&ctx, mc).unwrap();
        assert_eq!(t("1.7.10"), Target { layout: Layout::Single, format: 1 });
        assert_eq!(t("1.8"), Target { layout: Layout::Two, format: 1 });
        assert_eq!(t("1.19.2"), Target { layout: Layout::Two, format: 9 });
        assert_eq!(t("1.19.3"), Target { layout: Layout::Eighteen, format: 12 });
        assert_eq!(t("1.21.11"), Target { layout: Layout::Eighteen, format: 75 });
        assert_eq!(target(&ctx, "1.5.2").unwrap_err().key.as_deref(), Some("error.skins.tooOld"));
        assert_eq!(target(&ctx, "26.4.1").unwrap_err().key.as_deref(), Some("error.skins.notInstalled"));

        // The jar decides when it is there.
        for (mc, pack, format) in [
            ("26.4.1", json!({"resource_major": 104, "resource_minor": 0, "data_major": 110}), 104),
            ("1.20.1", json!({"resource": 15, "data": 15}), 15),
            ("20w51a", json!(7), 7),
        ] {
            let jar = ctx.paths.versions().join(mc).join(format!("{mc}.jar"));
            let mut z = zipx::Writer::create(&jar).unwrap();
            z.add_bytes("version.json", json!({ "pack_version": pack }).to_string().as_bytes()).unwrap();
            z.finish().unwrap();
            assert_eq!(t(mc).format, format);
        }
    }

    #[test]
    fn pack_is_written_enabled_and_removed() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(dir.path());
        let inst = |mc: &str| ctx.instances.create(Instance::new(String::new(), mc.into(), mc.into(), None)).unwrap();
        let wear = |name: &str, skin: RgbaImage, variant| Wearer { uuid: uuid_of(name), skin, variant };

        let new = inst("1.21.11");
        let options = ctx.paths.game_dir(&new.id).join("options.txt");
        std::fs::write(&options, "lang:es_ar\nresourcePacks:[\"vanilla\",\"file/A.zip\"]\n").unwrap();
        // Notch gets a slim body, so classic arms are converted.
        sync(&ctx, &new, &[wear("Notch", numbered(64, 64), SkinVariant::Classic)]).unwrap();
        sync(&ctx, &new, &[wear("Notch", numbered(64, 64), SkinVariant::Classic)]).unwrap();
        let text = std::fs::read_to_string(&options).unwrap();
        assert_eq!(text, format!("lang:es_ar\nresourcePacks:[\"vanilla\",\"file/A.zip\",\"file/{FILE}\"]\n"));
        let zip_path = ctx.paths.game_dir(&new.id).join("resourcepacks").join(FILE);
        let mut zip = zipx::open(&zip_path).unwrap();
        let meta: Value = zipx::read_json(&mut zip, "pack.mcmeta").unwrap().unwrap();
        assert_eq!((meta["pack"]["min_format"].as_u64(), meta["pack"].get("pack_format")), (Some(75), None));
        let png = zipx::read_entry(&mut zip, "assets/minecraft/textures/entity/player/slim/makena.png").unwrap().unwrap();
        let (png, source) = (pixels::decode(&png).unwrap(), numbered(64, 64));
        assert_eq!(png.get_pixel(51, 20), source.get_pixel(52, 20), "the back of a slim arm starts one pixel earlier");
        assert_eq!(png.get_pixel(54, 20)[3], 255, "no transparency in the base layer");
        assert_eq!(zip.len(), 2, "only the slot of this player is replaced");
        drop(zip);

        sync(&ctx, &new, &[]).unwrap();
        assert!(!zip_path.exists());
        assert!(!std::fs::read_to_string(&options).unwrap().contains(FILE));

        let old = inst("1.7.10");
        sync(&ctx, &old, &[wear("Steve", slim_skin(), SkinVariant::Slim)]).unwrap();
        let game = ctx.paths.game_dir(&old.id);
        assert!(std::fs::read_to_string(game.join("options.txt")).unwrap().contains(&format!("resourcePacks:[\"{FILE}\"]")));
        let mut zip = zipx::open(&game.join("resourcepacks").join(FILE)).unwrap();
        let png = zipx::read_entry(&mut zip, "assets/minecraft/textures/entity/steve.png").unwrap().unwrap();
        assert_eq!(image::load_from_memory(&png).unwrap().to_rgba8().dimensions(), (64, 32));
    }
}
