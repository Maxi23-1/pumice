//! All mods of an instance together, as the loader puts them, and what one asks of another.

use super::codec::{Key, KeyMap, KeySet, key, member};
use super::known;
use super::mixin::{self, Method, SameNames};
use super::platform::{Fit, Platform, issue};
use super::read::{ClassRow, FABRIC, JarIndex, RefRow, flag};
use crate::classfile::{ACC_ABSTRACT, ACC_INTERFACE, ACC_PRIVATE, Full};
use crate::modfile::ModMeta;
use parking_lot::Mutex;
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::sync::OnceLock;
use zip::ZipArchive;

/// One jar as it takes part in the game: a file of the instance or one packed inside another.
pub struct Unit {
    /// Number of the file it belongs to.
    pub file: usize,
    /// Path inside that file, with `!/` between levels.
    pub inside: Option<String>,
    pub sha1: String,
    /// The mods the loader sees in it.
    pub mods: Vec<ModMeta>,
    pub jar: Arc<JarIndex>,
    pub fit: Arc<Fit>,
}

impl Unit {
    pub fn is(&self, id: &str) -> bool {
        self.mods.iter().any(|m| m.id == id || m.provides.iter().any(|p| p == id))
    }
}

pub struct World<'a> {
    pub units: Vec<Unit>,
    pub platform: Option<&'a Platform>,
    /// [`FABRIC`] or [`super::read::FORGE`].
    pub family: u8,
    /// Where each file is on disk.
    pub disk: Vec<PathBuf>,
    classes: KeyMap<(u32, u32)>,
    /// Further copies of the same class.
    more: KeyMap<Vec<(u32, u32)>>,
    /// Mixins by the class they change: they bring methods and interfaces along.
    adds: KeyMap<Vec<(u32, u32)>>,
    /// Every package with classes, and one jar that has it.
    packages: HashMap<String, u32>,
    /// Names of members, read when a sentence needs them.
    names: Mutex<HashMap<String, HashSet<String>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Found {
    /// With its access flags and the class that declares it.
    Yes(u16, Key),
    No,
    /// Part of the family of the class is not known.
    Unsure,
}

/// Something a mod uses that is not there.
#[derive(Debug, Clone, PartialEq)]
pub struct Gap {
    pub unit: usize,
    /// The jar that should have it. `None` for the game, the loader and libraries.
    pub owner: Option<usize>,
    pub what: Lack,
    pub class: String,
    pub name: String,
    pub desc: String,
    pub from: String,
    pub at: String,
    /// It surely happens when the game starts.
    pub start: bool,
    /// The mod itself can get there.
    pub reached: bool,
    /// The class that uses it cannot be loaded at all.
    pub parent: bool,
    /// The class has another name in the version that is here.
    pub moved: bool,
    /// Little near this place fits the other mod, while other parts of the asking mod do. That is how code
    /// for several versions of the other mod looks, of which only the right one runs.
    pub spare: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lack {
    Class,
    Method,
    Field,
    /// It is there, but not as the caller expects: a class became an interface, or it is private now.
    Changed,
    /// A method the class has to have and does not.
    Unfinished,
}

/// What does not fit between a mixin and its target.
#[derive(Debug, Clone, PartialEq)]
pub struct Misfit {
    pub unit: usize,
    pub mixin: usize,
    pub target: String,
    /// The jar the target belongs to. `None` for the game.
    pub owner: Option<usize>,
    /// One of [`issue`].
    pub what: u8,
    /// Name of what is looked for.
    pub name: String,
    /// `(unit, mixin)` that took it away by replacing the method.
    pub by: Option<(usize, usize)>,
}

/// Two mixins that replace the same thing.
#[derive(Debug, Clone, PartialEq)]
pub struct Clash {
    pub class: String,
    pub method: String,
    /// `(unit, mixin)`, the one that loses first.
    pub loser: (usize, usize),
    pub winner: (usize, usize),
    /// Both have the same priority, so either can lose.
    pub tie: bool,
    /// The whole method, not one call in it.
    pub whole: bool,
    /// The game stops when the loser finds nothing to change.
    pub fatal: bool,
}

/// `(class, method, instruction)` and the `(unit, mixin, hook)`s that replace it.
type Claims = HashMap<(Key, Key, u32), Vec<(usize, usize, usize)>>;

/// Mixins of one mod against classes of another, which is the same every time.
pub type PairCache<'a> = dyn Fn(&str, &str, &mut dyn FnMut() -> Fit) -> Fit + Sync + 'a;

impl<'a> World<'a> {
    pub fn new(units: Vec<Unit>, platform: Option<&'a Platform>, family: u8, disk: Vec<PathBuf>) -> Self {
        let count = units.iter().map(|u| u.jar.classes.len()).sum();
        let mut w = Self {
            platform,
            family,
            disk,
            classes: KeyMap::with_capacity_and_hasher(count, Default::default()),
            more: KeyMap::default(),
            adds: KeyMap::default(),
            packages: HashMap::new(),
            names: Mutex::default(),
            units: vec![],
        };
        for (n, u) in units.iter().enumerate() {
            for (i, c) in u.jar.classes.iter().enumerate() {
                let at = (n as u32, i as u32);
                if *w.classes.entry(c.key).or_insert(at) != at {
                    w.more.entry(c.key).or_default().push(at);
                }
            }
            let mut last = "";
            for c in &u.jar.classes {
                let Some((dir, _)) = u.jar.name_of(c).rsplit_once('/') else { continue };
                if dir == last {
                    continue;
                }
                last = dir;
                if !w.packages.contains_key(dir) {
                    w.packages.insert(dir.to_string(), n as u32);
                }
            }
            for (i, m) in u.jar.mixins.iter().enumerate().filter(|(_, m)| !m.server_only) {
                for t in &m.targets {
                    w.adds.entry(key(t)).or_default().push((n as u32, i as u32));
                }
            }
        }
        w.units = units;
        w
    }

