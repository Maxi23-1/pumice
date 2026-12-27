//! "Will it start?" A check of all mods of an instance together, without starting the game.
//!
//! * [`read`] turns a jar into an index: what its classes have, what they use of others, its mixins.
//! * [`platform`] does the same with the game and the loader, under the names the running game uses, and
//!   settles what depends on nothing else. Its result is what is kept on disk, one file per jar.
//! * [`world`] puts the mods together as the loader does and looks for what is missing or done twice.
//! * [`findings`] says it in words, with how sure it is, and [`fix`] does something about it.
//! * [`vet`] asks the same about files that are not installed yet, [`watch`] after every change.
//! * [`known`] are cases somebody else found out, [`learned`] what this computer has seen itself.
//!
//! A false alarm is worse than a missed problem, so every step stays silent when it cannot tell.
//! `docs/compatibility.md` explains the method and how well it does.

pub mod codec;
pub mod findings;
pub mod fix;
pub mod known;
pub mod learned;
pub mod mixin;
pub mod platform;
pub mod read;
pub mod vet;
pub mod watch;
pub mod world;

#[cfg(test)]
pub mod testkit;
#[cfg(test)]
mod tests;

pub use learned::{Experience, Trouble};
pub use platform::Installed;

use crate::graph::{self, Source};
use crate::modfile::{self, ModFile};
use crate::scan;
use crate::state::State;
use codec::{Bin, Reader, key, member_key, record};
use findings::Finding;
use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use platform::{Fit, Platform};
use pumice_base::content::{ContentEntry, ContentKind};
use pumice_base::prelude::*;
use pumice_base::zipx;
use read::{FABRIC, FORGE, JarIndex};
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Cursor, Read, Seek};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use world::{Unit, World};
use zip::ZipArchive;

pub(crate) use world::java_member;

/// Raise it when the index changes, so that every jar is read again.
pub const FORMAT: u32 = 3;

/// What the check needs from crates above this one. The core fills it in; without it the check still
/// works, but knows neither the game nor what happened before.
#[derive(Clone, Default)]
pub struct Outside {
    #[allow(clippy::type_complexity)]
    pub installed: Option<Arc<dyn Fn(Ctx, Arc<Instance>) -> BoxFuture<'static, Result<Option<Installed>>> + Send + Sync>>,
    #[allow(clippy::type_complexity)]
    pub experience: Option<Arc<dyn Fn(&App, &Instance) -> Result<Experience> + Send + Sync>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompatParams {
    pub instance: String,
    /// Look again although nothing changed since the last time.
    #[serde(default)]
    pub fresh: bool,
}

/// How sure a finding is, from the worst to the mildest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "CompatCertainty")]
pub enum Certainty {
    /// The game does not start, or closes while it starts.
    WillCrash,
    /// It closes when a certain part is used.
    Probably,
    /// Something may not work.
    MayMisbehave,
    /// Good to know, nothing to do.
    Information,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "CompatVerdict")]
