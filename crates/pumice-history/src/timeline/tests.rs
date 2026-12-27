use super::diff::ChangeOp;
use super::ops::*;
use super::repo::*;
use super::{HistoryCulprit, Retention, TimelineBisectParams, bisect, diff_of, gc, list, session_started, set_outcome};
use crate::files::FileKind;
use crate::testkit::*;
use pumice_base::content::ContentLock;
use pumice_base::events::{GamePhase, GameState};
use pumice_base::instance::InstallState;
use pumice_base::prelude::*;
use pumice_base::settings::MemoryChoice;
use std::time::Duration;

fn why(s: &str) -> Text {
    Text { key: s.into(), en: s.into(), ..Default::default() }
}
fn shot(ctx: &Ctx, s: &str) -> Snapshot {
    take(ctx, "a", Take::auto(why(s))).unwrap().0
}
fn back(ctx: &Ctx, id: &str, only: &[&str]) -> Result<Restored> {
    let only: Vec<String> = only.iter().map(|s| s.to_string()).collect();
    restore(ctx, "a", id, &only, why("back"), &TaskCtx::silent())
}
fn undone(ctx: &Ctx) -> Result<Restored> {
    undo(ctx, "a", &TaskCtx::silent())
}

fn sample() -> (tempfile::TempDir, Ctx) {
    let d = tempfile::tempdir().unwrap();
    let ctx = app(d.path());
    instance(&ctx, "a", "1.21.1");
    jar(&ctx, "a", "mods/sodium-0.6.jar", "sodium", "0.6.0", &[]);
    jar(&ctx, "a", "mods/lithium-1.jar", "lithium", "1.0", &[]);
    put(&ctx, "a", "config/sodium.json", r#"{"quality":{"leaves":"fancy"}}"#);
    put(&ctx, "a", "config/deep/er/x.toml", "a = 1\n");
    put(&ctx, "a", "options.txt", "fov:0.0\nrenderDistance:12\n");
    put(&ctx, "a", "saves/W/level.dat", "world");
    put(&ctx, "a", "logs/latest.log", "noise");
    (d, ctx)
}

/// Change a bit of everything.
fn change(ctx: &Ctx) {
    del(ctx, "a", "mods/sodium-0.6.jar");
    jar(ctx, "a", "mods/sodium-0.7.jar", "sodium", "0.7.0", &[]);
    jar(ctx, "a", "mods/iris.jar", "iris", "1.8", &["sodium"]);
    let mods = ctx.paths.game_dir("a").join("mods");
    std::fs::rename(mods.join("lithium-1.jar"), mods.join("lithium-1.jar.disabled")).unwrap();
    put(ctx, "a", "config/sodium.json", r#"{"quality":{"leaves":"fast"}}"#);
    del(ctx, "a", "config/deep/er/x.toml");
    put(ctx, "a", "options.txt", "fov:0.5\nrenderDistance:12\n");
    ctx.instances.update("a", |i| i.overrides.memory = Some(MemoryChoice::Fixed { min_mb: 512, max_mb: 6000 })).unwrap();
}

#[test]
fn round_trip_and_summary() {
    let (_d, ctx) = sample();
    let before = tree(&ctx, "a");
    let one = shot(&ctx, "first");
    assert_eq!(one.files, 5);
    assert!(!take(&ctx, "a", Take::auto(why("again"))).unwrap().1, "nothing changed, nothing recorded");
    change(&ctx);
    let changed = tree(&ctx, "a");
    let two = shot(&ctx, "second");
    let c = &two.changes;
    assert_eq!((c.mods_updated, c.mods_added, c.mods_removed, c.mods_toggled), (1, 1, 0, 1));
    assert_eq!((c.configs, c.options, c.setup), (2, 1, 1));
    let words: Vec<&str> = c.headline.iter().map(|t| t.en.as_str()).collect();
    assert_eq!(words, ["1 launch settings changed", "Mod sodium 0.6.0 → 0.7.0", "+ Mod iris", "Mod lithium off", "2 more"]);

    let r = back(&ctx, &one.id, &[]).unwrap();
    assert_eq!(tree(&ctx, "a"), before);
    assert_eq!(ctx.instances.get("a").unwrap().overrides.memory, None);
    assert_eq!(r.before, two.id, "the present was already recorded");
    back(&ctx, &r.before, &[]).unwrap();
    assert_eq!(tree(&ctx, "a"), changed, "every restore can be taken back");
    assert!(!ctx.paths.instance("a").join("timeline/journal.json").exists());
}

#[test]
fn diffs_name_mods_and_settings() {
    let (_d, ctx) = sample();
    let one = shot(&ctx, "first");
    change(&ctx);
    let d = diff_of(&ctx, "a", &one.id, "current", 100).unwrap();
    let ops: Vec<(&str, ChangeOp)> = d.items.iter().map(|i| (i.name.as_str(), i.op)).collect();
    assert_eq!(ops, [("Mod iris", ChangeOp::Added), ("Mod lithium", ChangeOp::Disabled), ("Mod sodium", ChangeOp::Updated)]);
    let f = |p: &str| d.files.iter().find(|f| f.path == p).unwrap().text.clone().unwrap().keys;
    assert_eq!(f("config/sodium.json")[0].key, "quality.leaves");
    assert_eq!((f("options.txt")[0].key.as_str(), f("options.txt")[0].after.as_deref()), ("fov", Some("0.5")));
    assert!(d.setup.iter().any(|k| k.key == "overrides.memory.max_mb"));
}

#[test]
fn partial_restore() {
    let (_d, ctx) = sample();
    let one = shot(&ctx, "first");
    change(&ctx);
    back(&ctx, &one.id, &["mods"]).unwrap();
    assert!(get(&ctx, "a", "mods/sodium-0.6.jar").is_some() && get(&ctx, "a", "mods/iris.jar").is_none());
    assert!(get(&ctx, "a", "options.txt").unwrap().contains("fov:0.5"), "only mods were asked for");
    assert!(ctx.instances.get("a").unwrap().overrides.memory.is_some());
    back(&ctx, &one.id, &["config/deep/**"]).unwrap();
    assert!(get(&ctx, "a", "config/deep/er/x.toml").is_some());
    assert!(get(&ctx, "a", "config/sodium.json").unwrap().contains("fast"));
    back(&ctx, &one.id, &["setup"]).unwrap();
    assert!(ctx.instances.get("a").unwrap().overrides.memory.is_none());
}

#[tokio::test]
async fn the_lock_file_follows() {
    let (_d, ctx) = sample();
    pumice_content::scan::scan(&ctx, "a").await.unwrap();
    let mut lock = ContentLock::load(&ctx, "a").unwrap();
    lock.entries[0].pinned = true;
    let pinned = lock.entries[0].path.clone();
    lock.save(&ctx, "a").unwrap();
    let one = shot(&ctx, "first");
    change(&ctx);
    pumice_content::scan::scan(&ctx, "a").await.unwrap();
    back(&ctx, &one.id, &[]).unwrap();
    let after = ContentLock::load(&ctx, "a").unwrap();
    assert!(after.get(&pinned).unwrap().pinned && after.get(&pinned).unwrap().enabled);
    assert!(after.get("mods/iris.jar").is_none());
    assert_eq!(pumice_content::scan::scan(&ctx, "a").await.unwrap(), after, "it says exactly what is on disk");
}

#[test]
fn undo_goes_further_back_each_time() {
    let (_d, ctx) = sample();
    assert_eq!(undone(&ctx).unwrap_err().code, ErrorCode::NotFound);
    put(&ctx, "a", "config/n.txt", "n=1\n");
    shot(&ctx, "one");
    put(&ctx, "a", "config/n.txt", "n=2\n");
    shot(&ctx, "two");
    put(&ctx, "a", "config/n.txt", "n=3\n");
    let n = || get(&ctx, "a", "config/n.txt").unwrap();
    let r = undone(&ctx).unwrap();
    assert_eq!(n(), "n=2\n");
    undone(&ctx).unwrap();
    assert_eq!(n(), "n=1\n");
    assert!(undone(&ctx).is_err());
    back(&ctx, &r.before, &[]).unwrap();
    assert_eq!(n(), "n=3\n", "what was never recorded by hand is not lost either");
}

#[test]
fn a_crash_in_the_middle_is_finished_later() {
    let (_d, ctx) = sample();
    let before = tree(&ctx, "a");
    let one = shot(&ctx, "first");
    change(&ctx);
    for fuse in 1..=4 {
        ctx.ext::<Faults>().0.store(fuse, std::sync::atomic::Ordering::SeqCst);
        assert!(back(&ctx, &one.id, &[]).is_err());
        ctx.ext::<Faults>().0.store(0, std::sync::atomic::Ordering::SeqCst);
        let repo = Repo::new(&ctx, "a");
        assert!(repo.dir.join("journal.json").exists());
        assert!(recover(&repo).unwrap());
        assert_eq!(tree(&ctx, "a"), before);
        assert!(!recover(&repo).unwrap());
        let head = repo.get(repo.state().unwrap().head().unwrap()).unwrap();
        assert_eq!(head.restored_from.as_deref(), Some(one.id.as_str()));
        back(&ctx, head.parent.as_deref().unwrap(), &[]).unwrap();
    }
}

#[test]
fn a_failure_puts_everything_back() {
    let (_d, ctx) = sample();
    put(&ctx, "a", "config/a.txt", "old");
    let one = shot(&ctx, "first");
    put(&ctx, "a", "config/a.txt", "new");
    del(&ctx, "a", "config/sodium.json");
    // A folder where a file has to go cannot be replaced.
    std::fs::create_dir_all(ctx.paths.game_dir("a").join("config/sodium.json/x")).unwrap();
    std::fs::write(ctx.paths.game_dir("a").join("config/sodium.json/x/y"), "").unwrap();
    let now = tree(&ctx, "a");
    assert!(back(&ctx, &one.id, &["config/a.txt", "config/sodium.json"]).is_err());
    // The unexpected folder's own file belongs to the present and is still there too.
    assert_eq!(tree(&ctx, "a"), now);
    assert!(!ctx.paths.instance("a").join("timeline/journal.json").exists());
}

#[test]
fn lost_objects_are_noticed_before_anything_changes() {
    let (_d, ctx) = sample();
    let one = shot(&ctx, "first");
    let repo = Repo::new(&ctx, "a");
    let sha = repo.files(&one).unwrap()["config/sodium.json"].sha1.clone();
    change(&ctx);
    let now = tree(&ctx, "a");
    std::fs::write(ctx.store.path(&sha), "damaged").unwrap();
    let e = back(&ctx, &one.id, &[]).unwrap_err();
    assert_eq!((e.code, e.details.unwrap()["missing"][0].as_str()), (ErrorCode::Corrupt, Some("config/sodium.json")));
    assert_eq!(tree(&ctx, "a"), now);
    back(&ctx, &one.id, &["mods"]).unwrap();
}

#[test]
fn branches() {
    let (_d, ctx) = sample();
    let main = tree(&ctx, "a");
    let t = TaskCtx::silent();
    branch(&ctx, "a", "risky", None, true, &t).unwrap();
    change(&ctx);
    let risky = tree(&ctx, "a");
    assert!(branch(&ctx, "a", "risky", None, true, &t).is_err());
    let st = switch_branch(&ctx, "a", MAIN, &t).unwrap();
    assert_eq!((tree(&ctx, "a"), st.branch.as_str()), (main.clone(), MAIN));
    put(&ctx, "a", "config/only-main.txt", "x");
    switch_branch(&ctx, "a", "risky", &t).unwrap();
    assert_eq!(tree(&ctx, "a"), risky, "work left on a branch is waiting there");
    let l = list(&ctx, "a").unwrap();
    assert_eq!((l.branches.len(), l.entries.len(), l.pending.is_none()), (2, 3, true));
    let forks: Vec<_> = l.entries.iter().filter(|e| e.parent.as_deref() == Some(&l.entries[2].id)).collect();
    assert_eq!(forks.len(), 2, "both branches grow from the same point");
    assert!(delete_branch(&ctx, "a", "risky").is_err());
    switch_branch(&ctx, "a", MAIN, &t).unwrap();
    delete_branch(&ctx, "a", "risky").unwrap();
    assert_eq!(list(&ctx, "a").unwrap().entries.len(), 2);
}

#[test]
fn forking_a_past_point() {
    let (_d, ctx) = sample();
    ctx.instances.update("a", |i| i.state = InstallState::Ready).unwrap();
    let mut want = tree(&ctx, "a");
    let one = shot(&ctx, "first");
    change(&ctx);
    let now = tree(&ctx, "a");
    let m = moment(&Repo::new(&ctx, "a"), &one.id).unwrap();
    let new = fork(&ctx, "a", &m, "Copy", json!({}), &TaskCtx::silent()).unwrap();
    want.retain(|p, _| !p.starts_with("saves/") && !p.starts_with("logs/"));
    assert_eq!(tree(&ctx, &new.id), want);
    assert_eq!((new.state, new.overrides.memory.is_none()), (InstallState::Ready, true));
    put(&ctx, &new.id, "config/sodium.json", "edited in the copy");
    std::fs::write(ctx.paths.game_dir(&new.id).join("options.txt"), "edited in place").unwrap();
    assert_eq!(tree(&ctx, "a"), now, "the two share no editable file");
    back(&ctx, &one.id, &[]).unwrap();
    assert!(get(&ctx, "a", "options.txt").unwrap().contains("fov:0.0"));
}

#[test]
fn worlds_only_on_request() {
    let (_d, ctx) = sample();
    let one = take(&ctx, "a", Take { worlds: vec!["W".into()], ..Take::auto(why("w")) }).unwrap().0;
    assert_eq!(one.worlds(), ["W"]);
    put(&ctx, "a", "saves/W/level.dat", "played on");
    put(&ctx, "a", "config/sodium.json", "{}");
    let two = shot(&ctx, "next");
    assert_eq!((two.changes.other_files, two.changes.configs), (0, 1), "a world that was not recorded did not change");
    back(&ctx, &one.id, &[]).unwrap();
    assert_eq!(get(&ctx, "a", "saves/W/level.dat").unwrap(), "played on");
    let r = back(&ctx, &one.id, &["world"]).unwrap();
    assert_eq!(get(&ctx, "a", "saves/W/level.dat").unwrap(), "world");
    back(&ctx, &r.before, &["saves/W"]).unwrap();
    assert_eq!(get(&ctx, "a", "saves/W/level.dat").unwrap(), "played on");
}

#[test]
fn close_changes_are_one_step() {
    let (_d, ctx) = sample();
    let mut n = 0;
    let mut touch = |reason: &str, now: i64| {
        n += 1;
        put(&ctx, "a", "config/n.txt", &n.to_string());
        before_change(&ctx, "a", why(reason), now).unwrap().is_some()
    };
    assert!(touch("install", 0));
    assert!(!touch("install", 15_000) && !touch("install", 30_000), "each one extends the window");
    assert!(touch("remove", 31_000), "another kind of change");
    assert!(touch("remove", 60_000), "too long ago");
    for i in 1..12 {
        assert!(!touch("remove", 60_000 + i * 10_000));
    }
    assert!(touch("remove", 181_000), "an endless series still gets points");
    ctx.settings.update(|s| s.game.auto_snapshots = false).unwrap();
    assert!(!touch("other", 500_000));
}

#[test]
fn deleting_joins_the_neighbours() {
    let (_d, ctx) = sample();
    let ids: Vec<String> = (0..4)
        .map(|i| {
            put(&ctx, "a", &format!("config/{i}.txt"), "x");
            shot(&ctx, "s").id
        })
        .collect();
    delete(&ctx, "a", &[ids[1].clone(), ids[2].clone(), ids[3].clone()]).unwrap();
    let repo = Repo::new(&ctx, "a");
    assert_eq!(repo.state().unwrap().head(), Some(ids[0].as_str()));
    let last = shot(&ctx, "after");
    assert_eq!((last.parent.as_deref(), last.changes.configs), (Some(ids[0].as_str()), 3));
    delete(&ctx, "a", &[ids[0].clone()]).unwrap();
    assert_eq!(repo.get(&last.id).unwrap().parent, None);
    assert!(repo.get("../../x").is_err());
}

fn point(id: &str, at: i64) -> Snapshot {
    let i = Instance::new("a".into(), "A".into(), "1.21".into(), None);
    Snapshot {
        id: id.into(),
        parent: None,
        branch: MAIN.into(),
        at,
        reason: why("x"),
        author: Author::Automatic,
        label: None,
        pinned: false,
        restored_from: None,
        setup: Setup::of(&i),
        content: None,
        trees: Default::default(),
        files: 0,
        bytes: 0,
        changes: Default::default(),
        outcomes: vec![],
    }
}

#[test]
fn retention() {
    let day = 86_400_000i64;
    let now = 400 * day + day / 2;
    // Six a day for a year.
    let mut all: Vec<Snapshot> = (0..365 * 6).map(|n| point(&format!("s{n}"), now - 365 * day + n * day / 6)).collect();
    all[3].pinned = true;
    all[4].label = Some("keep".into());
    all[9].outcomes.push(Outcome {
        session: "x".into(),
        at: 0,
        result: OutcomeResult::Worked,
        startup_ms: None,
        play_secs: 0,
        fps_avg: None,
    });
    let p = Retention { keep_last: 10, daily: 14, weekly: 10 };
    let gone = gc::expired(&all, &["s5".to_string()].into(), &p, now);
    let kept = all.len() - gone.len();
    for id in ["s3", "s4", "s5", "s9"] {
        assert!(!gone.contains(&id.to_string()), "{id}");
    }
    assert!((32..=38).contains(&kept), "4 special, 10 last, about 13 days and 10 weeks: {kept}");
    assert!(!gone.contains(&all.last().unwrap().id));
}

#[test]
fn collecting_keeps_everything_in_use() {
    let (_d, ctx) = sample();
    // Names that are special at the top of the data folder must not be special here.
    instance(&ctx, "java", "1.21.1");
    put(&ctx, "java", "config/j.txt", "only in java's history");
    let j = take(&ctx, "java", Take::auto(why("j"))).unwrap().0;
    put(&ctx, "java", "config/j.txt", "changed");

    let one = shot(&ctx, "first");
    change(&ctx);
    shot(&ctx, "second");
    let hold = |name: &str, bytes: &str| {
        let sha = ctx.store.put_bytes(bytes.as_bytes()).unwrap();
        let f = ctx.paths.root().join(name);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, format!(r#"{{"files":[{{"hash":"{sha}"}}]}}"#)).unwrap();
        sha
    };
    let blueprint = hold("blueprints/pack/blueprint.json", "a blueprint");
    let lock = hold("instances/java/content.json", "a mod that is only in the lock file");
    let extra = ctx.store.put_bytes(b"named by a protector").unwrap();
    let x = extra.clone();
    gc::protect(&ctx, move |_| Ok([x.clone()].into()));
    let orphan = ctx.store.put_bytes(b"nobody").unwrap();

    assert_eq!(gc::collect(&ctx, gc::GRACE).unwrap().objects, 0, "young objects are safe");
    let c = gc::collect(&ctx, Duration::ZERO).unwrap();
    assert_eq!((c.objects, c.bytes), (1, 6));
    assert!(!ctx.store.has(&orphan) && ctx.store.has(&blueprint) && ctx.store.has(&lock) && ctx.store.has(&extra));
    back(&ctx, &one.id, &[]).unwrap();
    restore(&ctx, "java", &j.id, &[], why("j"), &TaskCtx::silent()).unwrap();
    assert_eq!(get(&ctx, "java", "config/j.txt").unwrap(), "only in java's history");
}

#[test]
fn pruning_frees_and_the_index_notices() {
    let (_d, ctx) = sample();
    let old = shot(&ctx, "old");
    let big = "x".repeat(10_000);
    put(&ctx, "a", "config/big.txt", &big);
    let with_big = shot(&ctx, "big");
    put(&ctx, "a", "config/big.txt", "small");
    shot(&ctx, "small");
    let none = Retention { keep_last: 1, daily: 0, weekly: 0 };
    let u = gc::usage(&ctx, "a", &none).unwrap();
    assert_eq!((u.snapshots, u.prunable, u.extra_bytes), (3, 2, 10_000));
    let t = TaskCtx::silent();
    let ids = ["a".to_string()];
    assert_eq!(gc::prune(&ctx, &ids, &none, true, Duration::ZERO, &t).unwrap().snapshots["a"], 2);
    assert_eq!(list(&ctx, "a").unwrap().entries.len(), 3, "a dry run deletes nothing");
    let p = gc::prune(&ctx, &ids, &none, false, Duration::ZERO, &t).unwrap();
    assert!(p.freed.bytes >= 10_000);
    let repo = Repo::new(&ctx, "a");
    assert!(repo.get(&old.id).is_err() && repo.get(&with_big.id).is_err());
    // The same bytes again: they must be stored again, although the file was hashed before.
    put(&ctx, "a", "config/big.txt", &big);
    let again = shot(&ctx, "again");
    put(&ctx, "a", "config/big.txt", "small");
    back(&ctx, &again.id, &[]).unwrap();
    assert_eq!(get(&ctx, "a", "config/big.txt").unwrap(), big);
}

/// Plays the part of the game: is the culprit active in the test copy?
fn search(ctx: &Ctx, p: TimelineBisectParams, broken: impl Fn(&str) -> bool) -> (HistoryCulprit, u32) {
    let mut s = bisect::start(ctx, "a", &p).unwrap();
    for _ in 0..40 {
        if let Some(r) = s.result {
            assert!(crate::scratch::list(ctx, "bisect").is_empty(), "the copy is gone");
            return (r, s.steps_done);
        }
        let bad = broken(s.scratch.as_deref().unwrap());
        s = bisect::answer(ctx, "a", bad).unwrap();
    }
    panic!("no end");
}

fn params() -> TimelineBisectParams {
    TimelineBisectParams { instance: "a".into(), good: None, bad: None, survive_secs: None, world: None }
}

#[test]
fn bisect_finds_a_setting_in_a_long_history() {
    let (_d, ctx) = sample();
    let conf = |bad: bool| (0..40).map(|i| format!("key{i} = {}\n", if bad && i == 23 { 666 } else { i })).collect::<String>();
    put(&ctx, "a", "config/engine.toml", &conf(false));
    let first = shot(&ctx, "good");
    let mut guilty = String::new();
    for i in 0..20 {
        put(&ctx, "a", &format!("config/noise{i}.txt"), &i.to_string());
        jar(&ctx, "a", &format!("mods/m{i}.jar"), &format!("m{i}"), "1", &[]);
        if i == 13 {
            // Other changes to the same file at the same moment.
            put(&ctx, "a", "config/engine.toml", &conf(true).replace("key2 = 2\n", "key2 = 22\n").replace("key30 = 30\n", ""));
        }
        let s = shot(&ctx, "step");
        if i == 13 {
            guilty = s.id;
        }
    }
    let before = tree(&ctx, "a");
    let broken = |id: &str| get(&ctx, id, "config/engine.toml").unwrap().contains("= 666");
    let (r, steps) = search(&ctx, TimelineBisectParams { good: Some(first.id), ..params() }, broken);
    assert_eq!(r.bad, guilty);
    assert_eq!(r.changes.len(), 1);
    assert_eq!(r.changes[0].paths, ["config/engine.toml"]);
    let keys: Vec<_> = r.changes[0].keys.iter().map(|k| (k.key.as_str(), k.after.as_deref())).collect();
    assert_eq!(keys, [("key23", Some("666"))]);
    assert_eq!(r.explanation.en, "This change broke the instance: config/engine.toml: key23 23 → 666");
    assert_eq!(r.fixes[0].params["only"], json!(["config/engine.toml"]));
    assert!(steps <= 13, "{steps} tests for 20 steps, 3 changes and 3 places");
    assert_eq!(tree(&ctx, "a"), before, "the instance itself was never touched");
}

#[test]
fn bisect_across_mods_and_launch_settings() {
    let (_d, ctx) = sample();
    let mut s = shot(&ctx, "good");
    s.outcomes.push(Outcome { session: "1".into(), at: 1, result: OutcomeResult::Worked, startup_ms: None, play_secs: 9, fps_avg: None });
    Repo::new(&ctx, "a").save(&s).unwrap();
    // A mod and the library it needs arrive together with an update and a memory change.
    jar(&ctx, "a", "mods/lib.jar", "lib", "1", &[]);
    jar(&ctx, "a", "mods/boom.jar", "boom", "1", &["lib"]);
    change(&ctx);
    let broken = |id: &str| {
        let has = |f: &str| get_raw(&ctx, id, f);
        assert!(!has("mods/boom.jar") || has("mods/lib.jar"), "a mod is never tested without what it needs");
        assert!(!(has("mods/sodium-0.6.jar") && has("mods/sodium-0.7.jar")), "never two versions at once");
        has("mods/boom.jar")
    };
    let (r, _) = search(&ctx, params(), broken);
    assert_eq!(r.good, s.id, "the last snapshot that worked was found by itself");
    assert!(r.changes.iter().any(|c| c.paths == ["mods/boom.jar"]), "{:?}", r.changes);

    let memory = |id: &str| ctx.instances.get(id).unwrap().overrides.memory.is_some();
    let (r, _) = search(&ctx, params(), memory);
    assert_eq!((r.changes.len(), r.changes[0].paths.len()), (1, 0));
    assert_eq!(r.fixes[0].params["only"], json!(["setup"]));
}

fn get_raw(ctx: &Ctx, id: &str, p: &str) -> bool {
    ctx.paths.game_dir(id).join(p).is_file()
}

#[test]
fn bisect_reads_finished_games() {
    let g = |phase, ready: Option<i64>, killed| GameState {
        session: "s".into(),
        instance: "a".into(),
        phase,
        pid: None,
        started_at: 0,
        spawned_at: Some(0),
        ready_at: ready,
        ended_at: Some(60_000),
        exit_code: None,
        account: None,
        target: None,
        crash_report: None,
        killed,
    };
    assert_eq!(bisect::verdict(&g(GamePhase::Crashed, Some(10_000), false), 30), Some(true));
    assert_eq!(bisect::verdict(&g(GamePhase::Exited, Some(10_000), false), 30), Some(false));
    assert_eq!(bisect::verdict(&g(GamePhase::Exited, Some(50_000), false), 30), None);
    assert_eq!(bisect::verdict(&g(GamePhase::Exited, None, true), 30), None);
}

#[test]
fn outcomes_become_badges() {
    let (_d, ctx) = sample();
    let s = shot(&ctx, "x");
    assert_eq!(session_started(&ctx, "a", "run", 5).unwrap(), Some(s.id.clone()));
    set_outcome(&ctx, "a", &s.id, "run", |o| {
        o.result = OutcomeResult::Worked;
        o.startup_ms = Some(9000);
    })
    .unwrap();
    let l = list(&ctx, "a").unwrap();
    assert_eq!((l.entries[0].verdict, l.entries[0].outcomes[0].startup_ms), (Some(OutcomeResult::Worked), Some(9000)));
    put(&ctx, "a", "options.txt", "fov:1.0\n");
    assert_eq!(session_started(&ctx, "a", "run2", 6).unwrap(), None, "the present is not that snapshot any more");
    assert_eq!(FileKind::of("options.txt"), FileKind::Options);
}

/// Not a check of a limit, which would fail on a busy machine: it prints what the report needs.
#[test]
#[ignore = "measures"]
fn measure_two_hundred_mods() {
    let (_d, ctx) = sample();
    for i in 0..200 {
        put(&ctx, "a", &format!("mods/mod{i}.jar"), &format!("{i}").repeat(1_000_000 / format!("{i}").len()));
    }
    for i in 0..600 {
        put(&ctx, "a", &format!("config/c{i}.toml"), &format!("a = {i}\n"));
    }
    std::thread::sleep(Duration::from_millis(200));
    let time = |what: &str, f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        f();
        eprintln!("{what}: {:?}", t.elapsed());
    };
    let mut first = None;
    time("first snapshot, 200 mods of 1 MB and 600 configs", &mut || first = Some(shot(&ctx, "one")));
    time("nothing changed", &mut || drop(shot(&ctx, "two")));
    put(&ctx, "a", "config/c1.toml", "a = 9\n");
    time("one config changed", &mut || drop(shot(&ctx, "three")));
    time("list", &mut || drop(list(&ctx, "a").unwrap()));
    let m = moment(&Repo::new(&ctx, "a"), &first.as_ref().unwrap().id).unwrap();
    time("fork", &mut || drop(fork(&ctx, "a", &m, "F", json!({}), &TaskCtx::silent()).unwrap()));
    for i in 0..200 {
        del(&ctx, "a", &format!("mods/mod{i}.jar"));
    }
    time("restore 200 mods", &mut || drop(back(&ctx, &first.as_ref().unwrap().id, &[]).unwrap()));
}

/// A folder that is reached through a link.
fn link_dir(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    // A junction, because symbolic links need special rights on Windows.
    #[cfg(windows)]
    assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link).arg(target).output().unwrap().status.success());
}

