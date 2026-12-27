//! Whole flows against a catalogue that lives in the test: planning, installing, updating.

use crate::install::{self, FileOutcome, Pick};
use crate::manage;
use crate::model::*;
use crate::modfile::tests::jar;
use crate::resolve::{self, InstallItem, PlanProblemKind, StepReason};
use crate::scan::tests::{app, fabric_jar};
use crate::scan::{self};
use crate::search;
use crate::source::*;
use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use pumice_base::content::{ContentKind, ContentLock};
use pumice_base::hooks;
use pumice_base::instance::LoaderKind;
use pumice_base::prelude::*;
use pumice_base::store::sha1_file;
use std::sync::atomic::{AtomicU32, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Serves the files of a folder over HTTP on this computer.
async fn serve(dir: PathBuf) -> (String, Arc<AtomicU32>) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let hits = Arc::new(AtomicU32::new(0));
    let count = hits.clone();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            count.fetch_add(1, Ordering::SeqCst);
            let dir = dir.clone();
            tokio::spawn(async move {
                let mut buf = vec![0; 8192];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                let name = head.split(' ').nth(1).unwrap_or("/").trim_start_matches('/').to_string();
                let (status, body) = match std::fs::read(dir.join(&name)) {
                    Ok(b) => ("200 OK", b),
                    Err(_) => ("404 Not Found", vec![]),
                };
                let head = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes()).await;
                let _ = s.write_all(&body).await;
                let _ = s.shutdown().await;
            });
        }
    });
    (base, hits)
}

struct Fake {
    id: &'static str,
    base: String,
    dir: PathBuf,
    list: Mutex<Vec<Version>>,
    hosts: Vec<String>,
}

impl Fake {
    async fn new(ctx: &Ctx, id: &'static str, dir: &Path) -> (Arc<Self>, Arc<AtomicU32>) {
        let dir = dir.join(format!("remote-{id}"));
        std::fs::create_dir_all(&dir).unwrap();
        let (base, hits) = serve(dir.clone()).await;
        let f = Arc::new(Self { id, base, dir, list: Mutex::new(vec![]), hosts: vec!["127.0.0.1".into()] });
        add(ctx, f.clone());
        (f, hits)
    }

    /// Publish a Fabric mod; `deps` are `(kind, project)`.
    fn publish(&self, project: &str, number: &str, at: i64, deps: &[(DepKind, &str)]) -> Version {
        self.publish_as(project, number, at, deps, "fabric", "1.20.1")
    }

