mod achievements;
pub mod app;
mod banner;
mod bios;
mod commands;
pub mod config;
mod displays;
mod eden;
#[cfg(target_os = "linux")]
mod front;
mod games;
#[cfg(not(target_os = "android"))]
mod input;
mod lichii;
mod logging;
mod mobile;
mod music;
pub mod paths;
mod pc;
mod ready;
mod recomp;
mod remote;
mod secrets;
mod social;
mod state;
// Steam is desktop only; on Android only its pure helpers are compiled.
mod panel;
#[cfg_attr(target_os = "android", allow(dead_code))]
mod steam;
mod steam_input;
mod system;
mod trouble;
mod two_screens;

use state::{AppState, lock};
use tauri::Manager;

/// Keeps the log writer alive for the life of the app.
static LOG_GUARD: std::sync::OnceLock<tracing_appender::non_blocking::WorkerGuard> =
    std::sync::OnceLock::new();

/// Folders, settings, logging and the app state.
fn init(paths: paths::Paths) -> AppState {
    if let Err(e) = paths.create_all() {
        eprintln!("could not create app folders: {e}");
    }
    #[allow(unused_mut)]
    let mut config = config::Config::load(&paths.config_file());
    #[cfg(target_os = "android")]
    mobile::adjust_config(&mut config);
    if let Some(g) = logging::init(&paths.log_dir, &config.log_level) {
        let _ = LOG_GUARD.set(g);
    }
    tracing::info!(
        "{} {} starting on {}",
        app::APP_NAME,
        app::VERSION,
        std::env::consts::OS
    );
    let state = AppState::new(paths, config);
    state.save_config();
    state
}

