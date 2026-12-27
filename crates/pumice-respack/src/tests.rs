//! End-to-end tests with generated packs.

use crate::build::{self, BuildReport, PROVENANCE};
use crate::checks::WarningCode;
use crate::formats::{Compat, Format, FormatRange};
use crate::pack::Pack;
use crate::pack::fixture::{folder, meta, zip};
use crate::plan::{self, AssetState, Plan, PlanFilter, PlanPage};
use crate::png::fixture::solid;
use crate::project::{self, OverlayMode, OverrideRule, Project};
use crate::resolve::{LeftOut, Outcome};
use pumice_base::assets::AssetRegistry;
use pumice_base::prelude::*;
use std::time::Instant;

const T: &str = "assets/minecraft/textures/block/";

struct World {
    dir: tempfile::TempDir,
    ctx: Ctx,
}

impl World {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let ctx = App::for_tests(&dir.path().join("home"));
        Self { dir, ctx }
    }

    fn zip(&self, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let p = self.dir.path().join(name);
        zip(&p, files);
        p
    }

    fn project(&self, version: &str, sources: &[PathBuf]) -> Project {
        let t = project::target(&self.ctx, Some(version), None).unwrap();
        let mut p = project::create(&self.ctx, "Mix", t).unwrap();
        project::set_sources(&mut p, sources).unwrap();
        project::save(&self.ctx, &mut p).unwrap();
        p
    }

    fn plan(&self, p: &Project) -> Arc<Plan> {
        plan::compute(&self.ctx, p.clone()).unwrap()
    }

    fn build(&self, p: &Project, name: &str) -> (Pack, BuildReport) {
        let out = self.dir.path().join(name);
        let r = build::write(&self.ctx, &self.plan(p), &out, false, &TaskCtx::silent()).unwrap();
        (Pack::open(&out).unwrap(), r)
    }
}

fn read(p: &Pack, path: &str) -> String {
    let i = p.find(path).unwrap_or_else(|| panic!("{path} is missing"));
    String::from_utf8_lossy(&p.read(i).unwrap()).into_owned()
}

fn doc(p: &Pack, path: &str) -> Value {
    serde_json::from_str(&read(p, path)).unwrap()
}

fn outcome(plan: &Plan, path: &str) -> Outcome {
    plan.resolved.find(path).unwrap_or_else(|| panic!("{path} is not in the plan")).outcome.clone()
}

fn codes(plan: &Plan) -> Vec<WarningCode> {
    plan.warnings.iter().map(|w| w.code).collect()
}

fn page(plan: &Plan, filter: PlanFilter) -> PlanPage {
    plan::page(plan, &filter, Instant::now())
}

#[test]
fn priority_rules_exclusions_and_provenance() {
    let w = World::new();
    let m = meta(46);
    let a = w.zip(
        "A.zip",
        &[
            ("pack.mcmeta", &m),
            (&format!("{T}stone.png"), b"a"),
            (&format!("{T}dirt.png"), b"a"),
            (&format!("{T}same.png"), b"s"),
            ("LICENSE.txt", b"mine"),
            ("pack.png", b"icon a"),
        ],
    );
    let b = w.zip(
        "§6B.zip",
        &[
            ("pack.mcmeta", &m),
            (&format!("{T}stone.png"), b"b"),
            (&format!("{T}dirt.png"), b"b"),
            (&format!("{T}same.png"), b"s"),
            (&format!("{T}only.png"), b"b"),
            (&format!("{T}Thumbs.db"), b"x"),
            ("pack.png", b"icon b"),
        ],
    );
    let mut p = w.project("1.21.4", &[a, b]);
    let ids: Vec<String> = p.sources.iter().map(|s| s.id.clone()).collect();
    let plan = w.plan(&p);
    let state = |f: &str| page(&plan, PlanFilter { text: f.into(), ..Default::default() }).assets[0].state;
    assert_eq!(
        [state("stone"), state("same"), state("only"), state("thumbs")],
        [AssetState::Conflict, AssetState::Identical, AssetState::Unique, AssetState::LeftOut]
    );
    let conflicts = page(&plan, PlanFilter { only_conflicts: true, limit: 1, ..Default::default() });
    assert_eq!((conflicts.total, conflicts.assets.len(), conflicts.totals.files), (2, 1, 4));

    p.overrides = vec![
        OverrideRule { pattern: format!("{T}**"), source: ids[1].clone() },
        OverrideRule { pattern: format!("{T}dirt.png"), source: ids[0].clone() },
    ];
    p.excluded = vec!["**/only.png".into()];
    p.output.icon = Some(ids[1].clone());
    let (out, report) = w.build(&p, "out.zip");
    assert_eq!((read(&out, &format!("{T}stone.png")), read(&out, &format!("{T}dirt.png"))), ("b".into(), "a".into()));
    assert!(out.find(&format!("{T}only.png")).is_none() && out.find(&format!("{T}Thumbs.db")).is_none());
    assert_eq!(read(&out, "pack.png"), "icon b");
    assert!(report.skipped.is_empty());
    let v = doc(&out, PROVENANCE);
    assert_eq!(v["assets"][format!("{T}stone.png")], 1);
    assert_eq!(v["sources"][1]["name"], "B", "colour codes are removed");
    assert_eq!(v["sources"][0]["credits"][0], format!("credits/{}/LICENSE.txt", ids[0]));
    assert_eq!(read(&out, &format!("credits/{}/LICENSE.txt", ids[0])), "mine");
    assert_eq!(doc(&out, "pack.mcmeta")["pack"]["pack_format"], 46);
}

