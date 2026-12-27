//! Which mods of an instance belong on a server.
//!
//! No single source is reliable: many files claim to work everywhere, and catalogues are filled in by
//! hand. So several are asked, the ones that cannot be wrong first: what the loader itself would
//! refuse, a short list of well-known mods, the catalogue, and what the code inside shows. After
//! that, libraries follow the mods that need them.

use crate::model::Software;
use pumice_base::content::{ContentEntry, ContentKind, Side};
use pumice_base::prelude::*;
use pumice_base::zipx;
use pumice_content::classfile::{self, Element};
use pumice_content::model::{Environment, Version, squash};
use pumice_content::modfile::{self, ModFile, Relation};
use pumice_content::source::{self, LocalFile};
use pumice_content::{icons, lenient, modrinth, scan};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Mods that change what is seen, heard or clicked, by id without punctuation. Only those whose files
/// or catalogue entries are known to be missing or wrong for some version.
const CLIENT_ONLY: &[&str] = &[
    "ambientenvironment",
    "ambientsounds",
    "animatica",
    "asyncparticles",
    "betterf3",
    "betterpingdisplay",
    "betterthirdperson",
    "blur",
    "catalogue",
    "chatheads",
    "citresewn",
    "continuity",
    "controlling",
    "cullleaves",
    "dynamicfps",
    "dynamiccrosshair",
    "drippyloadingscreen",
    "effective",
    "embeddium",
    "embeddiumplus",
    "enhancedvisuals",
    "entityculling",
    "entitymodelfeatures",
    "entitytexturefeatures",
    "eatinganimation",
    "extremesoundmuffler",
    "fallingleaves",
    "fancymenu",
    "fpsreducer",
    "freecam",
    "gpumemleakfix",
    "immediatelyfast",
    "indium",
    "inventoryhud",
    "iris",
    "itemphysiclite",
    "itemscroller",
    "lambdynamiclights",
    "legendarytooltips",
    "litematica",
    "loadingscreentips",
    "magnesiumextras",
    "makebubblespop",
    "minihud",
    "modmenu",
    "moreculling",
    "mousetweaks",
    "notenoughanimations",
    "nvidium",
    "oculus",
    "okzoomer",
    "optifine",
    "particlerain",
    "physicsmod",
    "presencefootsteps",
    "reesessodiumoptions",
    "replaymod",
    "rubidium",
    "rubidiumextra",
    "rubidiumdynamiclights",
    "shouldersurfing",
    "skinlayers",
    "skinlayers3d",
    "sodium",
    "sodiumdynamiclights",
    "sodiumextra",
    "sodiumoptionsapi",
    "soundphysicsremastered",
    "tooltipfix",
    "toastcontrol",
    "tweakeroo",
    "visuality",
    "wakes",
    "zoomify",
];

/// How sure the answer is. A hint gives way when another mod needs the file on the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModVerdict {
    /// Works on a server.
    Server,
    /// Only works in the game.
    Client,
    /// Nobody says, so it goes along.
    Unsure,
}

/// One mod of an instance, and where it goes.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlannedMod {
    pub path: String,
    pub name: String,
    pub version: String,
    /// Asset path of its picture.
    pub icon_url: String,
    pub verdict: ModVerdict,
    /// Whether it is copied to the server, unless the user decides otherwise.
    pub goes: bool,
    pub reason: Text,
}

/// What the file itself shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shows {
    /// The loader leaves it out on a server, or refuses it.
    pub refuses_server: bool,
    /// It has a start point that servers call.
    pub server_entry: bool,
    /// All its start points and patches are for the game.
    pub only_client_code: bool,
    /// "No problem when the server does not have it", in Forge's words.
    pub no_server_part: bool,
}

