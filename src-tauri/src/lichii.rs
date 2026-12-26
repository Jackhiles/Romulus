//! Installing Lichii, the Switch 2 emulator (see `launcher::lichii`): its status, the
//! latest release, the install, and its keys and firmware. Desktop only: on Android the
//! player uses their own emulator app.

use crate::games::{home, retrodeck};
use crate::state::AppState;
use launcher::lichii;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, State};

type Res<T> = Result<T, String>;

static INSTALLING: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
pub struct LichiiStatus {
    /// Romulus can install Lichii here (Linux on x86-64, with a ROMs folder).
    supported: bool,
    present: bool,
    version: Option<String>,
    /// `prod.keys` is in Lichii's keys folder.
    keys: bool,
    firmware: bool,
    installing: bool,
}

/// Where Romulus installs emulators of its own.
pub fn emulators(state: &AppState) -> PathBuf {
    state.paths.data_dir.join("emulators")
}

/// Player 1 on the Deck's controller, unless Lichii has one set up.
pub fn deck_controls(state: &AppState) {
    let backups = state.paths.data_dir.join("backups/lichii");
    if let Err(e) = lichii::set_deck_controls(&home(), &backups) {
        tracing::warn!("could not set Lichii's controls: {e}");
    }
}

/// What is installed, read from disk (no network).
#[tauri::command]
pub fn lichii_status(state: State<'_, AppState>) -> LichiiStatus {
    let s = lichii::status(&emulators(&state));
    let files = launcher::switch::Eden::lichii(&home());
    LichiiStatus {
        supported: lichii::supported() && retrodeck(&state).is_some(),
        present: s.present,
        version: s.installed.map(|i| i.version),
        keys: launcher::switch::has_keys(&files),
        firmware: files.has_firmware(),
        installing: INSTALLING.load(Ordering::Relaxed),
    }
}

async fn latest(state: &AppState) -> Res<lichii::Release> {
    let net = |e: reqwest::Error| format!("could not reach Lichii's releases: {e}");
    let json = state
        .http
        .get(lichii::LATEST_URL)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(net)?
        .text()
        .await
        .map_err(net)?;
    lichii::pick_release(&json).map_err(|e| e.to_string())
}

/// Lichii's newest stable version.
#[tauri::command]
pub async fn lichii_latest(state: State<'_, AppState>) -> Res<String> {
    Ok(latest(&state).await?.version)
}

struct Busy;
impl Drop for Busy {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::Relaxed);
    }
}

/// Download and install the newest Lichii, and give it keys and firmware. Progress arrives
/// as `lichii-progress` events (`{stage, done?, total?}`). Returns the installed version.
#[tauri::command]
pub async fn install_lichii(app: AppHandle, state: State<'_, AppState>) -> Res<String> {
    if !lichii::supported() {
        return Err("Romulus can install Lichii on a Steam Deck or Linux PC only".into());
    }
    if state.playing.load(Ordering::SeqCst) {
        return Err("close the running game first".into());
    }
    if INSTALLING.swap(true, Ordering::Relaxed) {
        return Err("Lichii is already being installed".into());
    }
    let _busy = Busy;
    let release = latest(&state).await?;
    let installed = lichii::install(&state.http, &emulators(&state), &release, |p| {
        let _ = app.emit("lichii-progress", &p);
    })
    .await
    .map_err(|e| e.to_string())?;
    if launcher::eden::is_steam_deck() {
        deck_controls(&state);
    }
    // Best effort: tried again when a game starts.
    if let Err(e) = crate::bios::ensure_switch_2(&state).await {
        tracing::warn!("could not get keys and firmware for Lichii: {e}");
    }
    Ok(installed.version)
}

/// Get the keys and firmware Lichii lacks, from Eden or RomM. Returns how many files were
/// placed.
#[tauri::command]
pub async fn lichii_files(state: State<'_, AppState>) -> Res<u32> {
    crate::bios::ensure_switch_2(&state).await
}
