//! Whole flows against catalogues and a file server that live in the test.

use crate::GameInstaller;
use crate::export::{self, ExportFormat, ExportGroupKind, ExportParams, PreviewParams};
use crate::follow::{self, CheckFollowedParams, FollowParams, PublishParams, SyncParams};
use crate::merge::{ConflictKind, Keep};
use crate::model::{BlockReason, PackFormat};
use crate::packs::{self, InstallPackParams, InstanceParams, OverridesParams, ResolveManualParams, UpdatePackParams, UpdateReport};
use crate::privacy::PrivacyRisk;
use crate::share::{self, CreateShareParams, LeftOutReason, ShareInclude};
use crate::source::PackSource;
use crate::state::{PackOverrides, needs_manual};
use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use pumice_base::content::{ContentKind, ContentLock};
use pumice_base::instance::{InstallState, LoaderKind};
use pumice_base::net::{Hash, hash_file};
use pumice_base::prelude::*;
use pumice_base::store::sha1_file;
use pumice_base::zipx;
use pumice_content::install::Pick;
use pumice_content::model::*;
use pumice_content::source::{self, *};
use std::collections::HashMap;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

type R<T> = Result<T>;

/// Serves a folder over HTTP on this computer.
async fn serve(dir: PathBuf) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut s, _)) = l.accept().await {
            let dir = dir.clone();
            tokio::spawn(async move {
                let mut buf = vec![0; 8192];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).into_owned();
                let name = head.split(' ').nth(1).unwrap_or("/").trim_start_matches('/').to_string();
                let (status, body) = std::fs::read(dir.join(name)).map_or(("404 Not Found", vec![]), |b| ("200 OK", b));
                let head = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes()).await;
                let _ = s.write_all(&body).await;
                let _ = s.shutdown().await;
            });
        }
    });
    base
}

/// Versions a catalogue has, with the kind of their project.
type Shelf = Arc<Mutex<Vec<(Version, ContentKind)>>>;

struct Fake {
    id: &'static str,
    list: Shelf,
}

/// From JSON, so that a new optional field in the catalogue's model does not break these tests.
fn hit(id: &str, project: &str, kind: ContentKind) -> SearchHit {
    serde_json::from_value(json!({
        "provider": id, "projectId": project, "slug": project, "kind": kind, "kinds": [kind], "title": format!("Title of {project}"),
        "description": "", "author": "", "categories": [], "loaders": [], "gameVersions": [], "downloads": 0, "follows": 0,
        "createdAt": 0, "updatedAt": 0, "downloadable": true, "alsoOn": [],
    }))
    .unwrap()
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
            kinds: vec![],
            search_url: String::new(),
            reason: None,
            enabled: true,
            own_key: None,
            plugin: false,
        }
    }
    fn download_hosts(&self) -> Vec<String> {
        vec!["127.0.0.1".into()]
    }
    fn search<'a>(&'a self, _: &'a Ctx, _: &'a SearchQuery) -> BoxFuture<'a, R<SearchPage>> {
        Box::pin(async { Err(Error::unsupported("no search")) })
    }
    fn project<'a>(&'a self, _: &'a Ctx, _: &'a str) -> BoxFuture<'a, R<Project>> {
        Box::pin(async { Err(Error::unsupported("no projects")) })
    }
    fn cards<'a>(&'a self, _: &'a Ctx, ids: &'a [String]) -> BoxFuture<'a, R<Vec<SearchHit>>> {
        let l = self.list.lock();
        let v =
            ids.iter().filter_map(|i| l.iter().find(|(v, _)| &v.project_id == i)).map(|(v, k)| hit(self.id, &v.project_id, *k)).collect();
        Box::pin(async move { Ok(v) })
    }
    fn versions<'a>(&'a self, _: &'a Ctx, project: &'a str, _: &'a VersionQuery) -> BoxFuture<'a, R<Vec<Version>>> {
        let mut v: Vec<Version> = self.list.lock().iter().filter(|(v, _)| v.project_id == project).map(|(v, _)| v.clone()).collect();
        v.sort_by_key(|v| std::cmp::Reverse(v.published_at));
        Box::pin(async move { Ok(v) })
    }
    fn exact<'a>(&'a self, _: &'a Ctx, ids: &'a [(String, String)]) -> BoxFuture<'a, R<Vec<Version>>> {
        let v = self.list.lock().iter().filter(|(v, _)| ids.iter().any(|(_, i)| *i == v.id)).map(|(v, _)| v.clone()).collect();
        Box::pin(async move { Ok(v) })
    }
    fn changelog<'a>(&'a self, _: &'a Ctx, _: &'a str, _: &'a str) -> BoxFuture<'a, R<String>> {
        Box::pin(async { Ok(String::new()) })
    }
    fn categories<'a>(&'a self, _: &'a Ctx, _: ContentKind) -> BoxFuture<'a, R<Vec<Category>>> {
        Box::pin(async { Ok(vec![]) })
    }
}

struct World {
    ctx: Ctx,
    dir: tempfile::TempDir,
    base: String,
    lists: HashMap<&'static str, Shelf>,
}

impl World {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let ctx = pumice_base::App::for_tests(&dir.path().join("app"));
        std::fs::create_dir_all(dir.path().join("web")).unwrap();
        let base = serve(dir.path().join("web")).await;
        ctx.set_ext(GameInstaller::new(|ctx, id, _| {
            Box::pin(async move {
                ctx.instances.update(&id, |i| i.state = InstallState::Ready)?;
                Ok(())
            })
        }));
        let mut lists = HashMap::new();
        for id in ["modrinth", "curseforge", "hangar"] {
            let list = Arc::new(Mutex::new(vec![]));
            source::add(&ctx, Arc::new(Fake { id, list: list.clone() }));
            lists.insert(id, list);
        }
        Self { ctx, dir, base, lists }
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    /// Put a Fabric mod on the server. Returns `(sha1, sha512, size)`.
    fn jar(&self, file: &str, id: &str, version: &str, licence: &str) -> (String, String, u64) {
        let p = self.path("web").join(file);
        let meta = json!({ "schemaVersion": 1, "id": id, "version": version, "name": id, "license": licence }).to_string();
        zip_of(&p, &[("fabric.mod.json", meta.as_bytes())]);
        let (sha1, size) = sha1_file(&p).unwrap();
        (sha1, hash_file(&p, &Hash::Sha512(String::new())).unwrap(), size)
    }

