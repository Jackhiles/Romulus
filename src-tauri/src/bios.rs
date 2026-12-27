//! BIOS commands: what RomM has per system, what is on the device, and downloading the
//! missing files. Placement and checks are in `launcher::bios` (Switch keys and firmware,
//! which go to Eden and Lichii, in `launcher::switch`).

use crate::state::{AppState, lock};
use launcher::bios::{self, BiosState};
use serde::Serialize;
use std::collections::BTreeMap;
use tauri::State;

type Res<T> = Result<T, String>;

#[derive(Serialize)]
pub struct BiosFile {
    id: i64,
    name: String,
    size_bytes: u64,
    verified: bool,
    state: BiosState,
}

#[derive(Serialize)]
pub struct BiosSystem {
    platform_id: i64,
    name: String,
    slug: String,
    supported: bool,
    files: Vec<BiosFile>,
}

async fn parts(
    state: &AppState,
) -> Res<(
    romm_api::Client,
    std::sync::Arc<std::sync::Mutex<library_cache::Cache>>,
)> {
    let s = state.session.read().await;
    let s = s.as_ref().ok_or("no server set")?;
    Ok((s.client.clone(), s.cache.clone()))
}

/// Switch keys and firmware go to Eden (Switch 2: Lichii), not RetroDECK's `bios` folder.
fn switch_emulator(state: &AppState, slug: &str) -> Option<launcher::switch::Eden> {
    use launcher::switch::{Eden, SYSTEM, SYSTEM_2};
    // Android: the player's own emulator app keeps its keys; Romulus doesn't place them.
    if cfg!(target_os = "android") {
        return None;
    }
    let home = crate::games::home();
    match slug {
        SYSTEM => Some(crate::games::eden(state)),
        SYSTEM_2 if !cfg!(windows) => Some(Eden::lichii(&home)),
        _ => None,
    }
}

fn check(
    state: &AppState,
    root: &std::path::Path,
    slug: &str,
    fw: &romm_api::Firmware,
) -> BiosState {
    if let Some(eden) = switch_emulator(state, slug) {
        return launcher::switch::check(&eden, fw);
    }
    bios::check(root, slug, fw)
}

fn install(
    state: &AppState,
    root: &std::path::Path,
    slug: &str,
    fw: &romm_api::Firmware,
    bytes: &[u8],
) -> launcher::Result<std::path::PathBuf> {
    if let Some(eden) = switch_emulator(state, slug) {
        return launcher::switch::install(&eden, fw, bytes);
    }
    bios::install(root, slug, fw, bytes)
}

fn bios_root(state: &AppState, slug: &str) -> Res<std::path::PathBuf> {
    crate::games::bios_folder(state, slug).ok_or_else(|| {
        if cfg!(windows) {
            crate::games::NO_LIBRARY.into()
        } else {
            "RetroDECK was not found (is the SD card inserted?)".into()
        }
    })
}

/// BIOS per system, from RomM, compared with the device.
#[tauri::command]
pub async fn bios_status(state: State<'_, AppState>) -> Res<Vec<BiosSystem>> {
    let (client, cache) = parts(&state).await?;
    // Per system: on Windows each emulator has its own folder.
    let mut roots: BTreeMap<String, std::path::PathBuf> = BTreeMap::new();
    let all = client.firmware(None).await.map_err(|e| e.to_string())?;
    let platforms = lock(&cache).platforms_all().map_err(|e| e.to_string())?;
    let mut by: BTreeMap<String, BiosSystem> = BTreeMap::new();
    for fw in all {
        let Some(p) = platforms.iter().find(|p| p.id == fw.platform_id) else {
            continue;
        };
        if !roots.contains_key(&p.slug) {
            roots.insert(p.slug.clone(), bios_root(&state, &p.slug)?);
        }
        let root = &roots[&p.slug];
        let sys = by.entry(p.name.clone()).or_insert_with(|| BiosSystem {
            platform_id: p.id,
            name: p.name.clone(),
            slug: p.slug.clone(),
            supported: switch_emulator(&state, &p.slug).is_some()
                || bios::target_dir(root, &p.slug).is_some(),
            files: Vec::new(),
        });
        let st = check(&state, root, &p.slug, &fw);
        sys.files.push(BiosFile {
            id: fw.id,
            name: fw.file_name,
            size_bytes: fw.file_size_bytes,
            verified: fw.is_verified,
            state: st,
        });
    }
    let mut out: Vec<BiosSystem> = by.into_values().collect();
    for s in &mut out {
        s.files.sort_by_key(|f| f.name.to_lowercase());
    }
    Ok(out)
}

#[derive(Serialize)]
pub struct BiosResult {
    installed: u32,
    failed: Vec<String>,
}

