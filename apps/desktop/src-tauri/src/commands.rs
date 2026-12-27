//! The few commands the webview can call. `rpc` is the door to everything else.

use crate::events;
use crate::window::{self, Shell, TrayWords};
use pumice_core::Pumice;
use pumice_core::base::events::Event;
use pumice_core::base::{Error, Result};
use pumice_core::hosting::quitting::{self, WhenQuitting};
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
pub fn ui_ready(app: AppHandle, shell: State<'_, Shell>, marks: std::collections::BTreeMap<String, f64>) -> u64 {
    crate::marks::add_page(marks);
    shell.show(&app)
}

/// Nobody has touched the window for a while.
#[tauri::command]
pub fn ui_rest(app: AppHandle) {
    crate::trim::rest(&app);
}

/// Answer of the user to the question what to do with running servers. Returns false when there is
/// no tray to go to, and the window was only minimised.
#[tauri::command]
pub fn quit_choice(app: AppHandle, pumice: State<'_, Pumice>, choice: WhenQuitting, remember: bool) -> Result<bool> {
    if remember {
        quitting::set_choice(&pumice.ctx, choice)?;
    }
    match choice {
        WhenQuitting::Ask => Ok(true),
        WhenQuitting::Background => Ok(window::go_background(&app)),
        WhenQuitting::Stop => {
            app.exit(0);
            Ok(true)
        }
    }
}

/// Words for the tray in the language of the interface, which may be gone when they are needed.
#[tauri::command]
pub fn tray_words(app: AppHandle, words: TrayWords) {
    window::set_words(&app, words);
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
