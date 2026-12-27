//! What the comparison means for the person who wants to play.
//!
//! All the evidence about the same two files becomes one finding, with the worst that can happen as its
//! sentence and the rest behind "why do you think so?". How sure a finding is follows from two
//! questions: does the game surely get to that place, and is the thing surely missing.

use super::fix::{self, CompatFix};
use super::learned::Experience;
use super::platform::issue;
use super::world::{Clash, Gap, Lack, Misfit};
use super::{Candidate, Certainty, Compared, known};
use crate::graph::{EdgeKind, GraphProblem, ProblemKind, Severity};
use crate::mixins;
use pumice_base::content::Side;
use pumice_base::prelude::*;
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The same kind of thing said more often than this helps nobody.
const MAX_EVIDENCE: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    /// What the mods say about each other themselves. `problem` has the details.
    Declared,
    /// A case from the list of known ones.
    Known,
    /// Seen on this computer before.
    Experience,
    /// Needs a newer Java.
    Java,
    /// Made for another version of the game.
    Game,
    /// One uses parts of the other that are not there.
    Link,
    /// Both change the same part of the game.
    Clash,
    /// The loader refuses two files that contain the same parts, or cannot pick a version of a library.
    Package,
    /// Both bring the same library, in different versions.
    Copies,
    /// Does nothing on the computer of a player.
    ServerOnly,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FindingMod {
    /// Id the loader knows it by, when it has one.
    pub id: String,
    pub name: String,
    pub version: String,
    pub path: String,
    pub sha1: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    /// The same for the same files, so that it can be muted.
    pub id: String,
    pub kind: FindingKind,
    pub certainty: Certainty,
    /// What would happen, in one sentence.
    pub message: Text,
    /// The files it is about. The first is the one where it shows.
    pub mods: Vec<FindingMod>,
    /// Why the check thinks so.
    pub evidence: Vec<Text>,
    /// Where a known case is written down.
    pub source: Option<String>,
    /// What can be done about it, best first.
    pub fixes: Vec<CompatFix>,
    /// For what the metadata declares: the problem as `content.graph` tells it.
    pub problem: Option<GraphProblem>,
}

/// Everything about one pair of files, or about one file and the game.
#[derive(Default)]
struct Group {
    certainty: Option<Certainty>,
    kind: Option<FindingKind>,
    said: Vec<(Certainty, Text)>,
    /// Mixin classes that could be switched off by a setting: `(file, setting file, setting)`.
    switches: BTreeSet<(usize, &'static str, String)>,
}

impl Group {
    fn add(&mut self, kind: FindingKind, c: Certainty, why: Text) {
        if self.certainty.is_none_or(|x| c < x) {
            (self.certainty, self.kind) = (Some(c), Some(kind));
        }
        if !self.said.iter().any(|(_, t)| *t == why) {
            self.said.push((c, why));
        }
    }

    fn evidence(&mut self) -> Vec<Text> {
        self.said.sort_by_key(|(c, _)| *c);
        let more = self.said.len().saturating_sub(MAX_EVIDENCE);
        let mut out: Vec<Text> = self.said.drain(..).take(MAX_EVIDENCE).map(|(_, t)| t).collect();
        if more > 0 {
            out.push(text!("compat.why.more", "And {count} more places like these.", count = more));
        }
        out
    }
}

/// Everything there is to say about a set of mods, worst first.
pub fn all(c: &Compared, past: &Experience, list: &[Candidate]) -> Vec<Finding> {
    let s = Say { c, by_path: c.files.iter().enumerate().map(|(i, f)| (f.entry.path.as_str(), i)).collect() };
    let mut out = s.declared(list);
    let refused: HashSet<String> =
        out.iter().filter(|f| f.certainty == Certainty::WillCrash).flat_map(|f| f.mods.first().map(|m| m.path.clone())).collect();
    out.extend(s.known());
    out.extend(s.files());
    // When the loader already refuses a mod for what it needs, the code only says the same again.
    out.extend(s.pairs().into_iter().filter(|f| f.mods.len() > 1 || !refused.contains(&f.mods[0].path)));
    out.extend(s.packages());
    out.extend(s.seen(past));
    for f in &mut out {
        s.soften(f, past);
    }
    // One word about two files is enough. The declared one is the clearest.
    let mut told: HashMap<Vec<String>, Certainty> = HashMap::new();
    out.sort_by_key(|f| (f.certainty, f.kind));
    out.retain(|f| {
        let mut key: Vec<String> = f.mods.iter().map(|m| m.path.clone()).collect();
        key.sort();
        if key.len() < 2 {
            return true;
        }
        match told.get(&key) {
            Some(_) => false,
            None => told.insert(key, f.certainty).is_none(),
        }
    });
    for f in &mut out {
        f.fixes = fix::offer(c, f);
    }
    out
}

struct Say<'a, 'b> {
    c: &'b Compared<'a>,
    by_path: HashMap<&'b str, usize>,
}

impl Say<'_, '_> {
    fn who(&self, file: usize) -> FindingMod {
        let e = &self.c.files[file].entry;
        of_entry(e)
    }

