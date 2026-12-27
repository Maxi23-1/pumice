//! The method registry: one list of operations, used by every front end.
//!
//! The desktop UI, the CLI, the MCP server and plugins all call the same methods through the
//! same dispatcher. Each method declares the permission it needs and a JSON Schema for its
//! input and output, so documentation, TypeScript types and AI tool definitions are generated
//! instead of written by hand.

use crate::app::Ctx;
use crate::error::{Error, Result};
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Permission needed to call a method. The UI and the CLI hold all of them; plugins hold what
/// the user granted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
pub enum Scope {
    /// Versions, app info. Always allowed.
    #[serde(rename = "basic")]
    Basic,
    #[serde(rename = "instances:read")]
    InstancesRead,
    #[serde(rename = "instances:write")]
    InstancesWrite,
    /// Start and stop the game.
    #[serde(rename = "game:launch")]
    GameLaunch,
    /// Read game logs, crash reports and statistics.
    #[serde(rename = "game:logs")]
    GameLogs,
    /// Search public catalogues.
    #[serde(rename = "content:read")]
    ContentRead,
    /// Install, update and remove mods, packs and shaders.
    #[serde(rename = "content:write")]
    ContentWrite,
    #[serde(rename = "worlds:read")]
    WorldsRead,
    #[serde(rename = "worlds:write")]
    WorldsWrite,
    #[serde(rename = "servers:read")]
    ServersRead,
    #[serde(rename = "servers:write")]
    ServersWrite,
    /// Run local servers and tunnels.
    #[serde(rename = "hosting")]
    Hosting,
    #[serde(rename = "screenshots:read")]
    ScreenshotsRead,
    #[serde(rename = "screenshots:write")]
    ScreenshotsWrite,
    /// See account names and status. Tokens are never exposed by any method.
    #[serde(rename = "accounts:read")]
    AccountsRead,
    /// Add, remove and switch accounts, and change skins. Never granted to plugins.
    #[serde(rename = "accounts:write")]
    AccountsWrite,
    #[serde(rename = "settings:read")]
    SettingsRead,
    #[serde(rename = "settings:write")]
    SettingsWrite,
    #[serde(rename = "themes")]
    Themes,
    /// Manage launcher plugins. Never granted to plugins.
    #[serde(rename = "plugins:manage")]
    PluginsManage,
    /// Open files, read arbitrary paths, maintenance. Never granted to plugins.
    #[serde(rename = "system")]
    System,
}

impl Scope {
    /// Scopes a plugin can never obtain, whatever its manifest says.
    pub fn plugin_forbidden(self) -> bool {
        matches!(self, Scope::AccountsWrite | Scope::PluginsManage | Scope::System)
    }

    pub fn as_str(self) -> String {
        serde_json::to_value(self).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
    }
}

/// Use as the parameter type of methods that take nothing.
#[derive(Debug, Default, Deserialize, Serialize, JsonSchema)]
pub struct NoParams {}

/// Use as the result type of methods that return nothing interesting.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
pub struct Ok_ {
    pub ok: bool,
}

impl Ok_ {
    #[allow(non_upper_case_globals)]
    pub const Yes: Ok_ = Ok_ { ok: true };
}

type Fut = Pin<Box<dyn Future<Output = Result<String>> + Send>>;
type Handler = Arc<dyn Fn(Ctx, Value) -> Fut + Send + Sync>;
type SchemaFn = fn(&mut SchemaGenerator) -> Schema;

pub struct Method {
    pub name: &'static str,
    pub doc: &'static str,
    pub scope: Scope,
    /// Deletes or overwrites user data that is not trivially recoverable.
    pub destructive: bool,
    /// Returns a `TaskInfo` and keeps working in the background.
    pub task: bool,
    params: SchemaFn,
    result: SchemaFn,
    params_ref: SchemaFn,
    result_ref: SchemaFn,
    yields_ref: Option<SchemaFn>,
    handler: Handler,
}

impl Method {
    /// Declare what the task leaves in `TaskInfo::result`, so that clients get a type for it.
    pub fn yields<T: JsonSchema>(&mut self) -> &mut Self {
        self.yields_ref = Some(|g| g.subschema_for::<T>());
        self
    }

