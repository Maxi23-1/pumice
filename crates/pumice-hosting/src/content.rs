//! Plugins and mods of a server.

use crate::model::{Extends, Server, Software};
use crate::{live, process, software, store};
use pumice_base::content::{ContentEntry, ContentKind, DISABLED, Origin};
use pumice_base::prelude::*;
use pumice_base::store::sha1_file;
use pumice_content::model::Version;
use pumice_content::modfile::{self, ModFile};
use pumice_content::source::{self, SortBy, UpdateQuery, VersionQuery};
use pumice_content::{scan, search};
use std::collections::{HashSet, VecDeque};

fn folder(s: &Server) -> Result<(&'static str, ContentKind)> {
    s.software.content_folder().zip(software::content_kind(s.software)).ok_or_else(|| {
        Error::unsupported("This server takes neither plugins nor mods")
            .key("error.hosting.noContent")
            .hint("Switch it to Paper for plugins, or to Fabric for mods. The world stays.")
    })
}

fn disk_path(dir: &Path, e: &ContentEntry) -> Result<PathBuf> {
    fsx::safe_join(dir, &if e.enabled { e.path.clone() } else { format!("{}{DISABLED}", e.path) })
}

/// Refuse a jar that cannot work here, and say what it is instead.
pub fn check_jar(s: Software, file: &str, m: &ModFile) -> Result<()> {
    let loaders = m.loaders();
    if loaders.iter().any(|l| s.reads(l)) {
        return Ok(());
    }
    let is = |names: &[&str]| loaders.iter().any(|l| names.contains(&l.as_str()));
    let name = |l: &str| match l {
        "neoforge" => "NeoForge".to_string(),
        other => other[..1].to_uppercase() + &other[1..],
    };
    // i18n-texts
    let e = |message: String, hint: &str| {
        Err(Error::unsupported(message).key("error.hosting.wrongJar").hint(hint).details(json!({ "file": file, "loaders": loaders })))
    };
    if loaders.is_empty() {
        return e(format!("{file} is neither a plugin nor a mod"), "Pick a .jar file made for servers.");
    }
    if is(&["bungeecord", "velocity"]) && !is(&["bukkit", "paper"]) {
        return e(format!("{file} is a plugin for proxies, which connect several servers"), "It does nothing on a single server.");
    }
    let plugin = is(&["bukkit", "paper"]);
    match (s.extends(), plugin) {
        (Extends::Plugins, false) => e(
            format!("{file} is a {} mod, and {} takes plugins", name(&loaders[0]), s.name()),
            "Look for a plugin that does the same, or make a server for mods.",
        ),
        (Extends::Mods, true) => {
            e(format!("{file} is a plugin, and {} takes mods", s.name()), "Look for a mod that does the same, or make a Paper server.")
        }
        (Extends::Plugins, true) => e(format!("{file} only works on Paper"), "Switch the server to Paper. It runs Spigot plugins too."),
        (Extends::Mods, false) => e(
            format!("{file} is made for {}, not for {}", loaders.iter().map(|l| name(l)).collect::<Vec<_>>().join(" and "), s.name()),
            "Download the version for this loader.",
        ),
        (Extends::Nothing, _) => e(
            "The original server takes neither plugins nor mods".into(),
            "Switch it to Paper for plugins, or to Fabric for mods. The world stays.",
        ),
    }
}

