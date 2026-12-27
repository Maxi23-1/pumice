mod common;

use common::*;
use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n....";

fn theme(patch: Value) -> Value {
    let mut t = json!({ "pumiceTheme": 1, "id": "mine", "name": "Mine", "seed": { "accent": "#35C6D8", "tint": 0.4, "contrast": 0.5 } });
    pumice_base::settings::merge_patch(&mut t, &patch);
    t
}

#[tokio::test]
async fn problems_name_their_place() {
    let e = env();
    let errors = async |p: Value| -> Vec<String> {
        let r = e.call("themes.validate", json!({ "theme": theme(p) })).await.unwrap();
        r["errors"].as_array().unwrap().iter().map(|e| e["path"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(errors(json!({})).await, Vec::<String>::new());
    for (patch, path) in [
        (json!({"pumiceTheme": 2}), "pumiceTheme"),
        (json!({"id": "../x"}), "id"),
        (json!({"id": "con"}), "id"),
        (json!({"name": ""}), "name"),
        (json!({"homepage": "http://a.test"}), "homepage"),
        (json!({"modes": ["blue"]}), "modes"),
        (json!({"modes": []}), "modes"),
        (json!({"style": "liquid"}), "style"),
        (json!({"seed": {"accent": "blue"}}), "seed.accent"),
        (json!({"seed": {"tint": 3}}), "seed.tint"),
        (json!({"tokens": {"night": {}}}), "tokens.night"),
        (json!({"tokens": {"dark": {"--p-bg": "url(https://evil.test)"}}}), "tokens.dark.--p-bg"),
        (json!({"tokens": {"all": {"--p-nope": "1px"}}}), "tokens.all.--p-nope"),
        (json!({"layout": []}), "layout"),
        (json!({"preview": "https://evil.test/x.png"}), "preview"),
        (json!({"preview": "x.svg"}), "preview"),
        (json!({"fonts": [{"family": "A", "file": "../a.woff2"}]}), "fonts[0].file"),
        (json!({"fonts": [{"family": "A\"; }", "file": "a.woff2"}]}), "fonts[0].family"),
        (json!({"fonts": [{"family": "A", "file": "a.woff2", "weight": "400;}"}]}), "fonts[0].weight"),
    ] {
        let got = errors(patch.clone()).await;
        assert_eq!(got, [path], "{patch}");
    }
    let r = e.call("themes.validate", json!({ "theme": theme(json!({"tokens": {"dark": {"--p-ink": "#333333", "--p-bg": "#222222"}}, "css": "body{display:none}", "x": 1})) })).await.unwrap();
    assert_eq!(
        (r["ok"].as_bool(), r["warnings"].as_array().unwrap().len(), r["cssRemoved"].as_array().unwrap().len()),
        (Some(true), 2, 1),
        "{r}"
    );
}

#[tokio::test]
async fn save_files_export_and_import() {
    let e = env();
    let img = e.dir.path().join("my bg.png");
    std::fs::write(&img, PNG).unwrap();
    e.call("themes.save", json!({ "theme": theme(json!({"css": ".card{background:url('my bg.png');color:red}"})) })).await.unwrap();
    let d = e.call("themes.get", json!({ "id": "mine" })).await.unwrap();
    assert_eq!(d["report"]["cssRemoved"].as_array().unwrap().len(), 1, "the image is not there yet");
    e.call("themes.addFile", json!({ "id": "mine", "path": img })).await.unwrap();
    let t = "http://pumice-asset.localhost/{path}";
    let d = e.call("themes.get", json!({ "id": "mine", "assetTemplate": t })).await.unwrap();
    assert!(d["css"].as_str().unwrap().contains("url(\"http://pumice-asset.localhost/theme/mine/my%20bg.png\")"), "{}", d["css"]);
    for bad in ["https://evil.test/{path}", "/{path}\")", "/x"] {
        assert!(e.call("themes.get", json!({ "id": "mine", "assetTemplate": bad })).await.is_err());
    }
    let mut a = AssetRegistry::default();
    pumice_extend::register_assets(&mut a);
    assert_eq!(a.serve(&e.ctx, "/theme/mine/my%20bg.png").await.unwrap().bytes, PNG);
    for bad in ["/theme/mine/theme.json", "/theme/mine/%2e%2e/%2e%2e/settings.json", "/theme/..%2f..%2f/x.png", "/theme/none/x.png"] {
        assert!(a.serve(&e.ctx, bad).await.is_err(), "{bad}");
    }

    let out = e.call("themes.export", json!({ "id": "mine", "path": e.dir.path() })).await.unwrap()["path"].as_str().unwrap().to_string();
    assert!(out.ends_with("mine.pumicetheme"));
    assert!(e.call("themes.import", json!({ "source": out })).await.is_err_and(|e| e.code == ErrorCode::Conflict));
    e.call("themes.delete", json!({ "id": "mine" })).await.unwrap();
    assert!(e.call("themes.get", json!({ "id": "mine" })).await.is_err());
    let d = e.call("themes.import", json!({ "source": out })).await.unwrap();
    assert_eq!((d["files"][0].as_str(), d["theme"]["seed"]["accent"].as_str()), (Some("my bg.png"), Some("#35c6d8")));

    let web = Web::start().await;
    web.put("/t", 200, "", theme(json!({"id": "web"})).to_string());
    e.call("themes.import", json!({ "source": format!("{}/t", web.base) })).await.unwrap();
    assert!(e.call("themes.import", json!({ "source": "http://example.com/t" })).await.is_err());
    let svg = e.dir.path().join("a.pumicetheme");
    zip(&svg, &[("theme.json", theme(json!({"id": "s"})).to_string().into_bytes()), ("x.svg", b"<svg/>".to_vec())]);
    assert!(e.call("themes.import", json!({ "source": svg })).await.is_err());
    zip(&svg, &[("theme.json", theme(json!({"id": "s"})).to_string().into_bytes()), ("x.png", b"<html>".to_vec())]);
    assert!(e.call("themes.import", json!({ "source": svg })).await.is_err());
}

#[tokio::test]
async fn example_themes_are_clean() {
    let e = env();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/themes");
    let mut n = 0;
    for f in std::fs::read_dir(dir).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "json")) {
        let d = e.call("themes.import", json!({ "source": f.path() })).await.unwrap();
        assert_eq!((&d["report"]["warnings"], &d["report"]["cssRemoved"]), (&json!([]), &json!([])), "{:?}", f.file_name());
        n += 1;
    }
    assert!(n >= 6);
    let list = e.call("themes.list", json!({})).await.unwrap();
    assert_eq!((list["themes"].as_array().unwrap().len(), list["broken"].as_array().unwrap().len()), (n, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn plugins_bring_read_only_themes() {
    let e = env();
    let dir = e.dir.path().join("p");
    std::fs::create_dir_all(dir.join("themes")).unwrap();
    let mut m = manifest("com.test.themes", "1.0.0", json!({}));
    m["main"] = Value::Null;
    m["contributes"] = json!({ "themes": ["themes/a.json"] });
    std::fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
    std::fs::write(dir.join("themes/a.json"), theme(json!({})).to_string()).unwrap();
    e.call("plugins.devLink", json!({ "path": dir, "approve": [] })).await.unwrap();
    let id = "com.test.themes:mine";
    assert_eq!(e.call("themes.get", json!({ "id": id })).await.unwrap()["plugin"], "com.test.themes");
    assert!(e.call("themes.delete", json!({ "id": id })).await.is_err());
    e.call("plugins.disable", json!({ "id": "com.test.themes" })).await.unwrap();
    assert!(e.call("themes.get", json!({ "id": id })).await.is_err());
}

#[test]
fn schemas_have_unique_names() {
    let mut r = Registry::default();
    pumice_extend::register(&mut r);
    let doc = r.export();
    let names: Vec<&String> = doc["$defs"].as_object().unwrap().keys().collect();
    // schemars adds a number to a name that is taken, which would end up in the TypeScript client.
    assert!(names.iter().all(|n| !n.ends_with(|c: char| c.is_ascii_digit())), "{names:?}");
    assert!(doc["$defs"]["ThemeEntryIndex"].is_object(), "{names:?}");
}
