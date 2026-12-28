//! Tauri commands: thin wrappers that validate input, call the crates and turn errors
//! into messages for the UI. Logic lives in the crates.

use crate::app::{self, APP_NAME, RELEASE_REPO, VERSION};
use crate::secrets::Store;
use crate::state::{AppState, lock};
use library_cache::{
    CollectionRow, DiscoverPool, PlatformRow, RefreshProgress, RomRow, SortOrder, UserList,
};
use romm_api::{DeviceInfo, DevicePoll};
use serde::Serialize;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager, State};

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(Serialize)]
pub struct Status {
    app_name: &'static str,
    version: &'static str,
    server_url: Option<String>,
    signed_in: bool,
    credential_store: Option<Store>,
    rom_count: i64,
    /// Unix seconds of the last successful library refresh.
    last_sync_at: Option<i64>,
    refreshing: bool,
    updatable: bool,
    fullscreen: bool,
    in_steam: bool,
    gaming_mode: bool,
    /// "linux" or "android": the UI hides what doesn't apply.
    platform: &'static str,
    /// The running game can show in Discord.
    discord: bool,
}

#[tauri::command]
pub async fn status(state: State<'_, AppState>) -> Res<Status> {
    let session = state.session.read().await;
    let (rom_count, last_sync_at) = match session.as_ref() {
        Some(s) => {
            let c = lock(&s.cache);
            (
                c.rom_count().unwrap_or(0),
                c.meta("last_sync_at")
                    .ok()
                    .flatten()
                    .and_then(|v| v.parse().ok()),
            )
        }
        None => (0, None),
    };
    Ok(Status {
        app_name: APP_NAME,
        version: VERSION,
        server_url: session.as_ref().map(|s| s.server.clone()),
        signed_in: session.as_ref().is_some_and(|s| s.signed_in),
        credential_store: session.as_ref().and_then(|s| s.store),
        rom_count,
        last_sync_at,
        refreshing: state.refreshing.load(Ordering::Relaxed),
        updatable: updater::updatable().is_ok(),
        fullscreen: lock(&state.config).fullscreen,
        in_steam: !cfg!(target_os = "android") && crate::steam::has_shortcut(),
        gaming_mode: !cfg!(target_os = "android") && crate::steam::in_gaming_mode(),
        platform: std::env::consts::OS,
        discord: !cfg!(target_os = "android") && !app::DISCORD_APP_ID.is_empty(),
    })
}

#[derive(Serialize)]
pub struct ServerInfo {
    url: String,
    version: String,
}

/// Check that `url` is a RomM server and make it the current server.
#[tauri::command]
pub async fn set_server(state: State<'_, AppState>, url: String) -> Res<ServerInfo> {
    let base = romm_api::normalize_server_url(&url).map_err(err)?;
    let probe = romm_api::Client::new(base.clone(), &app::user_agent()).map_err(err)?;
    let hb = probe
        .heartbeat()
        .await
        .map_err(|e| format!("{} doesn't look like a RomM server: {e}", base))?;
    state.open_session(base.as_str()).await?;
    {
        let mut cfg = lock(&state.config);
        cfg.server_url = Some(base.to_string());
    }
    state.save_config();
    tracing::info!("server set to {base} (RomM {})", hb.system.version);
    Ok(ServerInfo {
        url: base.to_string(),
        version: hb.system.version,
    })
}

#[derive(Serialize)]
pub struct PairInfo {
    device_code: String,
    user_code: String,
    url: String,
    expires_in: u64,
    interval: u64,
}

#[tauri::command]
pub async fn pair_start(state: State<'_, AppState>) -> Res<PairInfo> {
    let session = state.session.read().await;
    let s = session.as_ref().ok_or("set a server first")?;
    let id = lock(&state.config).device_identifier.clone();
    let host = std::fs::read_to_string("/etc/hostname").unwrap_or_default();
    let name = match host.trim() {
        "" => "Steam Deck".to_string(),
        h => format!("{APP_NAME} on {h}"),
    };
    let info = DeviceInfo {
        client_device_identifier: &id,
        name: &name,
        client: APP_NAME,
        platform: "SteamOS",
        client_version: VERSION,
    };
    let init = s.client.device_auth_init(&info).await.map_err(err)?;
    Ok(PairInfo {
        url: s.client.verification_url(&init),
        device_code: init.device_code,
        user_code: init.user_code,
        expires_in: init.expires_in,
        interval: init.interval,
    })
}

