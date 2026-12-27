//! The window, the tray and hibernation.
//!
//! Hibernation is the reason Pumice weighs almost nothing while a game runs: the webview, which
//! is most of the launcher's memory, is destroyed when the game is up and created again when the
//! game ends or the user asks for it.

use crate::leave::Quit;
use parking_lot::Mutex;
use pumice_core::Pumice;
use pumice_core::base::events::{Event, GamePhase};
use pumice_core::base::settings::OnLaunch;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WebviewWindowBuilder, WindowEvent};

const LABEL: &str = "main";

pub struct Shell {
    started: Instant,
    shown: AtomicBool,
    hibernating: AtomicBool,
    tray: Mutex<Option<TrayIcon>>,
    pub quit: Mutex<Quit>,
}

impl Shell {
    pub fn new(started: Instant) -> Self {
        Self { started, shown: AtomicBool::new(false), hibernating: AtomicBool::new(false), tray: Mutex::new(None), quit: Mutex::default() }
    }

    pub fn stays_alive(&self, app: &AppHandle) -> bool {
        self.hibernating.load(Ordering::Relaxed) || stays_in_tray(&app.state::<Pumice>())
    }

    /// Show the window once it has something to show.
    pub fn show(&self, app: &AppHandle) -> u64 {
        let ms = self.started.elapsed().as_millis() as u64;
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.show();
            let _ = w.set_focus();
        }
        if !self.shown.swap(true, Ordering::Relaxed) {
            tracing::info!("window ready after {ms} ms");
            // The benchmark harness asks for this line and for an early exit.
            if std::env::var_os("PUMICE_BENCH_COLD_START").is_some() {
                println!("{{\"coldStartMs\":{ms}}}");
            }
        }
        ms
    }
}

/// Closing the window does not end the launcher: the user wants it that way, or friends are playing on
/// a server that would stop.
fn stays_in_tray(p: &Pumice) -> bool {
    p.ctx.settings.get().close_to_tray || p.hosts_something()
}

/// Create the window, hidden. `ui_ready` shows it; if the page never gets there, a timer does,
/// so that a broken interface is at least visible.
pub fn open(app: &AppHandle, route: Option<String>) -> tauri::Result<()> {
    let shell = app.state::<Shell>();
    let resume = shell.hibernating.swap(false, Ordering::Relaxed);
    let config = app.config().app.windows.iter().find(|w| w.label == LABEL).cloned().unwrap_or_default();
    let boot = serde_json::json!({ "route": route, "resume": resume });
    let mut builder = WebviewWindowBuilder::from_config(app, &config)?.initialization_script(format!("window.__PUMICE__={boot}"));
    if cfg!(target_os = "macos") {
        #[cfg(target_os = "macos")]
        {
            builder = builder.decorations(true).title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
        }
    } else {
        builder = builder.decorations(false);
    }
    let win = builder.build()?;
    let handle = app.clone();
    win.on_window_event(move |e| {
        crate::trim::follow(&handle, e);
        if let WindowEvent::CloseRequested { .. } = e
            && stays_in_tray(&handle.state::<Pumice>())
        {
            ensure_tray(&handle);
        }
    });
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        if let Some(w) = handle.get_webview_window(LABEL)
            && !w.is_visible().unwrap_or(true)
        {
            tracing::warn!("the interface did not report ready in time");
            let _ = w.show();
        }
    });
    Ok(())
}

/// Bring the window back, whatever state it is in.
pub fn wake(app: &AppHandle, route: Option<String>) {
    let shell = app.state::<Shell>();
    shell.quit.lock().come_back();
    if let Some(t) = shell.tray.lock().as_ref() {
        let _ = t.set_tooltip(Some("Pumice"));
    }
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        if let Some(r) = route {
            let _ = w.eval(format!("window.__PUMICE_GO__?.({})", serde_json::Value::from(r)));
        }
        return;
    }
    if let Err(e) = open(app, route) {
        tracing::error!("cannot open the window: {e}");
    }
    if !stays_in_tray(&app.state::<Pumice>()) {
        shell.tray.lock().take();
    }
}

