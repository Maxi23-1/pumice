//! The few commands the webview can call. `rpc` is the door to everything else.

use crate::events;
use crate::window::Shell;
use pumice_core::Pumice;
use pumice_core::base::events::Event;
use pumice_core::base::{Error, Result};
use serde_json::Value;
use tauri::ipc::{Channel, InvokeResponseBody, Response};
use tauri::{AppHandle, State};

/// Call a core method. The result is already JSON text, so it is passed through untouched
/// instead of being parsed and serialised again.
#[tauri::command]
pub async fn rpc(pumice: State<'_, Pumice>, method: String, params: Value) -> Result<Response> {
    let text = pumice.call_raw(&method, params).await?;
    Ok(Response::new(InvokeResponseBody::Json(text)))
}

/// Stream core events to the webview, in batches.
#[tauri::command]
pub fn subscribe(pumice: State<'_, Pumice>, channel: Channel<Vec<Event>>) {
    tauri::async_runtime::spawn(events::forward(pumice.ctx.events.subscribe(), channel));
}

/// The first frame is painted: show the window. Returns milliseconds since process start, the
/// number the benchmark harness records as cold start.
#[tauri::command]
pub fn ui_ready(app: AppHandle, shell: State<'_, Shell>) -> u64 {
    shell.show(&app)
}

/// Nobody has touched the window for a while.
#[tauri::command]
pub fn ui_rest(app: AppHandle) {
    crate::trim::rest(&app);
}

/// Open a web page in the default browser. Only https, so that a crafted project description can
/// not launch local programs.
#[tauri::command]
pub fn open_url(url: String) -> Result<()> {
    if !url.starts_with("https://") {
        return Err(Error::denied("Only https links can be opened"));
    }
    pumice_core::base::child::open_url(&url)
}