/// What is really in the folder, with what we know about each file. The record is corrected.
pub async fn list(ctx: &Ctx, s: &Server) -> Result<Vec<ContentEntry>> {
    let Ok((folder, kind)) = folder(s) else { return Ok(vec![]) };
    let (c, s) = (ctx.clone(), s.clone());
    fsx::blocking(move || {
        let mut found = vec![];
        for e in std::fs::read_dir(store::dir(&c, &s.id).join(folder)).into_iter().flatten().flatten() {
            let Ok(name) = e.file_name().into_string() else { continue };
            let (base, enabled) = name.strip_suffix(DISABLED).map_or((name.as_str(), true), |n| (n, false));
            if !base.to_ascii_lowercase().ends_with(".jar") || !e.path().is_file() {
                continue;
            }
            let path = format!("{folder}/{base}");
            let size = e.metadata()?.len();
            let entry = match s.content.iter().find(|k| k.path == path && k.size == size) {
                Some(k) => ContentEntry { enabled, ..k.clone() },
                None => ContentEntry { enabled, ..describe(&s, &path, kind, &e.path())? },
            };
            found.push(entry);
        }
        found.sort_by_key(|e| e.name.to_lowercase());
        if found != s.content {
            store::update(&c, &s.id, |r| r.content = found.clone())?;
        }
        Ok(found)
    })
    .await
}

fn describe(s: &Server, path: &str, kind: ContentKind, disk: &Path) -> Result<ContentEntry> {
    let meta = modfile::inspect(disk).ok();
    let mut e = scan::entry_from(path, kind, meta.as_ref(), s.software.loader().map(|l| l.as_str()));
    (e.sha1, e.size) = sha1_file(disk)?;
    Ok(e)
}

// ---------------------------------------------------------------- search

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerSearchParams {
    pub server: String,
    #[serde(default)]
    pub query: String,
    /// All of these.
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub sort: SortBy,
    /// `next` of the previous answer, to continue it.
    #[serde(default)]
    pub cursor: Option<String>,
    /// 1 to 50. 20 when left out.
    #[serde(default)]
    pub limit: Option<u32>,
}

/// Every catalogue the user did not switch off, only what runs on this server and version.
pub async fn search(ctx: &Ctx, p: ServerSearchParams) -> Result<search::SearchResult> {
    let s = store::find(ctx, &p.server)?;
    let (_, kind) = folder(&s)?;
    let mut q = json!({
        "query": p.query, "kind": kind, "providers": ["modrinth", "hangar", "spigot", "curseforge"], "gameVersions": [s.mc_version],
        "loaders": s.software.content_loaders(&s.mc_version), "categories": p.categories, "sort": p.sort,
        "cursor": p.cursor, "limit": p.limit.unwrap_or(20),
    });
    if kind == ContentKind::Mod {
        q["providers"] = json!(["modrinth", "curseforge"]);
        q["environment"] = json!("server");
    }
    let on: Vec<String> = source::active(ctx).iter().map(|s| s.id().to_string()).collect();
    if let Some(list) = q["providers"].as_array_mut() {
        list.retain(|p| on.iter().any(|o| p == o));
    }
    let mut r = search::search(ctx, serde_json::from_value(q)?).await?;
    for h in &mut r.hits {
        h.installed = search::find_installed(&s.content, h);
    }
    Ok(r)
}

// ---------------------------------------------------------------- install

#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerPick {
    /// A content source, for example `modrinth`, `hangar` or `spigot`.
    pub provider: String,
    pub project_id: String,
    /// Left out: the newest one for this server.
    #[serde(default)]
    pub version_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MissingDependency {
    pub name: String,
    /// The one that needs it.
    pub needed_by: String,
    /// Where to get it by hand.
    pub url: Option<String>,
}

/// Result of the tasks that install or update.
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerContentChange {
    pub installed: Vec<ContentEntry>,
    /// Needed, but not available for this server.
    pub missing: Vec<MissingDependency>,
    /// The server has to be restarted to notice.
    pub restart_needed: bool,
}

struct Planned {
    version: Version,
    title: Option<String>,
    dependency: bool,
    /// Path of the installed file it takes the place of.
    replaces: Option<String>,
}

fn version_query(s: &Server) -> VersionQuery {
    VersionQuery { game_versions: vec![s.mc_version.clone()], loaders: s.software.content_loaders(&s.mc_version) }
}

