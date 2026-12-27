//! Against the real services. Run with `cargo test -p pumice-content live_ -- --ignored`.

use crate::model::*;
use crate::resolve::{self, InstallItem};
use crate::scan::tests::app;
use crate::search::{self, SearchParams};
use crate::source::{self, LocalFile, Source, VersionQuery};
use crate::{curseforge, graph, hangar, manage, mixins, modrinth, shaders};
use pumice_base::assets::AssetRegistry;
use pumice_base::content::ContentKind;
use pumice_base::instance::LoaderKind;
use pumice_base::prelude::*;

fn params(v: Value) -> SearchParams {
    serde_json::from_value(v).unwrap()
}

#[tokio::test]
#[ignore = "network"]
async fn live_modrinth_catalogue() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    let r = search::search(
        &ctx,
        params(json!({"query": "sodium", "gameVersions": ["1.20.1"], "loaders": ["fabric"], "environment": "client", "openSource": false})),
    )
    .await
    .unwrap();
    assert_eq!(r.hits[0].project_id, "AANobbMI");
    assert!(r.providers[0].error.is_none() && r.next.is_some());
    let r = search::search(&ctx, params(json!({"sort": "downloads", "dependsOn": "fabric-api", "excludeCategories": ["library"], "maxSize": 2000000, "noDependencies": false, "limit": 10}))).await.unwrap();
    assert!(
        !r.hits.is_empty() && r.hits.iter().all(|h| h.size.is_some_and(|s| s <= 2_000_000) && !h.categories.iter().any(|c| c == "library"))
    );
    eprintln!("depends on fabric-api: {} of {}", r.hits.len(), r.providers[0].total);
    let r = search::search(
        &ctx,
        params(json!({"kind": "shaderpack", "shaderLoaders": ["iris"], "performance": ["low"], "licenses": [], "limit": 5})),
    )
    .await
    .unwrap();
    assert!(!r.hits.is_empty() && r.hits.iter().all(|h| h.performance == Some(PerformanceImpact::Low)));

    let p = modrinth::project(&ctx, "iris").await.unwrap();
    assert!(!p.body.is_empty() && !p.team.is_empty() && !p.links.is_empty() && !p.gallery.is_empty());
    let v = search::versions(&ctx, serde_json::from_value(json!({"provider": "modrinth", "projectId": "iris", "instance": "i"})).unwrap())
        .await
        .unwrap();
    assert!(v.recommended.is_some() && v.compatible.len() < v.versions.len());
    assert!(!search::categories(&ctx, serde_json::from_value(json!({"kind": "shaderpack"})).unwrap()).await.unwrap().is_empty());
    assert!(!source::get(&ctx, "modrinth").unwrap().changelog(&ctx, "AANobbMI", "P6SEPTir").await.unwrap().is_empty());

    let mut assets = AssetRegistry::default();
    crate::register_assets(&mut assets);
    let a = assets.serve(&ctx, &crate::icons::remote_url(&p.gallery[0].url, 320)).await.unwrap();
    assert!(a.mime == "image/jpeg" || a.mime == "image/png", "{}", a.mime);
}

