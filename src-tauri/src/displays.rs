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

pub(crate) fn supported() -> bool {
    #[cfg(target_os = "linux")]
    return launcher::displays::is_kde() && !crate::steam::in_gaming_mode();
    #[cfg(not(target_os = "linux"))]
    false
}

/// Romulus' second window, on the big display: what the one with the controls shows, large.
#[cfg(target_os = "linux")]
const TOP: &str = "top";

/// The player's choice for the second display ("off", "auto" or "swapped").
#[cfg(target_os = "linux")]
fn mode(state: &AppState) -> String {
    let mode = crate::state::lock(&state.config).second_display.clone();
    if mode == "off" && state.two_screens.load(std::sync::atomic::Ordering::SeqCst) {
        return "auto".into();
    }
    mode
}

/// Open (`show`) or close the top screen; it only opens when a second display is there and
/// switched on. True when it is open. The UI asks again now and then, so displays can come
/// and go.
#[tauri::command]
pub async fn top_screen(
    app: AppHandle,
    state: State<'_, AppState>,
    show: bool,
) -> Result<bool, String> {
    #[cfg(target_os = "linux")]
    return open_top(&app, &state, show).await;
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (app, state, show);
        Ok(false)
    }
}

#[cfg(target_os = "linux")]
async fn open_top(app: &AppHandle, state: &AppState, show: bool) -> Result<bool, String> {
    /// The choice the windows were placed for; also lets one call through at a time.
    static PLACED: tokio::sync::Mutex<Option<String>> = tokio::sync::Mutex::const_new(None);
    let mut placed = PLACED.lock().await;
    let mode = mode(state);
    let show = show && mode != "off" && supported() && count(app) >= 2;
    let window = app.get_webview_window(TOP);
    if !show {
        if let Some(w) = window {
            launcher::displays::stop_browsing().await;
            let _ = w.destroy();
        }
        *placed = None;
        return Ok(false);
    }
    if window.is_none() {
        tauri::WebviewWindowBuilder::new(app, TOP, tauri::WebviewUrl::default())
            // The KWin script knows it by this name.
            .title(format!("{} top screen", crate::app::APP_NAME))
            .inner_size(1280.0, 720.0)
            .decorations(false)
            .focused(false)
            .background_color(tauri::window::Color(13, 15, 20, 255))
            .build()
            .map_err(|e| e.to_string())?;
    } else if placed.as_ref() == Some(&mode) {
        return Ok(true);
    }
    let script = state.paths.cache_dir.join("top-screen.js");
    let what = launcher::displays::Use::Browsing;
    if let Err(e) = launcher::displays::start(&script, what, mode == "swapped").await {
        tracing::warn!("could not place the top screen: {e}");
    }
    *placed = Some(mode);
    Ok(true)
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
    use launcher::displays::{self, SecondWindow};
    use sync::emulator::Emulator;
    // Left by a run that was cut short.
    end(state).await;
    let mode = mode(state);
    if mode == "off" || !supported() || count(app) < 2 {
        return Use::default();
    }
    let script = state.paths.cache_dir.join("displays.js");
    let split = emulator.as_ref().is_some_and(|(emu, _)| is_ds(emu));
    let what = if split {
        displays::Use::SplitGame
    } else {
        displays::Use::Game
    };
    // Behind the part of a DS game that is on the big display.
    if split && let Err(e) = open_top(app, state, true).await {
        tracing::warn!("could not open the top screen: {e}");
    }
    if let Err(e) = displays::start(&script, what, mode == "swapped").await {
        tracing::warn!("could not use the second display: {e}");
        return Use::default();
    }
    let mut used = Use {
        companion: true,
        x11: false,
    };
    let second = emulator.and_then(|(emu, dirs)| match emu {
        Emulator::Cemu => Some((SecondWindow::Cemu, dirs.cemu_settings)),
        Emulator::Other { label } if label.starts_with("Azahar") => {
            Some((SecondWindow::Azahar, dirs.azahar_settings))
        }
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

/// A DS emulator, which shows both screens in one window.
#[cfg(target_os = "linux")]
fn is_ds(emu: &sync::emulator::Emulator) -> bool {
    matches!(emu, sync::emulator::Emulator::RetroArch { core }
        if core.starts_with("desmume") || core.starts_with("melonds"))
}

/// Can this emulator use both displays?
#[cfg(target_os = "linux")]
pub fn has_second(emu: &sync::emulator::Emulator) -> bool {
    use sync::emulator::Emulator;
    match emu {
        Emulator::Cemu => true,
        Emulator::RetroArch { .. } => is_ds(emu),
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
