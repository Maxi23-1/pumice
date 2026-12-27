//! Deciding, for every path, which pack provides it.

use crate::formats::Format;
use crate::merge::{self, Input};
use crate::pack::Pack;
use crate::paths::{self, Category, Hit, MergeKind, Patterns};
use crate::project::Project;
use crate::{lenient, par};
use pumice_base::prelude::*;
use std::collections::{BTreeSet, HashMap, HashSet};

/// One pack that has the file.
#[derive(Debug, Clone, Copy)]
pub struct Candidate {
    /// Index in the list of sources, 0 for the top one.
    pub source: usize,
    pub entry: usize,
    /// A higher pack hides it with its `filter` block.
    pub hidden: bool,
    /// Same content as the first visible candidate.
    pub same: bool,
}

/// Why a file is not part of the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[schemars(rename = "RespackLeftOut")]
pub enum LeftOut {
    /// The user excluded it.
    Excluded,
    /// It belongs to a texture that comes from another pack.
    Companion,
    /// The `filter` block of a higher pack hides it.
    Filtered,
    /// System or editor leftover.
    Junk,
    /// Identical to the file of the game.
    VanillaCopy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    One(usize),
    /// Combined from these sources, highest priority first.
    Merged(Vec<usize>),
    Out(LeftOut),
}

#[derive(Debug, Clone)]
pub struct Asset {
    pub path: Box<str>,
    pub category: Category,
    pub kind: MergeKind,
    /// Highest priority first.
    pub candidates: Vec<Candidate>,
    pub outcome: Outcome,
    /// Rule of the project that decided, if any.
    pub rule: Option<usize>,
    /// The choice was changed so that it matches the texture it belongs to.
    pub follows: bool,
}

impl Asset {
    pub fn candidate(&self, source: usize) -> Option<&Candidate> {
        self.candidates.iter().find(|c| c.source == source)
    }

    pub fn visible(&self) -> impl Iterator<Item = &Candidate> {
        self.candidates.iter().filter(|c| !c.hidden)
    }

    /// Several packs disagree about the content.
    pub fn differs(&self) -> bool {
        self.visible().any(|c| !c.same)
    }

    pub fn is_out(&self) -> bool {
        matches!(self.outcome, Outcome::Out(_))
    }

    /// Sources that end up in the result.
    pub fn used(&self) -> &[usize] {
        match &self.outcome {
            Outcome::One(s) => std::slice::from_ref(s),
            Outcome::Merged(v) => v,
            Outcome::Out(_) => &[],
        }
    }
}

/// A file placed somewhere else than in its own pack, to keep a set of tiles together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub from: Box<str>,
    pub to: String,
    pub source: usize,
    pub entry: usize,
}

/// Set of connected textures or custom items whose tiles come from another pack.
#[derive(Debug, Clone)]
pub struct SplitSet {
    pub path: Box<str>,
    pub source: usize,
    /// It was moved to its own folder, so it works again.
    pub fixed: bool,
}

#[derive(Debug, Default)]
pub struct Resolved {
    /// Sorted by path.
    pub assets: Vec<Asset>,
    pub moved: Vec<Moved>,
    pub split_sets: Vec<SplitSet>,
    /// Source, path and reason of files that could not be read for merging.
    pub broken: Vec<(usize, String, String)>,
}

impl Resolved {
    pub fn find(&self, path: &str) -> Option<&Asset> {
        self.assets.binary_search_by(|a| (*a.path).cmp(path)).ok().map(|i| &self.assets[i])
    }

    fn index(&self, path: &str) -> Option<usize> {
        self.assets.binary_search_by(|a| (*a.path).cmp(path)).ok()
    }
}

/// Everything needed to resolve a project for one or more formats.
pub struct Resolver<'a> {
    pub project: &'a Project,
    /// `None` when the file is missing or is not a resource pack.
    pub packs: &'a [Option<Arc<Pack>>],
    /// The client jar of the target version.
    pub vanilla: Option<&'a Pack>,
    rules: Patterns,
    excluded: Patterns,
}

impl<'a> Resolver<'a> {
    pub fn new(project: &'a Project, packs: &'a [Option<Arc<Pack>>], vanilla: Option<&'a Pack>) -> Result<Self> {
        Ok(Self {
            project,
            packs,
            vanilla,
            rules: Patterns::new(project.overrides.iter().map(|o| o.pattern.as_str()))?,
            excluded: Patterns::new(project.excluded.iter().map(String::as_str))?,
        })
    }