/// Download a system's missing BIOS files. Existing files are never replaced.
#[tauri::command]
pub async fn download_bios(state: State<'_, AppState>, platform_id: i64) -> Res<BiosResult> {
    let (client, cache) = parts(&state).await?;
    let slug = lock(&cache)
        .platforms_all()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|p| p.id == platform_id)
        .map(|p| p.slug)
        .ok_or("unknown system")?;
    let root = bios_root(&state, &slug)?;
    download_missing(&state, &client, &root, platform_id, &slug).await
}

/// Place `platform_id`'s missing files as BIOS of the system `slug`.
async fn download_missing(
    state: &AppState,
    client: &romm_api::Client,
    root: &std::path::Path,
    platform_id: i64,
    slug: &str,
) -> Res<BiosResult> {
    let mut res = BiosResult {
        installed: 0,
        failed: Vec::new(),
    };
    let mut files = client
        .firmware(Some(platform_id))
        .await
        .map_err(|e| e.to_string())?;
    // Newest first: of several firmware or keys versions, the first one placed wins
    // (Eden never mixes firmware versions, and newer keys open older firmware).
    files.sort_by(|a, b| {
        launcher::switch::name_version(&b.file_name)
            .cmp(&launcher::switch::name_version(&a.file_name))
    });
    for fw in files {
        // Checked again for each file: one zip can make others present.
        if check(state, root, slug, &fw) != BiosState::Missing {
            continue;
        }
        let r = match client.download_firmware(&fw).await {
            Ok(bytes) => install(state, root, slug, &fw, &bytes)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        };
        match r {
            Ok(()) => res.installed += 1,
            Err(e) => {
                tracing::warn!("BIOS {} not installed: {e}", fw.file_name);
                res.failed.push(format!("{}: {e}", fw.file_name));
            }
        }
    }
    Ok(res)
}

/// Give Eden its keys and firmware from RomM when it lacks either (desktop). Returns
/// how many files were placed; errors only when RomM can't be asked.
pub async fn ensure_switch(state: &AppState) -> Res<u32> {
    if cfg!(target_os = "android") {
        return Ok(0);
    }
    let eden = crate::games::eden(state);
    if launcher::switch::has_keys(&eden) && eden.has_firmware() {
        return Ok(0);
    }
    let (client, cache) = parts(state).await?;
    let platform = lock(&cache)
        .platforms_all()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|p| p.slug == launcher::switch::SYSTEM);
    let Some(platform) = platform else {
        return Ok(0);
    };
    let root = bios_root(state, &platform.slug)?;
    let r = download_missing(state, &client, &root, platform.id, &platform.slug).await?;
    if r.installed > 0 {
        tracing::info!(
            "placed {} Switch keys/firmware files from RomM",
            r.installed
        );
    }
    Ok(r.installed)
}

/// Give Lichii (Switch 2) its keys and firmware when it lacks either (desktop). It uses
/// the Switch's: RomM's Switch 2 files first, then what Eden has here, then RomM's Switch
/// files. Returns how many files were placed.
pub async fn ensure_switch_2(state: &AppState) -> Res<u32> {
    use launcher::switch::{Eden, SYSTEM, SYSTEM_2, has_keys};
    if cfg!(target_os = "android") {
        return Ok(0);
    }
    let home = crate::games::home();
    let lichii = Eden::lichii(&home);
    let ready = || has_keys(&lichii) && lichii.has_firmware();
    let mut placed = 0;
    let mut problem = None;
    for slug in [SYSTEM_2, SYSTEM] {
        if ready() {
            break;
        }
        if slug == SYSTEM {
            let (to, from) = (lichii.clone(), Eden::retrodeck(&home));
            let copied = tokio::task::spawn_blocking(move || to.fill_from(&from))
                .await
                .map_err(|e| e.to_string())?;
            match copied {
                Ok(n) => placed += n,
                Err(e) => tracing::warn!("could not copy Eden's keys and firmware: {e}"),
            }
            if ready() {
                break;
            }
        }
        match switch_files_from_romm(state, slug).await {
            Ok(n) => placed += n,
            Err(e) => problem = Some(e),
        }
    }
    match problem {
        Some(e) if !ready() => Err(e),
        _ => Ok(placed),
    }
}

/// Place the missing files of RomM's system `slug` for Lichii.
async fn switch_files_from_romm(state: &AppState, slug: &str) -> Res<u32> {
    let (client, cache) = parts(state).await?;
    let platform = lock(&cache)
        .platforms_all()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|p| p.slug == slug);
    let Some(platform) = platform else {
        return Ok(0);
    };
    let root = bios_root(state, &platform.slug)?;
    let r = download_missing(
        state,
        &client,
        &root,
        platform.id,
        launcher::switch::SYSTEM_2,
    )
    .await?;
    Ok(r.installed)
}