/// One poll of the pairing flow: "pending", "slow_down", "approved", "denied" or "expired".
#[tauri::command]
pub async fn pair_poll(state: State<'_, AppState>, device_code: String) -> Res<&'static str> {
    let poll = {
        let session = state.session.read().await;
        let s = session.as_ref().ok_or("set a server first")?;
        s.client.device_auth_poll(&device_code).await.map_err(err)?
    };
    Ok(match poll {
        DevicePoll::Pending => "pending",
        DevicePoll::SlowDown => "slow_down",
        DevicePoll::Denied => "denied",
        DevicePoll::Expired => "expired",
        DevicePoll::Approved(creds) => {
            state.sign_in(creds).await?;
            tracing::info!("paired with RomM");
            "approved"
        }
    })
}

#[tauri::command]
pub async fn password_login(
    state: State<'_, AppState>,
    username: String,
    password: String,
) -> Res<()> {
    let creds = {
        let session = state.session.read().await;
        let s = session.as_ref().ok_or("set a server first")?;
        s.client
            .password_login(username.trim(), &password)
            .await
            .map_err(|e| match e {
                romm_api::Error::Unauthorized => "Wrong username or password.".to_string(),
                romm_api::Error::Forbidden(d) => format!("RomM refused the sign-in: {d}"),
                e => e.to_string(),
            })?
    };
    state.sign_in(creds).await?;
    lock(&state.config).username = Some(username.trim().to_string());
    state.save_config();
    Ok(())
}

#[tauri::command]
pub async fn sign_out(state: State<'_, AppState>) -> Res<()> {
    let mut session = state.session.write().await;
    if let Some(s) = session.as_mut() {
        state.secrets.clear(&s.server);
        s.client.set_credentials(None).await;
        s.signed_in = false;
        s.user_id = None;
        s.store = None;
    }
    lock(&state.config).username = None;
    state.save_config();
    Ok(())
}

// ---- library (all from the local cache) ------------------------------------------------

async fn with_cache<T: Send + 'static>(
    state: &State<'_, AppState>,
    f: impl FnOnce(&library_cache::Cache) -> library_cache::Result<T> + Send + 'static,
) -> Res<T> {
    let cache = {
        let session = state.session.read().await;
        session.as_ref().ok_or("no server set")?.cache.clone()
    };
    tokio::task::spawn_blocking(move || f(&lock(&cache)))
        .await
        .map_err(err)?
        .map_err(err)
}

#[tauri::command]
pub async fn platforms(state: State<'_, AppState>) -> Res<Vec<PlatformRow>> {
    with_cache(&state, |c| c.platforms()).await
}

#[tauri::command]
pub async fn roms(
    state: State<'_, AppState>,
    platform_id: i64,
    order: Option<SortOrder>,
) -> Res<Vec<RomRow>> {
    with_cache(&state, move |c| {
        c.roms(platform_id, order.unwrap_or_default())
    })
    .await
}

#[derive(Serialize)]
pub struct RomDetail {
    #[serde(flatten)]
    row: RomRow,
    data: serde_json::Value,
}

/// Cached detail for one ROM (the list schema, which has summary, metadata and
/// screenshots).
#[tauri::command]
pub async fn rom(state: State<'_, AppState>, id: i64) -> Res<Option<RomDetail>> {
    let r = with_cache(&state, move |c| c.rom(id)).await?;
    Ok(r.map(|(row, data)| RomDetail { row, data }))
}

/// Remember the games layout for one platform.
#[tauri::command]
pub fn set_games_view(state: State<'_, AppState>, platform: String, view: String) -> Res<()> {
    if !["list", "grid", "covers", "carousel"].contains(&view.as_str()) {
        return Err("unknown games view".into());
    }
    lock(&state.config).games_view.insert(platform, view);
    state.save_config();
    Ok(())
}

/// A few cover paths per platform, for the systems screen.
#[tauri::command]
pub async fn platform_covers(
    state: State<'_, AppState>,
    per_platform: usize,
) -> Res<std::collections::HashMap<i64, Vec<String>>> {
    with_cache(&state, move |c| c.platform_covers(per_platform.min(12))).await
}

/// Other versions of a game (itself included), best first.
#[tauri::command]
pub async fn versions(state: State<'_, AppState>, rom_id: i64) -> Res<Vec<RomRow>> {
    with_cache(&state, move |c| c.versions_of(rom_id)).await
}

