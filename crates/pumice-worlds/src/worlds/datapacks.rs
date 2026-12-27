//! Data packs of a world: files in `datapacks/` plus the lists in level.dat.

use super::{World, level};
use crate::nbt::{Compound, List, NbtFile};
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::cmp::Ordering;

/// `[major, minor]`. Minor versions exist since 1.21.9; before that they are 0.
pub type PackFormat = [u32; 2];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PackMeta {
    /// Plain text.
    pub description: String,
    pub pack_format: Option<PackFormat>,
    /// Oldest and newest format the pack declares support for.
    pub min_format: Option<PackFormat>,
    pub max_format: Option<PackFormat>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Datapack {
    /// Id used by the game: `file/pack.zip`, or the name of a built-in pack.
    pub id: String,
    pub enabled: bool,
    /// File or folder in the world's `datapacks` folder. Null for packs of the game or a mod.
    pub file: Option<String>,
    pub size: Option<u64>,
    pub meta: Option<PackMeta>,
    /// Why the pack will not load.
    pub problem: Option<String>,
}

/// Parse pack.mcmeta, in any of the ways versions have been declared over the years.
pub fn parse_mcmeta(bytes: &[u8]) -> Result<PackMeta> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let v: Value = serde_json::from_slice(bytes).ctx("Reading pack.mcmeta")?;
    let pack = v.get("pack").ok_or_else(|| Error::corrupt("pack.mcmeta has no \"pack\" section"))?;
    let int = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    let format = |v: &Value, open: u32| -> Option<PackFormat> {
        match v.as_array().map(Vec::as_slice) {
            Some([a]) => Some([int(a)?, open]),
            Some([a, b, ..]) => Some([int(a)?, int(b)?]),
            Some([]) => None,
            None => Some([int(v)?, open]),
        }
    };
    let mut meta = PackMeta {
        description: pack.get("description").map(|d| crate::servers::motd::Motd::from_json(d).plain).unwrap_or_default(),
        pack_format: pack.get("pack_format").and_then(|v| format(v, 0)),
        // A maximum without a minor version covers all of them.
        min_format: pack.get("min_format").and_then(|v| format(v, 0)),
        max_format: pack.get("max_format").and_then(|v| format(v, u32::MAX)),
    };
    if meta.min_format.is_none() && meta.max_format.is_none() {
        // 1.20.2 to 1.21.8: a number, `[min, max]` or an object.
        let range = pack.get("supported_formats").and_then(|s| match s {
            Value::Array(a) => Some((int(a.first()?)?, int(a.last()?)?)),
            Value::Object(o) => Some((int(o.get("min_inclusive")?)?, int(o.get("max_inclusive")?)?)),
            v => int(v).map(|n| (n, n)),
        });
        let range = range.or(meta.pack_format.map(|[f, _]| (f, f)));
        meta.min_format = range.map(|(a, _)| [a, 0]);
        meta.max_format = range.map(|(_, b)| [b, u32::MAX]);
    }
    if meta.pack_format.is_none() && meta.min_format.is_none() {
        return Err(Error::corrupt("pack.mcmeta does not say which pack format it uses"));
    }
    Ok(meta)
}

/// Read a data pack folder or zip, checking that the game would accept it.
pub fn inspect(path: &Path) -> Result<PackMeta> {
    let misplaced = || {
        Error::invalid("pack.mcmeta is missing at the top of the pack")
            .hint("Some downloads wrap the pack in another folder. Unpack it and use the inner one.")
    };
    if path.is_dir() {
        let bytes = std::fs::read(path.join("pack.mcmeta")).map_err(|_| misplaced())?;
        return parse_mcmeta(&bytes);
    }
    let mut zip = zipx::open(path)?;
    let bytes = zipx::read_entry(&mut zip, "pack.mcmeta")?.ok_or_else(misplaced)?;
    let has_data = zip.file_names().filter_map(|n| n.ok()).any(|n| n.starts_with("data/"));
    if !has_data && zip.file_names().filter_map(|n| n.ok()).any(|n| n.starts_with("assets/")) {
        return Err(Error::invalid("This is a resource pack, not a data pack"));
    }
    parse_mcmeta(&bytes)
}

fn is_pack(path: &Path) -> bool {
    path.is_dir() || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))
}

