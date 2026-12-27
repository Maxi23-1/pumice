use super::draft::{self, Start};
use super::vanilla::Layers;
use super::{edit, words};
use crate::pack::Pack;
use crate::pack::fixture::zip;
use crate::png::fixture::{png, solid};
use pumice_base::prelude::*;
use pumice_base::zipx::Writer;

const STONE: &str = "assets/minecraft/textures/block/stone.png";
const FIRE: &str = "assets/minecraft/textures/block/fire_0.png";

fn game(ctx: &Ctx, version: &str) {
    let mut w = Writer::create(&ctx.paths.versions().join(version).join(format!("{version}.jar"))).unwrap();
    w.add_bytes(STONE, &solid(16, 16, [9, 9, 9, 255])).unwrap();
    w.add_bytes(FIRE, &png(16, 32, |_, y| [y as u8, 0, 0, 255])).unwrap();
    w.add_bytes(&format!("{FIRE}.mcmeta"), br#"{"animation":{"frametime":2,"frames":[0,{"index":1,"time":6}]}}"#).unwrap();
    w.add_bytes("assets/minecraft/models/block/stone.json", br#"{"textures":{"all":"minecraft:block/stone"}}"#).unwrap();
    w.add_bytes("assets/minecraft/items/stone.json", b"{}").unwrap();
    w.add_bytes("assets/minecraft/lang/en_us.json", r#"{"item.a":"Diamond Sword","item.b":"Diamond"}"#.as_bytes()).unwrap();
    w.finish().unwrap();
}

fn start(name: &str) -> Start {
    Start { name: name.into(), description: "Hello".into(), mc_version: "1.21.4".into(), instance: None }
}

fn setup() -> (tempfile::TempDir, Ctx, Registry) {
    let d = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(d.path());
    game(&ctx, "1.21.4");
    let mut r = Registry::default();
    crate::register(&mut r);
    (d, ctx, r)
}

#[tokio::test]
async fn paint_reset_and_undo() {
    let (_d, ctx, r) = setup();
    let new = r.call(&ctx, "studio.create", json!({"name": "My Pack", "mcVersion": "1.21.4"})).await.unwrap();
    let id = new["id"].as_str().unwrap().to_string();
    assert_eq!((id.as_str(), new["changes"].as_u64()), ("my-pack", Some(0)));
    let data = |c: [u8; 4]| {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.encode(solid(16, 16, c))
    };
    let t = r.call(&ctx, "studio.save", json!({"id": id, "path": STONE, "data": data([1, 2, 3, 255])})).await.unwrap();
    assert!(t["changed"] == true && t["original"] == json!([16, 16]) && t["uses"][0] == json!({"kind": "item", "id": "minecraft/stone"}));
    let files = r.call(&ctx, "studio.files", json!({"id": id})).await.unwrap();
    let of = |p: &str| files["textures"].as_array().unwrap().iter().find(|t| t["path"] == p[7..]).unwrap().clone();
    assert!(of(STONE)["changed"] == true && of(FIRE)["animated"] == true && of(FIRE).get("changed").is_none());

    let token = r.call(&ctx, "studio.reset", json!({"id": id, "paths": [STONE]})).await.unwrap()["token"].clone();
    assert_eq!(r.call(&ctx, "studio.get", json!({"id": id})).await.unwrap()["changes"], 0);
    r.call(&ctx, "studio.restore", json!({"id": id, "token": token})).await.unwrap();
    assert_eq!(r.call(&ctx, "studio.get", json!({"id": id})).await.unwrap()["changes"], 1);
    // Painting the original again is no change.
    let t = r.call(&ctx, "studio.save", json!({"id": id, "path": STONE, "data": data([9, 9, 9, 255])})).await.unwrap();
    assert_eq!(t["changed"], false);
    for bad in ["../x.png", "assets/../../x.png", "assets/minecraft/x.json", "C:/x.png"] {
        assert!(r.call(&ctx, "studio.save", json!({"id": id, "path": bad, "data": data([0; 4])})).await.is_err(), "{bad}");
    }
}

#[test]
fn animations_stay_with_their_picture() {
    let (d, ctx, _) = setup();
    let p = draft::create(&ctx, start("Fire")).unwrap();
    let l = Layers::of(&ctx, &p, None).unwrap();
    edit::save(&l, FIRE, &edit::decode(&png(32, 64, |x, _| [x as u8, 1, 1, 255])).unwrap()).unwrap();
    assert!(l.own(&format!("{FIRE}.mcmeta")).is_some());
    edit::animate(&l, FIRE, &edit::Animation { frametime: 4, interpolate: true }).unwrap();
    let v: Value = serde_json::from_slice(&l.own(&format!("{FIRE}.mcmeta")).unwrap()).unwrap();
    assert_eq!(v, json!({"animation": {"frametime": 4, "frames": [0, {"index": 1, "time": 12}], "interpolate": true}}));
    let t = edit::texture(&ctx, &l, FIRE).unwrap();
    assert_eq!((t.width, t.height, t.frame_height, t.frames), (32, 64, 32, vec![0, 1]));
    assert!(edit::animate(&l, STONE, &edit::Animation { frametime: 4, interpolate: false }).is_err());

    // A photo is cut to a square, and stands still.
    let photo = d.path().join("photo.png");
    std::fs::write(&photo, png(300, 200, |x, _| [x as u8, 0, 0, 255])).unwrap();
    edit::import(&l, FIRE, &photo).unwrap();
    let t = edit::texture(&ctx, &l, FIRE).unwrap();
    assert_eq!((t.width, t.height), (128, 128));
    assert!(l.own(&format!("{FIRE}.mcmeta")).is_none());
}

#[test]
fn pictures_from_the_disk_fit() {
    let of = |w, h, original| edit::fit(edit::decode(&solid(w, h, [5, 6, 7, 255])).unwrap(), original).dimensions();
    assert_eq!(of(16, 16, Some((16, 16))), (16, 16));
    assert_eq!(of(4000, 3000, Some((16, 16))), (512, 512));
    assert_eq!(of(8, 8, Some((16, 16))), (16, 16));
    assert_eq!(of(64, 64, Some((64, 32))), (64, 32));
    assert_eq!(of(32, 128, Some((16, 32))), (32, 128));
    let art = edit::decode(&png(64, 64, |x, y| [(x / 4 * 9) as u8, (y / 4 * 9) as u8, 0, 255])).unwrap();
    assert_eq!(edit::fit(art, None).dimensions(), (64, 64));
}

#[test]
fn other_programs_and_texts() {
    let (_d, ctx, _) = setup();
    let p = draft::create(&ctx, start("Out")).unwrap();
    let l = Layers::of(&ctx, &p, None).unwrap();
    let copy = edit::lend(&ctx, &l, &p.id, STONE).unwrap();
    assert!(!edit::take_back(&ctx, &l, &p.id, STONE).unwrap());
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&copy, solid(16, 16, [77, 0, 0, 255])).unwrap();
    assert!(edit::take_back(&ctx, &l, &p.id, STONE).unwrap());
    assert!(!edit::take_back(&ctx, &l, &p.id, STONE).unwrap());
    assert!(l.own(STONE).is_some());

    let q = |search: &str| words::TextsParams {
        id: p.id.clone(),
        language: "es_ar".into(),
        search: search.into(),
        changed: false,
        offset: 0,
        limit: 10,
    };
    let t = words::texts(&l, &q("diamond")).unwrap();
    assert!(t.english && t.total == 2 && t.items[0].original == "Diamond");
    words::set_text(&l, "es_ar", "item.b", Some("Diamantito")).unwrap();
    let t = words::texts(&l, &q("diamantito")).unwrap();
    assert_eq!((t.items[0].key.as_str(), t.items[0].text.as_deref()), ("item.b", Some("Diamantito")));
    words::set_text(&l, "es_ar", "item.b", None).unwrap();
    assert!(l.own("assets/minecraft/lang/es_ar.json").is_none());
    assert!(words::set_text(&l, "../x", "a", Some("b")).is_err());
}

#[tokio::test]
async fn an_opened_pack_goes_back_in_the_place_of_the_original() {
    let (_d, ctx, r) = setup();
    let inst = ctx.instances.create(Instance::new(String::new(), "Play".into(), "1.21.4".into(), None)).unwrap();
    let packs = ctx.paths.game_dir(&inst.id).join("resourcepacks");
    let meta = json!({"pack": {"pack_format": 34, "description": "§6Gold", "supported_formats": [34, 46]},
        "overlays": {"entries": [{"directory": "new", "formats": [42, 46]}]}, "filter": {"block": [{"path": "x"}]}});
    zip(
        &packs.join("Gold.zip"),
        &[
            ("pack.mcmeta", meta.to_string().as_bytes()),
            (STONE, &solid(16, 16, [1; 4])),
            (&format!("new/{STONE}"), &solid(16, 16, [2, 2, 2, 255])),
            ("LICENSE.txt", b"mine"),
        ],
    );
    let options = ctx.paths.game_dir(&inst.id).join("options.txt");
    std::fs::write(&options, "resourcePacks:[\"vanilla\",\"file/Gold.zip\",\"file/Top.zip\"]\n").unwrap();

    let d = r.call(&ctx, "studio.open", json!({"path": "Gold.zip", "instance": inst.id, "name": "Gold 2"})).await.unwrap();
    assert!(d["description"] == "Gold" && d["wide"] == true && d["original"] == "Gold.zip");
    let task: TaskInfo =
        serde_json::from_value(r.call(&ctx, "studio.install", json!({"id": d["id"], "instance": inst.id, "enable": true})).await.unwrap())
            .unwrap();
    let built = ctx.tasks.wait_ok(&task.id).await.unwrap();
    assert!(built["file"] == "Gold 2.zip" && built["enabled"] == true && built["wrongVersion"] == false, "{built}");
    assert_eq!(std::fs::read_to_string(&options).unwrap(), "resourcePacks:[\"vanilla\",\"file/Gold 2.zip\",\"file/Top.zip\"]\n");
    let pack = Pack::open(&packs.join("Gold 2.zip")).unwrap();
    assert!(pack.meta.overlays.is_empty() && pack.meta.filters.len() == 1 && pack.find("LICENSE.txt").is_some());
    let stone = pack.read(pack.find(STONE).unwrap()).unwrap();
    assert_eq!(edit::decode(&stone).unwrap().get_pixel(0, 0).0, [2, 2, 2, 255]);
    let raw: Value = serde_json::from_slice(&pack.read(pack.find("pack.mcmeta").unwrap()).unwrap()).unwrap();
    assert_eq!(raw["pack"]["description"], "§6Gold", "colours of the description survive");

    // Saving again replaces the same file, and undo brings the older one back.
    r.call(&ctx, "studio.update", json!({"id": d["id"], "description": "Other"})).await.unwrap();
    let task: TaskInfo =
        serde_json::from_value(r.call(&ctx, "studio.install", json!({"id": d["id"], "instance": inst.id, "enable": true})).await.unwrap())
            .unwrap();
    let again = ctx.tasks.wait_ok(&task.id).await.unwrap();
    assert_eq!(again["file"], "Gold 2.zip");
    r.call(&ctx, "respack.undo", json!({"token": again["undo"]})).await.unwrap();
    assert_eq!(crate::mcmeta::plain(&Pack::open(&packs.join("Gold 2.zip")).unwrap().meta.description), "Gold");
    r.call(&ctx, "respack.undo", json!({"token": built["undo"]})).await.unwrap();
    assert!(!packs.join("Gold 2.zip").exists() && packs.join("Gold.zip").exists());
    assert_eq!(std::fs::read_to_string(&options).unwrap(), "resourcePacks:[\"vanilla\",\"file/Gold.zip\",\"file/Top.zip\"]\n");
    assert!(r.call(&ctx, "respack.undo", json!({"token": built["undo"]})).await.is_err());
}

#[test]
fn the_description_file_fits_the_version() {
    let (_d, ctx, _) = setup();
    let meta = |version: &str, wide: bool| {
        let mut d = draft::create(&ctx, Start { mc_version: version.into(), ..start("V") }).unwrap();
        d.wide = wide;
        draft::save(&ctx, &mut d).unwrap();
        fsx::read_json::<Value>(&draft::files(&ctx, &d.id).unwrap().join("pack.mcmeta")).unwrap()["pack"].clone()
    };
    assert_eq!(meta("1.12.2", false), json!({"description": "Hello", "pack_format": 3}));
    assert_eq!(meta("1.20.4", false), json!({"description": "Hello", "pack_format": 22}));
    let new = meta("26.4", false);
    assert!(new["min_format"] == 104 && new["max_format"] == 104 && new.get("supported_formats").is_none());
    let wide = meta("1.21.4", true);
    assert!(wide["min_format"] == 15 && wide["pack_format"] == 46 && wide["supported_formats"][0] == 15, "{wide}");
}
