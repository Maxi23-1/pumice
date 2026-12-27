//! What is there before any mod: the game, the loader and their libraries.

use super::codec::{Bin, Interner, Key, KeyMap, Reader, Texts, key, member, member_key, record};
use super::mixin::{self, Hook, Insn, Method, Names, SameNames, kind};
use super::read::{ClassRow, JarIndex, MemberRow, RefRow, is_java};
use super::{FORMAT, cache_dir, spread};
use crate::classfile::{Full, MemberRef};
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::cell::RefCell;

/// The files a check needs from the installation of an instance.
#[derive(Debug, Clone, Default)]
pub struct Installed {
    /// Jars of the game, the loader and their libraries.
    pub jars: Vec<PathBuf>,
    /// Java that will run it.
    pub java: Option<u32>,
}

record! {
    #[derive(Debug, Default)]
    pub struct Shelf {
        /// Whether the classes of the game are among them.
        pub game: bool,
        /// `intermediary` when the game was renamed to it, `plain` otherwise.
        pub naming: String,
        pub texts: Texts,
        pub classes: Vec<ClassRow>,
        pub links: Vec<Key>,
        pub members: Vec<MemberRow>,
    }
}

record! {
    #[derive(Debug, Default)]
    struct CodeFile {
        classes: Vec<CodeClass>,
        methods: Vec<CodeMethod>,
        insns: Vec<Insn>,
    }
}

record! {
    #[derive(Debug, Clone, Copy)]
    struct CodeClass {
        key: Key,
        from: u32,
        count: u32,
    }
}

record! {
    #[derive(Debug, Clone, Copy)]
    struct CodeMethod {
        key: Key,
        name: Key,
        from: u32,
        count: u32,
    }
}

/// [`Shelf`] with a way to look things up.
pub struct Platform {
    pub id: String,
    pub shelf: Shelf,
    by_key: KeyMap<u32>,
    code: std::sync::OnceLock<Option<Code>>,
    code_path: PathBuf,
}

struct Code {
    file: CodeFile,
    by_key: KeyMap<u32>,
}

impl Platform {
    /// Load it, or read the jars when this set of files has not been seen before.
    pub fn open(ctx: &App, files: &Installed) -> Result<Self> {
        let id = id_of(files);
        let dir = cache_dir(ctx);
        let (path, code_path) = (dir.join(format!("game-{id}.shelf")), dir.join(format!("game-{id}.code")));
        let shelf = match std::fs::read(&path).ok().and_then(|b| Shelf::get(&mut Reader(&b))) {
            Some(s) if code_path.is_file() => s,
            _ => {
                let (shelf, code) = build(files)?;
                let mut out = vec![];
                code.put(&mut out);
                fsx::write_atomic(&code_path, &out)?;
                out.clear();
                shelf.put(&mut out);
                fsx::write_atomic(&path, &out)?;
                shelf
            }
        };
        Ok(Self::of(id, shelf, code_path))
    }

    fn of(id: String, shelf: Shelf, code_path: PathBuf) -> Self {
        let mut by_key = KeyMap::with_capacity_and_hasher(shelf.classes.len(), Default::default());
        for (i, c) in shelf.classes.iter().enumerate() {
            by_key.entry(c.key).or_insert(i as u32);
        }
        Self { id, shelf, by_key, code: Default::default(), code_path }
    }

    pub fn class(&self, k: Key) -> Option<&ClassRow> {
        self.shelf.classes.get(*self.by_key.get(&k)? as usize)
    }
    pub fn name(&self, k: Key) -> Option<&str> {
        self.class(k).map(|c| self.shelf.texts.get(c.name))
    }
    pub fn links(&self, c: &ClassRow) -> &[Key] {
        self.shelf.links.get(c.links as usize..c.links as usize + c.links_n as usize).unwrap_or_default()
    }
    pub fn members(&self, c: &ClassRow) -> &[MemberRow] {
        self.shelf.members.get(c.members as usize..c.members as usize + c.members_n as usize).unwrap_or_default()
    }

    /// Methods of a class of the game with their code. Loaded when first asked for: most checks never do.
    pub fn code(&self, k: Key) -> Option<Vec<Method>> {
        let c = self
            .code
            .get_or_init(|| {
                let b = std::fs::read(&self.code_path).ok()?;
                let file = CodeFile::get(&mut Reader(&b))?;
                let by_key = file.classes.iter().enumerate().map(|(i, c)| (c.key, i as u32)).collect();
                Some(Code { file, by_key })
            })
            .as_ref()?;
        let row = c.file.classes[*c.by_key.get(&k)? as usize];
        let methods = &c.file.methods[row.from as usize..(row.from + row.count) as usize];
        Some(
            methods
                .iter()
                .map(|m| Method {
                    key: m.key,
                    name: m.name,
                    body: c.file.insns[m.from as usize..(m.from + m.count) as usize].to_vec(),
                    is_static: false,
                })
                .collect(),
        )
    }
}