    fn publish_as(&self, project: &str, number: &str, at: i64, deps: &[(DepKind, &str)], loader: &str, mc: &str) -> Version {
        let name = format!("{project}-{number}.jar");
        let path = self.dir.join(&name);
        let needs: Vec<String> = deps.iter().filter(|(k, _)| *k == DepKind::Required).map(|(_, p)| format!("\"{p}\":\"*\"")).collect();
        fabric_jar(&path, project, number, &format!(r#","depends":{{{}}}"#, needs.join(",")));
        let (sha1, size) = sha1_file(&path).unwrap();
        let v = Version {
            provider: self.id.into(),
            project_id: project.into(),
            id: format!("{project}@{number}"),
            name: format!("{project} {number}"),
            number: number.into(),
            channel: Channel::Release,
            published_at: at,
            downloads: 0,
            game_versions: vec![mc.into()],
            loaders: vec![loader.into()],
            environment: None,
            files: vec![VersionFile {
                url: Some(format!("{}/{name}", self.base)),
                name,
                size,
                primary: true,
                sha1: Some(sha1),
                ..Default::default()
            }],
            dependencies: deps
                .iter()
                .map(|(kind, p)| Dependency { kind: *kind, project_id: Some(p.to_string()), version_id: None, name: None, url: None })
                .collect(),
            changelog: None,
            url: Some("https://example.org".into()),
        };
        self.list.lock().push(v.clone());
        v
    }
}

impl Source for Fake {
    fn id(&self) -> &str {
        self.id
    }
    fn info(&self, _: &Ctx) -> SourceInfo {
        SourceInfo {
            id: self.id.into(),
            name: self.id.into(),
            website: String::new(),
            status: SourceStatus::Ready,
            kinds: vec![ContentKind::Datapack],
            search_url: String::new(),
            reason: None,
            enabled: true,
            own_key: None,
            plugin: true,
        }
    }
    fn download_hosts(&self) -> Vec<String> {
        self.hosts.clone()
    }
    fn search<'a>(&'a self, _: &'a Ctx, q: &'a SearchQuery) -> BoxFuture<'a, Result<SearchPage>> {
        Box::pin(async move {
            if q.text == "fail" {
                return Err(Error::network("down"));
            }
            let all = self.cards_now();
            let hits: Vec<_> = all.iter().skip(q.offset as usize).take(q.limit as usize).cloned().collect();
            Ok(SearchPage { hits, total: all.len() as u64, ..Default::default() })
        })
    }
    fn project<'a>(&'a self, _: &'a Ctx, _: &'a str) -> BoxFuture<'a, Result<Project>> {
        Box::pin(async { Err(Error::unsupported("not here")) })
    }
    fn cards<'a>(&'a self, _: &'a Ctx, ids: &'a [String]) -> BoxFuture<'a, Result<Vec<SearchHit>>> {
        Box::pin(async move { Ok(self.cards_now().into_iter().filter(|c| ids.contains(&c.project_id)).collect()) })
    }
    fn versions<'a>(&'a self, _: &'a Ctx, project: &'a str, q: &'a VersionQuery) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(async move {
            let mut l: Vec<_> = self.list.lock().iter().filter(|v| v.project_id == project && q.accepts(v)).cloned().collect();
            l.sort_by_key(|v| std::cmp::Reverse(v.published_at));
            Ok(l)
        })
    }
    fn exact<'a>(&'a self, _: &'a Ctx, ids: &'a [(String, String)]) -> BoxFuture<'a, Result<Vec<Version>>> {
        Box::pin(async move { Ok(self.list.lock().iter().filter(|v| ids.iter().any(|(_, i)| *i == v.id)).cloned().collect()) })
    }
    fn changelog<'a>(&'a self, _: &'a Ctx, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<String>> {
        Box::pin(async { Ok(String::new()) })
    }
    fn categories<'a>(&'a self, _: &'a Ctx, _: ContentKind) -> BoxFuture<'a, Result<Vec<Category>>> {
        Box::pin(async { Ok(vec![]) })
    }
    fn identify<'a>(&'a self, _: &'a Ctx, files: &'a [LocalFile]) -> BoxFuture<'a, Result<std::collections::HashMap<String, Version>>> {
        Box::pin(async move {
            let list = self.list.lock();
            let find = |h: &str| list.iter().find(|v| v.files[0].sha1.as_deref() == Some(h)).cloned();
            Ok(files.iter().filter_map(|f| Some((f.sha1.clone(), find(&f.sha1)?))).collect())
        })
    }
}

impl Fake {
    fn cards_now(&self) -> Vec<SearchHit> {
        let mut ids: Vec<String> = self.list.lock().iter().map(|v| v.project_id.clone()).collect();
        ids.dedup();
        ids.sort();
        ids.dedup();
        ids.iter().map(|p| search::tests::blank(self.id, p, p, "me")).collect()
    }
}

fn want(provider: &str, project: &str) -> InstallItem {
    InstallItem { provider: provider.into(), project_id: project.into(), version_id: None, kind: None }
}

async fn run(ctx: &Ctx, items: &[InstallItem], force: bool) -> Result<resolve::InstallOutcome> {
    let inst = ctx.instances.get("i").unwrap();
    resolve::run(ctx, &inst, items, false, force, &TaskCtx::silent()).await
}

