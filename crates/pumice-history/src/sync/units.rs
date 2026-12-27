//! Shared things cut into the smallest pieces that make sense on their own: one key of
//! `options.txt`, one server, one file, one mod.

use super::catalog::{self, OptionCategory, Refusal};
use crate::files::{self, FileRef, Index, glob};
use pumice_base::content::{ContentEntry, ContentKind, ContentLock, DISABLED};
use pumice_base::prelude::*;
use pumice_game::tuning::options::Options;
use pumice_worlds::nbt::{Compound, Compression, List, NbtFile, Tag, TagKind};
use std::collections::BTreeMap;

/// Something the player chose to share.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SyncItem {
    /// Settings of `options.txt`, one by one, translated between game versions.
    Options {
        #[serde(default)]
        categories: Vec<OptionCategory>,
        /// Single settings besides the categories, by their newest name.
        #[serde(default)]
        keys: Vec<String>,
        /// Settings to leave out.
        #[serde(default)]
        except: Vec<String>,
    },
    /// The multiplayer list, joined entry by entry.
    Servers,
    /// Resource packs by file or folder name. All when empty.
    ResourcePacks {
        #[serde(default)]
        names: Vec<String>,
    },
    /// Shader packs with their settings. All when empty.
    ShaderPacks {
        #[serde(default)]
        names: Vec<String>,
    },
    /// Mods by the key given in the catalogue, such as `modrinth:AANobbMI`. All when empty. Each
    /// instance gets the version made for it.
    Mods {
        #[serde(default)]
        projects: Vec<String>,
    },
    /// Files and folders of `config`, or patterns such as `config/**/*.toml`.
    Config {
        paths: Vec<String>,
    },
    Datapacks,
    Screenshots,
    /// Litematica, WorldEdit and Create schematics.
    Schematics,
    /// Any other file or folder of the game folder.
    Path {
        path: String,
    },
}

const SCHEMATICS: &[&str] = &["schematics", "config/worldedit/schematics"];
const SHADER_SETTINGS: &[&str] = &["config/iris.properties", "config/oculus.properties", "optionsshaders.txt"];

/// The value of one piece. Two values are the same when `v` is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Val {
    /// Value of a setting, SHA-1 of a file, or an entry as JSON.
    pub v: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub size: u64,
    /// When it last changed, as far as the disk can tell.
    #[serde(default)]
    pub at: i64,
    /// What is needed to write it again exactly as it was.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub info: Value,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

pub type Units = BTreeMap<String, Val>;

fn named(names: &[String], path: &str, top: &str) -> bool {
    let Some(rest) = path.strip_prefix(top).and_then(|r| r.strip_prefix('/')) else { return false };
    let first = rest.split('/').next().unwrap_or(rest);
    // A shader pack keeps its settings in `<pack>.txt` beside it.
    names.is_empty() || names.iter().any(|n| first.eq_ignore_ascii_case(n) || first.eq_ignore_ascii_case(&format!("{n}.txt")))
}

impl SyncItem {
    /// Whether a piece belongs to this choice.
    pub fn covers(&self, unit: &str) -> bool {
        let Some((kind, id)) = unit.split_once('/') else { return false };
        match (self, kind) {
            (Self::Options { categories, keys, except }, "options") => {
                let cat = catalog::canonical(id).map(|(_, c)| c);
                !except.iter().any(|k| k == id) && (keys.iter().any(|k| k == id) || cat.is_some_and(|c| categories.contains(&c)))
            }
            (Self::Servers, "servers") => true,
            (Self::Mods { projects }, "mods") => projects.is_empty() || projects.iter().any(|p| p == id),
            (Self::ResourcePacks { names }, "files") => named(names, id, "resourcepacks"),
            (Self::ShaderPacks { names }, "files") => named(names, id, "shaderpacks") || SHADER_SETTINGS.contains(&id),
            (Self::Config { paths }, "files") => paths.iter().any(|p| glob(p, id)),
            (Self::Datapacks, "files") => {
                id.starts_with("datapacks/") || id.starts_with("config/openloader/data/") || id.starts_with("global_packs/")
            }
            (Self::Screenshots, "files") => id.starts_with("screenshots/"),
            (Self::Schematics, "files") => SCHEMATICS.iter().any(|s| glob(s, id)),
            (Self::Path { path }, "files") => glob(path, id),
            _ => false,
        }
    }

