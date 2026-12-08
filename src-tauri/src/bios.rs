//! BIOS commands: what RomM has per system, what is on the device, and downloading the
//! missing files. Placement and checks are in `launcher::bios` (Switch keys and firmware,
//! which go to Eden, in `launcher::switch`).

use crate::games::retrodeck;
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

/// Switch keys and firmware go to Eden, not RetroDECK's `bios` folder.
fn is_switch(slug: &str) -> bool {
    // Android: the player's own emulator app keeps its keys; Romulus doesn't place them.
    slug == launcher::switch::SYSTEM && !cfg!(target_os = "android")
}

fn check(root: &std::path::Path, slug: &str, fw: &romm_api::Firmware) -> BiosState {
    if is_switch(slug) {
        let eden = launcher::switch::Eden::retrodeck(&crate::games::home());
        return launcher::switch::check(&eden, fw);
    }
    bios::check(root, slug, fw)
}

fn install(
    root: &std::path::Path,
    slug: &str,
    fw: &romm_api::Firmware,
    bytes: &[u8],
) -> launcher::Result<std::path::PathBuf> {
    if is_switch(slug) {
        let eden = launcher::switch::Eden::retrodeck(&crate::games::home());
        return launcher::switch::install(&eden, fw, bytes);
    }
    bios::install(root, slug, fw, bytes)
}

fn bios_root(state: &AppState) -> Res<std::path::PathBuf> {
    let rd = retrodeck(state).ok_or("RetroDECK was not found (is the SD card inserted?)")?;
    Ok(rd
        .bios
        .unwrap_or_else(|| rd.roms.parent().unwrap_or(&rd.roms).join("bios")))
}

/// BIOS per system, from RomM, compared with the device.
#[tauri::command]
pub async fn bios_status(state: State<'_, AppState>) -> Res<Vec<BiosSystem>> {
    let (client, cache) = parts(&state).await?;
    let root = bios_root(&state)?;
    let all = client.firmware(None).await.map_err(|e| e.to_string())?;
    let platforms = lock(&cache).platforms_all().map_err(|e| e.to_string())?;
    let mut by: BTreeMap<String, BiosSystem> = BTreeMap::new();
    for fw in all {
        let Some(p) = platforms.iter().find(|p| p.id == fw.platform_id) else {
            continue;
        };
        let sys = by.entry(p.name.clone()).or_insert_with(|| BiosSystem {
            platform_id: p.id,
            name: p.name.clone(),
            slug: p.slug.clone(),
            supported: is_switch(&p.slug) || bios::target_dir(&root, &p.slug).is_some(),
            files: Vec::new(),
        });
        let st = check(&root, &p.slug, &fw);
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
    let root = bios_root(&state)?;
    let slug = lock(&cache)
        .platforms_all()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|p| p.id == platform_id)
        .map(|p| p.slug)
        .ok_or("unknown system")?;
    download_missing(&client, &root, platform_id, &slug).await
}

async fn download_missing(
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
        if check(root, slug, &fw) != BiosState::Missing {
            continue;
        }
        let r = match client.download_firmware(&fw).await {
            Ok(bytes) => install(root, slug, &fw, &bytes)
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
    let eden = launcher::switch::Eden::retrodeck(&crate::games::home());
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
    let root = bios_root(state)?;
    let r = download_missing(&client, &root, platform.id, &platform.slug).await?;
    if r.installed > 0 {
        tracing::info!(
            "placed {} Switch keys/firmware files from RomM",
            r.installed
        );
    }
    Ok(r.installed)
}