pub enum Verdict {
    Ready,
    /// It should start, but something may go wrong later.
    Careful,
    WillCrash,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CompatReport {
    pub instance: String,
    pub verdict: Verdict,
    /// Worst first.
    pub findings: Vec<Finding>,
    /// Findings somebody said to be wrong for exactly these files.
    pub muted: Vec<Finding>,
    /// Mods that were checked, without the ones packed inside others.
    pub mods: u32,
    /// Jars that had to be read this time. The others were known.
    pub read: u32,
    /// How often the game reached its menu with exactly these mods on this computer.
    pub started_before: u32,
    /// False while the game is not installed yet: its own code was not compared then.
    pub game_checked: bool,
    pub checked_at: i64,
    pub elapsed_ms: u64,
}

/// A mod file that takes part in a check. It does not have to be in the instance yet.
#[derive(Clone)]
pub struct Candidate {
    pub entry: ContentEntry,
    pub meta: Option<Arc<ModFile>>,
    pub disk: PathBuf,
}

#[derive(Default)]
struct Last(Mutex<HashMap<String, (u64, Arc<CompatReport>)>>);

/// Check an instance. The answer is remembered until something changes.
pub async fn check(ctx: &Ctx, p: CompatParams) -> Result<CompatReport> {
    let inst = ctx.instances.find(&p.instance)?;
    let list = candidates(ctx, &inst).await?;
    let around = Around::of(ctx, &inst).await?;
    let stamp = around.stamp(&inst, &list);
    let last = ctx.ext::<Last>();
    if !p.fresh
        && let Some((s, r)) = last.0.lock().get(&inst.id)
        && *s == stamp
    {
        return Ok((**r).clone());
    }
    let (c, i) = (ctx.clone(), inst.clone());
    let report = fsx::blocking(move || run(&c, &i, &list, &around)).await?;
    last.0.lock().insert(inst.id.clone(), (stamp, Arc::new(report.clone())));
    Ok(report)
}

/// The mod files of an instance.
pub async fn candidates(ctx: &Ctx, inst: &Instance) -> Result<Vec<Candidate>> {
    let lock = scan::scan(ctx, &inst.id).await?;
    let (ctx, id) = (ctx.clone(), inst.id.clone());
    fsx::blocking(move || {
        let game = ctx.paths.game_dir(&id);
        let list: Vec<ContentEntry> = lock.entries.into_iter().filter(|e| e.kind == ContentKind::Mod).collect();
        let metas = ctx.ext::<State>().metas(&ctx, list.iter().map(|e| e.sha1.as_str()))?;
        Ok(list
            .into_iter()
            .map(|entry| Candidate { meta: metas.get(&entry.sha1).cloned(), disk: crate::mixins::file_on_disk(&game, &entry.path), entry })
            .collect())
    })
    .await
}

/// Everything about an instance besides its mods.
#[derive(Clone, Default)]
pub struct Around {
    pub installed: Option<Installed>,
    pub experience: Experience,
    pub muted: Vec<String>,
    /// Parts of mods that are switched off in their settings.
    pub off: BTreeSet<(String, String)>,
    /// Demands of mods that the loader was told to forget.
    pub loose: Vec<graph::Loose>,
}

impl Around {
    pub async fn of(ctx: &Ctx, inst: &Arc<Instance>) -> Result<Self> {
        let outside = ctx.ext::<Outside>();
        let installed = match &outside.installed {
            Some(f) => f(ctx.clone(), inst.clone()).await.unwrap_or_else(|e| {
                tracing::info!(instance = %inst.id, "checking without the game: {e}");
                None
            }),
            None => None,
        };
        let (c, i) = (ctx.clone(), inst.clone());
        fsx::blocking(move || {
            let experience = match &outside.experience {
                Some(f) => f(&c, &i).unwrap_or_default(),
                None => Experience::default(),
            };
            Ok(Self {
                installed,
                experience,
                muted: learned::muted(&c)?,
                off: fix::switched_off(&c, &i.id),
                loose: graph::loosened(&c.paths.game_dir(&i.id)),
            })
        })
        .await
    }

    fn stamp(&self, inst: &Instance, list: &[Candidate]) -> u64 {
        let mut h = key(&format!("{}|{:?}|{:?}", inst.mc_version, inst.loader, self.installed));
        for c in list {
            h = member_key(h, key(&format!("{}|{}|{}", c.entry.path, c.entry.sha1, c.entry.enabled)));
        }
        self.muted.iter().for_each(|m| h = member_key(h, key(m)));
        member_key(h, key(&format!("{:?}{:?}", self.experience, self.off)))
    }
}

pub fn cache_dir(ctx: &App) -> PathBuf {
    ctx.paths.cache().join("compat")
}

/// Do something with every item on a few threads, and keep the order.
pub(crate) fn spread<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    // More than eight only makes the rest of the launcher stutter.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8).min(items.len());
    if threads < 2 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let out: Mutex<Vec<(usize, R)>> = Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    let r = f(item);
                    out.lock().push((i, r));
                }
            });
        }
    });
    let mut out = out.into_inner();
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, r)| r).collect()
}

// ---------------------------------------------------------------- jars, from disk or from memory of them

record! {
    struct Stored {
        jar: JarIndex,
        fit: Fit,
    }
}

/// `(path inside, sha1, index, what the platform says)`
type Leaf = (Option<String>, String, Arc<JarIndex>, Arc<Fit>);