fn mods(ctx: &Ctx) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(ctx.paths.game_dir("i").join("mods"))
        .map(|d| d.map(|e| e.unwrap().file_name().into_string().unwrap()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

#[tokio::test]
async fn installs_with_dependencies() {
    use DepKind::*;
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Quilt));
    let (f, hits) = Fake::new(&ctx, "fake", dir.path()).await;
    // A circle, a shared library, an optional extra and a version for another game version.
    f.publish("main", "1.0.0", 1, &[(Required, "liba"), (Required, "libb"), (Optional, "extra")]);
    f.publish("liba", "1.0.0", 1, &[(Required, "libb")]);
    f.publish("libb", "1.0.0", 1, &[(Required, "liba")]);
    f.publish("libb", "2.0.0", 2, &[(Required, "liba")]);
    f.publish_as("libb", "3.0.0", 3, &[], "fabric", "1.21");
    f.publish("extra", "1.0.0", 1, &[]);
    let told = Arc::new(AtomicU32::new(0));
    let t = told.clone();
    hooks::on_before_change(&ctx, move |_, i, _| {
        t.fetch_add(1, Ordering::SeqCst);
        async move {
            assert_eq!(i, "i");
            Ok(())
        }
    });

    let inst = ctx.instances.get("i").unwrap();
    let (plan, _) = resolve::plan(&ctx, &inst, &[want("fake", "main")], false).await.unwrap();
    let steps: Vec<_> = plan.steps.iter().map(|s| (s.version_id.as_str(), s.reason)).collect();
    assert_eq!(
        steps,
        [("main@1.0.0", StepReason::Requested), ("liba@1.0.0", StepReason::Dependency), ("libb@2.0.0", StepReason::Dependency)]
    );
    assert_eq!(plan.steps[2].required_by, ["main", "liba"]);
    assert_eq!(plan.optional[0].project_id, "extra");
    assert!(plan.problems.is_empty() && plan.download_size > 0);
    assert_eq!((hits.load(Ordering::SeqCst), told.load(Ordering::SeqCst)), (0, 0), "a plan changes nothing");

    let out = run(&ctx, &[want("fake", "main")], false).await.unwrap();
    assert_eq!(out.installed.len(), 3);
    assert_eq!(told.load(Ordering::SeqCst), 1);
    assert_eq!(mods(&ctx), ["liba-1.0.0.jar", "libb-2.0.0.jar", "main-1.0.0.jar"]);
    let lock = ContentLock::load(&ctx, "i").unwrap();
    assert_eq!(lock.entries.iter().map(|e| e.dependency).collect::<Vec<_>>(), [true, true, false]);

    // Again: nothing to do.
    let again = run(&ctx, &[want("fake", "main")], false).await.unwrap();
    assert!(again.installed.is_empty() && again.plan.steps.is_empty());

    // The library is off: asking for something that needs it switches it on.
    manage::set_enabled(&ctx, "i", &["mods/liba-1.0.0.jar".into()], Some(false)).await.unwrap();
    f.publish("other", "1.0.0", 1, &[(Required, "liba")]);
    let out = run(&ctx, &[want("fake", "other")], false).await.unwrap();
    assert_eq!(out.plan.enable, ["mods/liba-1.0.0.jar"]);
    assert!(mods(&ctx).contains(&"liba-1.0.0.jar".to_string()));

    // Removing the only users leaves the libraries over, even though they need each other.
    let r = manage::remove(
        &ctx,
        manage::RemoveParams {
            instance: "i".into(),
            paths: vec!["mods/main-1.0.0.jar".into(), "mods/other-1.0.0.jar".into()],
            orphans: false,
            dry_run: true,
            permanent: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(r.orphans.len(), 2, "a circle does not keep itself alive");
    std::fs::remove_file(ctx.paths.game_dir("i").join("mods/libb-2.0.0.jar")).unwrap();
    let r = manage::remove(
        &ctx,
        manage::RemoveParams {
            instance: "i".into(),
            paths: vec!["mods/liba-1.0.0.jar".into()],
            orphans: false,
            dry_run: true,
            permanent: false,
        },
    )
    .await
    .unwrap();
    assert_eq!(r.needed_by.len(), 2);
}

#[tokio::test]
async fn reports_what_cannot_work() {
    use DepKind::*;
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    let (f, _) = Fake::new(&ctx, "fake", dir.path()).await;
    f.publish("a", "1", 1, &[(Required, "ghost"), (Required, "wrong"), (Incompatible, "b")]);
    f.publish("b", "1", 1, &[]);
    f.publish_as("wrong", "1", 1, &[], "forge", "1.20.1");
    f.publish("closed", "1", 1, &[]);
    f.list.lock().last_mut().unwrap().files[0].url = None;
    run(&ctx, &[want("fake", "b")], false).await.unwrap();

    let inst = ctx.instances.get("i").unwrap();
    let (plan, _) = resolve::plan(&ctx, &inst, &[want("fake", "a"), want("fake", "closed")], false).await.unwrap();
    let mut kinds: Vec<_> = plan.problems.iter().map(|p| p.kind).collect();
    kinds.sort_by_key(|k| *k as u8);
    assert_eq!(kinds, [PlanProblemKind::NoVersion, PlanProblemKind::Blocked, PlanProblemKind::Incompatible, PlanProblemKind::Gone]);

    let e = run(&ctx, &[want("fake", "a")], false).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Conflict);
    assert_eq!(mods(&ctx).len(), 1, "nothing was touched");
    run(&ctx, &[want("fake", "a")], true).await.unwrap();
    assert_eq!(mods(&ctx).len(), 2);

    ctx.instances.update("i", |i| i.loader = None).unwrap();
    f.publish("c", "1", 1, &[]);
    assert!(run(&ctx, &[want("fake", "c")], false).await.unwrap_err().message.contains("no mod loader"));
    assert_eq!(run(&ctx, &[want("fake", "nope")], false).await.unwrap_err().code, ErrorCode::NotFound);
}

#[tokio::test]
async fn rust_edition_takes_no_java_mods() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), None);
    let (f, _) = Fake::new(&ctx, "fake", dir.path()).await;
    f.publish("a", "1", 1, &[]);
    ctx.instances.update("i", |i| i.game = pumice_base::instance::GameKind::Horizon).unwrap();
    let e = run(&ctx, &[want("fake", "a")], true).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Unsupported);
    assert!(mods(&ctx).is_empty());
}