    fn make(&self, kind: FindingKind, certainty: Certainty, message: Text, files: &[usize]) -> Finding {
        let mods: Vec<FindingMod> = files.iter().map(|f| self.who(*f)).collect();
        Finding { id: id_of(kind, &mods, ""), kind, certainty, message, mods, evidence: vec![], source: None, fixes: vec![], problem: None }
    }

    // ------------------------------------------------------------ what the metadata says

    fn declared(&self, list: &[Candidate]) -> Vec<Finding> {
        let fabric = self.c.world.family == super::read::FABRIC;
        let mut out = vec![];
        for p in self.c.graph.problems.iter().filter(|p| p.kind != ProblemKind::KnownIncompatible) {
            let mods: Vec<FindingMod> =
                p.paths.iter().filter_map(|path| list.iter().find(|c| c.entry.path == *path)).map(|c| of_entry(&c.entry)).collect();
            let certainty = match (p.severity, p.kind) {
                (_, ProblemKind::Duplicate) if self.quilt() => Certainty::WillCrash,
                (_, ProblemKind::Duplicate) => Certainty::Information,
                (Severity::Warning, _) => Certainty::MayMisbehave,
                // Fabric passes over files it cannot read as a mod. The mod is missing, but the game starts.
                (_, ProblemKind::WrongLoader) if fabric => Certainty::MayMisbehave,
                // Forge shows a message about the file and lets the game go on only when it is asked to.
                (_, ProblemKind::WrongLoader) => Certainty::Probably,
                _ => Certainty::WillCrash,
            };
            let missing = p.mods.get(1).filter(|_| matches!(p.kind, ProblemKind::Missing | ProblemKind::Disabled));
            let tail = format!("{:?}{}", p.kind, missing.map_or("", |m| m.as_str()));
            out.push(Finding {
                id: id_of(FindingKind::Declared, &mods, &tail),
                kind: FindingKind::Declared,
                certainty,
                message: p.message.clone(),
                evidence: vec![self.says(p)],
                mods,
                source: None,
                fixes: vec![],
                problem: Some(p.clone()),
            });
        }
        out
    }

    fn quilt(&self) -> bool {
        self.c.inst.loader.as_ref().is_some_and(|l| l.kind.as_str() == "quilt")
    }

    fn says(&self, p: &GraphProblem) -> Text {
        match p.kind {
            ProblemKind::Damaged => text!("compat.why.damaged", "The file could not be read to its end."),
            ProblemKind::Duplicate if self.quilt() => {
                text!("compat.why.twice", "Both files have the same id, and Quilt stops when it finds that.")
            }
            ProblemKind::Duplicate => text!("compat.why.duplicate", "Both files have the same id. The loader uses the newest of them."),
            ProblemKind::WrongLoader => text!("compat.why.loader", "The file has no description that this loader can read."),
            _ => text!("compat.why.declared", "The mods say so themselves, and the loader checks it before the game starts."),
        }
    }

    // ------------------------------------------------------------ known cases