/// A jar and the ones inside it.
struct Tree {
    jars: Vec<Leaf>,
}

struct Shelfer<'a> {
    dir: PathBuf,
    platform: Option<&'a Platform>,
    read: AtomicU32,
}

impl Shelfer<'_> {
    fn file(&self, sha1: &str) -> PathBuf {
        match self.platform {
            Some(p) => self.dir.join(format!("{sha1}-{}.fit", p.id)),
            None => self.dir.join(format!("{sha1}-none{FORMAT}.fit")),
        }
    }

    /// Everything about a jar as it was stored, or `None` when a part is missing.
    fn known(&self, sha1: &str, inside: Option<String>, out: &mut Tree) -> Option<()> {
        let bytes = std::fs::read(self.file(sha1)).ok()?;
        let s = Stored::get(&mut Reader(&bytes))?;
        let nested = s.jar.nested.clone();
        out.jars.push((inside.clone(), sha1.to_string(), Arc::new(s.jar), Arc::new(s.fit)));
        for n in nested {
            self.known(&n.sha1, Some(join(&inside, &n.path)), out)?;
        }
        Some(())
    }

    fn tree(&self, sha1: &str, disk: &Path) -> Result<Tree> {
        let mut t = Tree { jars: vec![] };
        if self.known(sha1, None, &mut t).is_some() {
            return Ok(t);
        }
        t.jars.clear();
        self.read.fetch_add(1, Ordering::Relaxed);
        self.index(&mut zipx::open(disk)?, sha1, None, 0, &mut t)?;
        Ok(t)
    }

    fn index<R: Read + Seek>(&self, zip: &mut ZipArchive<R>, sha1: &str, inside: Option<String>, depth: u8, out: &mut Tree) -> Result<()> {
        let mut nested: Vec<Tree> = vec![];
        let mut failed = None;
        let mut jar = read::read(zip, &mut |path, bytes| {
            if depth > 3 {
                return None;
            }
            let sha1 = hex::encode(Sha1::digest(&bytes));
            let at = join(&inside, path);
            let mut t = Tree { jars: vec![] };
            if self.known(&sha1, Some(at.clone()), &mut t).is_none() {
                t.jars.clear();
                let mut z = ZipArchive::new(Cursor::new(bytes)).ok()?;
                if let Err(e) = self.index(&mut z, &sha1, Some(at), depth + 1, &mut t) {
                    failed = Some(e);
                }
            }
            nested.push(t);
            Some(sha1)
        });
        if let Some(e) = failed {
            return Err(e);
        }
        let fit = platform::settle(&mut jar, self.platform);
        let s = Stored { jar, fit };
        let mut bytes = vec![];
        s.put(&mut bytes);
        fsx::write_atomic(&self.file(sha1), &bytes)?;
        out.jars.push((inside, sha1.to_string(), Arc::new(s.jar), Arc::new(s.fit)));
        out.jars.extend(nested.into_iter().flat_map(|t| t.jars));
        Ok(())
    }
}

fn join(inside: &Option<String>, path: &str) -> String {
    inside.as_ref().map_or_else(|| path.to_string(), |i| format!("{i}!/{path}"))
}

// ---------------------------------------------------------------- the check itself

/// The result of comparing, before anything is said about it.
pub struct Compared<'a> {
    pub inst: &'a Instance,
    pub files: Vec<&'a Candidate>,
    pub world: World<'a>,
    pub graph: graph::Graph,
    pub gaps: Vec<world::Gap>,
    pub misfits: Vec<world::Misfit>,
    pub clashes: Vec<world::Clash>,
    pub packages: Vec<(usize, usize, String)>,
    pub copies: Vec<(usize, usize, String, usize)>,
    /// Bundled libraries whose accepted versions exclude each other: name and the units that bring them.
    pub bundles: Vec<(String, Vec<usize>)>,
    pub java: Option<u32>,
    pub off: &'a BTreeSet<(String, String)>,
}

