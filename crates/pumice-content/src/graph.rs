//! Who needs whom: the dependency graph of an instance and what is wrong with it.

use crate::compat::{Certainty, known};
use crate::icons;
use crate::modfile::{ModDep, ModFile, ModMeta, Relation};
use crate::ranges::{Dialect, cmp_any, normal_mc, satisfies};
use crate::scan;
use crate::state::State;
use pumice_base::content::{ContentEntry, ContentKind, Side};
use pumice_base::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraphParams {
    pub instance: String,
    /// Include the libraries bundled inside other mods.
    #[serde(default = "yes")]
    pub nested: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Mod,
    /// Bundled inside another mod.
    Nested,
    /// The game, the loader and Java.
    Builtin,
    /// Needed or suggested, but not here.
    Missing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: NodeKind,
    /// File that brings it.
    pub path: Option<String>,
    /// Id of the mod it is bundled in.
    pub parent: Option<String>,
    pub side: Side,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Depends,
    Recommends,
    Breaks,
    Conflicts,
    /// `from` contains `to`.
    Provides,
    /// A hard dependency that is not installed.
    Missing,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
    /// Accepted versions, as the author wrote them.
    pub ranges: Vec<String>,
    /// False when the installed version does not match (or, for breaks, when it does).
    pub ok: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    Missing,
    /// Installed, but switched off.
    Disabled,
    OutOfRange,
    Duplicate,
    WrongLoader,
    WrongMinecraft,
    /// One of them declares it does not work with the other.
    Breaks,
    /// A pair we know does not work.
    KnownIncompatible,
    Damaged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// The game will not start, or will crash.
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GraphProblem {
    pub kind: ProblemKind,
    pub severity: Severity,
    pub message: Text,
    /// Ids involved; the first one is where the problem shows.
    pub mods: Vec<String>,
    /// Files involved.
    pub paths: Vec<String>,
    /// Versions that would solve it.
    pub wanted: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    /// Errors first.
    pub problems: Vec<GraphProblem>,
}

/// An entry with the metadata of its file.
pub struct Source<'a> {
    pub entry: &'a ContentEntry,
    pub meta: Option<Arc<ModFile>>,
}

/// Attach the cached metadata to entries.
pub fn sources<'a>(ctx: &Ctx, entries: &'a [ContentEntry]) -> Result<Vec<Source<'a>>> {
    let metas = ctx.ext::<State>().metas(ctx, entries.iter().map(|e| e.sha1.as_str()))?;
    Ok(entries.iter().map(|entry| Source { entry, meta: metas.get(&entry.sha1).cloned() }).collect())
}

pub async fn graph(ctx: &Ctx, p: GraphParams) -> Result<Graph> {
    let inst = ctx.instances.find(&p.instance)?;
    let lock = scan::scan(ctx, &inst.id).await?;
    let ctx = ctx.clone();
    fsx::blocking(move || {
        let list: Vec<ContentEntry> = lock.entries.into_iter().filter(|e| e.kind == ContentKind::Mod).collect();
        let loose = loosened(&ctx.paths.game_dir(&inst.id));
        let mut g = build_for(&inst, &sources(&ctx, &list)?, None, &loose);
        if !p.nested {
            let hidden: HashSet<String> = g.nodes.iter().filter(|n| n.kind == NodeKind::Nested).map(|n| n.id.clone()).collect();
            g.nodes.retain(|n| !hidden.contains(&n.id));
            g.edges.retain(|e| !hidden.contains(&e.from) && !hidden.contains(&e.to));
        }
        Ok(g)
    })
    .await
}

/// One id as the loader resolves it.
#[derive(Clone, Copy)]
pub struct Unit<'a> {
    pub meta: &'a ModMeta,
    pub entry: &'a ContentEntry,
    /// Id of the mod it is bundled in.
    pub parent: Option<&'a str>,
    /// Path of the bundled jar inside the file.
    pub inside: Option<&'a str>,
}

/// The mods that will be there when the game runs, by id.
pub fn loaded<'a>(inst: &Instance, files: &'a [Source<'a>], java: Option<u32>, loose: &[Loose]) -> BTreeMap<&'a str, Unit<'a>> {
    let loader = inst.loader.as_ref().map(|l| l.kind.as_str());
    let mut units = choose(files, loader);
    if !matches!(loader, Some("fabric" | "quilt")) {
        return units;
    }
    // Fabric leaves a bundled mod out when something about it does not fit and nobody asks for it. Authors use
    // that for parts that need a newer Java or another mod.
    let builtin = builtins(inst, java);
    loop {
        let answers = answers(&units);
        let mut asked: HashSet<&str> = units.iter().filter(|(_, u)| u.parent.is_none()).map(|(id, _)| *id).collect();
        let mut next: Vec<&str> = asked.iter().copied().collect();
        while let Some(id) = next.pop() {
            for d in units[id].meta.dependencies.iter().filter(|d| d.relation == Relation::Depends) {
                if let Some(other) = answers.get(d.id.as_str())
                    && asked.insert(other)
                {
                    next.push(other);
                }
            }
        }
        let fails = |id: &str, d: &ModDep| {
            let here = match builtin.iter().find(|(k, _)| *k == d.id) {
                Some((_, version)) => version.as_deref().map_or(Some(true), |v| satisfies(d.dialect, v, &d.ranges)),
                None => answers.get(d.id.as_str()).map_or(Some(false), |o| satisfies(d.dialect, &units[o].meta.version, &d.ranges)),
            };
            d.side != Side::Server && d.relation == Relation::Depends && here == Some(false) && !forgotten(loose, loader, id, d)
        };
        let out: Vec<&str> = units
            .iter()
            .filter(|(id, u)| !asked.contains(*id) && u.meta.dependencies.iter().any(|d| fails(id, d)))
            .map(|(id, _)| *id)
            .collect();
        if out.is_empty() {
            return units;
        }
        for id in out {
            units.remove(id);
        }
    }
}

