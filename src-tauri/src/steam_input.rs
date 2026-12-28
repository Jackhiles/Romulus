//! Which controller layout Steam uses in Desktop Mode (see `launcher::steam_input`): the
//! gamepad's while Big Picture has the focus or a game runs, Steam's own choice otherwise
//! (so the trackpad is a mouse again on the desktop).

#[cfg(target_os = "linux")]
mod desktop {
    use crate::state::AppState;
    use std::sync::Mutex;
    use std::sync::atomic::Ordering;
    use tauri::{AppHandle, Manager};

    /// What Steam was told last.
    static FORCED: Mutex<bool> = Mutex::new(false);

    /// Romulus' id in Steam, in Desktop Mode, when Steam started it.
    fn app_id() -> Option<u32> {
        if crate::steam::in_gaming_mode() {
            return None;
        }
        launcher::steam_input::app_id(std::env::var("SteamAppId").ok().as_deref())
    }

    fn tell(want: bool) {
        let Some(id) = app_id() else { return };
        let mut forced = crate::state::lock(&FORCED);
        if *forced == want {
            return;
        }
        match launcher::steam_input::set(want.then_some(id)) {
            Ok(()) => *forced = want,
            Err(e) => tracing::warn!("could not tell Steam about the controller: {e}"),
        }
    }

    /// The focus changed, or a game started or ended.
    pub fn update(app: &AppHandle) {
        if app_id().is_none() {
            return;
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            // The focus passes through other windows for a moment.
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            let playing = app.state::<AppState>().playing.load(Ordering::SeqCst);
            let front = app.get_webview_window("main").is_some_and(|w| {
                w.is_focused().unwrap_or(false) && w.is_fullscreen().unwrap_or(false)
            });
            let _ = tauri::async_runtime::spawn_blocking(move || tell(playing || front)).await;
        });
    }

    /// Close properly when asked to from outside (Steam's Stop button), so the layout is
    /// given back.
    pub fn close_on_signal(app: &AppHandle) {
        use tokio::signal::unix::{SignalKind, signal};
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            match signal(SignalKind::terminate()) {
                Ok(mut s) => {
                    s.recv().await;
                    crate::panel::end();
                    release();
                    app.exit(0);
                }
                Err(e) => tracing::warn!("could not listen for the signal to close: {e}"),
            }
        });
    }

    /// Romulus is closing.
    pub fn release() {
        tell(false);
    }
}

#[cfg(target_os = "linux")]
pub use desktop::{close_on_signal, release, update};

#[cfg(not(target_os = "linux"))]
pub fn update(_: &tauri::AppHandle) {}
#[cfg(not(target_os = "linux"))]
pub fn release() {}