    /// Folders and files to look into.
    fn roots(&self) -> Vec<String> {
        // Everything before the first wildcard.
        let fixed = |p: &str| {
            let parts: Vec<&str> = p.trim_matches('/').split('/').take_while(|s| !s.contains(['*', '?'])).collect();
            parts.join("/")
        };
        let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
        match self {
            Self::ResourcePacks { .. } => own(&["resourcepacks"]),
            Self::ShaderPacks { .. } => [&["shaderpacks"], SHADER_SETTINGS].concat().iter().map(|s| s.to_string()).collect(),
            Self::Config { paths } => paths.iter().map(|p| fixed(p)).collect(),
            Self::Datapacks => own(&["datapacks", "config/openloader/data", "global_packs"]),
            Self::Screenshots => own(&["screenshots"]),
            Self::Schematics => own(SCHEMATICS),
            Self::Path { path } => vec![fixed(path)],
            Self::Options { .. } | Self::Servers | Self::Mods { .. } => vec![],
        }
    }

    /// Refuse choices that would break something or copy merged files as a whole.
    pub fn check(&self) -> Result<()> {
        let paths: Vec<&str> = match self {
            Self::Config { paths } => {
                if let Some(p) =
                    paths.iter().find(|p| !["config", "defaultconfigs", "kubejs", "scripts"].iter().any(|d| p.split('/').next() == Some(d)))
                {
                    return Err(Error::invalid(format!("{p} is not in the config folder")).hint("Add it as another path instead."));
                }
                paths.iter().map(String::as_str).collect()
            }
            Self::Path { path } => vec![path],
            _ => return Ok(()),
        };
        for p in paths {
            fsx::safe_join(Path::new("x"), &p.replace(['*', '?'], "_"))?;
            let top = p.trim_matches('/').split('/').next().unwrap_or_default().to_ascii_lowercase();
            // i18n-texts
            let better = match top.as_str() {
                "options.txt" => "Choose settings instead.",
                "servers.dat" => "Choose the server list instead.",
                "mods" => "Choose mods instead.",
                "saves" => "Copy a world from the Worlds page.",
                "logs" | "crash-reports" => "These files belong to one instance.",
                t if t.contains(['*', '?']) => "Name a folder first, such as `config/**`.",
                _ => continue,
            };
            return Err(Error::invalid(format!("{p} cannot be shared as a file")).hint(better));
        }
        Ok(())
    }
}

/// Everything needed to know about an instance while syncing it.
pub struct Side {
    pub id: String,
    pub name: String,
    pub mc: String,
    pub loader: Option<String>,
    /// Loaders whose mods run here.
    pub accepts: Vec<String>,
}

impl Side {
    pub fn of(i: &Instance) -> Self {
        Self {
            id: i.id.clone(),
            name: i.name.clone(),
            mc: i.mc_version.clone(),
            loader: i.loader.as_ref().map(|l| l.kind.as_str().to_string()),
            accepts: i.loader.iter().flat_map(|l| l.kind.compatible_mod_loaders()).map(|s| s.to_string()).collect(),
        }
    }
}

fn index_file(ctx: &App, id: &str) -> PathBuf {
    // Not `.json`: hashes in it are a cache and must not keep objects alive.
    ctx.paths.root().join("sync/index").join(format!("{id}.cache"))
}

/// `mods/` key of a mod: the project when it is known, the id of the mod otherwise.
pub fn mod_key(e: &ContentEntry) -> Option<String> {
    match (&e.origin, e.mod_ids.first()) {
        (Some(o), _) => Some(format!("{}:{}", o.provider, o.project_id)),
        (None, Some(i)) => Some(format!("id:{i}")),
        _ => None,
    }
}

