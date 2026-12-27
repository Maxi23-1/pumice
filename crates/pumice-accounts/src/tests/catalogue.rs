use super::fake::{Lab, texture};
use pumice_base::prelude::*;

fn ids(page: &Value) -> Vec<&str> {
    page["skins"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn sites_are_mixed_checked_and_paged() {
    let lab = Lab::new().await;
    let mineskin = format!("mineskin/{}", texture(7));
    let page = lab.call("skins.catalogue", json!({"category": "fantasy"})).await.unwrap();
    // Left out: an HD skin, a name for adults, a picture on a foreign server, a cape and one that is gone.
    assert_eq!(ids(&page), ["photo2skin/aaaa1111", "mcSkinsFree/11112222-elf", mineskin.as_str()]);
    let s = &page["skins"];
    assert_eq!((&s[0]["name"], &s[0]["author"], &s[0]["variant"]), (&json!("Blue Wizard"), &json!("Ana"), &json!("slim")));
    assert_eq!((&s[2]["name"], &s[2]["variant"]), (&json!("Wizard"), &json!("slim")), "made-up names are replaced, arms are measured");
    assert_eq!(page["unavailable"], json!([]));
    {
        let w = lab.world.lock();
        assert!(w.log.iter().any(|r| r.path == "/p2s/library/skins?sort=downloads&tag=fantasy&page=1"), "{:?}", w.log);
        assert!(w.log.iter().any(|r| r.path == "/mine/skins?size=28&filter=wizard"));
    }

    // The first site is through.
    let page = lab.call("skins.catalogue", json!({"category": "fantasy", "cursor": page["next"]})).await.unwrap();
    assert_eq!(ids(&page), ["mcSkinsFree/11112222-elf", mineskin.as_str()]);
    assert!(lab.world.lock().log.iter().any(|r| r.path.starts_with("/free/skins?") && r.path.ends_with("cursor=second")));

    let only = lab.call("skins.catalogue", json!({"site": "photo2skin"})).await.unwrap();
    assert_eq!((ids(&only), &only["next"]), (vec!["photo2skin/aaaa1111"], &Value::Null));
    assert_eq!(ids(&lab.call("skins.catalogue", json!({"query": "nude girl"})).await.unwrap()), [""; 0]);
}

#[tokio::test]
async fn players_come_first_and_sites_may_be_down() {
    let lab = Lab::new().await;
    for _ in 0..4 {
        lab.world.lock().script("/p2s/library/skins?sort=downloads&q=Friend&page=1", 404, "gone");
    }
    let page = lab.call("skins.catalogue", json!({"query": " Friend "})).await.unwrap();
    assert_eq!(page["skins"][0]["name"], "Friend");
    assert_eq!(page["skins"][0]["site"], "player");
    assert_eq!(page["unavailable"], json!(["photo2skin"]));
    lab.world.lock().down = true;
    assert_eq!(lab.call("skins.catalogue", json!({"query": "xy", "site": "mcSkinsFree"})).await.unwrap_err().code, ErrorCode::Network);
}

#[tokio::test]
async fn pictures_are_checked_kept_and_added() {
    let lab = Lab::new().await;
    let get = |id: &str| {
        let path = format!("/skin/catalogue/{id}.png");
        let lab = &lab;
        async move { lab.assets.serve(&lab.ctx, &path).await }
    };
    for _ in 0..2 {
        let a = get("photo2skin/aaaa1111").await.unwrap();
        assert_eq!(image::load_from_memory(&a.bytes).unwrap().to_rgba8().dimensions(), (64, 64));
    }
    assert_eq!(lab.world.lock().count("/p2s/library/skins/aaaa1111/skin.png"), 1);
    assert_eq!(get("photo2skin/dddd4444").await.unwrap_err().key.as_deref(), Some("error.skins.notPng"));
    for bad in ["photo2skin/..%2F..%2Fx1", "nobody/aaaa1111", "photo2skin", "mineskin/UPPERCASEUPPERCASE"] {
        assert!(get(bad).await.is_err(), "{bad}");
    }
    let s = lab.call("skins.add", json!({"catalogue": "photo2skin/aaaa1111", "name": "Blue Wizard", "variant": "slim"})).await.unwrap();
    assert_eq!((s["name"].as_str(), s["variant"].as_str()), (Some("Blue Wizard"), Some("slim")));
}