    fn rows(&self, k: Key) -> impl Iterator<Item = (usize, &ClassRow)> {
        let first = self.classes.get(&k).into_iter();
        let more = self.more.get(&k).into_iter().flatten();
        first.chain(more).map(|(u, c)| (*u as usize, &self.units[*u as usize].jar.classes[*c as usize]))
    }

    pub fn owner_of(&self, k: Key) -> Option<usize> {
        self.classes.get(&k).map(|(u, _)| *u as usize)
    }

    /// Look for a field or method the way Java does: in the class, its parents and its interfaces, and in
    /// everything mixins add to them.
    pub fn find(&self, class: Key, m: Key) -> Found {
        self.find_from(class, m, 0)
    }

    fn find_from(&self, class: Key, m: Key, depth: u8) -> Found {
        if depth > 60 {
            return Found::Unsure;
        }
        let mut unsure = false;
        let mut known = false;
        let mut links: Vec<Key> = vec![];
        for (u, c) in self.rows(class) {
            known = true;
            let jar = &self.units[u].jar;
            if let Some(r) = jar.members_of(c).iter().find(|r| r.key == m) {
                return Found::Yes(r.access, class);
            }
            links.extend(jar.links_of(c));
        }
        if let Some((p, c)) = self.platform.and_then(|p| Some((p, p.class(class)?))) {
            known = true;
            if let Some(r) = p.members(c).iter().find(|r| r.key == m) {
                return Found::Yes(r.access, class);
            }
            links.extend(p.links(c));
        }
        if !known {
            return match super::java_member(class, m) {
                Some(true) => Found::Yes(1, class),
                Some(false) => Found::No,
                None => Found::Unsure,
            };
        }
        for (u, i) in self.adds.get(&class).into_iter().flatten() {
            let jar = &self.units[*u as usize].jar;
            let mixin = &jar.mixins[*i as usize];
            let Some(c) = jar.classes.get(mixin.class as usize) else { continue };
            if let Some(r) = jar.members_of(c).iter().find(|r| r.key == m && r.access & ACC_PRIVATE == 0) {
                return Found::Yes(r.access, class);
            }
            // Its interfaces, not its parent: that one only stands for the parent of the target.
            links.extend(jar.links_of(c).iter().skip(1));
            links.extend(mixin.adds.iter().map(|a| key(a)));
        }
        links.sort_unstable();
        links.dedup();
        for l in links.into_iter().filter(|l| *l != 0) {
            match self.find_from(l, m, depth + 1) {
                Found::No => {}
                Found::Unsure => unsure = true,
                yes => return yes,
            }
        }
        if unsure { Found::Unsure } else { Found::No }
    }

    /// The installed jar that a class would belong to, by its package. A package that nobody has says
    /// nothing: authors publish several mods below one name, and the missing one is then not needed.
    fn home(&self, class: &str, asker: usize) -> Option<usize> {
        // Everybody publishes under these names.
        let shared = ["com/github/", "io/github/", "com/gitlab/", "org/github/", "net/fabricmc/", "org/quiltmc/", "com/google/"];
        let least = if shared.iter().any(|s| class.starts_with(s)) { 4 } else { 3 };
        let p = class.rsplit_once('/')?.0;
        let u = *self.packages.get(p)? as usize;
        (p.split('/').count() >= least && self.units[u].file != self.units[asker].file).then_some(u)
    }

    /// The installed mod that had this class in another version, under a name it no longer uses.
    fn former_home(&self, class: &str, asker: usize) -> Option<usize> {
        let id = known::mod_of(class)?;
        self.units.iter().position(|u| u.is(id) && u.file != self.units[asker].file)
    }

    fn bits(&self) -> (u8, u8) {
        if self.family == FABRIC { (flag::START_FABRIC, flag::REACHED_FABRIC) } else { (flag::START_FORGE, flag::REACHED_FORGE) }
    }

    /// Uses of things that do not exist.
    pub fn gaps(&self) -> Vec<Gap> {
        let numbers: Vec<usize> = (0..self.units.len()).collect();
        super::spread(&numbers, |n| self.gaps_of(*n)).into_iter().flatten().collect()
    }

