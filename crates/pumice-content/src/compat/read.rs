//! One jar, read once: what its classes have, what they ask of others, and when.

use super::codec::{Interner, Key, KeyMap, KeySet, Texts, key, member, record};
use super::mixin::{self, Config, Mixin, Setup};
use crate::classfile::{ACC_ABSTRACT, ACC_INTERFACE, Full, MemberRef, Op, RefKind, element_type};
use crate::modfile::{self, ModFile, ModMeta};
use crate::{lenient, modfile::MAX_NESTED};
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Seek};
use zip::ZipArchive;

/// Bits that say for which family of loaders something holds. A jar can serve both.
pub const FABRIC: u8 = 1;
pub const FORGE: u8 = 2;

pub mod flag {
    /// The use sits in a `try` that would catch it, everywhere it appears.
    pub const GUARDED: u8 = 1;
    /// The class cannot even be loaded without it.
    pub const PARENT: u8 = 2;
    /// Happens for certain when the game starts, with a loader of the Fabric family.
    pub const START_FABRIC: u8 = 4;
    pub const START_FORGE: u8 = 8;
    /// The use is in code that the mod itself can get to.
    pub const REACHED_FABRIC: u8 = 16;
    pub const REACHED_FORGE: u8 = 32;
    pub const STATIC: u8 = 64;
}

/// Forge loads files in groups. Only those of one group must not share packages.
pub mod layer {
    pub const GAME: u8 = 0;
    pub const PLUGIN: u8 = 1;
    pub const SERVICE: u8 = 2;
    /// What asks to be loaded before everything else.
    pub const EARLY: &[&str] = &[
        "cpw.mods.modlauncher.api.ITransformationService",
        "net.neoforged.neoforgespi.locating.IModFileCandidateLocator",
        "net.neoforged.neoforgespi.locating.IDependencyLocator",
        "net.neoforged.neoforgespi.locating.IModFileReader",
        "net.neoforged.neoforgespi.earlywindow.GraphicsBootstrapper",
        "net.neoforged.neoforgespi.earlywindow.ImmediateWindowProvider",
        "net.minecraftforge.forgespi.locating.IModLocator",
        "net.minecraftforge.forgespi.locating.IDependencyLocator",
    ];
}

record! {
    #[derive(Debug, Clone, Default)]
    pub struct JarIndex {
        pub texts: Texts,
        pub classes: Vec<ClassRow>,
        /// Parents and interfaces of the classes.
        pub links: Vec<Key>,
        pub members: Vec<MemberRow>,
        pub refs: Vec<RefRow>,
        pub configs: Vec<Config>,
        pub mixins: Vec<Mixin>,
        pub nested: Vec<Nested>,
        /// Classes whose members were opened to others with an access widener or transformer.
        pub opened: Vec<Key>,
        /// The naming the access widener was written for: `intermediary`, `official`...
        pub widener: Option<String>,
        /// `mods` of [`ModFile`], as JSON.
        pub mods: String,
        /// Changes the game with code of its own, outside mixins.
        pub coremod: bool,
        /// Classes that could not be read.
        pub damaged: u32,
        /// Where Forge puts it, see [`layer`].
        pub layer: u8,
    }
}

record! {
    #[derive(Debug, Clone, Copy)]
    pub struct ClassRow {
        pub key: Key,
        pub name: u32,
        /// The parent comes first.
        pub links: u32,
        pub links_n: u16,
        pub members: u32,
        pub members_n: u16,
        pub access: u16,
        pub major: u16,
        /// `REACHED_*` of [`flag`].
        pub reached: u8,
    }
}

record! {
    #[derive(Debug, Clone, Copy)]
    pub struct MemberRow {
        pub key: Key,
        pub access: u16,
    }
}