/// Which mod answers for an id. Own ids come before aliases.
fn answers<'a>(units: &BTreeMap<&'a str, Unit<'a>>) -> HashMap<&'a str, &'a str> {
    let mut out: HashMap<&str, &str> = HashMap::new();
    for (id, u) in units {
        for alias in &u.meta.provides {
            out.entry(alias).or_insert(id);
        }
    }
    out.extend(units.keys().map(|id| (*id, *id)));
    out
}

/// Which copy of every mod the loader takes, by id.
fn choose<'a>(files: &'a [Source<'a>], loader: Option<&str>) -> BTreeMap<&'a str, Unit<'a>> {
    let mut all: BTreeMap<&str, Vec<Unit>> = BTreeMap::new();
    for s in files.iter().filter(|s| s.entry.enabled) {
        let Some(meta) = &s.meta else { continue };
        if loader.is_some_and(|l| meta.runs_on(l) == Some(false)) {
            continue;
        }
        let mods = meta.mods_for(loader);
        for m in &mods {
            all.entry(&m.id).or_default().push(Unit { meta: m, entry: s.entry, parent: None, inside: None });
        }
        let parent = mods.first().map(|m| m.id.as_str());
        for n in &meta.nested {
            // A jar for several loaders brings a copy for each. The ones for others are not looked at.
            let wanted = crate::modfile::pick_loader(&n.mods, loader);
            for m in n.mods.iter().filter(|m| loader.is_none() || wanted == Some(m.loader.as_str())) {
                all.entry(&m.id).or_default().push(Unit { meta: m, entry: s.entry, parent, inside: Some(&n.path) });
            }
        }
    }
    let mut chosen: BTreeMap<&str, Unit> = BTreeMap::new();
    for (id, list) in &mut all {
        // The newest; a file of its own wins over an equal bundled one.
        list.sort_by(|a, b| cmp_any(&b.meta.version, &a.meta.version).then(a.parent.is_some().cmp(&b.parent.is_some())));
        chosen.insert(id, list[0]);
    }
    // Fabric looks for a combination that suits everybody, so an older copy that somebody bundles can
    // win when the newest one is refused.
    if loader.is_some_and(|l| l == "fabric" || l == "quilt") {
        for (id, list) in all.iter().filter(|(_, l)| l.len() > 1) {
            let suits = |u: &Unit| {
                chosen.values().filter(|c| c.meta.id != **id).flat_map(|c| &c.meta.dependencies).filter(|d| d.id == **id).all(|d| {
                    let inside = satisfies(d.dialect, &u.meta.version, &d.ranges);
                    !matches!((d.relation, inside), (Relation::Depends, Some(false)) | (Relation::Breaks, Some(true)))
                })
            };
            if !suits(&list[0])
                && let Some(u) = list.iter().find(|u| suits(u)).copied()
            {
                chosen.insert(id, u);
            }
        }
    }
    chosen
}

/// A demand of a mod that the loader was told to forget, in a file next to the settings of the mods. Authors
/// of modpacks use it when a mod asks for more than it needs.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Loose {
    pub loader: &'static str,
    pub id: String,
    /// `None` for all kinds.
    pub relation: Option<Relation>,
    /// `None` for everything of that kind.
    pub on: Option<String>,
}

/// Read the demands that do not count. Files that cannot be read count as absent, as they do for the loaders.
pub fn loosened(game: &Path) -> Vec<Loose> {
    let read = |name: &str| std::fs::read_to_string(game.join("config").join(name)).unwrap_or_default();
    let mut out = vec![];
    let fml: toml::Table = read("fml.toml").parse().unwrap_or_default();
    for (id, list) in fml.get("dependencyOverrides").and_then(|t| t.as_table()).into_iter().flatten() {
        // `-other` forgets a demand; `+other` only changes the order.
        for on in list.as_array().into_iter().flatten().filter_map(|v| v.as_str()?.strip_prefix('-')) {
            out.push(Loose { loader: "neoforge", id: id.clone(), relation: None, on: Some(on.trim().into()) });
        }
    }
    let fabric: serde_json::Value = serde_json::from_str(&read("fabric_loader_dependencies.json")).unwrap_or_default();
    for (id, kinds) in fabric["overrides"].as_object().into_iter().flatten() {
        for (kind, list) in kinds.as_object().into_iter().flatten() {
            let relation = match kind.trim_start_matches('-') {
                "depends" => Relation::Depends,
                "recommends" => Relation::Recommends,
                "suggests" => Relation::Suggests,
                "breaks" => Relation::Breaks,
                "conflicts" => Relation::Conflicts,
                // With a plus: one more demand, which its author does not make.
                _ => continue,
            };
            let mut one = |on| out.push(Loose { loader: "fabric", id: id.clone(), relation: Some(relation), on });
            if kind.starts_with('-') {
                list.as_object().into_iter().flatten().for_each(|(on, _)| one(Some(on.clone())));
            } else {
                one(None);
            }
        }
    }
    out
}