    fn gaps_of(&self, n: usize) -> Vec<Gap> {
        let u = &self.units[n];
        let mut out = vec![];
        let (start, reached) = self.bits();
        let missing: HashSet<u32> = u.fit.missing.iter().copied().collect();
        let mixins: HashSet<u32> = u.jar.mixins.iter().map(|m| m.class).collect();
        // Jars for several loaders carry code for each of them.
        let others: &[&str] = if self.family == FABRIC {
            &["net/neoforged/", "net/minecraftforge/", "cpw/mods/"]
        } else {
            &["net/fabricmc/", "org/quiltmc/"]
        };
        // Forge and NeoForge start their mods alike, so a jar for both looks as if it used both at once.
        let api = |root: &str| self.platform.is_none_or(|p| p.class(key(&format!("{root}fml/common/Mod"))).is_some());
        let sibling: Vec<&str> =
            ["net/neoforged/", "net/minecraftforge/"].into_iter().filter(|root| self.family != FABRIC && !api(root)).collect();
        let place = |r: &RefRow| {
            let name = u.jar.classes.get(r.from as usize).map_or("", |c| u.jar.name_of(c));
            name.split_once('$').map_or(name, |(outer, _)| outer)
        };
        // Mixins for a class that nobody has are never used, and their code neither.
        let exists = |t: &String| self.owner_of(key(t)).is_some() || self.platform.is_none_or(|p| p.class(key(t)).is_some());
        let idle: HashSet<&str> = u
            .jar
            .mixins
            .iter()
            .filter(|m| !m.targets.is_empty() && !m.targets.iter().any(exists))
            .filter_map(|m| Some(u.jar.name_of(u.jar.classes.get(m.class as usize)?)))
            .collect();
        // How often each class of the mod uses something of another file that is really there.
        let mut fitting: HashMap<(&str, usize), usize> = HashMap::new();
        for (i, r) in u.jar.refs.iter().enumerate() {
            if r.flags & flag::GUARDED != 0 || idle.contains(place(r)) {
                continue;
            }
            let class = u.jar.texts.get(r.owner_name);
            if (r.flags & start == 0 && others.iter().any(|o| class.starts_with(o))) || sibling.iter().any(|o| class.starts_with(o)) {
                continue;
            }
            let gap = |owner, what| Gap {
                unit: n,
                owner,
                what,
                class: class.into(),
                name: u.jar.texts.get(r.name).into(),
                desc: u.jar.texts.get(r.desc).into(),
                from: u.jar.classes.get(r.from as usize).map(|c| u.jar.name_of(c).to_string()).unwrap_or_default(),
                at: u.jar.texts.get(r.at).into(),
                start: r.flags & start != 0,
                reached: r.flags & reached != 0,
                parent: r.flags & flag::PARENT != 0 && r.kind == 0,
                moved: false,
                spare: false,
            };
            if missing.contains(&(i as u32)) {
                if self.find(r.owner, r.member) == Found::No {
                    out.push(gap(None, if r.kind == 1 { Lack::Field } else { Lack::Method }));
                }
                continue;
            }
            let Some(owner) = self.owner_of(r.owner) else {
                if self.platform.is_some_and(|p| p.class(r.owner).is_some()) {
                    continue;
                }
                let of_game = class.starts_with("net/minecraft/") || class.starts_with("com/mojang/blaze3d/");
                if of_game {
                    // Packages of the game that mods add to are theirs, not ours to judge.
                    if self.platform.is_some_and(|p| p.shelf.game) {
                        out.push(gap(None, Lack::Class));
                    }
                } else if let Some(home) = self.home(class, n) {
                    out.push(gap(Some(home), Lack::Class));
                } else if let Some(home) = self.former_home(class, n) {
                    out.push(Gap { moved: true, ..gap(Some(home), Lack::Class) });
                } else if r.flags & start != 0 && !class.starts_with("org/spongepowered/asm/synthetic/") && self.platform.is_some() {
                    out.push(gap(None, Lack::Class));
                }
                continue;
            };
            if self.units[owner].file == u.file {
                continue;
            }
            if let Some(what) = self.asks(r, mixins.contains(&r.from)) {
                out.push(gap(Some(owner), what));
            } else {
                *fitting.entry((place(r), self.units[owner].file)).or_default() += 1;
            }
        }
        let outer = |name: &str| name.split_once('$').map_or(name, |(o, _)| o).to_string();
        let mut lacking: HashMap<(String, usize), usize> = HashMap::new();
        for g in &out {
            let Some(file) = g.owner.map(|o| self.units[o].file) else { continue };
            *lacking.entry((outer(&g.from), file)).or_default() += 1;
        }
        for g in &mut out {
            let Some(file) = g.owner.map(|o| self.units[o].file) else { continue };
            let from = outer(&g.from);
            let good = fitting.get(&(from.as_str(), file)).copied().unwrap_or(0);
            g.spare = fitting.keys().any(|(p, f)| *f == file && *p != from) && lacking[&(from, file)] > good;
        }
        out.extend(self.unfinished(n));
        out
    }

    /// What is wrong with the use of a class or member of another mod.
    fn asks(&self, r: &RefRow, mixin: bool) -> Option<Lack> {
        if r.member == 0 {
            return None;
        }
        let (access, by) = match self.find(r.owner, r.member) {
            Found::Unsure => return None,
            Found::No => return Some(if r.kind == 1 { Lack::Field } else { Lack::Method }),
            Found::Yes(a, by) => (a, by),
        };
        let interface = |c: &ClassRow| c.access & ACC_INTERFACE != 0;
        let mut rows = self.rows(r.owner).map(|(_, c)| interface(c));
        let is_interface = rows.next()?;
        // Several copies that disagree tell nothing.
        if rows.any(|x| x != is_interface) {
            return None;
        }
        if (r.kind == 2 && is_interface) || (r.kind == 3 && !is_interface) {
            return Some(Lack::Changed);
        }
        // A mixin becomes a part of the class it changes, and so may see what is private there.
        let opened = || mixin || self.units.iter().any(|u| u.jar.opened.contains(&r.owner) || u.jar.opened.contains(&by));
        if access & ACC_PRIVATE != 0 && !opened() {
            return Some(Lack::Changed);
        }
        None
    }

