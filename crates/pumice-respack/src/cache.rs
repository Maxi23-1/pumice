//! Open packs and the last plan, kept while the merge screen is in use.
//!
//! Previews ask for hundreds of textures and the list is read page by page, so reopening the packs
//! each time would be slow. Everything is dropped after two minutes without use.

use crate::pack::{Pack, PackKind};
use crate::plan::Plan;
use parking_lot::Mutex;
use pumice_base::prelude::*;
use std::sync::Weak;
use std::time::{Duration, Instant};

const IDLE: Duration = Duration::from_secs(120);
/// Changes inside a folder do not show in its date, so folders are listed again after a while.
const FOLDER_TTL: Duration = Duration::from_secs(20);
const MAX_PACKS: usize = 24;

struct Open {
    path: PathBuf,
    stamp: (Option<i64>, u64),
    opened: Instant,
    used: Instant,
    pack: Arc<Pack>,
}

#[derive(Default)]
struct State {
    packs: Vec<Open>,
    plan: Option<(String, Arc<Plan>)>,
    used: Option<Instant>,
    sweeping: bool,
}

#[derive(Default)]
pub struct Cache(Mutex<State>);

/// Open a pack, or reuse it when the file did not change. Blocking.
pub fn open(ctx: &Ctx, path: &Path) -> Result<Arc<Pack>> {
    let meta = std::fs::metadata(path).with_ctx(|| format!("Opening {}", path.display()))?;
    let stamp = (fsx::mtime_ms(path), if meta.is_dir() { 0 } else { meta.len() });
    let cache = ctx.ext::<Cache>();
    let now = Instant::now();
    {
        let mut s = cache.0.lock();
        s.packs.retain(|o| {
            o.path != path || (o.stamp == stamp && (o.pack.kind() == PackKind::Zip || o.opened.elapsed() < FOLDER_TTL))
        });
        if let Some(o) = s.packs.iter_mut().find(|o| o.path == path) {
            o.used = now;
            return Ok(o.pack.clone());
        }
    }
    let pack = Arc::new(Pack::open(path)?);
    let mut s = cache.0.lock();
    if s.packs.len() >= MAX_PACKS
        && let Some(oldest) = s.packs.iter().enumerate().min_by_key(|(_, o)| o.used).map(|(i, _)| i)
    {
        s.packs.swap_remove(oldest);
    }
    s.packs.push(Open { path: path.to_path_buf(), stamp, opened: now, used: now, pack: pack.clone() });
    drop(s);
    touch(ctx, &cache);
    Ok(pack)
}

/// The last plan, when `key` still describes it.
pub fn plan(ctx: &Ctx, key: &str) -> Option<Arc<Plan>> {
    let cache = ctx.ext::<Cache>();
    let hit = cache.0.lock().plan.as_ref().filter(|(k, _)| k == key).map(|(_, p)| p.clone());
    if hit.is_some() {
        touch(ctx, &cache);
    }
    hit
}

pub fn store_plan(ctx: &Ctx, key: String, plan: Arc<Plan>) {
    let cache = ctx.ext::<Cache>();
    cache.0.lock().plan = Some((key, plan));
    touch(ctx, &cache);
}

/// Close a file that is about to be replaced.
pub fn forget(ctx: &Ctx, path: &Path) {
    let cache = ctx.ext::<Cache>();
    let mut s = cache.0.lock();
    s.packs.retain(|o| o.path != path);
    s.plan = None;
}

fn touch(ctx: &Ctx, cache: &Arc<Cache>) {
    let mut s = cache.0.lock();
    s.used = Some(Instant::now());
    let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
    if std::mem::replace(&mut s.sweeping, true) {
        return;
    }
    let weak: Weak<Cache> = Arc::downgrade(&ctx.ext::<Cache>());
    runtime.spawn(async move {
        loop {
            tokio::time::sleep(IDLE / 4).await;
            let Some(cache) = weak.upgrade() else { return };
            let mut s = cache.0.lock();
            if s.used.is_none_or(|t| t.elapsed() >= IDLE) {
                *s = State::default();
                return;
            }
        }
    });
}
