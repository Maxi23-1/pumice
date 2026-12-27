//! Self-update from GitHub Releases, signed. Nothing is downloaded without a click.

use pumice_core::base::{Error, Result};
use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    notes: String,
    date: Option<String>,
}

fn updater(app: &AppHandle) -> Result<tauri_plugin_updater::Updater> {
    app.updater().map_err(|e| Error::unsupported(e.to_string()))
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Option<UpdateInfo>> {
    let found = updater(&app)?.check().await.map_err(|e| Error::network(e.to_string()))?;
    Ok(found.map(|u| UpdateInfo {
        version: u.version.clone(),
        notes: u.body.clone().unwrap_or_default(),
        date: u.date.map(|d| d.to_string()),
    }))
}

#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<()> {
    let u = updater(&app)?
        .check()
        .await
        .map_err(|e| Error::network(e.to_string()))?
        .ok_or_else(|| Error::not_found("There is no update"))?;
    u.download_and_install(|_, _| {}, || {}).await.map_err(|e| Error::external(e.to_string()))?;
    app.restart();
}
