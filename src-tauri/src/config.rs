//! User settings, stored as TOML. Secrets never go here (see `secrets.rs`).

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// RomM base URL, normalized (`https://romm.example.net/`).
    pub server_url: Option<String>,
    /// Username shown in settings (password sign-in only).
    pub username: Option<String>,
    /// Stable id for this install, sent when pairing so RomM recognizes the device.
    pub device_identifier: String,
    /// Log level: error, warn, info, debug, trace.
    pub log_level: String,
    /// Check GitHub for a new version on start.
    pub check_updates: bool,
    /// Start in fullscreen.
    pub fullscreen: bool,
    /// Max size of the cover cache in MB.
    pub cover_cache_mb: u64,
    /// Play music for the focused game.
    pub music: bool,
    /// Music volume, 0-100.
    pub music_volume: u8,
    /// Clicks and chimes when moving around and choosing (played by the UI).
    pub menu_sounds: bool,
    /// Menu sound volume, 0-100.
    pub menu_sounds_volume: u8,
    /// Folder name of the sound pack in use; empty for the built-in sounds.
    pub sound_pack: String,
    /// Play the pack's music in the menus.
    pub menu_music: bool,
    /// On two displays, show a 3DS game as its console's menu does.
    pub banners: bool,
    /// Play the tune that belongs to it.
    pub banner_tunes: bool,
    /// Say when someone else on the RomM server starts a game.
    pub friend_alerts: bool,
    /// Tell RomM what is being played, so others on the server see it.
    pub share_activity: bool,
    /// Show the running game in the user's Discord status.
    pub discord: bool,
    /// Lists whose games are downloaded by themselves (see ready.rs): `playing`, `backlog`,
    /// `favourites`, `collection:<id>`, `smart:<id>`.
    pub keep_ready: Vec<String>,
    /// Sync saves with RomM before and after playing.
    pub save_sync: bool,
    /// Android: save sync was switched on once, when it became available there.
    pub android_save_sync: bool,
    /// Also sync save states (only with states from the same emulator).
    pub state_sync: bool,
    /// Use WebKitGTK's DMA-BUF renderer (default; much faster, but a blank window on
    /// some GPUs, in which case Settings or ROMULUS_RENDERER=compatible switch it off).
    pub fast_renderer: bool,
    /// Use the browser Gamepad API instead of reading the controller natively.
    pub web_gamepad: bool,
    /// Version that last ran, for "what's new" after an update.
    pub last_run_version: Option<String>,
    /// RetroDECK's ROM folder, when detection should be overridden.
    pub retrodeck_roms: Option<String>,
    /// Systems screen layout: carousel, list or grid.
    pub systems_view: String,
    /// Look: "default" (dark) or "handheld" (light, rounded, 3DS/Wii U style).
    pub theme: String,
    /// Highlight colour: auto (the theme's), orange, blue, green, purple, red or pink.
    pub accent: String,
    /// Size of everything on screen, in percent (100, 110, 125, 150).
    pub ui_scale: u16,
    /// Clock in the top bar: auto (the system's format), 12h, 24h or off.
    pub clock: String,
    /// Battery and network in the top bar.
    pub status_bar: bool,
    /// Fewer effects: no screenshot backdrops, no slide and fade animations.
    pub reduce_motion: bool,
    /// Interface: "library" (systems on the left, their games on the right), "classic"
    /// (header, lists and carousels), or a console-style shell:
    /// "shelves" (rows of big tiles) or "showcase" (game art on top, a grid of covers below).
    pub ui_mode: String,
    /// Outside Gaming Mode: a window with a launcher layout for mouse and keyboard
    /// (otherwise Big Picture, the interface for controllers).
    pub desktop_mode: bool,
    /// Games screen layout per platform slug: list, grid, covers or carousel (list when
    /// missing). `*` is the Library interface's, the same for every system.
    pub games_view: std::collections::BTreeMap<String, String>,
    /// With a second display on the KDE desktop: "off", "auto" (the game on the big display,
    /// its second screen or Romulus on the Deck's own) or "swapped".
    pub second_display: String,
    /// Proton build for Windows games (its folder name); the preferred one when unset.
    pub proton: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server_url: None,
            username: None,
            device_identifier: String::new(),
            log_level: "info".into(),
            check_updates: true,
            fullscreen: true,
            cover_cache_mb: 4096,
            fast_renderer: true,
            keep_ready: Vec::new(),
            save_sync: true,
            android_save_sync: false,
            state_sync: true,
            music: true,
            music_volume: 40,
            menu_sounds: true,
            menu_sounds_volume: 50,
            sound_pack: String::new(),
            menu_music: true,
            banners: true,
            banner_tunes: true,
            friend_alerts: true,
            share_activity: true,
            discord: false,
            web_gamepad: false,
            last_run_version: None,
            retrodeck_roms: None,
            systems_view: "carousel".into(),
            theme: "default".into(),
            accent: "auto".into(),
            ui_scale: 100,
            clock: "auto".into(),
            status_bar: true,
            reduce_motion: false,
            ui_mode: "library".into(),
            desktop_mode: true,
            games_view: Default::default(),
            second_display: "off".into(),
            proton: None,
        }
    }
}

