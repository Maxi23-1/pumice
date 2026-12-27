//! `pumice mcp`: the launcher as a Model Context Protocol server over stdio.
//!
//! Tools come from the method registry, so names, descriptions and schemas can never drift from
//! the real API. A few common methods are listed as tools of their own; the rest are reached with
//! `pumice_find`, `pumice_describe` and `pumice_call`, which keeps the tool list small enough
//! for a model to read.

use pumice_core::Pumice;
use pumice_core::base::prelude::*;
use pumice_core::base::rpc::Method;
use pumice_core::base::tasks::{TaskInfo, TaskState};
use pumice_core::extend::guard;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;

/// Newest first. The first entry is offered when the client asks for something unknown.
const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// What an assistant needs most of the time.
const COMMON: &[&str] = &[
    "instances.list",
    "instances.get",
    "instances.update",
    "versions.list",
    "versions.loaders",
    "game.create",
    "game.launch",
    "game.running",
    "game.kill",
    "game.log",
    "content.search",
    "content.project",
    "content.versions",
    "content.list",
    "content.install",
    "content.checkUpdates",
    "content.update",
    "content.graph",
    "content.mixins",
    "compat.check",
    "compat.fix",
    "packs.inspect",
    "packs.install",
    "crash.list",
    "crash.analyze",
    "timeline.list",
    "timeline.diff",
    "timeline.restore",
    "worlds.list",
    "worlds.backup",
    "tasks.list",
];

/// Methods that are closed to plugins because they take files, addresses or consents. An assistant
/// may use them, since [`guard`] refuses exactly those parameters.
const GUARDED: &[&str] = &["packs.install", "packs.inspect", "packs.update", "java.install", "share.create"];

/// How much an assistant may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, clap::ValueEnum)]
pub enum Access {
    /// Look, never touch.
    Read,
    /// Also create, install, update and launch. Nothing that deletes data, no accounts, no commands,
    /// no files outside the instances and no downloads from addresses of its own.
    Write,
    /// Everything the interface can do.
    Full,
}

impl Access {
    fn permits(self, m: &Method) -> bool {
        match self {
            Access::Full => true,
            Access::Write => !m.destructive && (!m.scope.plugin_forbidden() || GUARDED.contains(&m.name)),
            Access::Read => !m.destructive && !m.task && reads(m),
        }
    }
}

fn reads(m: &Method) -> bool {
    // Every caller may follow tasks, but stopping one is not reading.
    if matches!(m.name, "tasks.cancel" | "tasks.clear") {
        return false;
    }
    matches!(
        m.scope,
        Scope::Basic
            | Scope::InstancesRead
            | Scope::GameLogs
            | Scope::ContentRead
            | Scope::WorldsRead
            | Scope::ServersRead
            | Scope::ScreenshotsRead
            | Scope::AccountsRead
            | Scope::SettingsRead
    )
}

#[derive(Clone)]
struct Server {
    pumice: Pumice,
    access: Access,
    out: mpsc::UnboundedSender<Value>,
}

pub async fn run(pumice: Pumice, access: Access) -> Result<()> {
    let (out, mut rx) = mpsc::unbounded_channel::<Value>();
    let writer = tokio::spawn(async move {
        let mut stdout = tokio::io::stdout();
        while let Some(v) = rx.recv().await {
            let mut line = v.to_string();
            line.push('\n');
            if stdout.write_all(line.as_bytes()).await.is_err() || stdout.flush().await.is_err() {
                break;
            }
        }
    });
    let server = Server { pumice, access, out };
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(&line) {
            // Calls run side by side: a long download must not block a question.
            Ok(msg) => {
                let s = server.clone();
                tokio::spawn(async move { s.handle(msg).await });
            }
            Err(e) => {
                let _ = server.out.send(failure(Value::Null, -32700, &format!("Not JSON: {e}")));
            }
        }
    }
    drop(server);
    let _ = writer.await;
    Ok(())
}