    /// Classes that lack a method which an interface or parent from another jar asks for.
    fn unfinished(&self, n: usize) -> Vec<Gap> {
        let u = &self.units[n];
        let (_, reached) = self.bits();
        let mut memo: KeyMap<Option<Arc<Vec<Key>>>> = KeyMap::default();
        let mut out = vec![];
        // Mixins are never made into objects of their own.
        let mixins: KeySet = u.jar.mixins.iter().map(|m| u.jar.classes[m.class as usize].key).collect();
        for c in &u.jar.classes {
            if c.access & (ACC_ABSTRACT | ACC_INTERFACE) != 0 || c.reached & reached == 0 {
                continue;
            }
            if mixins.contains(&c.key) {
                continue;
            }
            let foreign = u.jar.links_of(c).iter().any(|l| *l != 0 && self.owner_of(*l).is_none_or(|o| self.units[o].file != u.file));
            if !foreign {
                continue;
            }
            for l in u.jar.links_of(c).iter().filter(|l| **l != 0) {
                let Some(list) = self.abstracts(*l, &mut memo, 0) else { continue };
                for m in list.iter().filter(|m| !self.does(c.key, **m, 0).unwrap_or(true)) {
                    let owner = self.owner_of(*l);
                    if owner.is_some_and(|o| self.units[o].file == u.file) {
                        continue;
                    }
                    out.push(Gap {
                        unit: n,
                        owner,
                        what: Lack::Unfinished,
                        class: self.class_name(*l).unwrap_or_default(),
                        name: format!("{m:016x}"),
                        desc: String::new(),
                        from: u.jar.name_of(c).into(),
                        at: String::new(),
                        start: false,
                        reached: true,
                        parent: false,
                        moved: false,
                        spare: false,
                    });
                }
            }
        }
        out
    }

    pub fn class_name(&self, k: Key) -> Option<String> {
        if let Some((u, c)) = self.classes.get(&k) {
            let jar = &self.units[*u as usize].jar;
            return Some(jar.name_of(&jar.classes[*c as usize]).to_string());
        }
        self.platform?.name(k).map(str::to_string)
    }

    /// Methods that a class made from `k` still has to bring. `None` when part of the family is not known.
    fn abstracts(&self, k: Key, memo: &mut KeyMap<Option<Arc<Vec<Key>>>>, depth: u8) -> Option<Arc<Vec<Key>>> {
        if let Some(v) = memo.get(&k) {
            return v.clone();
        }
        if depth > 40 {
            return None;
        }
        // Against endless loops in damaged files.
        memo.insert(k, None);
        let (members, links): (Vec<(Key, u16)>, Vec<Key>) = if let Some((u, c)) = self.rows(k).next() {
            if self.more.contains_key(&k) {
                return None;
            }
            let jar = &self.units[u].jar;
            (jar.members_of(c).iter().map(|m| (m.key, m.access)).collect(), jar.links_of(c).to_vec())
        } else if let Some((p, c)) = self.platform.and_then(|p| Some((p, p.class(k)?))) {
            (p.members(c).iter().map(|m| (m.key, m.access)).collect(), p.links(c).to_vec())
        } else {
            // Java's own interfaces do not change under anybody.
            let v = Some(Arc::new(vec![]));
            memo.insert(k, v.clone());
            return v;
        };
        let mut need: Vec<Key> = vec![];
        for l in links.iter().filter(|l| **l != 0) {
            need.extend(self.abstracts(*l, memo, depth + 1)?.iter());
        }
        let done: KeySet = members.iter().filter(|(_, a)| a & ACC_ABSTRACT == 0).map(|(m, _)| *m).collect();
        need.retain(|m| !done.contains(m));
        need.extend(members.iter().filter(|(_, a)| a & ACC_ABSTRACT != 0).map(|(m, _)| *m));
        need.sort_unstable();
        need.dedup();
        let v = Some(Arc::new(need));
        memo.insert(k, v.clone());
        v
    }

