mod common;

use common::*;
use minisign::{KeyAlgorithm, KeyPair, SecretKey};
use pumice_base::prelude::*;
use pumice_extend::index::{self, IndexConfig, IndexStatus, PluginEntry};
use std::io::Cursor;

fn keys() -> KeyPair {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
}

fn sign(sk: &SecretKey, data: &[u8]) -> String {
    minisign::sign(None, sk, Cursor::new(data), Some("test"), None).unwrap().into_string()
}

const DAY: i64 = 86_400_000;

#[test]
fn index_signature_tampering_and_rollback() {
    let (k, evil) = (keys(), keys());
    let trust = vec![k.pk.to_base64()];
    let text = json!({ "serial": 7, "expires": now_ms() + DAY, "items": [{ "id": "a.b", "name": "A", "versions": [] }, { "from": "the future" }] }).to_string();
    let sig = sign(&k.sk, text.as_bytes());
    let read = |t: &str, s: Option<&str>, keys: &[String], seen| index::read::<PluginEntry>(t, s, keys, seen, now_ms());
    let ok = read(&text, Some(&sig), &trust, 7).unwrap();
    assert_eq!((ok.status, ok.items.len()), (IndexStatus::Verified, 1));
    // The next key works too, during a rotation.
    assert!(read(&text, Some(&sig), &[evil.pk.to_base64(), trust[0].clone()], 0).is_ok());
    assert!(read(&text.replace("a.b", "a.c"), Some(&sig), &trust, 0).is_err(), "changed text");
    assert!(read(&text, Some(&sign(&evil.sk, text.as_bytes())), &trust, 0).is_err(), "wrong key");
    assert!(read(&text, None, &trust, 0).is_err(), "no signature");
    assert!(read(&text, Some("garbage"), &trust, 0).is_err());
    assert!(read(&text, Some(&sig), &trust, 8).is_err(), "an older index than the one seen before");
    let old = json!({ "serial": 9, "expires": now_ms() - 1, "items": [] }).to_string();
    let expired = read(&old, Some(&sign(&k.sk, old.as_bytes())), &trust, 0).unwrap();
    assert_eq!(expired.status, IndexStatus::Expired);
    assert!(expired.status.usable().is_err());
    assert_eq!(read(&text, None, &[], 0).unwrap().status, IndexStatus::Unsigned);
}

struct World {
    e: Env,
    web: Web,
    project: KeyPair,
    author: KeyPair,
    versions: Vec<Value>,
    serial: u64,
}

const ID: &str = "com.test.idx";

impl World {
    async fn new() -> Self {
        let (e, web, project, author) = (env(), Web::start().await, keys(), keys());
        e.ctx.set_ext(IndexConfig {
            plugins: format!("{}/plugins.json", web.base),
            themes: format!("{}/themes.json", web.base),
            keys: vec![project.pk.to_base64()],
        });
        Self { e, web, project, author, versions: vec![], serial: 0 }
    }

    fn release(&mut self, version: &str, permissions: Value) {
        let m = manifest(ID, version, permissions.clone());
        let file = self.e.dir.path().join(format!("{version}.zip"));
        let bytes = zip(
            &file,
            &[
                ("plugin.json", m.to_string().into_bytes()),
                ("main.js", format!("pumice.commands.register('go', () => '{version}')").into_bytes()),
            ],
        );
        let ids: Vec<String> =
            permissions["api"].as_array().map(|a| a.iter().map(|s| format!("api:{}", s.as_str().unwrap())).collect()).unwrap_or_default();
        self.versions.push(json!({
            "version": version, "url": format!("{}/{version}.zip", self.web.base), "sha256": pumice_extend::package::sha256(&bytes),
            "signature": sign(&self.author.sk, &bytes), "permissions": ids,
        }));
        self.web.put(&format!("/{version}.zip"), 200, "", bytes);
    }