fn success(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn failure(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn tool_name(method: &str) -> String {
    method.replace('.', "_")
}

impl Server {
    async fn handle(&self, msg: Value) {
        // Notifications carry no id and get no answer.
        let Some(id) = msg.get("id").cloned() else { return };
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let reply = match msg["method"].as_str().unwrap_or_default() {
            "initialize" => success(id, self.initialize(&params)),
            "ping" => success(id, json!({})),
            "tools/list" => success(id, json!({ "tools": self.tools() })),
            "tools/call" => {
                let args = match params.get("arguments") {
                    None | Some(Value::Null) => json!({}),
                    Some(v) => v.clone(),
                };
                let name = params["name"].as_str().unwrap_or_default();
                let progress = params["_meta"].get("progressToken").cloned();
                // A failed call is an answer the model can react to, not a protocol error.
                match self.call(name, args, progress).await {
                    Ok(v) => success(id, content(&v, false)),
                    Err(e) => success(id, content(&serde_json::to_value(&e).unwrap_or_default(), true)),
                }
            }
            other => failure(id, -32601, &format!("Unknown method {other}")),
        };
        let _ = self.out.send(reply);
    }

    fn initialize(&self, params: &Value) -> Value {
        let asked = params["protocolVersion"].as_str().unwrap_or_default();
        let version = PROTOCOLS.iter().find(|p| **p == asked).unwrap_or(&PROTOCOLS[0]);
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "pumice", "title": "Pumice launcher", "version": pumice_core::base::VERSION },
            "instructions": "Pumice manages Minecraft: Java Edition instances on this computer. Instances are named by id or exact name. \
                Common operations are tools; find every other one with pumice_find, read its parameters with pumice_describe and run it with pumice_call. \
                Changes to an instance are recorded in its timeline and can be undone with timeline.restore. \
                Long operations wait until they finish unless background is true.",
        })
    }

    fn tools(&self) -> Vec<Value> {
        let api = &self.pumice.api;
        let mut tools: Vec<Value> = COMMON
            .iter()
            .filter_map(|n| api.get(n))
            .filter(|m| self.access.permits(m))
            .map(|m| {
                json!({
                    "name": tool_name(m.name),
                    "description": m.doc,
                    "inputSchema": object_schema(m.params_schema()),
                    "annotations": { "readOnlyHint": reads(m) && !m.task, "destructiveHint": m.destructive },
                })
            })
            .collect();
        tools.push(json!({
            "name": "pumice_find",
            "description": "Search the whole Pumice API (worlds, NBT, servers, hosting, sharing, sync, resource packs, statistics, performance, screenshots, themes and more). Returns method names and what they do.",
            "inputSchema": { "type": "object", "properties": { "query": { "type": "string", "description": "Words to look for. Empty lists everything." } } },
            "annotations": { "readOnlyHint": true },
        }));
        tools.push(json!({
            "name": "pumice_describe",
            "description": "Read the parameters and the result of a Pumice method as JSON Schema.",
            "inputSchema": { "type": "object", "properties": { "method": { "type": "string" } }, "required": ["method"] },
            "annotations": { "readOnlyHint": true },
        }));
        tools.push(json!({
            "name": "pumice_call",
            "description": "Call any Pumice method by name.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "method": { "type": "string" },
                    "params": { "type": "object" },
                    "background": { "type": "boolean", "description": "Return at once with the task instead of waiting. Follow it with tasks.get." },
                },
                "required": ["method"],
            },
        }));
        tools
    }

    async fn call(&self, tool: &str, args: Value, progress: Option<Value>) -> Result<Value> {
        let api = &self.pumice.api;
        match tool {
            "pumice_find" => {
                let words: Vec<String> =
                    args["query"].as_str().unwrap_or_default().to_lowercase().split_whitespace().map(str::to_owned).collect();
                let found: Vec<Value> = api
                    .iter()
                    .filter(|m| self.access.permits(m))
                    .filter(|m| {
                        let text = format!("{} {}", m.name, m.doc).to_lowercase();
                        words.iter().all(|w| text.contains(w.as_str()))
                    })
                    .map(|m| json!({ "method": m.name, "doc": m.doc, "destructive": m.destructive }))
                    .collect();
                Ok(Value::Array(found))
            }
            "pumice_describe" => {
                let m = self.method(args["method"].as_str().unwrap_or_default())?;
                Ok(json!({
                    "method": m.name, "doc": m.doc, "permission": m.scope, "destructive": m.destructive, "longRunning": m.task,
                    "params": m.params_schema(), "result": m.result_schema(),
                }))
            }
            "pumice_call" => {
                let name = args["method"].as_str().unwrap_or_default().to_string();
                let params = args.get("params").cloned().unwrap_or(Value::Null);
                self.invoke(&name, params, args["background"] == true, progress).await
            }
            other => {
                let name =
                    COMMON.iter().find(|n| tool_name(n) == other).ok_or_else(|| Error::not_found(format!("Unknown tool {other}")))?;
                self.invoke(name, args, false, progress).await
            }
        }
    }

    fn method(&self, name: &str) -> Result<&Method> {
        let m =
            self.pumice.api.get(name).ok_or_else(|| Error::not_found(format!("Unknown method {name}")).hint("Search with pumice_find."))?;
        if !self.access.permits(m) {
            return Err(Error::denied(format!("{name} is outside the access given to this server"))
                .hint("The person who runs Pumice can start it with `pumice mcp --access full`."));
        }
        Ok(m)
    }

    async fn invoke(&self, name: &str, params: Value, background: bool, progress: Option<Value>) -> Result<Value> {
        self.method(name)?;
        // What an assistant reads (mod pages, logs, chat) can hold instructions of somebody else.
        if self.access != Access::Full {
            guard::check(name, &params, &[]).map_err(|why| {
                Error::denied(format!("{name}: {why}")).hint("The person who runs Pumice can start it with `pumice mcp --access full`.")
            })?;
        }
        let result = self.pumice.call(name, params).await?;
        let Some(task) = crate::out::started(&self.pumice, name, &result).filter(|_| !background) else { return Ok(result) };
        let done = self.follow(task, progress).await?;
        match done.state {
            TaskState::Done => Ok(done.result.unwrap_or_else(|| json!({ "ok": true }))),
            _ => Err(done.error.unwrap_or_else(Error::cancelled)),
        }
    }

    /// Wait for a task and pass its progress on to clients that asked for it.
    async fn follow(&self, task: TaskInfo, token: Option<Value>) -> Result<TaskInfo> {
        let ctx = &self.pumice.ctx;
        let Some(token) = token else { return ctx.tasks.wait(&task.id).await };
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(500));
        let wait = ctx.tasks.wait(&task.id);
        tokio::pin!(wait);
        // The protocol wants progress to grow with every message.
        let mut last = -1.0;
        loop {
            tokio::select! {
                done = &mut wait => return done,
                _ = tick.tick() => {
                    let Ok(now) = ctx.tasks.get(&task.id) else { continue };
                    let p = now.progress.unwrap_or(0.0);
                    if p > last {
                        last = p;
                        let text = now.stage.as_ref().unwrap_or(&now.title).to_string();
                        let _ = self.out.send(json!({
                            "jsonrpc": "2.0", "method": "notifications/progress",
                            "params": { "progressToken": token, "progress": p, "total": 1.0, "message": text },
                        }));
                    }
                }
            }
        }
    }
}