/// Read the pieces an instance has of the chosen things.
pub fn read(ctx: &App, side: &Side, items: &[SyncItem]) -> Result<Units> {
    let game = ctx.paths.game_dir(&side.id);
    let covered = |k: &str| items.iter().any(|i| i.covers(k));
    let mut out = Units::new();
    if items.iter().any(|i| matches!(i, SyncItem::Options { .. })) {
        let file = game.join("options.txt");
        let at = fsx::mtime_ms(&file).unwrap_or(0);
        let mc = catalog::version(&side.mc);
        for line in Options::load(&file)?.text().lines() {
            let Some((k, raw)) = line.split_once(':') else { continue };
            let Some((key, _)) = catalog::canonical(k) else { continue };
            let unit = format!("options/{key}");
            if let Some(v) = covered(&unit).then(|| catalog::read(k, raw, mc)).flatten() {
                out.insert(unit, Val { v, size: 0, at, info: json!({ "key": k, "raw": raw }) });
            }
        }
    }
    if items.contains(&SyncItem::Servers) {
        let at = fsx::mtime_ms(&game.join("servers.dat")).unwrap_or(0);
        for (n, c) in server_list(&load_servers(&game)?).iter().enumerate().filter_map(|(n, t)| Some((n, t.as_compound()?))) {
            // Hidden entries are the history of the Direct Connect screen.
            let Some(ip) = c.str("ip").filter(|_| !c.bool("hidden").unwrap_or(false)) else { continue };
            // The icon is left out: it changes with every ping, and the game fetches it again.
            let v = json!({ "name": c.str("name").unwrap_or_default(), "ip": ip, "acceptTextures": c.bool("acceptTextures") });
            out.entry(format!("servers/{}", address(&ip))).or_insert(Val { v: v.to_string(), size: 0, at, info: json!(n) });
        }
    }
    let mut stats: BTreeMap<String, files::Stat> = BTreeMap::new();
    for root in items.iter().flat_map(SyncItem::roots).filter(|r| !r.is_empty()) {
        for s in files::walk(&game, &root)? {
            // Files that are merged piece by piece never travel as a whole.
            if covered(&format!("files/{}", s.path)) && !matches!(s.path.as_str(), "options.txt" | "servers.dat") {
                stats.insert(s.path.clone(), s);
            }
        }
    }
    if !stats.is_empty() {
        let mut index = Index::load(&index_file(ctx, &side.id));
        index.retain(|h| ctx.store.has(h));
        let list: Vec<files::Stat> = stats.values().cloned().collect();
        let (tree, unread) = index.hash(ctx, &game, &list)?;
        index.save(&index_file(ctx, &side.id))?;
        if let Some(p) = unread.first() {
            return Err(Error::conflict(format!("{p} of {} cannot be read right now", side.name))
                .hint("Close the program that is using it and try again."));
        }
        for (p, r) in tree {
            let at = stats[&p].mtime / 1_000_000;
            out.insert(
                format!("files/{p}"),
                Val { v: r.sha1, size: r.size, at, info: if r.mode == 0 { Value::Null } else { json!(r.mode) } },
            );
        }
    }
    if items.iter().any(|i| matches!(i, SyncItem::Mods { .. })) {
        for e in ContentLock::load(ctx, &side.id)?.entries.iter().filter(|e| e.kind == ContentKind::Mod) {
            let Some(unit) = mod_key(e).map(|k| format!("mods/{k}")).filter(|u| covered(u)) else { continue };
            let disk = game.join(if e.enabled { e.path.clone() } else { format!("{}{DISABLED}", e.path) });
            // The lock file may be older than what is on disk.
            if !disk.is_file() || out.contains_key(&unit) {
                continue;
            }
            if !ctx.store.has(&e.sha1) && files::keep(ctx, &disk, &e.path)?.0 != e.sha1 {
                continue;
            }
            let v = format!("{}{}", e.sha1, if e.enabled { "" } else { " off" });
            out.insert(unit, Val { v, size: e.size, at: e.added_at, info: json!({ "entry": e, "mc": side.mc, "loader": side.loader }) });
        }
    }
    Ok(out)
}

/// Same server, however its address is written.
fn address(ip: &str) -> String {
    let a = ip.trim().to_ascii_lowercase();
    let a = a.strip_suffix(":25565").unwrap_or(&a);
    a.trim_end_matches('.').to_string()
}

