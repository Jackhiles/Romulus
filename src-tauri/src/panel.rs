//! The touch panel for the running game, on the display it doesn't use (see
//! `launcher::controls`; `Companion.svelte` shows it).

use launcher::controls::Control;
use std::path::PathBuf;
use tauri::AppHandle;

/// What the panel can offer for this game.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Offer {
    pub controls: Vec<Control>,
    pub pause: bool,
    /// The system's volume, when it can be changed.
    pub volume: bool,
}

/// The game the panel is for.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub struct Game {
    pub rom_id: i64,
    /// Its emulator's name on RomM; empty when there is none.
    pub emulator: String,
    pub states: Option<sync::states::StateSet>,
    pub save: Option<sync::local::SaveSpec>,
    pub backups: PathBuf,
}

/// Do something in the running game.
#[tauri::command]
pub async fn game_control(app: AppHandle, control: Control) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return linux::control(&app, control).await;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (app, control);
        Err("not on this device".into())
    }
}

/// Pause the running game or let it go on.
#[tauri::command]
pub async fn game_pause(app: AppHandle, paused: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return linux::pause(&app, paused).await;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (app, paused);
        Err("not on this device".into())
    }
}

/// The system's volume (0-100), after setting it when `set` is given.
#[tauri::command]
pub async fn game_volume(set: Option<u8>) -> Result<Option<u8>, String> {
    #[cfg(target_os = "linux")]
    {
        if let Some(v) = set {
            launcher::controls::set_volume(v).await?;
        }
        Ok(launcher::controls::volume().await)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = set;
        Ok(None)
    }
}

#[cfg(target_os = "linux")]
pub use linux::{begin, end, resume};

#[cfg(not(target_os = "linux"))]
pub fn begin(_: Game) -> Offer {
    Offer::default()
}
#[cfg(not(target_os = "linux"))]
pub fn end() {}
#[cfg(not(target_os = "linux"))]
pub fn resume() {}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::state::{AppState, lock};
    use launcher::controls::{self, Keyboard};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tauri::Manager;

    /// The running game, and the keyboard for its shortcuts when it has any.
    type Running = (Arc<Game>, Option<Arc<Keyboard>>);
    static GAME: Mutex<Option<Running>> = Mutex::new(None);
    static PAUSED: AtomicBool = AtomicBool::new(false);

    /// A game starts, with Romulus on the other display.
    pub fn begin(game: Game) -> Offer {
        let mut offers: Vec<Control> = Control::ALL
            .into_iter()
            .filter(|c| controls::key(&game.emulator, *c).is_some())
            // Only what can be backed up first: a state that is replaced, and the save, which
            // the game can replace after going back to an older state.
            .filter(|c| match c {
                Control::SaveState => game.states.is_some(),
                Control::LoadState => game.save.is_some(),
                _ => true,
            })
            .collect();
        let keyboard = if offers.is_empty() {
            None
        } else {
            match Keyboard::new() {
                Ok(k) => Some(Arc::new(k)),
                Err(e) => {
                    tracing::warn!("no game controls: {e}");
                    offers.clear();
                    None
                }
            }
        };
        PAUSED.store(false, Ordering::SeqCst);
        *lock(&GAME) = Some((Arc::new(game), keyboard));
        Offer {
            controls: offers,
            // A Flatpak doesn't see the game's processes.
            pause: !launcher::env::in_flatpak(),
            volume: true,
        }
    }

    /// The game is over, or Romulus closes.
    pub fn end() {
        resume();
        *lock(&GAME) = None;
    }

    /// Let a paused game go on.
    pub fn resume() {
        if PAUSED.swap(false, Ordering::SeqCst) {
            controls::freeze(false);
        }
    }

    /// The touch brought Romulus to the front; the script on the desktop gives the focus
    /// back to the game, which keys and some emulators' pause depend on.
    async fn game_in_front(app: &AppHandle) -> bool {
        for _ in 0..30 {
            tokio::time::sleep(Duration::from_millis(60)).await;
            if app
                .get_webview_window("main")
                .is_some_and(|w| !w.is_focused().unwrap_or(false))
            {
                tokio::time::sleep(Duration::from_millis(150)).await;
                return true;
            }
        }
        false
    }

    fn open(app: &AppHandle) -> bool {
        app.state::<AppState>().game_open.load(Ordering::SeqCst)
    }

    pub async fn pause(app: &AppHandle, paused: bool) -> Result<(), String> {
        if !paused {
            resume();
            return Ok(());
        }
        game_in_front(app).await;
        if !open(app) {
            return Err("The game isn't open".into());
        }
        PAUSED.store(true, Ordering::SeqCst);
        let n = controls::freeze(true);
        tracing::info!("paused the game ({n} processes)");
        Ok(())
    }

    pub async fn control(app: &AppHandle, control: Control) -> Result<(), String> {
        // One at a time: two chords at once would be a third.
        static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _one = ONE.lock().await;
        let Some((game, Some(keyboard))) = lock(&GAME).clone().filter(|_| open(app)) else {
            return Err("The game isn't open".into());
        };
        let key = controls::key(&game.emulator, control).ok_or("Not in this emulator")?;
        if PAUSED.load(Ordering::SeqCst) {
            resume();
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        let g = game.clone();
        let before = tauri::async_runtime::spawn_blocking(move || keep(&g, control))
            .await
            .map_err(|e| e.to_string())??;
        if !game_in_front(app).await {
            return Err("The game isn't in front".into());
        }
        tauri::async_runtime::spawn_blocking(move || keyboard.with_ctrl(key))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        tracing::info!("game control: {control:?}");
        let (Control::SaveState, Some(states)) = (control, &game.states) else {
            return Ok(());
        };
        // Said only when it is true.
        for _ in 0..25 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            if sync::states::newest(states) > before {
                return Ok(());
            }
        }
        Err("The emulator didn't save a state".into())
    }

    /// Copy what this can replace to the backups first: the states, or after loading an
    /// older one, the save. When the newest state was made.
    fn keep(game: &Game, control: Control) -> Result<Option<std::time::SystemTime>, String> {
        let failed = |e: std::io::Error| format!("Could not back up first: {e}");
        match (control, &game.states, &game.save) {
            (Control::SaveState, Some(states), _) => {
                sync::states::keep(states, &game.backups, game.rom_id, "before-saving")
                    .map_err(failed)?;
                Ok(sync::states::newest(states))
            }
            (Control::LoadState, _, Some(save)) => {
                let to = game.backups.join(game.rom_id.to_string());
                let label = format!("{}-before-loading", sync::run::stamp());
                sync::local::backup(save, &to, &label).map_err(failed)?;
                Ok(None)
            }
            _ => Ok(None),
        }
    }
}