    fn known(&self) -> Vec<Finding> {
        let here: Vec<(&str, &str, &str)> =
            self.c.graph.nodes.iter().filter_map(|n| Some((n.id.as_str(), n.version.as_str(), n.path.as_deref()?))).collect();
        let mods: Vec<(&str, &str)> = here.iter().map(|(id, v, _)| (*id, *v)).collect();
        let loader = self.c.inst.loader.as_ref().map(|l| l.kind.as_str());
        let file = |id: &str| here.iter().find(|(i, ..)| *i == id).and_then(|(.., p)| self.by_path.get(p)).copied();
        known::matching(&mods, loader, &self.c.inst.mc_version)
            .into_iter()
            .filter_map(|k| {
                let (a, b) = (file(k.a)?, file(k.b)?);
                if a == b {
                    return None;
                }
                let names = (self.who(a).name, self.who(b).name);
                let message = text!("compat.known", "{a} and {b} do not work together.", a = names.0, b = names.1);
                let mut f = self.make(FindingKind::Known, k.case.certainty, message, &[a, b]);
                f.evidence.push(k.case.why());
                f.source = Some(k.case.source.clone());
                f.id = id_of(FindingKind::Known, &f.mods, &k.case.id);
                if k.drop_first {
                    f.fixes.push(fix::switch_off(&self.c.inst.id, &f.mods[0], None));
                }
                Some(f)
            })
            .collect()
    }

    // ------------------------------------------------------------ single files

    fn files(&self) -> Vec<Finding> {
        let mut out = vec![];
        for (n, f) in self.c.files.iter().enumerate() {
            let own: Vec<_> = self.c.world.units.iter().filter(|u| u.file == n).collect();
            let name = f.entry.name.clone();
            // Java refuses classes made for a newer one. The oldest class in use shows what the mod needs.
            // Bundled parts do not count: mods bring some for a newer Java and leave them out themselves.
            if let Some(have) = self.c.java {
                let need = own
                    .iter()
                    .filter(|u| !u.mods.is_empty() && u.inside.is_none())
                    .filter_map(|u| u.jar.classes.iter().filter(|c| c.reached != 0 && c.major > 0).map(|c| c.major).min())
                    .max()
                    .map(|major| u32::from(major).saturating_sub(44));
                if let Some(need) = need.filter(|n| *n > have) {
                    let m = text!(
                        "compat.java",
                        "The game will close while it starts: {name} needs Java {need}, and this instance uses Java {have}.",
                        name = name.clone(),
                        need = need,
                        have = have
                    );
                    let mut f = self.make(FindingKind::Java, Certainty::WillCrash, m, &[n]);
                    f.evidence.push(text!("compat.why.java", "The code of the mod was made for Java {need} or newer.", need = need));
                    out.push(f);
                }
            }
            // On Fabric a mod for servers is not even loaded.
            let meta = f.meta.as_ref().and_then(|m| m.primary(self.c.inst.loader.as_ref().map(|l| l.kind.as_str())));
            if self.c.world.family == super::read::FABRIC && meta.is_some_and(|m| m.side == Side::Server) {
                let m = text!("compat.serverOnly", "{name} is only for servers. It does nothing here.", name = name.clone());
                let mut f = self.make(FindingKind::ServerOnly, Certainty::Information, m, &[n]);
                f.evidence.push(text!("compat.why.server", "Its description says that it is not for the computer of a player."));
                out.push(f);
            }
            // The loader stops at a file that opens parts of the game under names it does not use.
            let names = self.c.world.platform.filter(|p| p.shelf.game).map(|p| p.shelf.naming.as_str());
            let widener = own.iter().find_map(|u| u.jar.widener.as_deref()).filter(|_| self.c.world.family == super::read::FABRIC);
            if let (Some(names), Some(w)) = (names, widener)
                && (names == "intermediary") != (w == "intermediary")
            {
                let mut f = self.make(FindingKind::Game, Certainty::WillCrash, self.other_game(&name, Certainty::WillCrash), &[n]);
                f.evidence.push(text!("compat.why.names", "It knows the parts of the game by names that this version does not use."));
                out.push(f);
            }
        }
        out
    }

    // ------------------------------------------------------------ code against code

