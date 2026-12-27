use super::*;
use image::Rgba;

struct Pack(HashMap<String, Vec<u8>>);
impl Files for Pack {
    fn read(&self, path: &str) -> Option<Vec<u8>> {
        self.0.get(path).cloned()
    }
}

fn solid(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    png(&RgbaImage::from_fn(w, h, |x, y| Rgba(f(x, y)))).unwrap()
}
fn pack(files: &[(&str, Value)], textures: &[(&str, Vec<u8>)]) -> Pack {
    let a = files.iter().map(|(p, v)| (format!("assets/minecraft/{p}.json"), v.to_string().into_bytes()));
    let b = textures.iter().map(|(p, v)| (format!("assets/minecraft/textures/{p}.png"), v.clone()));
    Pack(a.chain(b).collect())
}
fn of(id: &str) -> Item {
    Item { namespace: "minecraft".into(), id: id.into(), ..Default::default() }
}
fn block() -> Value {
    let face = |t: &str| json!({ "texture": t });
    json!({
        "display": {"gui": {"rotation": [30, 225, 0], "scale": [0.625, 0.625, 0.625]}},
        "elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "faces": {
            "down": face("#all"), "up": face("#top"), "north": face("#all"), "south": face("#all"), "west": face("#all"), "east": face("#all")}}],
    })
}

#[test]
fn blocks_follow_their_parents_and_get_shaded() {
    let p = pack(
        &[
            ("models/item/stone", json!({"parent": "minecraft:block/stone"})),
            ("models/block/stone", json!({"parent": "block/cube", "textures": {"all": "block/stone", "top": "#all"}})),
            ("models/block/cube", block()),
        ],
        &[("block/stone", solid(16, 16, |_, _| [200, 200, 200, 255]))],
    );
    let img = item(&[&p], &of("stone"), 64).unwrap();
    let at = |x, y| img.get_pixel(x, y).0;
    assert_eq!(at(1, 1)[3], 0, "the corners stay empty");
    assert_eq!(at(32, 14), [200, 200, 200, 255], "top");
    assert!(at(18, 40)[0].abs_diff(160) < 3, "left {:?}", at(18, 40));
    assert!(at(46, 40)[0].abs_diff(120) < 3, "right {:?}", at(46, 40));
}

