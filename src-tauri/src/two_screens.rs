//! "Play on two screens" in Gaming Mode: switch the Deck to Desktop Mode, play there, and
//! come back (see `launcher::two_screens`). The UI drives it: `two_screens_switch` in
//! Gaming Mode, then in Desktop Mode `two_screens_pending`, `two_screens_check`, the game,
//! and `two_screens_return`.

use crate::state::AppState;
use tauri::{AppHandle, Manager, State};

type Res<T> = Result<T, String>;

#[cfg(not(target_os = "linux"))]
const ONLY: &str = "only on the Steam Deck";

/// Offer it for this game: in Gaming Mode, with a second display connected, for a Wii U or
/// 3DS game whose emulator can use it.
#[tauri::command]
pub async fn two_screens_ready(state: State<'_, AppState>, rom_id: i64) -> Res<bool> {
    #[cfg(target_os = "linux")]
    return Ok(crate::steam::in_gaming_mode()
        && launcher::two_screens::connected(std::path::Path::new("/sys/class/drm")) >= 2
        && crate::games::has_second_screen(&state, rom_id).await
        && launcher::two_screens::can_switch().await);
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (state, rom_id);
        Ok(false)
    }
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn two_screens_switch(_rom_id: i64) -> Res<()> {
    Err(ONLY.into())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn two_screens_pending() -> Res<Option<i64>> {
    Ok(None)
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn two_screens_check() -> Res<()> {
    Err(ONLY.into())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub async fn two_screens_return() -> Res<()> {
    Err(ONLY.into())
}

#[cfg(not(target_os = "linux"))]
#[tauri::command]
pub fn two_screens_stay() {}

#[cfg(not(target_os = "linux"))]
pub fn quit_game(_: AppHandle) {}

/// Is a game open that Romulus can close? In Gaming Mode that is up to Steam's menu, which
/// the desktop doesn't have.
pub fn can_quit(app: &AppHandle) -> bool {
    app.state::<AppState>()
        .game_open
        .load(std::sync::atomic::Ordering::SeqCst)
        && crate::displays::supported()
}

/// The button on the display Romulus still has while a game runs.
#[tauri::command]
pub fn close_game(app: AppHandle) {
    if can_quit(&app) {
        quit_game(app);
    }
}

#[cfg(target_os = "linux")]
pub use deck::*;

#[cfg(target_os = "linux")]
mod deck {
    use super::*;
    use launcher::two_screens as deck;
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    /// Says which game to play in Desktop Mode.
    fn job(state: &AppState) -> PathBuf {
        state.paths.data_dir.join("two-screens.json")
    }

    #[tauri::command]
    pub async fn two_screens_switch(state: State<'_, AppState>, rom_id: i64) -> Res<()> {
        if state.playing.load(Ordering::SeqCst) {
            return Err("a game is already running".into());
        }
        let target = crate::steam::Target::current().map_err(|e| e.to_string())?;
        let id = std::env::var("SteamGameId")
            .ok()
            .and_then(|v| deck::game_id(&v));
        let job = job(&state);
        let script = state.paths.data_dir.join("two-screens.sh");
        let direct = format!("{} {}", target.exe, target.options);
        std::fs::write(&script, deck::start_script(&job, id, direct.trim()))
            .map_err(|e| e.to_string())?;
        std::fs::write(&job, rom_id.to_string()).map_err(|e| e.to_string())?;
        tracing::info!("two screens: switching to Desktop Mode for rom {rom_id}");
        let switched = match deck::set_autostart(&script).await {
            Ok(()) => deck::to_desktop().await,
            Err(e) => Err(e),
        };
        if switched.is_ok() {
            // Switching ends Romulus. Still here after this long: it didn't work.
            tokio::time::sleep(Duration::from_secs(45)).await;
        }
        let _ = std::fs::remove_file(&job);
        if let Err(e) = deck::clear_autostart().await {
            tracing::warn!("two screens: autostart entry not removed: {e}");
        }
        Err(match switched {
            Err(e) => format!("Could not switch to Desktop Mode: {e}"),
            Ok(()) => "The Deck didn't switch to Desktop Mode".into(),
        })
    }

    /// The game to play on two screens, if Romulus was started for that. Asked once.
    #[tauri::command]
    pub async fn two_screens_pending(state: State<'_, AppState>) -> Res<Option<i64>> {
        let job = job(&state);
        let Ok(text) = std::fs::read_to_string(&job) else {
            return Ok(None);
        };
        let fresh = std::fs::metadata(&job)
            .and_then(|m| m.modified())
            .is_ok_and(|t| {
                t.elapsed()
                    .map_or(true, |age| age < Duration::from_secs(600))
            });
        std::fs::remove_file(&job).map_err(|e| e.to_string())?;
        if crate::steam::in_gaming_mode() || !fresh {
            let _ = deck::clear_autostart().await;
            return Ok(None);
        }
        let rom = text.trim().parse().ok();
        state.two_screens.store(rom.is_some(), Ordering::SeqCst);
        Ok(rom)
    }

    /// Wait until both displays and a controller are there. Without a controller the game
    /// could not be played, or left.
    #[tauri::command]
    pub async fn two_screens_check(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
        let (mut displays, mut pad) = (0, false);
        for _ in 0..40 {
            displays = crate::displays::count(&app);
            pad = state.pad_connected.load(Ordering::Relaxed);
            if displays >= 2 && pad {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        tracing::warn!("two screens: {displays} displays, controller: {pad}");
        Err(if displays < 2 {
            "Desktop Mode only shows one display. Check in its display settings that both are on."
        } else {
            "Steam gives Romulus no controller in Desktop Mode, so the game wasn't started."
        }
        .into())
    }

    #[tauri::command]
    pub async fn two_screens_return(state: State<'_, AppState>) -> Res<()> {
        tracing::info!("two screens: back to Gaming Mode");
        if let Err(e) = deck::to_gaming_mode().await {
            tracing::warn!("two screens: {e}");
        } else {
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
        // Still here.
        deck::log_out().await?;
        tokio::time::sleep(Duration::from_secs(30)).await;
        state.two_screens.store(false, Ordering::SeqCst);
        Err("The Deck didn't switch. Use \"Return to Gaming Mode\" on the desktop.".into())
    }

    /// The player wants to stay in Desktop Mode.
    #[tauri::command]
    pub fn two_screens_stay(state: State<'_, AppState>) {
        state.two_screens.store(false, Ordering::SeqCst);
    }

    /// The quit combination was held: close the game's windows, as their close button
    /// does; end RetroDECK if that doesn't help.
    pub fn quit_game(app: AppHandle) {
        tauri::async_runtime::spawn(async move {
            let st = app.state::<AppState>();
            tracing::info!("quitting the game");
            // It has to run to be able to close.
            crate::panel::resume();
            let script = st.paths.cache_dir.join("close-game.js");
            if let Err(e) = launcher::displays::close_games(&script).await {
                tracing::warn!("could not close the game's windows: {e}");
            }
            for _ in 0..20 {
                tokio::time::sleep(Duration::from_millis(500)).await;
                if !st.game_open.load(Ordering::SeqCst) {
                    return;
                }
            }
            if let Err(e) = deck::end_retrodeck().await {
                tracing::warn!("could not end RetroDECK: {e}");
            }
        });
    }
}
