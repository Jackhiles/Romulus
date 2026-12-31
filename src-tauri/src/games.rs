//! Commands for getting games onto the Deck and playing them (Phase 2). The work itself
//! is in the `launcher` crate; this wires it to the cache, the UI and the controller.

use crate::state::{AppState, lock};
use launcher::{Installed, RetroDeck};
use library_cache::{Cache, QueuedSession};
use romm_api::{Client, PlaySession};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub(crate) fn home() -> std::path::PathBuf {
    dirs::home_dir().unwrap_or_default()
}

/// Where games go. On Android: the shared ROMs folder (created when missing), when
/// Romulus has storage access.
#[cfg(target_os = "android")]
pub fn retrodeck(state: &AppState) -> Option<RetroDeck> {
    let roms = crate::mobile::roms_dir(state);
    if let Err(e) = std::fs::create_dir_all(&roms) {
        tracing::warn!("no ROMs folder at {}: {e}", roms.display());
        return None;
    }
    Some(RetroDeck {
        roms,
        bios: None,
        saves: None,
        states: None,
    })
}

/// Shown when [`retrodeck`] finds nothing.
pub const NO_LIBRARY: &str = if cfg!(target_os = "android") {
    "Romulus can't use the ROMs folder; allow storage access in Settings"
} else if cfg!(windows) {
    "Romulus can't use its games folder; choose another in Settings → Library & account"
} else {
    "RetroDECK was not found"
};

/// On Windows: the folder picked in Settings, else EmuDeck's or Romulus' own.
#[cfg(windows)]
pub fn retrodeck(state: &AppState) -> Option<RetroDeck> {
    let over = lock(&state.config).retrodeck_roms.clone();
    let roms = over
        .map(std::path::PathBuf::from)
        .or_else(|| crate::pc::choices().into_iter().next())?;
    if let Err(e) = std::fs::create_dir_all(&roms) {
        tracing::warn!("no games folder at {}: {e}", roms.display());
        return None;
    }
    Some(RetroDeck {
        roms,
        bios: None,
        saves: None,
        states: None,
    })
}

#[cfg(not(any(target_os = "android", windows)))]
pub fn retrodeck(state: &AppState) -> Option<RetroDeck> {
    let over = lock(&state.config).retrodeck_roms.clone();
    RetroDeck::detect(&home(), over.as_deref().map(std::path::Path::new))
}

pub(crate) async fn session_parts(state: &AppState) -> Res<(Client, Arc<Mutex<Cache>>)> {
    let s = state.session.read().await;
    let s = s.as_ref().ok_or("no server set")?;
    Ok((s.client.clone(), s.cache.clone()))
}

/// Is the game on this device (a finished install)?
pub(crate) fn is_installed(cache: &Mutex<Cache>, rom_id: i64) -> bool {
    record(cache, rom_id).is_some()
}

/// The game's install, when it is on this device.
pub(crate) fn record(cache: &Mutex<Cache>, rom_id: i64) -> Option<Installed> {
    let json = lock(cache).install(rom_id).ok()??;
    serde_json::from_str(&json).ok()
}

/// A RetroDECK folder Romulus can't write to.
#[derive(Serialize)]
pub struct ReadOnlyFolder {
    name: &'static str,
    path: String,
    error: String,
}

/// Folder access problems, for a message on start.
#[derive(Serialize)]
pub struct FolderAccess {
    read_only: Vec<ReadOnlyFolder>,
    /// Romulus runs as a Flatpak (so the fix is a permission for the sandbox).
    flatpak: bool,
    /// Command that gives the Flatpak access to those folders.
    fix: Option<String>,
}

/// The `flatpak override` command that lets Romulus write to `paths`.
pub fn flatpak_fix(app_id: &str, paths: &[std::path::PathBuf]) -> Option<String> {
    if paths.is_empty() {
        return None;
    }
    let mut dirs: Vec<String> = paths
        .iter()
        .map(|p| format!("--filesystem=\"{}\"", p.display()))
        .collect();
    dirs.dedup();
    Some(format!(
        "flatpak override --user {} {app_id}",
        dirs.join(" ")
    ))
}

/// Which of RetroDECK's folders (ROMs, saves, states, BIOS) Romulus can't write to.
#[tauri::command]
pub async fn folder_access(state: State<'_, AppState>) -> Res<FolderAccess> {
    let Some(rd) = retrodeck(&state) else {
        return Ok(FolderAccess {
            read_only: vec![],
            flatpak: false,
            fix: None,
        });
    };
    let bad = tokio::task::spawn_blocking(move || rd.unwritable())
        .await
        .map_err(err)?;
    for (name, path, e) in &bad {
        tracing::warn!(
            "can't write to RetroDECK's {name} folder {}: {e}",
            path.display()
        );
    }
    let flatpak = launcher::env::in_flatpak();
    let fix = if flatpak {
        let id = std::env::var("FLATPAK_ID").unwrap_or_else(|_| crate::app::APP_IDENTIFIER.into());
        let paths: Vec<_> = bad.iter().map(|(_, p, _)| p.clone()).collect();
        flatpak_fix(&id, &paths)
    } else {
        None
    };
    Ok(FolderAccess {
        read_only: bad
            .into_iter()
            .map(|(name, path, error)| ReadOnlyFolder {
                name,
                path: path.to_string_lossy().into_owned(),
                error,
            })
            .collect(),
        flatpak,
        fix,
    })
}

#[derive(Serialize)]
pub struct RetroDeckStatus {
    found: bool,
    flatpak: bool,
    roms: Option<String>,
}

