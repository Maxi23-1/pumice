//! What a world loses when a mod goes away: which chunks, players and containers hold things from
//! a namespace.
//!
//! Chunks are read once. What was found per region file is stored in the database with the size
//! and time of the file, so the next question about any mod is answered without reading them again.

use super::{ChunkPart, Dimension, World};
use crate::nbt::NbtFile;
use crate::region::{self, Region};
use pumice_base::prelude::*;
use pumice_base::rusqlite::OptionalExtension;
use pumice_base::tasks::Unit;
use pumice_base::zipx;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};

const MIGRATIONS: &[&str] = &["CREATE TABLE world_index (path TEXT PRIMARY KEY, stamp TEXT NOT NULL, found TEXT NOT NULL) WITHOUT ROWID;"];
/// Bump when the walker learns something new, so that old entries are read again.
const VERSION: u32 = 1;
/// Folders inside mods that belong to the game or to shared conventions, never to the mod.
const SHARED: &[&str] = &["minecraft", "c", "forge", "neoforge", "fabric", "quilt", "common", "realms", "curios", "trinkets"];

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImpactParams {
    pub instance: String,
    /// Files whose removal is being considered, relative to the game folder: `mods/create.jar`.
    #[serde(default)]
    pub paths: Vec<String>,
    /// Namespaces to look for, in addition to those found in the files.
    #[serde(default)]
    pub namespaces: Vec<String>,
    /// World folders to look at. Empty for all.
    #[serde(default)]
    pub worlds: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorldImpactReport {
    /// Namespaces that were looked for. Empty when the files add nothing that worlds can hold.
    pub namespaces: Vec<String>,
    /// Worlds that would lose something, most affected first.
    pub worlds: Vec<WorldImpact>,
    /// Worlds that hold nothing from these mods.
    pub safe: usize,
    /// Worlds that cannot be checked: saved before 1.13, when blocks had numbers instead of names.
    pub unknown: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorldImpact {
    pub folder: String,
    /// Chunks that hold anything from these mods.
    pub chunks: usize,
    pub total_chunks: usize,
    /// Most common first, by number of chunks.
    pub blocks: Vec<Affected>,
    pub entities: Vec<Affected>,
    /// Items in chests, on the ground and carried by players.
    pub items: Vec<Affected>,
    pub biomes: Vec<Affected>,
    /// Players who carry or wear something from these mods.
    pub players: usize,
    /// Dimensions that only exist because of these mods.
    pub dimensions: Vec<String>,
    /// Some affected places, to go and look.
    pub places: Vec<Place>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Affected {
    /// `create:shaft`.
    pub id: String,
    /// Chunks, or players for carried items, that hold it.
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Place {
    pub dimension: String,
    /// Block coordinates of the middle of a chunk.
    pub x: i32,
    pub z: i32,
}

// ---- what a piece of NBT mentions ------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum What {
    Block,
    Entity,
    Item,
    Biome,
}

/// Which part of a chunk the walker is in; decides what an `id` or `Name` there means.
#[derive(Clone, Copy, PartialEq)]
enum Zone {
    Other,
    Blocks,
    Biomes,
    /// List of block entities: their own `id` repeats the block, ids further down are items.
    BlockEntities,
    Entities,
    Inside,
}

/// Calls `see` for every namespaced name that matters, without building a tree: a world has
/// gigabytes of NBT and only the names are interesting. Returns `None` for malformed data.
fn walk<'a>(raw: &'a [u8], see: &mut dyn FnMut(What, &'a str)) -> Option<()> {
    let mut r = Walker { raw, at: 0 };
    if r.byte()? != 10 {
        return None;
    }
    r.skip_str()?;
    r.compound(Zone::Other, 0, see)
}

struct Walker<'a> {
    raw: &'a [u8],
    at: usize,
}

impl<'a> Walker<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.raw.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn len(&mut self) -> Option<usize> {
        usize::try_from(i32::from_be_bytes(self.take(4)?.try_into().ok()?)).ok().or(Some(0))
    }
    fn str(&mut self) -> Option<&'a [u8]> {
        let n = u16::from_be_bytes(self.take(2)?.try_into().ok()?);
        self.take(n.into())
    }
    fn skip_str(&mut self) -> Option<()> {
        self.str().map(drop)
    }

    fn compound(&mut self, zone: Zone, depth: u32, see: &mut dyn FnMut(What, &'a str)) -> Option<()> {
        // The game itself stops at 512.
        if depth > 512 {
            return None;
        }
        loop {
            let kind = self.byte()?;
            if kind == 0 {
                return Some(());
            }
            let key = self.str()?;
            if kind == 8 {
                let value = self.str()?;
                let what = match (zone, key) {
                    (Zone::Blocks, b"Name") => Some(What::Block),
                    (Zone::BlockEntities, b"id") => Some(What::Block),
                    (Zone::Entities, b"id") => Some(What::Entity),
                    // `Item` is the item of old item frames and dropped stacks.
                    (Zone::Inside | Zone::Other, b"id" | b"Item") => Some(What::Item),
                    _ => None,
                };
                if let Some(w) = what {
                    name(value, w, see);
                }
                continue;
            }
            let inner = match key {
                b"block_states" | b"Palette" | b"palette" if zone != Zone::Inside => {
                    // Biome palettes have the same name but sit inside `biomes`.
                    if zone == Zone::Biomes { Zone::Biomes } else { Zone::Blocks }
                }
                b"biomes" => Zone::Biomes,
                b"block_entities" | b"TileEntities" => Zone::BlockEntities,
                b"Entities" | b"entities" | b"Passengers" => Zone::Entities,
                _ => match zone {
                    Zone::BlockEntities | Zone::Entities | Zone::Inside => Zone::Inside,
                    z => z,
                },
            };
            self.value(kind, inner, depth + 1, see)?;
        }
    }

    fn value(&mut self, kind: u8, zone: Zone, depth: u32, see: &mut dyn FnMut(What, &'a str)) -> Option<()> {
        match kind {
            1 => self.take(1).map(drop),
            2 => self.take(2).map(drop),
            3 | 5 => self.take(4).map(drop),
            4 | 6 => self.take(8).map(drop),
            7 => {
                let n = self.len()?;
                self.take(n).map(drop)
            }
            8 => {
                let s = self.str()?;
                if zone == Zone::Biomes {
                    name(s, What::Biome, see);
                }
                Some(())
            }
            9 => {
                if depth > 512 {
                    return None;
                }
                let kind = self.byte()?;
                let n = self.len()?;
                if kind == 0 {
                    return Some(());
                }
                for _ in 0..n {
                    self.value(kind, zone, depth + 1, see)?;
                }
                Some(())
            }
            10 => self.compound(zone, depth, see),
            11 => {
                let n = self.len()?;
                self.take(n.checked_mul(4)?).map(drop)
            }
            12 => {
                let n = self.len()?;
                self.take(n.checked_mul(8)?).map(drop)
            }
            _ => None,
        }
    }
}

/// Names of the game itself are left out: they can never be lost and they are nearly all of them.
fn name<'a>(raw: &'a [u8], what: What, see: &mut dyn FnMut(What, &'a str)) {
    if raw.starts_with(b"minecraft:") {
        return;
    }
    let Ok(s) = std::str::from_utf8(raw) else { return };
    let Some((ns, path)) = s.split_once(':') else { return };
    let ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-./".contains(&b));
    if ok(ns) && ok(path) {
        see(what, s);
    }
}

// ---- index -----------------------------------------------------------------------------------

/// Everything foreign in one region file, or in the player files of a world.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Found {
    /// Chunks in the file.
    n: usize,
    /// Chunks whose blocks have numbers instead of names.
    old: usize,
    /// Per namespace.
    ns: BTreeMap<String, Names>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Names {
    b: BTreeMap<String, usize>,
    e: BTreeMap<String, usize>,
    i: BTreeMap<String, usize>,
    m: BTreeMap<String, usize>,
    /// Chunks (or players) with anything of this namespace.
    at: Vec<(i32, i32)>,
}

impl Found {
    fn add(&mut self, seen: &BTreeSet<(What, &str)>, at: (i32, i32)) {
        for (what, id) in seen {
            let (ns, path) = id.split_once(':').unwrap_or((id, ""));
            let names = self.ns.entry(ns.to_string()).or_default();
            let map = match what {
                What::Block => &mut names.b,
                What::Entity => &mut names.e,
                What::Item => &mut names.i,
                What::Biome => &mut names.m,
            };
            *map.entry(path.to_string()).or_default() += 1;
            if names.at.last() != Some(&at) {
                names.at.push(at);
            }
        }
    }
}

fn read_region(path: &Path) -> Result<Found> {
    let mut r = Region::open(path)?;
    let mut out = Found::default();
    for e in r.chunks().copied().collect::<Vec<_>>() {
        out.n += 1;
        // A damaged chunk is a problem of its own (see `worlds.health`), not a reason to stop.
        let Ok(Some(raw)) = r.read(e.x, e.z) else { continue };
        let mut seen = BTreeSet::new();
        let _ = walk(&raw, &mut |w, s| {
            seen.insert((w, s));
        });
        // Up to 1.12 a section had `Blocks`, an array of numbers.
        if seen.is_empty() && raw.windows(8).any(|w| w == b"\0\x06Blocks") {
            out.old += 1;
        }
        out.add(&seen, (e.x, e.z));
    }
    Ok(out)
}

fn read_players(w: &World) -> Found {
    let mut out = Found::default();
    let mut files: Vec<PathBuf> = w.player_files().into_iter().map(|(_, p)| p).collect();
    // Single-player worlds before 26.1 keep the owner in level.dat.
    files.push(w.level_file());
    for (i, f) in files.iter().enumerate() {
        let Ok(raw) = NbtFile::load(f).and_then(|n| n.to_raw()) else { continue };
        let mut seen = BTreeSet::new();
        let _ = walk(&raw, &mut |_, s| {
            seen.insert((What::Item, s));
        });
        out.n += 1;
        out.add(&seen, (i as i32, 0));
    }
    out
}

fn stamp(files: &[&Path]) -> String {
    let mut s = format!("v{VERSION}");
    for f in files {
        let size = f.metadata().map_or(0, |m| m.len());
        s += &format!(";{size}:{}", fsx::mtime_ms(f).unwrap_or(0));
    }
    s
}

/// Read `path` through the index.
fn indexed(ctx: &App, path: &Path) -> Result<Found> {
    let (key, stamp) = (path.to_string_lossy().into_owned(), stamp(&[path]));
    let old: Option<String> = ctx.db.with(|c| {
        Ok(c.prepare_cached("SELECT found FROM world_index WHERE path = ?1 AND stamp = ?2")?
            .query_row((&key, &stamp), |r| r.get(0))
            .optional()?)
    })?;
    if let Some(f) = old.and_then(|t| serde_json::from_str(&t).ok()) {
        return Ok(f);
    }
    let found = read_region(path)?;
    let text = serde_json::to_string(&found)?;
    ctx.db.with(|c| Ok(c.prepare_cached("INSERT OR REPLACE INTO world_index VALUES(?1, ?2, ?3)")?.execute((&key, &stamp, &text))?))?;
    Ok(found)
}

// ---- mods ------------------------------------------------------------------------------------

/// Namespaces a mod file owns: those it brings block states, item models or texts for.
pub fn namespaces_of(jar: &Path) -> Result<BTreeSet<String>> {
    let mut zip = zipx::open(jar)?;
    let mut out = BTreeSet::new();
    for i in 0..zip.len() {
        let Ok(e) = zip.by_index_raw(i) else { continue };
        let Ok(name) = e.name() else { continue };
        let mut parts = name.split('/');
        let (Some(root), Some(ns), Some(kind), Some(_)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { continue };
        let owns = match root {
            "assets" => matches!(kind, "blockstates" | "items" | "lang"),
            "data" => matches!(kind, "dimension" | "dimension_type" | "worldgen"),
            _ => false,
        };
        if owns && !SHARED.contains(&ns) {
            out.insert(ns.to_string());
        }
    }
    Ok(out)
}

// ---- report ----------------------------------------------------------------------------------

fn top(all: BTreeMap<String, usize>) -> Vec<Affected> {
    let mut v: Vec<_> = all.into_iter().map(|(id, count)| Affected { id, count }).collect();
    v.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.id.cmp(&b.id)));
    v.truncate(40);
    v
}

