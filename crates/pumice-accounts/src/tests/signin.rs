use super::fake::{CAPE, CLIENT, Lab, UUID};
use crate::{KeySource, for_launch, secrets};
use pumice_base::prelude::*;

fn key(e: &Error) -> &str {
    e.key.as_deref().unwrap_or("")
}

#[tokio::test]
async fn browser_sign_in_walks_the_whole_chain() {
    let lab = Lab::new().await;
    let mut events = lab.ctx.events.subscribe();
    let e = lab.call("accounts.addOffline", json!({"name": "Early"})).await.unwrap_err();
    assert_eq!((e.code, key(&e)), (ErrorCode::PermissionDenied, "error.accounts.offlineNeedsOwner"));

    let a = lab.sign_in().await.unwrap();
    assert_eq!((a["id"].as_str(), a["name"].as_str(), a["status"].as_str()), (Some(UUID), Some("Maxi"), Some("ok")));
    assert_eq!((a["active"].as_bool(), a["skinVariant"].as_str()), (Some(true), Some("classic")));
    assert_eq!((a["capes"][0]["id"].as_str(), a["capes"][0]["active"].as_bool()), (Some(CAPE), Some(true)));
    assert_eq!(lab.opened.lock().len(), 1);
    // The wardrobe starts with the skin the player already wears.
    let skins = lab.call("skins.list", Value::Null).await.unwrap();
    assert_eq!((skins.as_array().unwrap().len(), &skins[0]["sha1"], &skins[0]["wornBy"][0]), (1, &a["skin"], &a["id"]));
    assert!(std::iter::from_fn(|| events.try_recv().ok()).any(|e| matches!(e, Event::AccountsChanged)));

    let l = for_launch(&lab.ctx, None).await.unwrap();
    assert_eq!((l.uuid.as_str(), l.access_token.as_str(), l.user_type.as_str()), (UUID, "SECRET-mc-1", "msa"));
    assert_eq!((l.xuid.as_str(), l.client_id.as_str(), l.offline), ("2535", CLIENT, false));
    assert!(lab.accounts().await[0]["lastUsed"].is_i64());

    let s = lab.call("accounts.status", Value::Null).await.unwrap();
    assert_eq!((s["signInAvailable"].as_bool(), s["clientIdSource"].as_str()), (Some(true), Some("build")));
    assert_eq!((s["ownershipVerified"].as_bool(), s["storage"]["kind"].as_str()), (Some(true), Some("environment")));
    // The owner is known now, so offline accounts are allowed, even after signing out.
    lab.call("accounts.remove", json!({"account": "maxi"})).await.unwrap();
    lab.call("accounts.addOffline", json!({"name": "Early"})).await.unwrap();
    assert_eq!(for_launch(&lab.ctx, Some("Early")).await.unwrap().user_type, "legacy");
}

#[tokio::test]
async fn a_foreign_callback_does_not_end_the_sign_in() {
    let lab = Lab::new().await;
    let (id, redirect, state) = lab.start_browser().await;
    let get = |u: String| async { lab.ctx.net.client().get(u).send().await.unwrap().status().as_u16() };
    assert_eq!(get(format!("{redirect}/?code=SECRET-code&state=wrong")).await, 400);
    assert_eq!(lab.world.lock().count("/ms/token"), 0);
    assert_eq!(get(format!("{redirect}/?code=SECRET-code&state={state}")).await, 200);
    assert_eq!(lab.ctx.tasks.wait_ok(&id).await.unwrap()["name"], "Maxi");
}

#[tokio::test]
async fn sign_ins_can_be_cancelled_and_replaced() {
    let lab = Lab::new().await;
    let (first, ..) = lab.start_browser().await;
    let (second, ..) = lab.start_browser().await;
    assert!(lab.ctx.tasks.wait_ok(&first).await.unwrap_err().is_cancelled(), "a new sign-in replaces the old one");
    lab.call("accounts.loginCancel", json!({"loginId": second})).await.unwrap();
    assert!(lab.ctx.tasks.wait_ok(&second).await.unwrap_err().is_cancelled());
    assert!(lab.accounts().await.is_empty());
}