    /// Whether objects of a class have a body for the method.
    fn does(&self, class: Key, m: Key, depth: u8) -> Option<bool> {
        if depth > 60 {
            return None;
        }
        let mut links = vec![];
        let mut known = false;
        let mut look = |access: Option<u16>, more: &[Key]| {
            known = true;
            links.extend_from_slice(more);
            access.is_some_and(|a| a & ACC_ABSTRACT == 0)
        };
        for (u, c) in self.rows(class) {
            let jar = &self.units[u].jar;
            if look(jar.members_of(c).iter().find(|r| r.key == m).map(|r| r.access), jar.links_of(c)) {
                return Some(true);
            }
        }
        if let Some((p, c)) = self.platform.and_then(|p| Some((p, p.class(class)?)))
            && look(p.members(c).iter().find(|r| r.key == m).map(|r| r.access), p.links(c))
        {
            return Some(true);
        }
        if !known {
            return super::java_member(class, m);
        }
        if self.adds.contains_key(&class) {
            // Somebody adds code to it. Good enough.
            for (u, i) in &self.adds[&class] {
                let jar = &self.units[*u as usize].jar;
                let row = &jar.classes[jar.mixins[*i as usize].class as usize];
                if jar.members_of(row).iter().any(|r| r.key == m) {
                    return Some(true);
                }
                links.extend(jar.links_of(row).iter().skip(1));
            }
        }
        let mut unsure = false;
        for l in links.into_iter().filter(|l| *l != 0) {
            match self.does(l, m, depth + 1) {
                Some(true) => return Some(true),
                Some(false) => {}
                None => unsure = true,
            }
        }
        if unsure { None } else { Some(false) }
    }

    // ------------------------------------------------------------ mixins

    /// Mixins against the game and against other mods, and against each other.
    pub fn mixins(&self, pairs: &PairCache) -> (Vec<Misfit>, Vec<Clash>) {
        let mut misfits = vec![];
        // class, method, instruction → who replaces it
        let mut claims = Claims::new();
        let mut take = |n: usize, fit: &Fit, owner: Option<usize>, out: &mut Vec<Misfit>| {
            for i in &fit.issues {
                let m = &self.units[n].jar.mixins[i.mixin as usize];
                let Some(target) = m.targets.get(i.target as usize) else { continue };
                if self.excused(m, i, target, n) {
                    continue;
                }
                out.push(Misfit {
                    unit: n,
                    mixin: i.mixin as usize,
                    target: target.clone(),
                    owner,
                    what: i.what,
                    name: sought(m, i.what, i.item as usize),
                    by: None,
                });
            }
            for c in &fit.claims {
                claims.entry((c.class, c.method, c.insn)).or_default().push((n, c.mixin as usize, c.hook as usize));
            }
        };
        let mut foreign: BTreeMap<(usize, usize), ()> = BTreeMap::new();
        for (n, u) in self.units.iter().enumerate() {
            take(n, &u.fit, None, &mut misfits);
            for m in u.jar.mixins.iter().filter(|m| self.used(u, m)) {
                for t in &m.targets {
                    if let Some(o) = self.owner_of(key(t)).filter(|o| *o != n) {
                        foreign.insert((n, o), ());
                    }
                }
            }
        }
        let list: Vec<(usize, usize)> = foreign.into_keys().collect();
        let fits = super::spread(&list, |(a, b)| pairs(&self.units[*a].sha1, &self.units[*b].sha1, &mut || self.pair(*a, *b)));
        for ((a, b), fit) in list.into_iter().zip(fits) {
            take(a, &fit, Some(b), &mut misfits);
        }
        misfits.retain(|m| self.used(&self.units[m.unit], &self.units[m.unit].jar.mixins[m.mixin]));
        let (gone, mut clashes) = self.overwrites();
        misfits.extend(gone);
        clashes.extend(self.claimed(claims));
        (misfits, clashes)
    }

    /// Whether the client uses a mixin with this loader.
    pub fn used(&self, u: &Unit, m: &mixin::Mixin) -> bool {
        let c = &u.jar.configs[m.config as usize];
        !m.server_only && !c.server_only && c.flavours & self.family != 0
    }

    /// What is missing may come from the mixin of another mod.
    fn excused(&self, m: &mixin::Mixin, i: &super::platform::Issue, target: &str, unit: usize) -> bool {
        let added = |test: &dyn Fn(&mixin::Mixin, &JarIndex) -> bool| {
            self.adds.get(&key(target)).into_iter().flatten().any(|(u, x)| {
                let jar = &self.units[*u as usize].jar;
                let other = &jar.mixins[*x as usize];
                (*u as usize != unit || other.class != m.class) && test(other, jar)
            })
        };
        match i.what {
            issue::NO_MEMBER => {
                let Some(n) = m.needs.get(i.item as usize) else { return false };
                let keys: Vec<Key> = n.names.iter().filter_map(|x| Some(member(x, n.desc.as_deref()?))).collect();
                added(&|o, jar| {
                    let row = &jar.classes[o.class as usize];
                    jar.members_of(row).iter().any(|r| keys.contains(&r.key))
                })
            }
            // The name of an added method can be anything, so any mixin with that method counts.
            issue::NO_METHOD => {
                let Some(h) = m.hooks.get(i.item as usize) else { return false };
                let keys: Vec<Key> = h.methods.iter().filter_map(|s| Some(member(s.name.as_deref()?, s.desc.as_deref()?))).collect();
                let names: Vec<&str> = h.methods.iter().filter(|s| s.desc.is_none()).filter_map(|s| s.name.as_deref()).collect();
                added(&|o, jar| {
                    let row = &jar.classes[o.class as usize];
                    jar.members_of(row).iter().any(|r| keys.contains(&r.key))
                }) || (!names.is_empty() && self.adds_name(m, target, unit, &names))
            }
            _ => false,
        }
    }