/// Best loader first, then the most finished, then the newest.
fn choose(s: &Server, list: Vec<Version>) -> Option<Version> {
    let wanted = s.software.content_loaders(&s.mc_version);
    let rank = |v: &Version| wanted.iter().position(|l| v.loaders.contains(l)).unwrap_or(usize::MAX);
    // For plugins the tags overlap and mean the same file; the newest one is what people want.
    if s.software.extends() == Extends::Plugins {
        return source::best(list);
    }
    let first = list.iter().map(rank).min()?;
    source::best(list.into_iter().filter(|v| rank(v) == first).collect())
}

async fn plan(
    ctx: &Ctx,
    s: &Server,
    have: &[ContentEntry],
    picks: Vec<ServerPick>,
    task: &TaskCtx,
) -> Result<(Vec<Planned>, Vec<MissingDependency>)> {
    let q = version_query(s);
    let mut queue: VecDeque<(ServerPick, Option<String>)> = picks.into_iter().map(|p| (p, None)).collect();
    let (mut out, mut missing): (Vec<Planned>, Vec<MissingDependency>) = (vec![], vec![]);
    let mut seen = HashSet::new();
    while let Some((p, needed_by)) = queue.pop_front() {
        task.check()?;
        if !p.project_id.is_empty() && !seen.insert((p.provider.clone(), p.project_id.clone())) {
            continue;
        }
        let src = source::get(ctx, &p.provider)?;
        let found = match &p.version_id {
            Some(v) => src.exact(ctx, &[(p.project_id.clone(), v.clone())]).await?.into_iter().next(),
            None => choose(s, src.versions(ctx, &p.project_id, &q).await?),
        };
        let title = match src.cards(ctx, std::slice::from_ref(&p.project_id)).await {
            Ok(c) if !p.project_id.is_empty() => c.into_iter().next().map(|c| c.title),
            _ => None,
        };
        let Some(version) = found else {
            let name = title.unwrap_or(p.project_id);
            match needed_by {
                Some(needed_by) => missing.push(MissingDependency { name, needed_by, url: None }),
                None => {
                    return Err(Error::not_found(format!("{name} has no version for {} {}", s.software.name(), s.mc_version))
                        .key("error.hosting.noVersion")
                        .hint("Look for something similar, or wait until its author updates it."));
                }
            }
            continue;
        };
        if needed_by.is_some() && !seen.insert((version.provider.clone(), format!("version {}", version.id))) {
            continue;
        }
        if !version.loaders.is_empty() && !version.loaders.iter().any(|l| q.loaders.contains(l)) {
            return Err(Error::unsupported(format!(
                "{} is made for {}, not for {}",
                version.name,
                version.loaders.join(", "),
                s.software.name()
            ))
            .key("error.hosting.wrongJar"));
        }
        let label = title.clone().unwrap_or_else(|| version.name.clone());
        for d in version.requires() {
            let name = d.name.clone().or(d.project_id.clone()).unwrap_or_default();
            let present = have.iter().filter(|e| e.enabled).any(|e| {
                let same = d.project_id.is_some()
                    && e.origin.as_ref().is_some_and(|o| o.provider == version.provider && Some(&o.project_id) == d.project_id.as_ref());
                let named = |n: &str| !name.is_empty() && pumice_content::model::squash(n) == pumice_content::model::squash(&name);
                same || named(&e.name) || e.mod_ids.iter().any(|i| named(i))
            });
            if present {
                continue;
            }
            if d.project_id.is_none() && d.version_id.is_none() {
                missing.push(MissingDependency { name, needed_by: label.clone(), url: d.url.clone() });
                continue;
            }
            let pick = ServerPick {
                provider: version.provider.clone(),
                project_id: d.project_id.clone().unwrap_or_default(),
                version_id: d.version_id.clone().filter(|_| d.project_id.is_none()),
            };
            queue.push_back((pick, Some(label.clone())));
        }
        let replaces = have
            .iter()
            .find(|e| e.origin.as_ref().is_some_and(|o| o.provider == version.provider && o.project_id == version.project_id))
            .map(|e| e.path.clone());
        let same = have.iter().any(|e| Some(&e.path) == replaces.as_ref() && e.origin.as_ref().is_some_and(|o| o.version_id == version.id));
        if !same && !out.iter().any(|p| p.version.id == version.id) {
            out.push(Planned { version, title, dependency: needed_by.is_some(), replaces });
        }
    }
    Ok((out, missing))
}