/// A random game with cover art.
#[tauri::command]
pub async fn random_rom(state: State<'_, AppState>) -> Res<Option<RomRow>> {
    with_cache(&state, |c| c.random_rom()).await
}

/// Discovery mode: a shuffled list of games to flick through.
#[tauri::command]
pub async fn discover(state: State<'_, AppState>, pool: DiscoverPool) -> Res<Vec<i64>> {
    with_cache(&state, move |c| c.discover(pool, 500)).await
}

/// RomM collections, favourites first.
#[tauri::command]
pub async fn romm_collections(state: State<'_, AppState>) -> Res<Vec<CollectionRow>> {
    with_cache(&state, |c| c.collections()).await
}

/// Games of a RomM collection (`smart`: a rule-based one) that are in the library.
#[tauri::command]
pub async fn collection_games(
    state: State<'_, AppState>,
    smart: bool,
    id: i64,
) -> Res<Vec<RomRow>> {
    with_cache(&state, move |c| c.collection_roms(smart, id)).await
}

#[tauri::command]
pub async fn is_favourite(state: State<'_, AppState>, rom_id: i64) -> Res<bool> {
    with_cache(&state, move |c| {
        Ok(c.favourites()?.is_some_and(|f| f.rom_ids.contains(&rom_id)))
    })
    .await
}

fn collection_err(e: romm_api::Error) -> String {
    match e {
        romm_api::Error::Forbidden(_) => "RomM didn't allow changing favourites: sign out in Settings and pair again to give Romulus that permission".into(),
        e => e.to_string(),
    }
}

/// This user's RomM data for a game (`rom_user`: now playing, backlog, status, rating),
/// from the cache.
#[tauri::command]
pub async fn rom_user(state: State<'_, AppState>, rom_id: i64) -> Res<Option<serde_json::Value>> {
    with_cache(&state, move |c| c.rom_user(rom_id)).await
}

/// Change this user's RomM data for a game (only the fields in `patch`), then cache what
/// RomM returns.
#[tauri::command]
pub async fn set_rom_user(
    state: State<'_, AppState>,
    rom_id: i64,
    patch: serde_json::Value,
) -> Res<serde_json::Value> {
    const FIELDS: &[&str] = &["now_playing", "backlogged", "status", "rating"];
    let ok = patch
        .as_object()
        .is_some_and(|o| !o.is_empty() && o.keys().all(|k| FIELDS.contains(&k.as_str())));
    if !ok {
        return Err("unsupported game data change".into());
    }
    let (client, cache) = {
        let session = state.session.read().await;
        let s = session.as_ref().ok_or("no server set")?;
        (s.client.clone(), s.cache.clone())
    };
    let user = client
        .update_rom_user(rom_id, &patch)
        .await
        .map_err(|e| match e {
            romm_api::Error::Forbidden(_) => {
                "RomM didn't allow this change: sign out in Settings and pair again".to_string()
            }
            e => e.to_string(),
        })?;
    lock(&cache).set_rom_user(rom_id, &user).map_err(err)?;
    Ok(user)
}

/// Add a game to Favourites on RomM, or take it out, creating the collection the first
/// time. Returns whether it is a favourite now.
#[tauri::command]
pub async fn set_favourite(state: State<'_, AppState>, rom_id: i64, on: bool) -> Res<bool> {
    let (client, cache) = {
        let session = state.session.read().await;
        let s = session.as_ref().ok_or("no server set")?;
        (s.client.clone(), s.cache.clone())
    };
    let fav = lock(&cache).favourites().map_err(err)?;
    let id = match fav {
        Some(f) => f.id,
        None if on => client.create_favourites().await.map_err(collection_err)?.id,
        None => return Ok(false),
    };
    let mut updated = client
        .collection_roms(id, &[rom_id], on)
        .await
        .map_err(collection_err)?;
    updated.is_favorite = true;
    lock(&cache).upsert_collection(&updated).map_err(err)?;
    Ok(updated.rom_ids.contains(&rom_id))
}

/// Automatic collections: "recent" (continue playing) or "installed" (on this Deck).
#[tauri::command]
pub async fn collection(state: State<'_, AppState>, kind: String) -> Res<Vec<RomRow>> {
    match kind.as_str() {
        "recent" => with_cache(&state, |c| c.recently_played(60)).await,
        "installed" => with_cache(&state, |c| c.installed_roms()).await,
        "playing" => with_cache(&state, |c| c.user_list(UserList::Playing)).await,
        "backlog" => with_cache(&state, |c| c.user_list(UserList::Backlog)).await,
        "recommended" => with_cache(&state, |c| c.recommended()).await,
        _ => Err("unknown collection".into()),
    }
}