#[tauri::command]
pub fn retrodeck_status(state: State<'_, AppState>) -> RetroDeckStatus {
    let rd = retrodeck(&state);
    RetroDeckStatus {
        found: rd.is_some(),
        flatpak: RetroDeck::flatpak_installed(&home()),
        roms: rd.map(|r| r.roms.to_string_lossy().into_owned()),
    }
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum InstallStatus {
    Installed {
        size_bytes: u64,
        path: String,
        /// A Windows game on installer discs that isn't installed in its prefix yet:
        /// Play runs the installer.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        setup: bool,
    },
    Downloading,
    NotInstalled,
    /// Can't be installed here; `reason` says why.
    Unavailable {
        reason: String,
    },
}

#[tauri::command]
pub async fn install_status(state: State<'_, AppState>, rom_id: i64) -> Res<InstallStatus> {
    if state
        .downloads
        .lock()
        .map(|d| d.contains_key(&rom_id))
        .unwrap_or(false)
    {
        return Ok(InstallStatus::Downloading);
    }
    let (_, cache) = session_parts(&state).await?;
    // Installed before discs came with their playlist: only the playlist is there.
    let parts = lock(&cache)
        .group_of(rom_id)
        .ok()
        .flatten()
        .map(|g| g.parts.len())
        .unwrap_or(0);
    if let Some(r) = record(&cache, rom_id).filter(|r| parts == 0 || r.files.len() > parts) {
        if r.launch.is_file() {
            let setup = !r.discs.is_empty()
                && launcher::proton::installed_exe(&prefix_for(&state, rom_id)).is_none();
            return Ok(InstallStatus::Installed {
                size_bytes: r.size_bytes,
                path: r.launch.to_string_lossy().into_owned(),
                setup,
            });
        }
        // Deleted outside Romulus (or the SD card is out).
        if retrodeck(&state).is_some() {
            let _ = lock(&cache).remove_install(rom_id);
        }
    }
    let Some(rd) = retrodeck(&state) else {
        return Ok(InstallStatus::Unavailable {
            reason: if cfg!(any(target_os = "android", windows)) {
                NO_LIBRARY.into()
            } else {
                "RetroDECK was not found (is the SD card inserted?)".into()
            },
        });
    };
    let row = lock(&cache).rom(rom_id).map_err(err)?;
    let Some((_, json)) = row else {
        return Err("unknown game".into());
    };
    Ok(match unavailable(&rd, &json) {
        Some(reason) => InstallStatus::Unavailable { reason },
        None => InstallStatus::NotInstalled,
    })
}

/// Why a game (RomM's `json` for it) can't be installed here, if it can't.
pub(crate) fn unavailable(rd: &RetroDeck, json: &serde_json::Value) -> Option<String> {
    let fs = json["platform_fs_slug"].as_str().unwrap_or_default();
    let slug = json["platform_slug"].as_str().unwrap_or_default();
    if launcher::proton::is_windows(fs, slug) {
        return windows_problem();
    }
    if !cfg!(target_os = "android") && launcher::switch::is_switch_2(fs, slug) {
        if cfg!(windows) {
            return Some("Switch 2 games aren't supported on Windows yet".into());
        }
        return (!launcher::lichii::supported())
            .then(|| "Switch 2 games need Lichii, on a Steam Deck or Linux PC".into());
    }
    // On Android and Windows the system's folder is made on the first download.
    let supported = if cfg!(windows) {
        launcher::systems::folder_where(fs, slug, sync::windows::supported).is_some()
    } else if cfg!(target_os = "android") {
        launcher::systems::folder_name(fs, slug).is_some()
    } else {
        launcher::systems::folder_for(&rd.roms, fs, slug).is_some()
    };
    (!supported).then(|| {
        let name = json["platform_display_name"].as_str().unwrap_or(fs);
        if cfg!(windows) {
            format!("Romulus knows no emulator for {name} on Windows yet")
        } else {
            format!("RetroDECK doesn't support {name}")
        }
    })
}

/// Where the BIOS files of the system in folder `system` go: RetroDECK's `bios` folder, or
/// on Windows the emulator's own.
pub(crate) fn bios_folder(state: &AppState, system: &str) -> Option<std::path::PathBuf> {
    if let Some(at) = crate::pc::places(state) {
        let system = launcher::systems::folder_where(system, system, sync::windows::supported);
        return Some(at.bios(system.as_deref().unwrap_or_default()));
    }
    let rd = retrodeck(state)?;
    Some(
        rd.bios
            .clone()
            .unwrap_or_else(|| rd.roms.parent().unwrap_or(&rd.roms).join("bios")),
    )
}

/// Where the emulators keep their settings and saves.
pub(crate) fn emulator_dirs(state: &AppState) -> Option<sync::layout::Dirs> {
    if let Some(at) = crate::pc::places(state) {
        return Some(at.dirs());
    }
    let rd = retrodeck(state)?;
    let saves = rd.saves.unwrap_or_else(|| rd.roms.with_file_name("saves"));
    Some(sync::layout::Dirs::retrodeck(&home(), saves))
}

/// Eden's keys and firmware folders.
pub(crate) fn eden(state: &AppState) -> launcher::switch::Eden {
    match crate::pc::places(state) {
        Some(at) => {
            let d = at.dirs();
            let ini = std::fs::read_to_string(&d.eden_config).unwrap_or_default();
            launcher::switch::Eden::read(&ini, &d.eden_data)
        }
        None => launcher::switch::Eden::retrodeck(&home()),
    }
}

/// Why Windows games can't run here, if they can't.
fn windows_problem() -> Option<String> {
    if cfg!(target_os = "android") {
        return Some("Windows games need Proton, on a Steam Deck or Linux PC".into());
    }
    if cfg!(windows) {
        return None;
    }
    launcher::proton::find(&home()).is_empty().then(|| {
        "Windows games need Proton: install \"Proton Experimental\" from Steam's library".into()
    })
}

/// The Proton builds Steam has, and the one Windows games use.
#[derive(Serialize)]
pub struct ProtonStatus {
    builds: Vec<String>,
    chosen: Option<String>,
}

#[tauri::command]
pub fn proton_status(state: State<'_, AppState>) -> ProtonStatus {
    let found = launcher::proton::find(&home());
    let chosen = lock(&state.config).proton.clone();
    ProtonStatus {
        chosen: launcher::proton::pick(&found, chosen.as_deref()).map(|p| p.name.clone()),
        builds: found.into_iter().map(|p| p.name).collect(),
    }
}

/// How to start a Windows game: the chosen Proton, the game's own Wine prefix (kept
/// when the game is removed: Windows games keep their saves in it).
fn prefix_for(state: &AppState, rom_id: i64) -> std::path::PathBuf {
    state.paths.data_dir.join("proton").join(rom_id.to_string())
}

/// Where a Windows game's saves can be.
fn win_game(state: &AppState, inst: &Installed) -> launcher::winsaves::WinGame {
    let prefix = prefix_for(state, inst.rom_id);
    let exe = if inst.discs.is_empty() {
        inst.launch.clone()
    } else {
        launcher::proton::installed_exe(&prefix).unwrap_or_else(|| inst.launch.clone())
    };
    launcher::winsaves::WinGame {
        exe,
        // A game that is a single file has no folder of its own.
        folder: (inst.root != inst.system_dir && inst.root.is_dir()).then(|| inst.root.clone()),
        prefix,
    }
}

/// Back up a Windows game's saves if they changed. `started`: when play began, if it just
/// ended. Ok(true) when a backup was made.
async fn backup_windows(
    state: &AppState,
    inst: &Installed,
    reason: &str,
    started: Option<std::time::SystemTime>,
) -> Res<bool> {
    let game = win_game(state, inst);
    let dir = state
        .paths
        .data_dir
        .join("backups")
        .join(inst.rom_id.to_string());
    let label = format!("{}-{reason}", sync::run::stamp());
    let made = tokio::task::spawn_blocking(move || {
        launcher::winsaves::backup(&game, &dir, &label, started)
    })
    .await
    .map_err(err)?
    .map_err(err)?;
    if let Some(d) = &made {
        tracing::info!("backed up saves of rom {} to {}", inst.rom_id, d.display());
    }
    Ok(made.is_some())
}

/// Installing a Windows game from its discs (Play, the first time).
struct DiscInstall {
    proton: launcher::proton::Proton,
    steam: std::path::PathBuf,
    prefix: std::path::PathBuf,
    setup: std::path::PathBuf,
    title: String,
}

/// `exe` with `args`, in its own folder.
fn program(exe: &std::path::Path, args: Vec<String>) -> launcher::proton::Launch {
    launcher::proton::Launch {
        program: exe.to_string_lossy().into_owned(),
        args,
        env: Vec::new(),
        dir: exe.parent().map(Into::into).unwrap_or_default(),
    }
}

/// What Play does for a Windows game: run it, or install it from its discs first.
fn windows_run(
    state: &AppState,
    cache: &Mutex<Cache>,
    inst: &Installed,
) -> Res<(Option<launcher::proton::Launch>, Option<DiscInstall>)> {
    if cfg!(windows) {
        if !inst.discs.is_empty() {
            return Err(format!(
                "This game comes on installer discs, which Romulus can't set up on Windows yet. Run {} yourself",
                inst.launch.display()
            ));
        }
        return Ok((Some(program(&inst.launch, Vec::new())), None));
    }
    let chosen = lock(&state.config).proton.clone();
    let home = home();
    let found = launcher::proton::find(&home);
    let proton = launcher::proton::pick(&found, chosen.as_deref())
        .cloned()
        .ok_or_else(|| windows_problem().unwrap_or_else(|| "Proton was not found".into()))?;
    let steam = launcher::proton::steam_root(&home).ok_or("Steam was not found")?;
    let prefix = prefix_for(state, inst.rom_id);
    let exe = if inst.discs.is_empty() {
        inst.launch.clone()
    } else if let Some(exe) = launcher::proton::installed_exe(&prefix) {
        // Games that check for their disc find it in the same drive.
        launcher::proton::link_drives(&prefix, &inst.discs).map_err(err)?;
        exe
    } else {
        let title = lock(cache)
            .rom(inst.rom_id)
            .ok()
            .flatten()
            .and_then(|(_, j)| j["name"].as_str().map(str::to_string))
            .unwrap_or_default();
        tracing::info!(
            "installing rom {} from its discs with {}",
            inst.rom_id,
            proton.name
        );
        return Ok((
            None,
            Some(DiscInstall {
                proton,
                steam,
                prefix,
                setup: inst.launch.clone(),
                title,
            }),
        ));
    };
    tracing::info!("starting {} with {}", exe.display(), proton.name);
    let mut launch = launcher::proton::command(&proton, &steam, &prefix, &exe);
    if let Some(size) = launcher::proton::screen_size(&prefix) {
        if launcher::has_gamescope() {
            launch = launcher::proton::scaled(launch, &size);
        } else {
            tracing::warn!("not scaling from {size}: gamescope is not installed");
        }
    }
    Ok((Some(launch), None))
}

/// The screen size a Windows game gets, for its menu.
#[derive(Serialize)]
pub struct WindowsScreen {
    /// `640x480`, ...; null for the display's own.
    size: Option<String>,
    sizes: &'static [&'static str],
    /// gamescope, which does the scaling, is installed.
    available: bool,
}

/// Null for anything but an installed Windows game.
#[tauri::command]
pub async fn windows_screen(state: State<'_, AppState>, rom_id: i64) -> Res<Option<WindowsScreen>> {
    let (_, cache) = session_parts(&state).await?;
    let windows = record(&cache, rom_id)
        .is_some_and(|r| launcher::proton::is_install(&r.system_dir) && r.launch.is_file());
    if cfg!(any(target_os = "android", windows)) || !windows {
        return Ok(None);
    }
    Ok(Some(WindowsScreen {
        size: launcher::proton::screen_size(&prefix_for(&state, rom_id)),
        sizes: launcher::proton::SCREEN_SIZES,
        available: tokio::task::spawn_blocking(launcher::has_gamescope)
            .await
            .map_err(err)?,
    }))
}

#[tauri::command]
pub fn set_windows_screen(
    state: State<'_, AppState>,
    rom_id: i64,
    size: Option<String>,
) -> Res<()> {
    launcher::proton::set_screen_size(&prefix_for(&state, rom_id), size.as_deref()).map_err(err)
}

#[tauri::command]
pub async fn installed_ids(state: State<'_, AppState>) -> Res<Vec<i64>> {
    let (_, cache) = session_parts(&state).await?;
    let ids = lock(&cache).installed_ids().map_err(err)?;
    Ok(ids)
}

#[derive(Serialize, Clone)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub(crate) enum DownloadEvent {
    Queued { rom_id: i64, position: usize },
    Progress { rom_id: i64, done: u64, total: u64 },
    Done { rom_id: i64 },
    Cancelled { rom_id: i64 },
    Failed { rom_id: i64, message: String },
}

/// Queue a game for download. Downloads run one at a time, in order, and continue after
/// a restart. Progress arrives as `download` events.
#[tauri::command]
pub async fn download_rom(app: AppHandle, state: State<'_, AppState>, rom_id: i64) -> Res<()> {
    retrodeck(&state).ok_or(NO_LIBRARY)?;
    let (_, cache) = session_parts(&state).await?;
    crate::ready::wanted(&cache, rom_id, true);
    enqueue(&app, &state, &cache, rom_id);
    Ok(())
}

pub(crate) fn enqueue(app: &AppHandle, state: &AppState, cache: &Mutex<Cache>, rom_id: i64) {
    {
        let mut d = lock(&state.downloads);
        if d.contains_key(&rom_id) {
            return;
        }
        d.insert(rom_id, Arc::new(AtomicBool::new(false)));
    }
    if let Err(e) = lock(cache).queue_download(rom_id) {
        tracing::warn!("could not save the download queue: {e}");
    }
    let position = {
        let mut q = lock(&state.queue);
        q.push_back(rom_id);
        q.len()
    };
    let _ = app.emit("download", DownloadEvent::Queued { rom_id, position });
    // Start the worker unless one is running (it clears the flag under the queue lock
    // when it finds the queue empty, so a game queued meanwhile is never stranded).
    if !state.download_worker.swap(true, Ordering::SeqCst) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move { download_worker(app).await });
    }
}

async fn download_worker(app: AppHandle) {
    loop {
        let st = app.state::<AppState>();
        let next = {
            let mut q = lock(&st.queue);
            let n = q.pop_front();
            if n.is_none() {
                st.download_worker.store(false, Ordering::SeqCst);
            }
            n
        };
        let Some(rom_id) = next else { return };
        // Cancelled while it was waiting.
        let Some(cancel) = lock(&st.downloads).get(&rom_id).cloned() else {
            continue;
        };
        let event = run_download(&app, rom_id, &cancel).await;
        crate::remote::finished(&app, rom_id, &event).await;
        lock(&st.downloads).remove(&rom_id);
        *lock(&st.active_download) = None;
        if let Ok((_, cache)) = session_parts(&st).await {
            let _ = lock(&cache).unqueue_download(rom_id);
        }
        let _ = app.emit("download", event);
    }
}