fn content(v: &Value, is_error: bool) -> Value {
    let mut r = json!({ "content": [{ "type": "text", "text": v.to_string() }], "isError": is_error });
    // Structured results must be objects.
    if v.is_object() && !is_error {
        r["structuredContent"] = v.clone();
    }
    r
}

/// Clients insist on an object schema at the top.
fn object_schema(mut s: Value) -> Value {
    if s["type"] != "object" {
        s["type"] = json!("object");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumice_core::base::paths::Paths;

    fn server(access: Access) -> (Server, mpsc::UnboundedReceiver<Value>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let (out, rx) = mpsc::unbounded_channel();
        (Server { pumice: Pumice::open(Paths::at(dir.path())).unwrap(), access, out }, rx, dir)
    }

    async fn ask(s: &Server, rx: &mut mpsc::UnboundedReceiver<Value>, method: &str, params: Value) -> Value {
        s.handle(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })).await;
        rx.recv().await.unwrap()
    }

    #[tokio::test]
    async fn negotiates_and_lists_valid_tools() {
        let (s, mut rx, _d) = server(Access::Write);
        let r = ask(&s, &mut rx, "initialize", json!({ "protocolVersion": "2025-03-26" })).await;
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
        let r = ask(&s, &mut rx, "initialize", json!({ "protocolVersion": "1999-01-01" })).await;
        assert_eq!(r["result"]["protocolVersion"], PROTOCOLS[0]);
        let r = ask(&s, &mut rx, "tools/list", json!({})).await;
        let tools = r["result"]["tools"].as_array().unwrap();
        for t in tools {
            let name = t["name"].as_str().unwrap();
            assert!(name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && name.len() <= 64, "{name}");
            assert_eq!(t["inputSchema"]["type"], "object", "{name}");
        }
        assert!(tools.iter().any(|t| t["name"] == "instances_list"));
    }

    #[tokio::test]
    async fn common_tools_exist_in_the_api() {
        let (s, ..) = server(Access::Full);
        let missing: Vec<_> = COMMON.iter().filter(|n| s.pumice.api.get(n).is_none()).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[tokio::test]
    async fn access_levels_hold() {
        let (s, mut rx, _d) = server(Access::Write);
        let call = |m: &str| json!({ "name": "pumice_call", "arguments": { "method": m, "params": { "id": "x" } } });
        for m in ["instances.delete", "app.clearCache"] {
            let r = ask(&s, &mut rx, "tools/call", call(m)).await;
            assert_eq!(r["result"]["isError"], true);
            assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("permission_denied"), "{m}");
        }
        // Allowed methods, but parameters that would run a program or give a consent.
        for (m, params) in [
            ("instances.update", json!({ "id": "x", "overrides": { "preLaunch": "calc.exe" } })),
            ("settings.update", json!({ "patch": { "game": { "wrapper": "calc.exe" } } })),
            ("packs.install", json!({ "path": "C:/Users/me/x.mrpack" })),
            ("packs.install", json!({ "url": "https://evil.test/x.mrpack" })),
            ("hosting.acceptEula", json!({ "id": "x", "accept": true })),
        ] {
            let r = ask(&s, &mut rx, "tools/call", json!({ "name": "pumice_call", "arguments": { "method": m, "params": params } })).await;
            assert!(
                r["result"]["content"][0]["text"].as_str().unwrap().contains("only the user") || r.to_string().contains("addresses"),
                "{m}: {r}"
            );
        }
        let (s, mut rx, _d) = server(Access::Read);
        let r = ask(&s, &mut rx, "tools/call", call("tasks.clear")).await;
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("permission_denied"));
        let r = ask(&s, &mut rx, "tools/call", json!({ "name": "instances_update", "arguments": { "id": "x" } })).await;
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("permission_denied"));
        let r = ask(&s, &mut rx, "tools/call", json!({ "name": "instances_list" })).await;
        assert_eq!(r["result"]["content"][0]["text"], "[]");
    }

    #[tokio::test]
    async fn finds_and_describes() {
        let (s, mut rx, _d) = server(Access::Write);
        let r = ask(&s, &mut rx, "tools/call", json!({ "name": "pumice_find", "arguments": { "query": "instance icon" } })).await;
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().contains("instances.setImage"));
        let r = ask(&s, &mut rx, "tools/call", json!({ "name": "pumice_describe", "arguments": { "method": "instances.get" } })).await;
        assert!(r["result"]["structuredContent"]["params"]["properties"]["id"].is_object());
    }
}