impl Config {
    /// Fill the screen? Desktop mode is always a window; Gaming Mode has no desktop mode.
    pub fn wants_fullscreen(&self, gaming_mode: bool) -> bool {
        self.fullscreen && (gaming_mode || !self.desktop_mode)
    }

    /// Load the config, or defaults if the file is missing or unreadable. A broken file is
    /// kept as `config.toml.broken` instead of being overwritten silently.
    pub fn load(path: &Path) -> Self {
        let mut cfg = match std::fs::read_to_string(path) {
            Ok(s) => match toml::from_str(&s) {
                Ok(c) => c,
                Err(e) => {
                    tracing::error!("config file is invalid ({e}); starting with defaults");
                    let _ = std::fs::rename(path, path.with_extension("toml.broken"));
                    Config::default()
                }
            },
            Err(_) => Config::default(),
        };
        // 1 GB was the default before 0.10.5 and nothing else ever set it; it holds
        // fewer covers than a big library has, so browsing kept evicting them.
        if cfg.cover_cache_mb == 1024 {
            cfg.cover_cache_mb = Config::default().cover_cache_mb;
        }
        if cfg.device_identifier.is_empty() {
            use rand::Rng;
            let bytes: [u8; 16] = rand::rng().random();
            cfg.device_identifier = hex::encode(bytes);
        }
        cfg
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_big_picture_fills_the_screen() {
        // (fullscreen setting, desktop mode, Gaming Mode) -> fullscreen window
        for (fullscreen, desktop_mode, gaming_mode, want) in [
            (true, true, false, false),
            (true, false, false, true),
            (true, true, true, true),
            (true, false, true, true),
            (false, true, false, false),
            (false, false, false, false),
            (false, true, true, false),
            (false, false, true, false),
        ] {
            let c = Config {
                fullscreen,
                desktop_mode,
                ..Default::default()
            };
            assert_eq!(
                c.wants_fullscreen(gaming_mode),
                want,
                "fullscreen {fullscreen}, desktop {desktop_mode}, gaming {gaming_mode}"
            );
        }
    }

    #[test]
    fn round_trip_and_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        let mut c = Config::load(&p);
        assert_eq!(c.device_identifier.len(), 32);
        c.server_url = Some("https://romm.example.net/".into());
        c.save(&p).unwrap();
        assert_eq!(Config::load(&p), c);
    }

    #[test]
    fn broken_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("config.toml");
        std::fs::write(&p, "server_url = [").unwrap();
        let c = Config::load(&p);
        assert_eq!(c.server_url, None);
        assert!(dir.path().join("config.toml.broken").exists());
    }
}
