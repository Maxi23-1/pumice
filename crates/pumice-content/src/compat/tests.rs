use super::findings::FindingKind;
use super::fix::CompatFixKind;
use super::learned::Good;
use super::testkit::*;
use super::*;
use crate::classfile::Element;
use pumice_base::instance::LoaderKind;

const START: &str = r#""entrypoints":{"main":["a.Main"]},"depends":{"b":"*"}"#;

/// A mod that does `code` when the game starts, and maybe more.
fn a(meta: &str, code: Vec<I>, more: Vec<C>) -> Jar {
    let mut list = vec![class("a/Main", vec![method("onInitialize", code)])];
    list.extend(more);
    Jar::default().fabric("a", "1.0", meta).classes(list)
}

fn b(classes: Vec<C>) -> Jar {
    Jar::default().fabric("b", "2.0", "").classes(classes)
}

fn said(r: &CompatReport) -> Vec<(FindingKind, Certainty)> {
    r.findings.iter().map(|f| (f.kind, f.certainty)).collect()
}

fn call(name: &'static str) -> I {
    I::Static("lib/of/b/Api", name, "()V")
}

#[test]
fn a_missing_method_is_as_bad_as_the_moment_it_is_called() {
    let mut t = Bench::new(LoaderKind::Fabric);
    let api = || b(vec![class("lib/of/b/Api", vec![method("old", vec![])])]);
    t.put("b.jar", api()).put("a.jar", a(START, vec![call("old")], vec![]));
    let r = t.check();
    assert_eq!((said(&r), r.verdict, r.read, r.mods, r.game_checked), (vec![], Verdict::Ready, 2, 2, true));

    t.put("a.jar", a(START, vec![call("new")], vec![]));
    let r = t.check();
    assert_eq!(said(&r), [(FindingKind::Link, Certainty::WillCrash)]);
    assert_eq!((r.verdict, r.read), (Verdict::WillCrash, 1), "only the new jar was read");
    let f = &r.findings[0];
    assert_eq!(f.message.en, "The game will close while it starts: a uses parts of b that version 2.0 does not have.");
    assert_eq!(f.evidence[0].en, "a.Main.onInitialize calls new() of lib.of.b.Api, which does not exist here.");
    assert_eq!(f.mods.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    assert_eq!(f.fixes.last().unwrap().kind, CompatFixKind::Disable);

    // Through another class of its own, but still for certain.
    let helper = class("a/Helper", vec![M { access: 9, ..method("go", vec![call("new")]) }]);
    t.put("a.jar", a(START, vec![I::Static("a/Helper", "go", "()V")], vec![helper]));
    assert_eq!(said(&t.check()), [(FindingKind::Link, Certainty::WillCrash)]);

    t.put("a.jar", a(START, vec![I::Maybe(vec![call("new")])], vec![]));
    assert_eq!(said(&t.check()), [(FindingKind::Link, Certainty::Probably)]);

    t.put("a.jar", a(START, vec![I::Try(vec![call("new")])], vec![]));
    assert_eq!(said(&t.check()), [], "the mod is prepared for it");

    let forgotten = class("a/Unused", vec![method("x", vec![call("new")])]);
    t.put("a.jar", a(START, vec![], vec![forgotten]));
    assert_eq!(said(&t.check()), [], "nothing leads there");
}

#[test]
fn a_class_that_is_not_here() {
    let uses = |class: &'static str| vec![I::Maybe(vec![I::Static(class, "go", "()V")])];
    let api = || vec![class("lib/of/b/Api", vec![])];
    let mut t = Bench::new(LoaderKind::Fabric);
    t.put("b.jar", b(api())).put("a.jar", a(START, uses("lib/of/b/Gone"), vec![]));
    assert_eq!(said(&t.check()), [(FindingKind::Link, Certainty::Probably)]);
    t.put("a.jar", a(START, uses("lib/of/b/addon/Api"), vec![]));
    assert_eq!(said(&t.check()), [], "it can be of a mod by the same author that is not installed");

    // A mod that has moved all of its classes is known by both names.
    let sodium = Jar::default().fabric("sodium", "0.8", "").classes(vec![class("net/caffeinemc/mods/sodium/Api", vec![])]);
    t.put("b.jar", sodium).put("a.jar", a(START, uses("me/jellysquid/mods/sodium/Api"), vec![]));
    assert_eq!(said(&t.check()).iter().filter(|s| s.0 == FindingKind::Link).count(), 0, "it may know the new one too");
    let needs = START.replace(r#""b":"*""#, r#""sodium":"*""#);
    t.put("a.jar", a(&needs, uses("me/jellysquid/mods/sodium/Api"), vec![]));
    assert_eq!(said(&t.check()), [(FindingKind::Link, Certainty::Probably)]);
}

#[test]
fn code_for_other_versions_of_an_optional_mod() {
    let maybe = |name| I::Maybe(vec![call(name)]);
    let part = |name, code| class(name, vec![M { access: 9, ..method("go", code) }]);
    let go = |name| I::Maybe(vec![I::Static(name, "go", "()V")]);
    let alone = START.replace(r#","depends":{"b":"*"}"#, "");
    let mut t = Bench::new(LoaderKind::Fabric);
    t.put("b.jar", b(vec![class("lib/of/b/Api", vec![method("new", vec![])])]));
    let old = part("a/ForOld", vec![maybe("old")]);
    t.put("a.jar", a(&alone, vec![go("a/ForOld")], vec![old.clone()]));
    assert_eq!(said(&t.check()), [(FindingKind::Link, Certainty::MayMisbehave)], "nothing of it fits");
    let new = part("a/ForNew", vec![maybe("new")]);
    t.put("a.jar", a(&alone, vec![go("a/ForOld"), go("a/ForNew")], vec![old, new]));
    assert_eq!(said(&t.check()), [], "it has a part for each version");
    let mixed = part("a/ForOld", vec![maybe("old"), maybe("new")]);
    t.put("a.jar", a(&alone, vec![go("a/ForOld")], vec![mixed]));
    assert_eq!(said(&t.check()), [(FindingKind::Link, Certainty::MayMisbehave)], "one part that fits only in half");

    // Code in a mixin for a class that is gone.
    let odd = mixin("a/mixin/Odd", "lib/of/b/Gone", vec![method("extra", vec![call("old")])]);
    let meta = format!(r#"{START},"mixins":["a.mixins.json"]"#);
    t.put("a.jar", a(&meta, vec![], vec![odd]).mixins("a", &["Odd"], ""));
    assert_eq!(said(&t.check()), []);
}

#[test]
fn what_is_there_is_found() {
    let mut t = Bench::new(LoaderKind::Fabric);
    let parent = class("lib/of/b/Base", vec![method("new", vec![])]);
    let api = C { parent: "lib/of/b/Base", ..class("lib/of/b/Api", vec![]) };
    t.put("a.jar", a(START, vec![call("new")], vec![])).put("b.jar", b(vec![parent, api]));
    assert_eq!(said(&t.check()), [], "from the parent");

    // A mixin of a third mod adds it.
    t.put("b.jar", b(vec![class("lib/of/b/Api", vec![])]));
    assert_eq!(said(&t.check()), [(FindingKind::Link, Certainty::WillCrash)]);
    let c = Jar::default().fabric("c", "1", r#""mixins":["c.mixins.json"]"#).mixins("c", &["Add"], "");
    t.put("c.jar", c.classes(vec![mixin("c/mixin/Add", "lib/of/b/Api", vec![method("new", vec![])])]));
    assert_eq!(said(&t.check()), []);

    // The class is gone, but its package shows whose it was.
    t.list.pop();
    t.put("b.jar", b(vec![class("lib/of/b/Other", vec![])]));
    let r = t.check();
    assert_eq!(said(&r), [(FindingKind::Link, Certainty::WillCrash)]);
    assert!(r.findings[0].evidence[0].en.contains("uses lib.of.b.Api"), "{:?}", r.findings[0].evidence);
}

/// A mod with one mixin for the client.
fn mixing(id: &'static str, class_name: &'static str, target: &str, hooks: Vec<M>, more: &str) -> Jar {
    Jar::default()
        .fabric(id, "1", &format!(r#""mixins":["{id}.mixins.json"]"#))
        .mixins(id, &["X"], more)
        .classes(vec![mixin(class_name, target, hooks)])
}

#[test]
fn mixins_against_the_game() {
    let mc = "net/minecraft/client/Minecraft";
    let mut t = Bench::new(LoaderKind::Fabric);
    t.put("a.jar", mixing("a", "a/mixin/X", mc, vec![hook("Inject", "tick", None), hook("Redirect", "tick()V", Some(TICK))], ""));
    assert_eq!(said(&t.check()), []);

    t.put("a.jar", mixing("a", "a/mixin/X", mc, vec![hook("Inject", "gone", None)], ""));
    let r = t.check();
    assert_eq!(said(&r), [(FindingKind::Game, Certainty::WillCrash)]);
    assert_eq!(r.findings[0].evidence[0].en, "X changes gone in Minecraft, which does not exist here.");

    // The place inside the method.
    t.put("a.jar", mixing("a", "a/mixin/X", mc, vec![hook("Inject", "close", Some(TICK))], ""));
    assert_eq!(said(&t.check()), [(FindingKind::Game, Certainty::WillCrash)]);

    // A class that the game only needs in a world.
    t.put("a.jar", mixing("a", "a/mixin/X", "net/minecraft/server/Late", vec![hook("Inject", "gone", None)], ""));
    assert_eq!(said(&t.check()), [(FindingKind::Game, Certainty::Probably)]);

    // Somebody decides in code whether it is used.
    t.put("a.jar", mixing("a", "a/mixin/X", mc, vec![hook("Inject", "gone", None)], r#","plugin":"a.Plugin""#));
    assert_eq!(said(&t.check()), []);
}

#[test]
fn mixins_against_each_other() {
    let mc = "net/minecraft/client/Minecraft";
    let mut t = Bench::new(LoaderKind::Fabric);
    let redirect = || vec![hook("Redirect", "tick", Some(TICK))];
    t.put("a.jar", mixing("a", "a/mixin/X", mc, redirect(), "")).put("b.jar", mixing("b", "b/mixin/X", mc, redirect(), ""));
    let r = t.check();
    assert_eq!(said(&r), [(FindingKind::Clash, Certainty::WillCrash)]);
    assert!(r.findings[0].message.en.contains("a and b") || r.findings[0].message.en.contains("b and a"));

    t.put("b.jar", mixing("b", "b/mixin/X", mc, vec![hook("WrapOperation", "tick", Some(TICK)), hook("Inject", "tick", Some(TICK))], ""));
    assert_eq!(said(&t.check()), [], "wrapping a replaced call works");

    // Whole methods: one of them is lost.
    let all = || vec![overwrite("tick", vec![])];
    t.put("a.jar", mixing("a", "a/mixin/X", mc, all(), "")).put("b.jar", mixing("b", "b/mixin/X", mc, all(), ""));
    assert_eq!(said(&t.check()), [(FindingKind::Clash, Certainty::MayMisbehave)]);

    // What another mod looks for is gone with the old code.
    let hooks = vec![hook("Inject", "tick()V", Some(TICK))];
    t.put("b.jar", mixing("b", "b/mixin/X", mc, hooks, ""));
    let r = t.check();
    assert_eq!(said(&r), [(FindingKind::Clash, Certainty::WillCrash)]);
    assert!(r.findings[0].evidence[0].en.ends_with("but a has replaced that code."), "{:?}", r.findings[0].evidence);
}

#[test]
fn mixins_into_other_mods() {
    let mut t = Bench::new(LoaderKind::Fabric);
    let api = "lib/of/b/Api";
    t.put("a.jar", mixing("a", "a/mixin/X", api, vec![hook("Inject", "draw", None)], ""));
    assert_eq!(said(&t.check()), [], "the other mod is not here");
    t.put("b.jar", b(vec![class(api, vec![method("draw", vec![])])]));
    assert_eq!(said(&t.check()), []);
    t.put("b.jar", b(vec![class(api, vec![method("render", vec![])])]));
    assert_eq!(said(&t.check()), [(FindingKind::Link, Certainty::Probably)]);
    let again = t.check();
    assert_eq!((said(&again), again.read), (vec![(FindingKind::Link, Certainty::Probably)], 0), "the same from memory");
}

#[test]
fn how_files_are_packed() {
    let mut t = Bench::new(LoaderKind::Neoforge);
    let one = |id: &str, class_name| Jar::default().neoforge(id, "1", "").classes(vec![class(class_name, vec![])]);
    t.put("a.jar", one("a", "shared/lib/A")).put("b.jar", one("b", "shared/lib/B"));
    let r = t.check();
    assert_eq!(said(&r), [(FindingKind::Package, Certainty::WillCrash)]);
    assert!(r.findings[0].evidence[0].en.contains("shared.lib"));

    let mut t = Bench::new(LoaderKind::Fabric);
    let lib = |m| class("shared/lib/A", vec![method(m, vec![])]);
    t.put("a.jar", Jar::default().fabric("a", "1", "").classes(vec![lib("x")]));
    t.put("b.jar", b(vec![lib("y")]));
    let r = t.check();
    assert_eq!((said(&r), r.verdict), (vec![(FindingKind::Copies, Certainty::Information)], Verdict::Ready));
}

#[test]
fn files_for_another_layer_or_loader() {
    let jar = |id: &str, class_name| Jar::default().neoforge(id, "1", "").classes(vec![class(class_name, vec![])]);
    let mut t = Bench::new(LoaderKind::Neoforge);
    t.put("a.jar", jar("a", "same/of/all/One")).put("b.jar", jar("b", "same/of/all/Two"));
    assert_eq!(said(&t.check()), [(FindingKind::Package, Certainty::WillCrash)]);
    let library = |j: Jar| j.file("META-INF/MANIFEST.MF", "Manifest-Version: 1.0\nFMLModType: LIBRARY\n");
    t.put("b.jar", library(Jar::default().classes(vec![class("same/of/all/Two", vec![])])));
    assert_eq!(said(&t.check()), [], "Forge keeps the two apart");

    // A class in a place where Java does not look for it.
    let spare = Jar::default().neoforge("b", "1", "").classes(vec![class("own/of/b/Two", vec![])]);
    let hidden = Asm::default().build(&class("same/of/all/Two", vec![]));
    t.put("b.jar", spare.file("spare/same/of/all/Two.class", hidden));
    assert_eq!(said(&t.check()), []);

    let fabric = Jar::default().fabric("c", "1", "").classes(vec![class("same/of/all/Three", vec![])]);
    t.put("b.jar", fabric);
    assert_eq!(said(&t.check()), [(FindingKind::Declared, Certainty::Probably)], "made for another loader");
    t.put("connector.jar", jar("connector", "org/sinytra/Connector"));
    assert_eq!(said(&t.check()), [], "Connector translates it");
}

#[test]
fn a_file_that_only_wraps_a_mod() {
    let mut t = Bench::new(LoaderKind::Neoforge);
    let inner = Jar::default().neoforge("b", "2", "").classes(vec![class("lib/of/b/Api", vec![method("new", vec![])])]);
    let list = r#"{"jars":[{"identifier":{"group":"g","artifact":"b"},"version":{"range":"[1,)","artifactVersion":"2"},"path":"META-INF/jarjar/b.jar"}]}"#;
    let wrap = Jar::default().file("META-INF/jarjar/metadata.json", list).file("META-INF/jarjar/b.jar", inner.bytes(t.dir.path()));
    t.put("b-standalone.jar", wrap.clone());
    let entry = |name| {
        let mut c = class("a/Main", vec![method("<init>", vec![call(name)])]);
        c.notes = vec![note("Lnet/neoforged/fml/common/Mod;", &[("value", Element::Text("a".into()))])];
        Jar::default().neoforge("a", "1", "").classes(vec![c])
    };
    t.put("a.jar", entry("new"));
    assert_eq!(said(&t.check()), []);
    t.put("a.jar", entry("old"));
    assert_eq!(said(&t.check()), [(FindingKind::Link, Certainty::WillCrash)]);
    // Also when the wrapping describes itself as the same mod, as Sodium does.
    t.put("a.jar", entry("new")).put("b-standalone.jar", wrap.neoforge("b", "2", ""));
    assert_eq!(said(&t.check()), []);
}

#[test]
fn an_older_bundled_copy_can_be_the_right_one() {
    let mut t = Bench::new(LoaderKind::Fabric);
    let lib = |v: &str, m| Jar::default().fabric("lib", v, "").classes(vec![class("lib/of/b/Api", vec![method(m, vec![])])]);
    let inner = lib("1.0", "old").bytes(t.dir.path());
    let meta = format!(r#"{},"jars":[{{"file":"META-INF/jars/lib.jar"}}]"#, r#""entrypoints":{"main":["a.Main"]},"depends":{"lib":"1.x"}"#);
    t.put("a.jar", a(&meta, vec![call("old")], vec![]).file("META-INF/jars/lib.jar", inner));
    assert_eq!(said(&t.check()), []);
    // The copy for another loader does not count, even if it is newer.
    let other = Jar::default().neoforge("lib", "9.0", "").bytes(t.dir.path());
    let both = r#""jars":[{"file":"j/lib-neoforge.jar"}]"#;
    t.put("d.jar", Jar::default().fabric("d", "1", both).file("j/lib-neoforge.jar", other));
    assert_eq!(said(&t.check()), []);
    let newer = lib("2.0", "new").bytes(t.dir.path());
    t.put("c.jar", Jar::default().fabric("c", "1", r#""jars":[{"file":"j/lib.jar"}]"#).file("j/lib.jar", newer));
    assert_eq!(said(&t.check()), [], "the loader falls back to the copy that suits everybody");
}

#[test]
fn metadata_java_and_known_cases() {
    let mut t = Bench::new(LoaderKind::Fabric);
    t.put("a.jar", a(START, vec![], vec![]));
    let r = t.check();
    assert_eq!(said(&r), [(FindingKind::Declared, Certainty::WillCrash)]);
    assert_eq!((r.findings[0].fixes[0].kind, &r.findings[0].fixes[0].params["modId"]), (CompatFixKind::Install, &json!("b")));

    let new = C { major: 69, ..class("a/Main", vec![method("onInitialize", vec![])]) };
    t.put("a.jar", Jar::default().fabric("a", "1", r#""entrypoints":{"main":["a.Main"]}"#).classes(vec![new]));
    let r = t.check();
    assert_eq!(said(&r), [(FindingKind::Java, Certainty::WillCrash)]);
    assert!(r.findings[0].message.en.ends_with("a needs Java 25, and this instance uses Java 21."));

    t.put("a.jar", Jar::default().fabric("sodium", "0.6.0", ""));
    t.put("v.jar", Jar::default().fabric("vulkanmod", "0.5.5", ""));
    let r = t.check();
    assert_eq!(said(&r), [(FindingKind::Known, Certainty::WillCrash)]);
    assert!(r.findings[0].source.is_some());
    // The same when one of them says it itself. No other version would help.
    t.put("a.jar", Jar::default().fabric("sodium", "0.6.0", r#""breaks":{"vulkanmod":"*"}"#));
    let r = t.check();
    assert_eq!(said(&r), [(FindingKind::Declared, Certainty::WillCrash)]);
    assert!(r.findings[0].fixes.iter().all(|x| x.kind == CompatFixKind::Disable));

    t.list.clear();
    t.put("s.jar", Jar::default().fabric("s", "1", r#""environment":"server""#));
    assert_eq!(said(&t.check()), [(FindingKind::ServerOnly, Certainty::Information)]);
}

#[test]
fn experience_and_muting() {
    let mut t = Bench::new(LoaderKind::Fabric);
    t.put("b.jar", b(vec![class("lib/of/b/Api", vec![])])).put("a.jar", a(START, vec![call("new")], vec![]));
    let files = t.list.iter().map(|c| c.entry.sha1.clone()).collect::<Vec<_>>();
    let r = t.check();
    assert_eq!((said(&r), r.started_before), (vec![(FindingKind::Link, Certainty::WillCrash)], 0));

    t.around.muted = vec![r.findings[0].id.clone()];
    let r = t.check();
    assert_eq!((r.findings.len(), r.muted.len(), r.verdict), (0, 1, Verdict::Ready));
    t.around.muted.clear();

    // The game knows better.
    t.around.experience.good = vec![Good { files: files.iter().cloned().collect(), times: 3, last: 10 }];
    let r = t.check();
    assert_eq!((said(&r), r.started_before, r.verdict), (vec![(FindingKind::Link, Certainty::MayMisbehave)], 3, Verdict::Careful));

    t.put("a.jar", a(START, vec![], vec![]));
    assert_eq!(said(&t.check()), []);
    let blame = |at| Trouble { files: vec![t.list[0].entry.sha1.clone(), t.list[1].entry.sha1.clone()], at, tested: true };
    t.around.experience.bad = vec![blame(20)];
    let r = t.check();
    assert_eq!(said(&r), [(FindingKind::Experience, Certainty::Probably)]);
}