/// Look into a jar for one loader. An unreadable file shows nothing.
pub fn look(path: &Path, loader: &str, meta: &ModFile) -> Shows {
    let mut out = Shows::default();
    let Ok(mut zip) = zipx::open(path) else { return out };
    let mut text = |name: &str| zipx::read_entry(&mut zip, name).ok().flatten();
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    // A mixin configuration whose patches are all in the list for the game.
    let game_only = |b: Vec<u8>| {
        lenient::json(&b).is_ok_and(|v| !list(&v["client"]).is_empty() && list(&v["mixins"]).is_empty() && list(&v["server"]).is_empty())
    };
    let used = meta.mods_for(Some(loader)).first().map(|m| m.loader.clone()).unwrap_or_default();
    match used.as_str() {
        "fabric" => {
            let Some(v) = text("fabric.mod.json").and_then(|b| lenient::json(&b).ok()) else { return out };
            let v = if v.is_array() { v[0].clone() } else { v };
            out.refuses_server = v["environment"] == "client";
            let starts: Vec<String> = v["entrypoints"].as_object().into_iter().flatten().map(|(k, _)| k.clone()).collect();
            out.server_entry = starts.iter().any(|k| matches!(k.as_str(), "main" | "server" | "preLaunch"));
            let mixins = list(&v["mixins"]);
            let mut patches_server = !v["mixins"].is_null() && mixins.is_empty();
            for m in &mixins {
                let file = m.as_str().or(m["config"].as_str()).unwrap_or_default();
                patches_server |= m["environment"] != "client" && !text(file).is_some_and(game_only);
            }
            let client = starts.iter().any(|k| k == "client") || !mixins.is_empty();
            out.only_client_code = client && !out.server_entry && !patches_server;
        }
        "forge" | "neoforge" => {
            let file = if used == "forge" { "META-INF/mods.toml" } else { "META-INF/neoforge.mods.toml" };
            let v: Value = text(file).and_then(|b| toml::from_str(&String::from_utf8_lossy(&b)).ok()).unwrap_or_default();
            let mods = list(&v["mods"]);
            let shows = |m: &Value, w: &str| m["displayTest"].as_str().is_some_and(|t| t.eq_ignore_ascii_case(w));
            out.refuses_server = v["clientSideOnly"] == true || mods.iter().any(|m| m["clientSideOnly"] == true);
            out.no_server_part = !mods.is_empty() && mods.iter().all(|m| shows(m, "IGNORE_ALL_VERSION"));
            // `[[dependencies.x]] modId = "minecraft", side = "CLIENT"`: it asks for the game only in the game.
            let deps: Vec<Value> = match &v["dependencies"] {
                Value::Object(o) => o.values().flat_map(&list).collect(),
                other => list(other),
            };
            let platform: Vec<&Value> =
                deps.iter().filter(|d| matches!(d["modId"].as_str(), Some("minecraft" | "forge" | "neoforge"))).collect();
            let client = |d: &&Value| d["side"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("client"));
            let client_dep = !platform.is_empty() && platform.iter().all(client);
            let mains = main_classes(path);
            out.server_entry = mains.iter().any(|only_client| !only_client);
            out.only_client_code = client_dep || (!mains.is_empty() && mains.iter().all(|c| *c));
        }
        "quilt" => {
            let v = text("quilt.mod.json").and_then(|b| lenient::json(&b).ok()).unwrap_or_default();
            out.refuses_server = v["minecraft"]["environment"] == "client";
            let starts: Vec<String> = v["quilt_loader"]["entrypoints"].as_object().into_iter().flatten().map(|(k, _)| k.clone()).collect();
            out.server_entry = starts.iter().any(|k| matches!(k.as_str(), "init" | "main" | "server_init"));
            out.only_client_code = starts.iter().any(|k| k == "client_init" || k == "client") && !out.server_entry;
        }
        _ => {}
    }
    out
}

/// For each class that starts a mod of Forge or NeoForge: does it say that it is only for the game?
fn main_classes(path: &Path) -> Vec<bool> {
    const MOD: &[&str] = &["Lnet/minecraftforge/fml/common/Mod;", "Lnet/neoforged/fml/common/Mod;"];
    /// Start classes are near the root of a package; the rest is not worth the time.
    const MAX: usize = 4000;
    let Ok(mut zip) = zipx::open(path) else { return vec![] };
    let names: Vec<String> =
        zip.file_names().flatten().map(|n| n.into_owned()).filter(|n| n.ends_with(".class") && !n.contains('$')).take(MAX).collect();
    let mut out = vec![];
    for n in names {
        let Some(b) = zipx::read_entry(&mut zip, &n).ok().flatten() else { continue };
        // Most classes do not mention the annotation at all, and searching is much faster than parsing.
        if !MOD.iter().any(|m| find(&b, m.as_bytes())) {
            continue;
        }
        let Some(c) = classfile::parse(&b) else { continue };
        for a in c.annotations.iter().filter(|a| MOD.contains(&a.kind.as_str())) {
            let dist: Vec<&str> = a.get("dist").map(Element::items).into_iter().flatten().filter_map(Element::text).collect();
            out.push(dist == ["CLIENT"]);
        }
    }
    out
}