#[tokio::test]
async fn known_mods_are_not_installed_twice() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    let (one, _) = Fake::new(&ctx, "one", dir.path()).await;
    let (two, _) = Fake::new(&ctx, "two", dir.path()).await;
    one.publish("mylib", "1.0", 1, &[]);
    two.publish("mylib", "1.1", 1, &[]);
    two.publish("user", "1", 1, &[(DepKind::Required, "mylib")]);
    run(&ctx, &[want("one", "mylib")], false).await.unwrap();
    let out = run(&ctx, &[want("two", "user")], false).await.unwrap();
    assert_eq!(out.plan.satisfied, ["mods/mylib-1.0.jar"]);
    assert_eq!(mods(&ctx), ["mylib-1.0.jar", "user-1.jar"]);
}

#[tokio::test]
async fn updates_keep_the_state() {
    use DepKind::*;
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    let (f, _) = Fake::new(&ctx, "fake", dir.path()).await;
    for m in ["on", "off", "pinned"] {
        f.publish(m, "1.0", 10, &[]);
    }
    run(&ctx, &[want("fake", "on"), want("fake", "off"), want("fake", "pinned")], false).await.unwrap();
    manage::set_enabled(&ctx, "i", &["mods/off-1.0.jar".into()], Some(false)).await.unwrap();
    manage::pin(&ctx, manage::PinParams { instance: "i".into(), paths: vec!["mods/pinned-1.0.jar".into()], pinned: true }).await.unwrap();
    f.publish("on", "2.0", 20, &[(Required, "newlib")]);
    f.publish("on", "0.9", 5, &[]);
    f.publish("newlib", "1.0", 20, &[]);
    f.publish("off", "2.0", 20, &[]);
    f.publish("pinned", "2.0", 20, &[]);

    let r = manage::check_updates(&ctx, manage::CheckUpdatesParams { instance: "i".into(), paths: vec![] }).await.unwrap();
    assert_eq!(r.checked, 3);
    assert_eq!(
        r.updates.iter().map(|u| (u.version.id.as_str(), u.pinned)).collect::<Vec<_>>(),
        [("off@2.0", false), ("on@2.0", false), ("pinned@2.0", true)]
    );

    let inst = ctx.instances.get("i").unwrap();
    manage::update_now(&ctx, &inst, vec![], &TaskCtx::silent()).await.unwrap();
    assert_eq!(mods(&ctx), ["newlib-1.0.jar", "off-2.0.jar.disabled", "on-2.0.jar", "pinned-1.0.jar"]);
    let lock = scan::scan(&ctx, "i").await.unwrap();
    assert!(lock.get("mods/newlib-1.0.jar").unwrap().dependency);
    assert!(!lock.get("mods/on-2.0.jar").unwrap().dependency);
    assert!(!lock.get("mods/off-2.0.jar").unwrap().enabled);

    // Naming a pinned file is enough to update it, and it stays pinned.
    manage::update_now(&ctx, &inst, vec!["mods/pinned-1.0.jar".into()], &TaskCtx::silent()).await.unwrap();
    assert!(scan::scan(&ctx, "i").await.unwrap().get("mods/pinned-2.0.jar").unwrap().pinned);

    // Back to an old one, through the task.
    let t = manage::switch_version(
        &ctx,
        manage::SwitchVersionParams { instance: "i".into(), path: "mods/on-2.0.jar".into(), version_id: "on@0.9".into() },
    )
    .unwrap();
    ctx.tasks.wait_ok(&t.id).await.unwrap();
    assert!(mods(&ctx).contains(&"on-0.9.jar".to_string()) && !mods(&ctx).contains(&"on-2.0.jar".to_string()));
}

