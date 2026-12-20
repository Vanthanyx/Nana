use crate::manifest::{client, is_pack_path, FileEntry, Manifest};
use crate::servers;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};

const STATE_FILE: &str = "nana.json";

#[derive(Serialize, Deserialize, Default)]
pub struct State {
    pub folder: Option<PathBuf>,
    pub version: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Clone, Serialize)]
struct Progress<'a> {
    file: &'a str,
    stage: &'static str,
    done: u64,
    total: u64,
}

fn state_path(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|d| d.join(STATE_FILE))
        .map_err(|_| "Couldn't find the AppData folder.".into())
}

pub fn load_state(app: &AppHandle) -> State {
    state_path(app)
        .ok()
        .and_then(|p| fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_state(app: &AppHandle, state: &State) -> Result<(), String> {
    let path = state_path(app)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_err)?;
    }
    let json = serde_json::to_vec_pretty(state).map_err(|e| e.to_string())?;
    write_atomic(&path, &json)
}

#[tauri::command]
pub async fn reset_data(window: tauri::WebviewWindow) -> Result<(), String> {
    let _busy = Busy::take()?;
    let state = state_path(window.app_handle())?;
    window
        .clear_all_browsing_data()
        .map_err(|_| "Couldn't clear Nana's cache.")?;
    for path in [with_suffix(&state, ".tmp"), state] {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(io_err(e)),
        }
    }
    Ok(())
}

pub fn default_minecraft_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("APPDATA")?).join(".minecraft");
    dir.is_dir().then_some(dir)
}

pub fn set_folder(app: &AppHandle, folder: PathBuf) -> Result<(), String> {
    let _busy = Busy::take()?;
    let mut state = load_state(app);
    if state.folder.as_deref() != Some(folder.as_path()) {
        state = State {
            folder: Some(folder),
            ..State::default()
        };
    }
    save_state(app, &state)
}

pub async fn sync(app: &AppHandle, manifest: &Manifest) -> Result<(), String> {
    let _busy = Busy::take()?;
    let mut state = load_state(app);
    let dir = state
        .folder
        .clone()
        .ok_or("Choose your Minecraft folder first.")?;
    if !dir.is_dir() {
        return Err("Your Minecraft folder is missing. Choose it again.".into());
    }

    let wanted: HashSet<String> = manifest
        .files
        .iter()
        .map(|f| f.path.to_ascii_lowercase())
        .collect();
    for file in &manifest.files {
        if !state
            .files
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&file.path))
        {
            state.files.push(file.path.clone());
        }
    }
    save_state(app, &state)?;

    let mut todo = Vec::new();
    for file in &manifest.files {
        emit(app, "checking", &file.path, 0, 0);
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
    for file in todo {
        emit(app, "downloading", &file.path, done, total);
        download(app, &dir, file, &mut done, total).await?;
    }

    for old in &state.files {
        if wanted.contains(&old.to_ascii_lowercase()) || !is_pack_path(old) {
            continue;
        }
        emit(app, "removing", old, 0, 0);
        match fs::remove_file(dir.join(old)) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => {
                return Err(format!(
                    "Couldn't remove {old} (is Minecraft running?): {e}"
                ))
            }
        }
    }

    if let Some(server) = &manifest.server {
        emit(app, "server", "", 0, 0);
        let _ = servers::ensure(&dir, &server.name, &server.address);
    }

    emit(app, "saving", "", 0, 0);
    state.version = Some(manifest.version.clone());
    state.files = manifest.files.iter().map(|f| f.path.clone()).collect();
    save_state(app, &state)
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
    let part = with_suffix(&dest, ".part");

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
            emit(app, "downloading", &file.path, *done, total);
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
            "Couldn't replace {} (is Minecraft running?): {e}",
            file.path
        )
    })?;
    emit(app, "downloading", &file.path, *done, total);
    Ok(())
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = with_suffix(path, ".tmp");
    fs::write(&tmp, bytes).map_err(io_err)?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io_err(e)
    })
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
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

fn emit(app: &AppHandle, stage: &'static str, file: &str, done: u64, total: u64) {
    let _ = app.emit(
        "progress",
        Progress {
            stage,
            file,
            done,
            total,
        },
    );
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