fn load_servers(game: &Path) -> Result<NbtFile> {
    match std::fs::read(game.join("servers.dat")) {
        Ok(b) if !b.is_empty() => {
            let f = NbtFile::parse(&b).ctx("Reading servers.dat")?;
            f.compound()?;
            Ok(f)
        }
        Ok(_) => Ok(NbtFile::new(Compound::new(), Compression::None)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(NbtFile::new(Compound::new(), Compression::None)),
        Err(e) => Err(e).ctx("Reading servers.dat"),
    }
}

fn server_list(f: &NbtFile) -> &[Tag] {
    f.compound().ok().and_then(|c| c.list("servers")).map_or(&[], |l| l.items())
}

/// What writing one piece did, or why it was left out.
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Set {
        key: String,
        raw: String,
    },
    /// Remove a setting, a server or a file.
    Clear,
    Server,
    File,
    /// Place the very same mod file.
    SameMod,
    /// Look for the version made for this instance.
    OtherMod,
    Skip(Text),
}

/// Decide how a piece gets into an instance, without touching it. `now` is what is there.
pub fn step(side: &Side, unit: &str, val: Option<&Val>, options: &Options, present: &Units) -> Step {
    let (kind, id) = unit.split_once('/').unwrap_or((unit, ""));
    let Some(val) = val else {
        return if present.contains_key(unit) { Step::Clear } else { Step::Skip(text!("sync.skip.absent", "It is not there.")) };
    };
    match kind {
        "options" => {
            let has = |k: &str| options.get(k).is_some();
            match catalog::write(id, &val.v, catalog::version(&side.mc), has, |k| options.get(k).map(str::to_string)) {
                Ok((key, raw)) => Step::Set { key, raw },
                Err(Refusal::Unknown) => {
                    Step::Skip(text!("sync.skip.unknown", "Minecraft {version} here does not have this setting.", version = side.mc))
                }
                Err(Refusal::Value) => {
                    Step::Skip(text!("sync.skip.value", "Minecraft {version} does not know this value.", version = side.mc))
                }
            }
        }
        "servers" => Step::Server,
        "files" => Step::File,
        "mods" => {
            if side.loader.is_none() {
                return Step::Skip(text!("sync.skip.noLoader", "This instance has no mod loader."));
            }
            let from = val.info["loader"].as_str().unwrap_or_default();
            if val.info["mc"] == json!(side.mc) && side.accepts.iter().any(|l| l == from) {
                Step::SameMod
            } else if val.info["entry"]["origin"].is_object() {
                Step::OtherMod
            } else {
                Step::Skip(text!("sync.skip.localMod", "Nobody knows where this mod came from, and the file is for another version."))
            }
        }
        _ => Step::Skip(text!("sync.skip.unsupported", "This version of Pumice does not know this.")),
    }
}

/// Write pieces that need no download. Everything is read once and written once per file.
pub fn write(ctx: &App, side: &Side, todo: &[(String, Option<Val>, Step)]) -> Result<()> {
    let game = ctx.paths.game_dir(&side.id);
    let file = game.join("options.txt");
    let mut options = Options::load(&file)?;
    let before = options.text();
    for (unit, _, step) in todo {
        match (step, unit.strip_prefix("options/")) {
            (Step::Set { key, raw }, _) => {
                pumice_game::tuning::options::check(key, raw)?;
                options.set(key, Some(raw));
            }
            (Step::Clear, Some(k)) => {
                let old: Vec<String> = options
                    .text()
                    .lines()
                    .filter_map(|l| l.split_once(':'))
                    .map(|(k, _)| k.to_string())
                    .filter(|x| catalog::canonical(x).is_some_and(|(c, _)| c == k))
                    .collect();
                old.iter().for_each(|k| options.set(k, None));
            }
            _ => {}
        }
    }
    if options.text() != before {
        options.save(&file)?;
    }

    let servers: Vec<(&str, Option<&Val>)> = todo
        .iter()
        .filter(|(_, _, s)| !matches!(s, Step::Skip(_)))
        .filter_map(|(u, v, _)| Some((u.strip_prefix("servers/")?, v.as_ref())))
        .collect();
    if !servers.is_empty() {
        write_servers(ctx, side, &game, servers)?;
    }

    let mut index = Index::load(&index_file(ctx, &side.id));
    let mut lock: Option<ContentLock> = None;
    for (unit, val, step) in todo {
        match (step, unit.split_once('/')) {
            (Step::File, Some((_, path))) => {
                let v = val.as_ref().ctx("No file")?;
                let s = files::place(
                    ctx,
                    &game,
                    path,
                    &FileRef { sha1: v.v.clone(), size: v.size, mode: v.info.as_u64().unwrap_or(0) as u32 },
                )?;
                index.put(&s, &v.v);
            }
            (Step::Clear, Some(("files", path))) => files::take_away(&game, path)?,
            (Step::SameMod | Step::Clear, Some(("mods", key))) => {
                let lock = match &mut lock {
                    Some(l) => l,
                    None => lock.insert(ContentLock::load(ctx, &side.id)?),
                };
                let old: Vec<ContentEntry> = lock.entries.iter().filter(|e| mod_key(e).as_deref() == Some(key)).cloned().collect();
                let disk = |e: &ContentEntry| if e.enabled { e.path.clone() } else { format!("{}{DISABLED}", e.path) };
                let new: Option<ContentEntry> = val.as_ref().map(|v| serde_json::from_value(v.info["entry"].clone())).transpose()?;
                if let Some(e) = &new {
                    files::place(ctx, &game, &disk(e), &FileRef { sha1: e.sha1.clone(), size: e.size, mode: 0 })?;
                }
                for o in old {
                    if new.as_ref().map(disk) != Some(disk(&o)) {
                        files::take_away(&game, &disk(&o))?;
                    }
                    lock.entries.retain(|e| e.path != o.path);
                }
                if let Some(e) = new {
                    lock.upsert(ContentEntry { added_at: now_ms(), from_pack: false, ..e });
                }
            }
            _ => {}
        }
    }
    index.save(&index_file(ctx, &side.id))?;
    if let Some(mut l) = lock {
        l.save(ctx, &side.id)?;
    }
    Ok(())
}