/// Out of sight, but not gone: the tray icon says why the process still lives.
pub fn step_back(app: &AppHandle) {
    ensure_tray(app);
    if let Some(t) = app.state::<Shell>().tray.lock().as_ref() {
        let _ = t.set_tooltip(Some("Pumice is finishing its work and closes then"));
    }
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}

fn ensure_tray(app: &AppHandle) {
    let shell = app.state::<Shell>();
    let mut slot = shell.tray.lock();
    if slot.is_some() {
        return;
    }
    let build = || -> tauri::Result<TrayIcon> {
        let menu = Menu::with_items(
            app,
            &[&MenuItem::with_id(app, "open", "Pumice", true, None::<&str>)?, &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?],
        )?;
        let mut b = TrayIconBuilder::new()
            .tooltip("Pumice")
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, e| match e.id().as_ref() {
                "quit" => app.exit(0),
                _ => wake(app, None),
            })
            .on_tray_icon_event(|tray, e| {
                if let TrayIconEvent::Click { button: tauri::tray::MouseButton::Left, .. } = e {
                    wake(tray.app_handle(), None);
                }
            });
        if let Some(icon) = app.default_window_icon() {
            b = b.icon(icon.clone());
        }
        b.build(app)
    };
    match build() {
        Ok(t) => *slot = Some(t),
        // Some Linux desktops have no tray. The window still returns when the game ends.
        Err(e) => tracing::warn!("no tray icon: {e}"),
    }
}

/// React to games starting and ending, following the `onLaunch` setting.
pub async fn follow_games(app: AppHandle) {
    let mut rx = app.state::<Pumice>().ctx.events.subscribe();
    loop {
        let state = match rx.recv().await {
            Ok(Event::Game { state }) => state,
            Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
        };
        let on_launch = app.state::<Pumice>().ctx.settings.get().on_launch;
        match state.phase {
            GamePhase::Running => match on_launch {
                OnLaunch::Keep => {}
                OnLaunch::Minimize => {
                    if let Some(w) = app.get_webview_window(LABEL) {
                        let _ = w.minimize();
                    }
                }
                OnLaunch::Hibernate => hibernate(&app),
                // The game is a detached process and keeps running.
                OnLaunch::Quit => app.exit(0),
            },
            GamePhase::Exited | GamePhase::Crashed => {
                let crashed = state.phase == GamePhase::Crashed;
                if on_launch == OnLaunch::Keep && !crashed {
                    continue;
                }
                let route = crashed.then(|| format!("/instance/{}/logs?crash={}", state.instance, state.session));
                wake(&app, route);
            }
            _ => {}
        }
    }
}

fn hibernate(app: &AppHandle) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    app.state::<Shell>().hibernating.store(true, Ordering::Relaxed);
    ensure_tray(app);
    let _ = w.destroy();
}

/// Map `pumice://` links to a page. Links only navigate: whatever they propose still needs a
/// click inside the launcher.
pub fn route_of_link(link: &str) -> Option<String> {
    let rest = link.strip_prefix("pumice://")?.trim_end_matches('/');
    let (kind, value) = rest.split_once('/').unwrap_or((rest, ""));
    let safe = |s: &str| !s.is_empty() && s.len() < 8192 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.~%:=".contains(&b));
    match kind {
        "share" if safe(value) => Some(format!("/tools/import?code={value}")),
        "instance" if safe(value) => Some(format!("/instance/{value}")),
        "project" => {
            let (provider, id) = value.split_once('/')?;
            (safe(provider) && safe(id)).then(|| format!("/project/{provider}/{id}"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::route_of_link;

    #[test]
    fn links_only_reach_known_pages() {
        assert_eq!(route_of_link("pumice://share/PMC1-abc_=").as_deref(), Some("/tools/import?code=PMC1-abc_="));
        assert_eq!(route_of_link("pumice://project/modrinth/sodium/").as_deref(), Some("/project/modrinth/sodium"));
        for bad in ["pumice://", "pumice://run/calc", "pumice://share/a b", "pumice://share/<script>", "https://x"] {
            assert_eq!(route_of_link(bad), None, "{bad}");
        }
    }
}
