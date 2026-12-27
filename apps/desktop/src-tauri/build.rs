fn main() {
    // Declaring the commands puts them under the capability system: a webview that is not listed
    // in capabilities/main.json cannot call them, not even from a local origin.
    let attributes = tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
        "rpc",
        "subscribe",
        "ui_ready",
        "ui_rest",
        "open_url",
        "quit_choice",
        "tray_words",
        "update_check",
        "update_install",
    ]));
    tauri_build::try_build(attributes).expect("the Tauri configuration is valid");
}