    fn pairs(&self) -> Vec<Finding> {
        let w = &self.c.world;
        let mut groups: BTreeMap<(usize, Option<usize>), Group> = BTreeMap::new();
        let file = |unit: usize| w.units[unit].file;
        for g in &self.c.gaps {
            let Some(c) = self.weigh(g) else { continue };
            let owner = g.owner.map(file);
            let of_game = ["net/minecraft/", "com/mojang/", "net/fabricmc/", "net/neoforged/", "net/minecraftforge/"];
            // A class that nobody here has is not the fault of the game.
            let game = owner.is_none() && (g.what != Lack::Class || of_game.iter().any(|p| g.class.starts_with(p)));
            let kind = if game { FindingKind::Game } else { FindingKind::Link };
            groups.entry((file(g.unit), owner)).or_default().add(kind, c, self.gap(g));
        }
        for m in &self.c.misfits {
            let Some(c) = self.weigh_misfit(m) else { continue };
            let other = m.by.map(|b| b.0).or(m.owner).map(file);
            let kind = match (m.by, m.owner) {
                (Some(_), _) => FindingKind::Clash,
                (_, Some(_)) => FindingKind::Link,
                _ => FindingKind::Game,
            };
            let e = groups.entry((file(m.unit), other)).or_default();
            e.add(kind, c, self.misfit(m));
            e.switches.extend(self.switch(m.unit, m.mixin));
        }
        for k in &self.c.clashes {
            let Some(c) = self.weigh_clash(k) else { continue };
            let e = groups.entry((file(k.loser.0), Some(file(k.winner.0)))).or_default();
            e.add(FindingKind::Clash, c, self.clash(k));
            e.switches.extend(self.switch(k.loser.0, k.loser.1));
            e.switches.extend(self.switch(k.winner.0, k.winner.1));
        }
        // What A misses in B and B in A is one story.
        let keys: Vec<(usize, Option<usize>)> = groups.keys().copied().collect();
        for (a, b) in keys {
            let Some(b) = b.filter(|b| a < *b) else { continue };
            let (x, y) = (groups.get(&(a, Some(b))), groups.get(&(b, Some(a))));
            let (Some(cx), Some(cy)) = (x.and_then(|g| g.certainty), y.and_then(|g| g.certainty)) else { continue };
            let (from, to) = if cy < cx { ((a, Some(b)), (b, Some(a))) } else { ((b, Some(a)), (a, Some(b))) };
            let Some(gone) = groups.remove(&from) else { continue };
            if let Some(g) = groups.get_mut(&to) {
                g.said.extend(gone.said);
                g.switches.extend(gone.switches);
            }
        }
        groups
            .into_iter()
            .filter(|((a, b), _)| Some(*a) != *b)
            .filter_map(|((a, b), mut g)| {
                let (kind, certainty) = (g.kind?, g.certainty?);
                let name = self.who(a).name;
                let mut f = match b {
                    None if kind == FindingKind::Link => {
                        let m = text!(
                            "compat.absent",
                            "The game will close while it starts: {name} needs something that is not here, or not in this version.",
                            name = name
                        );
                        self.make(kind, certainty, m, &[a])
                    }
                    None => self.make(kind, certainty, self.other_game(&name, certainty), &[a]),
                    Some(b) => self.make(kind, certainty, self.together(kind, certainty, &name, &self.who(b)), &[a, b]),
                };
                if b.is_none() {
                    f.id = id_of(kind, &f.mods, &self.c.inst.mc_version);
                }
                f.evidence = g.evidence();
                let at = |n: usize| f.mods.iter().find(|m| m.path == self.c.files[n].entry.path);
                f.fixes = g.switches.iter().filter_map(|(n, file, name)| fix::setting(&self.c.inst.id, at(*n)?, file, name)).collect();
                Some(f)
            })
            .collect()
    }

    /// Whether the author of `a` counts on `b` being there.
    fn needs(&self, a: usize, b: usize) -> bool {
        let ids = |n: usize| -> HashSet<&str> {
            let path = self.c.files[n].entry.path.as_str();
            self.c.graph.nodes.iter().filter(|x| x.path.as_deref() == Some(path)).map(|x| x.id.as_str()).collect()
        };
        let (a, b) = (ids(a), ids(b));
        self.c.graph.edges.iter().any(|e| e.kind == EdgeKind::Depends && a.contains(e.from.as_str()) && b.contains(e.to.as_str()))
    }

    fn weigh(&self, g: &Gap) -> Option<Certainty> {
        let w = &self.c.world;
        if g.start {
            return Some(Certainty::WillCrash);
        }
        if !g.reached {
            return None;
        }
        let Some(owner) = g.owner else {
            // Many mods carry code for several versions of the game and choose while they run.
            return None;
        };
        let (a, b) = (w.units[g.unit].file, w.units[owner].file);
        // Such mods often know the old and the new form and choose while they run.
        if (g.moved || g.spare) && !self.needs(a, b) {
            return None;
        }
        Some(match (self.needs(a, b), g.what) {
            (true, Lack::Unfinished) => Certainty::MayMisbehave,
            (true, _) => Certainty::Probably,
            // For a mod that is not needed, the other side is often looked at before use.
            (false, Lack::Unfinished) => return None,
            (false, _) => Certainty::MayMisbehave,
        })
    }

