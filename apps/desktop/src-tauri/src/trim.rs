//! Memory of the web view while nobody looks at it.
//!
//! The page and its pictures are most of what Pumice needs. With the window in front they stay in
//! memory, so that nothing has to be decoded twice. A while after people turn to something else the
//! web view is asked to give back what it can rebuild, and in a minimised window it also drops
//! everything that was drawn. Scripts go on, so downloads and games are up to date on return.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Manager, WebviewWindow, WindowEvent};

/// Long enough to look something up and come back without noticing anything.
const AWAY: Duration = Duration::from_secs(12);

#[derive(Default)]
pub struct Watch {
    /// Counts the changes, so that only the last one acts.
    turn: AtomicU32,
    /// The page of a minimised window is hidden.
    hidden: AtomicBool,
}

pub fn follow(app: &AppHandle, e: &WindowEvent) {
    let watch = app.state::<Watch>();
    match e {
        WindowEvent::Focused(true) => {
            watch.turn.fetch_add(1, Ordering::Relaxed);
            back(app);
        }
        // Restored without focus, by the taskbar for example.
        WindowEvent::Resized(s) if s.width > 0 && watch.hidden.load(Ordering::Relaxed) => back(app),
        WindowEvent::Focused(false) => {
            let turn = watch.turn.fetch_add(1, Ordering::Relaxed) + 1;
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(AWAY).await;
                let watch = app.state::<Watch>();
                let Some(w) = app.get_webview_window("main") else { return };
                if watch.turn.load(Ordering::Relaxed) != turn {
                    return;
                }
                let gone = w.is_minimized().unwrap_or(false);
                watch.hidden.store(gone, Ordering::Relaxed);
                set(&w, false, !gone);
            });
        }
        _ => {}
    }
}

/// Tidy up while the window stays in front: what earlier pages left behind goes, and the next click
/// is as fast as always.
pub fn rest(app: &AppHandle) {
    let watch = app.state::<Watch>();
    let turn = watch.turn.load(Ordering::Relaxed);
    let Some(w) = app.get_webview_window("main") else { return };
    if watch.hidden.load(Ordering::Relaxed) || !w.is_focused().unwrap_or(false) {
        return;
    }
    set(&w, false, true);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        // Unless something else decided meanwhile.
        if app.state::<Watch>().turn.load(Ordering::Relaxed) == turn {
            back(&app);
        }
    });
}

fn back(app: &AppHandle) {
    app.state::<Watch>().hidden.store(false, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window("main") {
        set(&w, true, true);
    }
}

#[cfg(windows)]
fn set(w: &WebviewWindow, all: bool, visible: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW as LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL as NORMAL, ICoreWebView2_19,
    };
    use windows_core::Interface;
    let _ = w.with_webview(move |v| {
        let c = v.controller();
        // SAFETY: calls into the web view on the thread that owns it. An old web view lacks the
        // second interface; the cast fails there and it keeps its memory.
        let r = unsafe {
            c.SetIsVisible(visible)
                .and_then(|()| c.CoreWebView2()?.cast::<ICoreWebView2_19>()?.SetMemoryUsageTargetLevel(if all { NORMAL } else { LOW }))
        };
        if let Err(e) = r {
            tracing::debug!("the web view kept its memory: {e}");
        }
    });
}

/// WebKit looks after itself, and has no switch for this.
#[cfg(not(windows))]
fn set(_: &WebviewWindow, _: bool, _: bool) {}