fn id_of(files: &Installed) -> String {
    let mut h = key(&format!("format {FORMAT}"));
    for j in &files.jars {
        let size = std::fs::metadata(j).map_or(0, |m| m.len());
        let name = j.file_name().unwrap_or_default().to_string_lossy();
        h = member_key(h, key(&format!("{name}|{size}")));
    }
    format!("{h:016x}")
}

// ---------------------------------------------------------------- reading the jars

/// One class, before all of them are put together.
struct Piece {
    key: Key,
    name: String,
    access: u16,
    major: u16,
    links: Vec<Key>,
    members: Vec<MemberRow>,
    code: Vec<Method>,
}

fn build(files: &Installed) -> Result<(Shelf, CodeFile)> {
    let mapping = files.jars.iter().find_map(|j| Mapping::read(j));
    let mut jars: Vec<(usize, &PathBuf, Vec<String>)> = vec![];
    for j in &files.jars {
        let Ok(zip) = zipx::open(j) else { continue };
        let names: Vec<String> = zip.file_names().flatten().filter(|n| n.ends_with(".class")).map(|n| n.into_owned()).collect();
        // The obfuscated game has its main class under the plain name.
        let game = names.iter().filter(|n| n.starts_with("net/minecraft/")).count();
        // Forge keeps the original next to the renamed game, and runs only the second.
        if mapping.is_none() && game > 0 && game * 10 < names.len() && names.iter().any(|n| n == "net/minecraft/client/main/Main.class") {
            continue;
        }
        jars.push((game, j, names));
    }
    // Forge keeps the classes it changed apart from the rest of the game. They come first, because the
    // first copy of a class is the one that counts.
    jars.sort_by_key(|(game, j, _)| (if *game == 0 { usize::MAX } else { *game }, (*j).clone()));

    let parents = match &mapping {
        Some(m) => {
            let game = jars.iter().find(|(g, ..)| *g > 0).ctx("The game is not among the files")?;
            Some(hierarchy(game.1, &game.2, m)?)
        }
        None => None,
    };
    let mut pieces: Vec<Piece> = vec![];
    let mut is_game = false;
    for (game, jar, names) in &jars {
        is_game |= *game > 0;
        // Eight or so parts per thread keep all of them busy to the end.
        let parts: Vec<&[String]> = names.chunks((names.len() / 64).max(40)).collect();
        let done = spread(&parts, |part| {
            let mut out = vec![];
            let Ok(mut zip) = zipx::open(jar) else { return out };
            let renamed = mapping.as_ref().filter(|_| *game > 0).zip(parents.as_ref()).map(|(map, parents)| Renamed {
                map,
                parents,
                descs: RefCell::default(),
            });
            let names: &dyn Names = renamed.as_ref().map_or(&SameNames, |r| r);
            for n in *part {
                let base = n.strip_prefix("META-INF/versions/").and_then(|r| r.split_once('/')).map_or(n.as_str(), |(_, r)| r);
                if base.starts_with("META-INF/") || base.ends_with("module-info.class") {
                    continue;
                }
                let Ok(Some(b)) = zipx::read_entry(&mut zip, n) else { continue };
                let Some(c) = Full::read(&b, |_| false) else { continue };
                out.push(piece(&c, *game > 0, names, renamed.as_ref()));
            }
            out
        });
        pieces.extend(done.into_iter().flatten());
    }
    Ok(assemble(pieces, is_game, mapping.is_some()))
}

fn piece(c: &Full, game: bool, names: &dyn Names, renamed: Option<&Renamed>) -> Piece {
    let of = |name: &str, desc: &str, kind| {
        let (n, d) = names.member(&MemberRef { owner: c.name, name, desc, kind });
        (member_key(n, d), n)
    };
    use crate::classfile::RefKind::{Field, Method as Call};
    let mut members: Vec<MemberRow> = c.fields.iter().map(|f| MemberRow { key: of(f.name, f.desc, Field).0, access: f.access }).collect();
    let mut code = vec![];
    for m in &c.methods {
        let (k, name) = of(m.name, m.desc, Call);
        members.push(MemberRow { key: k, access: m.access });
        if game {
            code.push(Method { key: k, name, body: mixin::body(c, m, names), is_static: false });
        }
    }
    let k = names.class(c.name);
    Piece {
        key: k,
        name: renamed.and_then(|r| r.map.classes.get(&key(c.name))).map_or_else(|| c.name.to_string(), |(_, n)| n.clone()),
        access: c.access,
        major: c.major,
        links: c.parent.iter().chain(&c.interfaces).map(|n| names.class(n)).collect(),
        members,
        code,
    }
}