    /// Whether another mixin adds a method of one of these names. The index has no plain names, so this
    /// looks into the classes. It only happens when something is missing.
    fn adds_name(&self, m: &mixin::Mixin, target: &str, unit: usize, names: &[&str]) -> bool {
        self.adds.get(&key(target)).into_iter().flatten().any(|(u, x)| {
            let (u, jar) = (*u as usize, &self.units[*u as usize].jar);
            let class = jar.mixins[*x as usize].class;
            if u == unit && class == m.class {
                return false;
            }
            let path = format!("{}.class", jar.name_of(&jar.classes[class as usize]));
            let bytes = Inner::open(&self.disk[self.units[u].file], self.units[u].inside.as_deref()).and_then(|mut z| z.read(&path));
            bytes.is_some_and(|b| Full::read(&b, |_| false).is_some_and(|c| c.methods.iter().any(|m| names.contains(&m.name))))
        })
    }

    /// Mixins of `a` that change classes of `b`.
    fn pair(&self, a: usize, b: usize) -> Fit {
        let mut fit = Fit::default();
        let mut open = Inner::open(&self.disk[self.units[b].file], self.units[b].inside.as_deref());
        for (n, m) in self.units[a].jar.mixins.iter().enumerate() {
            for (t, name) in m.targets.iter().enumerate() {
                if self.owner_of(key(name)) != Some(b) {
                    continue;
                }
                let Some(bytes) = open.as_mut().and_then(|z| z.read(&format!("{name}.class"))) else { continue };
                let Some(c) = Full::read(&bytes, |_| false) else { continue };
                let target = Bytes::of(&c);
                let k = key(name);
                super::platform::compare(
                    m,
                    &target,
                    &mut |what, item| {
                        fit.issues.push(super::platform::Issue { mixin: n as u32, target: t as u32, what, item: item as u32 });
                    },
                    &mut |hook, method, insn| {
                        fit.claims.push(super::platform::Claim { class: k, method, insn, mixin: n as u32, hook: hook as u32 });
                    },
                );
            }
        }
        fit
    }

    /// Whole methods that more than one mod replaces, and hooks that find nothing in the new code.
    fn overwrites(&self) -> (Vec<Misfit>, Vec<Clash>) {
        type At = (usize, usize, usize);
        let mut all: HashMap<(Key, Key), Vec<At>> = HashMap::new();
        for (n, u) in self.units.iter().enumerate() {
            for (i, m) in u.jar.mixins.iter().enumerate().filter(|(_, m)| self.used(u, m)) {
                for t in &m.targets {
                    for (o, w) in m.overwrites.iter().enumerate() {
                        all.entry((key(t), member(&w.name, &w.desc))).or_default().push((n, i, o));
                    }
                }
            }
        }
        let mut misfits = vec![];
        let mut clashes = vec![];
        let of = |(n, i, _): &At| &self.units[*n].jar.mixins[*i];
        for ((class, method), list) in &all {
            let (n, i, o) = *list.iter().max_by_key(|x| of(x).priority).unwrap_or(&list[0]);
            let winner = &of(&(n, i, o)).overwrites[o];
            for other in list.iter().filter(|x| self.units[x.0].file != self.units[n].file) {
                clashes.push(Clash {
                    class: self.class_name(*class).unwrap_or_default(),
                    method: winner.name.clone(),
                    loser: (other.0, other.1),
                    winner: (n, i),
                    tie: of(other).priority == of(&(n, i, o)).priority,
                    whole: true,
                    fatal: false,
                });
            }
            let new = [Method { key: *method, name: key(&winner.name), body: winner.body.clone(), is_static: false }];
            for (u, x) in self.adds.get(class).into_iter().flatten() {
                let (u, x) = (*u as usize, *x as usize);
                let unit = &self.units[u];
                let m = &unit.jar.mixins[x];
                if unit.file == self.units[n].file || !self.used(unit, m) {
                    continue;
                }
                for (hi, h) in m.hooks.iter().enumerate().filter(|(_, h)| h.require > 0 && h.methods.len() == 1) {
                    let r = mixin::reach(h, &new);
                    // It has to be this method, and only this one.
                    let exact = h.methods[0].desc.is_some();
                    if exact && !r.no_method && !r.unsure && r.places.len() < h.require as usize {
                        misfits.push(Misfit {
                            unit: u,
                            mixin: x,
                            target: self.class_name(*class).unwrap_or_default(),
                            owner: None,
                            what: issue::NO_POINT,
                            name: sought(m, issue::NO_POINT, hi),
                            by: Some((n, i)),
                        });
                    }
                }
            }
        }
        (misfits, clashes)
    }

    fn claimed(&self, claims: Claims) -> Vec<Clash> {
        let mut out: Vec<Clash> = vec![];
        for ((class, _, _), list) in claims {
            if list.len() < 2 {
                continue;
            }
            let mut list: Vec<_> =
                list.into_iter().filter(|(n, m, _)| self.used(&self.units[*n], &self.units[*n].jar.mixins[*m])).collect();
            let mixin = |(n, m, _): &(usize, usize, usize)| &self.units[*n].jar.mixins[*m];
            list.sort_by_key(|x| (std::cmp::Reverse(mixin(x).priority), x.0, x.1));
            let Some(top) = list.first().copied() else { continue };
            for l in &list[1..] {
                if self.units[l.0].file == self.units[top.0].file {
                    continue;
                }
                let tie = mixin(l).priority == mixin(&top).priority;
                let (a, b) = (&mixin(l).hooks[l.2], &mixin(&top).hooks[top.2]);
                let clash = Clash {
                    class: self.class_name(class).unwrap_or_default(),
                    method: a.methods.first().and_then(|s| s.name.clone()).unwrap_or_default(),
                    loser: (l.0, l.1),
                    winner: (top.0, top.1),
                    tie,
                    whole: false,
                    // With equal priorities either one can lose, so it is only certain when both insist.
                    fatal: a.require > 0 && (!tie || b.require > 0),
                };
                if !out.contains(&clash) {
                    out.push(clash);
                }
            }
        }
        out.sort_by(|a, b| (a.loser, &a.class, &a.method).cmp(&(b.loser, &b.class, &b.method)));
        out
    }

