use super::fake::{CAPE, Lab, UUID, texture};
use crate::pixels::{self, tests::numbered};
use pumice_base::instance::Instance;
use pumice_base::prelude::*;

fn key(e: &Error) -> &str {
    e.key.as_deref().unwrap_or("")
}

async fn decoded(lab: &Lab, path: &str) -> image::RgbaImage {
    let a = lab.assets.serve(&lab.ctx, path).await.unwrap();
    assert_eq!(a.mime, "image/png");
    image::load_from_memory(&a.bytes).unwrap().to_rgba8()
}

#[tokio::test]
async fn wardrobe() {
    let lab = Lab::new().await;
    let add = |p: Value| lab.call("skins.add", p);
    let file = lab.dir.path().join("Old Skin.png");
    std::fs::write(&file, pixels::encode(&numbered(64, 32)).unwrap()).unwrap();
    let old = add(json!({"path": file, "tags": [" pvp ", "pvp", ""]})).await.unwrap();
    assert_eq!((old["name"].as_str(), old["variant"].as_str(), &old["tags"]), (Some("Old Skin"), Some("classic"), &json!(["pvp"])));
    let sha1 = old["sha1"].as_str().unwrap();
    assert_eq!(decoded(&lab, &format!("/skin/{sha1}.png")).await.dimensions(), (64, 64), "converted to the new format");

    let friend = add(json!({"player": "Friend"})).await.unwrap();
    assert_eq!((friend["name"].as_str(), friend["variant"].as_str()), (Some("Friend"), Some("slim")));
    let url = add(json!({"url": format!("http://textures.minecraft.net/texture/{}", texture(1)), "name": "Mine"})).await.unwrap();
    assert_eq!(url["name"], "Mine");
    assert_eq!(key(&add(json!({"player": "Nobody"})).await.unwrap_err()), "error.skins.noPlayer");
    assert_eq!(key(&add(json!({"url": "https://example.com/a.png"})).await.unwrap_err()), "error.skins.badUrl");
    std::fs::write(&file, pixels::encode(&image::RgbaImage::new(256, 256)).unwrap()).unwrap();
    assert_eq!(key(&add(json!({"path": file})).await.unwrap_err()), "error.skins.hd");
    assert!(add(json!({})).await.is_err() && add(json!({"player": "a", "url": "b"})).await.is_err());

    let changed =
        lab.call("skins.update", json!({"skin": sha1, "name": "Classic me", "favourite": true, "variant": "slim"})).await.unwrap();
    assert_eq!(
        (changed["name"].as_str(), changed["favourite"].as_bool(), changed["variant"].as_str()),
        (Some("Classic me"), Some(true), Some("slim"))
    );

    // Parts can be removed and brought back.
    let id = url["sha1"].clone();
    let bare = lab.call("skins.layers", json!({"skin": id, "layers": {"hat": false, "jacket": false}, "name": "No hat"})).await.unwrap();
    assert_eq!(
        (&bare["original"], bare["layers"]["hat"].as_bool(), bare["layers"]["leftSleeve"].as_bool()),
        (&id, Some(false), Some(true))
    );
    let hat = lab.call("skins.layers", json!({"skin": bare["sha1"], "layers": {"jacket": false}})).await.unwrap();
    assert_eq!((hat["layers"]["hat"].as_bool(), hat["layers"]["jacket"].as_bool(), &hat["original"]), (Some(true), Some(false), &id));

    let out = lab.dir.path().join("export/no hat.png");
    let export = json!({"skin": bare["sha1"], "path": out});
    lab.call("skins.export", export.clone()).await.unwrap();
    assert_eq!(pixels::decode(&std::fs::read(&out).unwrap()).unwrap().get_pixel(41, 9)[3], 0);
    assert_eq!(lab.call("skins.export", export).await.unwrap_err().code, ErrorCode::Conflict);

    // A lost index costs names, not skins. Ids never become paths.
    let count = lab.call("skins.list", Value::Null).await.unwrap().as_array().unwrap().len();
    std::fs::write(lab.dir.path().join("skins/index.json"), "{").unwrap();
    assert_eq!(lab.call("skins.list", Value::Null).await.unwrap().as_array().unwrap().len(), count);
    assert_eq!(lab.call("skins.delete", json!({"skin": "../accounts"})).await.unwrap_err().code, ErrorCode::NotFound);
    assert!(lab.assets.serve(&lab.ctx, "/skin/..%2Faccounts.json").await.is_err());
}