fn find(b: &[u8], what: &[u8]) -> bool {
    b.windows(what.len()).any(|w| w == what)
}

/// One mod by itself. `own` is what its metadata says.
pub fn judge(own: Side, ids: &[String], catalogue: Option<Environment>, shows: Shows) -> (ModVerdict, Text) {
    use ModVerdict::*;
    if shows.refuses_server {
        return (Client, text!("hosting.mod.clientOnly", "Its file says that it only works in the game."));
    }
    if ids.iter().any(|i| CLIENT_ONLY.contains(&squash(i).as_str())) {
        return (Client, text!("hosting.mod.clientKnown", "It changes what you see, hear or click, which a server does not have."));
    }
    match catalogue {
        Some(Environment::Client) => {
            return (Client, text!("hosting.mod.clientCatalogue", "Its download page lists it as only useful in the game."));
        }
        Some(_) if !shows.only_client_code => return (Server, text!("hosting.mod.server", "Works on servers.")),
        _ => {}
    }
    if shows.only_client_code {
        return (Client, text!("hosting.mod.clientCode", "All its code is for the game. A server has nothing to run."));
    }
    if own == Side::Server {
        return (Server, text!("hosting.mod.server", "Works on servers."));
    }
    if shows.no_server_part {
        return (Client, text!("hosting.mod.noServerPart", "It says that servers can do without it."));
    }
    (
        Unsure,
        text!(
            "hosting.mod.unsure",
            "Nothing says whether it works on a server. If it keeps the server from starting, Pumice takes it out."
        ),
    )
}

struct Candidate {
    entry: ContentEntry,
    meta: ModFile,
    verdict: ModVerdict,
    reason: Text,
}

fn needs<'a>(c: &'a Candidate, loader: &'a str) -> impl Iterator<Item = &'a str> {
    let deps = c.meta.mods_for(Some(loader)).into_iter().flat_map(|m| &m.dependencies);
    deps.filter(|d| d.relation == Relation::Depends && d.side != Side::Client).map(|d| d.id.as_str())
}

/// Ids a file answers to by itself, without the jars packed inside.
fn offers<'a>(c: &'a Candidate, loader: &'a str) -> impl Iterator<Item = &'a str> {
    c.meta.mods_for(Some(loader)).into_iter().flat_map(|m| std::iter::once(m.id.as_str()).chain(m.provides.iter().map(String::as_str)))
}

/// Let libraries follow the mods that need them, in both directions.
fn follow(all: &mut [Candidate], loader: &str) {
    let bundled: HashSet<String> =
        all.iter().flat_map(|c| c.meta.nested.iter().flat_map(|n| n.mods.iter().map(|m| m.id.clone()))).collect();
    // Each round settles at least one mod, or nothing changes any more.
    for _ in 0..all.len() {
        let mut change: Option<(usize, ModVerdict, Text)> = None;
        for i in 0..all.len() {
            let users: Vec<usize> =
                (0..all.len()).filter(|u| *u != i && needs(&all[*u], loader).any(|id| offers(&all[i], loader).any(|o| o == id))).collect();
            let staying = users.iter().find(|u| all[**u].verdict != ModVerdict::Client);
            let me = &all[i];
            if me.verdict == ModVerdict::Client {
                // Only a guess, and something on the server asks for it.
                if let Some(u) = staying
                    && matches!(
                        me.reason.key.as_str(),
                        "hosting.mod.clientCatalogue" | "hosting.mod.clientCode" | "hosting.mod.noServerPart"
                    )
                {
                    let r = text!("hosting.mod.neededBy", "{name} needs it on the server.", name = all[*u].entry.name);
                    change = Some((i, ModVerdict::Server, r));
                    break;
                }
                // The loader leaves this one out for certain, so what needs it cannot start either.
                if let Some(u) = staying
                    && me.reason.key == "hosting.mod.clientOnly"
                    && all[*u].verdict == ModVerdict::Unsure
                    && !offers(me, loader).any(|o| bundled.contains(o))
                {
                    let r = text!("hosting.mod.needsClient", "It needs {name}, which only works in the game.", name = me.entry.name);
                    change = Some((*u, ModVerdict::Client, r));
                    break;
                }
            } else if !users.is_empty() && staying.is_none() && !me.entry.pinned && is_library(me) {
                let r = text!("hosting.mod.library", "Only mods that stay out need it, such as {name}.", name = all[users[0]].entry.name);
                change = Some((i, ModVerdict::Client, r));
                break;
            }
        }
        let Some((i, verdict, reason)) = change else { return };
        // Never back and forth: what a mod on the server needs stays.
        if all[i].reason.key == "hosting.mod.library" && verdict != ModVerdict::Client {
            return;
        }
        (all[i].verdict, all[i].reason) = (verdict, reason);
    }
}

