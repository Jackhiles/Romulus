//! What the console's own menu shows for a game, for the big display (`TopScreen.svelte`):
//! a 3DS game's model and tune, read from the game's file (`crates/banner`).

use crate::state::{AppState, lock};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::State;
use tauri::ipc::Response;

/// The game's file, when it is on this device and could have a banner.
async fn file(state: &AppState, rom_id: i64) -> Option<PathBuf> {
    let cache = state.session.read().await.as_ref()?.cache.clone();
    crate::games::launch_file(&cache, rom_id).filter(|p| banner::supported(p))
}

async fn read<T: Send + 'static>(
    file: PathBuf,
    get: impl FnOnce(&banner::Banner) -> banner::Result<T> + Send + 'static,
) -> Option<T> {
    let name = file.display().to_string();
    let read = move || banner::read(&file)?.map(|b| get(&b)).transpose();
    match tauri::async_runtime::spawn_blocking(read).await {
        Ok(Ok(found)) => found,
        // Not worth a message: the box is shown instead.
        Ok(Err(e)) => {
            tracing::debug!("no banner for {name}: {e}");
            None
        }
        Err(e) => {
            tracing::warn!("reading the banner of {name}: {e}");
            None
        }
    }
}

/// The model as `banner::Scene::encode` packs it; nothing when there is none.
#[tauri::command]
pub async fn game_banner(state: State<'_, AppState>, rom_id: i64) -> Result<Response, String> {
    let on = lock(&state.config).banners;
    let found = match file(&state, rom_id).await.filter(|_| on) {
        Some(f) => read(f, |b| b.scene().map(|s| s.encode())).await,
        None => None,
    };
    Ok(Response::new(found.unwrap_or_default()))
}

/// Counts what was asked of [`banner_tune`]: a tune that was read too late isn't played.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// Play the game's tune once; without a game, end the one playing.
#[tauri::command]
pub async fn banner_tune(state: State<'_, AppState>, rom_id: Option<i64>) -> Result<(), String> {
    let turn = ASKED.fetch_add(1, Ordering::SeqCst) + 1;
    // A game's own music goes first.
    let free = || {
        lock(&state.music_for).is_none()
            && !state.playing.load(Ordering::SeqCst)
            && ASKED.load(Ordering::SeqCst) == turn
    };
    let Some(id) = rom_id else {
        if lock(&state.music_for).is_none() {
            state.music.stop();
        }
        return Ok(());
    };
    let on = {
        let c = lock(&state.config);
        c.banners && c.banner_tunes
    };
    if !on || !free() {
        return Ok(());
    }
    if let Some(f) = file(&state, id).await
        && let Some(tune) = read(f, banner::Banner::tune).await
        && free()
    {
        state.music.tune(tune);
    }
    Ok(())
}