#[tokio::test]
async fn device_code_waits_slows_down_and_succeeds() {
    let lab = Lab::new().await;
    lab.world.lock().device.extend(["authorization_pending", "slow_down", "authorization_pending"]);
    let began = std::time::Instant::now();
    let s = lab.call("accounts.login", json!({"flow": "device"})).await.unwrap();
    assert_eq!(
        (s["userCode"].as_str(), s["url"].as_str()),
        (Some("ABCD-1234"), Some("https://www.microsoft.com/link"))
    );
    assert_eq!((s["browserOpened"].as_bool(), lab.opened.lock().len()), (Some(false), 0));
    let a = lab.ctx.tasks.wait_ok(s["loginId"].as_str().unwrap()).await.unwrap();
    assert_eq!(a["name"], "Maxi");
    assert_eq!(lab.world.lock().count("/ms/token"), 4);
    // 1 + 1 + 6 + 6 "seconds" of 5 ms each.
    assert!(began.elapsed().as_millis() >= 70, "slow_down adds five seconds");
}

#[tokio::test]
async fn device_code_refusals() {
    for (answer, want) in [
        ("expired_token", "error.accounts.codeExpired"),
        ("bad_verification_code", "error.accounts.codeExpired"),
        ("authorization_declined", "error.accounts.declined"),
        ("unauthorized_client", "error.accounts.appRejected"),
    ] {
        let lab = Lab::new().await;
        lab.world.lock().device.push_back(answer);
        let s = lab.call("accounts.login", json!({"flow": "device"})).await.unwrap();
        let e = lab.ctx.tasks.wait_ok(s["loginId"].as_str().unwrap()).await.unwrap_err();
        assert_eq!(key(&e), want, "{answer}");
        assert!(!e.message.contains("SECRET"));
    }
}