    /// Whether a mixin is used for certain. `None` when somebody decides that in code, `Some(false)` when
    /// it is switched off in the settings of its mod.
    fn applies(&self, unit: usize, mixin: usize) -> Option<bool> {
        let u = &self.c.world.units[unit];
        let x = &u.jar.mixins[mixin];
        let config = &u.jar.configs[x.config as usize];
        if let Some((_, file, name)) = self.switch(unit, mixin) {
            // Switching off a part switches off everything below it.
            let mut part = name.as_str();
            loop {
                if self.c.off.contains(&(file.to_string(), part.to_string())) {
                    return Some(false);
                }
                let Some((up, _)) = part.rsplit_once('.') else { break };
                part = up;
            }
        }
        (config.plugin.is_none() && !config.conditional && !x.conditional && !x.pseudo).then_some(true)
    }

    fn weigh_misfit(&self, m: &Misfit) -> Option<Certainty> {
        let u = &self.c.world.units[m.unit];
        // A target that is not there is only skipped.
        if m.what == issue::NO_CLASS {
            return None;
        }
        match self.applies(m.unit, m.mixin) {
            Some(true) => {}
            // A plugin mostly asks whether the other mod is there, which it is. It could also ask for its version.
            None if m.by.is_none() && m.owner.is_some_and(|o| self.needs(u.file, self.c.world.units[o].file)) => {
                return Some(Certainty::Probably);
            }
            _ => return None,
        }
        if m.by.is_some_and(|(unit, mixin)| self.applies(unit, mixin) != Some(true)) {
            return None;
        }
        // A mixin that may fail is only left out. Finding too few places is always fatal.
        if !u.jar.configs[u.jar.mixins[m.mixin].config as usize].required && m.what != issue::NO_POINT {
            return Some(Certainty::MayMisbehave);
        }
        Some(self.when(&m.target))
    }

    fn weigh_clash(&self, k: &Clash) -> Option<Certainty> {
        match (self.applies(k.loser.0, k.loser.1), self.applies(k.winner.0, k.winner.1)) {
            (Some(true), Some(true)) if k.fatal => Some(self.when(&k.class)),
            (Some(true), Some(true)) => Some(Certainty::MayMisbehave),
            // Mods that decide in code often step aside for each other.
            _ => None,
        }
    }

    /// Whether the game loads a class of its own while it starts, or only later.
    fn when(&self, class: &str) -> Certainty {
        if class.starts_with("net/minecraft/") && EARLY.contains(&mixins::label(&class.replace('/', ".")).as_str()) {
            Certainty::WillCrash
        } else {
            Certainty::Probably
        }
    }

    fn switch(&self, unit: usize, mixin: usize) -> Option<(usize, &'static str, String)> {
        let u = &self.c.world.units[unit];
        let class = u.jar.name_of(&u.jar.classes[u.jar.mixins[mixin].class as usize]);
        let (file, name) = u.mods.iter().find_map(|m| known::switch(&m.id, class))?;
        Some((u.file, file, name))
    }

    // ------------------------------------------------------------ words

    fn other_game(&self, name: &str, c: Certainty) -> Text {
        match c {
            Certainty::WillCrash => text!(
                "compat.game.crash",
                "The game will close while it starts: {name} was made for another version of Minecraft or of the loader.",
                name = name
            ),
            Certainty::Probably => text!(
                "compat.game.probably",
                "The game will probably close while you play: parts of {name} were made for another version of Minecraft or of the loader.",
                name = name
            ),
            _ => text!(
                "compat.game.maybe",
                "Something in {name} may not work: parts of it were made for another version of Minecraft or of the loader.",
                name = name
            ),
        }
    }

