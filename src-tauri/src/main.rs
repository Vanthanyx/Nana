#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod install;
mod manifest;
mod servers;

use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewWindow};
use tauri_plugin_updater::UpdaterExt;

#[derive(Serialize)]
struct Status {
    folder: Option<String>,
    installed: Option<String>,
    latest: Option<String>,
    minecraft: Option<String>,
    fabric: Option<String>,
}

#[tauri::command]
async fn status(app: AppHandle) -> Result<Status, String> {
    let state = install::load_state(&app);
    let latest = manifest::fetch().await.ok();
    Ok(Status {
        folder: state.folder.map(|f| f.display().to_string()),
        installed: state.version,
        latest: latest.as_ref().map(|m| m.version.clone()),
        minecraft: latest.as_ref().map(|m| m.minecraft.clone()),
        fabric: latest.as_ref().map(|m| m.fabric.clone()),
    })
}

#[tauri::command]
async fn choose_folder(window: WebviewWindow) -> Result<bool, String> {
    let app = window.app_handle().clone();
    let start = install::load_state(&app)
        .folder
        .filter(|f| f.is_dir())
        .or_else(install::default_minecraft_dir);
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Choose your Minecraft folder")
            .set_parent(&window);
        if let Some(start) = start {
            dialog = dialog.set_directory(start);
        }
        dialog.pick_folder()
    })
    .await
    .map_err(|e| e.to_string())?;
    match picked {
        Some(folder) => install::set_folder(&app, folder).map(|_| true),
        None => Ok(false),
    }
}

#[tauri::command]
async fn sync(app: AppHandle) -> Result<String, String> {
    let manifest = manifest::fetch().await?;
    install::sync(&app, &manifest).await?;
    Ok(manifest.version)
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
        .invoke_handler(tauri::generate_handler![
            status,
            choose_folder,
            sync,
            install::reset_data,
            self_update
        ])
        .run(tauri::generate_context!())
        .expect("failed to start Nana");
}
