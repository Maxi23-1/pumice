//! Desktop shell. It owns the window, the tray and hibernation; everything else lives in
//! `pumice-core` and is reached through one command, `rpc`.

mod commands;
mod events;
mod leave;
mod marks;
mod portable;
mod scheme;
mod session;
#[cfg(windows)]
mod splash;
mod trim;
mod updates;
mod window;

use pumice_core::Pumice;
use pumice_core::base::paths::Paths;
use std::time::Instant;
use tauri::{Manager, RunEvent};
use window::Shell;

/// WebKit shows an empty window when it cannot draw through the graphics card: without the OpenGL ES
/// library, which small installations leave out, and with the driver of NVIDIA. It has another way.
#[cfg(target_os = "linux")]
fn choose_renderer() {
    const OTHER: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";
    let dirs = ["/usr/lib/x86_64-linux-gnu", "/usr/lib/aarch64-linux-gnu", "/usr/lib64", "/usr/lib", "/lib64", "/lib"];
    let library = dirs.iter().any(|d| std::path::Path::new(d).join("libGLESv2.so.2").exists());
    let nvidia = std::path::Path::new("/proc/driver/nvidia/version").exists();
    if (nvidia || !library) && std::env::var_os(OTHER).is_none() {
        // SAFETY: this is the first thing the process does, so no other thread reads the environment.
        unsafe { std::env::set_var(OTHER, "1") };
    }
}

pub fn run() {
    #[cfg(target_os = "linux")]
    choose_renderer();
    let started = Instant::now();
    marks::start();
    let paths = Paths::resolve(None);
    #[cfg(windows)]
    if portable::is_loose(&paths) {
        portable::tell(
            "Unpack the whole .zip file first, then open Pumice from the new folder.\n\n\
             Primero extrae todo el archivo .zip y luego abre Pumice desde la carpeta nueva.",
        );
        return;
    }
    pumice_core::init_logging(Some(&paths));
    let mut context = tauri::generate_context!();
    marks::add("context");
    let portable = paths.is_portable();
    let mut places = tauri_plugin_window_state::Builder::new();
    if portable {
        let name = portable::identity(&context.config().identifier, &paths);
        context.config_mut().identifier = name;
        places = places.with_filename(paths.root().join("window.json").to_string_lossy());
        portable::tidy();
    }

    let pumice = match Pumice::open(paths) {
        Ok(p) => p,
        Err(e) => {
            // Nothing works without a data folder, and there is no window yet to say so.
            tracing::error!("cannot open the data folder: {e}");
            std::process::exit(e.code.exit_code());
        }
    };

    marks::add("core");
    // Read while the web view starts, which takes longer.
    let ctx = pumice.ctx.clone();
    std::thread::spawn(move || ctx.instances.list());

    let app = tauri::Builder::default()
        // Must be the first plugin: a second launch hands over its arguments and exits.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            let link = args.iter().find(|a| a.starts_with("pumice://")).cloned();
            window::wake(app, link.as_deref().and_then(window::route_of_link));
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            places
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
        .manage(trim::Watch::default())
        .invoke_handler(tauri::generate_handler![
            commands::rpc,
            commands::subscribe,
            commands::ui_ready,
            commands::ui_rest,
            commands::open_url,
            commands::quit_choice,
            commands::tray_words,
            updates::update_check,
            updates::update_install,
        ])
        .setup(move |app| {
            marks::add("setup");
            // Only now: a second start has handed over to the first one and is gone.
            #[cfg(windows)]
            splash::show();
            let handle = app.handle().clone();
            let link = std::env::args().find(|a| a.starts_with("pumice://"));
            window::open(&handle, link.as_deref().and_then(window::route_of_link))?;
            marks::add("window");
            session::watch(&handle);
            // The core starts while the webview loads; the two do not wait for each other.
            tauri::async_runtime::spawn(async move {
                handle.state::<Pumice>().init();
                marks::add("listeners");
                tauri::async_runtime::spawn(window::follow_servers(handle.clone()));
                window::follow_games(handle).await;
            });
            // Links belong to the installed copy. A portable one, or one made for tests, does not take them away.
            #[cfg(any(windows, target_os = "linux"))]
            if !portable && std::env::var_os("PUMICE_NO_LINKS").is_none() {
                use tauri_plugin_deep_link::DeepLinkExt;
                let _ = app.deep_link().register_all();
            }
            Ok(())
        })
        .build(context)
        .expect("the Tauri application starts");

    app.run(move |app, event| match event {
        RunEvent::ExitRequested { api, code, .. } => {
            // The last window closing is not the end while hibernating or living in the tray.
            let stays = code.is_none() && app.state::<Shell>().stays_alive(app);
            if stays || leave::requested(app, code) {
                api.prevent_exit();
            }
        }
        // Usually there is nothing left to do. A restart comes here directly.
        RunEvent::Exit => {
            tauri::async_runtime::block_on(leave::last_words(app));
            // The window plugin makes this folder even when its file is somewhere else. It only goes when empty.
            if portable && let Ok(d) = app.path().app_config_dir() {
                let _ = std::fs::remove_dir(d);
            }
        }
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => window::wake(app, None),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    /// A command that is missing in one of the two lists compiles, and then does nothing in the app.
    #[test]
    fn the_window_may_call_every_command() {
        let (_, rest) = include_str!("lib.rs").split_once("generate_handler![").unwrap();
        let (list, _) = rest.split_once(']').unwrap();
        for name in list.split(',').filter_map(|c| c.trim().rsplit("::").next()).filter(|c| !c.is_empty()) {
            assert!(include_str!("../build.rs").contains(&format!("\"{name}\"")), "{name} is not in build.rs");
            let allow = format!("\"allow-{}\"", name.replace('_', "-"));
            assert!(include_str!("../capabilities/main.json").contains(&allow), "{allow} is not in capabilities/main.json");
        }
    }
}