fn assemble(pieces: Vec<Piece>, game: bool, renamed: bool) -> (Shelf, CodeFile) {
    let mut texts = Interner::default();
    let mut s = Shelf { game, naming: if renamed { "intermediary" } else { "plain" }.into(), ..Default::default() };
    let mut code = CodeFile::default();
    let mut seen: KeyMap<()> = KeyMap::default();
    for p in pieces {
        // The first copy counts, as on the class path.
        if seen.insert(p.key, ()).is_some() {
            continue;
        }
        s.classes.push(ClassRow {
            key: p.key,
            name: texts.add(&p.name),
            links: s.links.len() as u32,
            links_n: p.links.len() as u16,
            members: s.members.len() as u32,
            members_n: p.members.len().min(u16::MAX as usize) as u16,
            access: p.access,
            major: p.major,
            reached: 0,
        });
        s.links.extend(p.links);
        s.members.extend(p.members);
        if !p.code.is_empty() {
            code.classes.push(CodeClass { key: p.key, from: code.methods.len() as u32, count: p.code.len() as u32 });
            for m in p.code {
                code.methods.push(CodeMethod { key: m.key, name: m.name, from: code.insns.len() as u32, count: m.body.len() as u32 });
                code.insns.extend(m.body);
            }
        }
    }
    s.texts = texts.done();
    (s, code)
}

// ---------------------------------------------------------------- the names Fabric gives the game

/// Fabric and Quilt rename the obfuscated game to "intermediary" names, which stay the same from version
/// to version. Since 26.1 the game comes with its real names, and nothing is renamed.
struct Mapping {
    /// Obfuscated class to its new name.
    classes: KeyMap<(Key, String)>,
    /// Obfuscated owner, name and descriptor to the new name.
    members: KeyMap<Key>,
}

impl Mapping {
    fn read(jar: &Path) -> Option<Self> {
        if !jar.file_name()?.to_string_lossy().starts_with("intermediary-") {
            return None;
        }
        let bytes = zipx::read_entry(&mut zipx::open(jar).ok()?, "mappings/mappings.tiny").ok()??;
        let m = Self::parse(&String::from_utf8_lossy(&bytes));
        (!m.classes.is_empty()).then_some(m)
    }

    /// The "tiny" format, version 1 and 2.
    fn parse(text: &str) -> Self {
        let mut m = Self { classes: KeyMap::default(), members: KeyMap::default() };
        let mut owner = 0;
        for l in text.lines().skip(1) {
            let w: Vec<&str> = l.split('\t').collect();
            match w[..] {
                ["CLASS", from, to, ..] | ["c", from, to, ..] => {
                    owner = key(from);
                    if from != to {
                        m.classes.insert(owner, (key(to), to.to_string()));
                    }
                }
                ["FIELD" | "METHOD", class, desc, from, to, ..] if from != to => {
                    m.members.insert(member_key(key(class), member(from, desc)), key(to));
                }
                ["", "f" | "m", desc, from, to, ..] if from != to => {
                    m.members.insert(member_key(owner, member(from, desc)), key(to));
                }
                _ => {}
            }
        }
        m
    }
}

struct Renamed<'a> {
    map: &'a Mapping,
    /// By obfuscated name.
    parents: &'a KeyMap<Vec<Key>>,
    descs: RefCell<KeyMap<Key>>,
}

impl Renamed<'_> {
    fn desc(&self, d: &str) -> Key {
        let k = key(d);
        if let Some(v) = self.descs.borrow().get(&k) {
            return *v;
        }
        let mut out = String::with_capacity(d.len() + 16);
        let mut rest = d;
        while let Some(i) = rest.find('L') {
            let Some(end) = rest[i..].find(';') else { break };
            let class = &rest[i + 1..i + end];
            out.push_str(&rest[..=i]);
            out.push_str(self.map.classes.get(&key(class)).map_or(class, |(_, n)| n));
            out.push(';');
            rest = &rest[i + end + 1..];
        }
        out.push_str(rest);
        let v = key(&out);
        self.descs.borrow_mut().insert(k, v);
        v
    }

    /// The new name of a member is given where it was declared first.
    fn name(&self, owner: Key, m: Key, depth: u8) -> Option<Key> {
        if let Some(n) = self.map.members.get(&member_key(owner, m)) {
            return Some(*n);
        }
        if depth > 40 {
            return None;
        }
        self.parents.get(&owner)?.iter().find_map(|p| self.name(*p, m, depth + 1))
    }
}