async fn run_download(app: &AppHandle, rom_id: i64, cancel: &AtomicBool) -> DownloadEvent {
    let st = app.state::<AppState>();
    let Ok((client, cache)) = session_parts(&st).await else {
        return DownloadEvent::Failed {
            rom_id,
            message: "not signed in".into(),
        };
    };
    let Some(rd) = retrodeck(&st) else {
        return DownloadEvent::Failed {
            rom_id,
            message: NO_LIBRARY.into(),
        };
    };
    let (slug, title) = lock(&cache)
        .rom(rom_id)
        .ok()
        .flatten()
        .map(|(_, j)| {
            let s = |k: &str| j[k].as_str().unwrap_or_default().to_string();
            (s("platform_slug"), s("name"))
        })
        .unwrap_or_default();
    *lock(&st.active_download) = Some((rom_id, 0, 0));
    let last = Mutex::new(Instant::now() - Duration::from_secs(1));
    #[cfg_attr(target_os = "android", allow(unused_mut))]
    let mut archive: Option<std::path::PathBuf> = None;
    let result: launcher::Result<Installed> = async {
        let mut files = client.rom_files(rom_id).await?;
        // A playlist stored as a loose file: its disc images are separate entries in
        // RomM (siblings) and come with it.
        let parts = lock(&cache)
            .group_of(rom_id)
            .ok()
            .flatten()
            .map(|g| g.parts)
            .unwrap_or_default();
        for part in parts {
            files.files.extend(client.rom_files(part).await?.files);
        }
        let windows = launcher::proton::is_windows(&files.platform_fs_slug, &slug);
        let folder = match launcher::systems::folder_for(&rd.roms, &files.platform_fs_slug, &slug) {
            // Not RetroDECK's: Romulus runs these with Proton.
            _ if windows => {
                std::fs::create_dir_all(rd.roms.join(launcher::proton::SYSTEM))?;
                launcher::proton::SYSTEM.to_string()
            }
            // Nor these: Romulus runs them with Lichii.
            _ if !cfg!(target_os = "android")
                && launcher::switch::is_switch_2(&files.platform_fs_slug, &slug) =>
            {
                std::fs::create_dir_all(rd.roms.join(launcher::switch::SYSTEM_2))?;
                launcher::switch::SYSTEM_2.to_string()
            }
            Some(f) => f,
            None if cfg!(windows) => {
                let f = launcher::systems::folder_where(
                    &files.platform_fs_slug,
                    &slug,
                    sync::windows::supported,
                )
                .ok_or_else(|| launcher::Error::NoSystemFolder(slug.clone()))?;
                std::fs::create_dir_all(rd.roms.join(&f))?;
                f
            }
            // RetroDECK makes a folder for every system it runs; on Android the ROMs
            // folder starts empty, so make the system's folder (ES-DE's name).
            None if cfg!(target_os = "android") => {
                let f = launcher::systems::folder_name(&files.platform_fs_slug, &slug)
                    .ok_or_else(|| launcher::Error::NoSystemFolder(slug.clone()))?;
                std::fs::create_dir_all(rd.roms.join(&f))?;
                f
            }
            None => {
                return Err(launcher::Error::NoSystemFolder(
                    files.platform_fs_slug.clone(),
                ));
            }
        };
        let system_dir = rd.roms.join(folder);
        let plan = launcher::plan(&files, &system_dir)?;
        if launcher::install::is_installed(&plan) {
            tracing::info!("rom {rom_id} is already on the device");
            return Ok(launcher::install::installed_record(&plan, &system_dir));
        }
        let inst = launcher::install(&client, &plan, &system_dir, cancel, |done, total| {
            *lock(&st.active_download) = Some((rom_id, done, total));
            let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
            if l.elapsed() >= Duration::from_millis(250) || done == total {
                *l = Instant::now();
                let _ = app.emit(
                    "download",
                    DownloadEvent::Progress {
                        rom_id,
                        done,
                        total,
                    },
                );
            }
        })
        .await?;
        #[cfg(not(target_os = "android"))]
        if launcher::ps3::is_archive(&inst.system_dir, &inst.launch) {
            return match launcher::ps3::unpack(&inst).await {
                Ok(new) => {
                    archive = Some(inst.launch);
                    Ok(new)
                }
                // The archive counts as installed; Play tries again and says why.
                Err(e) => {
                    tracing::warn!("could not unpack rom {rom_id}: {e}");
                    Ok(inst)
                }
            };
        }
        if !windows {
            return Ok(inst);
        }
        // Windows: unpack zips and disc images, and find the game's program (or the
        // installer on its first disc).
        let u = {
            let (files, root, sys) = (inst.files.clone(), inst.root.clone(), system_dir.clone());
            tokio::task::spawn_blocking(move || launcher::proton::unpack(&files, &root, &sys))
                .await
                .map_err(|e| launcher::Error::Setup(e.to_string()))??
        };
        let launch = match u.discs.first() {
            Some(disc) => launcher::proton::choose_setup(disc).ok_or_else(|| {
                launcher::Error::BadLayout("no installer (.exe) on the first disc".into())
            })?,
            None => launcher::proton::choose_exe(&u.files, &u.root, &title).ok_or_else(|| {
                launcher::Error::BadLayout("no Windows program (.exe) in the game".into())
            })?,
        };
        tracing::info!("rom {rom_id} starts with {}", launch.display());
        Ok(Installed {
            root: u.root,
            launch,
            files: u.files.into_iter().map(|(p, _)| p).collect(),
            discs: u.discs,
            ..inst
        })
    }
    .await;
    match result {
        Ok(inst) => match store_install(&cache, &inst, archive.as_deref()) {
            Ok(()) => DownloadEvent::Done { rom_id },
            Err(e) => DownloadEvent::Failed { rom_id, message: e },
        },
        Err(launcher::Error::Cancelled) => DownloadEvent::Cancelled { rom_id },
        Err(e) => {
            tracing::warn!("download of rom {rom_id} failed: {e}");
            DownloadEvent::Failed {
                rom_id,
                message: e.to_string(),
            }
        }
    }
}

/// Remember what is on the device for a game, then remove the `archive` it was unpacked
/// from.
fn store_install(
    cache: &Mutex<Cache>,
    inst: &Installed,
    archive: Option<&std::path::Path>,
) -> Res<()> {
    let j = serde_json::to_string(inst).map_err(err)?;
    lock(cache)
        .set_install(inst.rom_id, &j, inst.size_bytes)
        .map_err(err)?;
    if let Some(a) = archive
        && let Err(e) = std::fs::remove_file(a)
    {
        tracing::warn!("could not remove {}: {e}", a.display());
    }
    Ok(())
}

/// Stop a download: a waiting one leaves the queue; a running one stops and keeps its
/// partial file, so downloading again continues where it was.
#[tauri::command]
pub async fn cancel_download(app: AppHandle, state: State<'_, AppState>, rom_id: i64) -> Res<()> {
    let waiting = {
        let mut q = lock(&state.queue);
        let before = q.len();
        q.retain(|id| *id != rom_id);
        q.len() != before
    };
    if waiting {
        lock(&state.downloads).remove(&rom_id);
        if let Ok((_, cache)) = session_parts(&state).await {
            let _ = lock(&cache).unqueue_download(rom_id);
        }
        let _ = app.emit("download", DownloadEvent::Cancelled { rom_id });
    } else if let Some(c) = lock(&state.downloads).get(&rom_id) {
        c.store(true, Ordering::Relaxed);
    }
    Ok(())
}

#[derive(Serialize)]
pub struct DownloadItem {
    rom_id: i64,
    title: String,
    platform: String,
    /// "active" or "queued".
    state: &'static str,
    done: u64,
    total: u64,
}

/// The running download, then the queue in order.
#[tauri::command]
pub async fn downloads(state: State<'_, AppState>) -> Res<Vec<DownloadItem>> {
    let (_, cache) = session_parts(&state).await?;
    let active = *lock(&state.active_download);
    let queued: Vec<i64> = lock(&state.queue).iter().copied().collect();
    let c = lock(&cache);
    let item = |id: i64, state: &'static str, done: u64, total: u64| {
        let (title, platform) = c
            .rom(id)
            .ok()
            .flatten()
            .map(|(r, j)| {
                (
                    r.title,
                    j["platform_display_name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                )
            })
            .unwrap_or_else(|| (format!("Game {id}"), String::new()));
        DownloadItem {
            rom_id: id,
            title,
            platform,
            state,
            done,
            total,
        }
    };
    let mut out = Vec::new();
    if let Some((id, done, total)) = active {
        out.push(item(id, "active", done, total));
    }
    out.extend(queued.into_iter().map(|id| item(id, "queued", 0, 0)));
    Ok(out)
}

/// Put downloads that were queued or running when Romulus last closed back in the queue.
pub async fn resume_downloads(app: &AppHandle) {
    let st = app.state::<AppState>();
    let Ok((_, cache)) = session_parts(&st).await else {
        return;
    };
    if retrodeck(&st).is_none() {
        return;
    }
    let ids = lock(&cache).queued_downloads().unwrap_or_default();
    if !ids.is_empty() {
        tracing::info!("resuming {} queued download(s)", ids.len());
    }
    for id in ids {
        enqueue(app, &st, &cache, id);
    }
}

/// Delete a downloaded game from the device (its ROM files only; saves stay).
#[tauri::command]
pub async fn remove_rom(state: State<'_, AppState>, rom_id: i64) -> Res<()> {
    remove(&state, rom_id).await
}

pub(crate) async fn remove(state: &AppState, rom_id: i64) -> Res<()> {
    let (_, cache) = session_parts(state).await?;
    let inst = record(&cache, rom_id).ok_or("this game isn't on the device")?;
    if launcher::proton::is_install(&inst.system_dir) {
        // Its own folder goes, and the game may have saved in there.
        backup_windows(state, &inst, "before-removal", None)
            .await
            .map_err(|e| format!("not removed: its saves could not be backed up ({e})"))?;
    }
    tokio::task::spawn_blocking(move || launcher::remove(&inst))
        .await
        .map_err(err)?
        .map_err(err)?;
    lock(&cache).remove_install(rom_id).map_err(err)?;
    crate::ready::wanted(&cache, rom_id, false);
    tracing::info!("removed rom {rom_id} from the device");
    Ok(())
}

#[derive(Serialize)]
pub struct DownloadAllPlan {
    /// Games not on the device and not already queued.
    rom_ids: Vec<i64>,
    bytes: u64,
    free_bytes: u64,
    fits: bool,
}

/// What downloading all of `rom_ids` would take (for "Download all" on a collection).
#[tauri::command]
pub async fn plan_download_all(
    state: State<'_, AppState>,
    rom_ids: Vec<i64>,
) -> Res<DownloadAllPlan> {
    let rd = retrodeck(&state).ok_or(NO_LIBRARY)?;
    let (_, cache) = session_parts(&state).await?;
    let queued: std::collections::HashSet<i64> = lock(&state.downloads).keys().copied().collect();
    let (ids, bytes) = {
        let c = lock(&cache);
        let installed: std::collections::HashSet<i64> =
            c.installed_ids().map_err(err)?.into_iter().collect();
        let mut ids = Vec::new();
        let mut bytes = 0u64;
        for id in rom_ids {
            if installed.contains(&id) || queued.contains(&id) || ids.contains(&id) {
                continue;
            }
            if let Some((row, _)) = c.rom(id).map_err(err)? {
                bytes += row.size_bytes.max(0) as u64;
                ids.push(id);
            }
        }
        (ids, bytes)
    };
    let (free, _) = launcher::install::space(&rd.roms).map_err(err)?;
    Ok(DownloadAllPlan {
        rom_ids: ids,
        bytes,
        free_bytes: free,
        fits: launcher::install::fits(bytes, free),
    })
}

/// Queue every game in `rom_ids` (from [`plan_download_all`]).
#[tauri::command]
pub async fn download_all(
    app: AppHandle,
    state: State<'_, AppState>,
    rom_ids: Vec<i64>,
) -> Res<usize> {
    retrodeck(&state).ok_or(NO_LIBRARY)?;
    let (_, cache) = session_parts(&state).await?;
    for &id in &rom_ids {
        crate::ready::wanted(&cache, id, true);
        enqueue(&app, &state, &cache, id);
    }
    tracing::info!("queued {} downloads", rom_ids.len());
    Ok(rom_ids.len())
}

#[derive(Serialize)]
pub struct Storage {
    free_bytes: u64,
    total_bytes: u64,
    games: Vec<library_cache::InstalledGame>,
}

/// The drive RetroDECK's games are on, and the games Romulus put there, largest first.
#[tauri::command]
pub async fn storage(state: State<'_, AppState>) -> Res<Storage> {
    let rd = retrodeck(&state).ok_or(NO_LIBRARY)?;
    let (_, cache) = session_parts(&state).await?;
    let games = lock(&cache).installed_games().map_err(err)?;
    let (free_bytes, total_bytes) = launcher::install::space(&rd.roms).map_err(err)?;
    Ok(Storage {
        free_bytes,
        total_bytes,
        games,
    })
}

#[derive(Serialize, Clone)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub(crate) enum GameEvent {
    /// `companion`: Romulus stays visible on a second display (see displays.rs).
    /// `can_quit`: View + Menu closes the game (see two_screens.rs).
    Started {
        rom_id: i64,
        companion: bool,
        can_quit: bool,
        /// What the touch panel can do (see panel.rs).
        panel: crate::panel::Offer,
    },
    /// The game has to be set up before it starts, which can take minutes. `message`
    /// says how; None when that is done.
    Preparing {
        rom_id: i64,
        message: Option<String>,
    },
    /// The emulator has closed; the save is being synced before `Ended`.
    Exited { rom_id: i64 },
    /// `save` says what happened to the save afterwards (see [`save_note`]), `states`
    /// how many save states were uploaded.
    Ended {
        rom_id: i64,
        duration_ms: u64,
        save: Option<String>,
        states: usize,
    },
    /// `reasons`: what probably went wrong, when something points to it.
    Failed {
        rom_id: i64,
        message: String,
        reasons: Vec<launcher::trouble::Reason>,
    },
    /// The game ran and quit normally, but so soon that `reasons` probably stopped it.
    Trouble {
        rom_id: i64,
        reasons: Vec<launcher::trouble::Reason>,
    },
    /// A Windows game's installer finished and the game was found, or an archive was
    /// unpacked: Play runs it now.
    Installed { rom_id: i64 },
    /// RecompLauncher, opened to install a recomp, was closed (see recomp.rs).
    Closed { rom_id: i64 },
    /// The recomp just played no longer needs the game file: offer to remove it.
    Spare {
        rom_id: i64,
        name: String,
        bytes: u64,
    },
}