/// Is one of our windows used? With another program in front there is no menu music and the
/// controller is left alone. In Gaming Mode the focus doesn't say that: see front.rs.
fn focused(w: &tauri::Window, on: bool) {
    if steam::in_gaming_mode() {
        return;
    }
    static OURS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let mut ours = lock(&OURS);
    ours.retain(|l| l != w.label());
    if on {
        ours.push(w.label().into());
    }
    w.state::<AppState>()
        .away
        .store(ours.is_empty(), std::sync::atomic::Ordering::Relaxed);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default().plugin(tauri_plugin_clipboard_manager::init());
    #[cfg(not(target_os = "android"))]
    let builder = builder.manage(desktop_start());
    // Android's folders come from Tauri's path API, which needs the running app: the
    // state is created in `setup` there.
    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_android_host::init());
    builder
        .setup(|app| {
            #[cfg(target_os = "linux")]
            steam_input::close_on_signal(app.handle());
            let handle = app.handle().clone();
            #[cfg(target_os = "android")]
            app.manage(init(paths::Paths::from_app(&handle)?));
            let st = app.state::<AppState>();
            let (fullscreen, web_gamepad, server, scale) = {
                let c = lock(&st.config);
                (
                    c.wants_fullscreen(steam::in_gaming_mode()),
                    c.web_gamepad,
                    c.server_url.clone(),
                    c.ui_scale,
                )
            };
            if scale != 100 {
                commands::apply_scale(&handle, scale);
            }
            #[cfg(not(target_os = "android"))]
            {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.set_fullscreen(fullscreen);
                }
                st.input_paused
                    .store(web_gamepad, std::sync::atomic::Ordering::Relaxed);
                input::spawn(
                    handle.clone(),
                    st.input_paused.clone(),
                    st.away.clone(),
                    st.pad_connected.clone(),
                );
                #[cfg(target_os = "linux")]
                if steam::in_gaming_mode() {
                    front::watch(st.away.clone());
                }
                let data_dir = st.paths.data_dir.clone();
                std::thread::spawn(move || steam::ensure_artwork(&data_dir));
                let app = handle.clone();
                std::thread::spawn(move || music::use_pack(&app.state::<AppState>()));
            }
            #[cfg(target_os = "android")]
            let _ = (fullscreen, web_gamepad);
            if let Some(server) = server {
                // Open the cached library before the UI asks for it.
                tauri::async_runtime::block_on(async {
                    if let Err(e) = st.open_session(&server).await {
                        tracing::error!("could not open library for {server}: {e}");
                    }
                });
                // Downloads that were waiting or running when Romulus closed.
                let h = handle.clone();
                tauri::async_runtime::spawn(async move { games::resume_downloads(&h).await });
            }
            // Games sent to this device from RomM (it waits until there is a session).
            remote::start(handle.clone());
            social::start(handle.clone());
            Ok(())
        })
        .on_window_event(|w, e| {
            if let tauri::WindowEvent::Focused(on) = e {
                focused(w, *on);
            }
            if w.label() != "main" {
                return;
            }
            match e {
                tauri::WindowEvent::Focused(_) => steam_input::update(w.app_handle()),
                // The top screen would keep Romulus running.
                tauri::WindowEvent::Destroyed => w.app_handle().exit(0),
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::status,
            commands::set_server,
            commands::pair_start,
            commands::pair_poll,
            commands::password_login,
            commands::sign_out,
            commands::platforms,
            commands::roms,
            commands::rom,
            commands::search,
            commands::filter_roms,
            commands::filter_options,
            commands::similar,
            social::play_stats,
            social::activity,
            social::friends,
            social::friend_history,
            social::notifications,
            social::mark_notifications_read,
            commands::collection,
            commands::romm_collections,
            commands::collection_games,
            commands::is_favourite,
            commands::set_favourite,
            commands::random_rom,
            commands::discover,
            commands::rom_user,
            commands::set_rom_user,
            games::plan_download_all,
            games::download_all,
            games::storage,
            commands::versions,
            commands::set_games_view,
            commands::platform_covers,
            commands::asset,
            commands::asset_cached,
            games::proton_status,
            games::windows_screen,
            games::set_windows_screen,
            commands::refresh_library,
            commands::check_update,
            commands::install_update,
            commands::restart_app,
            commands::whats_new,
            commands::settings,
            commands::update_settings,
            commands::debug_info,
            commands::open_keyboard,
            commands::add_to_steam,
            commands::log_ui,
            system::system_status,
            mobile::storage_access,
            mobile::request_storage_access,
            mobile::set_roms_folder,
            achievements::achievements,
            achievements::achievements_setup,
            banner::game_banner,
            banner::banner_tune,
            music::preview_music,
            music::stop_music,
            music::play_sound,
            music::sound_packs,
            music::open_sound_packs,
            bios::bios_status,
            bios::download_bios,
            eden::eden_status,
            eden::eden_latest,
            eden::install_eden,
            eden::use_eden,
            lichii::lichii_status,
            lichii::lichii_latest,
            lichii::install_lichii,
            lichii::lichii_files,
            games::retrodeck_status,
            games::folder_access,
            games::install_status,
            games::installed_ids,
            games::download_rom,
            games::cancel_download,
            games::downloads,
            games::remove_rom,
            games::play_rom,
            recomp::recomp_status,
            recomp::set_play_with,
            recomp::get_recomp,
            recomp::play_recomp,
            recomp::remove_spare_rom,
            recomp::keep_rom,
            games::save_backups,
            games::restore_backup,
            games::save_states,
            games::sync_saves,
            games::use_state,
            pc::pc_emulators,
            displays::displays,
            displays::top_screen,
            two_screens::two_screens_ready,
            two_screens::two_screens_switch,
            two_screens::two_screens_pending,
            two_screens::two_screens_check,
            two_screens::two_screens_return,
            two_screens::two_screens_stay,
            two_screens::close_game,
            panel::game_control,
            panel::game_pause,
            panel::game_volume,
            games::resume_point,
            games::romm_saves,
            games::use_romm_save,
            games::split_ps2_card,
            games::save_sync_status,
            games::save_cloud_check,
            commands::quit,
        ])
        .build(tauri::generate_context!())
        .expect("error while starting Romulus")
        .run(|_, e| {
            if let tauri::RunEvent::Exit = e {
                // Or a paused game would stay that way.
                panel::end();
                steam_input::release();
            }
        });
}

/// Desktop start: updater clean-up and the WebKitGTK renderer, before any thread starts.
#[cfg(not(target_os = "android"))]
fn desktop_start() -> AppState {
    let state = init(paths::Paths::from_system());
    // Remove what the last self-update left behind.
    updater::cleanup();

    // WebKitGTK's DMA-BUF renderer is much faster (frames stay on the GPU) and is the
    // default; it shows a blank window on some GPU/driver combinations, so Settings →
    // Renderer can switch it off, and ROMULUS_RENDERER=compatible (e.g. in Steam's launch
    // options) always forces the safe path as a way back when nothing is visible.
    let forced_compat = std::env::var("ROMULUS_RENDERER").is_ok_and(|v| v == "compatible");
    let fast = !forced_compat
        && (lock(&state.config).fast_renderer || std::env::var_os("ROMULUS_DMABUF").is_some());
    tracing::info!(
        "renderer: {}",
        if fast { "fast (DMA-BUF)" } else { "compatible" }
    );
    // Set or clear explicitly: a copy started by the self-updater may have inherited the
    // previous copy's value.
    if fast {
        // SAFETY: called before any other thread is started.
        unsafe { std::env::remove_var("WEBKIT_DISABLE_DMABUF_RENDERER") };
    } else {
        // SAFETY: called before any other thread is started.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
    state
}
