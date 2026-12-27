//! A second display while playing in Desktop Mode: the game on one, its second screen (Wii U
//! GamePad, 3DS touch screen) or Romulus' companion screen on the other. How is in
//! `launcher::displays`.

use crate::state::AppState;
use tauri::{AppHandle, Manager, State};

/// Can a second display be used here: the KDE desktop, and how many displays there are.
#[derive(serde::Serialize)]
pub struct Displays {
    supported: bool,
    count: usize,
}

pub(crate) fn count(app: &AppHandle) -> usize {
    app.get_webview_window("main")
        .and_then(|w| w.available_monitors().ok())
        .map_or(0, |m| m.len())
}

#[tauri::command]
pub fn displays(app: AppHandle) -> Displays {
    Displays {
        supported: supported(),
        count: count(&app),
    }
}

fn supported() -> bool {
    #[cfg(target_os = "linux")]
    return launcher::displays::is_kde() && !crate::steam::in_gaming_mode();
    #[cfg(not(target_os = "linux"))]
    false
}

/// How the second display is used for a game.
#[derive(Default, Clone, Copy)]
pub struct Use {
    /// Romulus stays visible (or is behind the game's second screen).
    pub companion: bool,
    /// The emulator has to run as an X11 program.
    pub x11: bool,
}

/// Use the second display for the game about to start, if the player wants that and there
/// is one. `emulator`: the game's, when known.
#[cfg(target_os = "linux")]
pub async fn begin(
    app: &AppHandle,
    state: &State<'_, AppState>,
    emulator: Option<(sync::emulator::Emulator, sync::layout::Dirs)>,
) -> Use {
    use crate::state::lock;
    use launcher::displays::{self, SecondWindow};
    use sync::emulator::Emulator;
    // Left by a run that was cut short.
    end(state).await;
    let mut mode = lock(&state.config).second_display.clone();
    if mode == "off" && state.two_screens.load(std::sync::atomic::Ordering::SeqCst) {
        mode = "auto".into();
    }
    if mode == "off" || !supported() || count(app) < 2 {
        return Use::default();
    }
    let script = state.paths.cache_dir.join("displays.js");
    if let Err(e) = displays::start(&script, mode == "swapped").await {
        tracing::warn!("could not use the second display: {e}");
        return Use::default();
    }
    let mut used = Use {
        companion: true,
        x11: false,
    };
    let second = emulator.and_then(|(emu, dirs)| match emu {
        Emulator::Cemu => Some((SecondWindow::Cemu, dirs.cemu_settings)),
        Emulator::Other { label } if label.starts_with("Azahar") => Some((
            SecondWindow::Azahar,
            dirs.flatpak_data.join("config/azahar-emu/qt-config.ini"),
        )),
        _ => None,
    });
    if let Some((emu, settings)) = second {
        match displays::open_second(emu, &settings, &note(state)) {
            Ok(true) => used.x11 = true,
            Ok(false) => tracing::info!("{emu:?} has no second screen setting yet"),
            Err(e) => tracing::warn!("could not open {emu:?}'s second screen: {e}"),
        }
    }
    used
}

/// Can this emulator show a second screen in a window of its own?
#[cfg(target_os = "linux")]
pub fn has_second(emu: &sync::emulator::Emulator) -> bool {
    use sync::emulator::Emulator;
    match emu {
        Emulator::Cemu => true,
        Emulator::Other { label } => label.starts_with("Azahar"),
        _ => false,
    }
}

/// The game is over: emulator settings back as they were.
#[cfg(target_os = "linux")]
pub async fn end(state: &AppState) {
    if supported() {
        launcher::displays::stop().await;
    }
    if let Err(e) = launcher::displays::restore(&note(state)) {
        tracing::warn!("could not put the emulator's screen setting back: {e}");
    }
}

#[cfg(target_os = "linux")]
fn note(state: &AppState) -> std::path::PathBuf {
    state.paths.data_dir.join("second-screen.json")
}

#[cfg(not(target_os = "linux"))]
pub async fn begin(
    _: &AppHandle,
    _: &State<'_, AppState>,
    _: Option<(sync::emulator::Emulator, sync::layout::Dirs)>,
) -> Use {
    Use::default()
}

#[cfg(not(target_os = "linux"))]
pub async fn end(_: &AppState) {}