#[tokio::test]
#[ignore = "network"]
async fn live_modrinth_install_and_analyse() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    ctx.instances.update("i", |i| i.loader.as_mut().unwrap().version = "0.16.14".into()).unwrap();
    let inst = ctx.instances.get("i").unwrap();
    let s = shaders::support(&ctx, shaders::ShaderParams { instance: "i".into() }).await.unwrap();
    assert!(!s.ready && s.suggestions.len() == 2 && s.suggestions.iter().all(|x| x.version_id.is_some()));
    let items: Vec<InstallItem> = ["modmenu", "entityculling", "lithium", "iris", "sodium-extra"]
        .iter()
        .map(|p| InstallItem { provider: "modrinth".into(), project_id: p.to_string(), version_id: None, kind: None })
        .collect();
    let t = std::time::Instant::now();
    let out = resolve::run(&ctx, &inst, &items, false, false, &TaskCtx::silent()).await.unwrap();
    eprintln!("installed {:?} in {:?}", out.plan.steps.iter().map(|s| s.file_name.as_str()).collect::<Vec<_>>(), t.elapsed());
    assert!(out.installed.iter().any(|e| e.dependency && e.mod_ids.iter().any(|m| m == "sodium")));

    let g = graph::graph(&ctx, serde_json::from_value(json!({"instance": "i"})).unwrap()).await.unwrap();
    for p in &g.problems {
        eprintln!("{:?} {}", p.kind, p.message);
    }
    assert!(!g.problems.iter().any(|p| p.kind == graph::ProblemKind::Missing), "everything needed was installed");
    let m = mixins::report(&ctx, serde_json::from_value(json!({"instance": "i"})).unwrap()).await.unwrap();
    eprintln!("{} mods with mixins, {} shared classes, {} ms", m.mods.len(), m.overlaps.len(), m.elapsed_ms);
    for o in m.overlaps.iter().take(4) {
        eprintln!(
            "  {} {:?} {:?} {:?}",
            o.label,
            o.risk,
            o.mods,
            o.methods.iter().take(2).map(|m| (&m.method, m.risk)).collect::<Vec<_>>()
        );
    }
    assert!(m.mods.iter().any(|x| x.id == "sodium") && !m.overlaps.is_empty() && m.skipped.is_empty());
    assert!(shaders::support(&ctx, shaders::ShaderParams { instance: "i".into() }).await.unwrap().ready);

    // Forget the origins, find them again, and look for updates.
    let mut lock = pumice_base::content::ContentLock::load(&ctx, "i").unwrap();
    lock.entries.iter_mut().for_each(|e| e.origin = None);
    lock.save(&ctx, "i").unwrap();
    let r = manage::identify_now(&ctx, &inst, &[], &TaskCtx::silent()).await.unwrap();
    assert!(r.unknown.is_empty() && r.errors.is_empty(), "{r:?}");
    let u = manage::check_updates(&ctx, manage::CheckUpdatesParams { instance: "i".into(), paths: vec![] }).await.unwrap();
    // Iris asks for one exact Sodium, which need not be the newest.
    assert!(
        u.updates.iter().all(|x| x.name == "Sodium" && x.version.changelog.is_none()) && u.errors.is_empty() && u.checked == 7,
        "{u:?}"
    );
}

/// The vector of the research document: the JEI jar on Modrinth and its fingerprint on CurseForge.
#[tokio::test]
#[ignore = "network"]
async fn live_murmur2_vector() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), Some(LoaderKind::Fabric));
    // jei-1.21.1-neoforge-19.76.1.484.jar, file 9882346 on CurseForge.
    let v = modrinth::version(&ctx, "Eynzc0hl").await.unwrap();
    let bytes = ctx.net.get_bytes(v.primary().unwrap().url.as_deref().unwrap()).await.unwrap();
    assert_eq!(curseforge::murmur2(&bytes), 1_689_620_462);
}

#[tokio::test]
#[ignore = "network"]
async fn live_hangar() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = app(dir.path(), None);
    let r = search::search(
        &ctx,
        params(json!({"kind": "plugin", "providers": ["hangar"], "query": "viaversion", "loaders": ["paper"], "gameVersions": ["1.21.1"]})),
    )
    .await
    .unwrap();
    let via = r.hits.iter().find(|h| h.slug == "ViaVersion").expect("ViaVersion is on Hangar");
    let h = hangar::Hangar;
    let p = h.project(&ctx, &via.project_id).await.unwrap();
    assert!(!p.body.is_empty() && !p.links.is_empty());
    eprintln!("team: {:?}", p.team.iter().map(|m| (&m.name, &m.role)).collect::<Vec<_>>());
    assert!(p.team.iter().any(|m| m.role == "Owner"));
    let q = VersionQuery { game_versions: vec!["1.21.1".into()], loaders: vec!["paper".into()] };
    let v = source::best(h.versions(&ctx, &via.project_id, &q).await.unwrap()).unwrap();
    assert_eq!(v.channel, Channel::Release);
    assert_eq!(h.exact(&ctx, &[(v.project_id.clone(), v.id.clone())]).await.unwrap()[0].number, v.number);

    let pick = crate::install::Pick { provider: "hangar".into(), project_id: v.project_id.clone(), version_id: v.id.clone() };
    let e = crate::install::install_exact(&ctx, "i", vec![pick], &TaskCtx::silent()).await.unwrap().remove(0);
    assert_eq!((e.kind, e.path.starts_with("plugins/")), (ContentKind::Plugin, true));
    let file = LocalFile { disk: ctx.paths.game_dir("i").join(&e.path), sha1: e.sha1.clone(), kind: ContentKind::Plugin };
    assert_eq!(h.identify(&ctx, &[file]).await.unwrap()[&e.sha1].id, v.id);

    // Two sources in one search.
    let r = search::search(&ctx, params(json!({"kind": "plugin", "query": "viaversion", "limit": 10}))).await.unwrap();
    assert!(r.providers.len() == 2 && r.providers.iter().all(|p| p.error.is_none()));
    assert!(r.hits.iter().any(|h| !h.also_on.is_empty()), "ViaVersion is on both");
}
