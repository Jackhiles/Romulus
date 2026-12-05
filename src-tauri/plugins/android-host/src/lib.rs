//! The Android side of Romulus: what the Rust code can't do itself on Android.
//!
//! - all-files storage access, so games can go in a shared `ROMs` folder that emulators
//!   (and ES-DE) can read;
//! - opening a downloaded game in an emulator (an Android "open with" intent);
//! - installing a downloaded update (the system package installer).
//!
//! The Kotlin half is in `android/`. On other platforms every call returns
//! [`Error::Unsupported`].

use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, TauriPlugin};
use tauri::{AppHandle, Runtime};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("only available on Android")]
    Unsupported,
    #[error("{0}")]
    Android(String),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageAccess {
    /// Romulus may read and write shared storage.
    pub granted: bool,
    /// Shared storage, normally `/storage/emulated/0`.
    pub root: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallResult {
    /// Android first needs the user to allow Romulus to install apps; its settings page
    /// was opened instead.
    pub needs_permission: bool,
}

#[derive(Serialize)]
struct PathArgs<'a> {
    path: &'a str,
    mime: Option<&'a str>,
}

#[cfg(target_os = "android")]
struct Host<R: Runtime>(tauri::plugin::PluginHandle<R>);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("android-host")
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            {
                use tauri::Manager;
                let handle =
                    _api.register_android_plugin("io.github.jackhiles.romulus.host", "HostPlugin")?;
                _app.manage(Host(handle));
            }
            Ok(())
        })
        .build()
}

#[cfg(target_os = "android")]
fn call<R: Runtime, T: serde::de::DeserializeOwned>(
    app: &AppHandle<R>,
    method: &str,
    args: impl Serialize,
) -> Result<T> {
    use tauri::Manager;
    let host = app
        .try_state::<Host<R>>()
        .ok_or_else(|| Error::Android("the Android bridge is not loaded".into()))?;
    host.0
        .run_mobile_plugin(method, args)
        .map_err(|e| Error::Android(e.to_string()))
}

#[cfg(not(target_os = "android"))]
fn call<R: Runtime, T: serde::de::DeserializeOwned>(
    _app: &AppHandle<R>,
    _method: &str,
    _args: impl Serialize,
) -> Result<T> {
    Err(Error::Unsupported)
}

#[derive(Deserialize)]
struct Empty {}

/// Can Romulus use shared storage, and where is it.
pub fn storage_access<R: Runtime>(app: &AppHandle<R>) -> Result<StorageAccess> {
    call(app, "storageAccess", ())
}

/// Ask for shared storage access (opens Android's settings page or a permission dialog;
/// check again with [`storage_access`] afterwards).
pub fn request_storage_access<R: Runtime>(app: &AppHandle<R>) -> Result<()> {
    call::<R, Empty>(app, "requestStorageAccess", ()).map(|_| ())
}

/// Open `path` in the app the user picks (an emulator).
pub fn open_file<R: Runtime>(app: &AppHandle<R>, path: &str, mime: Option<&str>) -> Result<()> {
    call::<R, Empty>(app, "openFile", PathArgs { path, mime }).map(|_| ())
}

/// Hand the APK at `path` to the system installer.
pub fn install_apk<R: Runtime>(app: &AppHandle<R>, path: &str) -> Result<InstallResult> {
    call(app, "installApk", PathArgs { path, mime: None })
}