record! {
    /// Something of another jar that this one uses.
    #[derive(Debug, Clone, Copy)]
    pub struct RefRow {
        pub owner: Key,
        /// 0 for the class itself.
        pub member: Key,
        pub owner_name: u32,
        pub name: u32,
        pub desc: u32,
        /// Class and method where it is used, the most telling place when there are several.
        pub from: u32,
        pub at: u32,
        /// 0 class, 1 field, 2 method, 3 method of an interface.
        pub kind: u8,
        /// Of [`flag`].
        pub flags: u8,
    }
}

record! {
    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct Nested {
        pub path: String,
        pub sha1: String,
        /// `group:artifact` and accepted versions, from Jar-in-Jar of Forge and NeoForge.
        pub id: Option<String>,
        pub range: String,
        pub version: String,
    }
}

impl JarIndex {
    pub fn mods(&self) -> Vec<ModMeta> {
        serde_json::from_str(&self.mods).unwrap_or_default()
    }
    pub fn links_of(&self, c: &ClassRow) -> &[Key] {
        self.links.get(c.links as usize..c.links as usize + c.links_n as usize).unwrap_or_default()
    }
    pub fn members_of(&self, c: &ClassRow) -> &[MemberRow] {
        self.members.get(c.members as usize..c.members as usize + c.members_n as usize).unwrap_or_default()
    }
    pub fn name_of(&self, c: &ClassRow) -> &str {
        self.texts.get(c.name)
    }
}

/// Classes of Java itself, which every version of it has.
pub fn is_java(class: &str) -> bool {
    ["java/", "javax/", "jdk/", "sun/", "com/sun/", "org/w3c/dom/", "org/xml/sax/", "org/ietf/jgss/", "netscape/"]
        .iter()
        .any(|p| class.starts_with(p))
}

/// Errors that mean something was missing. Code that catches one of them expects it.
const LINK_ERRORS: &[&str] = &[
    "java/lang/Throwable",
    "java/lang/Error",
    "java/lang/LinkageError",
    "java/lang/NoClassDefFoundError",
    "java/lang/IncompatibleClassChangeError",
    "java/lang/NoSuchMethodError",
    "java/lang/NoSuchFieldError",
    "java/lang/AbstractMethodError",
    "java/lang/ExceptionInInitializerError",
];

/// Everything a method surely does when it is called.
#[derive(Default)]
struct Flow {
    calls: Vec<(Key, Key)>,
    /// Own classes whose static part runs.
    inits: Vec<Key>,
    refs: Vec<u32>,
}

struct Builder {
    texts: Interner,
    out: JarIndex,
    own: KeyMap<u32>,
    own_names: KeySet,
    flows: HashMap<(Key, Key), Flow>,
    refs: KeyMap<u32>,
    /// Which own classes each class mentions.
    edges: Vec<Vec<Key>>,
    /// Refs per class, to spread what is reached.
    uses: Vec<HashSet<u32>>,
}

/// Where the code of a mod begins.
#[derive(Default)]
struct Starts {
    /// Classes that somebody will load, by loader family.
    seeds: Vec<(Key, u8)>,
    /// Methods that surely run at start.
    calls: Vec<(Key, Key, u8)>,
}