    fn together(&self, kind: FindingKind, c: Certainty, a: &str, b: &FindingMod) -> Text {
        let (name, version) = (b.name.as_str(), b.version.as_str());
        match (kind, c) {
            (FindingKind::Clash, Certainty::WillCrash) => text!(
                "compat.clash.crash",
                "The game will close while it starts: {a} and {b} change the same part of it, and only one of them can.",
                a = a,
                b = name
            ),
            (FindingKind::Clash, Certainty::Probably) => text!(
                "compat.clash.probably",
                "The game will probably close while you play: {a} and {b} change the same part of it, and only one of them can.",
                a = a,
                b = name
            ),
            (FindingKind::Clash, _) => text!(
                "compat.clash.maybe",
                "{a} and {b} change the same part of the game. Only one of them gets its way, so something may be missing.",
                a = a,
                b = name
            ),
            (_, Certainty::WillCrash) => text!(
                "compat.link.crash",
                "The game will close while it starts: {a} uses parts of {b} that version {version} does not have.",
                a = a,
                b = name,
                version = version
            ),
            (_, Certainty::Probably) => text!(
                "compat.link.probably",
                "The game will probably close while you play: {a} uses parts of {b} that version {version} does not have.",
                a = a,
                b = name,
                version = version
            ),
            _ => text!(
                "compat.link.maybe",
                "Something between {a} and {b} may not work: {a} expects another version of {b}.",
                a = a,
                b = name
            ),
        }
    }

    fn gap(&self, g: &Gap) -> Text {
        let place = if g.at.is_empty() { dots(&g.from) } else { format!("{}.{}", dots(&g.from), g.at) };
        let class = dots(&g.class);
        // Java looks for a method with exactly these types. Another one of that name does not help.
        let changed = matches!(g.what, Lack::Method | Lack::Field) && self.c.world.has_name(&g.class, &g.name);
        match g.what {
            _ if changed => text!(
                "compat.why.changed",
                "{place} uses {name} of {class}, which has changed its form.",
                place = place,
                name = format!("{}{}", g.name, if g.what == Lack::Method { short_desc(&g.desc) } else { String::new() }),
                class = class
            ),
            Lack::Class => {
                text!("compat.why.class", "{place} uses {class}, which does not exist here.", place = place, class = class)
            }
            Lack::Method => text!(
                "compat.why.method",
                "{place} calls {name} of {class}, which does not exist here.",
                place = place,
                name = format!("{}{}", g.name, short_desc(&g.desc)),
                class = class
            ),
            Lack::Field => text!(
                "compat.why.field",
                "{place} reads {name} of {class}, which does not exist here.",
                place = place,
                name = g.name.clone(),
                class = class
            ),
            Lack::Changed => text!(
                "compat.why.changed",
                "{place} uses {name} of {class}, which has changed its form.",
                place = place,
                name = g.name.clone(),
                class = class
            ),
            Lack::Unfinished => text!(
                "compat.why.unfinished",
                "{place} lacks {name}, which {class} asks for in this version.",
                place = place,
                name = self.c.world.spell(&g.class, &g.name).unwrap_or_else(|| "?".into()),
                class = class
            ),
        }
    }

    fn mixin(&self, unit: usize, mixin: usize) -> String {
        let u = &self.c.world.units[unit];
        let name = u.jar.name_of(&u.jar.classes[u.jar.mixins[mixin].class as usize]);
        dots(name).rsplit('.').next().unwrap_or(name).to_string()
    }

    fn misfit(&self, m: &Misfit) -> Text {
        let target = mixins::label(&dots(&m.target));
        let mixin = self.mixin(m.unit, m.mixin);
        match (m.by, m.what) {
            (Some(by), _) => text!(
                "compat.why.taken",
                "{mixin} looks for {name} in {target}, but {other} has replaced that code.",
                mixin = mixin,
                name = m.name.clone(),
                target = target,
                other = self.who(self.c.world.units[by.0].file).name
            ),
            (_, issue::NO_POINT) => text!(
                "compat.why.point",
                "{mixin} looks for {name} in {target}, and that place does not exist here.",
                mixin = mixin,
                name = m.name.clone(),
                target = target
            ),
            _ => text!(
                "compat.why.mixin",
                "{mixin} changes {name} in {target}, which does not exist here.",
                mixin = mixin,
                name = m.name.clone(),
                target = target
            ),
        }
    }

    fn clash(&self, k: &Clash) -> Text {
        let (target, method) = (mixins::label(&dots(&k.class)), k.method.clone());
        let (a, b) = (self.mixin(k.loser.0, k.loser.1), self.mixin(k.winner.0, k.winner.1));
        if k.whole {
            text!(
                "compat.why.whole",
                "{a} and {b} both replace all of {method} in {target}.",
                a = a,
                b = b,
                method = method,
                target = target
            )
        } else {
            text!(
                "compat.why.call",
                "{a} and {b} both replace the same step of {method} in {target}.",
                a = a,
                b = b,
                method = method,
                target = target
            )
        }
    }

    // ------------------------------------------------------------ how files are packed

