//! Self-update from GitHub Releases, signed. Nothing is downloaded without a click.

use pumice_core::Pumice;
use pumice_core::base::{Error, Result};
#[cfg(windows)]
use pumice_core::base::{fsx, zipx};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::UpdaterExt;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    notes: String,
    date: Option<String>,
    /// Packages of the system, such as a `.deb`, are updated by installing the new one.
    can_install: bool,
}

/// The program in the portable download.
#[cfg(windows)]
const PORTABLE: &str = "Pumice-Portable.exe";

/// On Linux a portable copy is an AppImage, which is updated like any other.
fn unpacked(app: &AppHandle) -> bool {
    cfg!(windows) && app.state::<Pumice>().ctx.paths.is_portable()
}

fn updater(app: &AppHandle) -> Result<tauri_plugin_updater::Updater> {
    let mut b = app.updater_builder();
    if unpacked(app) {
        b = b.target(format!("windows-{}-portable", std::env::consts::ARCH));
    }
    b.build().map_err(|e| Error::unsupported(e.to_string()))
}

/// The signature was checked with the download.
#[cfg(windows)]
async fn replace_portable(app: &AppHandle, file: Vec<u8>) -> Result<()> {
    let tmp = app.state::<Pumice>().ctx.paths.tmp().join("update");
    fsx::blocking(move || {
        let _ = std::fs::remove_dir_all(&tmp);
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file))?;
        let files = zipx::extract_prefix(&mut zip, "Pumice/", &tmp, |f| !f.starts_with("data/"))?;
        if !files.iter().any(|f| f == PORTABLE) {
            return Err(Error::corrupt("The download holds no program"));
        }
        crate::portable::replace(&tmp, &files, PORTABLE, &std::env::current_exe()?)?;
        let _ = std::fs::remove_dir_all(&tmp);
        Ok(())
    })
    .await
}

/// `auto` is the check on its own, which happens once per start: later ones find nothing.
#[tauri::command]
pub async fn update_check(app: AppHandle, auto: bool) -> Result<Option<UpdateInfo>> {
    static LOOKED: AtomicBool = AtomicBool::new(false);
    if auto && LOOKED.swap(true, Ordering::Relaxed) {
        return Ok(None);
    }
    let found = updater(&app)?.check().await.map_err(|e| Error::network(e.to_string()))?;
    Ok(found.map(|u| UpdateInfo {
        version: u.version.clone(),
        notes: u.body.clone().unwrap_or_default(),
        date: u.date.map(|d| d.to_string()),
        can_install: !cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some(),
    }))
}

#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<()> {
    let u =
        updater(&app)?.check().await.map_err(|e| Error::network(e.to_string()))?.ok_or_else(|| Error::not_found("There is no update"))?;
    let file = u.download(|_, _| {}, || {}).await.map_err(|e| Error::external(e.to_string()))?;
    // On Windows the installer ends this process without asking, so the work has to be done by then.
    app.state::<Pumice>().shutdown().await;
    #[cfg(windows)]
    if unpacked(&app) {
        replace_portable(&app, file).await?;
        app.restart();
    }
    u.install(file).map_err(|e| Error::external(e.to_string()))?;
    app.restart();
}