#[tokio::test]
async fn failed_downloads_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    let (f, _) = Fake::new(&ctx, "fake", dir.path()).await;
    f.publish("m", "1.0", 1, &[]);
    run(&ctx, &[want("fake", "m")], false).await.unwrap();
    f.publish("m", "2.0", 2, &[]);
    let pick = |id: &str| Pick { provider: "fake".into(), project_id: "m".into(), version_id: id.into() };
    std::fs::write(f.dir.join("m-2.0.jar"), b"tampered").unwrap();
    f.list.lock().last_mut().unwrap().files[0].size = 8;
    // One wrong hash is enough; do not wait for every retry.
    let t = std::time::Duration::from_millis(1500);
    let r = tokio::time::timeout(t, install::install_exact(&ctx, "i", vec![pick("m@2.0")], &TaskCtx::silent())).await;
    assert!(!matches!(r, Ok(Ok(_))));
    assert_eq!(mods(&ctx), ["m-1.0.jar"]);

    // A file on a host the source does not own is refused before any request.
    f.list.lock().last_mut().unwrap().files[0].url = Some("https://evil.example/m.jar".into());
    let e = install::install_exact(&ctx, "i", vec![pick("m@2.0")], &TaskCtx::silent()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::PermissionDenied);
    assert!(install::install_exact(&ctx, "i", vec![pick("m@9")], &TaskCtx::silent()).await.is_err());
}