#[tokio::test]
async fn every_xbox_refusal_is_explained() {
    let lab = Lab::new().await;
    for (code, want) in [
        (2148916227u64, "banned"),
        (2148916229, "guardian"),
        (2148916233, "noProfile"),
        (2148916234, "terms"),
        (2148916235, "region"),
        (2148916236, "age"),
        (2148916237, "playtime"),
        (2148916238, "child"),
        (2148999999, "unknown"),
    ] {
        lab.world.lock().script(
            "/xsts",
            401,
            json!({"Identity": "0", "XErr": code, "Message": "", "Redirect": ""}).to_string(),
        );
        let e = lab.sign_in().await.unwrap_err();
        assert_eq!(key(&e), format!("error.accounts.xbox.{want}"));
        assert!(e.message.contains(&code.to_string()) && e.code == ErrorCode::AuthRequired);
    }
    assert!(lab.accounts().await.is_empty());

    // An expired Xbox token restarts the chain once, silently.
    lab.world.lock().script("/xsts", 401, r#"{"XErr":2148916262}"#);
    assert!(lab.sign_in().await.is_ok());
    // An empty body, twice in a row.
    lab.world.lock().script("/xsts", 401, "");
    lab.world.lock().script("/xsts", 401, "");
    assert_eq!(key(&lab.sign_in().await.unwrap_err()), "error.accounts.xboxRejected");
}

#[tokio::test]
async fn ownership_and_approval() {
    let lab = Lab::new().await;
    for (products, want) in [
        (vec![], "error.accounts.notOwned"),
        (vec!["product_minecraft", "game_minecraft"], "error.accounts.noPlayerName"),
        (vec!["product_game_pass_pc"], "error.accounts.gamePassFirstRun"),
    ] {
        {
            let mut w = lab.world.lock();
            (w.has_profile, w.products) = (false, products);
        }
        assert_eq!(key(&lab.sign_in().await.unwrap_err()), want);
    }
    assert!(!lab.call("accounts.status", Value::Null).await.unwrap()["ownershipVerified"].as_bool().unwrap());
    for (body, want) in [
        (
            r#"{"errorMessage":"Invalid app registration, see https://aka.ms/AppRegInfo for more information"}"#,
            "error.accounts.notApproved",
        ),
        (r#"{"details":{"reason":"ACCOUNT_SUSPENDED"}}"#, "error.accounts.suspended"),
        ("<html>The request is blocked</html>", "error.accounts.minecraftRejected"),
    ] {
        lab.world.lock().script("/mc/authentication/login_with_xbox", 403, body);
        assert_eq!(key(&lab.sign_in().await.unwrap_err()), want);
    }
    // Game Pass players have a profile and an empty shop list.
    {
        let mut w = lab.world.lock();
        (w.has_profile, w.products) = (true, vec![]);
    }
    assert!(lab.sign_in().await.is_ok());
}

#[tokio::test]
async fn renewal_happens_once_and_keeps_the_rotated_token() {
    let mut lab = Lab::new().await;
    lab.sign_in().await.unwrap();
    lab.age_token(5).await;
    assert_eq!(lab.accounts().await[0]["status"], "expiring");
    let before = lab.world.lock().count("/ms/token");
    lab.world.lock().name = "NewName".into();
    let all = futures_util::future::join_all((0..5).map(|_| for_launch(&lab.ctx, None))).await;
    assert!(all.iter().all(|a| a.as_ref().unwrap().access_token == "SECRET-mc-3"));
    assert_eq!(all[0].as_ref().unwrap().name, "NewName");
    assert_eq!(lab.world.lock().count("/ms/token"), before + 1, "five starts, one renewal");

    // The new refresh token survives a restart.
    lab.age_token(5).await;
    lab.restart();
    assert_eq!(for_launch(&lab.ctx, None).await.unwrap().access_token, "SECRET-mc-5");
    // A fresh token is used as it is.
    let before = lab.world.lock().log.len();
    for_launch(&lab.ctx, None).await.unwrap();
    assert_eq!(lab.world.lock().log.len(), before);
    // Between ten minutes and four hours it is renewed early, but not at any price.
    lab.age_token(60).await;
    lab.world.lock().down = true;
    let l = for_launch(&lab.ctx, None).await.unwrap();
    assert_eq!((l.access_token.as_str(), l.offline), ("SECRET-mc-6", false));
}

#[tokio::test]
async fn a_failed_chain_does_not_lose_the_new_refresh_token() {
    let mut lab = Lab::new().await;
    lab.sign_in().await.unwrap();
    lab.age_token(-5).await;
    for _ in 0..3 {
        lab.world.lock().script("/xbl", 503, "<html>down</html>");
    }
    // The services are down, not the account: the game starts in offline mode.
    let l = for_launch(&lab.ctx, None).await.unwrap();
    assert!(l.offline);
    lab.restart();
    assert!(!for_launch(&lab.ctx, None).await.unwrap().offline);
}

#[tokio::test]
async fn a_revoked_sign_in_is_expired_until_the_next_one() {
    let lab = Lab::new().await;
    lab.sign_in().await.unwrap();
    lab.age_token(5).await;
    lab.world.lock().refresh = "SECRET-revoked".into();
    let e = for_launch(&lab.ctx, None).await.unwrap_err();
    assert_eq!((e.code, key(&e)), (ErrorCode::AuthRequired, "error.accounts.signInAgain"));
    let a = lab.accounts().await;
    assert_eq!(
        (a[0]["status"].as_str(), a[0]["reason"]["key"].as_str()),
        (Some("expired"), Some("accounts.reason.signInExpired"))
    );
    lab.sign_in().await.unwrap();
    assert_eq!((lab.accounts().await.len(), lab.accounts().await[0]["status"].as_str()), (1, Some("ok")));
}

#[tokio::test]
async fn without_a_network_the_game_still_starts() {
    let mut lab = Lab::new().await;
    lab.sign_in().await.unwrap();
    lab.age_token(-5).await;
    lab.restart();
    lab.world.lock().down = true;
    let mut events = lab.ctx.events.subscribe();
    let l = for_launch(&lab.ctx, None).await.unwrap();
    assert_eq!((l.name.as_str(), l.uuid.as_str(), l.offline, l.access_token.as_str()), ("Maxi", UUID, true, "0"));
    assert!(std::iter::from_fn(|| events.try_recv().ok()).any(|e| matches!(e, Event::Notice { .. })));
    assert_eq!(lab.accounts().await[0]["status"], "expiring", "nothing is wrong with the account");
}

#[tokio::test]
async fn builds_without_a_client_id() {
    let lab = Lab::new().await;
    lab.rewire(|w| w.build_client_id = None);
    let s = lab.call("accounts.status", Value::Null).await.unwrap();
    assert_eq!(
        (s["signInAvailable"].as_bool(), s["reason"]["key"].as_str()),
        (Some(false), Some("error.accounts.notConfigured"))
    );
    assert!(s["docsUrl"].as_str().unwrap().ends_with("docs/microsoft-login.md"));
    assert_eq!(lab.call("accounts.login", json!({})).await.unwrap_err().code, ErrorCode::Unsupported);
    assert_eq!(
        key(&lab.call("accounts.addOffline", json!({"name": "Alex"})).await.unwrap_err()),
        "error.accounts.offlineNeedsConfirmation"
    );
    lab.ctx.settings.patch(&json!({"ownsGame": true})).unwrap();
    lab.call("accounts.addOffline", json!({"name": "Alex"})).await.unwrap();

    lab.ctx.settings.patch(&json!({"modules": {"accounts": {"clientId": "nonsense"}}})).unwrap();
    assert_eq!(key(&lab.call("accounts.login", json!({})).await.unwrap_err()), "error.accounts.badClientId");
    lab.ctx.settings.patch(&json!({"modules": {"accounts": {"clientId": CLIENT}}})).unwrap();
    assert_eq!(lab.call("accounts.status", Value::Null).await.unwrap()["clientIdSource"], "settings");
    // The rule is the build's, not the button's: it also applies to accounts added before.
    assert_eq!(for_launch(&lab.ctx, None).await.unwrap_err().code, ErrorCode::PermissionDenied);
    assert_eq!(lab.accounts().await[0]["status"], "needsAttention");
}

#[tokio::test]
async fn switching_ordering_and_removing() {
    let lab = Lab::new().await;
    assert_eq!(key(&for_launch(&lab.ctx, None).await.unwrap_err()), "error.accounts.none");
    lab.sign_in().await.unwrap();
    let add = |name: &'static str| lab.call("accounts.addOffline", json!({"name": name, "setActive": false}));
    let steve = add("Steve").await.unwrap();
    assert_eq!(
        (steve["id"].as_str(), steve["status"].as_str()),
        (Some("5627dd98-e6be-3c21-b8a8-e92344183641"), Some("offline"))
    );
    add("Alex_2").await.unwrap();
    add("Steve").await.unwrap();
    assert_eq!(lab.accounts().await.len(), 3, "the same name is the same account");
    assert_eq!(key(&add("no spaces").await.unwrap_err()), "error.accounts.badName");
    lab.call("accounts.addOffline", json!({"name": "no spaces", "allowAnyName": true, "setActive": false}))
        .await
        .unwrap();

    let names = |v: Vec<Value>| v.iter().map(|a| a["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    lab.call("accounts.reorder", json!({"ids": [steve["id"], UUID]})).await.unwrap();
    assert_eq!(names(lab.accounts().await), ["Steve", "Maxi", "Alex_2", "no spaces"]);
    lab.call("accounts.setActive", json!({"account": "alex_2"})).await.unwrap();
    assert_eq!(for_launch(&lab.ctx, None).await.unwrap().name, "Alex_2");
    assert_eq!(for_launch(&lab.ctx, Some(UUID)).await.unwrap().name, "Maxi", "an instance can use another account");
    lab.call("accounts.remove", json!({"account": "Alex_2"})).await.unwrap();
    let left = lab.accounts().await;
    assert_eq!(left.iter().filter(|a| a["active"] == true).count(), 1, "another account takes over");
    lab.call("accounts.remove", json!({"account": UUID})).await.unwrap();
    assert!(crate::session::Tokens::load(&lab.ctx, UUID).await.unwrap().is_none(), "tokens go with the account");
    assert_eq!(for_launch(&lab.ctx, Some(UUID)).await.unwrap_err().code, ErrorCode::NotFound);
}

#[tokio::test]
async fn without_a_keychain_the_sign_in_lasts_until_exit() {
    let mut lab = Lab::with_keys(KeySource::None("no keychain service is running".into())).await;
    lab.sign_in().await.unwrap();
    assert_eq!(lab.accounts().await[0]["status"], "ok");
    let s = lab.call("accounts.status", Value::Null).await.unwrap();
    assert_eq!((s["storage"]["kind"].as_str(), s["storage"]["persistent"].as_bool()), (Some("memory"), Some(false)));
    assert!(!lab.dir.path().join("accounts.bin").exists());
    lab.restart();
    let a = lab.accounts().await;
    assert_eq!(
        (a[0]["status"].as_str(), a[0]["reason"]["key"].as_str()),
        (Some("expired"), Some("accounts.reason.notSaved"))
    );
    assert_eq!(for_launch(&lab.ctx, None).await.unwrap_err().code, ErrorCode::AuthRequired);
}

#[tokio::test]
async fn other_crates_can_keep_secrets() {
    let lab = Lab::new().await;
    lab.sign_in().await.unwrap();
    let (read, write) = (secrets::reader(), secrets::writer());
    assert_eq!(read(lab.ctx.clone(), "curseforge".into()).await.unwrap(), None);
    write(lab.ctx.clone(), "curseforge".into(), Some("SECRET-key".into())).await.unwrap();
    assert_eq!(read(lab.ctx.clone(), "curseforge".into()).await.unwrap().as_deref(), Some("SECRET-key"));
    write(lab.ctx.clone(), "curseforge".into(), None).await.unwrap();
    assert_eq!(read(lab.ctx.clone(), "curseforge".into()).await.unwrap(), None);
    // Account tokens are out of reach.
    assert!(secrets::get(&lab.ctx, &format!("account:{UUID}")).await.is_err());
}

/// Every log line of this test program, at every level.
#[derive(Clone, Default)]
struct Capture(Arc<parking_lot::Mutex<Vec<u8>>>);

impl std::io::Write for Capture {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn no_token_ever_gets_out() {
    let logs = Capture::default();
    let sink = logs.clone();
    // For the whole process: blocking threads log too, and the other tests may as well be checked.
    tracing_subscriber::fmt().with_max_level(tracing::Level::TRACE).with_writer(move || sink.clone()).init();

    let lab = Lab::new().await;
    let mut events = lab.ctx.events.subscribe();
    let mut seen = String::new();
    let mut see = |what: &dyn std::fmt::Debug| seen.push_str(&format!("{what:?}\n"));

    see(&lab.sign_in().await);
    see(&for_launch(&lab.ctx, None).await);
    see(&crate::session::Tokens::load(&lab.ctx, UUID).await);
    secrets::put(&lab.ctx, "curseforge", "SECRET-key".to_string().into()).await.unwrap();
    see(&secrets::get(&lab.ctx, "curseforge").await);
    let skin = lab.accounts().await[0]["skin"].clone();
    see(&lab.run("skins.apply", json!({"skin": skin})).await);

    // Answers that quote tokens, are not JSON, or have the wrong shape.
    for (path, status, body) in [
        ("/ms/token", 400, r#"{"error":"SECRET-odd","error_description":"SECRET-text"}"#),
        ("/ms/token", 200, r#"{"access_token":{"SECRET-a":"SECRET-b"}}"#),
        ("/xbl", 200, r#"{"Token":"SECRET-t","DisplayClaims":"SECRET-c"}"#),
        ("/xsts", 401, r#"{"XErr":"SECRET-x"}"#),
        ("/mc/authentication/login_with_xbox", 200, r#"{"access_token":"SECRET-m","expires_in":"SECRET-n"}"#),
        ("/mc/authentication/login_with_xbox", 403, r#"{"errorMessage":"SECRET-identity"}"#),
        ("/mc/minecraft/profile", 400, "SECRET-bearer"),
    ] {
        lab.world.lock().script(path, status, body);
        see(&lab.sign_in().await);
        // Whatever was left unused must not reach the next round.
        lab.world.lock().scripted.clear();
    }
    lab.world.lock().refresh = "SECRET-revoked".into();
    see(&lab.run("accounts.refresh", json!({})).await);
    for m in ["accounts.list", "accounts.status", "skins.list", "skins.current"] {
        see(&lab.call(m, json!({})).await);
    }
    while let Ok(e) = events.try_recv() {
        see(&e);
        see(&serde_json::to_string(&e).unwrap());
    }
    assert!(!seen.contains("SECRET"), "{seen}");
    let logs = String::from_utf8_lossy(&logs.0.lock()).into_owned();
    assert!(logs.contains("task failed"), "logging was captured");
    assert!(!logs.contains("SECRET"), "{logs}");

    // Every file of the data folder, the database included.
    let mut files = 0;
    let mut todo = vec![lab.dir.path().to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() {
                todo.push(e.path());
                continue;
            }
            let bytes = std::fs::read(e.path()).unwrap();
            assert!(!bytes.windows(6).any(|w| w == b"SECRET"), "{} contains a token", e.path().display());
            files += 1;
        }
    }
    assert!(
        files >= 4 && lab.dir.path().join("accounts.json").exists() && lab.dir.path().join("accounts.bin").exists()
    );
}