#[test]
fn companions_follow_their_texture() {
    let w = World::new();
    let m = meta(46);
    let f = |n: &str| format!("{T}{n}");
    let (stone, stone_meta, stone_n, stone_e) = (f("stone.png"), f("stone.png.mcmeta"), f("stone_n.png"), f("stone_e.png"));
    let (lava, lava_meta) = (f("lava.png"), f("lava.png.mcmeta"));
    // The top pack replaces the stone without its extras, and only animates the lava of the other.
    let a = w.zip("A.zip", &[("pack.mcmeta", &m), (&stone, b"a"), (&lava_meta, b"{\"animation\":{}}")]);
    let b = w.zip(
        "B.zip",
        &[
            ("pack.mcmeta", &m),
            (&stone, b"b"),
            (&stone_meta, b"{}"),
            (&stone_n, b"bn"),
            (&f("stone_n.png.mcmeta"), b"{}"),
            (&stone_e, b"be"),
            (&lava, b"b"),
            (&lava_meta, b"{}"),
        ],
    );
    let mut p = w.project("1.21.4", &[a, b]);
    let plan = w.plan(&p);
    let gone = Outcome::Out(LeftOut::Companion);
    for path in [&stone_meta, &stone_n, &stone_e, &f("stone_n.png.mcmeta")] {
        assert_eq!(outcome(&plan, path), gone, "{path}");
    }
    assert_eq!(
        (outcome(&plan, &lava), outcome(&plan, &lava_meta)),
        (Outcome::One(1), Outcome::One(0)),
        "a pack above may add settings, as in the game"
    );
    assert!(codes(&plan).contains(&WarningCode::CompanionsLeftOut));

    // Choosing the other stone brings everything along.
    p.overrides = vec![OverrideRule { pattern: stone.clone(), source: p.sources[1].id.clone() }];
    let plan = w.plan(&p);
    for path in [&stone, &stone_meta, &stone_n, &stone_e] {
        assert_eq!(outcome(&plan, path), Outcome::One(1), "{path}");
    }
    // A rule for the companion itself is respected.
    p.overrides = vec![OverrideRule { pattern: "**/*_n.png".into(), source: p.sources[1].id.clone() }];
    let plan = w.plan(&p);
    assert_eq!(
        (outcome(&plan, &stone), outcome(&plan, &stone_n), outcome(&plan, &stone_e)),
        (Outcome::One(0), Outcome::One(1), gone.clone())
    );
    // Without the setting only what the game itself ties together follows.
    p.overrides.clear();
    p.output.keep_companions = false;
    let plan = w.plan(&p);
    assert_eq!((outcome(&plan, &stone_n), outcome(&plan, &stone_meta)), (Outcome::One(1), gone.clone()));
    p.output.keep_companions = true;
    p.excluded = vec![stone.clone()];
    assert_eq!(outcome(&w.plan(&p), &stone_n), gone);
}