#[tokio::test]
async fn local_files_of_every_kind() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    let (f, _) = Fake::new(&ctx, "fake", dir.path()).await;
    let d = dir.path().join("dropped");
    fabric_jar(&d.join("mod.jar"), "x", "1", "");
    jar(&d.join("shader.zip"), &[("shaders/a.fsh", b"")]);
    jar(&d.join("world.zip"), &[("W/level.dat", b"")]);
    jar(&d.join("pack.mrpack"), &[("modrinth.index.json", b"{}")]);
    std::fs::write(d.join("photo.png"), b"x").unwrap();
    std::fs::create_dir_all(d.join("Textures/assets")).unwrap();
    std::fs::write(d.join("Textures/pack.mcmeta"), r#"{"pack":{"pack_format":15,"description":"t"}}"#).unwrap();
    let paths = ["mod.jar", "shader.zip", "world.zip", "pack.mrpack", "photo.png", "Textures"].map(|n| d.join(n)).to_vec();
    let r = install::add_files(&ctx, "i", paths, &TaskCtx::silent()).await.unwrap();
    use FileOutcome::*;
    assert_eq!(r.iter().map(|x| x.outcome).collect::<Vec<_>>(), [Installed, Installed, Handoff, Handoff, Failed, Installed]);
    assert_eq!(r[2].method.as_deref(), Some("worlds.import"));
    let lock = scan::scan(&ctx, "i").await.unwrap();
    assert_eq!(
        lock.entries.iter().map(|e| e.path.as_str()).collect::<Vec<_>>(),
        ["mods/mod.jar", "resourcepacks/Textures", "shaderpacks/shader.zip"]
    );

    // A newer file of the same mod replaces it.
    fabric_jar(&d.join("mod-2.jar"), "x", "2", "");
    install::add_files(&ctx, "i", vec![d.join("mod-2.jar")], &TaskCtx::silent()).await.unwrap();
    assert_eq!(mods(&ctx), ["mod-2.jar"]);

    // Origin is found by hash.
    let v = f.publish("y", "1", 1, &[]);
    std::fs::copy(f.dir.join("y-1.jar"), ctx.paths.game_dir("i").join("mods/renamed by me.jar")).unwrap();
    // Only the fake may be asked: tests do not use the network.
    for s in ["modrinth", "curseforge", "hangar"] {
        crate::source::remove(&ctx, s);
    }
    let inst = ctx.instances.get("i").unwrap();
    let r = manage::identify_now(&ctx, &inst, &[], &TaskCtx::silent()).await.unwrap();
    assert_eq!(r.identified.len(), 1);
    assert_eq!(r.identified[0].origin.as_ref().unwrap().version_id, v.id);
    assert_eq!(r.unknown, ["mods/mod-2.jar", "shaderpacks/shader.zip"]);
}

#[tokio::test]
async fn one_broken_source_does_not_spoil_a_search() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    let (one, _) = Fake::new(&ctx, "one", dir.path()).await;
    for i in 0..30 {
        one.publish(&format!("p{i:02}"), "1", 1, &[]);
    }
    let search = |text: &str, cursor: Option<String>, min: u64| {
        let p: search::SearchParams =
            serde_json::from_value(json!({"query": text, "kind": "datapack", "providers": ["one"], "cursor": cursor, "limit": 20, "minDownloads": min, "language": min.checked_sub(1).map(|_| "es")})).unwrap();
        search::search(&ctx, p)
    };
    let r = search("", None, 0).await.unwrap();
    assert_eq!((r.hits.len(), r.next.as_deref()), (20, Some("one:20")));
    let r = search("", r.next, 0).await.unwrap();
    assert_eq!((r.hits.len(), r.next), (10, None));
    let r = search("", None, 1).await.unwrap();
    assert!(r.hits.is_empty());
    assert_eq!(
        (r.providers[0].filtered_here.clone(), r.providers[0].ignored.clone()),
        (vec![Filter::MinDownloads], vec![Filter::Language])
    );
    let r = search("fail", None, 0).await.unwrap();
    assert!(r.hits.is_empty() && r.providers[0].error.is_some());
}

#[test]
fn registers_and_exports() {
    let mut r = Registry::default();
    crate::register(&mut r);
    crate::register_assets(&mut Default::default());
    let doc = r.export();
    assert_eq!(doc["methods"].as_object().unwrap().len(), 29);
}