    fn publish(&mut self, serial: u64, revoked: Value) {
        self.serial = serial;
        let text = json!({
            "serial": serial, "expires": now_ms() + DAY, "revoked": revoked,
            "items": [{ "id": ID, "name": "Idx", "authorKey": self.author.pk.to_base64(), "versions": self.versions }],
        })
        .to_string();
        self.web.put("/plugins.json.minisig", 200, "", sign(&self.project.sk, text.as_bytes()));
        self.web.put("/plugins.json", 200, "", text);
    }

    async fn check(&self) -> Result<Value> {
        self.e.call("plugins.checkUpdates", json!({ "refresh": true })).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn install_update_and_withdraw() {
    let mut w = World::new().await;
    let missing = w.e.call("plugins.index", json!({})).await.unwrap();
    assert_eq!(missing["status"], "missing");

    w.release("1.0.0", json!({}));
    w.publish(1, json!([]));
    w.e.call("plugins.index", json!({ "refresh": true })).await.unwrap();
    let seen = w.e.call("plugins.inspect", json!({ "id": ID })).await.unwrap();
    assert_eq!(seen["signature"]["state"], "verified");
    w.e.call("plugins.install", json!({ "sha256": seen["sha256"], "approve": [] })).await.unwrap();
    assert_eq!(w.e.run(ID, "go", Value::Null).await.unwrap(), "1.0.0");
    assert_eq!(w.check().await.unwrap()["updates"], json!([]));

    // Same permissions: the update just works.
    w.release("1.1.0", json!({}));
    w.publish(2, json!([]));
    let u = w.check().await.unwrap();
    assert_eq!((u["updates"][0]["latest"].as_str(), u["updates"][0]["newPermissions"].as_array().unwrap().len()), (Some("1.1.0"), 0));
    w.e.call("plugins.update", json!({ "id": ID })).await.unwrap();
    assert_eq!(w.e.run(ID, "go", Value::Null).await.unwrap(), "1.1.0");
    assert!(w.e.call("plugins.update", json!({ "id": ID })).await.is_err(), "already up to date");

    // More permissions: installed, but off until someone looks.
    w.release("1.10.0", json!({ "api": ["instances:read"] }));
    w.publish(3, json!([]));
    assert_eq!(w.check().await.unwrap()["updates"][0]["newPermissions"], json!(["api:instances:read"]));
    let s = w.e.call("plugins.update", json!({ "id": ID })).await.unwrap();
    assert_eq!((s["version"].as_str(), s["status"].as_str()), (Some("1.10.0"), Some("needs_approval")));
    assert!(w.e.run(ID, "go", Value::Null).await.is_err());
    w.e.call("plugins.enable", json!({ "id": ID })).await.unwrap();
    assert!(w.e.run(ID, "go", Value::Null).await.is_err(), "enabling is not approving");
    assert!(w.e.call("plugins.approve", json!({ "id": ID, "approve": [] })).await.is_err());
    w.e.call("plugins.approve", json!({ "id": ID, "approve": ["api:instances:read"] })).await.unwrap();
    assert_eq!(w.e.run(ID, "go", Value::Null).await.unwrap(), "1.10.0");

    // An old, correctly signed index comes back.
    w.publish(2, json!([]));
    assert!(w.check().await.unwrap_err().message.contains("went back"));

    w.publish(4, json!([{ "id": ID, "version": "1.10.0", "reason": "Leaked data" }]));
    assert_eq!(w.check().await.unwrap()["withdrawn"], json!([ID]));
    assert_eq!(w.e.status(ID).await["status"], "withdrawn");
    assert!(w.e.run(ID, "go", Value::Null).await.unwrap_err().message.contains("Leaked data"));
    assert!(w.e.call("plugins.inspect", json!({ "id": ID })).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn packages_must_match_the_index() {
    let mut w = World::new().await;
    w.release("1.0.0", json!({}));
    let good = w.versions[0].clone();
    let try_it = async |w: &mut World| {
        let s = w.serial + 1;
        w.publish(s, json!([]));
        w.e.call("plugins.index", json!({ "refresh": true })).await.unwrap();
        w.e.call("plugins.inspect", json!({ "id": ID })).await
    };
    try_it(&mut w).await.unwrap();
    w.versions[0]["sha256"] = json!("0".repeat(64));
    assert!(try_it(&mut w).await.unwrap_err().message.contains("not the one"));
    w.versions[0] = good.clone();
    w.versions[0]["signature"] = json!(sign(&keys().sk, b"other"));
    assert!(try_it(&mut w).await.unwrap_err().message.contains("signature"));
    w.versions[0]["signature"] = Value::Null;
    assert!(try_it(&mut w).await.unwrap_err().message.contains("not signed"));
    // The index promises fewer permissions than the package takes.
    w.versions.clear();
    w.release("1.0.0", json!({ "api": ["instances:write"] }));
    w.versions[0]["permissions"] = json!([]);
    assert!(try_it(&mut w).await.unwrap_err().message.contains("not the one"));
}

#[tokio::test(flavor = "multi_thread")]
async fn another_author_cannot_replace_a_signed_plugin() {
    let e = env();
    let (mine, evil) = (keys(), keys());
    let make = |name: &str, k: &KeyPair, version: &str| {
        let mut m = manifest("com.test.signed", version, json!({}));
        m["publicKey"] = json!(k.pk.to_base64());
        let f = e.dir.path().join(name);
        let bytes = zip(&f, &[("plugin.json", m.to_string().into_bytes()), ("main.js", vec![])]);
        std::fs::write(e.dir.path().join(format!("{name}.minisig")), sign(&k.sk, &bytes)).unwrap();
        f
    };
    let install = async |f: PathBuf| {
        let seen = e.call("plugins.inspect", json!({ "path": f })).await?;
        assert_eq!(seen["signature"]["state"], "author");
        e.call("plugins.install", json!({ "sha256": seen["sha256"], "approve": [] })).await
    };
    install(make("a", &mine, "1.0.0")).await.unwrap();
    install(make("b", &mine, "1.0.1")).await.unwrap();
    let err = install(make("c", &evil, "9.0.0")).await.unwrap_err();
    assert_eq!(err.code, ErrorCode::PermissionDenied);
    // A signature that does not fit the file is an error, not "unsigned".
    let f = make("d", &mine, "1.0.2");
    std::fs::copy(e.dir.path().join("a.minisig"), e.dir.path().join("d.minisig")).unwrap();
    assert!(e.call("plugins.inspect", json!({ "path": f })).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn theme_gallery() {
    let mut w = World::new().await;
    let theme = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/themes/deep-sea.pumice-theme.json")).unwrap();
    w.serial += 1;
    let text = json!({ "serial": w.serial, "expires": now_ms() + DAY, "items": [{
        "id": "deep-sea", "name": "Deep Sea", "modes": ["dark"], "seed": { "accent": "#35c6d8", "tint": 0.5, "contrast": 0.5 },
        "versions": [{ "version": "1.0.0", "url": format!("{}/t.json", w.web.base), "sha256": pumice_extend::package::sha256(&theme) }],
    }] })
    .to_string();
    w.web.put("/themes.json.minisig", 200, "", sign(&w.project.sk, text.as_bytes()));
    w.web.put("/themes.json", 200, "", text);
    w.web.put("/t.json", 200, "", theme);
    let g = w.e.call("themes.gallery", json!({})).await.unwrap();
    assert_eq!((g["status"].as_str(), g["items"][0]["id"].as_str()), (Some("verified"), Some("deep-sea")));
    w.e.call("themes.install", json!({ "id": "deep-sea" })).await.unwrap();
    assert_eq!(w.e.call("themes.list", json!({})).await.unwrap()["themes"][0]["id"], "deep-sea");
    w.web.put("/t.json", 200, "", "{}");
    assert!(w.e.call("themes.install", json!({ "id": "deep-sea" })).await.is_err());
}