#[test]
fn flat_layers_tints_and_animations() {
    let p = pack(
        &[
            (
                "items/potion",
                json!({"model": {"type": "minecraft:model", "model": "minecraft:item/potion", "tints": [{"type": "minecraft:potion", "default": -13_083_194}]}}),
            ),
            ("models/item/potion", json!({"parent": "builtin/generated", "textures": {"layer0": "item/overlay", "layer1": "item/bottle"}})),
        ],
        &[
            ("item/overlay", solid(16, 32, |_, y| if y < 16 { [255; 4] } else { [0, 0, 0, 255] })),
            ("item/bottle", solid(16, 16, |x, _| if x < 4 { [9, 9, 9, 255] } else { [0; 4] })),
        ],
    );
    let mut p = p;
    p.0.insert("assets/minecraft/textures/item/overlay.png.mcmeta".into(), br#"{"animation":{}}"#.to_vec());
    let img = item(&[&p], &of("potion"), 16).unwrap();
    assert_eq!((img.get_pixel(1, 15).0, img.get_pixel(8, 15).0), ([9, 9, 9, 255], [0x38, 0x5D, 0xC6, 255]));
    let red = Item { potion: Some("minecraft:strong_healing".into()), ..of("potion") };
    assert_eq!(item(&[&p], &red, 16).unwrap().get_pixel(8, 8).0, [0xF8, 0x24, 0x23, 255]);
}

#[test]
fn definitions_choose_what_an_inventory_shows() {
    let m = |t: &str| json!({"type": "model", "model": format!("item/{t}")});
    let p = pack(
        &[
            (
                "items/spyglass",
                json!({"model": {"type": "select", "property": "display_context", "cases": [{"when": ["gui", "ground"], "model":
                    {"type": "condition", "property": "using_item", "on_true": m("b"), "on_false":
                        {"type": "range_dispatch", "property": "time", "entries": [{"threshold": 0.0, "model": m("a")}, {"threshold": 0.5, "model": m("b")}]}}}],
                    "fallback": m("b")}}),
            ),
            ("models/item/a", json!({"parent": "builtin/generated", "textures": {"layer0": "a"}})),
            ("models/item/b", json!({"parent": "builtin/generated", "textures": {"layer0": "b"}})),
        ],
        &[("a", solid(16, 16, |_, _| [1, 1, 1, 255])), ("b", solid(16, 16, |_, _| [2, 2, 2, 255]))],
    );
    assert_eq!(item(&[&p], &of("spyglass"), 16).unwrap().get_pixel(3, 3).0[0], 1);
}

#[test]
fn versions_without_models_and_missing_items() {
    let empty = pack(&[], &[]);
    let old =
        pack(&[], &[("items/gold_sword", solid(16, 16, |_, _| [7, 7, 7, 255])), ("blocks/stone", solid(16, 16, |_, _| [8, 8, 8, 255]))]);
    assert_eq!(item(&[&empty, &old], &of("283"), 16).unwrap().get_pixel(1, 1).0[0], 7);
    assert!(item(&[&old], &of("1"), 32).is_some());
    assert!(item(&[&old], &of("nothing"), 32).is_none());
}

#[tokio::test]
async fn icons_come_from_the_version_of_the_world_and_its_mods() {
    let d = tempfile::tempdir().unwrap();
    let ctx = pumice_base::App::for_tests(d.path());
    crate::meta::set_manifest(&ctx, crate::meta::sample_manifest());
    let mut a = AssetRegistry::default();
    register_assets(&mut a);
    assert_eq!(a.serve(&ctx, "/item-icon/minecraft/apple.png").await.unwrap_err().code, ErrorCode::NotFound);
    ctx.ext::<State>().choices.lock().clear();
    let jar = |path: PathBuf, ns: &str, c: u8| {
        let mut w = pumice_base::zipx::Writer::create(&path).unwrap();
        w.add_bytes(
            &format!("assets/{ns}/models/item/apple.json"),
            br#"{"parent":"builtin/generated","textures":{"layer0":"NS:item/apple"}}"#.map_ns(ns).as_slice(),
        )
        .unwrap();
        w.add_bytes(&format!("assets/{ns}/textures/item/apple.png"), &solid(16, 16, |_, _| [c, c, c, 255])).unwrap();
        w.finish().unwrap();
    };
    for (v, c) in [("1.12.2", 12), ("1.20.1", 20)] {
        jar(ctx.paths.versions().join(v).join(format!("{v}.jar")), "minecraft", c);
    }
    let inst = ctx.instances.create(Instance::new(String::new(), "Mods".into(), "1.12.2".into(), None)).unwrap();
    jar(ctx.paths.game_dir(&inst.id).join("mods/fruit.jar"), "fruit", 77);
    let mut lock = ContentLock::default();
    lock.entries.push(
        serde_json::from_value(json!({"path": "mods/fruit.jar", "kind": "mod", "enabled": true, "name": "Fruit", "size": 1, "sha1": ""}))
            .unwrap(),
    );
    lock.save(&ctx, &inst.id).unwrap();
    let shade = |b: Vec<u8>| image::load_from_memory(&b).unwrap().to_rgba8().get_pixel(5, 5).0[0];
    for (url, want) in [
        ("minecraft/apple.png?s=16".to_string(), 20),
        ("minecraft/apple.png?version=1.12.2".to_string(), 12),
        (format!("minecraft/apple.png?instance={}", inst.id), 12),
        (format!("fruit/apple.png?instance={}", inst.id), 77),
    ] {
        for _ in 0..2 {
            assert_eq!(shade(a.serve(&ctx, &format!("/item-icon/{url}")).await.unwrap().bytes), want, "{url}");
        }
    }
    assert!(a.serve(&ctx, "/item-icon/fruit/apple.png").await.is_err());
    assert!(a.serve(&ctx, "/item-icon/minecraft/%2e%2e/x.png").await.is_err());
    let s = status(ctx.clone(), StatusParams { version: Some("1.12.2".into()), instance: None }).await.unwrap();
    assert!(s.exact && !s.elsewhere && s.version.as_deref() == Some("1.12.2"));
}

use pumice_base::content::ContentLock;

trait Names {
    fn map_ns(&self, ns: &str) -> Vec<u8>;
}
impl Names for [u8] {
    fn map_ns(&self, ns: &str) -> Vec<u8> {
        String::from_utf8_lossy(self).replace("NS", ns).into_bytes()
    }
}

/// Draws many items of a real jar onto one sheet, to compare with the game by eye:
/// `PUMICE_JAR=... PUMICE_SHEET=out.png PUMICE_ITEMS=stone,chest cargo test -p pumice-game live_sheet -- --ignored`
#[test]
#[ignore = "needs a client jar"]
fn live_sheet() {
    let d = tempfile::tempdir().unwrap();
    let ctx = pumice_base::App::for_tests(d.path());
    let files = GameFiles::open(&ctx, Path::new(&std::env::var("PUMICE_JAR").unwrap()), None).unwrap();
    let all = std::env::var("PUMICE_ITEMS").unwrap_or_else(|_| {
        let names = files.jar.names();
        let of = |dir: &str| names.iter().filter_map(|n| n.strip_prefix(dir)?.strip_suffix(".json")).collect::<Vec<_>>();
        let mut items = of("assets/minecraft/items/");
        if items.is_empty() {
            items = of("assets/minecraft/models/item/");
        }
        items.sort_unstable();
        items.join(",")
    });
    let items: Vec<&str> = all.split(',').collect();
    let (columns, cell) = (std::env::var("PUMICE_COLUMNS").ok().and_then(|c| c.parse().ok()).unwrap_or(20u32), 70);
    let mut sheet = RgbaImage::from_pixel(columns * cell, (items.len() as u32).div_ceil(columns) * cell, Rgba([139, 139, 139, 255]));
    let start = Instant::now();
    let mut missing = vec![];
    for (i, name) in items.iter().enumerate() {
        let (id, damage) = name.split_once('/').unwrap_or((name, "0"));
        let what = Item { damage: damage.parse().unwrap(), ..of(id) };
        match item(&[&files], &what, 64) {
            Some(img) => image::imageops::overlay(
                &mut sheet,
                &img,
                i64::from(i as u32 % columns * cell + 3),
                i64::from(i as u32 / columns * cell + 3),
            ),
            None => missing.push(*name),
        }
    }
    println!("{} items in {:?}, without a picture: {missing:?}", items.len(), start.elapsed());
    sheet.save(std::env::var("PUMICE_SHEET").unwrap()).unwrap();
}