#[test]
fn an_instance_behind_a_link_keeps_its_history() {
    let (d, ctx) = sample();
    let one = shot(&ctx, "first");
    let before = tree(&ctx, "a");
    let (home, away) = (ctx.paths.instance("a"), d.path().join("other drive"));
    std::fs::rename(&home, &away).unwrap();
    link_dir(&away, &home);
    change(&ctx);
    assert_eq!(gc::collect(&ctx, Duration::ZERO).unwrap().objects, 0);
    back(&ctx, &one.id, &[]).unwrap();
    assert_eq!(tree(&ctx, "a"), before);

    // Nobody can look behind a link that leads nowhere, so nothing is deleted.
    let orphan = ctx.store.put_bytes(b"nobody").unwrap();
    std::fs::rename(&away, d.path().join("unplugged")).unwrap();
    assert!(gc::collect(&ctx, Duration::ZERO).is_err());
    assert!(ctx.store.has(&orphan));
}

#[test]
fn an_older_instances_folder_still_counts() {
    use pumice_base::paths::Paths;
    let d = tempfile::tempdir().unwrap();
    let start = |folder: &str| {
        let dir = d.path().join(folder);
        std::fs::create_dir_all(d.path().join("root")).unwrap();
        let s = json!({ "dirs": { "instances": dir } });
        std::fs::write(d.path().join("root/settings.json"), s.to_string()).unwrap();
        App::new(Paths::at(d.path().join("root"))).unwrap()
    };
    let ctx = start("one");
    assert_eq!(ctx.paths.instances(), d.path().join("one"));
    instance(&ctx, "a", "1.21.1");
    put(&ctx, "a", "config/a.txt", "precious");
    let snap = shot(&ctx, "first");
    put(&ctx, "a", "config/a.txt", "changed");

    // The settings point somewhere else now.
    let next = start("two");
    instance(&next, "b", "1.21.1");
    let none = Retention { keep_last: 1, daily: 0, weekly: 0 };
    let clean = |c: &Ctx| gc::prune(c, &["b".to_string()], &none, false, Duration::ZERO, &TaskCtx::silent());
    let orphan = next.store.put_bytes(b"nobody").unwrap();
    assert_eq!(clean(&next).unwrap().freed.objects, 1);
    assert!(!next.store.has(&orphan));

    // That drive is gone for the moment.
    std::fs::rename(d.path().join("one"), d.path().join("unplugged")).unwrap();
    let orphan = next.store.put_bytes(b"nobody").unwrap();
    assert_eq!(clean(&next).unwrap_err().key.as_deref(), Some("error.timeline.folderMissing"));
    assert!(next.store.has(&orphan));
    std::fs::rename(d.path().join("unplugged"), d.path().join("one")).unwrap();
    let ctx = start("one");
    back(&ctx, &snap.id, &[]).unwrap();
    assert_eq!(get(&ctx, "a", "config/a.txt").unwrap(), "precious");

    // Moved by hand into the new folder: nothing is missing.
    std::fs::rename(d.path().join("one/a"), d.path().join("two/a")).unwrap();
    std::fs::remove_dir(d.path().join("one")).unwrap();
    let next = start("two");
    assert_eq!(clean(&next).unwrap().freed.objects, 1);

    // Deleted instances are not missed.
    let ctx = start("three");
    instance(&ctx, "c", "1.21.1");
    take(&ctx, "c", Take::auto(why("c"))).unwrap();
    ctx.instances.delete("c", true).unwrap();
    gc::collect(&ctx, Duration::ZERO).unwrap();
    std::fs::remove_dir(d.path().join("three")).unwrap();
    clean(&start("two")).unwrap();
}

#[tokio::test]
async fn cleaning_waits_for_installs() {
    let (_d, ctx) = sample();
    for i in 0..3 {
        put(&ctx, "a", "options.txt", &format!("fov:{i}"));
        shot(&ctx, "s");
    }
    let installing = ctx.store.hold().await;
    let none = Retention { keep_last: 1, daily: 0, weekly: 0 };
    let clean = || gc::prune(&ctx, &["a".to_string()], &none, false, Duration::ZERO, &TaskCtx::silent());
    assert_eq!(clean().unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(list(&ctx, "a").unwrap().entries.len(), 3, "refused before anything was forgotten");
    drop(installing);
    clean().unwrap();
}

#[test]
fn going_back_over_a_change_of_case() {
    let (_d, ctx) = sample();
    put(&ctx, "a", "config/Case.txt", "same");
    let one = shot(&ctx, "first");
    let dir = ctx.paths.game_dir("a").join("config");
    std::fs::rename(dir.join("Case.txt"), dir.join("case.txt")).unwrap();
    shot(&ctx, "renamed");
    back(&ctx, &one.id, &[]).unwrap();
    assert_eq!(get(&ctx, "a", "config/Case.txt").as_deref(), Some("same"));
}