/// Games like this one, from RomM when it answers quickly, else as last fetched. Empty
/// when RomM has no such list (before 5.4) or none is cached.
#[tauri::command]
pub async fn similar(state: State<'_, AppState>, rom_id: i64) -> Res<Vec<RomRow>> {
    let (client, cache) = crate::games::session_parts(&state).await?;
    let fresh = tokio::time::timeout(
        std::time::Duration::from_secs(8),
        client.similar(rom_id, 12),
    )
    .await;
    match fresh {
        Ok(Ok(ids)) => {
            if let Err(e) = lock(&cache).set_similar(rom_id, &ids) {
                tracing::warn!("could not store similar games: {e}");
            }
        }
        Ok(Err(romm_api::Error::NotFound)) => {}
        Ok(Err(e)) => tracing::debug!("similar games: {e}"),
        Err(_) => tracing::debug!("similar games: RomM did not answer in time"),
    }
    let rows = lock(&cache).similar(rom_id).map_err(|e| e.to_string())?;
    Ok(rows.unwrap_or_default())
}

/// The listed games a filter keeps, in order.
#[tauri::command]
pub async fn filter_roms(
    state: State<'_, AppState>,
    ids: Vec<i64>,
    filter: library_cache::RomFilter,
) -> Res<Vec<i64>> {
    with_cache(&state, move |c| c.filter_roms(&ids, &filter)).await
}

/// The genres, regions and so on the listed games have, for the filter menu.
#[tauri::command]
pub async fn filter_options(
    state: State<'_, AppState>,
    ids: Vec<i64>,
) -> Res<library_cache::FilterOptions> {
    with_cache(&state, move |c| c.filter_options(&ids)).await
}

#[tauri::command]
pub async fn search(state: State<'_, AppState>, query: String) -> Res<Vec<RomRow>> {
    with_cache(&state, move |c| c.search(&query, 200)).await
}

/// Local file for a server asset if it is on disk already; never downloads. The UI asks
/// this first, outside its download queue, so cached art shows at once even while slow
/// downloads fill the queue.
#[tauri::command]
pub async fn asset_cached(state: State<'_, AppState>, path: String) -> Res<Option<String>> {
    if !path.starts_with('/') || path.contains("..") {
        return Err("bad asset path".into());
    }
    let session = state.session.read().await;
    let s = session.as_ref().ok_or("no server set")?;
    Ok(s.covers
        .cached(&path)
        .map(|f| f.to_string_lossy().into_owned()))
}

/// Local file for a server asset (cover, screenshot), downloading it if needed. The UI
/// shows it through Tauri's asset protocol.
#[tauri::command]
pub async fn asset(state: State<'_, AppState>, path: String) -> Res<String> {
    if !path.starts_with('/') || path.contains("..") {
        return Err("bad asset path".into());
    }
    let (client, covers) = {
        let session = state.session.read().await;
        let s = session.as_ref().ok_or("no server set")?;
        if let Some(f) = s.covers.cached(&path) {
            return Ok(f.to_string_lossy().into_owned());
        }
        (s.client.clone(), s.covers.clone())
    };
    match covers.get(&client, &path).await {
        Ok(f) => Ok(f.to_string_lossy().into_owned()),
        Err(e) => {
            tracing::warn!("asset {path} failed: {e}");
            Err(err(e))
        }
    }
}

/// Store RomM's recommendations for "Picked for you" (RomM 5.5+; older servers have
/// none, and the collection stays hidden).
async fn refresh_recommendations(
    client: &romm_api::Client,
    cache: &std::sync::Mutex<library_cache::Cache>,
) {
    match client.recommendations(40).await {
        Ok(ids) => {
            if let Err(e) = lock(cache).set_recommended(&ids) {
                tracing::warn!("could not store recommendations: {e}");
            }
        }
        Err(romm_api::Error::NotFound) => {}
        Err(e) => tracing::debug!("no recommendations: {e}"),
    }
}