    /// Publish a version of a project in a catalogue.
    fn publish(&self, provider: &'static str, project: &str, id: &str, file: &str, kind: ContentKind, open: bool) {
        let p = self.path("web").join(file);
        let (sha1, size) = sha1_file(&p).unwrap();
        let mut list = self.lists[provider].lock();
        let at = list.len() as i64 + 1;
        let v = Version {
            provider: provider.into(),
            project_id: project.into(),
            id: id.into(),
            name: file.into(),
            number: id.into(),
            channel: Channel::Release,
            published_at: at,
            downloads: 0,
            game_versions: vec![],
            loaders: vec![],
            environment: None,
            dependencies: vec![],
            changelog: None,
            url: Some(format!("https://example.org/{project}/{id}")),
            files: vec![VersionFile {
                name: file.into(),
                url: open.then(|| format!("{}/{file}", self.base)),
                size,
                primary: true,
                sha1: Some(sha1),
                sha512: Some(hash_file(&p, &Hash::Sha512(String::new())).unwrap()),
                ..Default::default()
            }],
        };
        list.push((v, kind));
    }

    fn index_file(&self, path: &str, file: &str, env: &str) -> Value {
        let p = self.path("web").join(file);
        let (sha1, size) = sha1_file(&p).unwrap();
        json!({ "path": path, "fileSize": size, "env": { "client": env, "server": "required" },
                "hashes": { "sha1": sha1, "sha512": hash_file(&p, &Hash::Sha512(String::new())).unwrap() },
                "downloads": [format!("{}/{file}", self.base)] })
    }

    fn mrpack(&self, name: &str, version: &str, files: Vec<Value>, extra: &[(&str, &[u8])]) -> PathBuf {
        let index = json!({ "formatVersion": 1, "game": "minecraft", "versionId": version, "name": "Test pack", "files": files,
                            "dependencies": { "minecraft": "1.21.1", "fabric-loader": "0.16.5" } });
        let p = self.path(name);
        let text = index.to_string();
        let mut all: Vec<(&str, &[u8])> = vec![("modrinth.index.json", text.as_bytes())];
        all.extend(extra);
        zip_of(&p, &all);
        p
    }

    async fn install(&self, p: InstallPackParams) -> R<Instance> {
        let t = packs::install(&self.ctx, InstallPackParams { allow_hosts: vec!["127.0.0.1".into()], ..p })?;
        let subject = t.subject.clone().unwrap();
        let i: Instance = serde_json::from_value(self.ctx.tasks.wait_ok(&t.id).await?)?;
        assert_eq!(subject, i.id, "the subject of the task is the instance");
        assert_eq!(i.state, InstallState::Ready);
        Ok(i)
    }

    async fn install_path(&self, path: PathBuf) -> R<Instance> {
        self.install(InstallPackParams { source: PackSource { path: Some(path), ..Default::default() }, ..Default::default() }).await
    }

    async fn update(&self, p: UpdatePackParams) -> R<UpdateReport> {
        let t = packs::update(&self.ctx, UpdatePackParams { allow_hosts: vec!["127.0.0.1".into()], ..p })?;
        Ok(serde_json::from_value(self.ctx.tasks.wait_ok(&t.id).await?)?)
    }

    fn game(&self, i: &Instance) -> PathBuf {
        self.ctx.paths.game_dir(&i.id)
    }
}

fn zip_of(path: &Path, files: &[(&str, &[u8])]) {
    let mut w = zipx::Writer::create(path).unwrap();
    for (n, b) in files {
        w.add_bytes(n, b).unwrap();
    }
    w.finish().unwrap();
}

fn read(p: PathBuf) -> String {
    std::fs::read_to_string(p).unwrap()
}

fn from_file(p: PathBuf) -> Option<PackSource> {
    Some(PackSource { path: Some(p), ..Default::default() })
}

// ---------------------------------------------------------------- installing

#[tokio::test]
async fn mrpack_end_to_end() {
    let w = World::new().await;
    w.jar("a.jar", "alpha", "1", "MIT");
    w.jar("b.jar", "beta", "1", "MIT");
    w.jar("s.jar", "serverside", "1", "MIT");
    let files = vec![
        w.index_file("mods/a.jar", "a.jar", "required"),
        w.index_file("mods/b.jar", "b.jar", "optional"),
        w.index_file("mods/s.jar", "s.jar", "unsupported"),
    ];
    let pack = w.mrpack(
        "p.mrpack",
        "1.0",
        files,
        &[
            ("overrides/config/x.toml", b"base"),
            ("overrides/config/y.toml", b"y"),
            ("client-overrides/config/x.toml", b"client"),
            ("server-overrides/config/x.toml", b"server"),
            ("overrides/config/accounts.json", b"{}"),
        ],
    );

    let info = packs::inspect(&w.ctx, from_file(pack.clone()).unwrap()).await.unwrap();
    assert_eq!((info.format, info.name.as_str(), info.mc_version.as_deref()), (PackFormat::Mrpack, "Test pack", Some("1.21.1")));
    assert_eq!((info.file_count, info.optional.len(), info.optional[0].path.as_str()), (2, 1, "mods/b.jar"));
    assert_eq!(info.unknown_hosts, ["127.0.0.1"]);
    assert!(w.ctx.instances.list().is_empty(), "looking installs nothing");

    let i = w.install_path(pack.clone()).await.unwrap();
    assert_eq!((i.name.as_str(), i.loader.as_ref().unwrap().kind), ("Test pack", LoaderKind::Fabric));
    assert_eq!(i.pack.as_ref().unwrap().version.as_deref(), Some("1.0"));
    let g = w.game(&i);
    assert_eq!(read(g.join("config/x.toml")), "client", "client overrides go on top, server ones nowhere");
    assert!(g.join("mods/a.jar").is_file() && g.join("mods/b.jar").is_file() && !g.join("mods/s.jar").exists());
    assert!(!g.join("config/accounts.json").exists(), "a pack does not bring logins");
    let lock = ContentLock::load(&w.ctx, &i.id).unwrap();
    assert!(lock.entries.len() == 2 && lock.entries.iter().all(|e| e.from_pack && e.sha512.is_some()));

    let few =
        InstallPackParams { source: from_file(pack).unwrap(), optional: Some(vec![]), name: Some("Few".into()), ..Default::default() };
    let i = w.install(few).await.unwrap();
    assert_eq!((i.id.as_str(), w.game(&i).join("mods/b.jar").exists()), ("few", false));
    assert_eq!(std::fs::read_dir(w.ctx.paths.tmp()).unwrap().count(), 0, "no scratch files are left");
}