#[tokio::test]
async fn a_running_game_keeps_its_mods() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    let (f, _) = Fake::new(&ctx, "fake", dir.path()).await;
    let v1 = f.publish("a", "1.0.0", 1, &[]);
    run(&ctx, &[want("fake", "a")], false).await.unwrap();
    f.publish("a", "2.0.0", 2, &[]);
    let playing = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let p = playing.clone();
    hooks::on_in_use(&ctx, move |_, id| id == "i" && p.load(Ordering::SeqCst));

    let path = "mods/a-1.0.0.jar".to_string();
    let inst = ctx.instances.get("i").unwrap();
    let remove =
        |permanent| manage::RemoveParams { instance: "i".into(), paths: vec![path.clone()], orphans: false, dry_run: false, permanent };
    let toggle = || manage::ToggleParams { instance: "i".into(), paths: vec![path.clone()], enabled: None };
    let running = |e: Error| assert_eq!(e.key.as_deref(), Some("error.game.running"));
    running(manage::update_now(&ctx, &inst, vec![], &TaskCtx::silent()).await.unwrap_err());
    running(manage::remove(&ctx, remove(false)).await.unwrap_err());
    running(manage::toggle(&ctx, toggle()).await.unwrap_err());
    let t =
        manage::switch_version(&ctx, manage::SwitchVersionParams { instance: "i".into(), path: path.clone(), version_id: v1.id }).unwrap();
    running(ctx.tasks.wait_ok(&t.id).await.unwrap_err());
    assert_eq!(mods(&ctx), ["a-1.0.0.jar"]);

    playing.store(false, Ordering::SeqCst);
    fsx::TRASH_REFUSES.lock().push(dir.path().to_path_buf());
    assert_eq!(manage::remove(&ctx, remove(false)).await.unwrap_err().code, ErrorCode::TrashUnavailable);
    assert_eq!(mods(&ctx), ["a-1.0.0.jar"]);
    // An update still leaves one version, not two.
    manage::update_now(&ctx, &inst, vec![], &TaskCtx::silent()).await.unwrap();
    assert_eq!(mods(&ctx), ["a-2.0.0.jar"]);
    let gone = manage::RemoveParams { paths: vec![path.clone(), "mods/a-2.0.0.jar".into()], ..remove(true) };
    assert_eq!(manage::remove(&ctx, gone).await.unwrap().removed.len(), 1);
    assert!(mods(&ctx).is_empty());
}

#[tokio::test]
async fn a_file_from_the_browser_is_noticed_and_installed() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    let (f, _) = Fake::new(&ctx, "fake", dir.path()).await;
    let v = f.publish("shy", "1.0.0", 1, &[(DepKind::Required, "lib")]);
    f.publish("lib", "1.0.0", 1, &[]);
    // Its author only allows downloads from their own page.
    f.list.lock()[0].files[0].url = None;

    let plan = resolve::plan(&ctx, &ctx.instances.get("i").unwrap(), &[want("fake", "shy")], false).await.unwrap().0;
    let blocked = plan.problems.iter().find(|p| p.kind == PlanProblemKind::Blocked).unwrap();
    let pick = blocked.manual.clone().unwrap();
    assert_eq!((pick.version_id.as_str(), blocked.instead.is_none()), (v.id.as_str(), true));

    let downloads = dir.path().join("browser");
    std::fs::create_dir(&downloads).unwrap();
    let p = json!({"instance": "i", "items": [{"provider": "fake", "projectId": "shy"}], "files": [pick], "folder": downloads});
    let task = crate::downloads::await_download(&ctx, serde_json::from_value(p).unwrap()).unwrap();
    std::fs::write(downloads.join("other.jar"), b"something else").unwrap();
    std::fs::copy(f.dir.join(&v.files[0].name), downloads.join("shy (1).jar")).unwrap();
    let done = tokio::time::timeout(std::time::Duration::from_secs(20), ctx.tasks.wait_ok(&task.id)).await.unwrap().unwrap();
    assert_eq!(done["installed"].as_array().unwrap().len(), 2);
    assert_eq!(mods(&ctx), ["lib-1.0.0.jar", "shy-1.0.0.jar"]);
    assert!(downloads.join("shy (1).jar").exists(), "the file of the user stays where it is");
}

#[tokio::test]
async fn the_same_file_from_another_store_stays_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    let (a, _) = Fake::new(&ctx, "one", dir.path()).await;
    let (b, _) = Fake::new(&ctx, "two", dir.path()).await;
    let v = a.publish("mod", "1.0.0", 1, &[]);
    b.list.lock().push(Version { provider: "two".into(), id: "other".into(), ..v });
    run(&ctx, &[want("one", "mod")], false).await.unwrap();
    for _ in 0..2 {
        run(&ctx, &[want("two", "mod")], false).await.unwrap();
        assert_eq!(mods(&ctx), ["mod-1.0.0.jar"]);
    }
}