    fn pack(&self, source: usize) -> Result<&Pack> {
        self.packs.get(source).and_then(|p| p.as_deref()).ok_or_else(|| Error::not_found("One of the packs is missing"))
    }

    pub fn read(&self, source: usize, entry: usize) -> Result<Vec<u8>> {
        self.pack(source)?.read(entry)
    }

    /// Resolve every path. `overlays` is the format used to choose overlay directories; `None`
    /// looks at the base files only.
    pub fn resolve(&self, overlays: Option<Format>) -> Result<Resolved> {
        let major = overlays.unwrap_or(self.project.target.format).major;
        let mut out = Resolved { assets: self.gather(overlays, major), ..Default::default() };
        self.compare(&mut out.assets)?;
        self.decide(&mut out);
        self.follow_companions(&mut out);
        self.keep_sets_together(&mut out);
        if self.project.output.drop_vanilla_copies {
            self.drop_vanilla_copies(&mut out)?;
        }
        Ok(out)
    }

    /// List every path with the packs that have it.
    fn gather(&self, overlays: Option<Format>, major: u32) -> Vec<Asset> {
        let mut all: Vec<(&str, usize, usize)> = Vec::new();
        for (source, pack) in self.packs.iter().enumerate() {
            let Some(pack) = pack else { continue };
            all.extend(pack.view(overlays).into_iter().map(|(path, entry)| (path, source, entry)));
        }
        all.sort_unstable();
        let filters: Vec<(usize, &Pack)> = self
            .packs
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((i, p.as_deref()?)))
            .filter(|(_, p)| !p.meta.filters.is_empty())
            .collect();
        let settings = &self.project.output;
        all.chunk_by(|a, b| a.0 == b.0)
            .map(|group| {
                let path = group[0].0;
                let below = filters.iter().find(|(_, p)| p.meta.filters.iter().any(|f| f.hides(path))).map(|(i, _)| *i);
                let candidates = group
                    .iter()
                    .map(|&(_, source, entry)| Candidate {
                        source,
                        entry,
                        hidden: below.is_some_and(|b| source > b),
                        same: true,
                    })
                    .collect();
                let kind = match paths::merge_kind(path, major) {
                    MergeKind::ItemDefinition | MergeKind::ItemOverrides if !settings.combine_items => {
                        MergeKind::Override
                    }
                    MergeKind::Splashes if !settings.combine_splashes => MergeKind::Override,
                    kind => kind,
                };
                Asset {
                    path: path.into(),
                    category: paths::category(path),
                    kind,
                    candidates,
                    outcome: Outcome::Out(LeftOut::Filtered),
                    rule: None,
                    follows: false,
                }
            })
            .collect()
    }

    /// Find out which candidates are equal. Size and checksum settle it without reading, except
    /// for folders and for archives that hide their checksums.
    fn compare(&self, assets: &mut [Asset]) -> Result<()> {
        let entry = |c: &Candidate| self.packs[c.source].as_deref().map(|p| p.entry(c.entry));
        let unknown: Vec<(usize, usize)> = assets
            .iter()
            .filter(|a| a.candidates.len() > 1)
            .flat_map(|a| {
                let sizes: Vec<_> = a.candidates.iter().map(|c| entry(c).map(|e| e.size)).collect();
                a.candidates
                    .iter()
                    .enumerate()
                    .filter(move |(i, _)| sizes.iter().enumerate().any(|(j, s)| j != *i && *s == sizes[*i]))
                    .map(|(_, c)| c)
            })
            .filter(|c| entry(c).is_some_and(|e| e.crc.is_none()))
            .map(|c| (c.source, c.entry))
            .collect();
        let sums = par::map(&unknown, par::readers(), 16, |&(s, e)| self.pack(s)?.checksum(e));
        let mut known: HashMap<(usize, usize), u32> = HashMap::with_capacity(unknown.len());
        for (key, sum) in unknown.into_iter().zip(sums) {
            // A file that cannot be read counts as different; the build reports it.
            if let Ok(sum) = sum {
                known.insert(key, sum);
            }
        }
        let content = |c: &Candidate| {
            let e = entry(c)?;
            Some((e.size, e.crc.or_else(|| known.get(&(c.source, c.entry)).copied())?))
        };
        for a in assets.iter_mut().filter(|a| a.candidates.len() > 1) {
            let Some(first) = a.visible().next().map(|c| (c.source, content(c))) else { continue };
            for c in &mut a.candidates {
                c.same = c.source == first.0 || (first.1.is_some() && content(c) == first.1);
            }
        }
        Ok(())
    }

    /// Apply exclusions, rules, priorities and merging.
    fn decide(&self, out: &mut Resolved) {
        for a in &mut out.assets {
            if self.excluded.find(&a.path).is_some() {
                a.outcome = Outcome::Out(LeftOut::Excluded);
                continue;
            }
            if self.project.output.strip_junk && paths::is_junk(&a.path) {
                a.outcome = Outcome::Out(LeftOut::Junk);
                continue;
            }
            let mut order: Vec<usize> = a.visible().map(|c| c.source).collect();
            let hit = self.rules.find(&a.path);
            if let Some(hit) = hit
                && let Some(chosen) = self.project.source_index(&self.project.overrides[hit.index()].source)
                && a.candidate(chosen).is_some()
            {
                a.rule = Some(hit.index());
                if matches!(hit, Hit::Exact(_)) || a.kind == MergeKind::Override {
                    a.outcome = Outcome::One(chosen);
                    continue;
                }
                // A rule for a whole folder puts the pack first, but shared files still merge.
                order.retain(|s| *s != chosen);
                order.insert(0, chosen);
            }
            a.outcome = match order.as_slice() {
                [] => Outcome::Out(LeftOut::Filtered),
                [_, _, ..] if a.kind != MergeKind::Override && a.differs() => Outcome::Merged(order),
                [first, ..] => Outcome::One(*first),
            };
        }
        self.try_merges(out);
    }

    /// Some merges depend on the content: find out which packs really contribute.
    fn try_merges(&self, out: &mut Resolved) {
        let uncertain: Vec<usize> = (0..out.assets.len())
            .filter(|&i| {
                let a = &out.assets[i];
                matches!(a.outcome, Outcome::Merged(_))
                    && matches!(a.kind, MergeKind::Blockstates | MergeKind::ItemDefinition | MergeKind::ItemOverrides)
            })
            .collect();
        let results = par::map(&uncertain, par::readers(), 8, |&i| self.merge(&out.assets[i]));
        for (i, r) in uncertain.into_iter().zip(results) {
            let a = &mut out.assets[i];
            match r {
                Ok(m) => {
                    out.broken.extend(m.broken.into_iter().map(|(s, why)| (s, a.path.to_string(), why)));
                    a.outcome = match m.used.as_slice() {
                        [one] => Outcome::One(*one),
                        _ => Outcome::Merged(m.used),
                    };
                }
                Err(e) => {
                    let first = a.used()[0];
                    out.broken.push((first, a.path.to_string(), e.message));
                    a.outcome = Outcome::One(first);
                }
            }
        }
    }

    /// Produce the combined content of a merged asset.
    pub fn merge(&self, a: &Asset) -> Result<merge::Merged> {
        let mut broken = Vec::new();
        let mut inputs = Vec::new();
        for &source in a.used() {
            let Some(c) = a.candidate(source) else { continue };
            match self.read(source, c.entry) {
                Ok(bytes) if bytes.len() as u64 <= lenient::MAX_JSON => inputs.push(Input { source, bytes }),
                Ok(_) => broken.push((source, "the file is too large".into())),
                Err(e) => broken.push((source, e.message)),
            }
        }
        let vanilla = match (a.kind, self.vanilla) {
            (MergeKind::ItemDefinition, Some(v)) => v.find(&a.path).and_then(|i| v.read(i).ok()),
            _ => None,
        };
        let mut m = merge::merge(a.kind, &a.path, inputs, vanilla.as_deref())?;
        m.broken.append(&mut broken);
        Ok(m)
    }

    /// Animation settings and normal, specular and emissive maps come from the same pack as their
    /// texture. A pack above that adds only the companion still counts, as in the game.
    fn follow_companions(&self, out: &mut Resolved) {
        let mut list: Vec<(usize, usize, bool)> = (0..out.assets.len())
            .filter_map(|i| {
                let (base, by_game) = paths::companion_of(&out.assets[i].path)?;
                Some((i, out.index(&base)?, by_game))
            })
            .filter(|(_, _, by_game)| *by_game || self.project.output.keep_companions)
            .collect();
        // A normal map can have companions of its own. The owner always has the shorter name.
        list.sort_by_key(|(i, _, _)| (out.assets[*i].path.len(), *i));
        for (i, base, _) in list {
            let (a, b) = (&out.assets[i], &out.assets[base]);
            // A rule written for the companion itself is a decision of the user.
            if matches!(a.outcome, Outcome::Out(LeftOut::Excluded | LeftOut::Junk))
                || (a.rule.is_some() && a.rule != b.rule)
            {
                continue;
            }
            let next = match b.outcome {
                Outcome::One(owner) => a
                    .visible()
                    .find(|c| c.source == owner || (c.source < owner && b.candidate(c.source).is_none()))
                    .or_else(|| a.candidate(owner))
                    .map_or(Outcome::Out(LeftOut::Companion), |c| Outcome::One(c.source)),
                Outcome::Out(LeftOut::Excluded | LeftOut::Companion) => Outcome::Out(LeftOut::Companion),
                _ => continue,
            };
            let a = &mut out.assets[i];
            if a.outcome != next {
                a.outcome = next;
                a.follows = true;
            }
        }
    }

    /// Connected textures and custom items name their tiles relative to the `.properties` file.
    /// When two packs use the same folder, the tiles of one would end up under the other's rules,
    /// so the set that lost its tiles moves to a folder of its own.
    fn keep_sets_together(&self, out: &mut Resolved) {
        let contested: HashSet<&str> = out
            .assets
            .iter()
            .filter(|a| a.category == Category::Optifine && a.differs())
            .filter_map(|a| a.path.rsplit_once('/'))
            .map(|(d, _)| d)
            .collect();
        if contested.is_empty() {
            return;
        }
        let sets: Vec<(&Asset, usize)> = out
            .assets
            .iter()
            .filter(|a| a.path.ends_with(".properties") && (a.path.contains("/ctm/") || a.path.contains("/cit/")))
            .filter(|a| a.path.rsplit_once('/').is_some_and(|(d, _)| contested.contains(d)))
            .filter_map(|a| if let Outcome::One(s) = a.outcome { Some((a, s)) } else { None })
            .collect();
        let results = par::map(&sets, par::readers(), 8, |(a, source)| self.check_set(out, a, *source));
        let mut leaving = Vec::new();
        let (mut moved, mut split) = (Vec::new(), Vec::new());
        for ((a, source), files) in sets.iter().zip(results) {
            let Some(files) = files else { continue };
            let fixed = !files.is_empty() && self.project.output.keep_companions;
            if fixed {
                leaving.push(a.path.clone());
                moved.extend(files);
            }
            split.push(SplitSet { path: a.path.clone(), source: *source, fixed });
        }
        moved.sort_by(|a, b| a.to.cmp(&b.to));
        moved.dedup_by(|a, b| a.to == b.to);
        for path in leaving {
            if let Some(i) = out.index(&path) {
                out.assets[i].outcome = Outcome::Out(LeftOut::Companion);
                out.assets[i].follows = true;
            }
        }
        (out.moved, out.split_sets) = (moved, split);
    }

    /// `None` when the set is complete. Otherwise the files to move, or nothing when moving would
    /// not help.
    fn check_set(&self, out: &Resolved, a: &Asset, source: usize) -> Option<Vec<Moved>> {
        let (dir, name) = a.path.rsplit_once('/')?;
        let text = self.read(source, a.candidate(source)?.entry).ok()?;
        let (tiles, movable) =
            set_files(&lenient::decode(&text), name.trim_end_matches(".properties"), a.path.contains("/cit/"));
        let own = |path: &str| -> Option<(&Asset, usize)> {
            let asset = out.find(path)?;
            Some((asset, asset.candidate(source)?.entry))
        };
        let mut files =
            vec![Moved { from: a.path.clone(), to: String::new(), source, entry: a.candidate(source)?.entry }];
        let mut stolen = false;
        for tile in tiles {
            let Some((asset, entry)) = own(&format!("{dir}/{tile}")) else { continue };
            let same =
                |s: usize| asset.candidate(s).zip(asset.candidate(source)).is_some_and(|(x, y)| x.same && y.same);
            stolen |= asset.used().first().is_some_and(|s| *s != source && !same(*s));
            files.push(Moved { from: asset.path.clone(), to: String::new(), source, entry });
            let stem = asset.path.trim_end_matches(".png");
            for extra in [
                format!("{stem}_n.png"),
                format!("{stem}_s.png"),
                format!("{stem}_e.png"),
                format!("{stem}.png.mcmeta"),
            ] {
                if let Some((asset, entry)) = own(&extra) {
                    files.push(Moved { from: asset.path.clone(), to: String::new(), source, entry });
                }
            }
        }
        if !stolen {
            return None;
        }
        if !movable || a.rule.is_some() {
            return Some(vec![]);
        }
        let folder = format!("{dir}/pumice_{}", self.project.sources[source].id.replace(['.', '-'], "_"));
        for f in &mut files {
            f.to = format!("{folder}/{}", &f.from[dir.len() + 1..]);
        }
        Some(files)
    }

    fn drop_vanilla_copies(&self, out: &mut Resolved) -> Result<()> {
        let Some(vanilla) = self.vanilla else { return Ok(()) };
        let is_copy = |a: &Asset| -> bool {
            let Outcome::One(s) = a.outcome else { return false };
            let (Some(v), Some(c)) = (vanilla.find(&a.path), a.candidate(s)) else { return false };
            let (Some(pack), v) = (self.packs[s].as_deref(), vanilla.entry(v)) else { return false };
            pack.entry(c.entry).size == v.size && v.crc.is_some() && pack.checksum(c.entry).ok() == v.crc
        };
        let copies = par::map(&out.assets, par::readers(), 64, is_copy);
        let copies: BTreeSet<usize> = copies.into_iter().enumerate().filter(|(_, c)| *c).map(|(i, _)| i).collect();
        for &i in &copies {
            // The game only looks for the settings of a texture in its own pack or above, so they
            // may only go when the texture goes too.
            let owner = out.assets[i].path.strip_suffix(".mcmeta").and_then(|b| out.index(b));
            if owner.is_none_or(|o| copies.contains(&o) || out.assets[o].is_out()) {
                out.assets[i].outcome = Outcome::Out(LeftOut::VanillaCopy);
            }
        }
        Ok(())
    }
}