fn forgotten(loose: &[Loose], loader: Option<&str>, id: &str, d: &ModDep) -> bool {
    loose.iter().any(|l| {
        Some(l.loader) == loader && l.id == id && l.relation.is_none_or(|r| r == d.relation) && l.on.as_ref().is_none_or(|on| *on == d.id)
    })
}

/// `java` is the version that will run the game, when it is known.
pub fn build_for(inst: &Instance, files: &[Source], java: Option<u32>, loose: &[Loose]) -> Graph {
    let loader = inst.loader.as_ref().map(|l| l.kind.as_str());
    let mut g = Graph { nodes: vec![], edges: vec![], problems: vec![] };
    let units = loaded(inst, files, java, loose);
    let mut top: BTreeMap<&str, Vec<&ContentEntry>> = BTreeMap::new();
    let mut off: HashMap<&str, &ContentEntry> = HashMap::new();
    // Sinytra Connector runs Fabric mods on Forge and NeoForge.
    let connector = units.contains_key("connector") || units.contains_key("connectormod");

    for s in files {
        let Some(meta) = &s.meta else { continue };
        let mods = meta.mods_for(loader);
        if !s.entry.enabled {
            for m in &mods {
                off.insert(&m.id, s.entry);
            }
            continue;
        }
        if meta.warnings.iter().any(|w| w.starts_with("The file is damaged")) {
            g.problems.push(problem(
                ProblemKind::Damaged,
                Severity::Error,
                text!("graph.damaged", "{file} is damaged. Download it again.", file = file_name(s.entry)),
                &[],
                &[s.entry],
            ));
        }
        if let Some(l) = loader
            && meta.runs_on(l) == Some(false)
            && !connector
        {
            let made = meta.loaders().join(", ");
            let ids: Vec<&str> = mods.iter().map(|m| m.id.as_str()).collect();
            let m = text!(
                "graph.wrongLoader",
                "{name} is made for {made}, not for {loader}.",
                name = s.entry.name.clone(),
                made = made,
                loader = l
            );
            g.problems.push(problem(ProblemKind::WrongLoader, Severity::Error, m, &ids, &[s.entry]));
            continue;
        }
        for m in &mods {
            top.entry(&m.id).or_default().push(s.entry);
        }
    }

    for (id, list) in top.iter().filter(|(_, l)| l.len() > 1) {
        let m = text!("graph.duplicate", "{name} is installed {count} times.", name = list[0].name.clone(), count = list.len());
        // The loaders take the newest of them, so the game starts, though perhaps not with the one meant.
        g.problems.push(problem(ProblemKind::Duplicate, Severity::Warning, m, &[id], list));
    }

    let builtin = builtins(inst, java);
    let answers = answers(&units);

    let mut used_builtin: BTreeSet<&str> = BTreeSet::new();
    let mut missing: BTreeSet<&str> = BTreeSet::new();
    for (id, u) in &units {
        if let Some(p) = u.parent.filter(|p| p != id) {
            g.edges.push(GraphEdge { from: p.into(), to: id.to_string(), kind: EdgeKind::Provides, ranges: vec![], ok: None });
        }
        // The launcher starts a client; what only servers need does not matter.
        let idle = u.meta.side == Side::Server && matches!(u.meta.loader.as_str(), "fabric" | "quilt");
        for d in u.meta.dependencies.iter().filter(|d| d.side != Side::Server && !idle) {
            let kind = match d.relation {
                Relation::Depends => EdgeKind::Depends,
                Relation::Recommends | Relation::Suggests => EdgeKind::Recommends,
                Relation::Breaks => EdgeKind::Breaks,
                Relation::Conflicts => EdgeKind::Conflicts,
            };
            if forgotten(loose, loader, id, d) {
                // It is still used, whatever its version.
                if d.relation == Relation::Depends
                    && let Some(other) = answers.get(d.id.as_str())
                {
                    g.edges.push(GraphEdge { from: id.to_string(), to: other.to_string(), kind, ranges: vec![], ok: None });
                }
                continue;
            }
            let edge = |to: &str, kind, ok| GraphEdge { from: id.to_string(), to: to.to_string(), kind, ranges: d.ranges.clone(), ok };
            if let Some((key, version)) = builtin.iter().find(|(k, _)| k.eq_ignore_ascii_case(&d.id)) {
                let mut inside = version.as_ref().and_then(|v| satisfies(d.dialect, v, &d.ranges));
                let spare = || stand_ins(inst).iter().any(|(k, v)| k == key && satisfies(d.dialect, v, &d.ranges) == Some(true));
                if d.relation == Relation::Depends && inside == Some(false) && spare() {
                    inside = Some(true);
                }
                used_builtin.insert(key);
                g.edges.push(edge(key, kind, verdict(d, inside)));
                if d.relation == Relation::Depends && inside == Some(false) {
                    let have = version.clone().unwrap_or_default();
                    let (kind, m) = if *key == "minecraft" {
                        (
                            ProblemKind::WrongMinecraft,
                            text!(
                                "graph.wrongMinecraft",
                                "{name} needs Minecraft {wanted}, and this is {have}.",
                                name = u.meta.name.clone(),
                                wanted = d.ranges.join(" / "),
                                have = inst.mc_version.clone()
                            ),
                        )
                    } else {
                        (
                            ProblemKind::OutOfRange,
                            text!(
                                "graph.outOfRange",
                                "{name} needs {other} {wanted}, and {have} is installed.",
                                name = u.meta.name.clone(),
                                other = *key,
                                wanted = d.ranges.join(" / "),
                                have = have
                            ),
                        )
                    };
                    g.problems.push(GraphProblem { wanted: d.ranges.clone(), ..problem(kind, Severity::Error, m, &[id, key], &[u.entry]) });
                }
                continue;
            }
            let Some(other) = answers.get(d.id.as_str()).and_then(|i| units.get(i)) else {
                match d.relation {
                    Relation::Depends => {
                        missing.insert(&d.id);
                        g.edges.push(edge(&d.id, EdgeKind::Missing, Some(false)));
                        let disabled = off.get(d.id.as_str());
                        let (kind, m) = match disabled {
                            Some(e) => (
                                ProblemKind::Disabled,
                                text!(
                                    "graph.disabled",
                                    "{name} needs {other}, which is switched off.",
                                    name = u.meta.name.clone(),
                                    other = e.name.clone()
                                ),
                            ),
                            None => (
                                ProblemKind::Missing,
                                text!(
                                    "graph.missing",
                                    "{name} needs {other}, which is not installed.",
                                    name = u.meta.name.clone(),
                                    other = title_of(&d.id)
                                ),
                            ),
                        };
                        let mut paths = vec![u.entry];
                        paths.extend(disabled);
                        let new = GraphProblem { wanted: d.ranges.clone(), ..problem(kind, Severity::Error, m, &[id, &d.id], &paths) };
                        // Several parts of one library are missing: it is told once.
                        if !g.problems.iter().any(|p| p.kind == kind && p.paths == new.paths && p.message == new.message) {
                            g.problems.push(new);
                        }
                    }
                    Relation::Recommends => {
                        missing.insert(&d.id);
                        g.edges.push(edge(&d.id, kind, None));
                    }
                    _ => {}
                }
                continue;
            };
            if other.meta.id == **id {
                continue;
            }
            // A bundled library also answers under an alias, whose version is its own.
            let inside = satisfies(d.dialect, &other.meta.version, &d.ranges);
            g.edges.push(edge(&other.meta.id, kind, verdict(d, inside)));
            let names = (u.meta.name.clone(), other.meta.name.clone());
            let paths = [u.entry, other.entry];
            match (d.relation, inside) {
                // Forge refuses optional mods of the wrong version too; Fabric only mentions it.
                (Relation::Depends, Some(false)) | (Relation::Suggests, Some(false))
                    if d.relation == Relation::Depends || d.dialect == Dialect::Maven =>
                {
                    let m = text!(
                        "graph.outOfRange",
                        "{name} needs {other} {wanted}, and {have} is installed.",
                        name = names.0,
                        other = names.1,
                        wanted = d.ranges.join(" / "),
                        have = other.meta.version.clone()
                    );
                    g.problems.push(GraphProblem {
                        wanted: d.ranges.clone(),
                        ..problem(ProblemKind::OutOfRange, Severity::Error, m, &[id, &other.meta.id], &paths)
                    });
                }
                (Relation::Breaks, Some(true)) => {
                    let m = text!(
                        "graph.breaks",
                        "{name} does not work with {other} {have}. {reason}",
                        name = names.0,
                        other = names.1,
                        have = other.meta.version.clone(),
                        reason = d.reason.clone().unwrap_or_default()
                    );
                    g.problems.push(problem(ProblemKind::Breaks, Severity::Error, m, &[id, &other.meta.id], &paths));
                }
                (Relation::Conflicts, Some(true)) => {
                    let m = text!(
                        "graph.conflicts",
                        "{name} may have problems with {other} {have}. {reason}",
                        name = names.0,
                        other = names.1,
                        have = other.meta.version.clone(),
                        reason = d.reason.clone().unwrap_or_default()
                    );
                    g.problems.push(problem(ProblemKind::Breaks, Severity::Warning, m, &[id, &other.meta.id], &paths));
                }
                _ => {}
            }
        }
    }

    let here: Vec<(&str, &str)> = units.iter().map(|(id, u)| (*id, u.meta.version.as_str())).collect();
    for k in known::matching(&here, loader, &inst.mc_version) {
        let (x, y) = (k.a, k.b);
        let told =
            g.problems.iter().any(|p| p.kind == ProblemKind::Breaks && p.mods.iter().any(|m| m == x) && p.mods.iter().any(|m| m == y));
        let severity = match k.case.certainty {
            Certainty::WillCrash => Severity::Error,
            Certainty::Information => continue,
            _ => Severity::Warning,
        };
        let (ux, uy) = (&units[x], &units[y]);
        if !told {
            let m = text!(
                "graph.knownIncompatible",
                "{a} and {b} do not work together. {why}",
                a = ux.meta.name.clone(),
                b = uy.meta.name.clone(),
                why = k.case.why().en
            );
            g.problems.push(problem(ProblemKind::KnownIncompatible, severity, m, &[x, y], &[ux.entry, uy.entry]));
        }
    }

    for (id, u) in &units {
        let icon = u.meta.icon_path.is_some() && u.parent.is_none() && !u.entry.sha1.is_empty();
        g.nodes.push(GraphNode {
            id: id.to_string(),
            name: u.meta.name.clone(),
            version: u.meta.version.clone(),
            kind: if u.parent.is_some() { NodeKind::Nested } else { NodeKind::Mod },
            path: Some(u.entry.path.clone()),
            parent: u.parent.map(str::to_string),
            side: u.meta.side,
            icon_url: icon.then(|| icons::local_url(&inst.id, &u.entry.sha1)),
        });
    }
    let bare = |id: &str, version: String, kind| GraphNode {
        id: id.into(),
        name: if kind == NodeKind::Missing { title_of(id) } else { id.into() },
        version,
        kind,
        path: None,
        parent: None,
        side: Side::Both,
        icon_url: None,
    };
    for id in used_builtin {
        let version = builtin.iter().find(|(k, _)| *k == id).and_then(|(_, v)| v.clone()).unwrap_or_default();
        g.nodes.push(bare(id, version, NodeKind::Builtin));
    }
    g.nodes.extend(missing.into_iter().map(|id| bare(id, String::new(), NodeKind::Missing)));
    g.problems.sort_by_key(|p| p.severity);
    g
}