    fn packages(&self) -> Vec<Finding> {
        let w = &self.c.world;
        let mut out = vec![];
        for (a, b, package) in &self.c.packages {
            let (x, y) = (w.units[*a].file, w.units[*b].file);
            if x == y {
                continue;
            }
            let m = text!(
                "compat.package",
                "The game will not start: {a} and {b} contain the same parts, and the loader does not allow that.",
                a = self.who(x).name,
                b = self.who(y).name
            );
            let mut f = self.make(FindingKind::Package, Certainty::WillCrash, m, &[x, y]);
            f.evidence.push(text!("compat.why.package", "Both files contain the package {package}.", package = package.clone()));
            out.push(f);
        }
        for (library, units) in &self.c.bundles {
            let files: BTreeSet<usize> = units.iter().copied().collect();
            let files: Vec<usize> = files.into_iter().collect();
            let names: Vec<String> = files.iter().map(|f| self.who(*f).name).collect();
            let library = library.rsplit(':').next().unwrap_or(library);
            let m = text!(
                "compat.bundle",
                "The game will not start: {names} need versions of {library} that exclude each other.",
                names = names.join(", "),
                library = library
            );
            let mut f = self.make(FindingKind::Package, Certainty::WillCrash, m, &files);
            f.id = id_of(FindingKind::Package, &f.mods, library);
            f.evidence.push(text!(
                "compat.why.bundle",
                "Each of them brings {library} and says which versions it accepts.",
                library = library
            ));
            out.push(f);
        }
        for (a, b, class, count) in &self.c.copies {
            let (x, y) = (w.units[*a].file, w.units[*b].file);
            let m = text!(
                "compat.copies",
                "{a} and {b} bring different versions of the same library. The game uses only one of them.",
                a = self.who(x).name,
                b = self.who(y).name
            );
            let mut f = self.make(FindingKind::Copies, Certainty::Information, m, &[x, y]);
            f.evidence.push(text!(
                "compat.why.copies",
                "{count} classes are in both files and differ, for example {class}.",
                count = *count,
                class = dots(class)
            ));
            out.push(f);
        }
        out
    }

    // ------------------------------------------------------------ what happened before

    fn seen(&self, past: &Experience) -> Vec<Finding> {
        let on: HashSet<&str> = self.c.files.iter().map(|f| f.entry.sha1.as_str()).collect();
        past.troubles(&on)
            .filter_map(|t| {
                let files: Vec<usize> = t.files.iter().filter_map(|h| self.c.files.iter().position(|f| f.entry.sha1 == *h)).collect();
                let names: Vec<String> = files.iter().map(|f| self.who(*f).name).collect();
                let certainty = if t.tested { Certainty::Probably } else { Certainty::MayMisbehave };
                let m = match names.as_slice() {
                    [] => return None,
                    [one] => text!("compat.seen.one", "The game has crashed on this computer because of {name}.", name = one.clone()),
                    many => text!(
                        "compat.seen.many",
                        "The game has crashed on this computer because of {names} together.",
                        names = many.join(", ")
                    ),
                };
                let mut f = self.make(FindingKind::Experience, certainty, m, &files);
                f.evidence.push(if t.tested {
                    text!("compat.why.tested", "The search for the cause of a crash ended at these files.")
                } else {
                    text!("compat.why.crashed", "A crash report named these files.")
                });
                Some(f)
            })
            .collect()
    }