/// Read a jar. The jars inside it are handed to `inner`, which gives back their SHA-1.
pub fn read<R: Read + Seek>(zip: &mut ZipArchive<R>, inner: &mut dyn FnMut(&str, Vec<u8>) -> Option<String>) -> JarIndex {
    let (info, jars) = modfile::describe(zip);
    let names: Vec<String> = zip.file_names().flatten().map(|n| n.into_owned()).collect();
    let mut b = Builder {
        texts: Interner::default(),
        out: JarIndex { mods: serde_json::to_string(&info.mods).unwrap_or_default(), ..Default::default() },
        own: KeyMap::default(),
        own_names: names.iter().filter_map(|n| n.strip_suffix(".class")).map(key).collect(),
        flows: HashMap::new(),
        refs: KeyMap::default(),
        edges: vec![],
        uses: vec![],
    };
    b.texts.add("");

    let mut starts = Starts::default();
    let setups = b.configs(zip, &info, &mut starts);
    let mut wanted: HashMap<&str, (u32, bool)> = HashMap::new();
    for (i, s) in setups.iter().enumerate() {
        for (class, server) in &s.classes {
            wanted.insert(class, (i as u32, *server));
        }
    }
    entrypoints(zip, &info, &mut starts);
    services(zip, &names, &mut starts);
    b.wideners(zip, &info);
    b.nested(zip, &jars, inner);

    for n in names.iter().filter(|n| n.ends_with(".class")) {
        if n.ends_with("module-info.class") || n.ends_with("package-info.class") {
            continue;
        }
        // Files under a number replace the plain ones on a newer Java. Both count as the same class.
        let versioned = n.starts_with("META-INF/versions/");
        let class = n.strip_prefix("META-INF/versions/").and_then(|r| r.split_once('/')).map_or(n.as_str(), |(_, r)| r);
        if class.starts_with("META-INF/") {
            continue;
        }
        let Ok(Some(bytes)) = zipx::read_entry(zip, n) else {
            b.out.damaged += 1;
            continue;
        };
        match b.class(class.trim_end_matches(".class"), &bytes, &setups, &wanted, &mut starts) {
            None => b.out.damaged += 1,
            // Java leaves them alone when they are too new for it.
            Some(()) if versioned => {
                let k = key(class.trim_end_matches(".class"));
                b.out.classes.last_mut().filter(|c| c.key == k).into_iter().for_each(|c| c.major = 0);
            }
            Some(()) => {}
        }
    }
    let found: HashSet<&str> = names.iter().filter_map(|n| n.strip_suffix(".class")).collect();
    for (i, s) in setups.iter().enumerate() {
        b.out.configs[i].absent = s.classes.iter().filter(|(c, _)| !found.contains(c.as_str())).map(|(c, _)| c.clone()).collect();
    }
    b.finish(&info, starts)
}