fn verdict(d: &ModDep, inside: Option<bool>) -> Option<bool> {
    match d.relation {
        Relation::Breaks | Relation::Conflicts => inside.map(|i| !i),
        _ => inside,
    }
}

fn file_name(e: &ContentEntry) -> String {
    e.path.rsplit('/').next().unwrap_or(&e.path).to_string()
}

/// Whether an id is one of the parts that Fabric API is made of, such as `fabric-renderer-api-v1`.
pub fn part_of_fabric_api(id: &str) -> bool {
    let numbered = |v: &str| v.strip_prefix('v').is_some_and(|n| n.parse::<u32>().is_ok());
    match id {
        "fabric" | "fabric-api" | "fabric-api-base" => true,
        // By somebody else, in spite of its name.
        "fabric-permissions-api-v0" => false,
        _ => id.starts_with("fabric-") && id.rsplit('-').next().is_some_and(numbered),
    }
}

/// The name people know a library by. Its id is all there is when it is not installed.
pub fn title_of(id: &str) -> String {
    if part_of_fabric_api(id) {
        return "Fabric API".into();
    }
    if id.starts_with("cardinal-components") {
        return "Cardinal Components API".into();
    }
    let name = match id {
        "quilted_fabric_api" | "qsl" => "Quilted Fabric API",
        "fabric-permissions-api-v0" => "Fabric Permissions API",
        "fabric-language-kotlin" => "Fabric Language Kotlin",
        "kotlinforforge" => "Kotlin for Forge",
        "cloth-config" | "cloth-config2" | "cloth_config" => "Cloth Config API",
        "architectury" => "Architectury API",
        "yet_another_config_lib_v3" | "yet-another-config-lib" => "YetAnotherConfigLib",
        "forgeconfigapiport" => "Forge Config API Port",
        "geckolib" | "geckolib3" => "GeckoLib",
        "playeranimator" | "player-animator" => "playerAnimator",
        "modmenu" => "Mod Menu",
        "owo" => "oωo",
        "trinkets" => "Trinkets",
        "curios" => "Curios API",
        "patchouli" => "Patchouli",
        "balm" | "balm-fabric" => "Balm",
        "bookshelf" => "Bookshelf",
        "collective" => "Collective",
        "puzzleslib" => "Puzzles Lib",
        "resourcefullib" => "Resourceful Lib",
        "resourcefulconfig" => "Resourceful Config",
        "moonlight" => "Moonlight Lib",
        "citadel" => "Citadel",
        "ferritecore" => "FerriteCore",
        "sodium" => "Sodium",
        "iris" => "Iris Shaders",
        "indium" => "Indium",
        "create" => "Create",
        "jei" => "Just Enough Items",
        _ => id,
    };
    name.into()
}