/// Run a Windows game's installer from its discs and remember what it installed.
async fn install_windows(inst: &Installed, d: DiscInstall) -> GameEvent {
    let rom_id = inst.rom_id;
    let failed = |message: String| GameEvent::Failed {
        rom_id,
        message,
        reasons: Vec::new(),
    };
    let (session, new) =
        match launcher::install_from_discs(&d.proton, &d.steam, &d.prefix, &inst.discs, &d.setup)
            .await
        {
            Ok(r) => r,
            Err(e) => return failed(format!("the installer could not start ({e})")),
        };
    tracing::info!(
        "installer of rom {rom_id} exited with {:?}; {} new program(s)",
        session.exit_code,
        new.len()
    );
    let c = launcher::proton::drive_c(&d.prefix);
    let installed = launcher::proton::choose_exe(&new, &c, &d.title).or_else(|| {
        // Nothing installed: some old games run straight from the disc. Not after an
        // installer that failed, though.
        if session.exit_code != Some(0) {
            return None;
        }
        let disc = inst.discs.first()?;
        let on_disc: Vec<(std::path::PathBuf, u64)> = inst
            .files
            .iter()
            .filter(|f| f.starts_with(disc))
            .map(|f| {
                (
                    f.clone(),
                    std::fs::metadata(f).map(|m| m.len()).unwrap_or(0),
                )
            })
            .collect();
        launcher::proton::choose_on_disc(&on_disc, disc, &d.title).filter(|e| *e != d.setup)
    });
    match installed {
        Some(exe) => match launcher::proton::remember_exe(&d.prefix, &exe) {
            Ok(()) => {
                tracing::info!("rom {rom_id} is installed: {}", exe.display());
                GameEvent::Installed { rom_id }
            }
            Err(e) => failed(format!("could not remember the installed game ({e})")),
        },
        None => {
            if !session.stderr_tail.is_empty() {
                tracing::warn!("installer output: {}", session.stderr_tail);
            }
            failed(
                "the installer closed, but no installed game was found. \
                 Press Install again and finish the installation"
                    .into(),
            )
        }
    }
}

/// What `play_rom` did.
#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PlayStart {
    /// The game is starting; `save` says what happened to its save first.
    Started {
        save: Option<String>,
        /// Something to tell the player before the game appears.
        warning: Option<String>,
        /// Save states restored from RomM.
        states: usize,
    },
    /// The Deck and RomM both have newer saves: ask, then call `play_rom` with a choice.
    Conflict { info: sync::ConflictInfo },
}

/// How RetroDECK runs a game.
struct GameEnv {
    emu: sync::emulator::Emulator,
    /// ES-DE's command for it.
    command: String,
    /// On Windows: the emulator's program, which Romulus starts itself.
    program: Option<std::path::PathBuf>,
    /// The emulators' folders.
    dirs: sync::layout::Dirs,
    /// RomM's data for the game.
    json: serde_json::Value,
}

/// Can this game use two screens (see two_screens.rs)?
#[cfg(target_os = "linux")]
pub async fn has_second_screen(state: &State<'_, AppState>, rom_id: i64) -> bool {
    let Ok((_, cache)) = session_parts(state).await else {
        return false;
    };
    record(&cache, rom_id)
        .and_then(|inst| game_env(state, &cache, &inst).ok())
        .is_some_and(|env| crate::displays::has_second(&env.emu))
}

fn game_env(state: &AppState, cache: &Mutex<Cache>, inst: &Installed) -> Result<GameEnv, String> {
    if launcher::proton::is_install(&inst.system_dir) {
        return Err("Saves stay on this device; Romulus backs them up when you play".into());
    }
    let rd = retrodeck(state).ok_or(NO_LIBRARY)?;
    let rd_home = rd
        .roms
        .parent()
        .ok_or("unexpected games folder")?
        .to_path_buf();
    let system = inst
        .system_dir
        .file_name()
        .ok_or("unexpected system folder")?
        .to_string_lossy()
        .into_owned();
    let game_rel = inst
        .launch
        .strip_prefix(&inst.system_dir)
        .map_err(|_| "unexpected game path")?
        .to_string_lossy()
        .replace('\\', "/");
    let on_windows = crate::pc::places(state);
    let mut program = None;
    let (emu, command) = if let Some(at) = &on_windows {
        let r = sync::windows::resolve(at, &system)?;
        program = Some(r.program);
        (r.emulator, r.command)
    } else if system == launcher::switch::SYSTEM_2 {
        (sync::emulator::Emulator::Lichii, String::new())
    } else {
        let es = sync::emulator::EsDe::retrodeck(&home(), &rd_home);
        sync::emulator::resolve_command(&es, &system, &game_rel)
            .ok_or("RetroDECK has no emulator for this system")?
    };
    let dirs = match on_windows {
        Some(at) => at.dirs(),
        None => emulator_dirs(state).ok_or(NO_LIBRARY)?,
    };
    let json = lock(cache)
        .rom(inst.rom_id)
        .ok()
        .flatten()
        .map(|(_, j)| j)
        .unwrap_or_default();
    Ok(GameEnv {
        emu,
        command,
        program,
        dirs,
        json,
    })
}

/// Where this game's save lives, or why it can't be synced.
fn save_location(
    state: &AppState,
    cache: &Mutex<Cache>,
    inst: &Installed,
) -> Result<sync::layout::Located, String> {
    if cfg!(target_os = "android") {
        let json = lock(cache)
            .rom(inst.rom_id)
            .ok()
            .flatten()
            .map(|(_, j)| j)
            .unwrap_or_default();
        return sync::android::locate(
            &crate::mobile::shared_storage(),
            &inst
                .system_dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy(),
            &inst.launch,
            json["save_target"].as_str(),
            json["save_target_layout"].as_str(),
        );
    }
    let GameEnv {
        emu, dirs, json, ..
    } = game_env(state, cache, inst)?;
    // RomM has no save target for Vita games; Vita3K names saves by the title ID.
    let local_target = match emu {
        sync::emulator::Emulator::Vita3k => {
            launcher::vita::game_title_id(&inst.system_dir, &inst.launch)
        }
        // A disc dump's serial, from its PARAM.SFO (else RomM's save target).
        sync::emulator::Emulator::Rpcs3 => launcher::ps3::serial(&inst.system_dir, &inst.launch),
        // Eden and Lichii name save folders by title ID: RomM's, else one in the install's file names.
        sync::emulator::Emulator::Eden | sync::emulator::Emulator::Lichii => {
            launcher::switch::title_id(json["title_id"].as_str(), &inst.launch, &inst.files)
        }
        _ => None,
    };
    sync::layout::locate(
        &emu,
        &inst.launch,
        &dirs,
        local_target.as_deref().or(json["save_target"].as_str()),
        json["save_target_layout"].as_str(),
    )
}

/// Where this game's save states live, or why they can't be synced.
fn state_location(
    state: &AppState,
    cache: &Mutex<Cache>,
    inst: &Installed,
) -> Result<sync::states::StateSet, String> {
    let GameEnv {
        emu, dirs, json, ..
    } = game_env(state, cache, inst)?;
    sync::states::locate(&emu, &inst.launch, &dirs, json["save_target"].as_str())
}

fn load_state_records(
    cache: &Mutex<Cache>,
    rom_id: i64,
) -> std::collections::HashMap<String, sync::states::StateRecord> {
    lock(cache)
        .state_records(rom_id)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(n, j)| Some((n, serde_json::from_str(&j).ok()?)))
        .collect()
}

fn store_state_records(cache: &Mutex<Cache>, rom_id: i64, sum: &sync::states::Summary) {
    for (name, r) in &sum.records {
        let stored = serde_json::to_string(r)
            .map_err(|e| e.to_string())
            .and_then(|j| {
                lock(cache)
                    .set_state_record(rom_id, name, &j)
                    .map_err(|e| e.to_string())
            });
        if let Err(e) = stored {
            tracing::warn!("could not store state sync record: {e}");
        }
    }
}

/// Sync a game's save states; failures are logged, never in the way of playing.
async fn sync_states(
    ctx: &sync::Ctx<'_>,
    cache: &Mutex<Cache>,
    rom_id: i64,
    set: &sync::states::StateSet,
    before: bool,
) -> sync::Result<sync::states::Summary> {
    let recs = load_state_records(cache, rom_id);
    let sum = match tokio::time::timeout(
        Duration::from_secs(120),
        sync::states::sync(ctx, rom_id, set, &recs, before),
    )
    .await
    {
        Ok(r) => r?,
        Err(_) => {
            return Err(sync::Error::Api(romm_api::Error::Decode(
                "timed out".into(),
            )));
        }
    };
    store_state_records(cache, rom_id, &sum);
    if sum.uploaded + sum.downloaded > 0 {
        tracing::info!(
            "states of rom {rom_id}: {} uploaded, {} downloaded",
            sum.uploaded,
            sum.downloaded
        );
    }
    Ok(sum)
}