#[test]
fn shared_files_are_combined() {
    let w = World::new();
    let m = meta(46);
    let (lang, sounds, atlas) =
        ("assets/minecraft/lang/en_us.json", "assets/minecraft/sounds.json", "assets/minecraft/atlases/blocks.json");
    let a = w.zip(
        "A.zip",
        &[
            ("pack.mcmeta", &m),
            (lang, br#"{"x":"a"}"#),
            (sounds, br#"{"e":{"sounds":["a"]}}"#),
            (atlas, br#"{"sources":["a"]}"#),
            ("assets/minecraft/texts/splashes.txt", b"A!"),
        ],
    );
    let b = w.zip(
        "B.zip",
        &[
            ("pack.mcmeta", &m),
            (lang, b"\xef\xbb\xbf{\"x\":\"b\",\"y\":\"b\",}"),
            (sounds, br#"{"e":{"sounds":["b"]}}"#),
            (atlas, br#"{"sources":["b"]}"#),
            ("assets/minecraft/texts/splashes.txt", b"B!"),
        ],
    );
    let c = w.zip("C.zip", &[("pack.mcmeta", &m), (lang, b"broken"), ("assets/other/lang/en_us.json", b"{}")]);
    let mut p = w.project("1.21.4", &[a, b, c]);
    let (out, report) = w.build(&p, "out.zip");
    assert_eq!(doc(&out, lang), json!({"x": "a", "y": "b"}));
    assert_eq!(doc(&out, sounds), json!({"e": {"sounds": ["b", "a"]}}));
    assert_eq!(doc(&out, atlas), json!({"sources": ["b", "a"]}));
    assert_eq!(read(&out, "assets/minecraft/texts/splashes.txt"), "A!\nB!\n");
    assert_eq!(report.merged, 4);
    assert!(report.skipped.len() == 1 && report.skipped[0].reason.starts_with("C: "), "the unreadable file is reported");
    assert_eq!(doc(&out, PROVENANCE)["assets"][lang], json!([0, 1, 2]));

    // A rule for a folder only changes who goes first; an exact path takes one file as it is.
    p.overrides = vec![
        OverrideRule { pattern: "assets/minecraft/".into(), source: p.sources[1].id.clone() },
        OverrideRule { pattern: atlas.into(), source: p.sources[0].id.clone() },
    ];
    p.output.combine_splashes = false;
    let (out, _) = w.build(&p, "out2.zip");
    assert_eq!(doc(&out, lang), json!({"x": "b", "y": "b"}));
    assert_eq!(doc(&out, atlas), json!({"sources": ["a"]}));
    assert_eq!(read(&out, "assets/minecraft/texts/splashes.txt"), "B!");
}

#[test]
fn custom_items_of_two_packs_work_together() {
    let w = World::new();
    let old = "assets/minecraft/models/item/stick.json";
    let new = "assets/minecraft/items/stick.json";
    let plain = "assets/minecraft/items/bone.json";
    let make = |name: &str, format: u32, number: u32| {
        let model =
            json!({"parent": "item/handheld", "overrides": [{"predicate": {"custom_model_data": number}, "model": name}]}).to_string();
        let entry = json!({"threshold": number, "model": {"type": "model", "model": name}});
        let item = json!({"model": {"type": "range_dispatch", "property": "custom_model_data", "entries": [entry], "fallback": {"type": "model", "model": "minecraft:item/stick"}}}).to_string();
        let bone = json!({"model": {"type": "model", "model": name}}).to_string();
        w.zip(
            &format!("{name}{format}.zip"),
            &[("pack.mcmeta", &meta(format)), (old, model.as_bytes()), (new, item.as_bytes()), (plain, bone.as_bytes())],
        )
    };
    let p = w.project("1.21.1", &[make("a", 34, 7), make("b", 34, 3)]);
    let plan = w.plan(&p);
    assert_eq!(outcome(&plan, old), Outcome::Merged(vec![0, 1]));
    let (out, _) = w.build(&p, "old.zip");
    let numbers: Vec<_> =
        doc(&out, old)["overrides"].as_array().unwrap().iter().map(|o| o["predicate"]["custom_model_data"].clone()).collect();
    assert_eq!(numbers, [3, 7]);

    let mut p = w.project("1.21.4", &[make("a", 46, 7), make("b", 46, 3)]);
    let plan = w.plan(&p);
    assert_eq!(outcome(&plan, new), Outcome::Merged(vec![0, 1]));
    assert_eq!(outcome(&plan, old), Outcome::One(0), "no longer read from models");
    assert_eq!(outcome(&plan, plain), Outcome::One(0), "nothing to combine, so the top pack wins");
    let (out, _) = w.build(&p, "new.zip");
    assert_eq!(doc(&out, new)["model"]["entries"].as_array().unwrap().len(), 2);
    p.output.combine_items = false;
    assert_eq!(outcome(&w.plan(&p), new), Outcome::One(0));
}

#[test]
fn filters_hide_lower_packs_and_survive() {
    let w = World::new();
    let block = json!({"namespace": "minecraft", "path": "textures/block/.*"});
    let m = json!({"pack": {"pack_format": 46, "description": ""}, "filter": {"block": [block]}, "language": {"xx": {"name": "X"}}})
        .to_string();
    let a = w.zip("A.zip", &[("pack.mcmeta", m.as_bytes()), (&format!("{T}own.png"), b"a")]);
    let b = w.zip(
        "B.zip",
        &[
            ("pack.mcmeta", &meta(46)),
            (&format!("{T}own.png"), b"b"),
            (&format!("{T}hidden.png"), b"b"),
            ("assets/minecraft/textures/item/ok.png", b"b"),
        ],
    );
    let p = w.project("1.21.4", &[a.clone(), b.clone()]);
    let plan = w.plan(&p);
    assert_eq!(outcome(&plan, &format!("{T}hidden.png")), Outcome::Out(LeftOut::Filtered));
    let row = &page(&plan, PlanFilter { text: "OWN.png".into(), ..Default::default() }).assets[0];
    assert!(row.state == AssetState::Unique && row.candidates[1].hidden);
    let (out, _) = w.build(&p, "out.zip");
    assert_eq!(doc(&out, "pack.mcmeta")["filter"]["block"], json!([block]));
    assert_eq!(doc(&out, "pack.mcmeta")["language"]["xx"]["name"], "X");
    // Below, the filter does nothing to the pack above.
    let p = w.project("1.21.4", &[b, a]);
    assert_eq!(outcome(&w.plan(&p), &format!("{T}hidden.png")), Outcome::One(0));
}

/// What the game would show at `path` in a pack, for a format.
fn seen(p: &Pack, path: &str, format: u32) -> Option<String> {
    let i = p.resolve(path, Some(Format::new(format, 0)))?;
    Some(String::from_utf8_lossy(&p.read(i).unwrap()).into_owned())
}

#[test]
fn overlays_flattened_or_kept() {
    let w = World::new();
    let (x, y, z, lang) = (format!("{T}x.png"), format!("{T}y.png"), format!("{T}z.png"), "assets/minecraft/lang/en_us.json");
    let over = |dir: &str, path: &str| format!("{dir}/{path}");
    let m = |entries: Value| {
        json!({"pack": {"pack_format": 34, "supported_formats": [34, 64], "description": ""}, "overlays": {"entries": entries}}).to_string()
    };
    let ma = m(json!([{"directory": "new", "formats": [46, 64]}]));
    let mb = m(json!([{"directory": "mid", "formats": [42, 55]}]));
    let a = w.zip(
        "A.zip",
        &[
            ("pack.mcmeta", ma.as_bytes()),
            (&x, b"a"),
            (&over("new", &x), b"a-new"),
            (&over("new", &z), b"a-new"),
            (lang, br#"{"k":"a"}"#),
            (&over("new", lang), br#"{"k":"a-new"}"#),
        ],
    );
    let b = w.zip(
        "B.zip",
        &[
            ("pack.mcmeta", mb.as_bytes()),
            (&x, b"b"),
            (&y, b"b"),
            (&z, b"b"),
            (&over("mid", &x), b"b-mid"),
            (&over("mid", &y), b"b-mid"),
            (lang, br#"{"j":"b"}"#),
        ],
    );
    let sources = [Pack::open(&a).unwrap(), Pack::open(&b).unwrap()];
    let mut p = w.project("1.21.4", &[a, b]);

    let (out, report) = w.build(&p, "flat.zip");
    assert_eq!(
        (seen(&out, &x, 46), seen(&out, &y, 46), seen(&out, &z, 46)),
        (Some("a-new".into()), Some("b-mid".into()), Some("a-new".into()))
    );
    assert_eq!(doc(&out, lang), json!({"k": "a-new", "j": "b"}));
    assert!(out.meta.overlays.is_empty() && report.overlays.is_empty());
    assert_eq!((out.meta.compat(Format::new(46, 0)), out.meta.compat(Format::new(42, 0))), (Compat::Compatible, Compat::TooNew));

    p.output.overlays = OverlayMode::Keep;
    let (out, report) = w.build(&p, "keep.zip");
    assert_eq!(out.meta.declared(), Some(FormatRange::majors(34, 64)));
    assert_eq!(report.overlays, ["formats_42_45", "formats_46_55", "formats_56_64"]);
    for format in [34, 42, 45, 46, 55, 56, 64] {
        for path in [&x, &y, &z] {
            // The stack of both packs is the reference: the top one that has the file wins.
            let expected = sources.iter().find_map(|s| seen(s, path, format));
            assert_eq!(seen(&out, path, format), expected, "{path} at {format}");
        }
        let k = serde_json::from_str::<Value>(&seen(&out, lang, format).unwrap()).unwrap()["k"].clone();
        assert_eq!(k, if format >= 46 { "a-new" } else { "a" });
    }
    assert!(out.find(&format!("formats_56_64/{y}")).is_none(), "files equal to the base are not repeated");

    p.output.formats = Some(FormatRange::majors(46, 104));
    let (out, _) = w.build(&p, "wide.zip");
    for format in [46, 64, 69, 104] {
        assert_eq!(out.meta.compat(Format::new(format, 0)), Compat::Compatible, "{format}");
    }
    assert_eq!(seen(&out, &z, 69), Some("b".into()), "overlays end where the source says");
}

#[test]
fn connected_textures_stay_together() {
    let w = World::new();
    let m = meta(46);
    let d = "assets/minecraft/optifine/ctm/glass/";
    let f = |n: &str| format!("{d}{n}");
    let a = w.zip("A.zip", &[("pack.mcmeta", &m), (&f("clear.properties"), b"tiles=0-1"), (&f("0.png"), b"a0"), (&f("1.png"), b"a1")]);
    let b = w.zip(
        "B.zip",
        &[
            ("pack.mcmeta", &m),
            (&f("red.properties"), b"tiles=0-1 5"),
            (&f("0.png"), b"b0"),
            (&f("1.png"), b"a1"),
            (&f("5.png"), b"b5"),
            (&f("5_e.png"), b"b5e"),
        ],
    );
    let mut p = w.project("1.21.4", &[a, b]);
    let (out, _) = w.build(&p, "out.zip");
    let moved = format!("{d}pumice_b/");
    assert_eq!((read(&out, &f("0.png")), read(&out, &format!("{moved}0.png"))), ("a0".into(), "b0".into()));
    assert_eq!(read(&out, &format!("{moved}red.properties")), "tiles=0-1 5");
    assert_eq!(read(&out, &format!("{moved}5_e.png")), "b5e");
    assert!(out.find(&f("red.properties")).is_none() && out.find(&f("clear.properties")).is_some());
    assert!(codes(&w.plan(&p)).contains(&WarningCode::SetsMoved));
    p.output.keep_companions = false;
    let plan = w.plan(&p);
    assert!(codes(&plan).contains(&WarningCode::SetsSplit) && plan.resolved.moved.is_empty());
}

#[test]
fn warnings_about_models_versions_and_shaders() {
    let w = World::new();
    let model = br#"{"parent":"block/block","textures":{"a":"block/there","b":"minecraft:block/vanilla","c":"block/nowhere","d":"mod:block/x","e":"mine:block/x"}}"#;
    let shape = br#"{"textures":{"a":"block/there"},"elements":[]}"#;
    let there = format!("{T}there.png");
    let a = w.zip(
        "A.zip",
        &[
            ("pack.mcmeta", &meta(46)),
            (&there, b"a"),
            ("assets/minecraft/shaders/core/x.vsh", b""),
            ("assets/mine/textures/block/z.png", b""),
        ],
    );
    let b = w.zip(
        "B.zip",
        &[
            ("pack.mcmeta", &meta(3)),
            ("assets/minecraft/models/block/m.json", model),
            ("assets/minecraft/models/block/shape.json", shape),
            (&there, b"b"),
            ("assets/minecraft/textures/blocks/old.png", b""),
            ("assets/minecraft/shaders/core/y.vsh", b""),
            ("assets/minecraft/textures/block/Bad Name.png", b""),
        ],
    );
    let p = w.project("1.21.4", &[a, b]);
    let find = |plan: &Plan, code| plan.warnings.iter().find(|x| x.code == code).cloned();
    let plan = w.plan(&p);
    use WarningCode::*;
    assert!(find(&plan, MissingTextures).is_none(), "without the game files nothing is claimed");
    assert_eq!(find(&plan, MaybeMissingTextures).unwrap().paths, ["assets/mine/textures/block/x.png"]);
    assert_eq!(find(&plan, UnusedPaths).unwrap().paths, ["assets/minecraft/textures/blocks/old.png"]);
    assert_eq!(find(&plan, MixedModels).unwrap().paths, ["assets/minecraft/models/block/shape.json"]);
    assert_eq!(find(&plan, ShadersOtherVersion).unwrap().source, Some(1));
    assert_eq!(find(&plan, FormatTooOld).unwrap().source, Some(1));
    assert_eq!(find(&plan, InvalidNames).unwrap().count, 1);
    assert!(find(&plan, ShadersMixed).is_some());
    let mut sorted = plan.warnings.clone();
    sorted.sort_by_key(|w| w.severity);
    assert_eq!(sorted.iter().map(|w| w.code).collect::<Vec<_>>(), codes(&plan));

    // With the game installed the check is exact, and copies of its files can be dropped.
    let jar = w.ctx.paths.versions().join("1.21.4/1.21.4.jar");
    zip(
        &jar,
        &[
            ("assets/.mcassetsroot", b""),
            ("assets/minecraft/textures/block/vanilla.png", b"v"),
            (&there, b"b"),
            (&format!("{there}.mcmeta"), b"{}"),
        ],
    );
    let mut p = p;
    p.output.drop_vanilla_copies = true;
    p.sources.reverse();
    let plan = w.plan(&p);
    assert_eq!(find(&plan, MissingTextures).unwrap().paths, [format!("{T}nowhere.png")]);
    assert_eq!(outcome(&plan, &there), Outcome::Out(LeftOut::VanillaCopy));
}

#[test]
fn builds_are_repeatable_and_careful() {
    let w = World::new();
    let m = meta(46);
    let texture = solid(32, 32, [10, 20, 30, 255]);
    let a = w.zip(
        "A.zip",
        &[
            ("pack.mcmeta", &m),
            (&format!("{T}a.png"), &texture),
            ("assets/minecraft/lang/en_us.json", b"{ \"a\" : \"1\" }"),
            ("assets/minecraft/models/block/a.json", b"{ \"parent\" : \"x\", \"n\": 1.0 }"),
        ],
    );
    folder(
        &w.dir.path().join("B"),
        &[
            ("pack.mcmeta", &m),
            (&format!("{T}a.png"), b"other"),
            (&format!("{T}b.png"), &texture),
            ("assets/minecraft/lang/en_us.json", b"{}"),
        ],
    );
    let mut p = w.project("26.4.1", &[a.clone(), w.dir.path().join("B")]);
    p.output.optimize_png = true;
    let (one, r1) = w.build(&p, "one.zip");
    let (_, r2) = w.build(&p, "two.zip");
    assert_eq!(r1.sha1, r2.sha1);
    assert_eq!(std::fs::read(w.dir.path().join("one.zip")).unwrap(), std::fs::read(w.dir.path().join("two.zip")).unwrap());
    assert!(r1.saved > 0);
    assert_eq!(read(&one, "assets/minecraft/models/block/a.json"), r#"{"parent":"x","n":1.0}"#);
    assert_eq!(doc(&one, "pack.mcmeta")["pack"]["min_format"], 104);
    assert_eq!(one.meta.compat(Format::new(104, 0)), Compat::Compatible);

    let plan = w.plan(&p);
    let go = |to: &Path, overwrite| build::write(&w.ctx, &plan, to, overwrite, &TaskCtx::silent());
    assert!(go(&w.dir.path().join("one.zip"), false).is_ok(), "an earlier build is replaced");
    assert!(go(&a, true).is_err(), "never over a source");
    let other = w.dir.path().join("other.zip");
    std::fs::write(&other, b"precious").unwrap();
    assert_eq!(go(&other, false).unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(std::fs::read(&other).unwrap(), b"precious");
    let left: Vec<_> =
        std::fs::read_dir(w.dir.path()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
    assert!(left.is_empty(), "no temporary files stay behind");
}

#[test]
fn damaged_files_are_reported_not_fatal() {
    let w = World::new();
    let a = w.zip("A.zip", &[("pack.mcmeta", &meta(46)), (&format!("{T}good.png"), b"fine"), (&format!("{T}bad.png"), &[7; 4000])]);
    let mut bytes = std::fs::read(&a).unwrap();
    // Destroy the compressed data right after the local header of the bad file.
    let name = format!("{T}bad.png");
    let at = bytes.windows(name.len()).position(|x| x == name.as_bytes()).unwrap() + name.len();
    bytes[at..at + 6].fill(0xff);
    std::fs::write(&a, bytes).unwrap();
    let (out, report) = w.build(&w.project("1.21.4", &[a]), "out.zip");
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].path, name);
    assert_eq!(read(&out, &format!("{T}good.png")), "fine");
}

async fn call(w: &World, method: &str, params: Value) -> Result<Value> {
    let mut r = Registry::default();
    crate::register(&mut r);
    r.call(&w.ctx, method, params).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_whole_flow_through_the_registry() {
    let w = World::new();
    let i = w.ctx.instances.create(Instance::new(String::new(), "Play".into(), "1.21.4".into(), None)).unwrap();
    let game = w.ctx.paths.game_dir(&i.id);
    let packs = game.join("resourcepacks");
    let strip = crate::png::fixture::png(2, 4, |_, y| if y < 2 { [255, 0, 0, 255] } else { [0, 255, 0, 255] });
    let block = format!("{T}a.png");
    zip(
        &packs.join("Low.zip"),
        &[
            ("pack.mcmeta", &meta(46)),
            (&block, &strip),
            (&format!("{block}.mcmeta"), br#"{"animation":{"frames":[1,0]}}"#),
            ("pack.png", &strip),
        ],
    );
    zip(&packs.join("Top [x] #1.zip"), &[("pack.mcmeta", &meta(46)), (&block, &solid(4, 4, [1, 2, 3, 255])), ("pack.png", &strip)]);
    let options = game.join("options.txt");
    std::fs::write(
        &options,
        "lang:es_es\nresourcePacks:[\"vanilla\",\"file/Low.zip\",\"mod/x\",\"file/Top [x] #1.zip\",\"file/gone.zip\"]\nfov:1\n",
    )
    .unwrap();

    let made = call(&w, "respack.fromInstance", json!({"instance": "play"})).await.unwrap();
    assert_eq!(made["skipped"], json!(["file/gone.zip", "mod/x"]));
    let project = &made["project"];
    assert_eq!((project["sources"][0]["name"].as_str(), project["sources"][1]["name"].as_str()), (Some("Top [x] #1"), Some("Low")));
    // Two chosen packs, one of them not selected in the game.
    zip(&packs.join("New.zip"), &[("pack.mcmeta", &meta(46))]);
    let chosen = json!({"instance": "play", "name": "Some", "files": ["resourcepacks/New.zip", "Low.zip"]});
    let some = call(&w, "respack.fromInstance", chosen).await.unwrap()["project"].clone();
    assert_eq!((&some["sources"][0]["name"], &some["sources"][1]["name"]), (&json!("Low"), &json!("New")));
    call(&w, "respack.delete", json!({"id": some["id"], "permanent": true})).await.unwrap();
    let id = project["id"].as_str().unwrap();

    let plan = call(&w, "respack.plan", json!({"id": id, "filter": {"onlyConflicts": true}})).await.unwrap();
    let row = &plan["assets"][0];
    assert_eq!((row["path"].as_str(), &row["winners"], &row["state"]), (Some(block.as_str()), &json!([0]), &json!("conflict")));
    assert_eq!((&row["candidates"][1]["frames"], &row["candidates"][1]["width"]), (&json!(2), &json!(2)));

    // Images of both sides, the icon and the result.
    let mut assets = AssetRegistry::default();
    crate::register_assets(&mut assets);
    let url = row["candidates"][1]["url"].as_str().unwrap();
    let image = assets.serve(&w.ctx, &format!("{url}&frame=0")).await.unwrap();
    assert!(image.immutable && image.mime == "image/png");
    let pixels = image::load_from_memory(&image.bytes).unwrap().to_rgba8();
    assert_eq!((pixels.dimensions(), pixels.get_pixel(0, 0).0), ((2, 2), [0, 255, 0, 255]), "the first frame shown is number 1");
    assert_eq!(assets.serve(&w.ctx, plan["sources"][0]["iconUrl"].as_str().unwrap()).await.unwrap().bytes, strip);
    let merged = assets.serve(&w.ctx, &format!("/respack/{id}/merged/{block}")).await.unwrap();
    assert_eq!(merged.bytes, solid(4, 4, [1, 2, 3, 255]));
    for bad in [
        format!("/respack/{id}/7/x"),
        format!("/respack/{id}/0/%2e%2e/x"),
        "/respack/_file/abc/x".into(),
        "/respack/_instance/play/..%2F..%2Finstance.json/x".into(),
    ] {
        assert!(assets.serve(&w.ctx, &bad).await.is_err(), "{bad}");
    }

    let info = call(&w, "respack.inspect", json!({"path": "Top [x] #1.zip", "instance": "play"})).await.unwrap();
    assert_eq!((&info["compat"], &info["versions"], &info["resolution"]), (&json!("compatible"), &json!("1.21.4"), &json!(4)));
    assert_eq!(assets.serve(&w.ctx, info["iconUrl"].as_str().unwrap()).await.unwrap().bytes, strip);
    let full = packs.join("Low.zip");
    let info = call(&w, "respack.inspect", json!({"path": full, "mcVersion": "26.4"})).await.unwrap();
    assert_eq!(info["compat"], "too_old");
    assert!(assets.serve(&w.ctx, info["iconUrl"].as_str().unwrap()).await.is_ok());
    assert!(call(&w, "respack.inspect", json!({"path": "../../x", "instance": "play"})).await.is_err());

    call(&w, "respack.update", json!({"id": id, "name": "My mix", "output": {"fileName": "Mix"}})).await.unwrap();
    let task = call(&w, "respack.build", json!({"project": id, "enable": true})).await.unwrap();
    let report = w.ctx.tasks.wait_ok(task["id"].as_str().unwrap()).await.unwrap();
    assert_eq!((&report["enabled"], &report["wrongVersion"]), (&json!(true), &json!(false)));
    let after = std::fs::read_to_string(&options).unwrap();
    assert_eq!(after, "lang:es_es\nresourcePacks:[\"vanilla\",\"mod/x\",\"file/Mix.zip\",\"file/gone.zip\"]\nfov:1\n");
    let info = call(&w, "respack.inspect", json!({"path": "Mix.zip", "instance": "play"})).await.unwrap();
    assert_eq!(info["mergedFrom"], json!(["Top [x] #1", "Low"]));

    assert_eq!(call(&w, "respack.projects", json!({})).await.unwrap().as_array().unwrap().len(), 1);
    assert!(
        call(&w, "respack.create", json!({"name": "Bad", "target": {"mcVersion": "1.21.4"}, "sources": [packs.join("no.zip")]}))
            .await
            .is_err()
    );
    assert_eq!(call(&w, "respack.projects", json!({})).await.unwrap().as_array().unwrap().len(), 1, "a failed creation leaves nothing");
    assert!(call(&w, "respack.formats", json!({})).await.unwrap()[0]["versions"].as_array().is_some());
    call(&w, "respack.delete", json!({"id": id})).await.unwrap();
}

/// Every crate shares one list of type names for the generated TypeScript client.
#[test]
fn exported_types_have_distinct_names() {
    let mut r = Registry::default();
    crate::register(&mut r);
    let v = r.export();
    let names: Vec<&String> = v["$defs"].as_object().unwrap().keys().collect();
    assert!(names.iter().any(|n| *n == "RespackPlan") && names.iter().any(|n| *n == "ResourcePackInfo"));
    let generic = ["Format", "Category", "Warning", "Project", "Target", "Span", "Severity", "Layout", "Totals"];
    assert!(!names.iter().any(|n| generic.contains(&n.as_str())), "{names:?}");
}

#[test]
fn legacy_packs_are_explained() {
    let w = World::new();
    let old = w.zip("Old.zip", &[("terrain.png", b"x"), ("pack.txt", b"old")]);
    let p = w.project("1.21.4", &[old]);
    let plan = w.plan(&p);
    assert!(codes(&plan).contains(&WarningCode::LegacyPack));
    assert!(plan.require_all().is_err());
    std::fs::remove_file(&p.sources[0].path).unwrap();
    assert!(codes(&w.plan(&p)).contains(&WarningCode::SourceMissing));
}

/// Two packs with 15,000 files each, most of them shared, like two complete 1.21 packs.
#[test]
fn plans_big_packs_quickly() {
    let w = World::new();
    let make = |name: &str, seed: u8| {
        let mut files: Vec<(String, Vec<u8>)> = vec![("pack.mcmeta".into(), meta(46))];
        for i in 0..9_000u32 {
            // Same content in both packs for one file in three.
            let c = if i % 3 == 0 { 0 } else { seed };
            files.push((format!("{T}t{i}.png"), solid(16, 16, [c, (i % 250) as u8, (i / 250) as u8, 255])));
        }
        for i in 0..1_000u32 {
            files.push((format!("{T}t{i}.png.mcmeta"), b"{\"animation\":{\"frametime\":2}}".to_vec()));
        }
        for i in 0..4_000u32 {
            files.push((
                format!("assets/minecraft/models/block/m{i}.json"),
                format!(
                    "{{\"parent\":\"block/cube_all\",\"textures\":{{\"all\":\"block/t{i}\",\"x\":\"block/t{}\"}},\"s\":{seed}}}",
                    i + 1
                )
                .into_bytes(),
            ));
        }
        for i in 0..1_000u32 {
            files.push((
                format!("assets/minecraft/blockstates/b{i}.json"),
                format!("{{\"variants\":{{\"a=1\":{{\"model\":\"block/m{i}\"}},\"a={}\":{{\"model\":\"x{seed}\"}}}}}}", seed + 2)
                    .into_bytes(),
            ));
        }
        let borrowed: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        w.zip(name, &borrowed)
    };
    let p = w.project("1.21.4", &[make("A.zip", 1), make("B.zip", 2)]);
    let started = Instant::now();
    let plan = w.plan(&p);
    let first = started.elapsed();
    let again = Instant::now();
    let page = page(&w.plan(&p), PlanFilter { only_conflicts: true, ..Default::default() });
    let paged = again.elapsed();
    let build = Instant::now();
    let (_, report) = w.build(&p, "out.zip");
    let built = build.elapsed();
    // Printed with `--nocapture`; the limit below is generous because tests run unoptimised.
    let _ = std::io::Write::write_fmt(
        &mut std::io::stderr(),
        format_args!("plan of 2 x 15,001 files: {first:?}, next page: {paged:?}, build of {} files: {built:?}\n", report.files),
    );
    assert_eq!(plan.resolved.assets.len(), 15_000);
    assert_eq!((page.totals.conflicts, page.totals.merged), (6_000 + 4_000, 1_000));
    assert!(first.as_secs() < 20, "{first:?}");
}

/// Merge real packs: put zips in a folder, set `PUMICE_RESPACK_SAMPLES` to it and run with
/// `--ignored --nocapture`. `PUMICE_RESPACK_VERSION`, `PUMICE_RESPACK_JAR` (client jar) and
/// `PUMICE_RESPACK_OUT` (folder for the results) are optional.
#[test]
#[ignore = "needs real packs"]
fn live_sample_packs() {
    let dir = std::env::var_os("PUMICE_RESPACK_SAMPLES").map(PathBuf::from).expect("set PUMICE_RESPACK_SAMPLES");
    let version = std::env::var("PUMICE_RESPACK_VERSION").unwrap_or("1.21.4".into());
    let w = World::new();
    if let Some(jar) = std::env::var_os("PUMICE_RESPACK_JAR") {
        let to = w.ctx.paths.versions().join(&version);
        std::fs::create_dir_all(&to).unwrap();
        std::fs::copy(jar, to.join(format!("{version}.jar"))).unwrap();
    }
    let mut sources: Vec<PathBuf> =
        std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "zip")).collect();
    sources.sort();
    let say = |s: String| drop(std::io::Write::write_all(&mut std::io::stderr(), format!("{s}\n").as_bytes()));
    for s in &sources {
        let started = Instant::now();
        let pack = Pack::open(s).unwrap();
        let i = crate::inspect::describe(&pack, Some(project::target(&w.ctx, Some(&version), None).unwrap().format), String::new());
        say(format!(
            "{} | {:?} | {:?} | {:?} | {:?}x | {} files | {:?} | {:?}",
            i.name,
            crate::mcmeta::plain(&i.description),
            i.versions,
            i.compat,
            i.resolution,
            i.files,
            i.overlays.iter().filter(|o| o.active).map(|o| &o.directory).collect::<Vec<_>>(),
            started.elapsed()
        ));
    }
    let mut p = w.project(&version, &sources);
    for (name, png, mode) in
        [("flat.zip", false, OverlayMode::Flatten), ("small.zip", true, OverlayMode::Flatten), ("keep.zip", false, OverlayMode::Keep)]
    {
        p.output.optimize_png = png;
        p.output.overlays = mode;
        let started = Instant::now();
        let plan = w.plan(&p);
        let planned = started.elapsed();
        let first = page(&plan, PlanFilter::default());
        let (_, r) = w.build(&p, name);
        if let Some(to) = std::env::var_os("PUMICE_RESPACK_OUT") {
            std::fs::copy(&r.path, Path::new(&to).join(name)).unwrap();
        }
        say(format!(
            "{name}: plan {planned:?}, build {} ms, {} files, {} merged, {} bytes, saved {}, overlays {:?}, {:?}",
            r.took_ms, r.files, r.merged, r.size, r.saved, r.overlays, first.totals
        ));
        for s in r.skipped.iter().take(5) {
            say(format!("  skipped {}: {}", s.path, s.reason));
        }
        if mode == OverlayMode::Flatten && !png {
            for x in &first.warnings {
                say(format!(
                    "  [{:?}] {:?} {}: {} {:?}",
                    x.severity,
                    x.code,
                    x.source.map_or("-", |s| &p.sources[s].name),
                    x.text,
                    x.paths.iter().take(3).collect::<Vec<_>>()
                ));
            }
        }
    }
}