    // ------------------------------------------------------------ packaging

    /// Java packages that two jars bring, for loaders that make a module of each jar: `(a, b, package)`.
    pub fn split_packages(&self) -> Vec<(usize, usize, String)> {
        let mut owner: HashMap<(u8, &str), usize> = HashMap::new();
        let mut out: Vec<(usize, usize, String)> = vec![];
        for (n, u) in self.units.iter().enumerate() {
            let mut last = "";
            for c in &u.jar.classes {
                let Some((dir, _)) = u.jar.name_of(c).rsplit_once('/') else { continue };
                if dir == last {
                    continue;
                }
                last = dir;
                let first = *owner.entry((u.jar.layer, dir)).or_insert(n);
                if first != n && !out.iter().any(|(a, b, _)| *a == first && *b == n) {
                    out.push((first, n, dir.replace('/', ".")));
                }
            }
        }
        out
    }

    /// The same class in two jars with different contents: `(a, b, class)`, one example per pair.
    pub fn copies(&self) -> Vec<(usize, usize, String, usize)> {
        let mut out: BTreeMap<(usize, usize), (String, usize)> = BTreeMap::new();
        for (k, more) in &self.more {
            let (u, c) = self.classes[k];
            let of = |u: u32, c: u32| {
                let jar = &self.units[u as usize].jar;
                let mut v: Vec<Key> = jar.members_of(&jar.classes[c as usize]).iter().map(|m| m.key).collect();
                v.sort_unstable();
                v
            };
            let first = of(u, c);
            for (u2, c2) in more {
                if self.units[u as usize].file != self.units[*u2 as usize].file && of(*u2, *c2) != first {
                    let e = out.entry((u as usize, *u2 as usize)).or_insert_with(|| (self.class_name(*k).unwrap_or_default(), 0));
                    e.1 += 1;
                }
            }
        }
        out.into_iter().map(|((a, b), (class, n))| (a, b, class, n)).collect()
    }

    /// Whether an installed class has a member of this name, of any form. For words only: it reads the file.
    pub fn has_name(&self, class: &str, name: &str) -> bool {
        let find = || {
            let owner = self.owner_of(key(class))?;
            let mut z = Inner::open(&self.disk[self.units[owner].file], self.units[owner].inside.as_deref())?;
            let bytes = z.read(&format!("{class}.class"))?;
            let c = Full::read(&bytes, |_| false)?;
            Some(c.methods.iter().chain(&c.fields).map(|m| m.name.to_string()).collect())
        };
        self.names.lock().entry(class.to_string()).or_insert_with(|| find().unwrap_or_default()).contains(name)
    }