/// Compare a set of files. Blocking, on several threads.
pub fn run(ctx: &App, inst: &Instance, list: &[Candidate], around: &Around) -> Result<CompatReport> {
    let began = std::time::Instant::now();
    let on = list.iter().filter(|c| c.entry.enabled).count();
    let mut report = CompatReport {
        instance: inst.id.clone(),
        verdict: Verdict::Ready,
        findings: vec![],
        muted: vec![],
        mods: on as u32,
        read: 0,
        started_before: around.experience.exact(list),
        game_checked: false,
        checked_at: now_ms(),
        elapsed_ms: 0,
    };
    let Some(loader) = inst.loader.as_ref().map(|l| l.kind.as_str()) else { return Ok(report) };
    if on == 0 || modfile::accepts(loader).is_empty() {
        return Ok(report);
    }
    std::fs::create_dir_all(cache_dir(ctx))?;
    let platform = match &around.installed {
        Some(i) if !i.jars.is_empty() => Some(Platform::open(ctx, i)?),
        _ => None,
    };
    report.game_checked = platform.as_ref().is_some_and(|p| p.shelf.game);
    let shelfer = Shelfer { dir: cache_dir(ctx), platform: platform.as_ref(), read: AtomicU32::new(0) };
    let compared = compare(inst, list, loader, &shelfer, around)?;
    report.read = shelfer.read.load(Ordering::Relaxed);
    let all = findings::all(&compared, &around.experience, list);
    let (muted, open) = all.into_iter().partition(|f| around.muted.contains(&f.id));
    report.findings = open;
    report.muted = muted;
    report.verdict = match report.findings.iter().map(|f| f.certainty).min() {
        Some(Certainty::WillCrash) => Verdict::WillCrash,
        Some(Certainty::Probably | Certainty::MayMisbehave) => Verdict::Careful,
        _ => Verdict::Ready,
    };
    report.elapsed_ms = began.elapsed().as_millis() as u64;
    if report.read > 0 {
        tidy(&cache_dir(ctx), MAX_CACHE);
    }
    Ok(report)
}

/// Every 200 mods take about 60 MB here. When it is more than this, the oldest half goes.
const MAX_CACHE: u64 = 600 << 20;

fn tidy(dir: &Path, most: u64) {
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| f.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), f.path()))))
        .collect();
    let mut size: u64 = files.iter().map(|f| f.1).sum();
    if size <= most {
        return;
    }
    files.sort();
    for (_, len, path) in files {
        if size <= most / 2 {
            break;
        }
        // Whatever is still needed is made again.
        if std::fs::remove_file(path).is_ok() {
            size -= len;
        }
    }
}

fn compare<'a>(inst: &'a Instance, list: &'a [Candidate], loader: &str, shelfer: &Shelfer<'a>, around: &'a Around) -> Result<Compared<'a>> {
    let java = around.installed.as_ref().and_then(|i| i.java);
    let sources: Vec<Source> = list.iter().map(|c| Source { entry: &c.entry, meta: c.meta.clone() }).collect();
    let graph = graph::build_for(inst, &sources, java, &around.loose);
    let family = read::flavour(loader);
    let files: Vec<&Candidate> = list.iter().filter(|c| c.entry.enabled && !c.entry.sha1.is_empty()).collect();
    // The biggest first, so that no thread is left alone with one at the end.
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse(files[*i].entry.size));
    let trees = spread(&order, |i| (*i, shelfer.tree(&files[*i].entry.sha1, &files[*i].disk)));
    let mut units: Vec<Unit> = vec![];
    for (file, tree) in trees {
        let tree = match tree {
            Ok(t) => t,
            Err(e) => {
                // The metadata reader has already said so in its own words.
                tracing::info!(file = files[file].entry.path, "not checked: {e}");
                continue;
            }
        };
        // Mods for Fabric only are ignored by Forge, or translated by Connector while they load. What can be
        // seen in the file holds for neither.
        let outer = tree.jars.iter().find(|j| j.0.is_none()).map(|j| j.2.mods()).unwrap_or_default();
        if family == FORGE && !outer.is_empty() && modfile::pick_loader(&outer, Some(loader)).is_none() {
            continue;
        }
        for (inside, sha1, jar, fit) in tree.jars {
            let all = jar.mods();
            let pick = modfile::pick_loader(&all, Some(loader));
            let mods = all.iter().filter(|m| Some(m.loader.as_str()) == pick).cloned().collect();
            units.push(Unit { file, inside, sha1, mods, jar, fit });
        }
    }
    let connector = units.iter().any(|u| u.is("connector") || u.is("connectormod"));
    let mut bundles = vec![];
    let units = if family == FABRIC {
        fabric_picks(units, &files, &graph::loaded(inst, &sources, java, &around.loose))
    } else {
        forge_picks(units, &mut bundles)
    };
    let world = World::new(units, shelfer.platform, family, files.iter().map(|c| c.disk.clone()).collect());
    let pairs = |a: &str, b: &str, make: &mut dyn FnMut() -> Fit| {
        let path = shelfer.dir.join(format!("{a}-{}-{FORMAT}.pair", &b[..b.len().min(16)]));
        if let Some(f) = std::fs::read(&path).ok().and_then(|bytes| Fit::get(&mut Reader(&bytes))) {
            return f;
        }
        let f = make();
        let mut bytes = vec![];
        f.put(&mut bytes);
        let _ = fsx::write_atomic(&path, &bytes);
        f
    };
    let mut gaps = world.gaps();
    let (misfits, clashes) = world.mixins(&pairs);
    if connector {
        // What the mods need may be the translated part of a Fabric mod.
        gaps.retain(|g| g.owner.is_some() || g.class.starts_with("net/minecraft/"));
    }
    // Connector puts the packages of such mods together itself.
    let packages = if family == FORGE && modules(inst) && !connector { world.split_packages() } else { vec![] };
    let copies = world.copies();
    Ok(Compared { inst, files, world, graph, gaps, misfits, clashes, packages, copies, bundles, java, off: &around.off })
}