async fn carry_out(ctx: &Ctx, s: &Server, picks: Vec<ServerPick>, task: &TaskCtx) -> Result<ServerContentChange> {
    let (folder, kind) = folder(s)?;
    task.stage(text!("hosting.stage.plan", "Looking up versions and what they need"));
    let have = list(ctx, s).await?;
    let (plan, missing) = plan(ctx, s, &have, picks, task).await?;
    let active = live::of(ctx, &s.id).is_active();
    if active && plan.iter().any(|p| p.replaces.is_some()) {
        return Err(Error::conflict("Files that a running server uses cannot be replaced")
            .key("error.hosting.running")
            .hint("Stop the server and try again."));
    }
    let tmp = ctx.paths.tmp().join(format!("server-content-{}", uuid::Uuid::new_v4()));
    let done = fetch_and_place(ctx, s, folder, kind, plan, &have, &tmp, task).await;
    let _ = fsx::blocking(move || fsx::remove_all(&tmp)).await;
    let installed = done?;
    Ok(ServerContentChange { restart_needed: active && !installed.is_empty(), installed, missing })
}

#[allow(clippy::too_many_arguments, reason = "one step of the function above, split off to clean up after it")]
async fn fetch_and_place(
    ctx: &Ctx,
    s: &Server,
    folder: &str,
    kind: ContentKind,
    plan: Vec<Planned>,
    have: &[ContentEntry],
    tmp: &Path,
    task: &TaskCtx,
) -> Result<Vec<ContentEntry>> {
    let mut downloads = vec![];
    for (i, p) in plan.iter().enumerate() {
        let src = source::get(ctx, &p.version.provider)?;
        let mut d = src.prepare(ctx, &p.version).await?;
        source::check_hosts(&d, &src.download_hosts())?;
        // Such a file is read before it is used, see `check_jar` below.
        if d.hash.is_none() && !src.unsigned() {
            return Err(Error::external(format!("{} has no checksum, so its file cannot be trusted", p.version.name)));
        }
        let name = d.dest.file_name().and_then(|n| n.to_str()).map(fsx::sanitize_filename).unwrap_or_default();
        if !name.to_ascii_lowercase().ends_with(".jar") {
            return Err(Error::unsupported(format!("{} is not a .jar file", p.version.name))
                .hint("Open its page and follow the instructions there."));
        }
        // A folder each: two projects may use the same file name.
        d.dest = tmp.join(i.to_string()).join(name);
        downloads.push(d);
    }
    task.stage(text!("hosting.stage.downloadContent", "Downloading"));
    ctx.net.fetch_all(downloads.clone(), task).await?;
    task.check()?;
    let (c, s, folder, have) = (ctx.clone(), s.clone(), folder.to_string(), have.to_vec());
    fsx::blocking(move || {
        let dir = store::dir(&c, &s.id);
        std::fs::create_dir_all(dir.join(&folder))?;
        // Look into all of them before any is moved.
        for d in &downloads {
            let name = d.dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
            check_jar(s.software, &name, &modfile::inspect(&d.dest)?)?;
        }
        let mut out = vec![];
        for (p, d) in plan.into_iter().zip(&downloads) {
            let old = p.replaces.as_ref().and_then(|r| have.iter().find(|e| e.path == *r));
            let name = d.dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let taken = have.iter().any(|e| e.path == format!("{folder}/{name}") && Some(&e.path) != p.replaces.as_ref());
            let name = if taken { format!("{}-{name}", fsx::slug(&p.version.project_id)) } else { name };
            let path = format!("{folder}/{name}");
            let mut e = describe(&s, &path, kind, &d.dest)?;
            e.enabled = old.is_none_or(|o| o.enabled);
            e.pinned = old.is_some_and(|o| o.pinned);
            e.dependency = old.map_or(p.dependency, |o| o.dependency);
            e.added_at = old.map_or(e.added_at, |o| o.added_at);
            e.version = p.version.number.clone();
            if let Some(t) = p.title {
                e.name = t;
            }
            e.origin = Some(Origin {
                provider: p.version.provider.clone(),
                project_id: p.version.project_id.clone(),
                version_id: p.version.id.clone(),
                slug: None,
                url: d.urls.first().cloned(),
            });
            if let Some(o) = old {
                // An older version of what was just downloaded: it can be downloaded again too.
                fsx::trash_or_remove(&disk_path(&dir, o)?)?;
            }
            fsx::rename_retry(&d.dest, &disk_path(&dir, &e)?)?;
            store::update(&c, &s.id, |r| {
                r.content.retain(|x| x.path != e.path && Some(&x.path) != p.replaces.as_ref());
                r.content.push(e.clone());
            })?;
            out.push(e);
        }
        Ok(out)
    })
    .await
}