    /// The game itself knows better than any calculation.
    fn soften(&self, f: &mut Finding, past: &Experience) {
        if matches!(f.kind, FindingKind::Experience) || f.certainty == Certainty::Information {
            return;
        }
        let files: Vec<String> = f.mods.iter().map(|m| m.sha1.clone()).collect();
        // Without the file that is missing the game would have started without it as well.
        let times = past.together(&files);
        if times == 0 {
            return;
        }
        let alone = files.len() < 2 && f.kind == FindingKind::Declared;
        if alone && past.exact_paths(self.c) == 0 {
            return;
        }
        f.certainty = match f.certainty {
            Certainty::WillCrash | Certainty::Probably => Certainty::MayMisbehave,
            _ => Certainty::Information,
        };
        f.evidence.push(text!(
            "compat.why.started",
            "But the game has already started {count} times with these files on this computer.",
            count = times
        ));
    }
}

impl Experience {
    fn exact_paths(&self, c: &Compared) -> u32 {
        let on: Vec<String> = c.files.iter().map(|f| f.entry.sha1.clone()).collect();
        self.good.iter().filter(|g| g.files.len() == on.len() && on.iter().all(|f| g.files.contains(f))).map(|g| g.times).sum()
    }
}

/// Classes the game loads before its menu shows, by the names of [`mixins::label`].
const EARLY: &[&str] = &[
    "Minecraft",
    "Options",
    "Window",
    "Screen",
    "TitleScreen",
    "Gui",
    "GuiGraphics",
    "Font",
    "GameRenderer",
    "LevelRenderer",
    "RenderTarget",
    "MouseHandler",
    "KeyboardHandler",
    "Camera",
    "ParticleEngine",
    "EntityRenderDispatcher",
    "ItemRenderer",
    "BlockRenderDispatcher",
    "TextureManager",
    "TextureAtlas",
    "ModelManager",
    "SoundManager",
    "Item",
    "Items",
    "ItemStack",
    "Block",
    "Blocks",
    "BlockBehaviour",
    "Entity",
    "EntityType",
    "LivingEntity",
    "Player",
    "Level",
];

fn dots(class: &str) -> String {
    class.replace('/', ".")
}

/// `(Lnet/minecraft/class_1;I)V` is hard on the eyes; `(class_1, int)` is enough to find it.
fn short_desc(desc: &str) -> String {
    let mut out: Vec<String> = vec![];
    let mut rest = desc.strip_prefix('(').and_then(|d| d.split_once(')')).map_or("", |(a, _)| a);
    while let Some(c) = rest.chars().next() {
        let arrays = rest.chars().take_while(|c| *c == '[').count();
        rest = &rest[arrays..];
        let (name, len) = match rest.chars().next() {
            Some('L') => {
                let end = rest.find(';').unwrap_or(rest.len() - 1);
                (rest[1..end].rsplit(['/', '$']).next().unwrap_or_default().to_string(), end + 1)
            }
            Some(p) => {
                let name = match p {
                    'Z' => "boolean",
                    'B' => "byte",
                    'C' => "char",
                    'S' => "short",
                    'I' => "int",
                    'J' => "long",
                    'F' => "float",
                    _ => "double",
                };
                (name.to_string(), c.len_utf8().min(rest.len()))
            }
            None => break,
        };
        out.push(format!("{name}{}", "[]".repeat(arrays)));
        rest = &rest[len..];
    }
    format!("({})", out.join(", "))
}

fn of_entry(e: &pumice_base::content::ContentEntry) -> FindingMod {
    FindingMod {
        id: e.mod_ids.first().cloned().unwrap_or_default(),
        name: e.name.clone(),
        version: e.version.clone(),
        path: e.path.clone(),
        sha1: e.sha1.clone(),
    }
}

/// The same files make the same id, in whatever order. Everything found in code is one kind here,
/// because its words change with the evidence.
fn id_of(kind: FindingKind, mods: &[FindingMod], tail: &str) -> String {
    let mut files: Vec<&str> = mods.iter().map(|m| m.sha1.as_str()).collect();
    files.sort_unstable();
    let kind = match kind {
        FindingKind::Link | FindingKind::Clash | FindingKind::Game => "code".to_string(),
        k => format!("{k:?}"),
    };
    let mut h = Sha1::new();
    h.update(format!("{kind}|{}|{tail}", files.join(",")));
    hex::encode(h.finalize())[..20].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_descriptors() {
        assert_eq!(short_desc("(Lnet/minecraft/class_1;I[[JLa/B$C;)V"), "(class_1, int, long[][], C)");
        assert_eq!(short_desc("()V"), "()");
        assert_eq!(short_desc(""), "()");
    }

    #[test]
    fn ids_do_not_depend_on_the_order() {
        let m = |s: &str| FindingMod { id: s.into(), name: s.into(), version: "1".into(), path: s.into(), sha1: s.into() };
        let id = |k, l: &[&str]| id_of(k, &l.iter().map(|s| m(s)).collect::<Vec<_>>(), "");
        assert_eq!(id(FindingKind::Link, &["a", "b"]), id(FindingKind::Clash, &["b", "a"]));
        assert_ne!(id(FindingKind::Link, &["a", "b"]), id(FindingKind::Link, &["a", "c"]));
        assert_ne!(id(FindingKind::Known, &["a", "b"]), id(FindingKind::Link, &["a", "b"]));
    }
}