fn problem(kind: ProblemKind, severity: Severity, message: Text, mods: &[&str], files: &[&ContentEntry]) -> GraphProblem {
    let mut paths: Vec<String> = Vec::new();
    for f in files {
        if !paths.contains(&f.path) {
            paths.push(f.path.clone());
        }
    }
    GraphProblem { kind, severity, message, mods: mods.iter().map(|s| s.to_string()).collect(), paths, wanted: vec![] }
}

/// Older versions a loader accepts in the place of the installed one. Many mods count on it: JEI for
/// 1.21.1 asks for 1.21 and nothing newer. From `VersionSupportMatrix` in the source of Forge and of
/// FancyModLoader, the loader of NeoForge.
fn stand_ins(inst: &Instance) -> &'static [(&'static str, &'static str)] {
    let Some(l) = &inst.loader else { return &[] };
    match (l.kind.as_str(), inst.mc_version.as_str()) {
        ("neoforge", "1.21.1") => &[("minecraft", "1.21"), ("neoforge", "21.0.166")],
        ("neoforge", "1.21.8") => &[("minecraft", "1.21.7"), ("neoforge", "21.7.26-beta")],
        ("forge", "1.16.4" | "1.16.5") => &[("minecraft", "1.16.3"), ("minecraft", "1.16.4"), ("forge", "34.1.42"), ("forge", "35.1.37")],
        ("forge", "1.19.2") => &[("minecraft", "1.19.1"), ("forge", "42.0.9")],
        ("forge", "1.20.1") => &[("forge", "47.1.79")],
        _ => &[],
    }
}

