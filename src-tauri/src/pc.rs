//! Running on Windows: where games go and which emulators are installed. The rules are in
//! `sync::windows`; everywhere else [`places`] is None and RetroDECK is used.

use crate::games;
use crate::state::AppState;
use serde::Serialize;
use std::path::{Path, PathBuf};
use sync::windows::{PROGRAMS, Places};
use tauri::State;

fn drives() -> Vec<PathBuf> {
    if !cfg!(windows) {
        return Vec::new();
    }
    ('C'..='Z')
        .map(|c| PathBuf::from(format!("{c}:\\")))
        .filter(|d| d.is_dir())
        .collect()
}

/// The folders games can go in, the default first: EmuDeck's if it is there, else
/// `Romulus\roms` in the user's folder, or the same on another drive.
pub fn roms_choices(home: &Path, drives: &[PathBuf]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = drives
        .iter()
        .map(|d| d.join("Emulation/roms"))
        .filter(|p| p.is_dir())
        .collect();
    v.push(home.join("Romulus/roms"));
    // The first drive is Windows' own, where only administrators may add folders.
    v.extend(drives.iter().skip(1).map(|d| d.join("Romulus/roms")));
    v
}

pub fn choices() -> Vec<PathBuf> {
    roms_choices(&games::home(), &drives())
}

/// The user's folders, for finding emulators. None when not on Windows.
pub fn places(state: &AppState) -> Option<Places> {
    if !cfg!(windows) {
        return None;
    }
    let roms = games::retrodeck(state)?.roms;
    let home = games::home();
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut programs: Vec<PathBuf> = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(var)
        .collect();
    programs.dedup();
    Some(Places {
        documents: dirs::document_dir().unwrap_or_else(|| home.join("Documents")),
        roaming: dirs::config_dir().unwrap_or_else(|| home.join("AppData/Roaming")),
        local: dirs::cache_dir().unwrap_or_else(|| home.join("AppData/Local")),
        programs,
        drives: drives(),
        library: roms.parent().unwrap_or(&roms).to_path_buf(),
        home,
    })
}

#[derive(Serialize)]
pub struct Emulators {
    /// The ones found.
    found: Vec<&'static str>,
    missing: Vec<&'static str>,
    /// Where to put ones that need no installer.
    folder: String,
}

/// The emulators installed on this Windows PC; null elsewhere.
#[tauri::command]
pub async fn pc_emulators(state: State<'_, AppState>) -> Result<Option<Emulators>, String> {
    let Some(at) = places(&state) else {
        return Ok(None);
    };
    tokio::task::spawn_blocking(move || {
        let (found, missing): (Vec<_>, Vec<_>) =
            PROGRAMS.iter().partition(|p| at.find(**p).is_some());
        let names = |v: Vec<&sync::windows::Program>| v.into_iter().map(|p| p.name()).collect();
        Some(Emulators {
            found: names(found),
            missing: names(missing),
            folder: at.emulators().to_string_lossy().into_owned(),
        })
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emudecks_folder_comes_first() {
        let t = tempfile::tempdir().unwrap();
        let (home, c, d) = (t.path().join("me"), t.path().join("c"), t.path().join("d"));
        let drives = [c.clone(), d.clone()];
        assert_eq!(
            roms_choices(&home, &drives),
            [home.join("Romulus/roms"), d.join("Romulus/roms")]
        );
        std::fs::create_dir_all(d.join("Emulation/roms")).unwrap();
        assert_eq!(roms_choices(&home, &drives)[0], d.join("Emulation/roms"));
    }
}