pub async fn install(ctx: &Ctx, server: &str, picks: Vec<ServerPick>) -> Result<TaskInfo> {
    let s = store::find(ctx, server)?;
    folder(&s)?;
    process::attach(ctx, &s).await;
    process::ensure_free(ctx, &s)?;
    if picks.is_empty() {
        return Err(Error::invalid("Pick something to install"));
    }
    let spec = TaskSpec::new("hosting.files.content", text!("hosting.task.install", "Installing on {name}", name = s.name)).subject(&s.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, t| async move { carry_out(&ctx, &s, picks, &t).await }))
}

/// Add a jar from this computer.
pub async fn add_file(ctx: &Ctx, s: &Server, file: PathBuf) -> Result<ContentEntry> {
    let (folder, kind) = folder(s)?;
    process::ensure_free(ctx, s)?;
    list(ctx, s).await?;
    let (c, s) = (ctx.clone(), s.clone());
    fsx::blocking(move || {
        let name = fsx::sanitize_filename(&file.file_name().unwrap_or_default().to_string_lossy());
        if !file.is_file() || !name.to_ascii_lowercase().ends_with(".jar") {
            return Err(Error::invalid(format!("{name} is not a .jar file")));
        }
        check_jar(s.software, &name, &modfile::inspect(&file)?)?;
        let path = format!("{folder}/{name}");
        let to = fsx::safe_join(&store::dir(&c, &s.id), &path)?;
        if to.exists() || to.with_file_name(format!("{name}{DISABLED}")).exists() {
            return Err(Error::conflict(format!("There already is a file called {name}")).hint("Remove it first."));
        }
        if let Some(p) = to.parent() {
            std::fs::create_dir_all(p)?;
        }
        fsx::copy_file(&file, &to)?;
        let e = describe(&s, &path, kind, &to)?;
        store::update(&c, &s.id, |r| r.content.push(e.clone()))?;
        Ok(e)
    })
    .await
}

fn known<'a>(all: &'a [ContentEntry], paths: &[String]) -> Result<Vec<&'a ContentEntry>> {
    paths
        .iter()
        .map(|p| all.iter().find(|e| e.path == *p).ok_or_else(|| Error::not_found(format!("{p} is not installed on this server"))))
        .collect()
}