/// Forge makes a Java module of every mod since 1.17, and two modules cannot share a package.
fn modules(inst: &Instance) -> bool {
    let mut n = inst.mc_version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    match (n.next(), n.next()) {
        (Some(1), Some(minor)) => minor >= 17,
        (Some(major), _) => major > 1,
        _ => false,
    }
}

/// Of every mod id, the copy that the loader takes.
fn fabric_picks(units: Vec<Unit>, files: &[&Candidate], chosen: &BTreeMap<&str, graph::Unit>) -> Vec<Unit> {
    let wanted: HashSet<(&str, Option<&str>)> = chosen.values().map(|u| (u.entry.path.as_str(), u.inside)).collect();
    units
        .into_iter()
        .filter(|u| {
            let mine = wanted.contains(&(files[u.file].entry.path.as_str(), u.inside.as_deref()));
            // Mods for servers are left out on the client.
            mine && !u.mods.iter().all(|m| m.side == pumice_base::content::Side::Server)
        })
        .collect()
}

/// Forge takes the newest file of every mod, and of every bundled library a version that all accept.
fn forge_picks(units: Vec<Unit>, bundles: &mut Vec<(String, Vec<usize>)>) -> Vec<Unit> {
    use crate::ranges::{Dialect, cmp_maven, satisfies};
    let mut out: Vec<Unit> = vec![];
    // identifier → (version, range, unit)
    let mut inner: BTreeMap<String, Vec<(String, String, Unit)>> = BTreeMap::new();
    let ids: HashMap<(usize, String), (String, String, String)> = units
        .iter()
        .flat_map(|u| {
            u.jar
                .nested
                .iter()
                .filter_map(|n| Some(((u.file, join(&u.inside, &n.path)), (n.id.clone()?, n.version.clone(), n.range.clone()))))
        })
        .collect();
    // Some files are only the wrapping of the mod inside, and go by its name.
    let name = |u: &Unit| u.mods.first().map(|m| (u.file, m.id.clone()));
    let inside: HashSet<(usize, String)> = units.iter().filter(|u| u.inside.is_some()).filter_map(name).collect();
    let wraps = |u: &Unit| u.inside.is_none() && name(u).is_some_and(|n| inside.contains(&n));
    for u in units {
        match &u.inside {
            None => {
                let id = u.mods.first().map(|m| m.id.clone());
                let twin = id.and_then(|id| out.iter().position(|o| o.mods.first().is_some_and(|m| m.id == id)));
                match twin {
                    Some(i) if cmp_maven(&out[i].mods[0].version, &u.mods[0].version).is_lt() => out[i] = u,
                    Some(_) => {}
                    None => out.push(u),
                }
            }
            Some(p) => {
                // Only what the Jar-in-Jar list names is loaded; the rest is for Fabric.
                let Some((id, version, range)) = ids.get(&(u.file, p.clone())).cloned() else { continue };
                inner.entry(id).or_default().push((version, range, u));
            }
        }
    }
    let first = out.len();
    for (id, mut list) in inner {
        list.sort_by(|a, b| cmp_maven(&b.0, &a.0));
        let ranges: Vec<String> = list.iter().map(|(_, r, _)| r.clone()).filter(|r| !r.is_empty()).collect();
        let fits = |v: &str| ranges.iter().all(|r| satisfies(Dialect::Maven, v, std::slice::from_ref(r)) != Some(false));
        let mods: HashSet<usize> = list.iter().map(|(_, _, u)| u.file).collect();
        let pick = list.iter().position(|(v, _, _)| fits(v));
        // A file of its own beats a bundled one, and then nobody has to agree.
        let own = |u: &Unit| {
            u.mods.first().is_some_and(|m| out[..first].iter().any(|o| !wraps(o) && o.mods.first().is_some_and(|x| x.id == m.id)))
        };
        if list.iter().any(|(_, _, u)| own(u)) {
            continue;
        }
        let Some(pick) = pick else {
            if mods.len() > 1 {
                bundles.push((id, mods.into_iter().collect()));
            }
            continue;
        };
        out.push(list.swap_remove(pick).2);
    }
    // Two bundled jars can hold the same mod under different names.
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut drop: HashSet<usize> = HashSet::new();
    for (i, u) in out.iter().enumerate().filter(|(_, u)| !wraps(u)) {
        let Some(m) = u.mods.first() else { continue };
        if let Some(j) = seen.insert(m.id.clone(), i) {
            let older = if cmp_maven(&out[j].mods[0].version, &m.version).is_lt() { j } else { i };
            drop.insert(older);
            seen.insert(m.id.clone(), if older == i { j } else { i });
        }
    }
    let mut i = 0;
    out.retain(|_| {
        i += 1;
        !drop.contains(&(i - 1))
    });
    out
}