pub fn scan(ctx: &App, instance: &str, p: &ImpactParams, task: &TaskCtx) -> Result<WorldImpactReport> {
    ctx.db.migrate("world_index", MIGRATIONS)?;
    let game = ctx.paths.game_dir(instance);
    let mut wanted: BTreeSet<String> = p.namespaces.iter().filter(|n| *n != "minecraft").cloned().collect();
    for path in &p.paths {
        wanted.extend(namespaces_of(&fsx::safe_join(&game, path)?)?);
    }
    let mut report = WorldImpactReport { namespaces: wanted.iter().cloned().collect(), ..Default::default() };
    if wanted.is_empty() {
        return Ok(report);
    }
    let worlds: Vec<World> = if p.worlds.is_empty() {
        let dir = super::saves_dir(ctx, instance);
        let mut names: Vec<String> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().join("level.dat").is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names.iter().map(|n| World::find(ctx, instance, n)).collect::<Result<_>>()?
    } else {
        p.worlds.iter().map(|n| World::find(ctx, instance, n)).collect::<Result<_>>()?
    };

    let files: Vec<(usize, Dimension, PathBuf)> = worlds
        .iter()
        .enumerate()
        .flat_map(|(i, w)| w.dimensions().into_iter().map(move |d| (i, d)))
        .flat_map(|(i, d)| {
            // Points of interest repeat what the blocks already say.
            let parts = [ChunkPart::Region, ChunkPart::Entities];
            let all: Vec<_> = parts.iter().flat_map(|p| region::list(&d.dir.join(p.folder()))).collect();
            all.into_iter().map(move |(_, _, path)| (i, d.clone(), path))
        })
        .collect();
    task.total(files.len() as u64, Unit::Items);

    let next = AtomicUsize::new(0);
    let work = || -> Result<Vec<(usize, Found)>> {
        let mut out = vec![];
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some((_, _, path)) = files.get(at) else { return Ok(out) };
            task.check()?;
            match indexed(ctx, path) {
                Ok(f) => out.push((at, f)),
                Err(e) => tracing::warn!("skipping {}: {e}", path.display()),
            }
            task.advance(1);
        }
    };
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8).min(files.len().max(1));
    let mut found = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        let mut all = vec![];
        for j in jobs {
            all.extend(j.join().map_err(|_| Error::internal("Reading chunks failed"))??);
        }
        Ok::<_, Error>(all)
    })?;
    // Threads finish in any order; the report must not depend on it.
    found.sort_by_key(|(at, _)| *at);

    for (i, w) in worlds.iter().enumerate() {
        let mut r = WorldImpact { folder: w.folder.clone(), ..Default::default() };
        let (mut b, mut e, mut it, mut m) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        // Blocks and entities of one chunk live in different files.
        let mut chunks: BTreeSet<(&str, i32, i32)> = BTreeSet::new();
        let mut old = 0;
        let players = read_players(w);
        for (at, f) in &found {
            let (_, dim, path) = files.get(*at).filter(|f| f.0 == i).map_or((0, None, None), |f| (f.0, Some(&f.1), Some(&f.2)));
            let (Some(dim), Some(path)) = (dim, path) else { continue };
            if path.parent().is_some_and(|p| p.ends_with("region")) {
                r.total_chunks += f.n;
            }
            old += f.old;
            for (ns, names) in f.ns.iter().filter(|(ns, _)| wanted.contains(*ns)) {
                let add = |to: &mut BTreeMap<String, usize>, from: &BTreeMap<String, usize>| {
                    from.iter().for_each(|(k, n)| *to.entry(format!("{ns}:{k}")).or_default() += n);
                };
                add(&mut b, &names.b);
                add(&mut e, &names.e);
                add(&mut it, &names.i);
                add(&mut m, &names.m);
                chunks.extend(names.at.iter().map(|(x, z)| (dim.id.as_str(), *x, *z)));
            }
        }
        let mut carriers = BTreeSet::new();
        for (ns, names) in players.ns.iter().filter(|(ns, _)| wanted.contains(*ns)) {
            names.i.iter().for_each(|(k, n)| *it.entry(format!("{ns}:{k}")).or_default() += n);
            carriers.extend(names.at.iter().copied());
        }
        r.players = carriers.len();
        r.chunks = chunks.len();
        r.dimensions =
            w.dimensions().into_iter().map(|d| d.id).filter(|d| d.split_once(':').is_some_and(|(ns, _)| wanted.contains(ns))).collect();
        let step = (chunks.len() / 5).max(1);
        r.places =
            chunks.iter().step_by(step).take(5).map(|(d, x, z)| Place { dimension: d.to_string(), x: x * 16 + 8, z: z * 16 + 8 }).collect();
        (r.blocks, r.entities, r.items, r.biomes) = (top(b), top(e), top(it), top(m));
        if r.chunks > 0 || r.players > 0 || !r.dimensions.is_empty() {
            report.worlds.push(r);
        } else if old > 0 {
            report.unknown.push(w.folder.clone());
        } else {
            report.safe += 1;
        }
    }
    report.worlds.sort_by(|a, b| b.chunks.cmp(&a.chunks).then_with(|| a.folder.cmp(&b.folder)));
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use crate::nbt::{Compression, snbt};

    fn put(dir: &Path, part: &str, x: i32, z: i32, text: &str) {
        let file = Region::path_for(&dir.join(part), x, z);
        let tag = snbt::parse(text).unwrap();
        let raw = NbtFile::new(tag.as_compound().unwrap().clone(), Compression::None).to_raw().unwrap();
        Region::open(&file).unwrap().write(BTreeMap::from([((x, z), Some(raw))])).unwrap();
    }

    fn jar(path: &Path, names: &[&str]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut w = zipx::Writer::create(path).unwrap();
        names.iter().for_each(|n| w.add_bytes(n, b"{}").unwrap());
        w.finish().unwrap();
    }

    const CHUNK: &str = r#"{DataVersion:4189,sections:[{Y:0b,block_states:{palette:[{Name:"minecraft:stone"},{Name:"create:shaft",Properties:{axis:"x"}}]},biomes:{palette:["minecraft:plains","terra:mesa"]}}],
        block_entities:[{id:"create:belt",x:1,Items:[{id:"create:wrench",count:1},{id:"minecraft:dirt",count:3}]},{id:"minecraft:chest",Items:[{id:"farm:tomato",count:2}]}],Heightmaps:{MOTION_BLOCKING:[L;1L,2L]}}"#;

    #[test]
    fn tells_blocks_items_entities_and_biomes_apart() {
        let tag = snbt::parse(CHUNK).unwrap();
        let raw = NbtFile::new(tag.as_compound().unwrap().clone(), Compression::None).to_raw().unwrap();
        let mut seen = vec![];
        walk(&raw, &mut |w, s| seen.push((w, s))).unwrap();
        seen.sort();
        assert_eq!(
            seen,
            [
                (What::Block, "create:belt"),
                (What::Block, "create:shaft"),
                (What::Item, "create:wrench"),
                (What::Item, "farm:tomato"),
                (What::Biome, "terra:mesa")
            ]
        );
        // Cut anywhere: an answer or nothing, never a panic.
        for n in 0..raw.len() {
            let _ = walk(&raw[..n], &mut |_, _| {});
        }
    }

    #[test]
    fn owned_namespaces_only() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("mods/create.jar");
        jar(
            &f,
            &[
                "assets/create/blockstates/shaft.json",
                "assets/minecraft/lang/en_us.json",
                "assets/jei/textures/x.png",
                "data/c/tags/a.json",
                "data/create_dim/dimension/x.json",
                "a.class",
            ],
        );
        assert_eq!(namespaces_of(&f).unwrap().into_iter().collect::<Vec<_>>(), ["create", "create_dim"]);
    }

    #[test]
    fn reports_and_remembers() {
        let (_d, ctx, id) = app();
        let w = new_world(&ctx, &id, "Base");
        new_world(&ctx, &id, "Clean");
        let dir = w.dimensions().iter().find(|d| d.id == super::super::OVERWORLD).map_or_else(|| w.dir.clone(), |d| d.dir.clone());
        put(&dir, "region", 40, 40, CHUNK);
        put(&dir, "entities", 40, 40, r#"{Position:[I;40,40],Entities:[{id:"create:contraption",Pos:[1d,2d,3d]}]}"#);
        put(&dir, "entities", 41, 40, r#"{Position:[I;41,40],Entities:[{id:"minecraft:item",Item:{id:"create:cog",count:1}}]}"#);
        jar(&ctx.paths.game_dir(&id).join("mods/create.jar"), &["assets/create/blockstates/shaft.json"]);
        let p = ImpactParams { instance: id.clone(), paths: vec!["mods/create.jar".into()], namespaces: vec![], worlds: vec![] };
        let r = scan(&ctx, &id, &p, &TaskCtx::silent()).unwrap();
        assert_eq!((r.namespaces.as_slice(), r.safe, r.worlds.len()), (["create".to_string()].as_slice(), 1, 1), "{r:?}");
        let b = &r.worlds[0];
        assert_eq!((b.folder.as_str(), b.chunks), ("Base", 2));
        assert_eq!(b.entities, [Affected { id: "create:contraption".into(), count: 1 }]);
        assert_eq!(b.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["create:cog", "create:wrench"]);
        assert_eq!(b.places[0], Place { dimension: "minecraft:overworld".into(), x: 648, z: 648 });

        let rows = |c: &App| c.db.with(|c| Ok(c.query_row("SELECT count(*) FROM world_index", [], |r| r.get::<_, i64>(0))?)).unwrap();
        let before = rows(&ctx);
        assert!(before >= 2);
        assert_eq!(scan(&ctx, &id, &p, &TaskCtx::silent()).unwrap(), r);
        assert_eq!(rows(&ctx), before);

        let none = ImpactParams { instance: id.clone(), paths: vec![], namespaces: vec!["sodium".into()], worlds: vec![] };
        let r = scan(&ctx, &id, &none, &TaskCtx::silent()).unwrap();
        assert_eq!((r.worlds.len(), r.safe), (0, 2));
    }
}