pub async fn toggle(ctx: &Ctx, s: &Server, paths: Vec<String>, enabled: bool) -> Result<Vec<ContentEntry>> {
    process::ensure_stopped(ctx, s).await?;
    process::ensure_free(ctx, s)?;
    let all = list(ctx, s).await?;
    let (c, s) = (ctx.clone(), s.clone());
    fsx::blocking(move || {
        let dir = store::dir(&c, &s.id);
        for e in known(&all, &paths)? {
            if e.enabled != enabled {
                let new = ContentEntry { enabled, ..e.clone() };
                fsx::rename_retry(&disk_path(&dir, e)?, &disk_path(&dir, &new)?)?;
            }
        }
        store::update(&c, &s.id, |r| r.content.iter_mut().filter(|e| paths.contains(&e.path)).for_each(|e| e.enabled = enabled))
            .map(|s| s.content)
    })
    .await
}

pub async fn remove(ctx: &Ctx, s: &Server, mut paths: Vec<String>, permanent: bool) -> Result<Vec<ContentEntry>> {
    process::ensure_stopped(ctx, s).await?;
    process::ensure_free(ctx, s)?;
    let all = list(ctx, s).await?;
    if permanent {
        // The second try: the trash took some of them the first time.
        paths.retain(|p| all.iter().any(|e| e.path == *p));
    }
    let (c, s) = (ctx.clone(), s.clone());
    fsx::blocking(move || {
        let dir = store::dir(&c, &s.id);
        let (mut gone, mut refused) = (vec![], None);
        for e in known(&all, &paths)? {
            match fsx::dispose(&disk_path(&dir, e)?, permanent) {
                Ok(()) => gone.push(e.path.clone()),
                Err(e) => refused = Some(e),
            }
        }
        let now = store::update(&c, &s.id, |r| r.content.retain(|e| !gone.contains(&e.path)))?;
        refused.map_or(Ok(now.content), Err)
    })
    .await
}

// ---------------------------------------------------------------- updates

#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServerContentUpdate {
    pub path: String,
    pub name: String,
    pub current: String,
    pub version: Version,
}

pub async fn check_updates(ctx: &Ctx, s: &Server) -> Result<Vec<ServerContentUpdate>> {
    let filter = version_query(s);
    let all: Vec<ContentEntry> = list(ctx, s).await?.into_iter().filter(|e| !e.pinned).collect();
    let mut out = vec![];
    for src in source::all(ctx) {
        let mine: Vec<&ContentEntry> = all.iter().filter(|e| e.origin.as_ref().is_some_and(|o| o.provider == src.id())).collect();
        if mine.is_empty() {
            continue;
        }
        let asked: Vec<UpdateQuery> = mine
            .iter()
            .map(|e| UpdateQuery {
                sha1: e.sha1.clone(),
                kind: e.kind,
                origin: e.origin.as_ref().map(|o| (o.project_id.clone(), o.version_id.clone())),
                filter: filter.clone(),
            })
            .collect();
        for (e, v) in mine.into_iter().zip(src.updates(ctx, &asked).await?) {
            if let Some(version) = v {
                out.push(ServerContentUpdate { path: e.path.clone(), name: e.name.clone(), current: e.version.clone(), version });
            }
        }
    }
    Ok(out)
}

/// Update these files, or everything that is not pinned.
pub async fn update(ctx: &Ctx, server: &str, paths: Vec<String>) -> Result<TaskInfo> {
    let s = store::find(ctx, server)?;
    process::ensure_stopped(ctx, &s).await?;
    process::ensure_free(ctx, &s)?;
    let spec = TaskSpec::new("hosting.files.content", text!("hosting.task.update", "Updating {name}", name = s.name)).subject(&s.id);
    Ok(ctx.tasks.spawn(ctx, spec, move |ctx, t| async move {
        t.stage(text!("hosting.stage.updates", "Looking for updates"));
        let picks: Vec<ServerPick> = check_updates(&ctx, &s)
            .await?
            .into_iter()
            .filter(|u| paths.is_empty() || paths.contains(&u.path))
            .map(|u| ServerPick { provider: u.version.provider, project_id: u.version.project_id, version_id: Some(u.version.id) })
            .collect();
        if picks.is_empty() {
            return Ok(ServerContentChange::default());
        }
        carry_out(&ctx, &s, picks, &t).await
    }))
}