impl Names for Renamed<'_> {
    fn class(&self, name: &str) -> Key {
        if let Some(e) = name.strip_prefix('[') {
            // Only arrays of classes change.
            return if e.contains('L') { self.desc(name) } else { key(name) };
        }
        let k = key(name);
        self.map.classes.get(&k).map_or(k, |(n, _)| *n)
    }
    fn member(&self, m: &MemberRef) -> (Key, Key) {
        let own = key(m.name);
        let name = if m.name.starts_with('<') { own } else { self.name(key(m.owner), member(m.name, m.desc), 0).unwrap_or(own) };
        (name, self.desc(m.desc))
    }
}

/// Parents and interfaces of every class of the game, by obfuscated name.
fn hierarchy(jar: &Path, names: &[String], _: &Mapping) -> Result<KeyMap<Vec<Key>>> {
    let parts: Vec<&[String]> = names.chunks((names.len() / 64).max(40)).collect();
    let done = spread(&parts, |part| {
        let mut out = vec![];
        let Ok(mut zip) = zipx::open(jar) else { return out };
        for n in *part {
            let Ok(Some(b)) = zipx::read_entry(&mut zip, n) else { continue };
            if let Some(c) = Full::read(&b, |_| false) {
                out.push((key(c.name), c.parent.iter().chain(&c.interfaces).filter(|p| !is_java(p)).map(|p| key(p)).collect()));
            }
        }
        out
    });
    Ok(done.into_iter().flatten().collect())
}

// ---------------------------------------------------------------- a mod against the platform

record! {
    /// What a jar and the platform make of each other. The part of [`JarIndex`] that is settled here is
    /// dropped from it.
    #[derive(Debug, Clone, Default)]
    pub struct Fit {
        /// In `refs`: the class is part of the platform, and the member is not.
        pub missing: Vec<u32>,
        pub issues: Vec<Issue>,
        pub claims: Vec<Claim>,
    }
}

record! {
    /// A mixin that asks for something its target does not have.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Issue {
        pub mixin: u32,
        /// Number in its list of targets.
        pub target: u32,
        /// One of [`issue`].
        pub what: u8,
        /// Number of the hook or need it is about.
        pub item: u32,
    }
}

pub mod issue {
    pub const NO_CLASS: u8 = 0;
    pub const NO_METHOD: u8 = 1;
    pub const NO_POINT: u8 = 2;
    pub const NO_MEMBER: u8 = 3;
}

record! {
    /// An instruction that a mixin replaces. Only one can.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Claim {
        pub class: Key,
        pub method: Key,
        pub insn: u32,
        pub mixin: u32,
        pub hook: u32,
    }
}

/// A class of the platform as the target of a mixin.
struct GameTarget<'a> {
    platform: &'a Platform,
    row: &'a ClassRow,
    methods: Vec<Method>,
}

impl mixin::Target for GameTarget<'_> {
    fn methods(&self) -> &[Method] {
        &self.methods
    }
    fn has(&self, m: Key) -> bool {
        self.platform.members(self.row).iter().any(|r| r.key == m)
    }
    fn has_name(&self, name: Key) -> bool {
        self.methods.iter().any(|m| m.name == name)
    }
}

/// Settle everything about a jar that depends on nothing but the platform.
pub fn settle(jar: &mut JarIndex, p: Option<&Platform>) -> Fit {
    let mut fit = Fit::default();
    let mut keep: Vec<RefRow> = vec![];
    for r in std::mem::take(&mut jar.refs) {
        let known = p.and_then(|p| p.class(r.owner).map(|c| (p, c)));
        let Some((p, _)) = known else {
            keep.push(r);
            continue;
        };
        if r.member == 0 || find_member(p, r.owner, r.member, 0) != Some(false) {
            continue;
        }
        fit.missing.push(keep.len() as u32);
        keep.push(r);
    }
    jar.refs = keep;
    if let Some(p) = p.filter(|p| p.shelf.game) {
        mixins(jar, p, &mut fit);
    }
    slim(jar);
    fit
}