/// Ids the game and the loader provide. No version means "there, but unknown".
fn builtins(inst: &Instance, java: Option<u32>) -> Vec<(&'static str, Option<String>)> {
    let mut v = vec![("minecraft", Some(normal_mc(&inst.mc_version))), ("java", java.map(|j| j.to_string()))];
    if let Some(l) = &inst.loader {
        let version = l.version.strip_prefix(&format!("{}-", inst.mc_version)).unwrap_or(&l.version).to_string();
        let version = Some(version).filter(|v| !v.is_empty());
        match l.kind.as_str() {
            "fabric" => v.extend([("fabricloader", version.clone()), ("fabric-loader", version), ("mixinextras", None)]),
            "quilt" => v.extend([
                ("quilt_loader", version),
                ("fabricloader", None),
                ("fabric-loader", None),
                ("quilt_base", None),
                ("mixinextras", None),
            ]),
            "forge" => v.extend([("forge", version), ("fml", None), ("mcp", None), ("mixinextras", None)]),
            "neoforge" => {
                // Mods for the 1.20.1 fork still ask for "forge".
                let old = version.clone().filter(|_| inst.mc_version == "1.20.1");
                v.extend([("neoforge", version), ("fml", None), ("mixinextras", None)]);
                v.extend(old.map(|o| ("forge", Some(o))));
            }
            _ => {}
        }
    }
    v
}

/// Entries that nothing needs any more once `gone` is removed: installed only as dependencies, and
/// not reachable from anything the user chose. Libraries that only need each other count too.
pub fn orphans(files: &[Source], loader: Option<&str>, gone: &[String]) -> Vec<String> {
    let staying: Vec<&Source> = files.iter().filter(|s| !gone.contains(&s.entry.path)).collect();
    let removable = |s: &Source| {
        let e = s.entry;
        // Without ids there is no way to know who needs it.
        e.dependency && !e.pinned && !e.from_pack && !e.mod_ids.is_empty() && s.meta.is_some()
    };
    let mut offers: HashMap<&str, Vec<usize>> = HashMap::new();
    for (n, s) in staying.iter().enumerate() {
        for id in s.meta.iter().flat_map(|m| ids_of(m, loader)) {
            offers.entry(id).or_default().push(n);
        }
    }
    let mut queue: Vec<usize> = (0..staying.len()).filter(|n| !removable(staying[*n])).collect();
    let mut kept: HashSet<usize> = queue.iter().copied().collect();
    while let Some(n) = queue.pop() {
        let Some(m) = &staying[n].meta else { continue };
        // What a bundled library needs, the file that brings it needs.
        let nested = m.nested.iter().flat_map(|x| x.mods.iter());
        for d in m.mods_for(loader).into_iter().chain(nested).flat_map(|x| &x.dependencies).filter(|d| d.relation == Relation::Depends) {
            for other in offers.get(d.id.as_str()).into_iter().flatten() {
                if kept.insert(*other) {
                    queue.push(*other);
                }
            }
        }
    }
    staying.iter().enumerate().filter(|(n, _)| !kept.contains(n)).map(|(_, s)| s.entry.path.clone()).collect()
}

/// Every id a file answers to, with the ones bundled inside.
pub fn ids_of<'a>(m: &'a ModFile, loader: Option<&str>) -> Vec<&'a str> {
    let own = m.mods_for(loader).into_iter();
    let nested = m.nested.iter().flat_map(|n| n.mods.iter());
    own.chain(nested).flat_map(|m| std::iter::once(m.id.as_str()).chain(m.provides.iter().map(String::as_str))).collect()
}

