//! Against the real services, without any account: what they answer to strangers.

use crate::{Secret, chain, msa};
use pumice_base::prelude::*;

fn lab() -> (tempfile::TempDir, Ctx, Registry) {
    let dir = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(dir.path());
    let mut api = Registry::default();
    crate::register(&mut api);
    (dir, ctx, api)
}

#[tokio::test]
#[ignore = "needs the network"]
async fn live_public_skins() {
    let (_dir, ctx, api) = lab();
    let s = api.call(&ctx, "skins.add", json!({"player": "jeb_"})).await.unwrap();
    assert_eq!(s["name"], "jeb_");
    let e = api.call(&ctx, "skins.add", json!({"player": "zz_no_such_name_"})).await.unwrap_err();
    assert_eq!(e.key.as_deref(), Some("error.skins.noPlayer"), "{e:?}");
}

#[tokio::test]
#[ignore = "needs the network"]
async fn live_catalogue() {
    let (_dir, ctx, api) = lab();
    let mut assets = pumice_base::assets::AssetRegistry::default();
    crate::register_assets(&mut assets);
    for p in [json!({}), json!({"sort": "new"}), json!({"category": "knights"}), json!({"query": "jeb_"}), json!({"query": "pirate"})] {
        let mut skins = Vec::new();
        let mut ask = p.clone();
        // A site that answers late is on the second page.
        for _ in 0..2 {
            let page = api.call(&ctx, "skins.catalogue", ask.clone()).await.unwrap();
            assert_eq!(page["unavailable"], json!([]), "{p}");
            skins.extend(page["skins"].as_array().unwrap().clone());
            ask["cursor"] = page["next"].clone();
        }
        assert!(skins.len() > 8, "{p}: {}", skins.len());
        for site in ["photo2skin", "mcSkinsFree"] {
            if let Some(s) = skins.iter().find(|s| s["site"] == site) {
                assets.serve(&ctx, &format!("/skin/catalogue/{}.png", s["id"].as_str().unwrap())).await.unwrap();
            }
        }
        // Common words are player names too.
        assert_eq!(skins[0]["site"] == "player", p["query"] != Value::Null, "{p}");
    }
}

#[tokio::test]
#[ignore = "needs the network"]
async fn live_refusals() {
    let (_dir, ctx, _) = lab();
    // A well-formed id that nobody registered.
    let id = "c0a80101-1111-4222-8333-444444444444";
    let e = msa::device_code(&ctx, id).await.unwrap_err();
    assert_eq!(e.key.as_deref(), Some("error.accounts.appRejected"), "{e:?}");
    assert!(e.message.contains("AADSTS"), "{e:?}");
    let e = msa::refresh(&ctx, id, &"nothing".to_string().into()).await.unwrap_err();
    assert!(matches!(e, msa::Refusal::NeedsSignIn | msa::Refusal::Failed(_)), "{e:?}");
    let e = chain::session(&ctx, &"nothing".to_string().into(), &TaskCtx::silent()).await.unwrap_err();
    assert_eq!(e.key.as_deref(), Some("error.accounts.xboxRejected"), "{e:?}");
    let e = chain::profile(&ctx, &Secret::new("nothing".into())).await.unwrap_err();
    assert_eq!(e.key.as_deref(), Some("error.accounts.minecraftRejected"), "{e:?}");
}