fn load_record(cache: &Mutex<Cache>, rom_id: i64) -> Option<sync::Record> {
    serde_json::from_str(&lock(cache).save_record(rom_id).ok()??).ok()
}

fn store_record(cache: &Mutex<Cache>, rom_id: i64, r: &sync::Record) {
    match serde_json::to_string(r) {
        Ok(j) => {
            if let Err(e) = lock(cache).set_save_record(rom_id, &j) {
                tracing::warn!("could not store save sync state: {e}");
            }
        }
        Err(e) => tracing::warn!("could not store save sync state: {e}"),
    }
}

/// Short message for the UI about a sync result.
fn save_note(outcome: &sync::Result<sync::Outcome>) -> Option<String> {
    match outcome {
        Ok(sync::Outcome::Synced {
            changed: Some("downloaded"),
            ..
        }) => Some("downloaded".into()),
        Ok(sync::Outcome::Synced {
            changed: Some("uploaded"),
            ..
        }) => Some("uploaded".into()),
        Ok(sync::Outcome::Synced { .. }) => None,
        Ok(sync::Outcome::Conflict(_)) => Some("conflict".into()),
        // Unreachable, or the server (or the proxy in front of it) failing: try again next time.
        Err(sync::Error::Api(romm_api::Error::Network(_)))
        | Err(sync::Error::Api(romm_api::Error::Http {
            status: 500..=599, ..
        })) => Some("offline".into()),
        Err(e) => Some(format!("failed: {e}")),
    }
}

/// The command that starts a game from its newest save state.
fn resume_command(
    state: &AppState,
    cache: &Mutex<Cache>,
    inst: &Installed,
    set: Option<&sync::states::StateSet>,
) -> Res<sync::resume::Start> {
    const NONE: &str = "there is no save state to continue from";
    let set = set.ok_or(NONE)?;
    let env = game_env(state, cache, inst)?;
    if let Some(why) = sync::resume::problem(&env.emu, &env.dirs) {
        return Err(why.into());
    }
    let (name, _) = sync::resume::newest(set).ok_or(NONE)?;
    sync::resume::start(&env.emu, &env.command, set, &name)
        .map_err(err)?
        .ok_or_else(|| "this emulator can't start from a save state".into())
}