/// Something that does nothing for a player by itself.
fn is_library(c: &Candidate) -> bool {
    const WORDS: &[&str] = &["lib", "api", "core", "config", "kotlin", "architectury", "balm", "bookshelf", "puzzles", "yacl"];
    let id = c.entry.mod_ids.first().map(|i| i.to_ascii_lowercase()).unwrap_or_default();
    c.entry.dependency || WORDS.iter().any(|w| id.contains(w))
}

/// Where the mods of an instance go when a server is made from it.
pub async fn plan(ctx: &Ctx, inst: &Instance, software: Software) -> Result<(Vec<PlannedMod>, Vec<ContentEntry>)> {
    let Some(kind) = software.loader() else { return Ok((vec![], vec![])) };
    let loader = kind.as_str();
    // Mods of another loader are of no use there.
    if !inst.loader.as_ref().is_some_and(|l| modfile::accepts(loader).contains(&l.kind.as_str())) {
        return Ok((vec![], vec![]));
    }
    let lock = scan::scan(ctx, &inst.id).await?;
    let mods: Vec<ContentEntry> = lock.entries.into_iter().filter(|e| e.kind == ContentKind::Mod && e.enabled).collect();
    if mods.is_empty() {
        return Ok((vec![], vec![]));
    }
    let game = ctx.paths.game_dir(&inst.id);
    let (known, read) = tokio::join!(environments(ctx, &game, &mods), {
        let (game, mods) = (game.clone(), mods.clone());
        fsx::blocking(move || Ok(read_all(&game, mods, loader)))
    });
    let mut all: Vec<Candidate> = read?
        .into_iter()
        .map(|(entry, meta, shows)| {
            let own = meta.primary(Some(loader)).map(|m| m.side).unwrap_or(entry.side);
            let (verdict, reason) = judge(own, &entry.mod_ids, known.get(&entry.sha1.to_ascii_lowercase()).copied(), shows);
            Candidate { entry, meta, verdict, reason }
        })
        .collect();
    follow(&mut all, loader);
    let plan = all
        .iter()
        .map(|c| PlannedMod {
            path: c.entry.path.clone(),
            name: c.entry.name.clone(),
            version: c.entry.version.clone(),
            icon_url: icons::local_url(&inst.id, &c.entry.sha1),
            verdict: c.verdict,
            goes: c.verdict != ModVerdict::Client,
            reason: c.reason.clone(),
        })
        .collect();
    Ok((plan, mods))
}

/// Reading a jar is mostly unpacking, so all cores help.
fn read_all(game: &Path, mods: Vec<ContentEntry>, loader: &str) -> Vec<(ContentEntry, ModFile, Shows)> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let size = mods.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let parts: Vec<_> = mods
            .chunks(size)
            .map(|part| {
                s.spawn(move || {
                    let one = |e: &ContentEntry| {
                        let path = fsx::safe_join(game, &e.path).ok();
                        let meta = path.as_ref().and_then(|p| modfile::inspect(p).ok()).unwrap_or_default();
                        let shows = path.map(|p| look(&p, loader, &meta)).unwrap_or_default();
                        (e.clone(), meta, shows)
                    };
                    part.iter().map(one).collect::<Vec<_>>()
                })
            })
            .collect();
        parts.into_iter().flat_map(|p| p.join().unwrap_or_default()).collect()
    })
}