/// Start a background library refresh. Progress arrives as `refresh` events:
/// `{stage: ...}` while running, then `{stage: "done", stats}` or `{stage: "error", message}`.
#[tauri::command]
pub async fn refresh_library(app: AppHandle, state: State<'_, AppState>) -> Res<bool> {
    let (client, cache, covers) = {
        let session = state.session.read().await;
        let s = session.as_ref().ok_or("no server set")?;
        if !s.signed_in {
            return Err("not signed in".into());
        }
        (s.client.clone(), s.cache.clone(), s.covers.clone())
    };
    if state.refreshing.swap(true, Ordering::SeqCst) {
        return Ok(false);
    }
    tauri::async_runtime::spawn(async move {
        let progress_app = app.clone();
        let result = library_cache::refresh(&client, &cache, move |p: RefreshProgress| {
            let _ = progress_app.emit("refresh", &p);
        })
        .await;
        let st = app.state::<AppState>();
        st.refreshing.store(false, Ordering::SeqCst);
        match result {
            Ok(stats) => {
                // A good moment to send play sessions and saves recorded while offline.
                crate::games::report_play_sessions(&client, &cache).await;
                crate::games::sync_changed_saves(&app).await;
                crate::achievements::refresh_progress(&client, &cache).await;
                refresh_recommendations(&client, &cache).await;
                crate::social::refresh_play_log(&client, &cache).await;
                crate::ready::run(&app).await;
                let _ = app.emit(
                    "refresh",
                    serde_json::json!({"stage": "done", "stats": stats}),
                );
            }
            Err(e) => {
                tracing::warn!("library refresh failed: {e}");
                let msg = match &e {
                    library_cache::Error::Api(romm_api::Error::Unauthorized) => {
                        "unauthorized".to_string()
                    }
                    e => e.to_string(),
                };
                let _ = app.emit(
                    "refresh",
                    serde_json::json!({"stage": "error", "message": msg}),
                );
            }
        }
        let _ = tokio::task::spawn_blocking({
            let covers = covers.clone();
            move || covers.prune()
        })
        .await;
        warm_covers(&app, &client, &cache, &covers).await;
    });
    Ok(true)
}

/// Download the small covers that aren't cached yet, so the grids find them on disk.
/// One run at a time; it waits while a game runs or a ROM downloads.
async fn warm_covers(
    app: &AppHandle,
    client: &romm_api::Client,
    cache: &std::sync::Mutex<library_cache::Cache>,
    covers: &library_cache::CoverCache,
) {
    let st = app.state::<AppState>();
    if st.warming.swap(true, Ordering::SeqCst) {
        return;
    }
    let paths = lock(cache).cover_paths().unwrap_or_default();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let started = std::time::Instant::now();
    let n = covers
        .warm(client, paths, &stop, || {
            st.playing.load(Ordering::Relaxed) || st.download_worker.load(Ordering::Relaxed)
        })
        .await;
    if n > 0 {
        tracing::info!(
            "cached {n} cover(s) in the background in {} s",
            started.elapsed().as_secs()
        );
    }
    st.warming.store(false, Ordering::SeqCst);
}

// ---- updates ---------------------------------------------------------------------------

#[tauri::command]
pub async fn check_update(state: State<'_, AppState>) -> Res<Option<updater::Release>> {
    let r = updater::check(&state.http, &updater::Source::github(RELEASE_REPO), VERSION)
        .await
        .map_err(err)?;
    *lock(&state.pending_update) = r.clone();
    Ok(r)
}

/// Download and install the release found by `check_update`. Progress arrives as
/// `update-progress` events `{done, total}`.
#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    let r = lock(&state.pending_update)
        .clone()
        .ok_or("no update to install")?;
    let progress = |done: u64, total: Option<u64>| {
        let _ = app.emit(
            "update-progress",
            serde_json::json!({"done": done, "total": total}),
        );
    };
    // Android: download (checked against the release's .sha256) and hand the APK to the
    // system installer, which asks the player and restarts the app.
    #[cfg(target_os = "android")]
    {
        let apk = state.paths.cache_dir.join(updater::ANDROID_ASSET);
        let apk = updater::install_to(&state.http, &r, &apk, progress)
            .await
            .map_err(err)?;
        if crate::mobile::install_apk(&app, &apk)? {
            return Err(
                "allow Romulus to install apps on the settings page that opened, \
                 then install again"
                    .into(),
            );
        }
    }
    // Windows: download the installer (checked the same way); it runs on restart, because
    // it can't replace a program that is running.
    #[cfg(windows)]
    {
        updater::updatable().map_err(err)?;
        let setup = state.paths.cache_dir.join(updater::WINDOWS_ASSET);
        let setup = updater::install_to(&state.http, &r, &setup, progress)
            .await
            .map_err(err)?;
        *lock(&WINDOWS_SETUP) = Some(setup);
    }
    #[cfg(not(any(target_os = "android", windows)))]
    updater::install(&state.http, &r, progress)
        .await
        .map_err(err)?;
    Ok(())
}