pub fn list(w: &World) -> Result<Vec<Datapack>> {
    let file = NbtFile::load(&w.level_file())?;
    let lists = file.compound()?.compound("Data").and_then(|d| d.compound("DataPacks"));
    let get = |k: &str| lists.and_then(|l| l.list(k)).map(level::strings).unwrap_or_default();
    let (enabled, disabled) = (get("Enabled"), get("Disabled"));
    let mut out = vec![];
    let mut files: Vec<_> = std::fs::read_dir(w.dir.join("datapacks"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| is_pack(&e.path()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    files.sort_by_key(|f| f.to_lowercase());
    for name in &files {
        let path = w.dir.join("datapacks").join(name);
        let id = format!("file/{name}");
        let (meta, problem) = match inspect(&path) {
            Ok(m) => (Some(m), None),
            Err(e) => (None, Some(e.message)),
        };
        out.push(Datapack {
            // The game turns on packs it has not seen yet.
            enabled: !disabled.contains(&id),
            size: Some(if path.is_dir() { fsx::dir_size(&path) } else { path.metadata().map_or(0, |m| m.len()) }),
            file: Some(name.clone()),
            id,
            meta,
            problem,
        });
    }
    for (ids, on) in [(&enabled, true), (&disabled, false)] {
        for id in ids {
            if out.iter().any(|p| p.id == *id) {
                continue;
            }
            let gone = id.starts_with("file/");
            out.push(Datapack {
                id: id.clone(),
                enabled: on,
                file: None,
                size: None,
                meta: None,
                // i18n-texts
                problem: gone.then(|| "The file of this pack is missing".to_string()),
            });
        }
    }
    // Load order for enabled packs: later ones win.
    let rank = |p: &Datapack| enabled.iter().position(|e| *e == p.id).unwrap_or(usize::MAX);
    out.sort_by(|a, b| match b.enabled.cmp(&a.enabled) {
        Ordering::Equal => rank(a).cmp(&rank(b)),
        o => o,
    });
    Ok(out)
}

/// Put `id` in one list, or in neither.
fn place(ctx: &App, w: &World, label: &str, id: &str, enabled: Option<bool>) -> Result<()> {
    level::edit_level(ctx, w, label, |d| {
        if !d.contains("DataPacks") && d.int("DataVersion").is_none_or(|v| v < 1519) {
            return Err(Error::unsupported("Data packs need Minecraft 1.13 or later").hint("Open the world once in a newer version first."));
        }
        let packs = d.compound_or_new("DataPacks");
        for (key, wanted) in [("Enabled", Some(true)), ("Disabled", Some(false))] {
            set_member(packs, key, id, enabled.is_some() && enabled == wanted);
        }
        Ok(())
    })
}

fn set_member(packs: &mut Compound, key: &str, id: &str, member: bool) {
    let mut ids = packs.list(key).map(level::strings).unwrap_or_default();
    if ids.iter().any(|x| x == id) == member {
        return;
    }
    if member {
        ids.push(id.to_string());
    } else {
        ids.retain(|x| x != id);
    }
    packs.set(key, List::strings(ids));
}

/// Copy a pack into the world and enable it. Returns its id.
pub fn add(ctx: &App, w: &World, source: &Path) -> Result<String> {
    // Downloads land in the `datapacks` folder of the instance, and are named by their place there.
    let inside =
        (!source.is_absolute()).then(|| fsx::safe_join(&ctx.paths.game_dir(&w.instance), &source.to_string_lossy())).transpose()?;
    let source = inside.as_deref().unwrap_or(source);
    if !is_pack(source) {
        return Err(Error::invalid("A data pack is a .zip file or a folder"));
    }
    inspect(source)?;
    let name = source.file_name().and_then(|n| n.to_str()).ok_or_else(|| Error::invalid("Bad file name"))?;
    let dest = fsx::safe_join(&w.dir.join("datapacks"), &fsx::sanitize_filename(name))?;
    if dest.exists() {
        return Err(Error::conflict(format!("The world already has a data pack called \"{name}\"")).hint("Remove the old one first."));
    }
    let id = format!("file/{}", dest.file_name().unwrap_or_default().to_string_lossy());
    std::fs::create_dir_all(w.dir.join("datapacks"))?;
    let copied =
        if source.is_dir() { fsx::copy_dir(source, &dest).map(drop) } else { fsx::copy_file(source, &dest).map(drop).map_err(Error::from) };
    copied.and_then(|()| place(ctx, w, "Add a data pack", &id, Some(true))).inspect_err(|_| {
        let _ = fsx::remove_all(&dest);
    })?;
    Ok(id)
}

pub fn toggle(ctx: &App, w: &World, id: &str, enabled: bool) -> Result<()> {
    if id == "vanilla" && !enabled {
        return Err(Error::invalid("The vanilla data pack cannot be turned off"));
    }
    if !list(w)?.iter().any(|p| p.id == id) {
        return Err(Error::not_found(format!("The world has no data pack called \"{id}\"")));
    }
    place(ctx, w, if enabled { "Enable a data pack" } else { "Disable a data pack" }, id, Some(enabled))
}

pub fn remove(ctx: &App, w: &World, id: &str, permanent: bool) -> Result<()> {
    let name = id
        .strip_prefix("file/")
        .filter(|n| !n.contains(['/', '\\']))
        .ok_or_else(|| Error::invalid(format!("\"{id}\" is not a file and cannot be removed")).hint("Turn it off instead."))?;
    let path = fsx::safe_join(&w.dir.join("datapacks"), name)?;
    // The file first: when it has to stay, the world keeps using it.
    drop(w.lock(ctx)?);
    fsx::dispose(&path, permanent)?;
    place(ctx, w, "Remove a data pack", id, None)
}

#[cfg(test)]
mod tests {
    use super::super::testing;
    use super::*;

    #[test]
    fn mcmeta_versions() {
        let p = |s: &str| parse_mcmeta(s.as_bytes());
        let m = p(r#"{"pack":{"pack_format":48,"description":[{"text":"A "},{"text":"pack","color":"red"}]}}"#).unwrap();
        assert_eq!((m.description.as_str(), m.min_format, m.max_format), ("A pack", Some([48, 0]), Some([48, u32::MAX])));
        let m = p(r#"{"pack":{"pack_format":15,"supported_formats":[15,18],"description":"x"}}"#).unwrap();
        assert_eq!(m.max_format, Some([18, u32::MAX]));
        let m = p(r#"{"pack":{"pack_format":15,"supported_formats":{"min_inclusive":16,"max_inclusive":20},"description":""}}"#);
        assert_eq!(m.unwrap().min_format, Some([16, 0]));
        let m = p("\u{feff}{\"pack\":{\"min_format\":[88,1],\"max_format\":94,\"description\":\"\"}}").unwrap();
        assert_eq!((m.pack_format, m.min_format, m.max_format), (None, Some([88, 1]), Some([94, u32::MAX])));
        assert!(p("{}").is_err() && p(r#"{"pack":{}}"#).is_err() && p("nope").is_err());
    }

    #[test]
    fn add_toggle_remove() {
        let (tmp, ctx, id) = testing::app();
        for w in [testing::old_world(&ctx, &id, "a"), testing::new_world(&ctx, &id, "b")] {
            let src = tmp.path().join("Cool Pack.zip");
            let mut z = zipx::Writer::create(&src).unwrap();
            z.add_bytes("pack.mcmeta", br#"{"pack":{"pack_format":48,"description":"Cool"}}"#).unwrap();
            z.add_bytes("data/x/function/a.mcfunction", b"say hi").unwrap();
            z.finish().unwrap();
            let pack = add(&ctx, &w, &src).unwrap();
            assert_eq!(pack, "file/Cool Pack.zip");
            assert_eq!(add(&ctx, &w, &src).unwrap_err().code, ErrorCode::Conflict);
            let get = || list(&w).unwrap().into_iter().find(|p| p.id == pack);
            assert!(get().unwrap().enabled);
            toggle(&ctx, &w, &pack, false).unwrap();
            assert!(!get().unwrap().enabled);
            assert!(toggle(&ctx, &w, "vanilla", false).is_err());
            assert!(toggle(&ctx, &w, "file/other.zip", true).is_err());
            remove(&ctx, &w, &pack, true).unwrap();
            assert!(get().is_none());
            assert!(remove(&ctx, &w, "file/../level.dat", true).is_err());
            assert_eq!(list(&w).unwrap().len(), 1, "vanilla stays");
        }
        let bad = tmp.path().join("bad.zip");
        let mut z = zipx::Writer::create(&bad).unwrap();
        z.add_bytes("inner/pack.mcmeta", b"{}").unwrap();
        z.finish().unwrap();
        assert!(inspect(&bad).unwrap_err().hint.is_some());
    }
}