/// Switched-on mods that stop working without the given files.
pub fn dependents<'a>(files: &[Source<'a>], loader: Option<&str>, gone: &[String]) -> Vec<&'a ContentEntry> {
    let staying = || files.iter().filter(|s| s.entry.enabled && !gone.contains(&s.entry.path));
    let still: HashSet<&str> = staying().flat_map(|s| s.meta.iter().flat_map(|m| ids_of(m, loader))).collect();
    let lost: HashSet<&str> = files
        .iter()
        .filter(|s| gone.contains(&s.entry.path))
        .flat_map(|s| s.meta.iter().flat_map(|m| ids_of(m, loader)))
        .filter(|i| !still.contains(i))
        .collect();
    staying()
        .filter(|s| {
            let deps = s.meta.iter().flat_map(|m| m.mods_for(loader)).flat_map(|m| &m.dependencies);
            deps.into_iter().any(|d| d.relation == Relation::Depends && lost.contains(d.id.as_str()))
        })
        .map(|s| s.entry)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modfile::tests::jar;
    use crate::scan::tests::{app, fabric_jar};
    use pumice_base::instance::LoaderKind;

    async fn check(ctx: &Ctx) -> Graph {
        graph(ctx, GraphParams { instance: "i".into(), nested: true }).await.unwrap()
    }
    fn kinds(g: &Graph) -> Vec<(ProblemKind, Vec<&str>)> {
        let mut v: Vec<_> = g.problems.iter().map(|p| (p.kind, p.mods.iter().map(String::as_str).collect::<Vec<_>>())).collect();
        v.sort_by_key(|(k, m)| (*k as u8, m.join(",")));
        v
    }

    #[tokio::test]
    async fn a_library_is_missing_once_and_by_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Fabric));
        let mods = ctx.paths.game_dir("i").join("mods");
        let needs = r#","depends":{"fabric-renderer-api-v1":"*","fabric-api":"*","fabric-permissions-api-v0":"*","tiny-lib":"*"}"#;
        fabric_jar(&mods.join("a.jar"), "a", "1.0", needs);
        let g = check(&ctx).await;
        let mut said: Vec<&str> = g.problems.iter().map(|p| p.message.en.as_str()).collect();
        said.sort_unstable();
        assert_eq!(
            said,
            [
                "a name needs Fabric API, which is not installed.",
                "a name needs Fabric Permissions API, which is not installed.",
                "a name needs tiny-lib, which is not installed."
            ]
        );
        assert!(g.problems.iter().all(|p| p.kind == ProblemKind::Missing && p.mods[0] == "a"));
    }

    #[tokio::test]
    async fn fabric_problems() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Fabric));
        let mods = ctx.paths.game_dir("i").join("mods");
        fabric_jar(
            &mods.join("good.jar"),
            "good",
            "1.0",
            r#","depends":{"minecraft":">=1.20","fabricloader":">=0.15","java":">=17","fabric":"*","lib-a":">=2"}"#,
        );
        fabric_jar(&mods.join("api.jar"), "fabric-api", "0.92.0+1.20.1", r#","provides":["fabric"]"#);
        fabric_jar(&mods.join("lib.jar"), "lib-a", "1.5.0", r#","breaks":{"good":"<2"},"conflicts":{"bad-mc":"*"}"#);
        std::fs::copy(mods.join("lib.jar"), mods.join("lib copy.jar")).unwrap();
        fabric_jar(
            &mods.join("mc.jar"),
            "bad-mc",
            "1",
            r#","depends":{"minecraft":"~1.19.2","gone":"1.x","sleeping":"*"},"recommends":{"nice":"*"}"#,
        );
        fabric_jar(&mods.join("sleep.jar.disabled"), "sleeping", "1", "");
        fabric_jar(&mods.join("sodium.jar"), "sodium", "0.5", "");
        fabric_jar(&mods.join("emb.jar"), "embeddium", "0.3", "");
        jar(&mods.join("forge.jar"), &[("META-INF/mods.toml", b"[[mods]]\nmodId=\"fo\"\nversion=\"1\"")]);
        std::fs::write(mods.join("broken.jar"), "zip?").unwrap();
        let g = check(&ctx).await;
        assert_eq!(
            kinds(&g),
            [
                (ProblemKind::Missing, vec!["bad-mc", "gone"]),
                (ProblemKind::Disabled, vec!["bad-mc", "sleeping"]),
                (ProblemKind::OutOfRange, vec!["good", "lib-a"]),
                (ProblemKind::Duplicate, vec!["lib-a"]),
                (ProblemKind::WrongLoader, vec!["fo"]),
                (ProblemKind::WrongMinecraft, vec!["bad-mc", "minecraft"]),
                (ProblemKind::Breaks, vec!["lib-a", "bad-mc"]),
                (ProblemKind::Breaks, vec!["lib-a", "good"]),
                (ProblemKind::KnownIncompatible, vec!["sodium", "embeddium"]),
                (ProblemKind::Damaged, vec![]),
            ]
        );
        assert_eq!(g.problems.last().unwrap().severity, Severity::Warning);
        assert!(g.nodes.iter().any(|n| n.id == "nice" && n.kind == NodeKind::Missing));
        let e = g.edges.iter().find(|e| e.from == "good" && e.to == "fabric-api").unwrap();
        assert_eq!((e.kind, e.ok), (EdgeKind::Depends, Some(true)), "aliases lead to the real mod");
    }

    #[tokio::test]
    async fn loaders_accept_the_version_before() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Neoforge));
        ctx.instances.update("i", |i| i.mc_version = "1.21.1".into()).unwrap();
        let mods = ctx.paths.game_dir("i").join("mods");
        let needs = |file: &str, range: &str| {
            let toml = format!(
                "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"MIT\"\n[[mods]]\nmodId=\"{file}\"\nversion=\"1\"\n\
                 [[dependencies.{file}]]\nmodId=\"minecraft\"\ntype=\"required\"\nversionRange=\"{range}\"\nside=\"BOTH\"\n"
            );
            jar(&mods.join(format!("{file}.jar")), &[("META-INF/neoforge.mods.toml", toml.as_bytes())]);
        };
        needs("jei", "[1.21, 1.21.1)");
        needs("old", "[1.20.4]");
        assert_eq!(kinds(&check(&ctx).await), [(ProblemKind::WrongMinecraft, vec!["old", "minecraft"])]);
    }

    #[tokio::test]
    async fn nested_and_neoforge() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Fabric));
        let mods = ctx.paths.game_dir("i").join("mods");
        let inner = dir.path().join("inner.jar");
        fabric_jar(&inner, "core", "3.0", "");
        jar(
            &mods.join("big.jar"),
            &[
                ("fabric.mod.json", br#"{"id":"big","version":"1","jars":[{"file":"core.jar"}],"depends":{"core":"^3.0"}}"#),
                ("core.jar", &std::fs::read(&inner).unwrap()),
            ],
        );
        fabric_jar(&mods.join("user.jar"), "user", "1", r#","depends":{"core":">=3"}"#);
        let g = check(&ctx).await;
        assert!(g.problems.is_empty(), "{:?}", g.problems);
        let n = g.nodes.iter().find(|n| n.id == "core").unwrap();
        assert_eq!((n.kind, n.parent.as_deref()), (NodeKind::Nested, Some("big")));
        let g = graph(&ctx, GraphParams { instance: "i".into(), nested: false }).await.unwrap();
        assert_eq!(g.nodes.len(), 2);

        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Neoforge));
        ctx.instances
            .update("i", |i| {
                i.mc_version = "1.21.1".into();
                i.loader.as_mut().unwrap().version = "21.1.90".into();
            })
            .unwrap();
        let mods = ctx.paths.game_dir("i").join("mods");
        let dep =
            |id: &str, range: &str, ty: &str| format!("[[dependencies.a]]\nmodId=\"{id}\"\nversionRange=\"{range}\"\ntype=\"{ty}\"\n");
        let toml = format!(
            "[[mods]]\nmodId=\"a\"\nversion=\"1\"\n{}{}{}",
            dep("neoforge", "[21.1.100,)", "required"),
            dep("minecraft", "[1.21,1.22)", "required"),
            dep("b", "[2,)", "optional")
        );
        jar(&mods.join("a.jar"), &[("META-INF/neoforge.mods.toml", toml.as_bytes())]);
        jar(&mods.join("b.jar"), &[("META-INF/neoforge.mods.toml", b"[[mods]]\nmodId=\"b\"\nversion=\"1.9\"")]);
        assert_eq!(
            kinds(&check(&ctx).await),
            [(ProblemKind::OutOfRange, vec!["a", "b"]), (ProblemKind::OutOfRange, vec!["a", "neoforge"])]
        );
    }

    #[tokio::test]
    async fn demands_the_loader_was_told_to_forget() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Fabric));
        let game = ctx.paths.game_dir("i");
        fabric_jar(&game.join("mods/a.jar"), "a", "1", r#","depends":{"b":">=2","c":"*"},"breaks":{"b":"*"}"#);
        fabric_jar(&game.join("mods/b.jar"), "b", "1", "");
        let all =
            [(ProblemKind::Breaks, vec!["a", "b"]), (ProblemKind::Missing, vec!["a", "c"]), (ProblemKind::OutOfRange, vec!["a", "b"])];
        let sorted = |g: &Graph| {
            let mut k: Vec<_> = kinds(g).into_iter().map(|(k, v)| (format!("{k:?}"), v.join(" "))).collect();
            k.sort();
            k
        };
        let text = |list: &[(ProblemKind, Vec<&str>)]| list.iter().map(|(k, v)| (format!("{k:?}"), v.join(" "))).collect::<Vec<_>>();
        assert_eq!(sorted(&check(&ctx).await), text(&all));

        let file = game.join("config/fabric_loader_dependencies.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, r#"{"version":1,"overrides":{"a":{"-depends":{"b":""},"+depends":{"x":"*"},"breaks":{}}}}"#).unwrap();
        assert_eq!(sorted(&check(&ctx).await), text(&all[1..2]));

        std::fs::write(game.join("config/fml.toml"), "[dependencyOverrides]\na = [\"-c\", \"+b\"]").unwrap();
        assert_eq!(sorted(&check(&ctx).await), text(&all[1..2]), "that file is for NeoForge");
        assert!(loosened(&game).contains(&Loose { loader: "neoforge", id: "a".into(), relation: None, on: Some("c".into()) }));
    }

    #[tokio::test]
    async fn bundled_parts_that_do_not_fit() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = app(dir.path(), Some(LoaderKind::Fabric));
        let part = dir.path().join("part.jar");
        fabric_jar(&part, "part", "1", r#","depends":{"minecraft":"<1.0"}"#);
        let part = std::fs::read(&part).unwrap();
        let file = ctx.paths.game_dir("i").join("mods/big.jar");
        let big = |more: &str| {
            let json = format!(r#"{{"id":"big","version":"1","jars":[{{"file":"part.jar"}}]{more}}}"#);
            jar(&file, &[("fabric.mod.json", json.as_bytes()), ("part.jar", &part)]);
        };
        big("");
        let g = check(&ctx).await;
        assert!(kinds(&g).is_empty() && g.nodes.iter().all(|n| n.id != "part"), "it is left out");
        big(r#","depends":{"part":"*"}"#);
        assert_eq!(kinds(&check(&ctx).await), [(ProblemKind::WrongMinecraft, vec!["part", "minecraft"])]);
    }
}