impl Builder {
    fn configs<R: Read + Seek>(&mut self, zip: &mut ZipArchive<R>, info: &ModFile, starts: &mut Starts) -> Vec<Setup> {
        // Fabric can keep a file for the server, NeoForge can ask for other mods.
        let fabric = json(zip, "fabric.mod.json");
        let server: Vec<&str> = fabric["mixins"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["environment"] == "server")
            .filter_map(|m| m["config"].as_str())
            .collect();
        let toml = text(zip, "META-INF/neoforge.mods.toml").and_then(|t| toml::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
        let asks: Vec<&str> = toml["mixins"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|m| m["requiredMods"].as_array().is_some_and(|r| !r.is_empty()))
            .filter_map(|m| m["config"].as_str())
            .collect();
        let mut out: Vec<Setup> = vec![];
        for m in &info.mods {
            for name in &m.mixin_configs {
                let flavour = flavour(&m.loader);
                if let Some(s) = out.iter_mut().find(|s| s.config.name == *name) {
                    s.config.flavours |= flavour;
                    continue;
                }
                let Some(mut s) = mixin::setup(name, &mut |f| zipx::read_entry(zip, f).ok().flatten()) else { continue };
                s.config.flavours = flavour;
                s.config.server_only = server.contains(&name.as_str());
                s.config.conditional = asks.contains(&name.as_str());
                out.push(s);
            }
        }
        for s in &out {
            let f = s.config.flavours;
            starts.seeds.extend(s.classes.iter().map(|(c, _)| (key(c), f)));
            starts.seeds.extend(s.config.plugin.iter().map(|p| (key(p), f)));
        }
        self.out.configs = out.iter().map(|s| s.config.clone()).collect();
        out
    }

    fn wideners<R: Read + Seek>(&mut self, zip: &mut ZipArchive<R>, info: &ModFile) {
        let fabric = json(zip, "fabric.mod.json");
        if let Some(t) = fabric["accessWidener"].as_str().and_then(|n| text(zip, n)) {
            let mut lines = t.lines();
            let head: Vec<&str> = lines.next().unwrap_or_default().split_whitespace().collect();
            self.out.widener = head.get(2).map(|s| s.to_string());
            for l in lines {
                let w: Vec<&str> = l.split('#').next().unwrap_or_default().split_whitespace().collect();
                if let [_, "class" | "method" | "field", class, ..] = w[..] {
                    self.out.opened.push(key(class));
                }
            }
        }
        if info.mods.iter().any(|m| flavour(&m.loader) == FORGE) {
            let mut files = vec!["META-INF/accesstransformer.cfg".to_string()];
            let toml = text(zip, "META-INF/neoforge.mods.toml").and_then(|t| toml::from_str::<Value>(&t).ok()).unwrap_or(Value::Null);
            files.extend(toml["accessTransformers"].as_array().into_iter().flatten().filter_map(|a| Some(a["file"].as_str()?.to_string())));
            for t in files.iter().filter_map(|f| text(zip, f)) {
                for l in t.lines() {
                    let l = l.split('#').next().unwrap_or_default();
                    if let Some(class) = l.split_whitespace().nth(1) {
                        self.out.opened.push(key(&class.replace('.', "/")));
                    }
                }
            }
        }
        self.out.coremod = zip.index_for_name("META-INF/coremods.json").is_some()
            || ["cpw.mods.modlauncher.api.ITransformationService", "net.neoforged.neoforgespi.transformation.ClassProcessor"]
                .iter()
                .any(|s| zip.index_for_name(&format!("META-INF/services/{s}")).is_some());
        let manifest = text(zip, "META-INF/MANIFEST.MF").map(|t| modfile::manifest(t.as_bytes())).unwrap_or_default();
        let kind = manifest.iter().find(|(k, _)| k.eq_ignore_ascii_case("FMLModType")).map(|(_, v)| v.as_str());
        self.out.layer = match kind {
            _ if layer::EARLY.iter().any(|s| zip.index_for_name(&format!("META-INF/services/{s}")).is_some()) => layer::SERVICE,
            Some("LIBRARY" | "LANGPROVIDER") => layer::PLUGIN,
            _ => layer::GAME,
        };
        self.out.coremod |= fabric["entrypoints"]["mm:early_risers"].is_array();
    }

    fn nested<R: Read + Seek>(&mut self, zip: &mut ZipArchive<R>, jars: &[String], inner: &mut dyn FnMut(&str, Vec<u8>) -> Option<String>) {
        let list = json(zip, "META-INF/jarjar/metadata.json");
        for path in jars {
            if !zip.by_name(path).is_ok_and(|e| e.size() <= MAX_NESTED) {
                continue;
            }
            let Some(sha1) = zipx::read_entry(zip, path).ok().flatten().and_then(|b| inner(path, b)) else { continue };
            let mut n = Nested { path: path.clone(), sha1, ..Default::default() };
            if let Some(j) = list["jars"].as_array().into_iter().flatten().find(|j| j["path"] == path.as_str()) {
                let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
                n.id = Some(format!("{}:{}", s(&j["identifier"]["group"]), s(&j["identifier"]["artifact"])));
                n.range = s(&j["version"]["range"]);
                n.version = s(&j["version"]["artifactVersion"]);
            }
            self.out.nested.push(n);
        }
    }

    fn class(
        &mut self,
        path: &str,
        bytes: &[u8],
        setups: &[Setup],
        wanted: &HashMap<&str, (u32, bool)>,
        starts: &mut Starts,
    ) -> Option<()> {
        let c = Full::read(bytes, |has| has(mixin::MIXIN))?;
        // Java cannot find a class in another place than its name says. Some mods keep spare ones like that.
        if c.name != path {
            return Some(());
        }
        let k = key(c.name);
        let row = self.out.classes.len() as u32;
        let (links, members) = (self.out.links.len() as u32, self.out.members.len() as u32);
        self.out.links.push(c.parent.map_or(0, key));
        self.out.links.extend(c.interfaces.iter().map(|i| key(i)));
        let list = c.fields.iter().chain(&c.methods);
        self.out.members.extend(list.map(|m| MemberRow { key: member(m.name, m.desc), access: m.access }));
        let name = self.texts.add_keyed(k, c.name);
        self.out.classes.push(ClassRow {
            key: k,
            name,
            links,
            links_n: c.interfaces.len() as u16 + 1,
            members,
            members_n: (c.fields.len() + c.methods.len()).min(u16::MAX as usize) as u16,
            access: c.access,
            major: c.major,
            reached: 0,
        });
        self.own.entry(k).or_insert(row);
        self.uses.push(HashSet::new());

        let mut edges: Vec<Key> = c.classes().filter(|n| !is_java(n)).map(key).filter(|n| self.own_names.contains(n)).collect();
        // Classes named in a text are often loaded by that name.
        for t in c.texts().filter(|t| t.len() < 200 && t.contains(['.', '/'])) {
            let n = key(&t.replace('.', "/"));
            if self.own_names.contains(&n) {
                edges.push(n);
            }
        }
        edges.sort_unstable();
        edges.dedup();
        self.edges.push(edges);

        for p in c.parent.iter().chain(&c.interfaces) {
            self.class_ref(p, row, 0, flag::PARENT);
        }
        for m in &c.methods {
            self.method(&c, row, k, m);
        }
        for m in c.handles() {
            self.member_ref(&m, row, 0, false, 0);
        }
        // Forge finds classes by their annotations, and so do JEI, Jade and others.
        if c.annotations.iter().any(|a| seeks(&a.kind)) {
            starts.seeds.push((k, FORGE));
        }
        if c.annotations.iter().any(|a| matches!(a.kind.as_str(), "Lnet/minecraftforge/fml/common/Mod;" | "Lnet/neoforged/fml/common/Mod;"))
        {
            // Not when it is only for a server.
            let server = c
                .annotations
                .iter()
                .any(|a| a.get("dist").is_some_and(|d| d.items().len() == 1 && d.items()[0].text().is_some_and(|t| t.contains("SERVER"))));
            if !server {
                let ctors = c.methods.iter().filter(|m| m.name == "<init>" || m.name == "<clinit>");
                starts.calls.extend(ctors.map(|m| (k, member(m.name, m.desc), FORGE)));
            }
        }
        if let Some((config, server)) = wanted.get(c.name)
            && let Some(m) = mixin::read(&c, &setups[*config as usize], row, *config, *server)
        {
            self.out.mixins.push(m);
        }
        Some(())
    }

    fn method(&mut self, c: &Full, row: u32, class: Key, m: &crate::classfile::Member) {
        let Some(code) = &m.code else { return };
        let at = self.texts.add(m.name);
        let mut flow = Flow::default();
        // Code before this position may be skipped.
        let mut maybe_until = 0u32;
        // Somebody may have left the method already.
        let mut left = false;
        let guards: Vec<(u32, u32)> = code
            .handlers
            .iter()
            .filter(|(_, _, t)| t.is_some_and(|t| LINK_ERRORS.contains(&t)))
            .map(|(a, b, _)| (*a as u32, *b as u32))
            .collect();
        let known = c.walk(code, |pc, op| {
            let guarded = guards.iter().any(|(a, b)| pc >= *a && pc < *b);
            let sure = !left && pc >= maybe_until && !guarded;
            let flags = if guarded { flag::GUARDED } else { 0 };
            match op {
                Op::Jump { to, .. } | Op::Switch { to } if to > pc => maybe_until = maybe_until.max(to),
                Op::Return | Op::Throw => left = true,
                Op::Invoke(r, code) => {
                    if let Some(owner) = self.own_key(r.owner) {
                        if sure {
                            flow.calls.push((owner, member(r.name, r.desc)));
                            if code == 0xb8 {
                                flow.inits.push(owner);
                            }
                        }
                        return;
                    }
                    let f = flags | if code == 0xb8 { flag::STATIC } else { 0 };
                    if let Some(i) = self.member_ref(&r, row, at, sure, f)
                        && sure
                    {
                        flow.refs.push(i);
                    }
                }
                Op::Field(r, code) => {
                    let is_static = matches!(code, 0xb2 | 0xb3);
                    if let Some(owner) = self.own_key(r.owner) {
                        if sure && is_static {
                            flow.inits.push(owner);
                        }
                        return;
                    }
                    if let Some(i) = self.member_ref(&r, row, at, sure, flags | if is_static { flag::STATIC } else { 0 })
                        && sure
                    {
                        flow.refs.push(i);
                    }
                }
                Op::New(t) => {
                    if let Some(owner) = self.own_key(t) {
                        if sure {
                            flow.inits.push(owner);
                        }
                    } else if let Some(i) = self.class_ref(t, row, at, flags)
                        && sure
                    {
                        flow.refs.push(i);
                    }
                }
                Op::Type(t) => {
                    if self.own_key(t).is_none() {
                        self.class_ref(t, row, at, flags);
                    }
                }
                _ => {}
            }
        });
        if known.is_some() && !(flow.calls.is_empty() && flow.inits.is_empty() && flow.refs.is_empty()) {
            self.flows.insert((class, member(m.name, m.desc)), flow);
        }
    }

    fn own_key(&self, name: &str) -> Option<Key> {
        let k = key(name);
        self.own_names.contains(&k).then_some(k)
    }

    fn class_ref(&mut self, name: &str, row: u32, at: u32, flags: u8) -> Option<u32> {
        let name = element_type(name)?;
        self.add_ref(name, "", "", 0, row, at, flags)
    }

    fn member_ref(&mut self, m: &MemberRef, row: u32, at: u32, sure: bool, flags: u8) -> Option<u32> {
        // Arrays have the methods of `Object`.
        if m.owner.starts_with('[') || self.own_names.contains(&key(m.owner)) {
            return None;
        }
        let kind = match m.kind {
            RefKind::Field => 1,
            RefKind::Method => 2,
            RefKind::InterfaceMethod => 3,
        };
        let i = self.add_ref(m.owner, m.name, m.desc, kind, row, at, flags)?;
        if sure {
            // The place that surely runs is the one worth showing.
            (self.out.refs[i as usize].from, self.out.refs[i as usize].at) = (row, at);
        }
        Some(i)
    }

    #[allow(clippy::too_many_arguments)]
    fn add_ref(&mut self, owner: &str, name: &str, desc: &str, kind: u8, row: u32, at: u32, flags: u8) -> Option<u32> {
        if is_java(owner) || self.own_names.contains(&key(owner)) {
            return None;
        }
        let k = key(owner);
        let m = if kind == 0 { 0 } else { member(name, desc) };
        let id = super::codec::member_key(k, m ^ kind as u64);
        let i = match self.refs.get(&id) {
            Some(i) => {
                let r = &mut self.out.refs[*i as usize];
                let guarded = r.flags & flags & flag::GUARDED;
                r.flags = (r.flags | flags) & !flag::GUARDED | guarded;
                *i
            }
            None => {
                let i = self.out.refs.len() as u32;
                self.refs.insert(id, i);
                let (owner_name, name, desc) = (self.texts.add_keyed(k, owner), self.texts.add(name), self.texts.add(desc));
                self.out.refs.push(RefRow { owner: k, member: m, owner_name, name, desc, from: row, at, kind, flags });
                i
            }
        };
        self.uses[row as usize].insert(i);
        Some(i)
    }

    fn finish(mut self, info: &ModFile, starts: Starts) -> JarIndex {
        for (family, reached, start) in
            [(FABRIC, flag::REACHED_FABRIC, flag::START_FABRIC), (FORGE, flag::REACHED_FORGE, flag::START_FORGE)]
        {
            let library = !info.mods.iter().any(|m| flavour(&m.loader) == family);
            // Without a mod for this loader, others decide what is used.
            let mut queue: VecDeque<u32> = if library {
                (0..self.out.classes.len() as u32).collect()
            } else {
                starts.seeds.iter().filter(|(_, f)| f & family != 0).filter_map(|(k, _)| self.own.get(k).copied()).collect()
            };
            while let Some(i) = queue.pop_front() {
                let c = &mut self.out.classes[i as usize];
                if c.reached & reached != 0 {
                    continue;
                }
                c.reached |= reached;
                queue.extend(self.edges[i as usize].iter().filter_map(|k| self.own.get(k).copied()));
            }
            for (i, uses) in self.uses.iter().enumerate() {
                if self.out.classes[i].reached & reached != 0 {
                    for r in uses {
                        self.out.refs[*r as usize].flags |= reached;
                    }
                }
            }
            self.start(family, start, &starts);
        }
        // A place that nobody gets to says little when there is another one.
        for (i, uses) in self.uses.iter().enumerate() {
            let c = self.out.classes[i];
            for r in uses {
                let r = &mut self.out.refs[*r as usize];
                let starts = r.flags & (flag::START_FABRIC | flag::START_FORGE) != 0;
                if !starts && c.reached != 0 && self.out.classes[r.from as usize].reached == 0 {
                    (r.from, r.at) = (i as u32, 0);
                }
            }
        }
        self.out.texts = self.texts.done();
        self.out
    }

    /// Follow what surely runs, from the methods the loader calls.
    fn start(&mut self, family: u8, start: u8, starts: &Starts) {
        let mut queue: Vec<(Key, Key)> = starts.calls.iter().filter(|(_, _, f)| f & family != 0).map(|(a, b, _)| (*a, *b)).collect();
        let clinit = member("<clinit>", "()V");
        let mut inits: Vec<Key> = queue.iter().map(|(c, _)| *c).collect();
        let mut done: HashSet<(Key, Key)> = HashSet::new();
        let mut loaded = KeySet::default();
        loop {
            while let Some(k) = inits.pop() {
                if !loaded.insert(k) {
                    continue;
                }
                let Some(i) = self.own.get(&k) else { continue };
                queue.push((k, clinit));
                let row = self.out.classes[*i as usize];
                // The parent is prepared first.
                inits.push(self.out.links[row.links as usize]);
                for r in &self.uses[*i as usize] {
                    let r = &mut self.out.refs[*r as usize];
                    if r.flags & flag::PARENT != 0 && r.kind == 0 {
                        r.flags |= start;
                        r.from = *i;
                    }
                }
            }
            let Some((class, m)) = queue.pop() else { break };
            let Some((class, m)) = self.find_own(class, m).filter(|x| done.insert(*x)) else { continue };
            let Some(f) = self.flows.get(&(class, m)) else { continue };
            queue.extend(&f.calls);
            inits.extend(&f.inits);
            for r in &f.refs {
                self.out.refs[*r as usize].flags |= start;
            }
        }
    }

    /// The class of this jar that really holds a method, starting at `class` and going up.
    fn find_own(&self, mut class: Key, m: Key) -> Option<(Key, Key)> {
        for _ in 0..30 {
            let row = &self.out.classes[*self.own.get(&class)? as usize];
            if let Some(x) = self.out.members_of(row).iter().find(|x| x.key == m) {
                return (x.access & ACC_ABSTRACT == 0).then_some((class, m));
            }
            if row.access & ACC_INTERFACE != 0 {
                return None;
            }
            class = self.out.links[row.links as usize];
        }
        None
    }
}

/// The family a style of metadata belongs to. 0 for plugins of servers.
pub fn flavour(loader: &str) -> u8 {
    match loader {
        "fabric" | "quilt" => FABRIC,
        "forge" | "neoforge" => FORGE,
        _ => 0,
    }
}

/// Whether some program may look for classes with this annotation.
fn seeks(annotation: &str) -> bool {
    ![
        "Ljava/",
        "Lkotlin/",
        "Lscala/",
        "Lorg/jetbrains/",
        "Lorg/jspecify/",
        "Ljavax/annotation/",
        "Lorg/spongepowered/",
        "Lnet/fabricmc/api/",
        "Lnet/minecraftforge/api/distmarker/",
        "Lnet/neoforged/api/distmarker/",
        "Lcom/google/",
        "Lcom/mojang/",
        "Lnet/minecraft/",
        "Lorg/apache/",
        "Lorg/checkerframework/",
    ]
    .iter()
    .any(|p| annotation.starts_with(p))
}

fn text<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Option<String> {
    zipx::read_entry(zip, name).ok().flatten().map(|b| String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string())
}

fn json<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str) -> Value {
    zipx::read_entry(zip, name).ok().flatten().and_then(|b| lenient::json(&b).ok()).unwrap_or(Value::Null)
}

