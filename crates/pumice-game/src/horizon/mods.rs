//! Mods, resource packs and shader packs of an instance.
//!
//! Where files go and how they are switched is the Content API of the project (`docs/api/content.md`):
//! `horizon-mods.txt` for mods, `options.txt` for resource packs, `horizon-graphics.txt` for the shader
//! pack. Downloads, checks against the exact build and compiling are done by the project's own tool.

use super::builds::{self, Choice, LeftOut, Made};
use super::catalogue::{self, Index};
use super::{Owner, tool};
use pumice_base::prelude::*;
use pumice_base::zipx;
use std::collections::{BTreeMap, BTreeSet};

const MODS: &str = "horizon-mods.txt";
pub(super) const GRAPHICS: &str = "horizon-graphics.txt";
const OPTIONS: &str = "options.txt";
const SHADER: &str = "pickedShaderPack";
/// Mods that come as source. The older documentation puts them with the others.
const NATIVE_DIR: &str = "horizon-native-mods";
const MOD_DIR: &str = "horizon-mods";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum HorizonKind {
    #[default]
    Mod,
    Resourcepack,
    Shader,
    Modpack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum HorizonModState {
    /// It runs with the next start of the game.
    Ready,
    Off,
    /// It has to be built for the current version of the game. The next start does it.
    Waiting,
    /// It could not be built, or does not fit. The game runs without it.
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonMod {
    pub id: String,
    pub kind: HorizonKind,
    pub name: String,
    pub summary: String,
    pub authors: Vec<String>,
    pub icon: Option<String>,
    pub version: String,
    /// File relative to the game folder.
    pub file: String,
    pub enabled: bool,
    pub state: HorizonModState,
    /// Why it does not run, for people. Only with `failed`.
    pub problem: Option<Text>,
    /// What the tools said about it, for the author.
    pub details: Option<String>,
    /// It is compiled on this computer and can do anything a program can do.
    pub full_access: bool,
    /// Something else needed it.
    pub dependency: bool,
    /// It is in the catalogue, so it can be updated.
    pub listed: bool,
    /// The newest version in the catalogue, when it is another one.
    pub update: Option<String>,
    /// Page of the project, for reports to the author.
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct HorizonContent {
    pub items: Vec<HorizonMod>,
    /// The next start builds something first.
    pub needs_build: bool,
    /// A person agreed to mods with full access on this computer.
    pub trusted: bool,
}

/// `mod-browser.json`: what the tool installed.
#[derive(Debug, Default, Deserialize)]
struct Browser {
    #[serde(default)]
    entries: Vec<BrowserEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct BrowserEntry {
    project: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    number: String,
    file: String,
    #[serde(default)]
    checksum: String,
    #[serde(default)]
    dependency: bool,
}

/// The parts of `horizon-mod.toml` that matter here.
#[derive(Debug, Default, Deserialize)]
struct Manifest {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    authors: Vec<String>,
    native: Option<toml::Table>,
}

fn browser(game: &Path) -> Vec<BrowserEntry> {
    fsx::read_json_opt::<Browser>(&game.join("mod-browser.json")).ok().flatten().unwrap_or_default().entries
}

fn manifest(file: &Path) -> Option<Manifest> {
    let bytes = if file.is_dir() {
        std::fs::read(file.join("horizon-mod.toml")).ok()?
    } else {
        zipx::read_entry(&mut zipx::open(file).ok()?, "horizon-mod.toml").ok()??
    };
    toml::from_str(std::str::from_utf8(&bytes).ok()?).ok()
}

/// `key:value` files, as the game writes them.
fn read_lines(file: &Path) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.lines().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect()
}

/// Change some keys and keep every other line as it is.
pub(super) fn write_lines(file: &Path, changes: &[(String, String)]) -> Result<()> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let mut left: BTreeMap<&str, &str> = changes.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut out: Vec<String> = text
        .lines()
        .map(|l| match l.split_once(':').and_then(|(k, _)| Some((k, left.remove(k.trim())?))) {
            Some((k, v)) => format!("{k}:{v}"),
            None => l.to_string(),
        })
        .collect();
    out.extend(left.into_iter().map(|(k, v)| format!("{k}:{v}")));
    fsx::write_atomic(file, (out.join("\n") + "\n").as_bytes())
}

fn switched_on(game: &Path) -> BTreeSet<String> {
    let id = |k: String| k.strip_prefix("mod.").map(str::to_owned);
    read_lines(&game.join(MODS)).into_iter().filter(|(_, v)| v == "true").filter_map(|(k, _)| id(k)).collect()
}

fn resource_packs(game: &Path) -> Vec<String> {
    let line = read_lines(&game.join(OPTIONS)).into_iter().find(|(k, _)| k == "resourcePacks").map(|(_, v)| v);
    line.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_else(|| vec!["vanilla".into()])
}

fn shader(game: &Path) -> Option<String> {
    read_lines(&game.join(GRAPHICS)).into_iter().find(|(k, v)| k == SHADER && !v.is_empty()).map(|(_, v)| v)
}

fn sha256_file(path: &Path) -> Result<String> {
    pumice_base::net::hash_file(path, &pumice_base::net::Hash::Sha256(String::new()))
}

/// Files directly in a folder, in order.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.retain(|p| !p.file_name().unwrap_or_default().to_string_lossy().starts_with('.'));
    v.sort();
    v
}

/// Mod files with their manifests. The game reads folders too.
fn mod_files(game: &Path) -> Vec<(PathBuf, Manifest)> {
    [MOD_DIR, NATIVE_DIR]
        .iter()
        .flat_map(|d| files(&game.join(d)))
        .filter(|p| p.is_dir() || p.extension().is_some_and(|e| e == "hmod"))
        .filter_map(|p| manifest(&p).filter(|m| !m.id.is_empty()).map(|m| (p, m)))
        .collect()
}

/// Checksums of the switched-on mods that have to be compiled.
pub(super) fn native_enabled(game: &Path) -> Result<BTreeMap<String, String>> {
    let on = switched_on(game);
    if on.is_empty() {
        return Ok(BTreeMap::new());
    }
    let known: BTreeMap<String, String> =
        browser(game).into_iter().filter_map(|e| Some((e.file, e.checksum.strip_prefix("SHA-256:")?.to_ascii_lowercase()))).collect();
    let mut out = BTreeMap::new();
    for (p, m) in mod_files(game) {
        if m.native.is_none() || !on.contains(&m.id) {
            continue;
        }
        let rel = fsx::rel_str(game, &p).unwrap_or_default();
        let hash = match known.get(&rel) {
            Some(h) => h.clone(),
            None if p.is_dir() => format!("folder-{}", fsx::mtime_ms(&p.join("horizon-mod.toml")).unwrap_or_default()),
            None => sha256_file(&p)?,
        };
        out.insert(m.id, hash);
    }
    Ok(out)
}

/// Every one of these mods is in the compiled game, or known not to work with this build.
pub(super) fn up_to_date(ctx: &Ctx, c: &Choice, native: &BTreeMap<String, String>) -> bool {
    let made = c.made.as_ref().filter(|m| builds::builds_dir(ctx).join(&m.folder).join(".installed").is_file());
    let failed = |id: &str, sha: &str| c.left_out.get(id).is_some_and(|l| l.sha256 == sha);
    native.iter().all(|(id, sha)| made.is_some_and(|m| m.mods.get(id) == Some(sha)) || failed(id, sha))
}

/// `native-mods.json` of a compiled game.
#[derive(Debug, Default, Deserialize)]
struct Compiled {
    #[serde(default)]
    mods: Vec<CompiledMod>,
    #[serde(default)]
    left_out: Vec<Value>,
}

#[derive(Debug, Deserialize)]
struct CompiledMod {
    id: String,
    sha256: Option<String>,
}

/// Compile the mods that need it for a build. Mods that fail are left out and explained, so that the
/// game always starts. `insist` accepts that worlds lose the things of a mod, after a backup of them.
pub(super) async fn compile(
    ctx: &Ctx,
    game: &Path,
    build: &str,
    native: &BTreeMap<String, String>,
    insist: bool,
    task: &TaskCtx,
) -> Result<(Option<Made>, BTreeMap<String, LeftOut>)> {
    if !trusted(ctx) {
        return Err(no_trust());
    }
    let tool = tool::open(ctx, false, task).await?;
    builds::link_prepared(ctx, build)?;
    builds::select(&tool, game, build, task).await?;
    task.stage(text!("horizon.stage.build", "Building your mods for this computer. The first time takes some minutes"));
    let mut args = vec!["native-build", "--instance", "horizon", "--version", build, "--trust-native-code"];
    if insist {
        args.push("--back-up-worlds");
    }
    task.total(100, pumice_base::tasks::Unit::None);
    let mut at = 0;
    let said = tool
        .run(game, &args, task, |l| {
            tracing::debug!("building mods: {l}");
            if let Some((percent, stage)) = step(l) {
                if let Some(s) = stage {
                    task.stage(s);
                }
                task.advance(u64::from(percent.saturating_sub(at)));
                at = at.max(percent);
            }
        })
        .await;
    let all_failed = |why: &str| -> BTreeMap<String, LeftOut> {
        native.iter().map(|(id, sha)| (id.clone(), LeftOut { sha256: sha.clone(), code: String::new(), why: why.into() })).collect()
    };
    match said {
        Ok(_) => {}
        Err(e) if e.is_cancelled() || is_passing(&e.message) => return Err(e),
        // Nothing could be built. The reason belongs to all of them.
        Err(e) => return Ok((None, all_failed(&e.message))),
    }
    let list = tool.json(game, &["instance", "list"], task).await?;
    let folder = list.as_array().into_iter().flatten().find(|i| i["id"] == "horizon").and_then(|i| i["version"].as_str());
    let folder = folder.filter(|f| f.starts_with("native-")).ctx("The mods were built, but the result was not found")?.to_string();
    let record: Compiled = fsx::read_json(&fsx::safe_join(&builds::builds_dir(ctx), &folder)?.join("native-mods.json"))?;
    let left = record
        .left_out
        .iter()
        .filter_map(|v| {
            let id = v["id"].as_str()?;
            let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
            Some((id.to_string(), LeftOut { sha256: native.get(id)?.clone(), code: text("why"), why: text("with") }))
        })
        .collect::<BTreeMap<_, _>>();
    let mods = record
        .mods
        .into_iter()
        .filter_map(|m| {
            // The key is our own checksum, which is what the next start compares.
            let ours = native.get(&m.id)?.clone();
            tracing::debug!("built {} {:?}", m.id, m.sha256);
            Some((m.id, ours))
        })
        .collect();
    Ok((Some(Made { folder, mods }), left))
}

/// Failures of the moment. The mods are not to blame, and the next start tries again.
fn is_passing(message: &str) -> bool {
    let m = message.to_ascii_lowercase();
    ["no connection", "offline", "timed out", "answered 5", "connection", "space on", "disk", "another build"].iter().any(|w| m.contains(w))
}

/// What a line of the tool means for a player: how far in percent, and what is happening.
fn step(line: &str) -> Option<(u32, Option<Text>)> {
    let line = line.trim();
    if line.starts_with("Downloading Rust ") {
        let done = line.ends_with("100%");
        return Some((
            if done { 25 } else { 2 },
            Some(text!("horizon.stage.compiler", "Getting the builder. Only the first time, some minutes")),
        ));
    }
    if line.starts_with("Getting the mod tools") {
        return Some((30, Some(text!("horizon.stage.modTools", "Getting what your mods need for this version of the game"))));
    }
    if let Some(rest) = line.strip_prefix("Compiling ")
        && let Some((name, count)) = rest.split_once(" (")
        && let Some((n, of)) = count.trim_end_matches(')').split_once(" of ")
        && let (Ok(n), Ok(of)) = (n.parse::<u32>(), of.parse::<u32>())
    {
        let percent = 45 + 45 * n.saturating_sub(1).min(of) / of.max(1);
        return Some((
            percent,
            Some(text!("horizon.stage.mod", "Building {name} for this computer ({n} of {total})", name = name, n = n, total = of)),
        ));
    }
    let percent = match line {
        l if l.starts_with("Checking ") => 32,
        "Applying the mixins" => 80,
        l if l.starts_with("Compiling the mods") => 40,
        "Installing the build" => 92,
        l if l.starts_with("Your mods are built") => 100,
        _ => return None,
    };
    Some((percent, None))
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Consent {
    /// Moment when a person agreed to mods with full access.
    full_access: Option<i64>,
}

fn consent_file(ctx: &Ctx) -> PathBuf {
    super::root(ctx).join("consent.json")
}

pub(super) fn trusted(ctx: &Ctx) -> bool {
    fsx::read_json_opt::<Consent>(&consent_file(ctx)).ok().flatten().unwrap_or_default().full_access.is_some()
}

pub(super) fn set_trusted(ctx: &Ctx, yes: bool) -> Result<()> {
    fsx::write_json(&consent_file(ctx), &Consent { full_access: yes.then(now_ms) })
}

fn no_trust() -> Error {
    Error::new(ErrorCode::PermissionDenied, "This mod has full access to your computer, and you have not agreed to that yet")
        .key("error.horizon.trust")
        .hint("Look at the mod in the catalogue and confirm that you trust it.")
}

/// Everything installed, with what is wrong with it.
pub(super) fn list(ctx: &Ctx, inst: &Instance, index: Option<&Index>) -> Result<HorizonContent> {
    let game = ctx.paths.game_dir(&inst.id);
    let choice = builds::choice(inst);
    let known: BTreeMap<String, BrowserEntry> = browser(&game).into_iter().map(|e| (e.file.clone(), e)).collect();
    let on = switched_on(&game);
    let native = native_enabled(&game)?;
    let needs_build = !native.is_empty() && (choice.build.is_none() || !up_to_date(ctx, &choice, &native));
    let made = |id: &str| choice.made.as_ref().and_then(|m| m.mods.get(id));
    let mut items = vec![];
    for (path, m) in mod_files(&game) {
        let file = fsx::rel_str(&game, &path).unwrap_or_default();
        let entry = known.get(&file);
        let project = index.and_then(|i| i.project(entry.map_or(m.id.as_str(), |e| &e.project)));
        let enabled = on.contains(&m.id);
        let failed = native.get(&m.id).and_then(|sha| choice.left_out.get(&m.id).filter(|l| l.sha256 == *sha));
        let revoked = index.and_then(|i| i.revoked(&m.id, entry.map(|e| e.checksum.as_str())));
        let state = match (enabled, failed, native.get(&m.id)) {
            (false, ..) => HorizonModState::Off,
            (_, Some(_), _) => HorizonModState::Failed,
            (_, None, Some(sha)) if made(&m.id) != Some(sha) => HorizonModState::Waiting,
            _ => HorizonModState::Ready,
        };
        items.push(HorizonMod {
            kind: HorizonKind::Mod,
            name: project.map(|p| p.name.clone()).unwrap_or(if m.name.is_empty() { m.id.clone() } else { m.name }),
            summary: project.map(|p| p.summary.clone()).unwrap_or(m.description),
            authors: project.map(|p| p.authors.clone()).unwrap_or(m.authors),
            icon: project.and_then(|p| p.icon.clone()),
            problem: revoked
                .map(|why| text!("horizon.mod.revoked", "It was taken out of the catalogue: {why}", why = why))
                .or_else(|| failed.map(explain)),
            details: failed.map(|l| l.why.clone()).filter(|w| !w.is_empty()),
            full_access: m.native.is_some(),
            dependency: entry.is_some_and(|e| e.dependency),
            listed: project.is_some() && entry.is_some(),
            update: entry.and_then(|e| project.and_then(|p| p.newer_than(&e.number))),
            source: project.map(|p| p.source.clone()),
            version: m.version,
            id: m.id,
            file,
            enabled,
            state,
        });
    }
    let packs = resource_packs(&game);
    let picked = shader(&game);
    for (dir, kind) in [("resourcepacks", HorizonKind::Resourcepack), ("shaderpacks", HorizonKind::Shader)] {
        for path in files(&game.join(dir)) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            // A pack's settings are in a text file next to it.
            if name.ends_with(".txt") {
                continue;
            }
            let file = format!("{dir}/{name}");
            let entry = known.get(&file);
            let project = entry.and_then(|e| index?.project(&e.project));
            let enabled = match kind {
                HorizonKind::Shader => picked.as_deref() == Some(&name),
                _ => packs.iter().any(|p| p.strip_prefix("file/") == Some(&name)),
            };
            let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            items.push(HorizonMod {
                id: entry.map_or_else(|| name.clone(), |e| e.project.clone()),
                kind,
                name: project.map(|p| p.name.clone()).or_else(|| entry.map(|e| e.title.clone())).filter(|n| !n.is_empty()).unwrap_or(stem),
                summary: project.map(|p| p.summary.clone()).unwrap_or_default(),
                authors: project.map(|p| p.authors.clone()).unwrap_or_default(),
                icon: project.and_then(|p| p.icon.clone()),
                version: entry.map(|e| e.number.clone()).unwrap_or_default(),
                file,
                enabled,
                state: if enabled { HorizonModState::Ready } else { HorizonModState::Off },
                problem: None,
                details: None,
                full_access: false,
                dependency: entry.is_some_and(|e| e.dependency),
                listed: project.is_some(),
                update: entry.and_then(|e| project.and_then(|p| p.newer_than(&e.number))),
                source: project.map(|p| p.source.clone()),
            });
        }
    }
    items.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(HorizonContent { items, needs_build, trusted: trusted(ctx) })
}

/// The reasons of the tool in one plain sentence.
fn explain(l: &LeftOut) -> Text {
    let w = l.why.to_ascii_lowercase();
    match l.code.as_str() {
        "clash" => return text!("horizon.problem.clash", "It does not work together with {other}. Switch one of them off.", other = l.why),
        "needs" => return text!("horizon.problem.needs", "It needs {other}, which does not work right now.", other = l.why),
        "newer" => return text!("horizon.problem.newer", "It was made for a newer version of the game. It works again after the update."),
        "unfit" | "other-version" => {
            return text!("horizon.problem.fit", "It is not ready for this version of the game yet. Its author has to update it.");
        }
        _ => {}
    }
    if ["linker", "xcode", "compiler is missing", "headers"].iter().any(|k| w.contains(k)) {
        return text!("horizon.problem.system", "Your computer is missing a program that building mods needs.");
    }
    text!("horizon.problem.build", "It could not be built. That is a fault of the mod, not of your computer.")
}

/// Switch things on or off. The game must not run: it writes these files itself.
pub(super) fn toggle(game: &Path, file: &str, on: bool) -> Result<()> {
    let path = fsx::safe_join(game, file)?;
    if !path.exists() {
        return Err(Error::not_found("This file is no longer in the instance"));
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    match file.split('/').next() {
        Some("resourcepacks") => {
            let mut packs = resource_packs(game);
            let own = format!("file/{name}");
            packs.retain(|p| *p != own);
            if on {
                packs.push(own);
            }
            write_lines(&game.join(OPTIONS), &[("resourcePacks".into(), serde_json::to_string(&packs)?)])
        }
        Some("shaderpacks") => {
            if !on && shader(game).as_deref() != Some(&name) {
                return Ok(());
            }
            write_lines(&game.join(GRAPHICS), &[(SHADER.into(), if on { name } else { String::new() })])
        }
        Some(MOD_DIR | NATIVE_DIR) => {
            let id = manifest(&path).map(|m| m.id).filter(|i| !i.is_empty()).ctx("This is not a mod of Rust Edition")?;
            write_lines(&game.join(MODS), &[(format!("mod.{id}"), on.to_string())])
        }
        _ => Err(Error::invalid("This is not a mod of Rust Edition")),
    }
}

/// Take a file out. What the tool installed is removed by the tool, which also keeps its list right.
pub(super) async fn remove(ctx: &Ctx, inst: &Instance, file: &str, task: &TaskCtx) -> Result<()> {
    let game = ctx.paths.game_dir(&inst.id);
    if !["resourcepacks/", "shaderpacks/", "horizon-mods/", "horizon-native-mods/"].iter().any(|d| file.starts_with(d)) {
        return Err(Error::invalid("This is not a mod of Rust Edition"));
    }
    let path = fsx::safe_join(&game, file)?;
    if path.exists() {
        toggle(&game, file, false)?;
    }
    if let Some(e) = browser(&game).into_iter().find(|e| e.file == file) {
        let tool = tool::open(ctx, false, task).await?;
        tool.run(&game, &["mods", "remove", &e.project], task, |_| {}).await?;
    }
    if path.exists() {
        fsx::blocking(move || fsx::trash(&path)).await?;
    }
    Ok(())
}

/// Why the tool did not install something, as an error for people.
// i18n-texts
fn refused(name: &str, e: Error) -> Error {
    if e.code != ErrorCode::External {
        return e;
    }
    let m = e.message.to_ascii_lowercase();
    // What the tool said stays where someone who looks for it finds it.
    let because = |text: String| Error::unsupported(text).details(json!({ "said": e.message }));
    if m.contains("couldn't check") || is_passing(&m) {
        return Error::new(ErrorCode::Network, format!("{name} could not be downloaded"))
            .hint("Check your internet connection and try again.");
    }
    if m.contains("none of the newest") || m.contains("fit") || m.contains("made for") {
        return because(format!("{name} is not ready for this version of Rust Edition yet"))
            .hint("Its author has to update it. Look again in some days.");
    }
    because(format!("{name} could not be added")).hint("Try again later, or tell its author.")
}

/// Add projects of the catalogue, with what they need, switched on and compiled.
pub(super) async fn add(ctx: &Ctx, inst: &Instance, own: Owner, ids: &[String], task: &TaskCtx) -> Result<HorizonContent> {
    let index = catalogue::index(ctx, &task.phase(0.0, 0.05)).await?;
    let mut wanted = vec![];
    for id in ids {
        let p = index.project(id).ok_or_else(|| Error::not_found("This is not in the catalogue of Rust Edition"))?;
        if p.kind() == Some(HorizonKind::Modpack) {
            return Err(Error::invalid("A modpack becomes an instance of its own"));
        }
        if p.full_access() && !trusted(ctx) {
            return Err(no_trust());
        }
        wanted.push(p);
    }
    // The checks depend on the exact build, so it has to be there first.
    let choice = builds::ready(ctx, inst, own, builds::Move::Stay, &task.phase(0.05, 0.4)).await?;
    let build = choice.build.clone().ctx("The installation did not finish")?;
    let game = ctx.paths.game_dir(&inst.id);
    let before = browser(&game);
    let mut failures: Vec<Error> = vec![];
    {
        let tool = tool::open(ctx, false, &task.phase(0.4, 0.42)).await?;
        builds::select(&tool, &game, &build, task).await?;
        let part = task.phase(0.42, 0.6);
        part.total(wanted.len() as u64, pumice_base::tasks::Unit::Items);
        for p in &wanted {
            task.stage(text!("horizon.stage.get", "Getting {name}", name = p.name));
            match tool.run(&game, &["mods", "install", "--source", "horizon", &p.id], task, |_| {}).await {
                Ok(_) => {}
                Err(e) if e.is_cancelled() => return Err(e),
                Err(e) => failures.push(refused(&p.name, e)),
            }
            part.advance(1);
        }
    }
    let after = browser(&game);
    for e in after.iter().filter(|e| !before.iter().any(|b| b.file == e.file && b.checksum == e.checksum)) {
        // Mods are on already. A pack is installed to be seen, too.
        if e.file.starts_with("resourcepacks/") || e.file.starts_with("shaderpacks/") {
            toggle(&game, &e.file, true)?;
        }
    }
    ctx.events.emit(Event::ContentChanged { instance: inst.id.clone() });
    if failures.len() == wanted.len()
        && let Some(e) = failures.pop()
    {
        return Err(e);
    }
    let inst = ctx.instances.get(&inst.id)?;
    builds::ready(ctx, &inst, own, builds::Move::Stay, &task.phase(0.6, 1.0)).await?;
    if let Some(e) = failures.pop() {
        return Err(e);
    }
    list(ctx, &*ctx.instances.get(&inst.id)?, Some(&index))
}

/// Take newer versions of what came from the catalogue, then build what needs it.
pub(super) async fn update(ctx: &Ctx, inst: &Instance, own: Owner, ids: &[String], task: &TaskCtx) -> Result<HorizonContent> {
    let index = catalogue::index(ctx, &task.phase(0.0, 0.05)).await?;
    let choice = builds::ready(ctx, inst, own, builds::Move::Stay, &task.phase(0.05, 0.3)).await?;
    let build = choice.build.clone().ctx("The installation did not finish")?;
    let game = ctx.paths.game_dir(&inst.id);
    let entries: Vec<_> = browser(&game).into_iter().filter(|e| ids.is_empty() || ids.contains(&e.project)).collect();
    let on = switched_on(&game);
    let packs: Vec<_> = list(ctx, inst, Some(&index))?.items.into_iter().filter(|i| i.kind != HorizonKind::Mod && i.enabled).collect();
    {
        let tool = tool::open(ctx, false, task).await?;
        builds::select(&tool, &game, &build, task).await?;
        let part = task.phase(0.3, 0.6);
        part.total(entries.len() as u64, pumice_base::tasks::Unit::Items);
        for e in &entries {
            if index.project(&e.project).and_then(|p| p.newer_than(&e.number)).is_some() {
                task.stage(text!("horizon.stage.get", "Getting {name}", name = e.title));
                match tool.run(&game, &["mods", "update", &e.project], task, |_| {}).await {
                    Ok(_) => {}
                    Err(x) if x.is_cancelled() => return Err(x),
                    // One that cannot be updated keeps its version and does not stop the others.
                    Err(x) => tracing::warn!("{} was not updated: {x}", e.project),
                }
            }
            part.advance(1);
        }
    }
    // An update keeps what was off, off, and what was on, on.
    for e in browser(&game) {
        let was_on = packs.iter().any(|p| p.id == e.project);
        if was_on {
            toggle(&game, &e.file, true)?;
        } else if e.file.starts_with(MOD_DIR) || e.file.starts_with(NATIVE_DIR) {
            let known = entries.iter().any(|x| x.project == e.project);
            if known && !on.contains(&e.project) {
                toggle(&game, &e.file, false)?;
            }
        }
    }
    let inst = ctx.instances.get(&inst.id)?;
    builds::ready(ctx, &inst, own, builds::Move::Stay, &task.phase(0.6, 1.0)).await?;
    list(ctx, &*ctx.instances.get(&inst.id)?, Some(&index))
}

/// Forget earlier failures and build again.
pub(super) async fn rebuild(ctx: &Ctx, inst: &Instance, own: Owner, task: &TaskCtx) -> Result<HorizonContent> {
    builds::set_choice(ctx, &inst.id, |c| c.left_out.clear())?;
    let inst = ctx.instances.get(&inst.id)?;
    builds::ready(ctx, &inst, own, builds::Move::Stay, task).await?;
    let index = catalogue::index(ctx, &TaskCtx::silent()).await.ok();
    list(ctx, &*ctx.instances.get(&inst.id)?, index.as_deref())
}

/// The mods and settings of a modpack, in the game folder of a new instance.
pub(super) async fn unpack(ctx: &Ctx, inst: &Instance, pack: &str, build: &str, task: &TaskCtx) -> Result<()> {
    let game = ctx.paths.game_dir(&inst.id);
    {
        let tool = tool::open(ctx, false, task).await?;
        builds::select(&tool, &game, build, task).await?;
        tool.run(&game, &["mods", "install", "--source", "horizon", pack], task, |_| {}).await?;
    }
    // The tool makes a profile of its own inside the game folder. Here the instance is the profile.
    fsx::blocking(move || {
        let packs = game.join("horizon-packs");
        let home = files(&packs).into_iter().map(|p| p.join("home")).find(|p| p.is_dir()).ctx("The modpack is empty")?;
        fsx::copy_dir(&home, &game)?;
        fsx::remove_all(&packs)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hmod(path: &Path, toml: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut z = zipx::Writer::create(path).unwrap();
        z.add_bytes("horizon-mod.toml", toml.as_bytes()).unwrap();
        z.finish().unwrap();
    }

    fn setup() -> (tempfile::TempDir, Ctx, Arc<Instance>, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(d.path());
        let mut i = Instance::new("h".into(), "H".into(), "26.4.1".into(), None);
        i.game = pumice_base::instance::GameKind::Horizon;
        let i = ctx.instances.create(i).unwrap();
        let game = ctx.paths.game_dir("h");
        hmod(&game.join("horizon-mods/zoom.hmod"), "id = \"zoom\"\nname = \"Zoom\"\nversion = \"1\"");
        hmod(&game.join("horizon-native-mods/big.hmod"), "id = \"big\"\nversion = \"2\"\n[native]\nhorizon = \"ab\"");
        std::fs::create_dir_all(game.join("resourcepacks")).unwrap();
        std::fs::write(game.join("resourcepacks/Nice.zip"), "x").unwrap();
        std::fs::create_dir_all(game.join("shaderpacks")).unwrap();
        std::fs::write(game.join("shaderpacks/Sun.hshader"), "x").unwrap();
        std::fs::write(game.join("shaderpacks/Sun.hshader.txt"), "a:b").unwrap();
        (d, ctx, i, game)
    }

    #[test]
    fn switching_keeps_every_other_line() {
        let (_d, ctx, i, game) = setup();
        std::fs::write(game.join("options.txt"), "fov:0.5\nresourcePacks:[\"vanilla\"]\nlang:es_es\n").unwrap();
        std::fs::write(game.join("horizon-graphics.txt"), "gpuCulling:auto\n").unwrap();
        for f in ["horizon-mods/zoom.hmod", "resourcepacks/Nice.zip", "shaderpacks/Sun.hshader"] {
            toggle(&game, f, true).unwrap();
        }
        let read = |f: &str| std::fs::read_to_string(game.join(f)).unwrap();
        assert_eq!(read("options.txt"), "fov:0.5\nresourcePacks:[\"vanilla\",\"file/Nice.zip\"]\nlang:es_es\n");
        assert_eq!(read("horizon-graphics.txt"), "gpuCulling:auto\npickedShaderPack:Sun.hshader\n");
        assert_eq!(read("horizon-mods.txt"), "mod.zoom:true\n");
        let l = list(&ctx, &i, None).unwrap();
        assert_eq!(l.items.len(), 4, "a settings file is not a pack: {l:?}");
        assert_eq!(l.items.iter().filter(|x| x.enabled).count(), 3);
        for f in ["horizon-mods/zoom.hmod", "resourcepacks/Nice.zip", "shaderpacks/Sun.hshader"] {
            toggle(&game, f, false).unwrap();
        }
        assert!(list(&ctx, &i, None).unwrap().items.iter().all(|x| !x.enabled));
        assert!(toggle(&game, "../instance.json", true).is_err());
        assert!(toggle(&game, "saves", true).is_err());
    }

    #[test]
    fn mods_with_full_access_wait_until_they_are_built() {
        let (_d, ctx, i, game) = setup();
        assert!(native_enabled(&game).unwrap().is_empty());
        toggle(&game, "horizon-native-mods/big.hmod", true).unwrap();
        let native = native_enabled(&game).unwrap();
        assert_eq!(native.keys().collect::<Vec<_>>(), ["big"]);
        let state = |i: &Instance| list(&ctx, i, None).unwrap().items.into_iter().find(|m| m.id == "big").unwrap();
        assert!(state(&i).full_access && state(&i).state == HorizonModState::Waiting);

        let folder = builds::builds_dir(&ctx).join("native-1");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(".installed"), "").unwrap();
        let made = Made { folder: "native-1".into(), mods: native.clone() };
        builds::set_choice(&ctx, "h", |c| (c.build, c.made) = (Some("nightly-2026-12-25-0342a42".into()), Some(made))).unwrap();
        let i = ctx.instances.get("h").unwrap();
        assert_eq!(state(&i).state, HorizonModState::Ready);
        assert!(!list(&ctx, &i, None).unwrap().needs_build);

        // Another file with the same id is another mod.
        hmod(&game.join("horizon-native-mods/big.hmod"), "id = \"big\"\nversion = \"3\"\n[native]\nhorizon = \"ab\"");
        assert_eq!(state(&i).state, HorizonModState::Waiting);
        let sha = native_enabled(&game).unwrap()["big"].clone();
        builds::set_choice(&ctx, "h", |c| {
            c.left_out.insert("big".into(), LeftOut { sha256: sha, code: "unfit".into(), why: "It doesn't fit".into() });
        })
        .unwrap();
        let m = state(&ctx.instances.get("h").unwrap());
        assert_eq!((m.state, m.problem.unwrap().key.as_str()), (HorizonModState::Failed, "horizon.problem.fit"));
    }

    #[test]
    fn progress_in_words_for_players() {
        assert_eq!(step("Downloading Rust 1.99.1 (once): 0%").unwrap().0, 2);
        assert_eq!(step("Downloading Rust 1.99.1 (once): 100%").unwrap().0, 25);
        let (p, s) = step("Compiling bridgingmod (2 of 3)").unwrap();
        assert_eq!((p, s.unwrap().args["name"].as_str()), (60, Some("bridgingmod")));
        assert_eq!(step("Your mods are built (took 60 s).").unwrap().0, 100);
        assert!(step("something new").is_none());
    }
}