/// Start a downloaded game, syncing its save with RomM first and after it exits.
/// `resume`: from its newest save state.
/// Controller input to Romulus is paused while it runs. Events: `game`
/// {stage: started | ended | failed}.
#[tauri::command]
pub async fn play_rom(
    app: AppHandle,
    state: State<'_, AppState>,
    rom_id: i64,
    choice: Option<sync::Choice>,
    resume: Option<bool>,
) -> Res<PlayStart> {
    let (client, cache) = session_parts(&state).await?;
    let inst = record(&cache, rom_id).ok_or("this game isn't on the device")?;
    if !inst.launch.is_file() {
        return Err("the game's files are missing; download it again".into());
    }
    let android = cfg!(target_os = "android");
    // Switch: RetroDECK has no Switch emulator of its own; say so before it fails. Eden
    // is started directly (RetroDECK 0.10.10b can't find it), so it needs its keys first.
    let mut eden_launcher = None;
    if cfg!(windows)
        && inst
            .system_dir
            .file_name()
            .is_some_and(|n| n == launcher::switch::SYSTEM)
    {
        if let Err(e) = crate::bios::ensure_switch(&state).await {
            tracing::warn!("could not get Switch keys and firmware from RomM: {e}");
        }
        if let Some(why) = launcher::switch::keys_problem(&eden(&state)) {
            return Err(why);
        }
    }
    if !android
        && !cfg!(windows)
        && inst
            .system_dir
            .file_name()
            .is_some_and(|n| n == launcher::switch::SYSTEM)
        && let Ok(GameEnv { emu, .. }) = game_env(&state, &cache, &inst)
    {
        if let Some(why) = launcher::switch::launch_problem(&emu.label(), |n| {
            launcher::switch::component_installed(&home(), n)
        }) {
            return Err(why);
        }
        if emu == sync::emulator::Emulator::Eden {
            // Keys and firmware from RomM first, when Eden lacks them.
            if let Err(e) = crate::bios::ensure_switch(&state).await {
                tracing::warn!("could not get Switch keys and firmware from RomM: {e}");
            }
            if let Some(why) =
                launcher::switch::keys_problem(&launcher::switch::Eden::retrodeck(&home()))
            {
                return Err(why);
            }
            eden_launcher = launcher::switch::eden_launcher(&home());
            // Player 1 on the Deck's controller, unless Eden has a controller set up.
            if launcher::eden::is_steam_deck()
                && let Err(e) = launcher::eden::set_deck_controls(
                    &home(),
                    &state.paths.data_dir.join("backups/eden"),
                )
            {
                tracing::warn!("could not set Eden's controls: {e}");
            }
        }
    }
    // Switch 2: Lichii, installed by Romulus, with the Switch's keys and firmware.
    let mut lichii = None;
    if !android
        && inst
            .system_dir
            .file_name()
            .is_some_and(|n| n == launcher::switch::SYSTEM_2)
    {
        let launch = launcher::lichii::launch(
            &crate::lichii::emulators(&state),
            &home(),
            &inst.launch,
        )
        .ok_or(
            "Switch 2 games need Lichii. Install it in Settings → Saves, BIOS & emulators → \
             Switch 2 emulator, then try again.",
        )?;
        if let Err(e) = crate::bios::ensure_switch_2(&state).await {
            tracing::warn!("could not get keys and firmware for Lichii: {e}");
        }
        if let Some(why) = launcher::switch::keys_problem(&launcher::switch::Eden::lichii(&home()))
        {
            return Err(why);
        }
        if launcher::eden::is_steam_deck() {
            crate::lichii::deck_controls(&state);
        }
        lichii = Some(launch);
    }
    let (proton, disc_install) = if !android && launcher::proton::is_install(&inst.system_dir) {
        windows_run(&state, &cache, &inst)?
    } else {
        (None, None)
    };
    // Windows: say what is missing before anything happens.
    let direct = if cfg!(windows) && proton.is_none() {
        let env = game_env(&state, &cache, &inst)?;
        env.program.map(|p| (p, env.command, env.emu.label()))
    } else {
        None
    };
    if state.playing.swap(true, Ordering::SeqCst) {
        return Err("a game is already running".into());
    }
    // PS3 archives RetroDECK can't start (downloaded before Romulus unpacked them, or
    // when that failed). Play again starts the game: only then can its save sync.
    #[cfg(not(target_os = "android"))]
    if launcher::ps3::is_archive(&inst.system_dir, &inst.launch) {
        let _ = app.emit(
            "game",
            GameEvent::Started {
                rom_id,
                companion: false,
                can_quit: false,
                panel: Default::default(),
            },
        );
        let message = "Unpacking the game. Big games can take 15 minutes or more, only this \
                       once. Keep Romulus open."
            .to_string();
        let _ = app.emit(
            "game",
            GameEvent::Preparing {
                rom_id,
                message: Some(message),
            },
        );
        tauri::async_runtime::spawn(async move {
            let done = match launcher::ps3::unpack(&inst).await {
                Ok(new) => store_install(&cache, &new, Some(&inst.launch)),
                Err(e) => Err(err(e)),
            };
            app.state::<AppState>()
                .playing
                .store(false, Ordering::SeqCst);
            let event = match done {
                Ok(()) => GameEvent::Installed { rom_id },
                Err(message) => {
                    tracing::warn!("could not unpack rom {rom_id}: {message}");
                    GameEvent::Failed {
                        rom_id,
                        message,
                        reasons: Vec::new(),
                    }
                }
            };
            let _ = app.emit("game", event);
        });
        return Ok(PlayStart::Started {
            save: None,
            warning: None,
            states: 0,
        });
    }

    // Windows: saves changed outside Romulus (or by the last run, too late to be seen).
    if proton.is_some()
        && let Err(e) = backup_windows(&state, &inst, "before-playing", None).await
    {
        tracing::warn!("could not back up saves of rom {rom_id}: {e}");
    }

    // Save sync before playing. Failures never stop the game from starting.
    let device = client
        .credentials()
        .await
        .and_then(|c| c.device_id().map(str::to_string));
    let backups = state.paths.data_dir.join("backups");
    let located = if lock(&state.config).save_sync {
        match save_location(&state, &cache, &inst) {
            Ok(l) => Some(l),
            Err(why) => {
                tracing::info!("no save sync for rom {rom_id}: {why}");
                None
            }
        }
    } else {
        None
    };
    let mut note = None;
    if let Some(game) = &located {
        let ctx = sync::Ctx {
            client: &client,
            device_id: device.as_deref(),
            backups: &backups,
        };
        let rec = load_record(&cache, rom_id);
        let outcome = match tokio::time::timeout(
            Duration::from_secs(60),
            sync::before(&ctx, rom_id, game, rec.as_ref(), choice),
        )
        .await
        {
            Ok(o) => o,
            Err(_) => Err(sync::Error::Api(romm_api::Error::Decode(
                "timed out".into(),
            ))),
        };
        match &outcome {
            Ok(sync::Outcome::Conflict(info)) => {
                state.playing.store(false, Ordering::SeqCst);
                return Ok(PlayStart::Conflict { info: info.clone() });
            }
            Ok(sync::Outcome::Synced { record, .. }) => store_record(&cache, rom_id, record),
            Err(e) => tracing::warn!("save sync before rom {rom_id} failed: {e}"),
        }
        note = save_note(&outcome);
    }

    let states = if lock(&state.config).state_sync {
        match state_location(&state, &cache, &inst) {
            Ok(s) => Some(s),
            Err(why) => {
                tracing::info!("no state sync for rom {rom_id}: {why}");
                None
            }
        }
    } else {
        None
    };
    let mut states_restored = 0;
    if let Some(set) = &states {
        let ctx = sync::Ctx {
            client: &client,
            device_id: device.as_deref(),
            backups: &backups,
        };
        match sync_states(&ctx, &cache, rom_id, set, true).await {
            Ok(sum) => states_restored = sum.downloaded,
            Err(e) => tracing::warn!("state sync before rom {rom_id} failed: {e}"),
        }
    }

    let mut resume = if resume.unwrap_or(false) && !android {
        // Also with state sync off: the states on the device are enough.
        let set = states
            .clone()
            .or_else(|| state_location(&state, &cache, &inst).ok());
        // Saving in the game after an older state replaces the save that is here now.
        // Also with save sync off.
        let kept = match save_location(&state, &cache, &inst) {
            Ok(l) => sync::local::backup(
                &l.spec,
                &state
                    .paths
                    .data_dir
                    .join("backups")
                    .join(rom_id.to_string()),
                &format!("{}-before-continue", sync::run::stamp()),
            )
            .map(|_| ())
            .map_err(|e| format!("could not back up the save first: {e}")),
            Err(_) => Ok(()),
        };
        match kept.and_then(|()| resume_command(&state, &cache, &inst, set.as_ref())) {
            Ok(s) => Some(s),
            Err(why) => {
                state.playing.store(false, Ordering::SeqCst);
                return Err(why);
            }
        }
    } else {
        None
    };

    let warning = located.as_ref().and_then(|l| l.warning.clone());
    // Android: the emulator the player picks runs the game, and Romulus can't tell when it
    // ends: its save syncs when the player comes back (see `sync_saves`), without play time.
    if android {
        state.playing.store(false, Ordering::SeqCst);
        crate::mobile::open_game(&app, &inst.launch)?;
        if let Err(e) = lock(&cache).mark_played_now(rom_id) {
            tracing::warn!("could not record last played: {e}");
        }
        tauri::async_runtime::spawn(async move {
            if let Err(e) = client.mark_played(rom_id).await {
                tracing::warn!("could not update last played: {e}");
            }
        });
        return Ok(PlayStart::Started {
            save: note,
            warning,
            states: 0,
        });
    }
    crate::music::stop(&state);
    // Installing isn't playing: no "last played", and RomM isn't told.
    if disc_install.is_none()
        && let Err(e) = lock(&cache).mark_played_now(rom_id)
    {
        tracing::warn!("could not record last played: {e}");
    }
    state.input_paused.store(true, Ordering::Relaxed);
    crate::steam_input::update(&app);
    #[cfg_attr(not(target_os = "linux"), allow(unused_mut, unused_variables))]
    let mut pad_env: Vec<(String, String)> = Vec::new();
    let mut offer = crate::panel::Offer::default();
    let screens = if disc_install.is_none() {
        let env = game_env(&state, &cache, &inst).ok();
        #[cfg(target_os = "linux")]
        if let Some(e) = &env
            && e.emu == sync::emulator::Emulator::Rpcs3
            && let Some(config) = e.dirs.rpcs3_vfs.parent()
        {
            pad_env = launcher::ps3_pad::env(
                config,
                std::env::var_os(launcher::ps3_pad::STEAM_INFO)
                    .as_deref()
                    .map(std::path::Path::new),
                &state.paths.cache_dir.join("rpcs3-gamepads.txt"),
            );
        }
        let emulator = env.as_ref().map(|e| e.emu.romm_name());
        let screens = crate::displays::begin(&app, &state, env.map(|e| (e.emu, e.dirs))).await;
        if screens.companion {
            offer = crate::panel::begin(crate::panel::Game {
                rom_id,
                emulator: emulator.unwrap_or_default(),
                states: state_location(&state, &cache, &inst).ok(),
                save: save_location(&state, &cache, &inst).ok().map(|l| l.spec),
                backups: state.paths.data_dir.join("backups"),
            });
        }
        screens
    } else {
        Default::default()
    };
    let _ = app.emit(
        "game",
        GameEvent::Started {
            rom_id,
            companion: screens.companion,
            can_quit: disc_install.is_none() && crate::displays::supported(),
            panel: offer,
        },
    );
    if disc_install.is_none() {
        crate::social::heartbeat(app.clone(), client.clone(), device.clone(), rom_id);
        crate::social::show_in_discord(&state, &cache, rom_id);
    }

    tauri::async_runtime::spawn(async move {
        if let Some(d) = disc_install {
            let event = install_windows(&inst, d).await;
            back_to_romulus(&app);
            app.state::<AppState>()
                .playing
                .store(false, Ordering::SeqCst);
            crate::steam_input::update(&app);
            let _ = app.emit("game", event);
            return;
        }
        app.state::<AppState>()
            .game_open
            .store(true, Ordering::SeqCst);
        let result = if let Some((exe, command, _)) = &direct {
            let command = resume.as_ref().map_or(command, |r| &r.command);
            let game = launcher::ps3::boot_target(&inst.system_dir, &inst.launch)
                .unwrap_or_else(|| inst.launch.clone());
            let args = sync::windows::argv(command, exe, &game);
            launcher::play_proton(&program(exe, args)).await
        } else if let Some(p) = &proton {
            launcher::play_proton(p).await
        } else if let Some(l) = &lichii {
            launcher::play_lichii(l).await
        } else if launcher::vita::is_archive(&inst.system_dir, &inst.launch) {
            let ux0 = launcher::vita::ux0(&home());
            launcher::play_vita(&inst.launch, ux0.as_deref(), |installing| {
                let message = installing.then(|| {
                    "Installing into Vita3K. Big games take a few minutes, only the first time."
                        .to_string()
                });
                let _ = app.emit("game", GameEvent::Preparing { rom_id, message });
            })
            .await
        } else if let Some(target) = launcher::ps3::boot_target(&inst.system_dir, &inst.launch) {
            launcher::play_rpcs3(&target, &pad_env).await
        } else if let Some(eden) = &eden_launcher {
            launcher::play_eden(eden, &inst.launch).await
        } else if screens.x11 {
            let command = resume.as_ref().map(|r| r.command.as_str());
            launcher::play_x11(command, &inst.launch).await
        } else if let Some(r) = &resume {
            launcher::play_with(&r.command, &inst.launch).await
        } else {
            launcher::play(&inst.launch, &pad_env).await
        };
        app.state::<AppState>()
            .game_open
            .store(false, Ordering::SeqCst);
        app.state::<AppState>().discord.set_game(None);
        crate::panel::end();
        crate::displays::end(&app.state::<AppState>()).await;
        // Romulus' own copy of the state.
        if let Some(copy) = resume.take().and_then(|r| r.temporary)
            && let Err(e) = std::fs::remove_file(&copy)
        {
            tracing::warn!("could not remove {}: {e}", copy.display());
        }
        let st = app.state::<AppState>();
        back_to_romulus(&app);
        match result {
            Ok(s) if s.failed_to_start() => {
                st.playing.store(false, Ordering::SeqCst);
                crate::steam_input::update(&app);
                tracing::warn!(
                    "rom {rom_id} exited at once with {:?}: {}",
                    s.exit_code,
                    s.stderr_tail
                );
                let last = s
                    .stderr_tail
                    .lines()
                    .last()
                    .unwrap_or("no details")
                    .to_string();
                let reasons = crate::trouble::look(&st, &inst, &s).await;
                let _ = app.emit(
                    "game",
                    GameEvent::Failed {
                        rom_id,
                        reasons,
                        message: format!(
                            "{} exited at once ({last})",
                            match &direct {
                                Some((_, _, name)) => name.as_str(),
                                None if cfg!(windows) => "The game",
                                None if proton.is_some() => "Proton",
                                None => "RetroDECK",
                            }
                        ),
                    },
                );
            }
            Ok(s) => {
                let _ = app.emit("game", GameEvent::Exited { rom_id });
                // Save first: it matters more than the play time.
                let mut save = None;
                if let Some(game) = &located {
                    let ctx = sync::Ctx {
                        client: &client,
                        device_id: device.as_deref(),
                        backups: &backups,
                    };
                    let rec = load_record(&cache, rom_id);
                    let outcome = sync::after(&ctx, rom_id, game, rec.as_ref()).await;
                    match &outcome {
                        Ok(sync::Outcome::Synced { record, .. }) => {
                            store_record(&cache, rom_id, record)
                        }
                        Ok(sync::Outcome::Conflict(_)) => {
                            tracing::warn!("save conflict for rom {rom_id}; will ask next time")
                        }
                        Err(e) => tracing::warn!("save sync after rom {rom_id} failed: {e}"),
                    }
                    save = save_note(&outcome);
                }
                if proton.is_some() {
                    save = match backup_windows(&st, &inst, "after-playing", Some(s.start.into()))
                        .await
                    {
                        Ok(true) => Some("backed-up".into()),
                        Ok(false) => None,
                        Err(e) => {
                            tracing::warn!("could not back up saves of rom {rom_id}: {e}");
                            Some(format!("failed: {e}"))
                        }
                    };
                }
                let mut states_uploaded = 0;
                if let Some(set) = &states {
                    let ctx = sync::Ctx {
                        client: &client,
                        device_id: device.as_deref(),
                        backups: &backups,
                    };
                    match sync_states(&ctx, &cache, rom_id, set, false).await {
                        Ok(sum) => states_uploaded = sum.uploaded,
                        Err(e) => tracing::warn!("state sync after rom {rom_id} failed: {e}"),
                    }
                }
                st.playing.store(false, Ordering::SeqCst);
                crate::steam_input::update(&app);
                keep_session(&client, &cache, rom_id, &s);
                let _ = app.emit(
                    "game",
                    GameEvent::Ended {
                        rom_id,
                        duration_ms: s.duration_ms,
                        save,
                        states: states_uploaded,
                    },
                );
                if s.duration_ms < crate::trouble::TOO_SHORT_MS {
                    let reasons = crate::trouble::look(&st, &inst, &s).await;
                    if !reasons.is_empty() {
                        let _ = app.emit("game", GameEvent::Trouble { rom_id, reasons });
                    }
                }
            }
            Err(e) => {
                st.playing.store(false, Ordering::SeqCst);
                crate::steam_input::update(&app);
                tracing::warn!("could not start rom {rom_id}: {e}");
                let _ = app.emit(
                    "game",
                    GameEvent::Failed {
                        rom_id,
                        message: e.to_string(),
                        reasons: Vec::new(),
                    },
                );
            }
        }
    });
    Ok(PlayStart::Started {
        save: note,
        warning,
        states: states_restored,
    })
}

/// How this game's save syncs, for the detail page.
#[derive(Serialize)]
pub struct SaveSyncStatus {
    /// Saves sync for this game.
    syncs: bool,
    /// RomM's emulator name, when it syncs.
    emulator: Option<String>,
    /// Why it doesn't sync, or something to know (RFC: plain sentence).
    note: Option<String>,
    /// Last time it was in sync (RFC 3339).
    synced_at: Option<String>,
    /// Changed on the Deck since then; will upload.
    pending: bool,
    /// The device has a save for this game.
    has_save: bool,
    /// How save states sync (a sentence), or None when state sync is off.
    states: Option<String>,
    /// Romulus knows where this game's save states are, so they can be picked.
    has_states: bool,
    /// PCSX2 keeps every game on one memory card file; [`split_ps2_card`] fixes that.
    shared_card: bool,
}