/// The downloaded installer of a new version, to run on restart.
#[cfg(windows)]
static WINDOWS_SETUP: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// Start the (new) AppImage or Flatpak and quit this one.
#[tauri::command]
pub fn restart_app(app: AppHandle) -> Res<()> {
    // Android's installer restarts the app itself.
    if cfg!(target_os = "android") {
        return Ok(());
    }
    #[cfg(windows)]
    if let Some(setup) = lock(&WINDOWS_SETUP).take() {
        // Shows only its progress, and starts Romulus again when done.
        std::process::Command::new(setup)
            .args(["/P", "/R", "/UPDATE"])
            .spawn()
            .map_err(|e| format!("could not start the installer: {e}"))?;
        app.exit(0);
        return Ok(());
    }
    let flatpak_id = std::env::var("FLATPAK_ID")
        .ok()
        .filter(|_| launcher::env::in_flatpak());
    let mut cmd = match flatpak_id {
        // `flatpak run` on the host starts the version just installed.
        Some(id) => {
            let mut c = launcher::host_command("flatpak");
            c.args(["run", &id]);
            c
        }
        // Without this copy's AppImage paths (they piled up with every restart, and
        // carried settings like the renderer over); the new AppImage sets its own.
        None => {
            let exe = updater::program_path().map_err(err)?;
            launcher::host_command(&exe.to_string_lossy())
        }
    };
    // Don't hand our open files to the new copy. The AppImage runtime passes its FUSE
    // connection down without close-on-exec; if the new copy inherits it, the old
    // AppImage's mount (and runtime process) stays alive until Steam closes everything.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: close_range is async-signal-safe and only touches the child's table.
        unsafe {
            cmd.pre_exec(|| {
                libc::close_range(3, libc::c_uint::MAX, 0);
                Ok(())
            });
        }
    }
    cmd.current_dir(dirs::home_dir().unwrap_or_else(|| "/".into()));
    cmd.spawn()
        .map_err(|e| format!("could not start the new version: {e}"))?;
    app.exit(0);
    Ok(())
}

/// Release notes when this is the first start of a new version.
#[tauri::command]
pub async fn whats_new(state: State<'_, AppState>) -> Res<Option<String>> {
    let previous = lock(&state.config)
        .last_run_version
        .replace(VERSION.to_string());
    state.save_config();
    match previous {
        Some(p) if updater::newer(VERSION, &p) => Ok(updater::release_notes(
            &state.http,
            &updater::Source::github(RELEASE_REPO),
            VERSION,
        )
        .await
        .ok()),
        _ => Ok(None),
    }
}

// ---- settings and debug ----------------------------------------------------------------

#[tauri::command]
pub fn settings(state: State<'_, AppState>) -> crate::config::Config {
    lock(&state.config).clone()
}

#[derive(serde::Deserialize)]
pub struct SettingsPatch {
    check_updates: Option<bool>,
    fullscreen: Option<bool>,
    log_level: Option<String>,
    web_gamepad: Option<bool>,
    systems_view: Option<String>,
    fast_renderer: Option<bool>,
    save_sync: Option<bool>,
    state_sync: Option<bool>,
    music: Option<bool>,
    music_volume: Option<u8>,
    menu_sounds: Option<bool>,
    /// Empty for the built-in sounds.
    sound_pack: Option<String>,
    menu_music: Option<bool>,
    menu_sounds_volume: Option<u8>,
    banners: Option<bool>,
    banner_tunes: Option<bool>,
    friend_alerts: Option<bool>,
    share_activity: Option<bool>,
    discord: Option<bool>,
    keep_ready: Option<Vec<String>>,
    theme: Option<String>,
    accent: Option<String>,
    ui_scale: Option<u16>,
    clock: Option<String>,
    status_bar: Option<bool>,
    reduce_motion: Option<bool>,
    ui_mode: Option<String>,
    desktop_mode: Option<bool>,
    second_display: Option<String>,
    /// A Proton build's name; empty for the preferred one.
    proton: Option<String>,
}

/// Looks the UI knows (ui/src/lib/look.svelte.ts).
pub const THEMES: &[&str] = &["default", "handheld"];
/// Highlight colours the UI knows (ui/src/app.css); auto is the theme's own.
pub const ACCENTS: &[&str] = &["auto", "orange", "blue", "green", "purple", "red", "pink"];
pub const UI_SCALES: &[u16] = &[90, 100, 110, 125, 150];
/// Interfaces the UI knows (ui/src/lib/look.svelte.ts).
pub const UI_MODES: &[&str] = &["library", "classic", "shelves", "showcase"];

