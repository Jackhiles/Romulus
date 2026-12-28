//! The app's name and identity, in one place so a rename touches only this file and
//! `ui/src/lib/app.ts` (plus `productName` in tauri.conf.json).

/// Display name.
pub const APP_NAME: &str = "Romulus";
/// Lowercase id used for folders, the keyring service and log files.
pub const APP_ID: &str = "romulus";
/// GitHub `owner/name` that publishes releases for the updater.
/// The app identifier (tauri.conf.json `identifier`, the Flatpak and Android app id).
pub const APP_IDENTIFIER: &str = "io.github.jackhiles.romulus";
pub const RELEASE_REPO: &str = "Jackhiles/Romulus";
/// Romulus' application ID at Discord (https://discord.com/developers/applications); it is
/// public, not a secret. The application's name there is what Discord shows. Empty: no
/// Discord status, and no setting for it.
pub const DISCORD_APP_ID: &str = "1587194219376681103";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn user_agent() -> String {
    format!("{APP_NAME}/{VERSION}")
}
