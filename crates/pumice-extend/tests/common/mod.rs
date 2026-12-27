//! A launcher with a small fake API, and a web server that answers from a table.
#![allow(dead_code)]

use pumice_base::prelude::*;
use pumice_extend::runtime::Limits;
use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub struct Env {
    pub dir: tempfile::TempDir,
    pub ctx: Ctx,
    pub api: Arc<Registry>,
}

#[derive(Deserialize, JsonSchema)]
pub struct Any {
    #[serde(default)]
    pub id: String,
}

pub fn env() -> Env {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: runs before any runtime of this test binary starts threads that read the environment
    // through C. Without it, tests would fill the recycle bin of the developer.
    ONCE.call_once(|| unsafe { std::env::set_var("PUMICE_NO_TRASH", "1") });
    let dir = tempfile::tempdir().unwrap();
    let ctx = App::for_tests(&dir.path().join("home"));
    let mut r = Registry::default();
    pumice_extend::register(&mut r);
    r.add("instances.list", Scope::InstancesRead, "", |ctx, _: NoParams| async move {
        Ok(ctx.instances.list().iter().map(|i| (**i).clone()).collect::<Vec<Instance>>())
    });
    r.add("instances.delete", Scope::InstancesWrite, "", |_, _: Any| async move { Ok(Ok_::Yes) });
    r.add("instances.update", Scope::InstancesWrite, "", |_, p: Value| async move { Ok(p) });
    r.add("accounts.remove", Scope::AccountsWrite, "", |_, _: Any| async move { Ok(Ok_::Yes) });
    r.add("app.openPath", Scope::System, "", |_, _: Any| async move { Ok(Ok_::Yes) });
    let api = Arc::new(r);
    pumice_extend::set_dispatcher(&ctx, api.clone());
    ctx.ext::<pumice_extend::plugins::Plugins>().set_limits(Limits {
        turn: Duration::from_millis(600),
        call: Duration::from_secs(8),
        ..Default::default()
    });
    Env { dir, ctx, api }
}

impl Env {
    pub async fn call(&self, m: &str, p: Value) -> Result<Value> {
        self.api.call(&self.ctx, m, p).await
    }

    /// Link a plugin from a script, with every permission it asks for approved.
    pub async fn plugin(&self, name: &str, permissions: Value, code: &str) -> String {
        static N: AtomicU32 = AtomicU32::new(0);
        let id = format!("com.test.{name}");
        let dir = self.dir.path().join(format!("{name}{}", N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = manifest(&id, "1.0.0", permissions);
        std::fs::write(dir.join("plugin.json"), manifest.to_string()).unwrap();
        std::fs::write(dir.join("main.js"), code).unwrap();
        let seen = self.call("plugins.inspect", json!({ "path": dir })).await.unwrap();
        self.call("plugins.devLink", json!({ "path": dir, "approve": ids(&seen) })).await.unwrap();
        id
    }

    pub async fn run(&self, id: &str, command: &str, args: Value) -> Result<Value> {
        Ok(self.call("plugins.runCommand", json!({ "id": id, "command": command, "args": args })).await?["result"].take())
    }

    pub async fn log(&self, id: &str) -> String {
        self.call("plugins.logs", json!({ "id": id })).await.unwrap()["lines"].to_string()
    }

    pub async fn status(&self, id: &str) -> Value {
        let all = self.call("plugins.list", json!({})).await.unwrap();
        all.as_array().unwrap().iter().find(|p| p["id"] == id).cloned().unwrap_or_default()
    }
}

pub fn manifest(id: &str, version: &str, permissions: Value) -> Value {
    json!({
        "pumicePlugin": 1, "id": id, "name": id, "version": version, "apiVersion": "1", "main": "main.js",
        "permissions": permissions,
        "contributes": {
            "commands": [{ "id": "go", "title": "Go" }],
            "panels": [{ "id": "p", "title": "P", "location": "home" }],
            "contentSources": [{ "id": "src", "name": "S" }]
        }
    })
}

pub fn ids(inspection: &Value) -> BTreeSet<String> {
    inspection["permissions"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap().to_string()).collect()
}

pub fn zip(path: &Path, files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut w = pumice_base::zipx::Writer::create(path).unwrap();
    for (n, b) in files {
        w.add_bytes(n, b).unwrap();
    }
    w.finish().unwrap();
    std::fs::read(path).unwrap()
}

/// Status, extra header lines, body.
pub type Answer = (u16, String, Vec<u8>);

pub struct Web {
    pub base: String,
    pub pages: Arc<Mutex<HashMap<String, Answer>>>,
    pub seen: Arc<Mutex<Vec<String>>>,
}

impl Web {
    pub async fn start() -> Self {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let pages: Arc<Mutex<HashMap<String, Answer>>> = Arc::default();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let (p, s) = (pages.clone(), seen.clone());
        tokio::spawn(async move {
            loop {
                let (mut c, _) = l.accept().await.unwrap();
                let (p, s) = (p.clone(), s.clone());
                tokio::spawn(async move {
                    let mut buf = vec![0; 16384];
                    let n = c.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let path = req.split(' ').nth(1).unwrap_or("/").to_string();
                    s.lock().unwrap().push(req);
                    let (code, head, body) = p.lock().unwrap().get(&path).cloned().unwrap_or((404, String::new(), vec![]));
                    let head = format!("HTTP/1.1 {code} X\r\ncontent-length: {}\r\nconnection: close\r\n{head}\r\n", body.len());
                    let _ = c.write_all(head.as_bytes()).await;
                    let _ = c.write_all(&body).await;
                    let _ = c.shutdown().await;
                });
            }
        });
        Self { base, pages, seen }
    }

    pub fn put(&self, path: &str, code: u16, head: &str, body: impl Into<Vec<u8>>) {
        self.pages.lock().unwrap().insert(path.into(), (code, head.into(), body.into()));
    }

    pub fn hits(&self, path: &str) -> usize {
        self.seen.lock().unwrap().iter().filter(|r| r.split(' ').nth(1) == Some(path)).count()
    }
}