/// `None` when part of the family of the class is not known.
pub fn find_member(p: &Platform, class: Key, m: Key, depth: u8) -> Option<bool> {
    let Some(c) = p.class(class) else { return None };
    if p.members(c).iter().any(|r| r.key == m) {
        return Some(true);
    }
    if depth > 60 {
        return None;
    }
    let mut unsure = false;
    for l in p.links(c).iter().filter(|l| **l != 0) {
        match super::java_member(*l, m) {
            Some(true) => return Some(true),
            Some(false) => continue,
            None => {}
        }
        match find_member(p, *l, m, depth + 1) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => unsure = true,
        }
    }
    if unsure { None } else { Some(false) }
}

fn mixins(jar: &JarIndex, p: &Platform, fit: &mut Fit) {
    for (n, m) in jar.mixins.iter().enumerate() {
        for (t, name) in m.targets.iter().enumerate() {
            let k = key(name);
            let mut tell = |what: u8, item: usize| {
                fit.issues.push(Issue { mixin: n as u32, target: t as u32, what, item: item as u32 });
            };
            let Some(row) = p.class(k) else {
                if name.starts_with("net/minecraft/") || name.starts_with("com/mojang/") {
                    tell(issue::NO_CLASS, 0);
                }
                continue;
            };
            // Libraries have no code on the shelf, so only the game itself can be compared.
            let Some(methods) = p.code(k) else { continue };
            let target = GameTarget { platform: p, row, methods };
            compare(m, &target, &mut tell, &mut |hook, method, insn| {
                fit.claims.push(Claim { class: k, method, insn, mixin: n as u32, hook: hook as u32 });
            });
        }
    }
}

/// Report what does not fit with `tell(what, item)` and what is replaced with `claim(hook, method, instruction)`.
pub fn compare(
    m: &super::mixin::Mixin,
    target: &dyn mixin::Target,
    tell: &mut dyn FnMut(u8, usize),
    claim: &mut dyn FnMut(usize, Key, u32),
) {
    for (i, need) in m.needs.iter().enumerate() {
        if !mixin::has(need, target) {
            tell(issue::NO_MEMBER, i);
        }
    }
    for (i, h) in m.hooks.iter().enumerate() {
        let r = mixin::reach(h, target.methods());
        if h.require > 0 {
            if r.no_method {
                tell(issue::NO_METHOD, i);
            } else if !r.unsure && r.places.len() < h.require as usize {
                tell(issue::NO_POINT, i);
            }
        }
        if replaces(h) {
            r.places.iter().filter(|(_, n)| *n != u32::MAX).for_each(|(method, n)| claim(i, *method, *n));
        }
    }
}

/// Only one hook of these kinds can have an instruction.
pub fn replaces(h: &Hook) -> bool {
    matches!(h.kind, kind::REDIRECT | kind::CONSTANT)
}

/// Drop the texts that nothing points at any more.
fn slim(jar: &mut JarIndex) {
    let old = std::mem::take(&mut jar.texts);
    let mut new = Interner::default();
    new.add("");
    for c in &mut jar.classes {
        c.name = new.add_keyed(c.key, old.get(c.name));
    }
    for r in &mut jar.refs {
        r.owner_name = new.add_keyed(r.owner, old.get(r.owner_name));
        r.name = new.add(old.get(r.name));
        r.desc = new.add(old.get(r.desc));
        r.at = new.add(old.get(r.at));
    }
    jar.texts = new.done();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mappings_of_both_versions() {
        let one = "v1\tofficial\tintermediary\nCLASS\ta\tnet/minecraft/class_1\nFIELD\ta\tI\tb\tfield_1\nMETHOD\ta\t(La;)V\tc\tmethod_1\n";
        let two = "tiny\t2\t0\tofficial\tintermediary\nc\ta\tnet/minecraft/class_1\n\tf\tI\tb\tfield_1\n\tm\t(La;)V\tc\tmethod_1\n";
        for t in [one, two] {
            let map = Mapping::parse(t);
            // `d` extends `a`.
            let parents: KeyMap<Vec<Key>> = [(key("d"), vec![key("a")])].into_iter().collect();
            let r = Renamed { map: &map, parents: &parents, descs: RefCell::default() };
            let m = MemberRef { owner: "d", name: "c", desc: "(La;)V", kind: crate::classfile::RefKind::Method };
            assert_eq!(r.member(&m), (key("method_1"), key("(Lnet/minecraft/class_1;)V")), "{t}");
            assert_eq!(r.class("a"), key("net/minecraft/class_1"));
            assert_eq!(r.class("[La;"), key("[Lnet/minecraft/class_1;"));
            assert_eq!(r.class("[I"), key("[I"));
        }
        assert!(Mapping::parse("v1\tofficial\tintermediary\nCLASS\ta\ta\n").classes.is_empty(), "nothing is renamed");
    }
}
