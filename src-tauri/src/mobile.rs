//! Android: where games go, storage access, playing and updating.
//!
//! Games are downloaded into a shared `ROMs` folder with ES-DE's system folder names
//! (`ROMs/snes`, `ROMs/psx`, ...), the layout ES-DE for Android uses, so emulators and
//! ES-DE find them. Playing hands the file to an emulator the user picks. Save states,
//! game music and the Steam features are desktop only.
//!
//! The commands exist on every platform so the UI can ask; off Android they report
//! `android: false`.

use crate::state::{AppState, lock};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};

/// Folder name for games in shared storage (ES-DE's default on Android).
pub const ROMS_FOLDER: &str = "ROMs";

/// Shared storage roots: internal storage first, then SD cards and USB drives
/// (`/storage/XXXX-XXXX`).
pub fn storage_roots(internal: &Path, storage: &Path) -> Vec<PathBuf> {
    let mut roots = vec![internal.to_path_buf()];
    if let Ok(rd) = std::fs::read_dir(storage) {
        let mut extra: Vec<PathBuf> = rd
            .filter_map(|e| e.ok())
            .filter(|e| {
                let n = e.file_name();
                let n = n.to_string_lossy();
                n != "emulated" && n != "self" && !n.starts_with('.')
            })
            .map(|e| e.path())
            .filter(|p| p.is_dir() && p.as_path() != internal)
            .collect();
        extra.sort();
        roots.extend(extra);
    }
    roots
}

/// Internal shared storage, normally `/storage/emulated/0`.
pub fn internal_storage() -> PathBuf {
    std::env::var_os("EXTERNAL_STORAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from("/storage/emulated/0"))
}

/// Where emulators' shared folders can be: internal storage, then cards.
pub fn shared_storage() -> Vec<PathBuf> {
    storage_roots(&internal_storage(), Path::new("/storage"))
}

/// The folders games can go in: `ROMs` on each storage root.
pub fn roms_candidates() -> Vec<PathBuf> {
    shared_storage()
        .into_iter()
        .map(|r| r.join(ROMS_FOLDER))
        .collect()
}

/// The ROMs folder in use: the one picked in Settings, else `ROMs` in internal storage.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn roms_dir(state: &AppState) -> PathBuf {
    lock(&state.config)
        .retrodeck_roms
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| internal_storage().join(ROMS_FOLDER))
}

/// Settings that can't apply on Android.
#[cfg(target_os = "android")]
pub fn adjust_config(c: &mut crate::config::Config) {
    // No native controller reading: the web view's Gamepad API is the input.
    c.web_gamepad = true;
    // Off in every config from before Android could sync saves, not by choice.
    if !c.android_save_sync {
        c.android_save_sync = true;
        c.save_sync = true;
    }
    // Save states only load in the emulator version that made them; not on Android yet.
    c.state_sync = false;
    c.music = false;
}

#[derive(Serialize)]
pub struct StorageInfo {
    /// Running on Android (otherwise the rest is empty).
    android: bool,
    /// Romulus may write to shared storage.
    granted: bool,
    /// The ROMs folder in use.
    roms: Option<String>,
    /// Folders that can be picked.
    choices: Vec<String>,
}

#[tauri::command]
pub fn storage_access(app: AppHandle, state: State<'_, AppState>) -> StorageInfo {
    if cfg!(windows) {
        let show = |p: PathBuf| p.to_string_lossy().into_owned();
        return StorageInfo {
            android: false,
            granted: true,
            roms: crate::games::retrodeck(&state).map(|r| show(r.roms)),
            choices: crate::pc::choices().into_iter().map(show).collect(),
        };
    }
    if !cfg!(target_os = "android") {
        return StorageInfo {
            android: false,
            granted: true,
            roms: None,
            choices: vec![],
        };
    }
    let granted = match storage_granted(&app) {
        Ok(g) => g,
        Err(e) => {
            tracing::warn!("could not check storage access: {e}");
            false
        }
    };
    StorageInfo {
        android: true,
        granted,
        roms: Some(roms_dir(&state).to_string_lossy().into_owned()),
        choices: roms_candidates()
            .into_iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    }
}

#[tauri::command]
pub fn request_storage_access(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        tauri_plugin_android_host::request_storage_access(&app).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        Err("only needed on Android".into())
    }
}

/// Use `path` (one of [`StorageInfo::choices`]) for new downloads.
#[tauri::command]
pub fn set_roms_folder(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    if cfg!(windows) {
        if !crate::pc::choices().contains(&p) {
            return Err("not a folder Romulus can use".into());
        }
        lock(&state.config).retrodeck_roms = Some(path);
        state.save_config();
        return Ok(());
    }
    if !cfg!(target_os = "android") {
        return Err("only used on Android and Windows".into());
    }
    if !roms_candidates().contains(&p) {
        return Err("not a folder Romulus can use".into());
    }
    let default = internal_storage().join(ROMS_FOLDER);
    lock(&state.config).retrodeck_roms = (p != default).then_some(path);
    state.save_config();
    Ok(())
}

#[cfg(target_os = "android")]
fn storage_granted(app: &AppHandle) -> Result<bool, String> {
    tauri_plugin_android_host::storage_access(app)
        .map(|s| s.granted)
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
fn storage_granted(_app: &AppHandle) -> Result<bool, String> {
    Ok(true)
}

/// Open a downloaded game in an emulator (Android only).
pub fn open_game(app: &AppHandle, launch: &Path) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        let mime = match launch
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            // Disc playlists and cue sheets are text; emulators register for them by
            // extension, so a generic type lets the chooser list them.
            Some("m3u" | "cue" | "gdi") => Some("application/octet-stream"),
            _ => None,
        };
        tauri_plugin_android_host::open_file(app, &launch.to_string_lossy(), mime)
            .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (app, launch);
        Err("only used on Android".into())
    }
}

/// Hand a downloaded APK to Android's installer.
#[cfg(target_os = "android")]
pub fn install_apk(app: &AppHandle, apk: &Path) -> Result<bool, String> {
    tauri_plugin_android_host::install_apk(app, &apk.to_string_lossy())
        .map(|r| r.needs_permission)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_roots_list_internal_then_cards() {
        let dir = tempfile::tempdir().unwrap();
        let storage = dir.path();
        for d in ["emulated/0", "self/primary", "1234-ABCD", "0000-1111"] {
            std::fs::create_dir_all(storage.join(d)).unwrap();
        }
        std::fs::write(storage.join("not-a-dir"), b"").unwrap();
        let internal = storage.join("emulated/0");
        assert_eq!(
            storage_roots(&internal, storage),
            vec![
                internal.clone(),
                storage.join("0000-1111"),
                storage.join("1234-ABCD")
            ]
        );
        // No /storage at all: internal storage only.
        assert_eq!(
            storage_roots(&internal, &storage.join("missing")),
            vec![internal]
        );
    }
}
