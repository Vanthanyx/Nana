use crate::manifest::{client, FileEntry, Manifest};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};

const GAME_DIR: &str = "BananaSandwich";
const STATE_FILE: &str = "nana.json";

#[derive(Serialize, Deserialize)]
pub struct State {
    pub version: String,
    pub exe: String,
}

#[derive(Clone, Serialize)]
struct Progress {
    stage: &'static str,
    done: u64,
    total: u64,
}

pub fn install_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .local_data_dir()
        .map(|d| d.join(GAME_DIR))
        .map_err(|_| "Couldn't find the AppData folder.".into())
}

pub fn read_state(dir: &Path) -> Option<State> {
    let bytes = fs::read(dir.join(STATE_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub async fn sync(app: &AppHandle, dir: &Path, manifest: &Manifest) -> Result<(), String> {
    let _busy = Busy::take()?;
    fs::create_dir_all(dir).map_err(io_err)?;

    emit(app, "checking", 0, 0);
    let mut todo = Vec::new();
    for file in &manifest.files {
        let path = dir.join(&file.path);
        let (size, sha) = (file.size, file.sha256.clone());
        let ok = tauri::async_runtime::spawn_blocking(move || matches(&path, size, &sha))
            .await
            .unwrap_or(false);
        if !ok {
            todo.push(file);
        }
    }

    let total = todo.iter().map(|f| f.size).sum();
    let mut done = 0;
    emit(app, "downloading", 0, total);
    for file in todo {
        download(app, dir, file, &mut done, total).await?;
    }

    let state = State {
        version: manifest.version.clone(),
        exe: manifest.exe.clone(),
    };
    let json = serde_json::to_vec(&state).map_err(|e| e.to_string())?;
    fs::write(dir.join(STATE_FILE), json).map_err(io_err)
}

async fn download(
    app: &AppHandle,
    dir: &Path,
    file: &FileEntry,
    done: &mut u64,
    total: u64,
) -> Result<(), String> {
    let dest = dir.join(&file.path);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(io_err)?;
    }
    let mut part = dest.clone().into_os_string();
    part.push(".part");
    let part = PathBuf::from(part);

    let failed = || format!("Couldn't download {}. Try again.", file.path);
    let mut resp = client()
        .get(&file.url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| failed())?;

    let mut out = fs::File::create(&part).map_err(io_err)?;
    let mut hasher = Sha256::new();
    let mut written = 0u64;
    let mut last_emit = *done;
    while let Some(chunk) = resp.chunk().await.map_err(|_| failed())? {
        written += chunk.len() as u64;
        if written > file.size {
            drop(out);
            let _ = fs::remove_file(&part);
            return Err(failed());
        }
        out.write_all(&chunk).map_err(io_err)?;
        hasher.update(&chunk);
        *done += chunk.len() as u64;
        if *done - last_emit >= 1 << 20 {
            emit(app, "downloading", *done, total);
            last_emit = *done;
        }
    }
    out.flush().map_err(io_err)?;
    drop(out);

    if written != file.size || !hex(&hasher.finalize()).eq_ignore_ascii_case(&file.sha256) {
        let _ = fs::remove_file(&part);
        return Err(format!(
            "{} didn't download correctly. Try again.",
            file.path
        ));
    }
    fs::rename(&part, &dest).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!(
            "Couldn't replace {} (is the game still running?): {e}",
            file.path
        )
    })?;
    emit(app, "downloading", *done, total);
    Ok(())
}

fn matches(path: &Path, size: u64, sha256: &str) -> bool {
    fs::metadata(path).is_ok_and(|m| m.len() == size)
        && hash_file(path).is_ok_and(|h| h.eq_ignore_ascii_case(sha256))
}

fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            return Ok(hex(&hasher.finalize()));
        }
        hasher.update(&buf[..n]);
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn emit(app: &AppHandle, stage: &'static str, done: u64, total: u64) {
    let _ = app.emit("progress", Progress { stage, done, total });
}

fn io_err(e: std::io::Error) -> String {
    format!("File error: {e}")
}

struct Busy;
static BUSY: AtomicBool = AtomicBool::new(false);

impl Busy {
    fn take() -> Result<Self, String> {
        if BUSY.swap(true, Ordering::SeqCst) {
            Err("Nana is already working on it.".into())
        } else {
            Ok(Busy)
        }
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}