/// What a second display is used for (see displays.rs).
pub const SECOND_DISPLAY: &[&str] = &["off", "auto", "swapped"];

/// Apply the text/UI size to the window.
pub fn apply_scale(app: &AppHandle, percent: u16) {
    #[cfg(not(target_os = "android"))]
    if let Some(w) = app.get_webview_window("main")
        && let Err(e) = w.set_zoom(f64::from(percent) / 100.0)
    {
        tracing::warn!("could not set the UI size: {e}");
    }
    #[cfg(target_os = "android")]
    let _ = (app, percent);
}

#[tauri::command]
pub fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    patch: SettingsPatch,
) -> Res<()> {
    {
        let mut cfg = lock(&state.config);
        if let Some(v) = patch.check_updates {
            cfg.check_updates = v;
        }
        if let Some(v) = patch.fullscreen {
            cfg.fullscreen = v;
        }
        if let Some(v) = patch.desktop_mode {
            cfg.desktop_mode = v;
        }
        if let Some(v) = patch
            .second_display
            .filter(|v| SECOND_DISPLAY.contains(&v.as_str()))
        {
            cfg.second_display = v;
        }
        #[cfg(not(target_os = "android"))]
        if (patch.fullscreen.is_some() || patch.desktop_mode.is_some())
            && let Some(w) = app.get_webview_window("main")
        {
            let _ = w.set_fullscreen(cfg.wants_fullscreen(crate::steam::in_gaming_mode()));
        }
        if let Some(v) = patch.log_level {
            if !["error", "warn", "info", "debug", "trace"].contains(&v.as_str()) {
                return Err("unknown log level".into());
            }
            cfg.log_level = v;
        }
        if let Some(v) = patch.web_gamepad {
            cfg.web_gamepad = v;
            state.input_paused.store(v, Ordering::Relaxed);
        }
        if let Some(v) = patch.music {
            cfg.music = v && !cfg!(target_os = "android");
            if !v {
                crate::music::stop(&state);
            }
        }
        if let Some(v) = patch.music_volume {
            cfg.music_volume = v.min(100);
            state.music.set_volume(cfg.music_volume as f32 / 100.0);
        }
        if let Some(v) = patch.menu_sounds {
            cfg.menu_sounds = v;
        }
        if let Some(v) = patch.menu_sounds_volume {
            cfg.menu_sounds_volume = v.min(100);
        }
        if patch.sound_pack.is_some() || patch.menu_music.is_some() {
            if let Some(v) = patch.sound_pack {
                cfg.sound_pack = v;
            }
            if let Some(v) = patch.menu_music {
                cfg.menu_music = v;
            }
            let app = app.clone();
            std::thread::spawn(move || crate::music::use_pack(&app.state::<AppState>()));
        }
        if let Some(v) = patch.banners {
            cfg.banners = v;
        }
        if let Some(v) = patch.banner_tunes {
            cfg.banner_tunes = v;
        }
        if let Some(v) = patch.friend_alerts {
            cfg.friend_alerts = v;
        }
        if let Some(v) = patch.share_activity {
            cfg.share_activity = v;
        }
        if let Some(v) = patch.discord {
            cfg.discord = v;
            state.discord.set_enabled(v);
        }
        if let Some(v) = patch.keep_ready {
            if !v.iter().all(|l| crate::ready::valid(l)) {
                return Err("unknown list".into());
            }
            // A list just switched on starts now, not at the next library sync.
            let more = v.iter().any(|l| !cfg.keep_ready.contains(l));
            cfg.keep_ready = v;
            if more {
                let app = app.clone();
                tauri::async_runtime::spawn(async move { crate::ready::run(&app).await });
            }
        }
        // Save states and music are desktop only (see mobile::adjust_config).
        let desktop = !cfg!(target_os = "android");
        if let Some(v) = patch.save_sync {
            cfg.save_sync = v;
        }
        if let Some(v) = patch.state_sync {
            cfg.state_sync = v && desktop;
        }
        if let Some(v) = patch.fast_renderer {
            cfg.fast_renderer = v;
        }
        if let Some(v) = patch.theme {
            if !THEMES.contains(&v.as_str()) {
                return Err("unknown theme".into());
            }
            cfg.theme = v;
        }
        if let Some(v) = patch.accent {
            if !ACCENTS.contains(&v.as_str()) {
                return Err("unknown colour".into());
            }
            cfg.accent = v;
        }
        if let Some(v) = patch.ui_scale {
            if !UI_SCALES.contains(&v) {
                return Err("unknown size".into());
            }
            cfg.ui_scale = v;
            apply_scale(&app, v);
        }
        if let Some(v) = patch.clock {
            if !["auto", "12h", "24h", "off"].contains(&v.as_str()) {
                return Err("unknown clock format".into());
            }
            cfg.clock = v;
        }
        if let Some(v) = patch.status_bar {
            cfg.status_bar = v;
        }
        if let Some(v) = patch.reduce_motion {
            cfg.reduce_motion = v;
        }
        if let Some(v) = patch.ui_mode {
            if !UI_MODES.contains(&v.as_str()) {
                return Err("unknown interface".into());
            }
            cfg.ui_mode = v;
        }
        if let Some(v) = patch.proton {
            cfg.proton = (!v.is_empty()).then_some(v);
        }
        if let Some(v) = patch.systems_view {
            if !["carousel", "list", "grid"].contains(&v.as_str()) {
                return Err("unknown systems view".into());
            }
            cfg.systems_view = v;
        }
    }
    state.save_config();
    Ok(())
}