// ---------------------------------------------------------------- "this works for me"

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MuteParams {
    pub instance: String,
    /// `id` of the finding. It stands for exactly these files, so another version brings it back.
    pub finding: String,
    /// False brings it back.
    #[serde(default = "yes")]
    pub muted: bool,
}

fn yes() -> bool {
    true
}

pub async fn mute(ctx: &Ctx, p: MuteParams) -> Result<CompatReport> {
    let c = ctx.clone();
    fsx::blocking(move || learned::set_muted(&c, &p.finding, p.muted)).await?;
    check(ctx, CompatParams { instance: p.instance, fresh: false }).await
}

/// Add the methods of this module.
pub fn register(r: &mut Registry) {
    use Scope::{ContentRead, ContentWrite};
    r.add(
        "compat.check",
        ContentRead,
        "Say whether the mods of an instance work together, without starting the game: missing or wrong versions, code that asks for something that is not there, and mods that change the same thing.",
        |c, p| async move { check(&c, p).await },
    );
    r.add(
        "compat.mute",
        ContentWrite,
        "Say that a finding of compat.check is wrong for exactly these files, or take that back.",
        |c, p| async move { mute(&c, p).await },
    );
    r.add("compat.fit", ContentWrite, "Find versions of some mods that make a finding go away, and install them.", |c, p| async move {
        fix::fit_task(&c, p)
    })
    .yields::<fix::CompatFixed>();
    r.add("compat.provide", ContentWrite, "Find and install the mod with a certain id, for a mod that needs it.", |c, p| async move {
        fix::provide_task(&c, p)
    })
    .yields::<fix::CompatFixed>();
    r.add(
        "compat.fix",
        ContentWrite,
        "Solve findings one after the other, each with the first of its fixes that helps.",
        |c, p| async move { fix::fix_task(&c, p) },
    )
    .yields::<fix::CompatFixed>();
    r.add(
        "compat.setting",
        ContentWrite,
        "Switch a part of a mod on or off in its settings file.",
        |c, p| async move { fix::set(&c, p).await },
    );
}
