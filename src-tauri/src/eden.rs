//! Installing Eden, the Switch emulator, into RetroDECK (see `launcher::eden`): its status,
//! the latest release, and the install itself. Desktop only: on Android the player uses
//! their own emulator app.

use crate::games::{home, retrodeck};
use crate::state::AppState;
use launcher::eden;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, State};

type Res<T> = Result<T, String>;

static INSTALLING: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
pub struct EdenStatus {
    /// Romulus can install Eden here (a desktop with RetroDECK).
    supported: bool,
    /// Some Eden is installed as a RetroDECK component.
    present: bool,
    /// The version Romulus installed, if it did.
    version: Option<String>,
    /// ES-DE starts Switch games with Eden.
    chosen: bool,
    /// `prod.keys` is in Eden's keys folder.
    keys: bool,
    /// Eden has firmware installed.
    firmware: bool,
    installing: bool,
}

fn gamelists(state: &AppState) -> Option<std::path::PathBuf> {
    let rd = retrodeck(state)?;
    let rd_home = rd.roms.parent()?.to_path_buf();
    Some(sync::emulator::EsDe::retrodeck(&home(), &rd_home).gamelists)
}

fn chosen(state: &AppState) -> bool {
    let Some(rd) = retrodeck(state) else {
        return false;
    };
    let Some(rd_home) = rd.roms.parent() else {
        return false;
    };
    let es = sync::emulator::EsDe::retrodeck(&home(), rd_home);
    sync::emulator::resolve(&es, launcher::switch::SYSTEM, "game.nsp")
        == Some(sync::emulator::Emulator::Eden)
}

/// What is installed, read from disk (no network).
#[tauri::command]
pub fn eden_status(state: State<'_, AppState>) -> EdenStatus {
    let supported = !cfg!(any(target_os = "android", windows)) && retrodeck(&state).is_some();
    let h = home();
    let s = eden::status(&h);
    let paths = launcher::switch::Eden::retrodeck(&h);
    EdenStatus {
        supported,
        present: s.present,
        version: s.installed.map(|i| i.version),
        chosen: supported && chosen(&state),
        keys: paths.keys.join("prod.keys").is_file(),
        firmware: paths.has_firmware(),
        installing: INSTALLING.load(Ordering::Relaxed),
    }
}

async fn latest(state: &AppState) -> Res<eden::EdenRelease> {
    let json = state
        .http
        .get(eden::RELEASES_URL)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("could not reach Eden's releases: {e}"))?
        .text()
        .await
        .map_err(|e| format!("could not reach Eden's releases: {e}"))?;
    eden::pick_release(&json, eden::variant(eden::is_steam_deck())).map_err(|e| e.to_string())
}

/// Eden's newest stable version.
#[tauri::command]
pub async fn eden_latest(state: State<'_, AppState>) -> Res<String> {
    Ok(latest(&state).await?.version)
}

struct Busy;
impl Drop for Busy {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::Relaxed);
    }
}

/// Download the newest Eden, install it into RetroDECK and make it ES-DE's Switch
/// emulator. Progress arrives as `eden-progress` events (`{stage, done?, total?}`).
/// Returns the installed version.
#[tauri::command]
pub async fn install_eden(app: AppHandle, state: State<'_, AppState>) -> Res<String> {
    if cfg!(target_os = "android") {
        return Err("Eden is installed from the Play Store on Android".into());
    }
    let gamelists = gamelists(&state).ok_or("RetroDECK was not found on this device")?;
    if INSTALLING.swap(true, Ordering::Relaxed) {
        return Err("Eden is already being installed".into());
    }
    let _busy = Busy;
    let release = latest(&state).await?;
    let installed = eden::install(&state.http, &home(), &release, |p| {
        let _ = app.emit("eden-progress", &p);
    })
    .await
    .map_err(|e| e.to_string())?;
    let backups = state.paths.data_dir.join("backups/es-de");
    eden::choose_emulator(
        &gamelists,
        launcher::switch::SYSTEM,
        eden::ES_DE_LABEL,
        &backups,
    )
    .map_err(|e| format!("Eden is installed, but ES-DE could not be set to use it: {e}"))?;
    if eden::is_steam_deck()
        && let Err(e) = eden::set_deck_controls(&home(), &state.paths.data_dir.join("backups/eden"))
    {
        tracing::warn!("could not set Eden's controls: {e}");
    }
    // Keys and firmware from RomM, when it has them (best effort).
    if let Err(e) = crate::bios::ensure_switch(&state).await {
        tracing::warn!("could not get Switch keys and firmware from RomM: {e}");
    }
    Ok(installed.version)
}

/// Make Eden ES-DE's Switch emulator (when it is installed but not chosen).
#[tauri::command]
pub fn use_eden(state: State<'_, AppState>) -> Res<()> {
    let gamelists = gamelists(&state).ok_or("RetroDECK was not found on this device")?;
    let backups = state.paths.data_dir.join("backups/es-de");
    eden::choose_emulator(
        &gamelists,
        launcher::switch::SYSTEM,
        eden::ES_DE_LABEL,
        &backups,
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}
