#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod install;
mod launch;
mod manifest;

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

#[derive(Serialize)]
struct Status {
    installed: Option<String>,
    latest: Option<String>,
}

#[tauri::command]
async fn status(app: AppHandle) -> Result<Status, String> {
    let dir = install::install_dir(&app)?;
    let installed = install::read_state(&dir).map(|s| s.version);
    let latest = manifest::fetch().await.ok().map(|m| m.version);
    Ok(Status { installed, latest })
}

#[tauri::command]
async fn sync(app: AppHandle) -> Result<String, String> {
    let dir = install::install_dir(&app)?;
    let manifest = manifest::fetch().await?;
    install::sync(&app, &dir, &manifest).await?;
    Ok(manifest.version)
}

#[tauri::command]
fn play(app: AppHandle) -> Result<(), String> {
    let dir = install::install_dir(&app)?;
    let state = install::read_state(&dir).ok_or("BananaSandwich isn't installed yet.")?;
    launch::run(&dir, &state.exe)
}

#[tauri::command]
async fn self_update(app: AppHandle) -> Result<bool, String> {
    let updater = app.updater().map_err(|e| e.to_string())?;
    let Some(update) = updater.check().await.map_err(|e| e.to_string())? else {
        return Ok(false);
    };
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    app.restart();
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![status, sync, play, self_update])
        .run(tauri::generate_context!())
        .expect("failed to start Nana");
}