#[tokio::test]
async fn hostile_mrpacks() {
    let w = World::new().await;
    w.jar("a.jar", "alpha", "1", "MIT");
    let good = w.index_file("mods/a.jar", "a.jar", "required");
    let with = |k: &str, v: Value| {
        let mut f = good.clone();
        f[k] = v;
        vec![f]
    };
    let cases = [
        ("escape", with("path", json!("../../evil.jar"))),
        ("absolute", with("path", json!("C:/evil.jar"))),
        ("device", with("path", json!("mods/NUL.jar"))),
        ("no sha512", with("hashes", json!({ "sha1": good["hashes"]["sha1"] }))),
        ("wrong sha512", with("hashes", json!({ "sha1": good["hashes"]["sha1"], "sha512": "0".repeat(128) }))),
        ("no address", with("downloads", json!([]))),
        ("absurd size", with("fileSize", json!(1u64 << 50))),
    ];
    for (n, (what, files)) in cases.into_iter().enumerate() {
        let p = w.mrpack(&format!("{n}.mrpack"), "1", files, &[]);
        assert!(w.install_path(p).await.is_err(), "{what}");
    }
    let p = w.mrpack("zip.mrpack", "1", vec![], &[("overrides/../../evil.txt", b"x")]);
    assert!(w.install_path(p).await.is_err());
    // Without the user's agreement, an unknown host is refused and named.
    let p = w.mrpack("host.mrpack", "1", vec![good], &[]);
    let t = packs::install(&w.ctx, InstallPackParams { source: from_file(p).unwrap(), ..Default::default() }).unwrap();
    let e = w.ctx.tasks.wait_ok(&t.id).await.unwrap_err();
    assert_eq!((e.code, &e.details.unwrap()["unknownHosts"][0]), (ErrorCode::PermissionDenied, &json!("127.0.0.1")));

    assert!(w.ctx.instances.list().is_empty(), "failed installs leave no instance behind");
    for evil in ["evil.jar", "evil.txt", "app/evil.txt", "app/instances/evil.txt"] {
        assert!(!w.path(evil).exists());
    }
    std::fs::write(w.path("text.zip"), "not a zip").unwrap();
    assert_eq!(packs::inspect(&w.ctx, from_file(w.path("text.zip")).unwrap()).await.unwrap_err().code, ErrorCode::Corrupt);
}

