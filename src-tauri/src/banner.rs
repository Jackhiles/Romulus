//! What the console's own menu shows for a game, for the big display (`TopScreen.svelte`):
//! a 3DS game's model and tune, a Wii game's channel or a Wii U game's picture and sound,
//! read from the game's file (`crates/banner`).

use crate::state::{AppState, lock};
use banner::Banner;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::State;
use tauri::ipc::Response;

/// Where to read it.
enum Source {
    Game(PathBuf),
    /// A Wii disc's `opening.bnr`.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Opening(PathBuf),
}

/// None when the game isn't on this device or can't have one.
async fn source(state: &AppState, rom_id: i64) -> Option<Source> {
    let cache = state.session.read().await.as_ref()?.cache.clone();
    let game = crate::games::record(&cache, rom_id)?;
    if banner::supported(&game.launch) {
        return Some(Source::Game(game.launch));
    }
    #[cfg(target_os = "linux")]
    if launcher::wii::is_disc(&game.system_dir, &game.launch) {
        let dir = state.paths.cache_dir.join("banners");
        return opening(&dir, rom_id, &game.launch)
            .await
            .map(Source::Opening);
    }
    None
}

/// Taken out of the disc once and kept, until the game's file is another.
#[cfg(target_os = "linux")]
async fn opening(dir: &Path, rom_id: i64, game: &Path) -> Option<PathBuf> {
    let changed = std::fs::metadata(game).and_then(|m| m.modified()).ok()?;
    let changed = changed
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let kept = dir.join(format!("{rom_id}-{changed}.bnr"));
    // One at a time, however fast someone moves through the games.
    static BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _busy = BUSY.lock().await;
    if kept.is_file() {
        return Some(kept);
    }
    match launcher::wii::opening(game, &kept).await {
        Ok(()) => Some(kept),
        Err(e) => {
            tracing::debug!("no channel for {}: {e}", game.display());
            None
        }
    }
}

async fn read<T: Send + 'static>(
    source: Source,
    get: impl FnOnce(&Banner) -> banner::Result<T> + Send + 'static,
) -> Option<T> {
    let (Source::Game(file) | Source::Opening(file)) = &source;
    let name = file.display().to_string();
    let read = move || {
        let found = match source {
            Source::Game(f) => banner::read(&f)?,
            Source::Opening(f) => Some(Banner::from_opening(&std::fs::read(f)?)?),
        };
        found.map(|b| get(&b)).transpose()
    };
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

/// The model or picture as `Banner::picture` packs it; nothing when there is none.
#[tauri::command]
pub async fn game_banner(state: State<'_, AppState>, rom_id: i64) -> Result<Response, String> {
    if !lock(&state.config).banners {
        return Ok(Response::new(Vec::new()));
    }
    let found = match source(&state, rom_id).await {
        Some(s) => read(s, Banner::picture).await,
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
    if let Some(f) = source(&state, id).await
        && let Some(tune) = read(f, Banner::tune).await
        && free()
    {
        state.music.tune(tune);
    }
    Ok(())
}