/// Text for "Copy debug info": versions, paths, settings (no secrets) and recent log lines.
#[tauri::command]
pub async fn debug_info(state: State<'_, AppState>) -> Res<String> {
    let os = std::fs::read_to_string("/etc/os-release")
        .unwrap_or_default()
        .lines()
        .find_map(|l| {
            l.strip_prefix("PRETTY_NAME=")
                .map(|v| v.trim_matches('"').to_string())
        })
        .unwrap_or_else(|| "unknown".into());
    let (server, romm_version, store, roms) = {
        let session = state.session.read().await;
        match session.as_ref() {
            Some(s) => {
                let v = s
                    .client
                    .heartbeat()
                    .await
                    .map(|h| h.system.version)
                    .unwrap_or_else(|e| format!("unreachable ({e})"));
                let roms = lock(&s.cache).rom_count().unwrap_or(0);
                (s.server.clone(), v, format!("{:?}", s.store), roms)
            }
            None => ("none".into(), "-".into(), "-".into(), 0),
        }
    };
    let cfg = lock(&state.config).clone();
    let p = &state.paths;
    Ok(format!(
        "{APP_NAME} {VERSION}\nOS: {os}\nAppImage: {}\nServer: {server}\nRomM: {romm_version}\nCredentials: {store}\nCached ROMs: {roms}\n\
         Log level: {}\nConfig: {}\nData: {}\nCache: {}\nLogs: {}\n\n--- recent log ---\n{}",
        std::env::var("APPIMAGE").unwrap_or_else(|_| "no".into()),
        cfg.log_level,
        p.config_file().display(),
        p.data_dir.display(),
        p.cache_dir.display(),
        p.log_dir.display(),
        crate::logging::tail(&p.log_dir, 200)
    ))
}

/// Ask Steam to show its on-screen keyboard (works in Gaming Mode; elsewhere it does
/// nothing and the user types normally).
#[tauri::command]
pub fn open_keyboard() {
    if std::env::var_os("SteamDeck").is_none() && std::env::var_os("SteamGamepadUI").is_none() {
        return;
    }
    if let Err(e) = launcher::host_command("xdg-open")
        .arg("steam://open/keyboard")
        .spawn()
    {
        tracing::debug!("could not open Steam keyboard: {e}");
    }
}

/// Add Romulus itself to Steam as one non-Steam shortcut.
#[tauri::command]
pub async fn add_to_steam(state: State<'_, AppState>) -> Res<String> {
    if cfg!(target_os = "android") {
        return Err("Steam is not on Android".into());
    }
    let dir = state.paths.data_dir.clone();
    tokio::task::spawn_blocking(move || crate::steam::add_romulus(&dir))
        .await
        .map_err(err)?
}

/// Errors and warnings from the UI, so they end up in the log file.
#[tauri::command]
pub fn log_ui(level: String, message: String) {
    let message: String = message.chars().take(2000).collect();
    match level.as_str() {
        "error" => tracing::error!(target: "ui", "{message}"),
        "warn" => tracing::warn!(target: "ui", "{message}"),
        _ => tracing::info!(target: "ui", "{message}"),
    }
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}