#[tokio::test]
async fn microsoft_accounts_upload_the_file() {
    let lab = Lab::new().await;
    lab.sign_in().await.unwrap();
    let friend = lab.call("skins.add", json!({"player": "Friend"})).await.unwrap();
    let sha1 = friend["sha1"].as_str().unwrap().to_owned();
    // The first token is refused, so it is renewed and the upload repeated.
    lab.world.lock().script("/mc/minecraft/profile/skins", 401, "");
    let r = lab.run("skins.apply", json!({"skin": sha1})).await.unwrap();
    assert_eq!((r["current"]["skin"].as_str(), r["current"]["variant"].as_str()), (Some(sha1.as_str()), Some("slim")));
    assert_eq!(r["current"]["visibility"]["key"], "skins.visibility.everyone");
    let sent = lab.world.lock().last("/mc/minecraft/profile/skins");
    let (png, body) = (std::fs::read(lab.dir.path().join(format!("skins/{sha1}.png"))).unwrap(), sent.text());
    assert!(body.contains("name=\"variant\"\r\n\r\nslim") && body.contains("name=\"file\"; filename=\"skin.png\""));
    assert!(sent.body.windows(png.len()).any(|w| w == png), "the exact file is sent");
    let list = lab.call("skins.list", Value::Null).await.unwrap();
    assert_eq!((&list[0]["sha1"], &list[0]["wornBy"]), (&json!(sha1), &json!([UUID])), "last used first");

    lab.world.lock().script("/mc/minecraft/profile/skins", 429, "");
    lab.world.lock().script("/mc/minecraft/profile/skins", 429, "");
    assert_eq!(key(&lab.run("skins.apply", json!({"skin": sha1})).await.unwrap_err()), "error.accounts.rateLimited");

    assert_eq!(key(&lab.call("skins.setCape", json!({"cape": "stolen"})).await.unwrap_err()), "error.skins.unknownCape");
    assert_eq!(lab.run("skins.setCape", json!({"cape": null})).await.unwrap()["current"]["cape"], Value::Null);
    assert_eq!(lab.world.lock().last("/mc/minecraft/profile/capes/active").method, "DELETE");
    assert_eq!(lab.run("skins.setCape", json!({"cape": CAPE})).await.unwrap()["current"]["cape"], CAPE);
    assert_eq!(lab.world.lock().last("/mc/minecraft/profile/capes/active").text(), format!(r#"{{"capeId":"{CAPE}"}}"#));
    let capes = lab.call("skins.capes", json!({})).await.unwrap();
    let cape = format!("/skin/cape/{}.png", capes[0]["texture"].as_str().unwrap());
    assert_eq!(decoded(&lab, &cape).await.dimensions(), (64, 32));
    assert_eq!(key(&lab.call("skins.delete", json!({"skin": sha1})).await.unwrap_err()), "error.skins.inUse");

    assert_eq!(lab.run("skins.reset", json!({})).await.unwrap()["current"]["skin"], Value::Null);
    fsx::TRASH_REFUSES.lock().push(lab.ctx.paths.root().to_path_buf());
    assert_eq!(lab.call("skins.delete", json!({"skin": sha1})).await.unwrap_err().code, ErrorCode::TrashUnavailable);
    assert!(crate::wardrobe::get(&lab.ctx, &sha1).is_ok(), "a skin that has to stay is still in the wardrobe");
    lab.call("skins.delete", json!({"skin": sha1, "permanent": true})).await.unwrap();
    // A skin changed on the website is picked up on request.
    lab.world.lock().skin = Some((texture(1), "CLASSIC"));
    assert_eq!(lab.call("skins.current", json!({})).await.unwrap()["skin"], Value::Null);
    assert!(lab.call("skins.current", json!({"refresh": true})).await.unwrap()["skin"].is_string());
}

#[tokio::test]
async fn offline_accounts_use_a_resource_pack() {
    let lab = Lab::new().await;
    lab.rewire(|w| w.build_client_id = None);
    lab.ctx.settings.patch(&json!({"ownsGame": true})).unwrap();
    for n in ["Notch", "Steve"] {
        lab.call("accounts.addOffline", json!({"name": n})).await.unwrap();
    }
    for v in ["1.21.11", "1.20.1", "1.5.2"] {
        lab.ctx.instances.create(Instance::new(v.into(), v.into(), v.into(), None)).unwrap();
    }
    let hooks = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let h = hooks.clone();
    pumice_base::hooks::on_before_change(&lab.ctx, move |_, _, _| {
        h.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        async { Ok(()) }
    });
    let skin = lab.call("skins.add", json!({"player": "Friend"})).await.unwrap()["sha1"].clone();
    assert_eq!(key(&lab.call("skins.apply", json!({"account": "Notch", "skin": skin})).await.unwrap_err()), "error.skins.chooseInstances");
    let r = lab.run("skins.apply", json!({"account": "Notch", "skin": skin, "instances": ["1.21.11", "1.5.2"]})).await.unwrap();
    assert_eq!(r["current"]["visibility"]["key"], "skins.visibility.local");
    assert_eq!(r["current"]["instances"], json!(["1.21.11"]), "instances that cannot show it are not listed");
    let ok = |i: usize| (r["instances"][i]["instance"].as_str().unwrap(), r["instances"][i]["ok"].as_bool().unwrap());
    assert_eq!((ok(0), ok(1)), (("1.21.11", true), ("1.5.2", false)));
    assert_eq!(hooks.load(std::sync::atomic::Ordering::SeqCst), 2, "the timeline can take a snapshot first");

    // A second account in the same instance gets a place of its own.
    lab.run("skins.apply", json!({"account": "Steve", "skin": skin, "instances": ["1.21.11", "1.20.1"]})).await.unwrap();
    let pack = |i: &str| lab.ctx.paths.game_dir(i).join("resourcepacks").join(crate::pack::FILE);
    let names = |i: &str| {
        let z = pumice_base::zipx::open(&pack(i)).unwrap();
        let mut n: Vec<_> = z.file_names().map(|n| format!("{n:?}")).collect();
        n.sort();
        n.join(" ")
    };
    assert!(names("1.21.11").contains("slim/makena.png") && names("1.21.11").contains("wide/efe.png"));
    assert!(!names("1.20.1").contains("makena"));
    assert_eq!(key(&lab.call("skins.delete", json!({"skin": skin})).await.unwrap_err()), "error.skins.inUse");

    lab.run("skins.reset", json!({"account": "Steve", "instances": ["1.20.1"]})).await.unwrap();
    assert!(!pack("1.20.1").exists() && names("1.21.11").contains("efe"));
    lab.call("accounts.remove", json!({"account": "Steve"})).await.unwrap();
    assert!(!names("1.21.11").contains("efe") && names("1.21.11").contains("makena"));
    lab.run("skins.reset", json!({"account": "Notch"})).await.unwrap();
    assert!(!pack("1.21.11").exists());
    let options = std::fs::read_to_string(lab.ctx.paths.game_dir("1.21.11").join("options.txt")).unwrap();
    assert!(!options.contains("pumice"));
    assert_eq!(key(&lab.call("skins.setCape", json!({"account": "Notch"})).await.unwrap_err()), "error.skins.offlineCape");
}

#[tokio::test]
async fn game_layers() {
    let lab = Lab::new().await;
    for v in ["1.21.1", "1.7.10"] {
        lab.ctx.instances.create(Instance::new(v.into(), v.into(), v.into(), None)).unwrap();
    }
    let options = lab.ctx.paths.game_dir("1.21.1").join("options.txt");
    std::fs::write(&options, "fov:0.0\nmodelPart_hat:true\nmodelPart_cape:false\n").unwrap();
    let r = lab.call("skins.gameLayers", json!({"instances": ["1.21.1", "1.7.10"]})).await.unwrap();
    assert_eq!((r[0]["layers"]["cape"].as_bool(), r[0]["layers"]["jacket"].as_bool()), (Some(false), Some(true)));
    assert_eq!((r[1]["supported"].as_bool(), &r[1]["layers"]["hat"]), (Some(false), &Value::Null));
    let set = json!({"instances": ["1.21.1", "1.7.10"], "layers": {"hat": false, "leftPants": false}});
    let r = lab.call("skins.setGameLayers", set).await.unwrap();
    assert_eq!((r[0]["layers"]["hat"].as_bool(), r[0]["layers"]["cape"].as_bool()), (Some(false), Some(false)));
    assert_eq!(
        std::fs::read_to_string(&options).unwrap(),
        "fov:0.0\nmodelPart_hat:false\nmodelPart_cape:false\nmodelPart_left_pants_leg:false\n"
    );
    assert!(!lab.ctx.paths.game_dir("1.7.10").join("options.txt").exists());
}

#[tokio::test]
async fn pictures() {
    let lab = Lab::new().await;
    lab.sign_in().await.unwrap();
    let mine = pixels::head(&numbered(64, 64), 32);
    assert_eq!(decoded(&lab, &format!("/head/{UUID}?s=32")).await, mine);
    assert_eq!(decoded(&lab, &format!("/head/{}.png?s=32", UUID.replace('-', ""))).await, mine);
    assert_eq!(decoded(&lab, &format!("/skin/account/{UUID}.png")).await, numbered(64, 64));
    // Any player, by UUID.
    assert_eq!(decoded(&lab, "/head/aaaabbbb-cccc-dddd-8eee-ffff00001111?s=8").await, pixels::head(&pixels::tests::slim_skin(), 8));
    // Unknown and offline players get a generated face, and are not asked for again and again.
    let unknown = "99999999-9999-4999-8999-999999999999";
    let face = decoded(&lab, &format!("/head/{unknown}")).await;
    assert_eq!(face.dimensions(), (64, 64));
    let asked = lab.world.lock().log.len();
    assert_eq!(decoded(&lab, &format!("/head/{unknown}")).await, face);
    assert_ne!(decoded(&lab, "/head/b50ad385-829d-3141-a216-7e7d7539ba7f").await, face);
    assert_eq!(lab.world.lock().log.len(), asked);

    let sha1 = lab.accounts().await[0]["skin"].as_str().unwrap().to_owned();
    assert_eq!(decoded(&lab, &format!("/skin-body/{sha1}?s=320")).await.dimensions(), (160, 320));
    assert_eq!(decoded(&lab, &format!("/skin-body/account/{UUID}?s=99999")).await.dimensions(), (512, 1024));
    assert!(lab.assets.serve(&lab.ctx, "/head/not-a-player").await.is_err());
    assert!(lab.assets.serve(&lab.ctx, &format!("/skin/{}.png", "0".repeat(40))).await.is_err());
}