/// A sentence about this game's save states for the detail page.
fn states_line(state: &AppState, cache: &Mutex<Cache>, inst: &Installed) -> Option<String> {
    // Windows games have no emulator save states (the save note says where saves are).
    if !lock(&state.config).state_sync || launcher::proton::is_install(&inst.system_dir) {
        return None;
    }
    Some(match state_location(state, cache, inst) {
        Ok(set) => {
            let recs = load_state_records(cache, inst.rom_id);
            let pending = sync::states::changed_locally(&set, &recs)
                .map(|v| v.len())
                .unwrap_or(0);
            match pending {
                0 => "Save states sync too".into(),
                1 => "Save states sync too · 1 waiting to upload".into(),
                n => format!("Save states sync too · {n} waiting to upload"),
            }
        }
        Err(why) => format!("Save states don't sync: {why}"),
    })
}

#[tauri::command]
pub async fn save_sync_status(
    state: State<'_, AppState>,
    rom_id: i64,
) -> Res<Option<SaveSyncStatus>> {
    let (_, cache) = session_parts(&state).await?;
    let inst = record(&cache, rom_id);
    let has_states = inst
        .as_ref()
        .is_some_and(|i| state_location(&state, &cache, i).is_ok());
    if !lock(&state.config).save_sync {
        return Ok(Some(SaveSyncStatus {
            syncs: false,
            emulator: None,
            note: Some("Save sync is off (Settings)".into()),
            synced_at: None,
            pending: false,
            has_save: false,
            states: None,
            has_states,
            shared_card: false,
        }));
    }
    let Some(inst) = inst else {
        return Ok(None);
    };
    let states = states_line(&state, &cache, &inst);
    Ok(Some(match save_location(&state, &cache, &inst) {
        Ok(l) => {
            let rec = load_record(&cache, rom_id);
            let now = sync::local::read_save(&l.spec).ok().flatten();
            let synced_fp = rec.as_ref().and_then(|r| r.local_fp.as_deref());
            let pending = now
                .as_ref()
                .is_some_and(|n| Some(n.fp.as_str()) != synced_fp);
            SaveSyncStatus {
                syncs: true,
                emulator: Some(l.emulator.clone()),
                note: l.warning.clone(),
                synced_at: rec.and_then(|r| r.synced_at),
                pending,
                has_save: now.is_some(),
                states,
                has_states,
                shared_card: false,
            }
        }
        Err(why) => SaveSyncStatus {
            syncs: false,
            emulator: None,
            note: Some(why),
            synced_at: None,
            pending: false,
            has_save: false,
            states,
            has_states,
            shared_card: ps2_card(&state, &cache, &inst).is_some(),
        },
    }))
}

/// A game's save compared with RomM's (see [`save_cloud_check`]).
#[derive(Serialize)]
pub struct CloudSave {
    /// `none`, `synced`, `upload`, `download` or `conflict`.
    state: &'static str,
    /// When RomM's save was uploaded, as RomM reports it.
    server_updated: Option<String>,
    /// Usable saves on RomM in slots Romulus doesn't sync.
    elsewhere: usize,
}

/// Compare this game's save with RomM's, for the detail page. Transfers nothing. None
/// when its saves don't sync; an error when RomM can't be reached.
#[tauri::command]
pub async fn save_cloud_check(state: State<'_, AppState>, rom_id: i64) -> Res<Option<CloudSave>> {
    let (client, cache) = session_parts(&state).await?;
    if !lock(&state.config).save_sync {
        return Ok(None);
    }
    let Some(inst) = record(&cache, rom_id) else {
        return Ok(None);
    };
    let Ok(game) = save_location(&state, &cache, &inst) else {
        return Ok(None);
    };
    let device = client
        .credentials()
        .await
        .and_then(|c| c.device_id().map(str::to_string));
    let ctx = sync::Ctx {
        client: &client,
        device_id: device.as_deref(),
        backups: &state.paths.data_dir.join("backups"),
    };
    let rec = load_record(&cache, rom_id);
    let sync::Checked {
        action,
        server_updated,
        elsewhere,
    } = tokio::time::timeout(
        Duration::from_secs(15),
        sync::check(&ctx, rom_id, &game, rec.as_ref()),
    )
    .await
    .map_err(|_| "RomM didn't answer")?
    .map_err(err)?;
    use sync::engine::Action;
    Ok(Some(CloudSave {
        state: match action {
            Action::Nothing => "none",
            Action::InSync => "synced",
            Action::Upload => "upload",
            Action::Download => "download",
            Action::Conflict => "conflict",
        },
        server_updated,
        elsewhere,
    }))
}

/// A PS2 game's PCSX2 folders, when PCSX2 keeps all games on one memory card file.
fn ps2_card(
    state: &AppState,
    cache: &Mutex<Cache>,
    inst: &Installed,
) -> Option<sync::layout::Dirs> {
    let env = game_env(state, cache, inst).ok()?;
    if env.emu != sync::emulator::Emulator::Pcsx2 {
        return None;
    }
    let ini = std::fs::read_to_string(&env.dirs.pcsx2_ini).ok()?;
    sync::ps2card::shared_card(&ini, &env.dirs.pcsx2_cards).map(|_| env.dirs)
}

/// Copy the saves on PCSX2's memory card file to a new card that keeps each game's apart,
/// and use that one, so PS2 saves sync. The old card stays.
#[tauri::command]
pub async fn split_ps2_card(state: State<'_, AppState>, rom_id: i64) -> Res<sync::ps2card::Split> {
    let (_, cache) = session_parts(&state).await?;
    let inst = record(&cache, rom_id).ok_or("this game isn't on the device")?;
    let dirs = ps2_card(&state, &cache, &inst).ok_or("PCSX2 isn't using a memory card file")?;
    if state.playing.swap(true, Ordering::SeqCst) {
        return Err("close the running game first".into());
    }
    let backup = state
        .paths
        .data_dir
        .join("backups/pcsx2-card")
        .join(format!("{}-before-split", sync::run::stamp()));
    let r = tokio::task::spawn_blocking(move || {
        sync::ps2card::split(&dirs.pcsx2_ini, &dirs.pcsx2_cards, &backup)
    })
    .await;
    state.playing.store(false, Ordering::SeqCst);
    r.map_err(err)?.map_err(err)
}

/// Every save RomM has for a game, for picking one.
#[tauri::command]
pub async fn romm_saves(
    state: State<'_, AppState>,
    rom_id: i64,
) -> Res<Vec<sync::pick::SaveVersion>> {
    let (client, cache) = session_parts(&state).await?;
    let inst = record(&cache, rom_id).ok_or("this game isn't on the device")?;
    let game = save_location(&state, &cache, &inst)?;
    let saves = tokio::time::timeout(Duration::from_secs(15), client.saves(rom_id, None))
        .await
        .map_err(|_| "RomM didn't answer")?
        .map_err(err)?;
    sync::pick::versions(&saves, &game).map_err(err)
}

/// Use one of RomM's saves (the one on the device is backed up first).
#[tauri::command]
pub async fn use_romm_save(state: State<'_, AppState>, rom_id: i64, save_id: i64) -> Res<()> {
    let (client, cache) = session_parts(&state).await?;
    let inst = record(&cache, rom_id).ok_or("this game isn't on the device")?;
    let game = save_location(&state, &cache, &inst)?;
    let device = client
        .credentials()
        .await
        .and_then(|c| c.device_id().map(str::to_string));
    if state.playing.swap(true, Ordering::SeqCst) {
        return Err("close the running game first".into());
    }
    let ctx = sync::Ctx {
        client: &client,
        device_id: device.as_deref(),
        backups: &state.paths.data_dir.join("backups"),
    };
    let r = sync::pick::use_save(&ctx, rom_id, &game, save_id).await;
    if let Ok(rec) = &r {
        store_record(&cache, rom_id, rec);
    }
    state.playing.store(false, Ordering::SeqCst);
    r.map(|_| ()).map_err(err)
}

/// The save state Continue starts from.
#[derive(Serialize)]
pub struct ResumePoint {
    slot: String,
    /// Unix seconds.
    at: i64,
    /// The game's save on the device is newer: the state doesn't have what was saved since.
    behind_save: bool,
}

