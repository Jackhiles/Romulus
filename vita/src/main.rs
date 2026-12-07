//! Romulus for the PS Vita: browse a RomM library, download games and play them in
//! RetroArch (or Adrenaline for PSP). Also runs on a PC for development.

mod app;
mod backend;
mod gfx;
mod input;
mod platform;
#[cfg(target_os = "vita")]
mod shims;
mod store;
mod systems;

use library_cache::Cache;
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

/// Only one log file, replaced on each start (the memory card is slow).
fn start_logging(data: &std::path::Path) {
    let _ = std::fs::create_dir_all(data);
    let Ok(file) = std::fs::File::create(data.join("romulus.log")) else {
        return;
    };
    let level = if cfg!(debug_assertions) {
        tracing::Level::DEBUG
    } else {
        tracing::Level::INFO
    };
    let _ = tracing_subscriber::fmt()
        .with_writer(Mutex::new(file))
        .with_ansi(false)
        .with_max_level(level)
        .try_init();
}

fn main() {
    let data = platform::data_dir();
    start_logging(&data);
    std::panic::set_hook(Box::new(|info| {
        tracing::error!("crashed: {info}");
    }));
    tracing::info!("Romulus {} starting", env!("CARGO_PKG_VERSION"));
    if let Err(e) = run(data) {
        tracing::error!("{e}");
    }
}

/// The Vita's file system has no POSIX record locks, so SQLite's default unix VFS
/// can't lock its database. Only Romulus opens the file, so use the lock-free variant.
#[cfg(target_os = "vita")]
fn sqlite_without_locks() {
    use rusqlite::ffi;
    // SAFETY: called once at start, before any connection; the VFS is static in SQLite.
    unsafe {
        let vfs = ffi::sqlite3_vfs_find(c"unix-none".as_ptr());
        if vfs.is_null() {
            tracing::warn!("SQLite has no unix-none VFS");
        } else {
            ffi::sqlite3_vfs_register(vfs, 1);
        }
    }
}

fn run(data: std::path::PathBuf) -> Result<(), String> {
    #[cfg(target_os = "vita")]
    sqlite_without_locks();
    let cache = Cache::open(&data.join("library.sqlite")).map_err(|e| e.to_string())?;
    let cache = Arc::new(Mutex::new(cache));

    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let window = video
        .window("Romulus", gfx::W as u32, gfx::H as u32)
        .position_centered()
        .build()
        .map_err(|e| e.to_string())?;
    let canvas = window
        .into_canvas()
        .accelerated()
        .present_vsync()
        .build()
        .map_err(|e| e.to_string())?;
    let mut g = gfx::Gfx::new(canvas)?;

    // The Vita's own controls are joystick 0; on a PC, any game controller.
    let js = sdl.joystick()?;
    let gc = sdl.game_controller()?;
    let mut _sticks = vec![];
    let mut _pads = vec![];
    for i in 0..js.num_joysticks().unwrap_or(0) {
        if !cfg!(target_os = "vita") && gc.is_game_controller(i) {
            if let Ok(p) = gc.open(i) {
                _pads.push(p);
            }
        } else if let Ok(j) = js.open(i) {
            _sticks.push(j);
        }
    }

    let (evt_tx, evt_rx) = mpsc::channel();
    let be = backend::start(data, cache.clone(), evt_tx);
    let mut app = app::App::new(cache, be);
    let mut input = input::Input::default();
    let mut events = sdl.event_pump()?;
    let text_input = video.text_input();
    let mut actions = Vec::new();

    'main: loop {
        let frame_start = Instant::now();
        for e in events.poll_iter() {
            // Typing an address on a PC: keys edit the text instead of navigating.
            if app.editing() && !cfg!(target_os = "vita") {
                match e {
                    Event::KeyDown {
                        keycode: Some(Keycode::Backspace),
                        ..
                    } => {
                        app.text(String::new(), true);
                        continue;
                    }
                    Event::KeyDown {
                        keycode: Some(Keycode::Return | Keycode::Escape),
                        ..
                    } => {}
                    Event::KeyDown { .. } | Event::KeyUp { .. } => continue,
                    _ => {}
                }
            }
            if !input.event(&e, &mut actions) {
                break 'main;
            }
        }
        if let Some(t) = input.text.take() {
            app.text(t, false);
        }
        input.tick(&mut actions);
        for a in actions.drain(..) {
            app.action(a);
        }
        while let Ok(e) = evt_rx.try_recv() {
            app.event(e);
        }
        match app.wants_text.take() {
            Some(true) => text_input.start(),
            Some(false) => text_input.stop(),
            None => {}
        }
        if app.quit {
            break;
        }
        app.draw(&mut g);
        g.present();
        // vsync paces the loop; this guards against a renderer without it.
        let spent = frame_start.elapsed();
        if spent < Duration::from_millis(15) {
            std::thread::sleep(Duration::from_millis(16) - spent);
        }
    }
    tracing::info!("quitting");
    Ok(())
}
