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