/// Files a `.properties` file uses from its own folder, and whether moving them together works.
fn set_files(text: &str, name: &str, is_cit: bool) -> (Vec<String>, bool) {
    let mut out = Vec::new();
    let mut movable = true;
    let mut named_texture = false;
    let mut add = |value: &str, ext: &str, movable: &mut bool| {
        let v = value.trim().trim_start_matches("./");
        // Anything with a root of its own does not depend on the folder.
        if v.is_empty()
            || v.starts_with(['~', '/', '<'])
            || v.contains(':')
            || v.starts_with("assets/")
            || v.starts_with("textures/")
            || v.starts_with("optifine/")
            || v.starts_with("mcpatcher/")
        {
            return;
        }
        if v.contains("..") {
            *movable = false;
            return;
        }
        out.push(if v.ends_with(ext) { v.to_string() } else { format!("{v}{ext}") });
    };
    for line in text.lines().map(str::trim).filter(|l| !l.starts_with(['#', '!'])) {
        let Some((key, value)) = line.split_once(['=', ':']) else { continue };
        let key = key.trim();
        if !is_cit && key == "tiles" {
            for part in value.split([' ', ',', '\t']).filter(|p| !p.is_empty()) {
                let range =
                    part.split_once('-').and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?)));
                match range {
                    Some((a, b)) if a <= b && b - a < 4096 => {
                        (a..=b).for_each(|n| add(&n.to_string(), ".png", &mut movable))
                    }
                    _ => add(part, ".png", &mut movable),
                }
            }
        } else if is_cit && (key == "texture" || key.starts_with("texture.")) {
            named_texture = true;
            add(value, ".png", &mut movable);
        } else if is_cit && (key == "model" || key.starts_with("model.")) {
            // The model names more files, relative to a folder that would change.
            named_texture = true;
            movable = false;
        }
    }
    if is_cit && !named_texture {
        out.push(format!("{name}.png"));
    }
    (out, movable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_of_a_set() {
        let (t, ok) = set_files(
            "# tiles=9\nmatchTiles=glass\ntiles = 0-2 frame.png, <skip> ~/x textures/y sub/z\n",
            "glass",
            false,
        );
        assert_eq!(t, ["0.png", "1.png", "2.png", "frame.png", "sub/z.png"]);
        assert!(ok);
        assert_eq!(set_files("items=stick", "wand", true).0, ["wand.png"]);
        assert_eq!(set_files("texture.bow_pulling_0=./a\nitems=bow", "wand", true).0, ["a.png"]);
        assert!(!set_files("model=x", "wand", true).1);
        assert!(
            set_files("tiles=0-99999999", "x", false).0.is_empty()
                || set_files("tiles=0-99999999", "x", false).0.len() == 1
        );
    }
}