/// Where Continue would start this game, or None when it can't.
#[tauri::command]
pub async fn resume_point(state: State<'_, AppState>, rom_id: i64) -> Res<Option<ResumePoint>> {
    /// A save this much newer than the state isn't from the same moment.
    const LATER: i64 = 300;
    // The player picks the emulator there, and it only gets the game.
    if cfg!(target_os = "android") {
        return Ok(None);
    }
    let (client, cache) = session_parts(&state).await?;
    let Some(inst) = record(&cache, rom_id) else {
        return Ok(None);
    };
    let (Ok(env), Ok(set)) = (
        game_env(&state, &cache, &inst),
        state_location(&state, &cache, &inst),
    ) else {
        return Ok(None);
    };
    if sync::resume::problem(&env.emu, &env.dirs).is_some() {
        return Ok(None);
    }
    // RomM's only count when Play brings them here first.
    let server = if lock(&state.config).state_sync {
        tokio::time::timeout(Duration::from_secs(10), client.states(rom_id))
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let recs = load_state_records(&cache, rom_id);
    let backups = state.paths.data_dir.join("backups");
    let versions = sync::states::versions(&set, &recs, server, &backups, rom_id).map_err(err)?;
    let Some((v, at)) = sync::resume::best(&versions).and_then(|v| Some((v, v.at?))) else {
        return Ok(None);
    };
    let saved = save_location(&state, &cache, &inst)
        .ok()
        .and_then(|g| match &g.spec {
            // Other kinds of saves don't keep their time when they come from RomM.
            sync::local::SaveSpec::File { .. } => sync::local::modified(&g.spec),
            _ => None,
        })
        .map(|t| time::OffsetDateTime::from(t).unix_timestamp());
    Ok(Some(ResumePoint {
        slot: v.slot.clone(),
        at,
        behind_save: saved.is_some_and(|t| t > at + LATER),
    }))
}

/// A game's save states, for picking one.
#[derive(Serialize)]
pub struct StateList {
    versions: Vec<sync::states::Version>,
    /// RomM couldn't be asked, so its states are missing from the list.
    offline: bool,
}

#[tauri::command]
pub async fn save_states(state: State<'_, AppState>, rom_id: i64) -> Res<StateList> {
    let (client, cache) = session_parts(&state).await?;
    let inst = record(&cache, rom_id).ok_or("this game isn't on the device")?;
    let set = state_location(&state, &cache, &inst)?;
    let server = match tokio::time::timeout(Duration::from_secs(15), client.states(rom_id)).await {
        Ok(Ok(s)) => Some(s),
        Ok(Err(e)) => {
            tracing::warn!("could not list states of rom {rom_id}: {e}");
            None
        }
        Err(_) => None,
    };
    let offline = server.is_none();
    let recs = load_state_records(&cache, rom_id);
    let backups = state.paths.data_dir.join("backups");
    let versions =
        sync::states::versions(&set, &recs, server.unwrap_or_default(), &backups, rom_id)
            .map_err(err)?;
    Ok(StateList { versions, offline })
}

/// Put a version of a save state into its slot (the one there is backed up first).
#[tauri::command]
pub async fn use_state(
    state: State<'_, AppState>,
    rom_id: i64,
    file_name: String,
    source: sync::states::Source,
) -> Res<()> {
    let (client, cache) = session_parts(&state).await?;
    let inst = record(&cache, rom_id).ok_or("this game isn't on the device")?;
    let set = state_location(&state, &cache, &inst)?;
    // Not while a game runs or its states sync.
    if state.playing.swap(true, Ordering::SeqCst) {
        return Err("close the running game first".into());
    }
    let ctx = sync::Ctx {
        client: &client,
        device_id: None,
        backups: &state.paths.data_dir.join("backups"),
    };
    let r = sync::states::put(&ctx, rom_id, &set, &file_name, &source).await;
    state.playing.store(false, Ordering::SeqCst);
    r.map_err(err)
}

/// The player came back to Romulus: upload what changed meanwhile. Android's stand-in for
/// syncing when a game ends.
#[tauri::command]
pub fn sync_saves(app: AppHandle) {
    tauri::async_runtime::spawn(async move { sync_changed_saves(&app).await });
}

/// Upload saves that changed on the Deck since their last sync: ones whose upload
/// failed (RomM was down) and ones played outside Romulus (e.g. from ES-DE). Only games
/// whose save actually changed are contacted. Emits `save-sync` {uploaded, conflicts}.
pub async fn sync_changed_saves(app: &AppHandle) {
    // One at a time, so that two can't upload the same save.
    static SYNCING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = SYNCING.lock().await;
    let state = app.state::<AppState>();
    if !lock(&state.config).save_sync || state.playing.load(Ordering::SeqCst) {
        return;
    }
    let Ok((client, cache)) = session_parts(&state).await else {
        return;
    };
    let ids = lock(&cache).installed_ids().unwrap_or_default();
    let device = client
        .credentials()
        .await
        .and_then(|c| c.device_id().map(str::to_string));
    let backups = state.paths.data_dir.join("backups");
    let (mut uploaded, mut conflicts) = (0u32, 0u32);
    let mut offline = false;
    for rom_id in ids.iter().copied() {
        let Some(inst) = record(&cache, rom_id) else {
            continue;
        };
        let Ok(game) = save_location(&state, &cache, &inst) else {
            continue;
        };
        let rec = load_record(&cache, rom_id);
        if !sync::changed_locally(&game, rec.as_ref()).unwrap_or(false) {
            continue;
        }
        let ctx = sync::Ctx {
            client: &client,
            device_id: device.as_deref(),
            backups: &backups,
        };
        match sync::after(&ctx, rom_id, &game, rec.as_ref()).await {
            Ok(sync::Outcome::Synced { record, changed }) => {
                store_record(&cache, rom_id, &record);
                if changed == Some("uploaded") {
                    uploaded += 1;
                }
            }
            Ok(sync::Outcome::Conflict(_)) => conflicts += 1,
            Err(e) => {
                tracing::info!("save of rom {rom_id} stays pending: {e}");
                // RomM is probably unreachable; no point trying the rest now.
                if matches!(
                    e,
                    sync::Error::Api(
                        romm_api::Error::Network(_)
                            | romm_api::Error::Http {
                                status: 500..=599,
                                ..
                            }
                    )
                ) {
                    offline = true;
                    break;
                }
            }
        }
    }
    // Save states made outside Romulus (or whose upload failed) go up too.
    let mut states = 0usize;
    if lock(&state.config).state_sync && !offline {
        for rom_id in ids {
            let Some(inst) = record(&cache, rom_id) else {
                continue;
            };
            let Ok(set) = state_location(&state, &cache, &inst) else {
                continue;
            };
            let recs = load_state_records(&cache, rom_id);
            if !matches!(sync::states::changed_locally(&set, &recs), Ok(v) if !v.is_empty()) {
                continue;
            }
            let ctx = sync::Ctx {
                client: &client,
                device_id: device.as_deref(),
                backups: &backups,
            };
            match sync_states(&ctx, &cache, rom_id, &set, false).await {
                Ok(sum) => states += sum.uploaded,
                Err(e) => {
                    tracing::info!("states of rom {rom_id} stay pending: {e}");
                    break;
                }
            }
        }
    }
    if states > 0 {
        tracing::info!("background state sync: {states} uploaded");
    }
    if uploaded > 0 || conflicts > 0 {
        tracing::info!("background save sync: {uploaded} uploaded, {conflicts} conflicts");
        let _ = app.emit(
            "save-sync",
            serde_json::json!({ "uploaded": uploaded, "conflicts": conflicts }),
        );
    }
}

fn fmt(t: time::OffsetDateTime) -> String {
    t.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

/// The game has closed: the controller and the focus are Romulus' again.
pub(crate) fn back_to_romulus(app: &AppHandle) {
    let st = app.state::<AppState>();
    let web_gamepad = lock(&st.config).web_gamepad;
    st.input_paused.store(web_gamepad, Ordering::Relaxed);
    if let Some(w) = app.get_webview_window("main") {
        #[cfg(not(target_os = "android"))]
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// Keep a session's play time, here and in RomM. Very short runs are failed starts, not play.
/// It goes to RomM in the background: RomM is slow to take it, and nothing waits on it.
pub(crate) fn keep_session(
    client: &Client,
    cache: &Arc<Mutex<Cache>>,
    rom_id: i64,
    s: &launcher::Session,
) {
    if s.duration_ms < 30_000 {
        return;
    }
    let q = QueuedSession {
        rom_id,
        start_time: fmt(s.start),
        end_time: fmt(s.end),
        duration_ms: s.duration_ms,
    };
    if let Err(e) = lock(cache).queue_play_session(&q) {
        tracing::warn!("could not queue play session: {e}");
    }
    crate::social::log_session(cache, rom_id, s.start, s.duration_ms);
    let (client, cache) = (client.clone(), cache.clone());
    tauri::async_runtime::spawn(async move {
        if let Err(e) = client.mark_played(rom_id).await {
            tracing::warn!("could not update last played: {e}");
        }
        report_play_sessions(&client, &cache).await;
    });
}

/// Send queued play sessions to RomM; they stay queued if that fails (offline).
pub async fn report_play_sessions(client: &Client, cache: &Mutex<Cache>) {
    // One report at a time, so two can't send the same queued sessions.
    static REPORTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = REPORTING.lock().await;
    let queued = match lock(cache).queued_play_sessions() {
        Ok(q) if !q.is_empty() => q,
        _ => return,
    };
    let parse = |s: &str| {
        time::OffsetDateTime::parse(s, &time::format_description::well_known::Rfc3339).ok()
    };
    let mut ids = Vec::new();
    let mut sessions = Vec::new();
    for (id, q) in &queued {
        ids.push(*id);
        if let (Some(start_time), Some(end_time)) = (parse(&q.start_time), parse(&q.end_time)) {
            sessions.push(PlaySession {
                rom_id: q.rom_id,
                start_time,
                end_time,
                duration_ms: q.duration_ms,
            });
        }
    }
    let device = client
        .credentials()
        .await
        .and_then(|c| c.device_id().map(str::to_string));
    let ok = sessions.is_empty()
        || client
            .report_play_sessions(device.as_deref(), &sessions)
            .await
            .is_ok();
    if ok {
        let _ = lock(cache).delete_play_sessions(&ids);
        tracing::info!("reported {} play session(s) to RomM", sessions.len());
    } else {
        tracing::info!(
            "{} play session(s) stay queued until RomM is reachable",
            sessions.len()
        );
    }
}

#[derive(Serialize)]
pub struct BackupVersion {
    /// Folder name: "<time>-<reason>".
    label: String,
}

#[derive(Serialize)]
pub struct GameBackups {
    rom_id: i64,
    title: String,
    /// Its saves sync with RomM (Windows games' don't).
    syncs: bool,
    /// Newest first.
    versions: Vec<BackupVersion>,
}

/// Save backups Romulus made, per game.
#[tauri::command]
pub async fn save_backups(state: State<'_, AppState>) -> Res<Vec<GameBackups>> {
    let (_, cache) = session_parts(&state).await?;
    let root = state.paths.data_dir.join("backups");
    let mut out = Vec::new();
    for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        let Ok(rom_id) = e.file_name().to_string_lossy().parse::<i64>() else {
            continue;
        };
        let mut versions: Vec<BackupVersion> = std::fs::read_dir(e.path())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|v| {
                // Hidden: a backup that was never finished.
                !v.file_name().to_string_lossy().starts_with('.') && v.path().is_dir()
            })
            .map(|v| BackupVersion {
                label: v.file_name().to_string_lossy().into_owned(),
            })
            .collect();
        if versions.is_empty() {
            continue;
        }
        versions.sort_by(|a, b| b.label.cmp(&a.label));
        let title = lock(&cache)
            .rom(rom_id)
            .ok()
            .flatten()
            .map(|(r, _)| r.title)
            .unwrap_or_else(|| format!("Game {rom_id}"));
        out.push(GameBackups {
            rom_id,
            title,
            syncs: record(&cache, rom_id)
                .is_none_or(|i| !launcher::proton::is_install(&i.system_dir)),
            versions,
        });
    }
    out.sort_by_key(|g| g.title.to_lowercase());
    Ok(out)
}

/// Put a backed-up save back (the current one is backed up first). The game must be on
/// the Deck, since that decides where its save lives.
#[tauri::command]
pub async fn restore_backup(state: State<'_, AppState>, rom_id: i64, label: String) -> Res<()> {
    if label.contains(['/', char::from(92)]) || label.starts_with('.') {
        return Err("bad backup name".into());
    }
    let (_, cache) = session_parts(&state).await?;
    let inst =
        record(&cache, rom_id).ok_or("download the game first; its save location depends on it")?;
    if state.playing.load(Ordering::SeqCst) {
        return Err("close the running game first".into());
    }
    let dir = state
        .paths
        .data_dir
        .join("backups")
        .join(rom_id.to_string());
    if launcher::proton::is_install(&inst.system_dir) {
        let game = win_game(&state, &inst);
        tokio::task::spawn_blocking(move || {
            launcher::winsaves::restore(&game, &dir.join(&label), &dir, &sync::run::stamp())
        })
        .await
        .map_err(err)?
        .map_err(err)?;
        tracing::info!("restored a save backup for rom {rom_id}");
        return Ok(());
    }
    let game = save_location(&state, &cache, &inst)?;
    sync::local::restore(&game.spec, &dir.join(&label), &dir, &sync::run::stamp()).map_err(err)?;
    tracing::info!("restored save backup {label} for rom {rom_id}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatpak_fix_quotes_each_folder() {
        assert_eq!(flatpak_fix("a.b.c", &[]), None);
        let paths = [
            std::path::PathBuf::from("/mnt/Games 2/retrodeck/saves"),
            std::path::PathBuf::from("/mnt/Games 2/retrodeck/saves"),
            std::path::PathBuf::from("/data/states"),
        ];
        assert_eq!(
            flatpak_fix("a.b.c", &paths).unwrap(),
            "flatpak override --user --filesystem=\"/mnt/Games 2/retrodeck/saves\" \
             --filesystem=\"/data/states\" a.b.c"
        );
    }
}