/// Classes that the metadata names. Those for the start of the game also run for certain.
fn entrypoints<R: Read + Seek>(zip: &mut ZipArchive<R>, info: &ModFile, out: &mut Starts) {
    let mut add = |v: &Value| {
        for (name, list) in v.as_object().into_iter().flatten() {
            let method = match name.as_str() {
                "main" | "init" => Some("onInitialize"),
                "client" | "client_init" => Some("onInitializeClient"),
                "preLaunch" | "pre_launch" => Some("onPreLaunch"),
                _ => None,
            };
            let items = if let Value::Array(a) = list { a.as_slice() } else { std::slice::from_ref(list) };
            for e in items {
                let Some(s) = e.as_str().or_else(|| e["value"].as_str()) else { continue };
                let (class, own) = s.split_once("::").map_or((s, None), |(c, m)| (c, Some(m)));
                let class = key(&class.replace('.', "/"));
                out.seeds.push((class, FABRIC));
                let Some(method) = method else { continue };
                // Quilt hands the mod container over. Both forms are tried; only one exists.
                for m in [own.unwrap_or(method)] {
                    out.calls.push((class, member(m, "()V"), FABRIC));
                    out.calls.push((class, member(m, "(Lorg/quiltmc/loader/api/ModContainer;)V"), FABRIC));
                }
                if own.is_none() {
                    out.calls.push((class, member("<init>", "()V"), FABRIC));
                }
            }
        }
    };
    if info.mods.iter().any(|m| m.loader == "fabric") {
        let v = json(zip, "fabric.mod.json");
        for v in v.as_array().map(Vec::as_slice).unwrap_or(std::slice::from_ref(&v)) {
            add(&v["entrypoints"]);
        }
    }
    if info.mods.iter().any(|m| m.loader == "quilt") {
        add(&json(zip, "quilt.mod.json")["quilt_loader"]["entrypoints"]);
    }
}

/// Classes that Java loads through `META-INF/services`.
fn services<R: Read + Seek>(zip: &mut ZipArchive<R>, names: &[String], out: &mut Starts) {
    for n in names.iter().filter(|n| n.starts_with("META-INF/services/") && !n.ends_with('/')) {
        for l in text(zip, n).unwrap_or_default().lines() {
            let class = l.split('#').next().unwrap_or_default().trim();
            if !class.is_empty() {
                out.seeds.push((key(&class.replace('.', "/")), FABRIC | FORGE));
            }
        }
    }
}
