//! Chunk statistics and clean-up.

use super::{ChunkPart, Dimension, World, level};
use crate::nbt::find_long;
use crate::region::{self, Region};
use pumice_base::prelude::*;
use pumice_base::tasks::Unit;
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DimensionStats {
    pub id: String,
    pub chunks: usize,
    /// Size on disk of all its region files.
    pub bytes: u64,
    /// When a chunk was last saved.
    pub last_saved: Option<i64>,
    /// Filled when the dimension was asked for by name.
    pub regions: Vec<RegionStats>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RegionStats {
    pub x: i32,
    pub z: i32,
    pub chunks: usize,
    pub bytes: u64,
    /// The header cannot be read.
    pub damaged: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChunkInfo {
    pub x: i32,
    pub z: i32,
    pub saved_at: i64,
    /// Space taken in the region file.
    pub bytes: u64,
    /// Ticks players spent near it. Only when requested.
    pub inhabited: Option<i64>,
}

fn regions(dim: &Dimension) -> Vec<(i32, i32, PathBuf)> {
    region::list(&dim.dir.join("region"))
}

fn dir_bytes(dim: &Dimension) -> u64 {
    ChunkPart::ALL.iter().map(|p| fsx::dir_size(&dim.dir.join(p.folder()))).sum()
}

pub fn stats(dim: &Dimension, detailed: bool) -> DimensionStats {
    let mut s = DimensionStats { id: dim.id.clone(), chunks: 0, bytes: dir_bytes(dim), last_saved: None, regions: vec![] };
    for (x, z, path) in regions(dim) {
        let opened = Region::open(&path);
        let chunks = opened.as_ref().map_or(0, |r| r.chunks().count());
        s.chunks += chunks;
        if let Ok(r) = &opened {
            let newest = r.chunks().map(|c| i64::from(c.timestamp) * 1000).max();
            s.last_saved = s.last_saved.max(newest.filter(|t| *t > 0));
        }
        if detailed {
            let bytes = path.metadata().map_or(0, |m| m.len());
            s.regions.push(RegionStats { x, z, chunks, bytes, damaged: opened.is_err() });
        }
    }
    s
}

/// Chunks of one region file.
pub fn list(dim: &Dimension, x: i32, z: i32, inhabited: bool) -> Result<Vec<ChunkInfo>> {
    let mut r = Region::open(&dim.dir.join("region").join(format!("r.{x}.{z}.mca")))?;
    let entries: Vec<_> = r.chunks().copied().collect();
    Ok(entries
        .into_iter()
        .map(|e| ChunkInfo {
            x: e.x,
            z: e.z,
            saved_at: i64::from(e.timestamp) * 1000,
            bytes: e.size(),
            inhabited: if inhabited { inhabited_time(&mut r, e.x, e.z).ok().flatten() } else { None },
        })
        .collect())
}

fn inhabited_time(r: &mut Region, x: i32, z: i32) -> Result<Option<i64>> {
    let Some(raw) = r.read(x, z)? else { return Ok(None) };
    // Up to 1.17 everything was inside "Level".
    let t = match find_long(&raw, &["InhabitedTime"])? {
        Some(t) => Some(t),
        None => find_long(&raw, &["Level", "InhabitedTime"])?,
    };
    // Chunks at the edge that never finished generating have no counter.
    Ok(Some(t.unwrap_or(0)))
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PruneParams {
    pub instance: String,
    pub world: String,
    /// Dimensions to clean. Empty for all.
    #[serde(default)]
    pub dimensions: Vec<String>,
    /// Remove chunks where players spent at most this many seconds. Defaults to 0: only chunks
    /// that were generated and never lived in.
    #[serde(default)]
    pub max_inhabited_secs: u32,
    /// Chunks around the spawn point and around every player that are always kept. Defaults to 12.
    pub keep_radius: Option<u32>,
    /// Only report what would be removed. Defaults to true.
    #[serde(default = "yes")]
    pub dry_run: bool,
    /// Back up the world first. Defaults to true.
    #[serde(default = "yes")]
    pub backup: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PruneResult {
    pub dry_run: bool,
    pub removed: usize,
    pub kept: usize,
    /// Chunks that could not be read and were left alone.
    pub unreadable: usize,
    /// Space freed, or an estimate in a dry run.
    pub bytes: u64,
    pub dimensions: Vec<PrunedDimension>,
    /// Id of the backup made before removing.
    pub backup: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct PrunedDimension {
    pub id: String,
    pub removed: usize,
    pub kept: usize,
    pub bytes: u64,
}

pub(super) struct Plan {
    dim: Dimension,
    /// Region file to chunks to remove.
    drop: BTreeMap<(i32, i32), Vec<(i32, i32)>>,
}

/// Find the chunks to remove. Reads every chunk, on a few threads.
pub(super) fn plan(ctx: &App, w: &World, p: &PruneParams, task: &TaskCtx) -> Result<(PruneResult, Vec<Plan>)> {
    let marks = level::landmarks(ctx, w)?;
    let radius = i64::from(p.keep_radius.unwrap_or(12));
    let limit = i64::from(p.max_inhabited_secs) * 20;
    let dims = if p.dimensions.is_empty() { w.dimensions() } else { p.dimensions.iter().map(|d| w.dimension(d)).collect::<Result<_>>()? };
    let mut out = PruneResult { dry_run: p.dry_run, ..Default::default() };
    let mut plans = vec![];
    let all: Vec<_> = dims.iter().map(regions).collect();
    task.total(all.iter().map(|r| r.len() as u64).sum(), Unit::Items);
    for (dim, files) in dims.into_iter().zip(all) {
        let near: Vec<_> = marks.iter().filter(|(d, ..)| *d == dim.id).map(|(_, x, z)| (x >> 4, z >> 4)).collect();
        let keep = |x: i32, z: i32| {
            near.iter().any(|(a, b)| (i64::from(*a) - i64::from(x)).abs().max((i64::from(*b) - i64::from(z)).abs()) <= radius)
        };
        let next = AtomicUsize::new(0);
        // (region, chunks to drop, kept, unreadable, bytes)
        type Found = ((i32, i32), Vec<(i32, i32)>, usize, usize, u64);
        let work = || -> Result<Vec<Found>> {
            let mut found = vec![];
            while let Some((x, z, path)) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                task.check()?;
                let mut one: Found = ((*x, *z), vec![], 0, 0, 0);
                match Region::open(path) {
                    Ok(mut r) => {
                        for e in r.chunks().copied().collect::<Vec<_>>() {
                            if keep(e.x, e.z) {
                                one.2 += 1;
                                continue;
                            }
                            match inhabited_time(&mut r, e.x, e.z) {
                                Ok(Some(t)) if t <= limit => {
                                    one.1.push((e.x, e.z));
                                    one.4 += e.size();
                                }
                                Ok(_) => one.2 += 1,
                                Err(_) => one.3 += 1,
                            }
                        }
                    }
                    Err(e) => tracing::warn!("skipping {}: {e}", path.display()),
                }
                found.push(one);
                task.advance(1);
            }
            Ok(found)
        };
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(4).min(files.len().max(1));
        let found = std::thread::scope(|s| {
            let jobs: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
            let mut all = vec![];
            for j in jobs {
                all.extend(j.join().map_err(|_| Error::internal("Reading chunks failed"))??);
            }
            Ok::<_, Error>(all)
        })?;
        let mut d = PrunedDimension { id: dim.id.clone(), ..Default::default() };
        let mut plan = Plan { dim, drop: BTreeMap::new() };
        for (region, chunks, kept, unreadable, bytes) in found {
            d.removed += chunks.len();
            d.kept += kept;
            d.bytes += bytes;
            out.unreadable += unreadable;
            if !chunks.is_empty() {
                plan.drop.insert(region, chunks);
            }
        }
        out.removed += d.removed;
        out.kept += d.kept;
        out.bytes += d.bytes;
        out.dimensions.push(d);
        plans.push(plan);
    }
    Ok((out, plans))
}

/// Delete chunks from a dimension, along with their entities and points of interest. Returns the
/// bytes freed.
pub fn remove(dim: &Dimension, chunks: &[(i32, i32)], task: &TaskCtx) -> Result<u64> {
    let mut by_region: BTreeMap<(i32, i32), HashSet<(i32, i32)>> = BTreeMap::new();
    for (x, z) in chunks {
        by_region.entry((x >> 5, z >> 5)).or_default().insert((*x, *z));
    }
    let mut freed = 0;
    for ((x, z), gone) in by_region {
        task.check()?;
        for part in ChunkPart::ALL {
            let path = dim.dir.join(part.folder()).join(format!("r.{x}.{z}.mca"));
            if !path.is_file() {
                continue;
            }
            let r = Region::open(&path)?;
            let present: BTreeMap<_, _> = r.chunks().filter(|c| gone.contains(&(c.x, c.z))).map(|c| ((c.x, c.z), None)).collect();
            if !present.is_empty() {
                freed += r.write(present)?.max(0) as u64;
            }
        }
        task.advance(1);
    }
    Ok(freed)
}

pub(super) fn execute(plans: Vec<Plan>, task: &TaskCtx) -> Result<u64> {
    task.total(plans.iter().map(|p| p.drop.len() as u64).sum(), Unit::Items);
    let mut freed = 0;
    for p in plans {
        let chunks: Vec<_> = p.drop.into_values().flatten().collect();
        freed += remove(&p.dim, &chunks, task)?;
    }
    Ok(freed)
}

pub fn prune(ctx: &App, w: &World, p: &PruneParams, task: &TaskCtx) -> Result<PruneResult> {
    // One lock for all of it: chunks saved after the look or after the backup would be lost.
    let lock = if p.dry_run { None } else { Some(w.lock(ctx)?) };
    task.stage(text!("task.worlds.prune.reading", "Reading chunks"));
    let (mut result, plans) = plan(ctx, w, p, &task.phase(0.0, if p.dry_run { 1.0 } else { 0.4 }))?;
    if p.dry_run || result.removed == 0 {
        return Ok(result);
    }
    if p.backup {
        task.stage(text!("task.worlds.prune.backup", "Backing up the world"));
        let b = super::backup::create_unlocked(ctx, w, super::BackupReason::BeforePrune, None, &task.phase(0.4, 0.8))?;
        result.backup = Some(b.id);
    }
    task.stage(text!("task.worlds.prune.removing", "Removing chunks"));
    result.bytes = execute(plans, &task.phase(0.8, 1.0))?;
    drop(lock);
    if let Some(id) = &result.backup {
        super::backup::retain(ctx, w, &[id])?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::super::testing;
    use super::*;

    #[test]
    fn prune_dry_run_then_real() {
        let (_d, ctx, id) = testing::app();
        for w in [testing::old_world(&ctx, &id, "a"), testing::new_world(&ctx, &id, "b")] {
            let over = w.dimension("overworld").unwrap();
            let dir = over.dir.join("region");
            for (x, t) in [(100, 0), (101, 5000), (130, 19)] {
                testing::chunk(&dir, x, 0, t);
            }
            testing::chunk(&over.dir.join("entities"), 100, 0, 0);
            let mut p = PruneParams {
                instance: id.clone(),
                world: w.folder.clone(),
                dimensions: vec!["overworld".into()],
                max_inhabited_secs: 1,
                keep_radius: None,
                dry_run: true,
                backup: true,
            };
            let t = TaskCtx::silent();
            let dry = prune(&ctx, &w, &p, &t).unwrap();
            // 0,0 is inside the spawn radius.
            assert_eq!((dry.removed, dry.kept), (2, 2));
            assert_eq!(stats(&over, true).chunks, 4);
            p.dry_run = false;
            if cfg!(windows) {
                std::fs::write(w.dir.join("session.lock"), "☃").unwrap();
                let _game = w.lock(&ctx).unwrap();
                assert_eq!(prune(&ctx, &w, &p, &t).unwrap_err().code, ErrorCode::Conflict);
                assert!(super::super::backup::list(&ctx, &id, Some(&w.folder)).unwrap().is_empty(), "refused before the backup");
            }
            let real = prune(&ctx, &w, &p, &t).unwrap();
            assert_eq!(real.removed, 2);
            assert!(real.bytes > 0 && real.backup.is_some());
            let left = stats(&over, true);
            assert_eq!((left.chunks, left.regions.len()), (2, 2));
            assert!(region::list(&over.dir.join("entities")).is_empty());
            let chunks = list(&over, 3, 0, true).unwrap();
            assert_eq!((chunks.len(), chunks[0].inhabited), (1, Some(5000)));
        }
    }
}