fn write_servers(ctx: &App, side: &Side, game: &Path, list: Vec<(&str, Option<&Val>)>) -> Result<()> {
    let mut f = load_servers(game)?;
    let mut tags: Vec<Tag> = server_list(&f).to_vec();
    let mut new: Vec<(i64, Compound)> = vec![];
    for (key, val) in list {
        let same = |t: &Tag| {
            t.as_compound().is_some_and(|c| !c.bool("hidden").unwrap_or(false) && c.str("ip").is_some_and(|i| address(&i) == key))
        };
        let at = tags.iter().position(same);
        let Some(val) = val else {
            if let Some(i) = at {
                tags.remove(i);
            }
            continue;
        };
        let v: Value = serde_json::from_str(&val.v)?;
        // An entry that is already there keeps its icon and any tag this launcher does not know.
        let mut c = at.and_then(|i| tags[i].as_compound().cloned()).unwrap_or_default();
        c.set("name", v["name"].as_str().unwrap_or_default());
        c.set("ip", v["ip"].as_str().unwrap_or(key));
        match v["acceptTextures"].as_bool() {
            Some(b) => c.set("acceptTextures", b),
            None => drop(c.remove("acceptTextures")),
        }
        match at {
            Some(i) => tags[i] = Tag::Compound(c),
            None => new.push((val.info.as_i64().unwrap_or(i64::MAX), c)),
        }
    }
    new.sort_by_key(|(n, _)| *n);
    tags.extend(new.into_iter().map(|(_, c)| Tag::Compound(c)));
    let list = if tags.is_empty() { List::new(TagKind::Compound) } else { List::from_items(tags)? };
    f.compound_mut()?.set("servers", list);
    f.save(&game.join("servers.dat"))?;
    ctx.events.emit(Event::ServersChanged { instance: Some(side.id.clone()) });
    Ok(())
}

/// Name and value for people.
pub fn show(unit: &str, v: &Val) -> String {
    match unit.split_once('/').map_or("", |(k, _)| k) {
        "options" => v.v.clone(),
        "servers" => serde_json::from_str::<Value>(&v.v)
            .ok()
            .and_then(|v| Some(format!("{} ({})", v["name"].as_str()?, v["ip"].as_str()?)))
            .unwrap_or_default(),
        "mods" => {
            let e = &v.info["entry"];
            format!("{}{}", e["version"].as_str().unwrap_or("?"), if e["enabled"] == false { " (off)" } else { "" })
        }
        _ => format!("{} KB", v.size.div_ceil(1024)),
    }
}

/// What the piece is called.
pub fn title(unit: &str, v: Option<&Val>) -> String {
    let (kind, id) = unit.split_once('/').unwrap_or(("", unit));
    if kind == "mods"
        && let Some(n) = v.and_then(|v| v.info["entry"]["name"].as_str())
    {
        return n.to_string();
    }
    id.to_string()
}
