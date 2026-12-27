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
use pumice_core::hosting::quitting::{self, Hosted, WhenQuitting};
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WebviewWindowBuilder, WindowEvent};

const LABEL: &str = "main";

/// Without them the tray speaks English.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TrayWords {
    pub open: String,
    pub quit: String,
    /// Quits too, after saving.
    pub stop_and_quit: String,
    /// Holds `{name}`.
    pub stop: String,
    /// Name of a world that was shared from inside the game.
    pub world: String,
    pub finishing: String,
}

impl Default for TrayWords {
    fn default() -> Self {
        Self {
            open: "Open Pumice".into(),
            quit: "Quit".into(),
            stop_and_quit: "Stop servers and quit".into(),
            stop: "Stop {name}".into(),
            world: "Shared world".into(),
            finishing: "Pumice is finishing its work and closes then".into(),
        }
    }
}

pub struct Shell {
    started: Instant,
    shown: AtomicBool,
    hibernating: AtomicBool,
    tray: Mutex<Option<TrayIcon>>,
    words: Mutex<TrayWords>,
    pub quit: Mutex<Quit>,
}

impl Shell {
    pub fn new(started: Instant) -> Self {
        Self {
            started,
            shown: AtomicBool::new(false),
            hibernating: AtomicBool::new(false),
            tray: Mutex::new(None),
            words: Mutex::default(),
            quit: Mutex::default(),
        }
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
        #[cfg(windows)]
        crate::splash::hide();
        if !self.shown.swap(true, Ordering::Relaxed) {
            tracing::info!("window ready after {ms} ms");
            // The benchmark harness asks for this line and for an early exit.
            if crate::marks::wanted() {
                crate::marks::add("ready");
                println!("{}", serde_json::json!({ "coldStartMs": ms, "marks": crate::marks::take() }));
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
    // The page needs the settings before it can draw anything, so it does not have to ask for them.
    let settings = app.state::<Pumice>().ctx.settings.get();
    let boot = serde_json::json!({ "route": route, "resume": resume, "settings": *settings });
    let mut builder = WebviewWindowBuilder::from_config(app, &config)?.initialization_script(format!("window.__PUMICE__={boot}"));
    if cfg!(target_os = "macos") {
        #[cfg(target_os = "macos")]
        {
            builder = builder.decorations(true).title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
        }
    } else {
        builder = builder.decorations(false);
    }
    let paths = &app.state::<Pumice>().ctx.paths;
    if paths.is_portable() {
        builder = builder.data_directory(paths.root().join("webview"));
    }
    // Pasting from our own menu. Only our own page runs in this window.
    builder = builder.enable_clipboard_access();
    let win = builder.build()?;
    let handle = app.clone();
    win.on_window_event(move |e| {
        crate::trim::follow(&handle, e);
        if let WindowEvent::CloseRequested { api, .. } = e {
            let pumice = handle.state::<Pumice>();
            let in_tray = pumice.ctx.settings.get().close_to_tray;
            if !pumice.hosts_something() {
                if in_tray {
                    ensure_tray(&handle);
                }
                return;
            }
            // The answer decides whether the window goes.
            api.prevent_close();
            match quitting::choice(&pumice.ctx) {
                WhenQuitting::Background => drop(go_background(&handle)),
                WhenQuitting::Stop => handle.exit(0),
                WhenQuitting::Ask if in_tray => drop(go_background(&handle)),
                WhenQuitting::Ask => ask_about_servers(&handle),
            }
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
            #[cfg(windows)]
            crate::splash::hide();
        }
    });
    Ok(())
}

/// The page asks. If it is broken, nothing may be lost: the servers go on.
fn ask_about_servers(app: &AppHandle) {
    const ASK: &str = "window.__PUMICE_QUIT__ ? window.__PUMICE_QUIT__() : window.__TAURI_INTERNALS__.invoke('quit_choice', { choice: 'background', remember: false })";
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.unminimize();
        if w.eval(ASK).is_err() {
            go_background(app);
        }
    }
}

/// Give the memory of the window back and go on in the tray. False when there is no tray: then the
/// window is only minimised, because nothing else could bring it back.
pub fn go_background(app: &AppHandle) -> bool {
    ensure_tray(app);
    let shell = app.state::<Shell>();
    let tray = shell.tray.lock().is_some();
    let Some(w) = app.get_webview_window(LABEL) else { return tray };
    if tray {
        shell.hibernating.store(true, Ordering::Relaxed);
        let _ = w.destroy();
    } else {
        let _ = w.minimize();
    }
    tray
}

pub fn set_words(app: &AppHandle, words: TrayWords) {
    *app.state::<Shell>().words.lock() = words;
    refresh_tray(app);
}

/// Bring the window back, whatever state it is in.
pub fn wake(app: &AppHandle, route: Option<String>) {
    let shell = app.state::<Shell>();
    shell.quit.lock().come_back();
    refresh_tray(app);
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
        let _ = t.set_tooltip(Some(app.state::<Shell>().words.lock().finishing.as_str()));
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
        let hosted = quitting::hosted(&app.state::<Pumice>().ctx);
        let words = shell.words.lock().clone();
        let mut b = TrayIconBuilder::new()
            .tooltip(tooltip(&hosted, &words))
            .menu(&menu(app, &hosted, &words)?)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, e| on_menu(app, e.id().as_ref()))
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

/// `Survival · 3/20`
fn label(h: &Hosted, words: &TrayWords) -> String {
    let name = if h.server.is_some() { &h.name } else { &words.world };
    match h.max_players {
        Some(max) => format!("{name} · {}/{max}", h.players),
        None => format!("{name} · {}", h.players),
    }
}

/// Windows cuts it off after 127 characters.
fn tooltip(hosted: &[Hosted], words: &TrayWords) -> String {
    let mut out = String::from("Pumice");
    for h in hosted {
        let line = label(h, words);
        if out.encode_utf16().count() + line.encode_utf16().count() > 120 {
            out.push('…');
            break;
        }
        out.push('\n');
        out.push_str(&line);
    }
    out
}

fn menu(app: &AppHandle, hosted: &[Hosted], words: &TrayWords) -> tauri::Result<Menu<tauri::Wry>> {
    let item = |id: String, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let m = Menu::new(app)?;
    m.append(&item("open".into(), &words.open)?)?;
    if !hosted.is_empty() {
        m.append(&PredefinedMenuItem::separator(app)?)?;
    }
    for h in hosted {
        let Some(id) = &h.server else {
            m.append(&item("open".into(), &label(h, words))?)?;
            continue;
        };
        m.append(&item(format!("show:{id}"), &label(h, words))?)?;
        m.append(&item(format!("stop:{id}"), &words.stop.replace("{name}", &h.name))?)?;
    }
    m.append(&PredefinedMenuItem::separator(app)?)?;
    m.append(&item("quit".into(), if hosted.is_empty() { &words.quit } else { &words.stop_and_quit })?)?;
    Ok(m)
}

fn on_menu(app: &AppHandle, id: &str) {
    if id == "quit" {
        app.exit(0);
    } else if let Some(id) = id.strip_prefix("show:") {
        wake(app, Some(format!("/servers/hosting/{id}")));
    } else if let Some(id) = id.strip_prefix("stop:") {
        let (app, id) = (app.clone(), id.to_string());
        tauri::async_runtime::spawn(async move {
            let ctx = app.state::<Pumice>().ctx.clone();
            if let Err(e) = pumice_core::hosting::process::stop(&ctx, &id).await {
                tracing::warn!("the server was not stopped from the tray: {e}");
            }
        });
    } else {
        wake(app, None);
    }
}

fn refresh_tray(app: &AppHandle) {
    let shell = app.state::<Shell>();
    let slot = shell.tray.lock();
    let Some(t) = slot.as_ref() else { return };
    let hosted = quitting::hosted(&app.state::<Pumice>().ctx);
    let words = shell.words.lock().clone();
    let _ = t.set_tooltip(Some(tooltip(&hosted, &words)));
    match menu(app, &hosted, &words) {
        Ok(m) => drop(t.set_menu(Some(m))),
        Err(e) => tracing::warn!("the tray menu was not changed: {e}"),
    }
}

/// Keep names and players in the tray up to date.
pub async fn follow_servers(app: AppHandle) {
    let mut rx = app.state::<Pumice>().ctx.events.subscribe();
    loop {
        match rx.recv().await {
            Ok(Event::HostingChanged { .. }) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
            Ok(_) => continue,
            Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
        }
        // A starting server reports many changes at once. What came meanwhile is covered by one look.
        tokio::time::sleep(Duration::from_millis(500)).await;
        rx = rx.resubscribe();
        refresh_tray(&app);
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
                // Friends on a server would be thrown out, so then only the window goes.
                OnLaunch::Quit if app.state::<Pumice>().hosts_something() => drop(go_background(&app)),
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
    use super::*;

    #[test]
    fn the_tray_names_servers() {
        let h = |name: &str| Hosted { server: Some("s".into()), name: name.into(), players: 3, max_players: Some(20) };
        let w = TrayWords::default();
        assert_eq!(tooltip(&[h("Survival")], &w), "Pumice\nSurvival · 3/20");
        let world = Hosted { server: None, name: String::new(), players: 1, max_players: None };
        assert_eq!(label(&world, &w), "Shared world · 1");
        assert!(tooltip(&vec![h("A rather long name of a server"); 9], &w).encode_utf16().count() < 128);
    }

    #[test]
    fn links_only_reach_known_pages() {
        assert_eq!(route_of_link("pumice://share/PMC1-abc_=").as_deref(), Some("/tools/import?code=PMC1-abc_="));
        assert_eq!(route_of_link("pumice://project/modrinth/sodium/").as_deref(), Some("/project/modrinth/sodium"));
        for bad in ["pumice://", "pumice://run/calc", "pumice://share/a b", "pumice://share/<script>", "https://x"] {
            assert_eq!(route_of_link(bad), None, "{bad}");
        }
    }
}