    /// The name and descriptor behind a hash of [`Lack::Unfinished`].
    pub fn spell(&self, class: &str, hash: &str) -> Option<String> {
        let want = Key::from_str_radix(hash, 16).ok()?;
        let owner = self.owner_of(key(class))?;
        let mut z = Inner::open(&self.disk[self.units[owner].file], self.units[owner].inside.as_deref())?;
        let bytes = z.read(&format!("{class}.class"))?;
        let c = Full::read(&bytes, |_| false)?;
        c.methods.iter().find(|m| member(m.name, m.desc) == want).map(|m| m.name.to_string())
    }
}

/// The name of what a mixin looks for.
fn sought(m: &mixin::Mixin, what: u8, item: usize) -> String {
    match what {
        issue::NO_MEMBER => m.needs.get(item).and_then(|n| n.names.first().cloned()).unwrap_or_default(),
        issue::NO_METHOD => m.hooks.get(item).and_then(|h| h.methods.first()?.name.clone()).unwrap_or_default(),
        issue::NO_POINT => m
            .hooks
            .get(item)
            .and_then(|h| {
                let method = h.methods.first()?.name.clone()?;
                let point = h.points.first()?.target.as_ref().and_then(|t| t.name.clone().or(t.owner.clone()));
                Some(point.map_or(method.clone(), |p| format!("{method} → {p}")))
            })
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// A class of a mod as the target of a mixin.
struct Bytes {
    members: KeySet,
    names: KeySet,
    methods: Vec<Method>,
}

impl Bytes {
    fn of(c: &Full) -> Self {
        let all = || c.fields.iter().chain(&c.methods);
        Self {
            members: all().map(|m| member(m.name, m.desc)).collect(),
            names: all().map(|m| key(m.name)).collect(),
            methods: c
                .methods
                .iter()
                .map(|m| Method {
                    key: member(m.name, m.desc),
                    name: key(m.name),
                    body: mixin::body(c, m, &SameNames),
                    is_static: mixin::is_static(m.access),
                })
                .collect(),
        }
    }
}

impl mixin::Target for Bytes {
    fn methods(&self) -> &[Method] {
        &self.methods
    }
    fn has(&self, m: Key) -> bool {
        self.members.contains(&m)
    }
    fn has_name(&self, name: Key) -> bool {
        self.names.contains(&name)
    }
}

/// A jar on disk, or one inside it.
enum Inner {
    File(Box<zipx::FileArchive>),
    Memory(Box<ZipArchive<Cursor<Vec<u8>>>>),
}

impl Inner {
    fn open(disk: &Path, inside: Option<&str>) -> Option<Self> {
        let mut z = Self::File(Box::new(zipx::open(disk).ok()?));
        for p in inside.into_iter().flat_map(|p| p.split("!/")) {
            z = Self::Memory(Box::new(ZipArchive::new(Cursor::new(z.read(p)?)).ok()?));
        }
        Some(z)
    }
    fn read(&mut self, name: &str) -> Option<Vec<u8>> {
        match self {
            Inner::File(z) => zipx::read_entry(z, name),
            Inner::Memory(z) => zipx::read_entry(z, name),
        }
        .ok()
        .flatten()
    }
}

/// Members of a few classes of Java that others are built on. `None` for classes not listed here.
pub fn java_member(class: Key, m: Key) -> Option<bool> {
    static TABLE: OnceLock<KeyMap<KeySet>> = OnceLock::new();
    const OBJECT: &str = "<init>()V hashCode()I equals(Ljava/lang/Object;)Z toString()Ljava/lang/String; getClass()Ljava/lang/Class; \
        notify()V notifyAll()V wait()V wait(J)V wait(JI)V clone()Ljava/lang/Object; finalize()V";
    const LIST: &[(&str, &str)] = &[
        ("java/lang/Object", ""),
        (
            "java/lang/Enum",
            "<init>(Ljava/lang/String;I)V name()Ljava/lang/String; ordinal()I compareTo(Ljava/lang/Enum;)I compareTo(Ljava/lang/Object;)I \
             getDeclaringClass()Ljava/lang/Class; describeConstable()Ljava/util/Optional; valueOf(Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/Enum;",
        ),
        ("java/lang/Record", ""),
        ("java/lang/Runnable", "run()V"),
        ("java/lang/Cloneable", ""),
        ("java/io/Serializable", ""),
        ("java/lang/AutoCloseable", "close()V"),
        ("java/io/Closeable", "close()V"),
        ("java/lang/Comparable", "compareTo(Ljava/lang/Object;)I"),
        (
            "java/lang/Iterable",
            "iterator()Ljava/util/Iterator; forEach(Ljava/util/function/Consumer;)V spliterator()Ljava/util/Spliterator;",
        ),
        ("java/util/function/Supplier", "get()Ljava/lang/Object;"),
        ("java/util/function/BooleanSupplier", "getAsBoolean()Z"),
        ("java/util/function/IntSupplier", "getAsInt()I"),
        ("java/util/function/Consumer", "accept(Ljava/lang/Object;)V andThen(Ljava/util/function/Consumer;)Ljava/util/function/Consumer;"),
        (
            "java/util/function/BiConsumer",
            "accept(Ljava/lang/Object;Ljava/lang/Object;)V andThen(Ljava/util/function/BiConsumer;)Ljava/util/function/BiConsumer;",
        ),
        (
            "java/util/function/Function",
            "apply(Ljava/lang/Object;)Ljava/lang/Object; andThen(Ljava/util/function/Function;)Ljava/util/function/Function; \
             compose(Ljava/util/function/Function;)Ljava/util/function/Function; identity()Ljava/util/function/Function;",
        ),
        (
            "java/util/function/BiFunction",
            "apply(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object; andThen(Ljava/util/function/Function;)Ljava/util/function/BiFunction;",
        ),
        (
            "java/util/function/Predicate",
            "test(Ljava/lang/Object;)Z and(Ljava/util/function/Predicate;)Ljava/util/function/Predicate; \
             or(Ljava/util/function/Predicate;)Ljava/util/function/Predicate; negate()Ljava/util/function/Predicate;",
        ),
    ];
    let table = TABLE.get_or_init(|| {
        let keys = |s: &'static str| s.split_whitespace().filter_map(|m| m.split_once('(')).map(|(n, d)| member(n, &format!("({d}")));
        LIST.iter().map(|(c, list)| (key(c), keys(OBJECT).chain(keys(list)).collect())).collect()
    });
    table.get(&class).map(|t| t.contains(&m))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_basics() {
        let of = |c: &str, n: &str, d: &str| java_member(key(c), member(n, d));
        assert_eq!(of("java/lang/Object", "hashCode", "()I"), Some(true));
        assert_eq!(of("java/lang/Object", "foo", "()I"), Some(false));
        assert_eq!(of("java/lang/Enum", "ordinal", "()I"), Some(true));
        assert_eq!(
            of("java/util/function/Function", "compose", "(Ljava/util/function/Function;)Ljava/util/function/Function;"),
            Some(true)
        );
        assert_eq!(of("java/util/ArrayList", "size", "()I"), None);
    }
}