/// What the catalogues say, by SHA-1. Offline, or for files nobody knows, the answer is empty.
async fn environments(ctx: &Ctx, game: &Path, mods: &[ContentEntry]) -> HashMap<String, Environment> {
    let hashes: Vec<String> = mods.iter().map(|m| m.sha1.clone()).collect();
    let found: HashMap<String, Version> = modrinth::by_sha1(ctx, &hashes).await.unwrap_or_else(|e| {
        tracing::warn!("Modrinth did not say which mods belong on a server: {e}");
        HashMap::new()
    });
    let mut out: HashMap<String, Environment> = found.iter().filter_map(|(h, v)| Some((h.to_ascii_lowercase(), v.environment?))).collect();
    // Older versions carry no answer of their own; their project does.
    let silent: BTreeMap<&String, &String> =
        found.iter().filter(|(_, v)| v.environment.is_none()).map(|(h, v)| (h, &v.project_id)).collect();
    if !silent.is_empty() {
        let ids: HashSet<String> = silent.values().map(|p| p.to_string()).collect();
        if let Ok(cards) = modrinth::projects(ctx, &ids.into_iter().collect::<Vec<_>>()).await {
            for (h, p) in silent {
                if let Some(e) = cards.iter().find(|c| c.project_id == *p).and_then(|c| c.environment) {
                    out.insert(h.to_ascii_lowercase(), e);
                }
            }
        }
    }
    let rest: Vec<LocalFile> = mods
        .iter()
        .filter(|m| !out.contains_key(&m.sha1.to_ascii_lowercase()))
        .filter_map(|m| Some(LocalFile { disk: fsx::safe_join(game, &m.path).ok()?, sha1: m.sha1.clone(), kind: m.kind }))
        .collect();
    if let (false, Ok(cf)) = (rest.is_empty(), source::get(ctx, "curseforge"))
        && let Ok(v) = cf.identify(ctx, &rest).await
    {
        out.extend(v.into_iter().filter_map(|(h, v)| Some((h.to_ascii_lowercase(), v.environment?))));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::jar;

    fn shows(name: &str, loader: &str, files: &[(&str, &str)]) -> Shows {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(name);
        jar(&p, files);
        look(&p, loader, &modfile::inspect(&p).unwrap())
    }

    #[test]
    fn what_a_file_shows() {
        let s = shows("a.jar", "fabric", &[("fabric.mod.json", r#"{"schemaVersion":1,"id":"a","version":"1","environment":"client"}"#)]);
        assert!(s.refuses_server);
        let s = shows(
            "b.jar",
            "fabric",
            &[
                (
                    "fabric.mod.json",
                    r#"{"schemaVersion":1,"id":"b","version":"1","entrypoints":{"client":["x.C"]},"mixins":["b.mixins.json"]}"#,
                ),
                ("b.mixins.json", r#"{"package":"x","client":["M"]}"#),
            ],
        );
        assert!(s.only_client_code && !s.server_entry);
        let s = shows(
            "c.jar",
            "fabric",
            &[
                (
                    "fabric.mod.json",
                    r#"{"schemaVersion":1,"id":"c","version":"1","entrypoints":{"client":["x.C"]},"mixins":["c.mixins.json"]}"#,
                ),
                ("c.mixins.json", r#"{"package":"x","mixins":["M"],"client":["N"]}"#),
            ],
        );
        assert!(!s.only_client_code, "it patches servers too");
        let s = shows(
            "d.jar",
            "fabric",
            &[("fabric.mod.json", r#"{"schemaVersion":1,"id":"d","version":"1","entrypoints":{"main":["x.M"],"client":["x.C"]}}"#)],
        );
        assert!(s.server_entry && !s.only_client_code);

        let toml = |extra: &str, dep: &str| {
            format!(
                "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"MIT\"\n[[mods]]\nmodId=\"e\"\nversion=\"1\"\n{extra}\n[[dependencies.e]]\nmodId=\"minecraft\"\ntype=\"required\"\nversionRange=\"[1.21,)\"\nside=\"{dep}\"\n"
            )
        };
        let s = shows("e.jar", "neoforge", &[("META-INF/neoforge.mods.toml", &toml("", "CLIENT"))]);
        assert!(s.only_client_code);
        let s = shows("e.jar", "neoforge", &[("META-INF/neoforge.mods.toml", &toml("", "BOTH"))]);
        assert_eq!(s, Shows::default());
        let s = shows("e.jar", "forge", &[("META-INF/mods.toml", &toml("displayTest=\"IGNORE_ALL_VERSION\"", "BOTH"))]);
        assert!(s.no_server_part && !s.refuses_server);
        // For the server alone, although some readers take it for the opposite.
        let s = shows("e.jar", "forge", &[("META-INF/mods.toml", &toml("displayTest=\"IGNORE_SERVER_VERSION\"", "BOTH"))]);
        assert_eq!(s, Shows::default());
        let s = shows("e.jar", "forge", &[("META-INF/mods.toml", &format!("clientSideOnly=true\n{}", toml("", "BOTH")))]);
        assert!(s.refuses_server);
    }

    #[test]
    fn verdicts() {
        use ModVerdict::*;
        let v = |own, id: &str, cat, shows| judge(own, &[id.to_string()], cat, shows).0;
        let none = Shows::default();
        let refuses = Shows { refuses_server: true, ..none };
        let client_code = Shows { only_client_code: true, ..none };
        assert_eq!(v(Side::Both, "x", Some(Environment::Both), refuses), Client);
        assert_eq!(v(Side::Both, "entity-culling", Some(Environment::Both), none), Client);
        assert_eq!(v(Side::Both, "x", Some(Environment::Client), none), Client);
        assert_eq!(v(Side::Both, "x", Some(Environment::Either), none), Server);
        assert_eq!(v(Side::Both, "x", Some(Environment::Both), client_code), Client, "code beats a form somebody filled in");
        assert_eq!(v(Side::Client, "lithium", Some(Environment::Server), none), Server, "older readers mistake server mods");
        assert_eq!(v(Side::Both, "x", None, none), Unsure);
        assert_eq!(v(Side::Both, "x", None, Shows { no_server_part: true, ..none }), Client);
    }

    fn candidate(id: &str, verdict: ModVerdict, reason: &str, deps: &[&str]) -> Candidate {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join(format!("{id}.jar"));
        let deps: Vec<String> = deps.iter().map(|d| format!("\"{d}\":\"*\"")).collect();
        jar(&p, &[("fabric.mod.json", &format!(r#"{{"schemaVersion":1,"id":"{id}","version":"1","depends":{{{}}}}}"#, deps.join(",")))]);
        let meta = modfile::inspect(&p).unwrap();
        let entry = scan::entry_from(&format!("mods/{id}.jar"), ContentKind::Mod, Some(&meta), Some("fabric"));
        Candidate { entry, meta, verdict, reason: Text { key: reason.into(), ..Default::default() } }
    }

    #[test]
    fn libraries_follow() {
        use ModVerdict::*;
        let mut all = vec![
            candidate("sodium", Client, "hosting.mod.clientOnly", &[]),
            candidate("sodium-addon", Unsure, "hosting.mod.unsure", &["sodium"]),
            candidate("zoomlib", Server, "hosting.mod.server", &[]),
            candidate("deeplib", Server, "hosting.mod.server", &[]),
            candidate("zoomer", Client, "hosting.mod.clientOnly", &["zoomlib"]),
            candidate("fabric-api", Server, "hosting.mod.server", &[]),
            candidate("chests", Server, "hosting.mod.server", &["fabric-api", "guess-lib"]),
            candidate("other", Client, "hosting.mod.clientOnly", &["fabric-api"]),
            candidate("guess-lib", Client, "hosting.mod.clientCatalogue", &[]),
        ];
        // A library of a library goes with it.
        all[2] = candidate("zoomlib", Server, "hosting.mod.server", &["deeplib"]);
        follow(&mut all, "fabric");
        let out: Vec<&str> = all.iter().filter(|c| c.verdict == Client).map(|c| c.entry.mod_ids[0].as_str()).collect();
        assert_eq!(out, ["sodium", "sodium-addon", "zoomlib", "deeplib", "zoomer", "other"]);
        assert_eq!(all[8].reason.key, "hosting.mod.neededBy");
    }
}
