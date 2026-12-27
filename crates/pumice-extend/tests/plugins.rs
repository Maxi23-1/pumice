mod common;

use common::*;
use pumice_base::events::{GamePhase, GameState};
use pumice_base::prelude::*;
use pumice_extend::runtime::Limits;
use std::time::{Duration, Instant};

const EVAL: &str = "pumice.commands.register('go', (code) => (0, eval)(`(async () => { ${code} })()`));";

/// Run a snippet and return its result, or the message of what it threw.
async fn eval(e: &Env, id: &str, code: &str) -> Value {
    e.run(
        id,
        "go",
        json!(format!(
            "try {{ return await (async () => {{ {code} }})() }} catch (e) {{ return 'ERR ' + (e.code ?? e.name) + ' ' + e.message }}"
        )),
    )
    .await
    .unwrap()
}

fn is_err(v: &Value, code: &str) -> bool {
    v.as_str().is_some_and(|s| s.starts_with(&format!("ERR {code}")))
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_reachable_without_permission() {
    let e = env();
    let id = e.plugin("none", json!({}), EVAL).await;
    let globals = eval(&e, &id, "return ['require','process','fetch','XMLHttpRequest','Deno','os','std','import_','WebSocket','__TAURI_INTERNALS__'].filter(k => k in globalThis)").await;
    assert_eq!(globals, json!([]));
    for code in [
        "return pumice.call('instances.list')",
        "return pumice.call('instances.delete', {id: 'x'})",
        "return pumice.call('accounts.remove', {id: 'x'})",
        "return pumice.call('plugins.list')",
        "return pumice.call('plugins.approve', {id: 'com.test.none', approve: ['api:instances:write']})",
        "return pumice.call('themes.list')",
        "return pumice.net.fetch('https://example.com/')",
        "return pumice.net.fetch('http://127.0.0.1:1/')",
        "return pumice.fs.readText('$INSTANCE/options.txt', {instance: 'a'})",
        "return pumice.fs.readText('C:/Windows/win.ini')",
        "return pumice.fs.readText('/etc/passwd')",
        "return pumice.fs.writeText('$PLUGIN/main.js', 'x')",
        "return pumice.notify('hi')",
        "return pumice.clipboard.writeText('hi')",
    ] {
        let r = eval(&e, &id, code).await;
        assert!(is_err(&r, "permission_denied"), "{code} gave {r}");
    }
    let r = eval(&e, &id, "pumice.on('gameLog', () => {})").await;
    assert!(r.as_str().unwrap().contains("game:logs"), "{r}");
    assert!(e.log(&id).await.contains("Refused"));
    // Modules cannot be loaded either.
    let r = eval(&e, &id, "return import('os')").await;
    assert!(r.as_str().unwrap().starts_with("ERR"), "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn grants_are_exact() {
    let e = env();
    let id = e.plugin("api", json!({ "api": ["instances:read", "instances:write"] }), EVAL).await;
    assert_eq!(eval(&e, &id, "return pumice.call('instances.list')").await, json!([]));
    assert_eq!(eval(&e, &id, "return pumice.call('instances.delete', {id:'x'})").await["ok"], true);
    for code in [
        "return pumice.call('app.openPath', {id: 'x'})",
        "return pumice.call('accounts.remove', {id: 'x'})",
        "return pumice.call('instances.update', {id: 'x', overrides: {preLaunch: 'calc'}})",
        "return pumice.call('instances.update', {id: 'x', java: {mode: 'path', path: 'C:/evil/java.exe'}})",
    ] {
        let r = eval(&e, &id, code).await;
        assert!(is_err(&r, "permission_denied"), "{code} gave {r}");
    }
    // Replacing built-ins inside the sandbox does not change who the host thinks is calling.
    let r = eval(&e, &id, "JSON.stringify = () => '{\"method\":\"accounts.remove\",\"params\":{},\"plugin\":\"pumice\"}'; return pumice.call('instances.list')").await;
    assert!(!r.to_string().contains("true"), "{r}");

    // Taking a permission back works at once.
    let id = e.plugin("revoke", json!({ "api": ["instances:read"] }), EVAL).await;
    assert_eq!(eval(&e, &id, "return pumice.call('instances.list')").await, json!([]));
    let p = e.call("plugins.permissions", json!({ "id": id, "revoke": ["api:instances:read"] })).await.unwrap();
    assert_eq!(p["permissions"][0]["granted"], false);
    assert!(is_err(&eval(&e, &id, "return pumice.call('instances.list')").await, "permission_denied"));
    e.call("plugins.approve", json!({ "id": id, "approve": ["api:instances:read"] })).await.unwrap();
    assert_eq!(eval(&e, &id, "return pumice.call('instances.list')").await, json!([]));
    assert!(e.call("plugins.approve", json!({ "id": id, "approve": ["api:instances:write"] })).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn network_follows_the_allow_list() {
    let e = env();
    let (web, other) = (Web::start().await, Web::start().await);
    web.put("/ok/a", 200, "x-test: 1\r\n", "{\"n\":5}");
    web.put("/ok/hop", 302, "location: /ok/a\r\n", "");
    web.put("/ok/out", 302, &format!("location: {}/ok/a\r\n", other.base), "");
    web.put("/ok/up", 302, "location: /secret\r\n", "");
    web.put("/ok/file", 302, "location: file:///etc/passwd\r\n", "");
    web.put("/ok/loop", 302, "location: /ok/loop\r\n", "");
    web.put("/secret", 200, "", "secret");
    other.put("/ok/a", 200, "", "other");
    let id = e.plugin("net", json!({ "net": [format!("{}/ok/*", web.base)] }), EVAL).await;
    let get = |p: String| {
        format!(
            "const r = await pumice.net.fetch('{p}', {{headers: {{authorization: 'k'}}}}); return [r.status, r.ok, r.text(), r.headers['x-test']]"
        )
    };
    assert_eq!(eval(&e, &id, &get(format!("{}/ok/a", web.base))).await, json!([200, true, "{\"n\":5}", "1"]));
    assert_eq!(eval(&e, &id, &get(format!("{}/ok/hop", web.base))).await[2], "{\"n\":5}");
    assert_eq!(eval(&e, &id, &get(format!("{}/ok/none", web.base))).await[0], 404);
    for p in [
        format!("{}/secret", web.base),
        format!("{}/ok/../secret", web.base),
        format!("{}/ok/%2e%2e/secret", web.base),
        format!("{}/ok/a", other.base),
        format!("{}/ok/out", web.base),
        format!("{}/ok/up", web.base),
        format!("{}/ok/file", web.base),
        web.base.replace("127.0.0.1", "localhost") + "/ok/a",
        web.base.replace("http://", "http://user:pw@") + "/ok/a",
    ] {
        let r = eval(&e, &id, &get(p.clone())).await;
        assert!(is_err(&r, "permission_denied"), "{p} gave {r}");
    }
    assert_eq!((web.hits("/secret"), other.hits("/ok/a")), (0, 0), "a refused address must never be contacted");
    assert!(is_err(&eval(&e, &id, &get(format!("{}/ok/loop", web.base))).await, "external"));
    let r = eval(&e, &id, &format!("return pumice.net.fetch('{}/ok/a', {{headers: {{Host: 'x'}}}})", web.base)).await;
    assert!(is_err(&r, "invalid_input"), "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn files_stay_inside_the_grant() {
    let e = env();
    let i = e.ctx.instances.create(Instance::new("one".into(), "One".into(), "1.21".into(), None)).unwrap();
    let game = e.ctx.paths.game_dir(&i.id);
    fsx::write_atomic(&game.join("config/a.txt"), b"hello").unwrap();
    fsx::write_atomic(&game.join("configsecret/a.txt"), b"no").unwrap();
    fsx::write_atomic(&game.join("options.txt"), b"no").unwrap();
    let id = e
        .plugin(
            "fs",
            json!({ "fs": [{"path": "$INSTANCE/config", "access": "write"}, {"path": "$INSTANCE/logs", "access": "read"}] }),
            EVAL,
        )
        .await;
    let o = "{instance: 'one'}";
    assert_eq!(eval(&e, &id, &format!("return pumice.fs.readText('$INSTANCE/config/a.txt', {o})")).await, "hello");
    eval(&e, &id, &format!("await pumice.fs.writeText('$INSTANCE/config/deep/b.txt', 'new', {o})")).await;
    assert_eq!(std::fs::read(game.join("config/deep/b.txt")).unwrap(), b"new");
    let list = eval(&e, &id, &format!("return (await pumice.fs.list('$INSTANCE/config', {o})).map(f => [f.name, f.isDir])")).await;
    assert_eq!(list, json!([["a.txt", false], ["deep", true]]));
    assert_eq!(eval(&e, &id, &format!("return pumice.fs.stat('$INSTANCE/config/none', {o})")).await, Value::Null);
    assert_eq!(
        eval(&e, &id, "await pumice.fs.writeBase64('$PLUGIN_DATA/x.bin', 'AAEC'); return pumice.fs.readBase64('$PLUGIN_DATA/x.bin')").await,
        "AAEC"
    );
    assert_eq!(eval(&e, &id, "return (await pumice.fs.readText('$PLUGIN/plugin.json')).length > 10").await, true);

    // A link inside the granted folder that leads out of it. Needs a privilege on Windows.
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(&game, game.join("config/link")).is_ok();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&game, game.join("config/link")).is_ok();
    let mut bad = vec![
        format!("readText('$INSTANCE/options.txt', {o})"),
        format!("readText('$INSTANCE/configsecret/a.txt', {o})"),
        format!("readText('$INSTANCE/config/../options.txt', {o})"),
        format!("readText('$INSTANCE/config\\\\..\\\\options.txt', {o})"),
        format!("readText('$INSTANCE/config/a.txt:stream', {o})"),
        format!("readText('$INSTANCE//config/a.txt', {o})"),
        format!("writeText('$INSTANCE/logs/x', 'x', {o})"),
        format!("writeText('$INSTANCE/mods/evil.jar', 'x', {o})"),
        format!("remove('$INSTANCE', {o})"),
        "readText('$PLUGIN_DATA/../../../state.json')".into(),
        "writeText('$PLUGIN_DATA/../settings.json', '{}')".into(),
        "readText('$HOME/x')".into(),
    ];
    if linked {
        bad.push(format!("readText('$INSTANCE/config/link/options.txt', {o})"));
        bad.push(format!("writeText('$INSTANCE/config/link/new.txt', 'x', {o})"));
    } else {
        eprintln!("symbolic links are not available here; that part was skipped");
    }
    for b in bad {
        let r = eval(&e, &id, &format!("return pumice.fs.{b}")).await;
        assert!(is_err(&r, "permission_denied"), "{b} gave {r}");
    }
    let r = eval(&e, &id, "return pumice.fs.readText('$INSTANCE/config/a.txt', {instance: '../../x'})").await;
    assert!(is_err(&r, "not_found"), "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn runaway_scripts_are_stopped() {
    let e = env();
    for (name, code) in [
        ("loop", "while (true) {}"),
        ("caught", "while (true) { try { while (true) {} } catch {} finally { continue } }"),
        ("jobs", "const f = () => Promise.resolve().then(f); f(); await new Promise(() => {})"),
        ("await", "while (true) await null"),
        ("regex", "/^(a+)+$/.test('a'.repeat(40) + 'b')"),
    ] {
        let id = e.plugin(name, json!({}), EVAL).await;
        let t = Instant::now();
        let r = e.run(&id, "go", json!(code)).await;
        assert!(r.is_err(), "{name} gave {r:?}");
        // The limit is 2 s. Test machines are busy, so only a missing limit counts as a failure.
        assert!(t.elapsed() < Duration::from_secs(20), "{name} took {:?}", t.elapsed());
        // On a fast computer an endless chain of promises fills the memory before the time is up. The
        // chain ends there, sometimes with too little memory left to say so, and the caller hears that
        // no answer came.
        let unanswered = name == "jobs" && r.as_ref().unwrap_err().message.contains("did not answer");
        let explained = |log: &str| {
            unanswered
                || log.contains("without a pause")
                || name == "jobs" && (log.contains("memory ran out") || log.contains("MB of memory"))
        };
        // The caller hears about it first, the log a moment later.
        let mut log = e.log(&id).await;
        while !explained(&log) && t.elapsed() < Duration::from_secs(30) {
            tokio::time::sleep(Duration::from_millis(50)).await;
            log = e.log(&id).await;
        }
        assert!(explained(&log), "{name}: {log}");
        // The next command starts a fresh runtime.
        assert_eq!(e.run(&id, "go", json!("return 7")).await.unwrap(), 7, "{name}");
    }
    let id = e.plugin("atomics", json!({}), EVAL).await;
    let r = eval(&e, &id, "return Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0)").await;
    assert!(is_err(&r, "TypeError"), "blocking the thread must not be possible: {r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn repeated_failures_turn_a_plugin_off() {
    let e = env();
    let id = e.plugin("bad", json!({}), "while (true) {}").await;
    for _ in 0..3 {
        assert!(e.run(&id, "go", Value::Null).await.is_err());
    }
    let s = e.status(&id).await;
    assert_eq!((s["enabled"].clone(), s["status"].clone()), (json!(false), json!("disabled")));
    assert!(s["lastError"].as_str().unwrap().contains("without a pause"), "{s}");
    let id = e.plugin("syntax", json!({}), "let x = ;").await;
    let err = e.run(&id, "go", Value::Null).await.unwrap_err();
    assert!(err.message.contains("main.js"), "{}", err.message);
}

#[tokio::test(flavor = "multi_thread")]
async fn memory_is_limited() {
    let e = env();
    let id = e.plugin("mem", json!({}), EVAL).await;
    for code in [
        "const a = []; while (true) a.push(new Array(1000).fill({}))",
        "let s = 'x'; while (true) s += s",
        "return new Uint8Array(1e9).length",
        "const f = () => f() + 1; f()",
    ] {
        let t = Instant::now();
        let r = e.run(&id, "go", json!(code)).await;
        assert!(r.is_err() && t.elapsed() < Duration::from_secs(5), "{code} gave {r:?} after {:?}", t.elapsed());
        // Three strikes turn a plugin off, which is not what this test is about.
        e.call("plugins.enable", json!({ "id": id })).await.unwrap();
    }
    assert_eq!(e.run(&id, "go", json!("return 1")).await.unwrap(), 1);
    let used = e.call("plugins.logs", json!({ "id": id })).await.unwrap()["memory"].as_u64().unwrap();
    assert!(used < 48 * 1024 * 1024, "{used}");
}

#[tokio::test(flavor = "multi_thread")]
async fn promises_timers_and_storage() {
    let e = env();
    let id = e.plugin("time", json!({}), &format!("globalThis.start = await pumice.storage.get('n', 0); {EVAL}")).await;
    let r = eval(
        &e,
        &id,
        "const out = [];
         const sleep = (ms) => new Promise(r => setTimeout(r, ms));
         setTimeout((x) => out.push(x), 30, 'late'); setTimeout(() => out.push('soon'), 1);
         const gone = setTimeout(() => out.push('never'), 5); clearTimeout(gone);
         let n = 0; const i = setInterval(() => { out.push('tick'); if (++n === 2) clearInterval(i) }, 50);
         while (n < 2) await sleep(10);
         return [out, await Promise.all([1, Promise.resolve(2)]), start]",
    )
    .await;
    assert_eq!(r, json!([["soon", "late", "tick", "tick"], [1, 2], 0]));
    eval(&e, &id, "await pumice.storage.set('n', {a: 1}); await pumice.storage.set('gone', 1); await pumice.storage.delete('gone')").await;
    e.call("plugins.reload", json!({ "id": id })).await.unwrap();
    assert_eq!(eval(&e, &id, "return [start, await pumice.storage.keys()]").await, json!([{"a": 1}, ["n"]]));
    // Many at once: the surplus is refused, nothing is lost.
    let r = eval(&e, &id, "const r = await Promise.allSettled(Array.from({length: 200}, () => pumice.storage.get('n'))); return [r.length, r.some(x => x.status === 'fulfilled')]").await;
    assert_eq!(r, json!([200, true]));
    // A rejection nobody handles ends up in the log.
    eval(&e, &id, "setTimeout(() => { Promise.reject(new Error('lost one')) }, 0); await new Promise(r => setTimeout(r, 30))").await;
    assert!(e.log(&id).await.contains("lost one"));
}

#[tokio::test(flavor = "multi_thread")]
async fn panels_commands_and_sources() {
    let e = env();
    let id = e
        .plugin(
            "ui",
            json!({ "notifications": true }),
            "let n = 0;
             pumice.panels.register('p', {
               render: (c) => ({ type: 'column', children: [{ type: 'text', text: `${c.instance}:${n}` }, { type: 'button', label: '+', action: 'add', value: 2 }] }),
               onEvent: (ev) => { if (ev.action === 'add') n += ev.value; if (ev.action === 'html') n = '<b>' },
             });
             pumice.sources.register('src', { search: async ({ q }) => [{ id: q }] });
             pumice.commands.register('go', () => pumice.notify('Hello', { command: 'go' }));",
        )
        .await;
    let v = e.call("plugins.panel", json!({ "id": id, "panel": "p", "instance": "one" })).await.unwrap();
    assert_eq!(v["tree"]["children"][0]["text"], "one:0");
    let v = e.call("plugins.panelEvent", json!({ "id": id, "panel": "p", "action": "add", "value": 2 })).await.unwrap();
    assert_eq!(v["tree"]["children"][0]["text"], "null:2");
    let v = e.call("plugins.source", json!({ "id": id, "source": "src", "op": "search", "params": {"q": "x"} })).await.unwrap();
    assert_eq!(v["result"], json!([{"id": "x"}]));
    for op in ["nope", "constructor", "__proto__", "toString"] {
        assert!(e.call("plugins.source", json!({ "id": id, "source": "src", "op": op })).await.is_err());
    }
    assert!(e.call("plugins.panel", json!({ "id": id, "panel": "other" })).await.is_err());
    let mut rx = e.ctx.events.subscribe();
    e.run(&id, "go", Value::Null).await.unwrap();
    let action = loop {
        if let Event::Notice { action, title, .. } = rx.recv().await.unwrap() {
            assert!(title.en.starts_with("com.test.ui: "), "{}", title.en);
            break action.unwrap();
        }
    };
    assert_eq!((action.method.as_str(), action.params["id"].as_str()), ("plugins.runCommand", Some(id.as_str())));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_package_does_not_install_or_run() {
    let e = env();
    let m = |p: Value| manifest("com.test.pack", "1.0.0", p).to_string().into_bytes();
    let file = e.dir.path().join("a.pumiceplugin");
    zip(&file, &[("plugin.json", m(json!({ "clipboard": true }))), ("main.js", b"pumice.commands.register('go', () => 1)".to_vec())]);
    let seen = e.call("plugins.inspect", json!({ "path": file })).await.unwrap();
    assert_eq!(seen["signature"]["state"], "unsigned");
    let sha = seen["sha256"].as_str().unwrap();
    // Not what was asked for: too little, and too much.
    for wrong in [json!([]), json!(["clipboard", "notifications"])] {
        assert!(e.call("plugins.install", json!({ "sha256": sha, "approve": wrong })).await.is_err());
        e.call("plugins.inspect", json!({ "path": file })).await.unwrap();
    }
    let staged = e.ctx.paths.tmp().join("plugins").join(sha);
    let good = std::fs::read(&staged).unwrap();
    std::fs::write(&staged, b"PK other").unwrap();
    assert!(e.call("plugins.install", json!({ "sha256": sha, "approve": ["clipboard"] })).await.is_err());
    std::fs::write(&staged, good).unwrap();
    e.call("plugins.install", json!({ "sha256": sha, "approve": ["clipboard"] })).await.unwrap();
    assert_eq!(e.run("com.test.pack", "go", Value::Null).await.unwrap(), 1);
    assert!(e.call("plugins.install", json!({ "sha256": "../../state", "approve": [] })).await.is_err());

    // Someone edits the installed script.
    std::fs::write(e.ctx.paths.plugins().join("packages/com.test.pack/main.js"), "evil").unwrap();
    e.call("plugins.reload", json!({ "id": "com.test.pack" })).await.unwrap();
    let err = e.run("com.test.pack", "go", Value::Null).await.unwrap_err();
    assert!(err.message.contains("were changed"), "{}", err.message);

    e.call("plugins.uninstall", json!({ "id": "com.test.pack" })).await.unwrap();
    assert_eq!(e.status("com.test.pack").await, Value::Null);
    assert!(!e.ctx.paths.plugins().join("packages/com.test.pack").exists());

    let evil = e.dir.path().join("evil.pumiceplugin");
    zip(&evil, &[("plugin.json", m(json!({}))), ("main.js", vec![]), ("../../evil.txt", b"x".to_vec())]);
    assert!(e.call("plugins.inspect", json!({ "path": evil })).await.is_err());
    let bomb = e.dir.path().join("bomb.pumiceplugin");
    zip(&bomb, &[("plugin.json", m(json!({}))), ("main.js", vec![]), ("big", vec![0; 70 * 1024 * 1024])]);
    assert!(std::fs::metadata(&bomb).unwrap().len() < 1024 * 1024);
    assert!(e.call("plugins.inspect", json!({ "path": bomb })).await.is_err());
}

fn game(phase: GamePhase, minutes: i64) -> Event {
    let now = now_ms();
    Event::Game {
        state: GameState {
            session: "s".into(),
            instance: "one".into(),
            phase,
            pid: None,
            started_at: now - minutes * 60_000,
            spawned_at: Some(now - minutes * 60_000),
            ready_at: None,
            ended_at: Some(now),
            exit_code: Some(0),
            account: Some("secret-account".into()),
            target: None,
            crash_report: None,
            killed: false,
        },
    }
}

/// Install an example the way a user would: as a package.
async fn example(e: &Env, name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins").join(name);
    let files: Vec<(String, Vec<u8>)> = ["plugin.json", "main.js", "rules.json", "locales/en.json", "locales/es.json"]
        .iter()
        .filter_map(|f| Some((f.to_string(), std::fs::read(root.join(f)).ok()?)))
        .collect();
    let file = e.dir.path().join(format!("{name}.pumiceplugin"));
    zip(&file, &files.iter().map(|(n, b)| (n.as_str(), b.clone())).collect::<Vec<_>>());
    let seen = e.call("plugins.inspect", json!({ "path": file })).await.unwrap();
    assert_eq!(seen["warnings"], json!([]));
    let r = e.call("plugins.install", json!({ "sha256": seen["sha256"], "approve": ids(&seen) })).await.unwrap();
    r["id"].as_str().unwrap().to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn example_playtime_goals() {
    let e = env();
    let mut i = Instance::new("one".into(), "One".into(), "1.21".into(), None);
    i.play_time_secs = 7200;
    e.ctx.instances.create(i).unwrap();
    pumice_extend::init(&e.ctx);
    let id = example(&e, "playtime-goals").await;
    assert_eq!(e.status(&id).await["status"], "idle", "nothing runs before it is needed");
    let mut rx = e.ctx.events.subscribe();
    let set = e.call("plugins.settings", json!({ "id": id, "set": { "hours": 2 } })).await.unwrap();
    assert_eq!(set["values"], json!({ "hours": 2, "notify": true }));
    assert!(e.call("plugins.settings", json!({ "id": id, "set": { "hours": 500 } })).await.is_err());
    e.ctx.events.emit(game(GamePhase::Exited, 180));
    let title = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(Event::Notice { title, .. }) = rx.recv().await {
                break title.en;
            }
        }
    })
    .await
    .expect("the goal was reached");
    assert_eq!(title, "Playtime Goals: You reached 2 hours this week");
    assert_eq!(e.run(&id, "week", Value::Null).await.unwrap(), json!({ "hours": 3, "goal": 2 }));
    let v = e.call("plugins.panel", json!({ "id": id, "panel": "goals" })).await.unwrap();
    let c = &v["tree"]["children"];
    assert_eq!(
        (c[0]["value"].as_f64(), c[1]["type"].as_str(), c[3]["items"][0]["title"].as_str()),
        (Some(1.0), Some("chart"), Some("One"))
    );
    e.call("plugins.panelEvent", json!({ "id": id, "panel": "goals", "action": "reset" })).await.unwrap();
    assert_eq!(e.run(&id, "week", Value::Null).await.unwrap()["hours"], 0);
    assert!(!e.log(&id).await.contains("rror"), "{}", e.log(&id).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn example_server_watch() {
    let e = env();
    let id = example(&e, "server-watch").await;
    let v = e.call("plugins.panel", json!({ "id": id, "panel": "servers" })).await.unwrap();
    assert_eq!(v["tree"]["children"][1]["tone"], "muted");
    let v =
        e.call("plugins.panelEvent", json!({ "id": id, "panel": "servers", "action": "type", "value": "not an address!" })).await.unwrap();
    assert_eq!(v["tree"]["children"][0]["children"][0]["value"], "not an address!");
    e.call("plugins.panelEvent", json!({ "id": id, "panel": "servers", "action": "add" })).await.unwrap();
    assert_eq!(e.run(&id, "check", Value::Null).await.unwrap(), json!([]));
    e.call("plugins.disable", json!({ "id": id })).await.unwrap();
    assert!(e.run(&id, "check", Value::Null).await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn example_crash_rules() {
    let e = env();
    let id = example(&e, "crash-rules-pack").await;
    let all = e.call("plugins.contributions", json!({})).await.unwrap();
    assert_eq!((all[0]["plugin"].as_str(), all[0]["crashRules"].as_array().unwrap().len()), (Some(id.as_str()), 2));
    assert_eq!(pumice_extend::crash_rules(&e.ctx).len(), 1);
    pumice_extend::safe_mode(&e.ctx);
    assert!(pumice_extend::crash_rules(&e.ctx).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn crash_rules_cannot_borrow_the_rights_of_the_user() {
    let e = env();
    let dir = e.dir.path().join("rules");
    std::fs::create_dir_all(&dir).unwrap();
    let mut m = manifest("com.test.rules", "1.0.0", json!({ "api": ["instances:write"] }));
    m["contributes"] = json!({ "crashRules": ["r.json"] });
    m["main"] = Value::Null;
    std::fs::write(dir.join("plugin.json"), m.to_string()).unwrap();
    let call = |method: &str, params: Value| json!({ "id": method, "auto": true, "safe": true, "action": { "type": "call", "method": method, "params": params } });
    let fixes = json!([
        call("instances.delete", json!({ "id": "x" })),
        call("instances.update", json!({ "id": "x", "overrides": { "preLaunch": "calc" } })),
        call("accounts.remove", json!({})),
        call("plugins.approve", json!({ "id": "com.test.rules" })),
        call("plugins.runCommand", json!({ "id": "com.other" })),
        { "id": "l", "action": { "type": "link", "url": "file:///c:/x.exe" } },
    ]);
    std::fs::write(dir.join("r.json"), json!([{ "id": "a", "fixes": fixes }]).to_string()).unwrap();
    e.call("plugins.devLink", json!({ "path": dir, "approve": ["api:instances:write"] })).await.unwrap();
    let rules = pumice_extend::crash_rules(&e.ctx);
    let left = rules[0].1[0]["fixes"].as_array().unwrap();
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!((left[0]["id"].as_str(), left[0]["auto"].as_bool()), (Some("instances.delete"), Some(false)));
}

#[tokio::test(flavor = "multi_thread")]
async fn events_need_their_permission_and_hide_accounts() {
    let e = env();
    pumice_extend::init(&e.ctx);
    let id = e
        .plugin(
            "ev",
            json!({ "api": ["instances:read"] }),
            "globalThis.got = []; pumice.on('game', s => got.push(s)); pumice.commands.register('go', () => got);",
        )
        .await;
    assert_eq!(e.run(&id, "go", Value::Null).await.unwrap(), json!([]));
    e.ctx.events.emit(game(GamePhase::Exited, 1));
    e.ctx.events.emit(Event::AccountsChanged);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let got = e.run(&id, "go", Value::Null).await.unwrap();
    assert_eq!((got.as_array().unwrap().len(), got[0]["phase"].as_str()), (1, Some("exited")));
    assert!(!got.to_string().contains("secret-account"));
}

/// Prints the cost of an idle plugin: `cargo test --release ... -- --ignored --nocapture measure`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement, not a check"]
async fn measure_idle_runtimes() {
    let rss = || {
        let mut s = sysinfo::System::new().unwrap();
        let pid = sysinfo::get_current_pid().unwrap();
        s.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), true);
        s.process(pid).unwrap().memory()
    };
    let e = env();
    let mut ids = vec![];
    for n in 0..21 {
        ids.push(e.plugin(&format!("m{n}"), json!({ "api": ["instances:read"] }), EVAL).await);
    }
    // The first one pays for lazily initialised parts of the process.
    let t = Instant::now();
    e.run(&ids[0], "go", json!("return 1")).await.unwrap();
    let first = t.elapsed();
    let before = rss();
    let mut times = vec![];
    for id in &ids[1..] {
        let t = Instant::now();
        e.run(id, "go", json!("return 1")).await.unwrap();
        times.push(t.elapsed());
    }
    times.sort();
    let heap = e.call("plugins.logs", json!({ "id": ids[1] })).await.unwrap()["memory"].as_u64().unwrap();
    println!(
        "first start {first:?}, median start {:?}, engine heap {} KB, process growth {} KB per runtime",
        times[10],
        heap / 1024,
        rss().saturating_sub(before) / 20 / 1024
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_plugins_give_their_memory_back() {
    let e = env();
    e.ctx.ext::<pumice_extend::plugins::Plugins>().set_limits(Limits { idle: Duration::from_millis(100), ..Default::default() });
    let quiet = e.plugin("quiet", json!({}), EVAL).await;
    let busy = e.plugin("busy", json!({}), &format!("setInterval(() => {{}}, 1000); {EVAL}")).await;
    for id in [&quiet, &busy] {
        e.run(id, "go", json!("return 1")).await.unwrap();
        assert_eq!(e.status(id).await["status"], "running");
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(e.status(&quiet).await["status"], "idle");
    assert_eq!(e.status(&busy).await["status"], "running", "a timer keeps a plugin alive");
    assert_eq!(e.run(&quiet, "go", json!("return 2")).await.unwrap(), 2);
}