    pub fn destructive(&mut self) -> &mut Self {
        self.destructive = true;
        self
    }

    pub fn params_schema(&self) -> Value {
        standalone(self.params)
    }

    pub fn result_schema(&self) -> Value {
        standalone(self.result)
    }
}

fn standalone(f: SchemaFn) -> Value {
    let mut g = schemars::generate::SchemaSettings::draft2020_12().into_generator();
    let mut schema = f(&mut g);
    let defs = g.take_definitions(true);
    if !defs.is_empty() {
        schema.insert("$defs".into(), Value::Object(defs));
    }
    schema.to_value()
}

#[derive(Default)]
pub struct Registry {
    methods: BTreeMap<&'static str, Method>,
}

impl Registry {
    /// Register `namespace.verb`. Panics on duplicates, which a unit test in `pumice-core` catches.
    pub fn add<P, R, F, Fu>(&mut self, name: &'static str, scope: Scope, doc: &'static str, f: F) -> &mut Method
    where
        P: DeserializeOwned + JsonSchema + Send + 'static,
        R: Serialize + JsonSchema + Send + 'static,
        F: Fn(Ctx, P) -> Fu + Send + Sync + 'static,
        Fu: Future<Output = Result<R>> + Send + 'static,
    {
        let f = Arc::new(f);
        let handler: Handler = Arc::new(move |ctx, params| {
            let f = f.clone();
            Box::pin(async move {
                let params = if params.is_null() { Value::Object(Default::default()) } else { params };
                let p: P = serde_json::from_value(params)
                    .map_err(|e| Error::invalid(format!("Invalid parameters for {name}: {e}")))?;
                let r = f(ctx, p).await?;
                Ok(serde_json::to_string(&r)?)
            })
        });
        let task = R::schema_name() == "TaskInfo";
        let previous = self.methods.insert(
            name,
            Method {
                name,
                doc,
                scope,
                destructive: false,
                task,
                params: |g| P::json_schema(g),
                result: |g| R::json_schema(g),
                params_ref: |g| g.subschema_for::<P>(),
                result_ref: |g| g.subschema_for::<R>(),
                yields_ref: None,
                handler,
            },
        );
        assert!(previous.is_none(), "method {name} registered twice");
        self.methods.get_mut(name).expect("just inserted")
    }

    pub fn get(&self, name: &str) -> Option<&Method> {
        self.methods.get(name)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Method> {
        self.methods.values()
    }

    /// One document with every method and every shared type. `scripts/gen-api.mjs` turns it into
    /// the TypeScript client, and `docs/api.md` is rendered from it.
    pub fn export(&self) -> Value {
        let mut g = schemars::generate::SchemaSettings::draft2020_12().into_generator();
        let mut methods = serde_json::Map::new();
        for m in self.methods.values() {
            methods.insert(
                m.name.into(),
                serde_json::json!({
                    "doc": m.doc,
                    "scope": m.scope,
                    "destructive": m.destructive,
                    "task": m.task,
                    "params": (m.params_ref)(&mut g),
                    "result": (m.result_ref)(&mut g),
                    "yields": m.yields_ref.map(|f| f(&mut g)),
                }),
            );
        }
        // The event payload is part of the contract too.
        let event = g.subschema_for::<crate::events::Event>();
        serde_json::json!({
            "version": crate::VERSION,
            "methods": methods,
            "event": event,
            "$defs": g.take_definitions(true),
        })
    }

    /// Call a method and get its JSON text. This is the hot path of the UI, so the result is
    /// serialised exactly once.
    pub async fn call_raw(&self, ctx: &Ctx, name: &str, params: Value) -> Result<String> {
        let m = self
            .methods
            .get(name)
            .ok_or_else(|| Error::not_found(format!("Unknown method {name}")).hint("Run `pumice api list`."))?;
        (m.handler)(ctx.clone(), params).await
    }

    pub async fn call(&self, ctx: &Ctx, name: &str, params: Value) -> Result<Value> {
        Ok(serde_json::from_str(&self.call_raw(ctx, name, params).await?)?)
    }
}
