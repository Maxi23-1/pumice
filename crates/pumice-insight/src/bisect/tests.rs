use super::*;
use crate::mods::tests::jar;
use pumice_base::content::{ContentEntry, ContentKind};

const NAMES: [&str; 12] = ["a", "b", "c", "d", "e", "f", "g", "h", "lib", "x", "y", "z"];

/// Twelve mods; `a`, `b` and `c` need `lib`, and one more jar was off from the start.
fn setup(root: &Path) -> Ctx {
    let ctx = App::for_tests(root);
    ctx.instances.create(Instance::new("pack".into(), "Pack".into(), "1.21.1".into(), None)).unwrap();
    let mods = ctx.paths.game_dir("pack").join("mods");
    for n in NAMES {
        let deps = if ["a", "b", "c"].contains(&n) { r#"{"lib":"*","minecraft":"*"}"# } else { "{}" };
        jar(&mods.join(format!("{n}.jar")), &[("fabric.mod.json", &format!(r#"{{"id":"{n}","depends":{deps}}}"#))]);
    }
    jar(&mods.join("off.jar.disabled"), &[("fabric.mod.json", r#"{"id":"off"}"#)]);
    std::fs::write(mods.join("notes.txt"), "mine").unwrap();
    let mut lock = ContentLock::default();
    lock.upsert(ContentEntry {
        path: "mods/a.jar".into(),
        kind: ContentKind::Mod,
        enabled: true,
        name: "a".into(),
        version: String::new(),
        size: 0,
        sha1: String::new(),
        sha512: None,
        origin: None,
        mod_ids: vec![],
        authors: vec![],
        icon: None,
        side: Default::default(),
        pinned: false,
        dependency: false,
        from_pack: false,
        added_at: 0,
    });
    lock.save(&ctx, "pack").unwrap();
    ctx
}

fn files(ctx: &App) -> Vec<String> {
    let mut v: Vec<_> = std::fs::read_dir(ctx.paths.game_dir("pack").join("mods"))
        .unwrap()
        .flatten()
        .map(|f| f.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn params(symptom: Symptom, keep: &[&str]) -> BisectStartParams {
    BisectStartParams { instance: "pack".into(), symptom, keep: keep.iter().map(|s| s.to_string()).collect(), survive_secs: None }
}

fn is_on(ctx: &App, m: &str) -> bool {
    files(ctx).contains(&format!("{m}.jar"))
}

/// Answer like a player who looks at the real files.
fn play(ctx: &App, bad: impl Fn(&App) -> bool) -> BisectResult {
    for _ in 0..60 {
        if is_on(ctx, "a") {
            assert!(is_on(ctx, "lib"), "a library was off");
        }
        assert_eq!(ContentLock::load(ctx, "pack").unwrap().entries[0].enabled, is_on(ctx, "a"));
        let s = answer(ctx, "pack", bad(ctx), false).unwrap();
        if let Some(r) = s.result {
            assert_eq!(s.phase, BisectPhase::Done);
            return r;
        }
    }
    panic!("does not end");
}

#[test]
fn finds_one_a_pair_and_nothing() {
    let d = tempfile::tempdir().unwrap();
    let ctx = setup(d.path());
    let before = files(&ctx);
    let s = start(&ctx, "pack", &params(Symptom::Visual, &["mods/z.jar"])).unwrap();
    assert_eq!((s.phase, s.suspects_left, s.automatic), (BisectPhase::Testing, 11, false));
    assert!(s.enabled.iter().any(|m| m.name == "z"), "kept mods stay on");
    assert!(start(&ctx, "pack", &params(Symptom::Visual, &[])).is_err(), "one at a time");
    let r = play(&ctx, |c| is_on(c, "b"));
    assert_eq!((r.culprits.len(), r.culprits[0].mods[0].name.as_str()), (1, "b"));
    assert_eq!(
        r.fixes[0].action,
        FixAction::Call { method: "content.toggle".into(), params: json!({"instance": "pack", "paths": ["mods/b.jar"], "enabled": false}) }
    );
    assert_eq!(files(&ctx), before);
    assert_eq!(state(&ctx, "pack").unwrap().phase, BisectPhase::Done);

    // A finished search does not block the next one.
    start(&ctx, "pack", &params(Symptom::Visual, &[])).unwrap();
    let r = play(&ctx, |c| is_on(c, "c") && is_on(c, "y"));
    let mut names: Vec<_> = r.culprits[0].mods.iter().map(|m| m.name.as_str()).collect();
    names.sort();
    assert_eq!((names, r.culprits[0].needs[0].name.as_str()), (vec!["c", "y"], "lib"));
    start(&ctx, "pack", &params(Symptom::Performance, &[])).unwrap();
    assert!(!play(&ctx, |_| true).mods_to_blame);
    assert_eq!(files(&ctx), before);
}

#[test]
fn stop_restores_whatever_happened() {
    let d = tempfile::tempdir().unwrap();
    let ctx = setup(d.path());
    let before = files(&ctx);
    start(&ctx, "pack", &params(Symptom::Crash, &[])).unwrap();
    answer(&ctx, "pack", false, false).unwrap();
    assert_ne!(files(&ctx), before);
    // The launcher restarts and the player touches the folder in the meantime.
    drop(ctx);
    let ctx = App::for_tests(d.path());
    let mods = ctx.paths.game_dir("pack").join("mods");
    std::fs::rename(mods.join("off.jar.disabled"), mods.join("off.jar")).unwrap();
    let gone = if is_on(&ctx, "h") { "h.jar" } else { "h.jar.disabled" };
    std::fs::remove_file(mods.join(gone)).unwrap();
    let s = next(&ctx, "pack").unwrap();
    assert_eq!((s.phase, s.steps_done), (BisectPhase::Testing, 1));
    let r = stop(&ctx, "pack").unwrap();
    assert_eq!((r.restored, r.missing), (true, vec!["mods/h.jar".to_string()]));
    let want: Vec<_> = before.into_iter().filter(|f| f != "h.jar").collect();
    assert_eq!(files(&ctx), want);
    assert!(ContentLock::load(&ctx, "pack").unwrap().entries[0].enabled);
    assert_eq!(state(&ctx, "pack").unwrap().phase, BisectPhase::Idle);
    assert!(!stop(&ctx, "pack").unwrap().restored);
    assert!(answer(&ctx, "pack", true, false).is_err());
}

#[tokio::test]
async fn crashes_answer_by_themselves() {
    let d = tempfile::tempdir().unwrap();
    let ctx = setup(d.path());
    let before = files(&ctx);
    start(&ctx, "pack", &params(Symptom::Crash, &[])).unwrap();
    let inst = ctx.instances.get("pack").unwrap();
    let run = |n: usize| (format!("s{n}"), now_ms() + 1);
    let ended = |s: &str, t: i64, crashed: bool, killed: bool, lived: Option<i64>| Ended {
        session: s.into(),
        instance: "pack".into(),
        crashed,
        killed,
        ready_at: lived.map(|_| t),
        ended_at: t + lived.unwrap_or(0),
    };
    // Too short, stopped by the player, or from before the test: no verdict.
    for (n, (crashed, killed, lived, offset)) in
        [(false, false, Some(5_000), 0), (true, true, None, 0), (true, false, None, -60_000)].into_iter().enumerate()
    {
        let (s, t) = run(100 + n);
        crate::stats::db::begin(&ctx, &s, &inst, t + offset, None, t).unwrap();
        on_session(&ctx, &ended(&s, t, crashed, killed, lived)).await.unwrap();
        assert_eq!(state(&ctx, "pack").unwrap().steps_done, 0);
    }
    for n in 0..30 {
        let (s, t) = run(n);
        crate::stats::db::begin(&ctx, &s, &inst, t, None, t).unwrap();
        let bad = is_on(&ctx, "e");
        on_session(&ctx, &ended(&s, t, bad, false, (!bad).then_some(40_000))).await.unwrap();
        let v = state(&ctx, "pack").unwrap();
        assert_eq!(v.steps_done as usize, n + 1);
        if let Some(r) = v.result {
            assert_eq!(r.culprits[0].mods[0].name, "e");
            assert!(n < 7, "{n}");
            assert_eq!(files(&ctx), before);
            return;
        }
    }
    panic!("does not end");
}