#[tokio::test]
async fn zip_bombs_are_not_opened() {
    let w = World::new().await;
    let p = w.path("bomb.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
    z.start_file("mods/zeros.bin", zip::write::SimpleFileOptions::default()).unwrap();
    std::io::Write::write_all(&mut z, &[0; 1000]).unwrap();
    z.finish().unwrap();
    // Say in the directory of the archive that the file unpacks to almost 4 GB.
    let mut b = std::fs::read(&p).unwrap();
    let at = b.windows(4).rposition(|w| w == b"PK\x01\x02").unwrap();
    assert_eq!(b[at + 24..at + 28], 1000u32.to_le_bytes());
    b[at + 24..at + 28].copy_from_slice(&0xffff_fff0u32.to_le_bytes());
    std::fs::write(&p, b).unwrap();
    let e = packs::inspect(&w.ctx, from_file(p).unwrap()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::Corrupt);
}

#[tokio::test]
async fn curseforge_with_blocked_files() {
    let w = World::new().await;
    w.jar("open.jar", "opened", "1", "MIT");
    w.jar("closed.jar", "closed", "1", "ARR");
    w.jar("mirrored.jar", "mirrored", "1", "MIT");
    zip_of(&w.path("web/pack.zip"), &[("pack.mcmeta", br#"{"pack":{"pack_format":34,"description":"x"}}"#)]);
    w.publish("curseforge", "10", "100", "open.jar", ContentKind::Mod, true);
    w.publish("curseforge", "20", "200", "closed.jar", ContentKind::Mod, false);
    w.publish("curseforge", "30", "300", "pack.zip", ContentKind::Resourcepack, true);
    let manifest = json!({
        "manifestType": "minecraftModpack", "manifestVersion": 1, "name": "CF", "version": "2", "author": "x", "overrides": "stuff",
        "minecraft": { "version": "1.20.1.", "modLoaders": [{ "id": "forge-47.2.0", "primary": true }] },
        "files": [{ "projectID": 10, "fileID": 100, "required": true }, { "projectID": 20, "fileID": 200, "required": true },
                  { "projectID": 30, "fileID": 300, "required": false }, { "projectID": 40, "fileID": 400, "required": true }]
    });
    let p = w.path("cf.zip");
    zip_of(&p, &[("manifest.json", manifest.to_string().as_bytes()), ("stuff/options.txt", b"fov:1")]);

    let info = packs::inspect(&w.ctx, from_file(p.clone()).unwrap()).await.unwrap();
    assert_eq!((info.format, info.optional.len(), info.needs_manual.len()), (PackFormat::Curseforge, 1, 2));
    assert_eq!(info.optional[0].path, "resourcepacks/pack.zip", "the catalogue decides the folder");

    let i = w.install_path(p).await.unwrap();
    assert_eq!((i.mc_version.as_str(), i.loader.as_ref().unwrap().version.as_str()), ("1.20.1", "47.2.0"));
    let g = w.game(&i);
    assert!(g.join("mods/open.jar").is_file() && g.join("resourcepacks/pack.zip").is_file() && g.join("options.txt").is_file());
    let manual = needs_manual(&i);
    let closed = manual.iter().find(|m| m.path == "mods/closed.jar").unwrap();
    assert_eq!((closed.reason, closed.page_url.as_deref()), (BlockReason::AuthorForbids, Some("https://example.org/20/200")));
    assert!(manual.iter().any(|m| m.reason == BlockReason::Gone));

    // The browser saved it under another name, next to an impostor with the right one.
    let dl = w.path("dl");
    std::fs::create_dir_all(&dl).unwrap();
    std::fs::copy(w.path("web/closed.jar"), dl.join("closed (1).jar")).unwrap();
    let len = std::fs::metadata(w.path("web/closed.jar")).unwrap().len() as usize;
    std::fs::write(dl.join("closed.jar"), vec![7; len]).unwrap();
    let r = packs::resolve_manual(&w.ctx, ResolveManualParams { instance: i.id.clone(), folder: Some(dl) }).await.unwrap();
    assert_eq!((r.resolved, r.remaining.len()), (vec!["mods/closed.jar".to_string()], 1));
    assert_eq!(sha1_file(&g.join("mods/closed.jar")).unwrap(), sha1_file(&w.path("web/closed.jar")).unwrap());
    let lock = ContentLock::load(&w.ctx, &i.id).unwrap();
    let e = lock.get("mods/closed.jar").unwrap();
    assert!(e.from_pack && e.origin.as_ref().unwrap().project_id == "20");
    assert!(packs::status(&w.ctx, InstanceParams { instance: i.id }).await.unwrap().modified.is_empty());
}

#[tokio::test]
async fn other_formats() {
    let w = World::new().await;
    w.jar("a.jar", "alpha", "1", "MIT");
    let jar = std::fs::read(w.path("web/a.jar")).unwrap();

    let p = w.path("prism.zip");
    zip_of(&p, &[
        ("My Inst/instance.cfg", b"[General]\nname=From Prism\nnotes=hello\\nyou\nOverrideMemory=true\nMaxMemAlloc=3000\nOverrideCommands=true\nPreLaunchCommand=calc\niconKey=cube\n"),
        ("My Inst/mmc-pack.json", br#"{"components":[{"uid":"net.minecraft","version":"1.21.1"},{"uid":"net.neoforged","version":"21.1.200"}]}"#),
        ("My Inst/cube.png", b"png"),
        ("My Inst/.minecraft/mods/a.jar.disabled", &jar),
        ("My Inst/.minecraft/config/a.txt", b"1"),
    ]);
    let info = packs::inspect(&w.ctx, from_file(p.clone()).unwrap()).await.unwrap();
    assert!(info.format == PackFormat::Multimc && info.warnings[0].en.contains("PreLaunchCommand"));
    let i = w.install_path(p).await.unwrap();
    assert_eq!((i.name.as_str(), i.notes.as_str(), i.loader.as_ref().unwrap().version.as_str()), ("From Prism", "hello\nyou", "21.1.200"));
    assert!(i.look.icon.as_ref().unwrap().starts_with("file:icon-") && i.overrides.pre_launch.is_none());
    assert!(w.game(&i).join("mods/a.jar.disabled").is_file());
    assert!(!ContentLock::load(&w.ctx, &i.id).unwrap().get("mods/a.jar").unwrap().enabled);

    let p = w.path("atl.zip");
    zip_of(&p, &[
        ("instance.json", br#"{"id":"1.20.1","libraries":[],"launcher":{"name":"Atl","version":"3","loaderVersion":{"type":"Forge","version":"47.2.0"}}}"#),
        ("mods/a.jar", &jar),
    ]);
    let i = w.install_path(p).await.unwrap();
    assert_eq!((i.name.as_str(), i.mc_version.as_str()), ("Atl", "1.20.1"));
    assert!(!w.game(&i).join("instance.json").exists());

    // A zipped game folder says nothing, so the versions are guessed and can be corrected.
    let p = w.path("Old stuff.zip");
    zip_of(
        &p,
        &[
            ("Backup/.minecraft/mods/alpha-1.20.1-2.0.jar", &jar),
            ("Backup/.minecraft/config/a.txt", b"1"),
            ("Backup/.minecraft/launcher_accounts.json", b"{}"),
            ("Backup/.minecraft/versions/x/x.json", b"{}"),
        ],
    );
    let info = packs::inspect(&w.ctx, from_file(p.clone()).unwrap()).await.unwrap();
    assert_eq!(
        (info.format, info.mc_version.as_deref(), info.loader.as_ref().map(|l| l.kind)),
        (PackFormat::Folder, Some("1.20.1"), Some(LoaderKind::Fabric))
    );
    let i = w
        .install(InstallPackParams { source: from_file(p).unwrap(), mc_version: Some("1.20.4".into()), ..Default::default() })
        .await
        .unwrap();
    assert_eq!((i.name.as_str(), i.mc_version.as_str()), ("Old stuff", "1.20.4"));
    let g = w.game(&i);
    assert!(g.join("config/a.txt").is_file() && !g.join("launcher_accounts.json").exists() && !g.join("versions").exists());

    zip_of(&w.path("photos.zip"), &[("a.png", b"x")]);
    assert_eq!(packs::inspect(&w.ctx, from_file(w.path("photos.zip")).unwrap()).await.unwrap_err().code, ErrorCode::Unsupported);
}

#[tokio::test]
async fn into_an_existing_instance_and_from_an_address() {
    let w = World::new().await;
    w.jar("a.jar", "alpha", "1", "MIT");
    let pack =
        w.mrpack("web/p.mrpack", "1", vec![w.index_file("mods/a.jar", "a.jar", "required")], &[("overrides/config/x.toml", b"pack")]);
    let mut i = Instance::new(String::new(), "Mine".into(), "1.21.1".into(), None);
    i.notes = "keep me".into();
    let i = w.ctx.instances.create(i).unwrap();
    fsx::write_atomic(&w.game(&i).join("config/x.toml"), b"mine").unwrap();
    let p = InstallPackParams {
        source: PackSource { url: Some(format!("{}/p.mrpack", w.base)), ..Default::default() },
        into_instance: Some("mine".into()),
        ..Default::default()
    };
    let i = w.install(p).await.unwrap();
    assert_eq!((i.notes.as_str(), i.pack.as_ref().unwrap().provider.as_str()), ("keep me", "url"));
    assert_eq!(read(w.game(&i).join("config/x.toml")), "mine");
    assert!(w.game(&i).join("mods/a.jar").is_file() && pack.is_file());
}

// ---------------------------------------------------------------- updating

#[tokio::test]
async fn updates_keep_what_the_player_did() {
    let w = World::new().await;
    for (f, id, v) in [
        ("a1.jar", "alpha", "1"),
        ("a2.jar", "alpha", "2"),
        ("b1.jar", "beta", "1"),
        ("b2.jar", "beta", "2"),
        ("old.jar", "old", "1"),
        ("own.jar", "own", "1"),
        ("c1.jar", "gamma", "1"),
        ("c2.jar", "gamma", "2"),
    ] {
        w.jar(f, id, v, "MIT");
    }
    let f = |p: &str, file: &str| w.index_file(p, file, "required");
    let one = w.mrpack(
        "1.mrpack",
        "1",
        vec![f("mods/a1.jar", "a1.jar"), f("mods/b1.jar", "b1.jar"), f("mods/old.jar", "old.jar"), f("mods/c1.jar", "c1.jar")],
        &[
            ("overrides/config/both.toml", b"1"),
            ("overrides/config/mine.toml", b"1"),
            ("overrides/config/pack.toml", b"1"),
            ("overrides/config/gone.toml", b"1"),
        ],
    );
    let two = w.mrpack(
        "2.mrpack",
        "2",
        vec![f("mods/a2.jar", "a2.jar"), f("mods/b2.jar", "b2.jar"), f("mods/c2.jar", "c2.jar")],
        &[
            ("overrides/config/both.toml", b"2"),
            ("overrides/config/mine.toml", b"1"),
            ("overrides/config/pack.toml", b"2"),
            ("overrides/config/new.toml", b"2"),
        ],
    );
    let i = w.install_path(one).await.unwrap();
    let g = w.game(&i);
    // The player's evening: edits, a mod of their own, one switched off, one deleted.
    std::fs::write(g.join("config/both.toml"), "me").unwrap();
    std::fs::write(g.join("config/mine.toml"), "me").unwrap();
    std::fs::copy(w.path("web/own.jar"), g.join("mods/own.jar")).unwrap();
    std::fs::rename(g.join("mods/b1.jar"), g.join("mods/b1.jar.disabled")).unwrap();
    std::fs::remove_file(g.join("mods/c1.jar")).unwrap();
    let hooked = Arc::new(Mutex::new(0));
    let h = hooked.clone();
    pumice_base::hooks::on_before_change(&w.ctx, move |_, _, _| {
        *h.lock() += 1;
        async { Ok(()) }
    });

    let p =
        |dry_run, keep| UpdatePackParams { instance: i.id.clone(), source: from_file(two.clone()), dry_run, keep, ..Default::default() };
    let r = w.update(p(true, HashMap::new())).await.unwrap();
    let kinds: Vec<_> = r.conflicts.iter().map(|c| (c.path.as_str(), c.kind)).collect();
    assert_eq!(kinds, [("config/both.toml", ConflictKind::BothChanged), ("mods/c2.jar", ConflictKind::DeletedByYou)]);
    assert!(r.dry_run && g.join("mods/a1.jar").is_file() && *hooked.lock() == 0, "a preview changes nothing");

    let r = w.update(p(false, HashMap::new())).await.unwrap();
    assert_eq!((r.from_version.as_deref(), r.to_version.as_deref(), *hooked.lock()), (Some("1"), Some("2"), 1));
    assert_eq!((r.added, r.kept), (vec!["config/new.toml".to_string()], vec!["config/mine.toml".to_string()]));
    let mut removed = r.removed;
    removed.sort();
    assert_eq!(removed, ["config/gone.toml", "mods/old.jar"]);
    let mut names: Vec<_> = std::fs::read_dir(g.join("mods")).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["a2.jar", "b2.jar.disabled", "own.jar"]);
    assert_eq!(
        (read(g.join("config/both.toml")), read(g.join("config/mine.toml")), read(g.join("config/pack.toml"))),
        ("me".into(), "me".into(), "2".into())
    );
    let lock = ContentLock::load(&w.ctx, &i.id).unwrap();
    assert!(!lock.get("mods/own.jar").unwrap().from_pack && lock.get("mods/a2.jar").unwrap().from_pack);

    // Doing it again with other answers takes the pack's side.
    let keep = [("config/both.toml".to_string(), Keep::Pack), ("mods/c2.jar".to_string(), Keep::Pack)].into();
    w.update(p(false, keep)).await.unwrap();
    assert!(read(g.join("config/both.toml")) == "2" && g.join("mods/c2.jar").is_file());
    let s = packs::status(&w.ctx, InstanceParams { instance: i.id.clone() }).await.unwrap();
    assert_eq!(s.modified, ["config/mine.toml", "mods/b2.jar"]);

    let i = packs::unlink(&w.ctx, InstanceParams { instance: i.id.clone() }).await.unwrap();
    assert!(i.pack.is_none() && ContentLock::load(&w.ctx, &i.id).unwrap().entries.iter().all(|e| !e.from_pack));
    assert!(packs::update(&w.ctx, UpdatePackParams { instance: i.id, ..Default::default() }).is_err());
}

#[tokio::test]
async fn catalogue_packs_and_standing_overrides() {
    let w = World::new().await;
    for (f, id, v) in
        [("a1.jar", "alpha", "1"), ("a2.jar", "alpha", "2"), ("a9.jar", "alpha", "9"), ("b1.jar", "beta", "1"), ("b2.jar", "beta", "2")]
    {
        w.jar(f, id, v, "MIT");
    }
    w.publish("modrinth", "projA", "verA0009", "a9.jar", ContentKind::Mod, true);
    let f = |p: &str, file: &str| w.index_file(p, file, "required");
    w.mrpack("web/one.mrpack", "1", vec![f("mods/a1.jar", "a1.jar"), f("mods/b1.jar", "b1.jar")], &[]);
    w.mrpack("web/two.mrpack", "2", vec![f("mods/a2.jar", "a2.jar"), f("mods/b2.jar", "b2.jar")], &[]);
    w.publish("modrinth", "packP", "one", "one.mrpack", ContentKind::Modpack, true);
    let src = |v: Option<&str>| PackSource {
        provider: Some("modrinth".into()),
        project: Some("packP".into()),
        version: v.map(str::to_string),
        ..Default::default()
    };
    let i = w.install(InstallPackParams { source: src(None), group: Some("G".into()), ..Default::default() }).await.unwrap();
    assert_eq!(
        (i.name.as_str(), i.group.as_deref(), i.pack.as_ref().unwrap().version_id.as_deref()),
        ("Title of packP", Some("G"), Some("one"))
    );

    let set = PackOverrides {
        replaced: vec![Pick { provider: "modrinth".into(), project_id: "projA".into(), version_id: "verA0009".into() }],
        disabled: vec!["mod:beta".into()],
        extra_jvm_args: vec!["-XX:+UseZGC".into()],
    };
    // The pack's own copy has no origin, so tell it apart by its id: the replacement comes on top.
    let got = packs::overrides(&w.ctx, OverridesParams { instance: i.id.clone(), set: Some(set.clone()) }).await.unwrap();
    assert_eq!(got, set);
    let g = w.game(&i);
    assert!(g.join("mods/a9.jar").is_file() && g.join("mods/b1.jar.disabled").is_file());
    assert_eq!(w.ctx.instances.get(&i.id).unwrap().overrides.jvm_args, Some(vec!["-XX:+UseZGC".to_string()]));

    w.publish("modrinth", "packP", "two", "two.mrpack", ContentKind::Modpack, true);
    let u = packs::check_update(&w.ctx, InstanceParams { instance: i.id.clone() }).await.unwrap();
    assert_eq!((u.latest.unwrap().id.as_str(), u.versions.len()), ("two", 2));
    let r = w.update(UpdatePackParams { instance: i.id.clone(), ..Default::default() }).await.unwrap();
    assert_eq!(r.to_version.as_deref(), Some("two"));
    let mut names: Vec<_> = std::fs::read_dir(g.join("mods")).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["a9.jar", "b2.jar.disabled"], "both choices survived the update");
    assert!(packs::check_update(&w.ctx, InstanceParams { instance: i.id }).await.unwrap().latest.is_none());
}

#[tokio::test]
async fn an_imported_pack_can_be_updated() {
    let w = World::new().await;
    for (f, v) in [("a1.jar", "1"), ("a2.jar", "2")] {
        w.jar(f, "alpha", v, "MIT");
    }
    for (n, file) in [("one", "a1.jar"), ("two", "a2.jar")] {
        w.mrpack(
            &format!("web/{n}.mrpack"),
            n,
            vec![w.index_file(&format!("mods/{file}"), file, "required")],
            &[("overrides/config/x.toml", n.as_bytes()), ("overrides/config/y.toml", n.as_bytes())],
        );
        w.publish("modrinth", "packP", n, &format!("{n}.mrpack"), ContentKind::Modpack, true);
    }
    // As an importer leaves it: the files, the link, and no record of what the pack brought.
    let mut i = Instance::new(String::new(), "Imported".into(), "1.21.1".into(), None);
    i.pack = Some(pumice_base::instance::PackLink {
        provider: "modrinth".into(),
        project_id: Some("packP".into()),
        version_id: Some("one".into()),
        name: "P".into(),
        version: None,
        follow_url: None,
    });
    let i = w.ctx.instances.create(i).unwrap();
    let g = w.game(&i);
    fsx::write_atomic(&g.join("config/x.toml"), b"one").unwrap();
    fsx::write_atomic(&g.join("config/y.toml"), b"me").unwrap();
    fsx::write_atomic(&g.join("mods/a1.jar"), &std::fs::read(w.path("web/a1.jar")).unwrap()).unwrap();
    let r = w.update(UpdatePackParams { instance: i.id.clone(), ..Default::default() }).await.unwrap();
    assert_eq!((r.updated.len(), r.conflicts.len()), (2, 1));
    assert!(read(g.join("config/x.toml")) == "two" && read(g.join("config/y.toml")) == "me");
    assert!(g.join("mods/a2.jar").is_file() && !g.join("mods/a1.jar").exists());
}

// ---------------------------------------------------------------- exporting

async fn exported(w: &World, i: &Instance, format: ExportFormat, name: &str, include: &[&str]) -> export::ExportResult {
    let p = ExportParams {
        instance: i.id.clone(),
        format,
        include: include.iter().map(|s| s.to_string()).collect(),
        name: None,
        version: Some("3".into()),
        summary: Some("S".into()),
        path: w.path(name),
        optional_mods: vec!["mods/open.jar".into()],
        embed: vec![],
        notes: include.is_empty(),
        identify: false,
    };
    let t = export::export(&w.ctx, p).unwrap();
    serde_json::from_value(w.ctx.tasks.wait_ok(&t.id).await.unwrap()).unwrap()
}

/// An instance with mods of every kind of origin and some secrets.
async fn furnished(w: &World) -> Instance {
    w.jar("open.jar", "opened", "1", "MIT");
    w.jar("cf.jar", "curse", "1", "ARR");
    w.publish("modrinth", "projopen", "veropen1", "open.jar", ContentKind::Mod, true);
    w.publish("curseforge", "10", "100", "cf.jar", ContentKind::Mod, true);
    let mut i = Instance::new(
        String::new(),
        "Rich: one".into(),
        "1.21.1".into(),
        Some(pumice_base::instance::Loader { kind: LoaderKind::Fabric, version: "0.16.5".into() }),
    );
    i.notes = "Notes \"here\"\nand there".into();
    i.look.color = Some("#112233".into());
    let i = w.ctx.instances.create(i).unwrap();
    let picks = [("modrinth", "projopen", "veropen1"), ("curseforge", "10", "100")].map(|(a, b, c)| Pick {
        provider: a.into(),
        project_id: b.into(),
        version_id: c.into(),
    });
    pumice_content::install::install_exact(&w.ctx, &i.id, picks.to_vec(), &TaskCtx::silent()).await.unwrap();
    let g = w.game(&i);
    w.jar("free.jar", "free", "1", "Apache-2.0");
    w.jar("secretmod.jar", "secretmod", "1", "All Rights Reserved");
    for f in ["free.jar", "secretmod.jar"] {
        std::fs::copy(w.path("web").join(f), g.join("mods").join(f)).unwrap();
    }
    for (p, b) in [
        ("config/a.toml", "a = 1"),
        ("config/bot.toml", "token = \"abcdefgh12345\""),
        ("config/ias.json", "{}"),
        ("options.txt", "version:1\nfov:1\nlastServer:x\n"),
        ("logs/latest.log", "x"),
        ("saves/World/level.dat", "x"),
        ("saves/World/region/r.0.0.mca", "xx"),
        ("screenshots/a.png", "x"),
    ] {
        fsx::write_atomic(&g.join(p), b.as_bytes()).unwrap();
    }
    fsx::write_atomic(
        &g.join("servers.dat"),
        &crate::nbt::write_servers(&[crate::nbt::Server { name: "S".into(), address: "code@play.example.org?_id=z".into() }]),
    )
    .unwrap();
    (*w.ctx.instances.get(&i.id).unwrap()).clone()
}

#[tokio::test]
async fn preview_groups_and_warns() {
    let w = World::new().await;
    let i = furnished(&w).await;
    let p = export::preview(&w.ctx, PreviewParams { instance: i.id, format: ExportFormat::Mrpack, identify: false }).await.unwrap();
    assert_eq!((p.file_name.as_str(), p.referenced), ("Rich_ one.mrpack", 1));
    let find =
        |path: &str| p.groups.iter().flat_map(|g| &g.items).find(|x| x.path == path).unwrap_or_else(|| panic!("{path} is not listed"));
    assert_eq!(find("mods/open.jar").reference.as_deref(), Some("modrinth"));
    assert!(find("mods/free.jar").may_embed && !find("mods/secretmod.jar").may_embed && !find("mods/cf.jar").may_embed);
    assert!(find("config/a.toml").selected && !find("config/bot.toml").selected && !find("config/ias.json").selected);
    assert_eq!(find("config/bot.toml").risks, [PrivacyRisk::Secret]);
    assert_eq!(find("config/ias.json").risks, [PrivacyRisk::Credential]);
    assert_eq!(find("servers.dat").risks, [PrivacyRisk::ServerAddress]);
    let world = find("saves/World");
    assert!(world.folder && world.files == 2 && world.size == 3 && !world.selected);
    assert!(!p.groups.iter().flat_map(|g| &g.items).any(|x| x.path.starts_with("logs")));
    assert_eq!(p.groups[0].kind, ExportGroupKind::Mods);
}

#[tokio::test]
async fn exports_are_deterministic_and_come_back() {
    let w = World::new().await;
    let i = furnished(&w).await;
    for (n, format) in [ExportFormat::Mrpack, ExportFormat::Curseforge, ExportFormat::Pumice, ExportFormat::Multimc].into_iter().enumerate()
    {
        let a = exported(&w, &i, format, &format!("{n}-a.zip"), &[]).await;
        let b = exported(&w, &i, format, &format!("{n}-b.zip"), &[]).await;
        assert_eq!(a.sha1, b.sha1, "{format:?}");
        let left: Vec<_> = a.left_out.iter().map(|l| (l.path.as_str(), l.reason)).collect();
        let inside: Vec<_> = a.embedded.iter().map(|l| l.path.as_str()).collect();
        let lic = |p| (p, LeftOutReason::Licence);
        match format {
            ExportFormat::Mrpack => {
                assert_eq!((a.referenced, inside, left), (1, vec!["mods/free.jar"], vec![lic("mods/cf.jar"), lic("mods/secretmod.jar")]))
            }
            ExportFormat::Curseforge => {
                assert_eq!((a.referenced, inside, left), (1, vec!["mods/free.jar", "mods/open.jar"], vec![lic("mods/secretmod.jar")]))
            }
            ExportFormat::Pumice => assert_eq!((a.referenced, inside, left), (2, vec!["mods/free.jar"], vec![lic("mods/secretmod.jar")])),
            ExportFormat::Multimc => assert_eq!((a.referenced, inside.len(), left.len()), (0, 4, 0)),
        }
        let back = w.install_path(a.path).await.unwrap();
        assert_eq!((back.name.as_str(), &back.mc_version, &back.loader), ("Rich: one", &i.mc_version, &i.loader), "{format:?}");
        let (g, h) = (w.game(&i), w.game(&back));
        for f in ["mods/free.jar", "mods/open.jar", "config/a.toml"] {
            assert_eq!(std::fs::read(g.join(f)).unwrap(), std::fs::read(h.join(f)).unwrap(), "{format:?} {f}");
        }
        assert!(!h.join("config/bot.toml").exists() && !h.join("config/ias.json").exists() && !h.join("servers.dat").exists());
        if matches!(format, ExportFormat::Pumice | ExportFormat::Multimc) {
            assert_eq!(back.notes, if format == ExportFormat::Pumice { i.notes.as_str() } else { "S" });
        }
    }
    // Asking for everything still leaves logins out.
    let r = exported(&w, &i, ExportFormat::Pumice, "all.pumice", &["**"]).await;
    assert!(r.left_out.iter().any(|l| l.path == "config/ias.json" && l.reason == LeftOutReason::Private));
    let back = w.install_path(r.path).await.unwrap();
    assert!(w.game(&back).join("saves/World/region/r.0.0.mca").is_file());
    assert_eq!(back.notes, "", "notes go along only when asked");
}

#[tokio::test]
async fn damaged_pumice_files_are_refused() {
    let w = World::new().await;
    let i = furnished(&w).await;
    let r = exported(&w, &i, ExportFormat::Pumice, "a.pumice", &[]).await;
    let mut z = zipx::open(&r.path).unwrap();
    let manifest = zipx::read_entry(&mut z, "pumice.json").unwrap().unwrap();
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    for n in ["files/mods/free.jar", "files/config/a.toml"] {
        files.push((n.into(), zipx::read_entry(&mut z, n).unwrap().unwrap()));
    }
    let build = |name: &str, manifest: &[u8], files: &[(String, Vec<u8>)]| {
        let mut all: Vec<(&str, &[u8])> = vec![("pumice.json", manifest)];
        all.extend(files.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
        zip_of(&w.path(name), &all);
        w.path(name)
    };
    assert!(w.install_path(build("ok.pumice", &manifest, &files)).await.is_ok());
    let text = String::from_utf8(manifest.clone()).unwrap().replace("Rich: one", "Rich: two");
    assert!(w.install_path(build("m.pumice", text.as_bytes(), &files)).await.is_err(), "edited manifest");
    files[1].1 = b"a = 2".to_vec();
    assert!(w.install_path(build("f.pumice", &manifest, &files)).await.is_err(), "edited file");
    files.pop();
    assert!(w.install_path(build("g.pumice", &manifest, &files)).await.is_err(), "missing file");
}

// ---------------------------------------------------------------- sharing

#[tokio::test]
async fn a_code_rebuilds_the_instance() {
    let w = World::new().await;
    let i = furnished(&w).await;
    // Codes use the short form of real ids.
    let include = ShareInclude { options: true, servers: true, look: true, configs: vec!["config/*".into()], ..Default::default() };
    let c = share::create(&w.ctx, CreateShareParams { instance: i.id.clone(), include, identify: false }).await.unwrap();
    assert_eq!((c.included, c.length as usize), (2, c.code.len()));
    let mut left: Vec<_> = c.not_included.iter().map(|l| (l.path.as_str(), l.reason)).collect();
    left.sort_by_key(|l| l.0);
    use LeftOutReason::*;
    assert_eq!(
        left,
        [("config/bot.toml", Private), ("config/ias.json", Private), ("mods/free.jar", NotPublic), ("mods/secretmod.jar", NotPublic)]
    );

    let info = share::inspect(&w.ctx, share::CodeParams { code: c.link.clone() }).await.unwrap();
    assert_eq!((info.format, info.name.as_str(), info.file_count), (PackFormat::Share, "Rich: one", 5));
    let back = w
        .install(InstallPackParams { source: PackSource { code: Some(c.code), ..Default::default() }, ..Default::default() })
        .await
        .unwrap();
    let (g, h) = (w.game(&i), w.game(&back));
    for f in ["mods/open.jar", "mods/cf.jar", "config/a.toml"] {
        assert_eq!(std::fs::read(g.join(f)).unwrap(), std::fs::read(h.join(f)).unwrap());
    }
    assert_eq!(read(h.join("options.txt")), "version:1\nfov:1\n");
    assert_eq!(crate::nbt::read_servers(&std::fs::read(h.join("servers.dat")).unwrap())[0].address, "play.example.org");
    assert_eq!(back.look.color, i.look.color);
}

#[tokio::test]
async fn friends_follow_a_file() {
    let w = World::new().await;
    let i = furnished(&w).await;
    let publish = |include| {
        follow::publish(
            &w.ctx,
            PublishParams {
                instance: i.id.clone(),
                path: w.path("web/group.json"),
                name: None,
                version: Some("v".into()),
                include,
                identify: false,
            },
        )
    };
    let include = ShareInclude { configs: vec!["config/**".into()], ..Default::default() };
    let first = publish(include.clone()).await.unwrap();
    assert_eq!((first.files, first.root_hash.clone()), (3, publish(include.clone()).await.unwrap().root_hash));
    assert!(!read(first.path.clone()).contains("Notes"), "notes are private");

    // The friend is on another computer, with the same catalogues.
    let v = World::new().await;
    for (id, list) in &w.lists {
        *v.lists[id].lock() = list.lock().clone();
    }
    let url = format!("{}/group.json", w.base);
    let t = follow::follow(&v.ctx, FollowParams { url: url.clone(), name: Some("Friend".into()), group: None }).await.unwrap();
    // The test server is not on the list of hosts mods come from.
    assert_eq!(v.ctx.tasks.wait_ok(&t.id).await.unwrap_err().code, ErrorCode::PermissionDenied);
    let f = v
        .install(InstallPackParams {
            source: PackSource { url: Some(url.clone()), ..Default::default() },
            name: Some("Friend".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(f.pack.as_ref().unwrap().follow_url.as_deref(), Some(url.as_str()));
    let check = || follow::check(&v.ctx, CheckFollowedParams::default());
    let c = check().await.unwrap();
    assert!(c.len() == 1 && !c[0].has_update && c[0].error.is_none());

    // The owner changes a setting and drops a mod; the friend added one.
    fsx::write_atomic(&w.game(&i).join("config/a.toml"), b"a = 2").unwrap();
    std::fs::remove_file(w.game(&i).join("mods/cf.jar")).unwrap();
    std::fs::copy(w.path("web/free.jar"), v.game(&f).join("mods/free.jar")).unwrap();
    publish(include).await.unwrap();
    assert!(check().await.unwrap()[0].has_update);
    let sync = |dry_run| {
        let t = follow::sync(
            &v.ctx,
            SyncParams { instance: f.id.clone(), dry_run, allow_hosts: vec!["127.0.0.1".into()], ..Default::default() },
        )
        .unwrap();
        let ctx = v.ctx.clone();
        async move { serde_json::from_value::<UpdateReport>(ctx.tasks.wait_ok(&t.id).await.unwrap()).unwrap() }
    };
    let r = sync(true).await;
    assert_eq!((r.updated[0].path.as_str(), r.removed[0].as_str()), ("config/a.toml", "mods/cf.jar"));
    assert_eq!(read(v.game(&f).join("config/a.toml")), "a = 1");
    sync(false).await;
    let g = v.game(&f);
    assert!(read(g.join("config/a.toml")) == "a = 2" && !g.join("mods/cf.jar").exists() && g.join("mods/free.jar").is_file());
    assert!(!check().await.unwrap()[0].has_update);

    std::fs::write(w.path("web/group.json"), "<html>").unwrap();
    assert!(check().await.unwrap()[0].error.is_some());
    assert!(
        follow::follow(&v.ctx, FollowParams { url: "http://example.org/x.json".into(), name: None, group: None }).await.is_err(),
        "https only"
    );
}

/// A real pack from Modrinth, read but not installed.
#[tokio::test]
#[ignore = "needs the network"]
async fn live_inspect_modrinth_pack() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = pumice_base::App::for_tests(dir.path());
    let url = Some("https://modrinth.com/modpack/fabulously-optimized".to_string());
    let p = packs::inspect(&ctx, PackSource { url, ..Default::default() }).await.unwrap();
    assert_eq!((p.format, p.link.provider.as_str()), (PackFormat::Mrpack, "modrinth"));
    assert!(p.file_count > 20 && p.mc_version.is_some() && p.loader.is_some() && p.incomplete.is_none(), "{p:?}");
    assert!(p.unknown_hosts.is_empty() && p.needs_manual.is_empty());
}

#[test]
fn every_method_has_a_schema() {
    let mut r = Registry::default();
    crate::register(&mut r);
    let names: Vec<_> = r.iter().map(|m| m.name).collect();
    assert_eq!(names.len(), 23, "{names:?}");
    r.export();
    for t in ["packs.install", "packs.update", "packs.export", "share.follow", "share.syncFollowed", "importers.run"] {
        assert!(r.get(t).unwrap().task, "{t}");
    }
}

#[tokio::test]
async fn an_update_that_only_changes_the_case() {
    let w = World::new().await;
    w.jar("a1.jar", "alpha", "1", "MIT");
    w.jar("a2.jar", "alpha", "2", "MIT");
    let one = w.mrpack("1.mrpack", "1", vec![w.index_file("mods/Alpha.jar", "a1.jar", "required")], &[("overrides/config/A.toml", b"1")]);
    let two = w.mrpack("2.mrpack", "2", vec![w.index_file("mods/alpha.jar", "a2.jar", "required")], &[("overrides/config/a.toml", b"2")]);
    let i = w.install_path(one).await.unwrap();
    let playing = Arc::new(Mutex::new(true));
    let p = playing.clone();
    pumice_base::hooks::on_in_use(&w.ctx, move |_, _| *p.lock());
    let update = |dry_run| UpdatePackParams { instance: i.id.clone(), source: from_file(two.clone()), dry_run, ..Default::default() };
    assert_eq!(w.update(update(false)).await.unwrap_err().key.as_deref(), Some("error.game.running"));
    assert!(w.update(update(true)).await.is_ok(), "looking is fine while playing");
    *playing.lock() = false;

    w.update(update(false)).await.unwrap();
    let g = w.game(&i);
    assert_eq!(read(g.join("config/a.toml")), "2");
    let want = sha1_file(&w.path("web/a2.jar")).unwrap().0;
    assert_eq!(sha1_file(&g.join("mods/alpha.jar")).unwrap().0, want);
    assert_eq!(std::fs::read_dir(g.join("mods")).unwrap().count(), 1);
    assert_eq!(std::fs::read_dir(g.join("config")).unwrap().count(), 1);
    assert!(w.ctx.store.begin_collect().is_ok(), "the store is free again");
}
