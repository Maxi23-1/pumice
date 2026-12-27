//! Desktop shell. It owns the window, the tray and hibernation; everything else lives in
//! `pumice-core` and is reached through one command, `rpc`.

mod commands;
mod events;
mod leave;
mod scheme;
mod updates;
mod window;

use pumice_core::Pumice;
use pumice_core::base::paths::Paths;
use std::time::Instant;
use tauri::{Manager, RunEvent};
use window::Shell;

pub fn run() {
    let started = Instant::now();
    let paths = Paths::resolve(None);
    pumice_core::init_logging(Some(&paths));

    let pumice = match Pumice::open(paths) {
        Ok(p) => p,
        Err(e) => {
            // Nothing works without a data folder, and there is no window yet to say so.
            tracing::error!("cannot open the data folder: {e}");
            std::process::exit(e.code.exit_code());
        }
    };

    let app = tauri::Builder::default()
        // Must be the first plugin: a second launch hands over its arguments and exits.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            let link = args.iter().find(|a| a.starts_with("pumice://")).cloned();
            window::wake(app, link.as_deref().and_then(window::route_of_link));
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_window_state::Builder::new()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::POSITION
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED,
                )
                .build(),
        )
        .register_asynchronous_uri_scheme_protocol("pumice-asset", scheme::handle)
        .manage(pumice)
        .manage(Shell::new(started))
        .invoke_handler(tauri::generate_handler![
            commands::rpc,
            commands::subscribe,
            commands::ui_ready,
            commands::open_url,
            updates::update_check,
            updates::update_install,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let link = std::env::args().find(|a| a.starts_with("pumice://"));
            window::open(&handle, link.as_deref().and_then(window::route_of_link))?;
            // The core starts while the webview loads; the two do not wait for each other.
            tauri::async_runtime::spawn(async move {
                handle.state::<Pumice>().init();
                window::follow_games(handle).await;
            });
            #[cfg(any(windows, target_os = "linux"))]
            {
                use tauri_plugin_deep_link::DeepLinkExt;
                // Portable copies are not registered by an installer.
                let _ = app.deep_link().register_all();
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the Tauri application starts");

    app.run(|app, event| match event {
        RunEvent::ExitRequested { api, code, .. } => {
            // The last window closing is not the end while hibernating or living in the tray.
            let stays = code.is_none() && app.state::<Shell>().stays_alive(app);
            if stays || leave::requested(app, code) {
                api.prevent_exit();
            }
        }
        // Usually there is nothing left to do. A restart comes here directly.
        RunEvent::Exit => tauri::async_runtime::block_on(leave::last_words(app)),
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => window::wake(app, None),
        _ => {}
    });
}
