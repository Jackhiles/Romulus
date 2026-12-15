//! What happens around the library (RomM 5.4+): play stats, who is playing right now,
//! and RomM's notifications.
//!
//! - While a game runs, Romulus tells RomM every 30 seconds (with device pairing), so
//!   the game shows as being played in RomM and on the user's other devices.
//! - The play log (for play stats) gets this device's sessions as they end, and RomM's
//!   history from every device at each library sync.
//! - Every two minutes, new RomM notifications show as a toast.

use crate::state::{AppState, lock};
use library_cache::Cache;
use romm_api::{Client, Error};
use serde::Serialize;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

type Res<T> = Result<T, String>;

const HEARTBEAT: Duration = Duration::from_secs(30);
const NOTIFICATIONS: Duration = Duration::from_secs(120);
/// The newest notification already shown (or older than the first check).
const META_SEEN: &str = "notifications_seen";
const META_NOTIFICATIONS: &str = "notifications";
/// Start of the newest play session taken from RomM's history (RFC 3339).
const META_PLAY_LOG: &str = "play_log_after";

/// Tell RomM this device is playing `rom_id` until the game ends.
pub fn heartbeat(app: AppHandle, client: Client, device: Option<String>, rom_id: i64) {
    let Some(device) = device else { return };
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        while st.playing.load(Ordering::SeqCst) {
            match client.activity_heartbeat(&device, rom_id).await {
                Err(Error::NotFound) => return,
                Err(e) => tracing::debug!("activity heartbeat: {e}"),
                Ok(()) => {}
            }
            // Wake early when the game ends.
            for _ in 0..HEARTBEAT.as_secs() {
                tokio::time::sleep(Duration::from_secs(1)).await;
                if !st.playing.load(Ordering::SeqCst) {
                    break;
                }
            }
        }
        if let Err(e) = client.activity_ended(&device).await {
            tracing::debug!("could not end activity: {e}");
        }
    });
}

/// Add a session from this device to the play log.
pub fn log_session(cache: &Mutex<Cache>, rom_id: i64, start: OffsetDateTime, duration_ms: u64) {
    if let Err(e) = lock(cache).log_play(rom_id, start.unix_timestamp(), duration_ms as i64, None) {
        tracing::warn!("could not log play session: {e}");
    }
}

fn parse_time(s: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(s, &Rfc3339)
        .or_else(|_| OffsetDateTime::parse(&format!("{s}Z"), &Rfc3339))
        .ok()
}

/// Bring RomM's play history (every device) into the play log.
pub async fn refresh_play_log(client: &Client, cache: &Mutex<Cache>) {
    let after = lock(cache)
        .meta(META_PLAY_LOG)
        .ok()
        .flatten()
        .unwrap_or_else(|| "1970-01-01T00:00:00Z".into());
    let history = match client.play_history(&after).await {
        Ok(h) => h,
        Err(Error::NotFound) => return,
        Err(e) => {
            tracing::debug!("no play history: {e}");
            return;
        }
    };
    let c = lock(cache);
    let mut newest: Option<OffsetDateTime> = None;
    let mut added = 0;
    for r in &history {
        let (Some(rom_id), Some(start)) = (r.rom_id, parse_time(&r.start_time)) else {
            continue;
        };
        if c.log_play(
            rom_id,
            start.unix_timestamp(),
            r.duration_ms,
            r.device_id.as_deref(),
        )
        .is_ok()
        {
            added += 1;
        }
        if newest.is_none_or(|t| start > t) {
            newest = Some(start);
        }
    }
    if let Some(t) = newest
        && let Ok(s) = t.format(&Rfc3339)
    {
        let _ = c.set_meta(META_PLAY_LOG, &s);
    }
    tracing::debug!("play history: {added} session(s) from RomM");
}

/// Play statistics; `offset` is the user's time zone, in seconds east of UTC.
#[tauri::command]
pub async fn play_stats(state: State<'_, AppState>, offset: i64) -> Res<library_cache::PlayStats> {
    let (_, cache) = crate::games::session_parts(&state).await?;
    let now = OffsetDateTime::now_utc().unix_timestamp();
    tauri::async_runtime::spawn_blocking(move || lock(&cache).play_stats(now, offset, 10))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Someone playing right now.
#[derive(Serialize)]
pub struct Activity {
    #[serde(flatten)]
    entry: romm_api::ActivityEntry,
    /// The game's cover, when the game is in the cache.
    cover: Option<String>,
    /// This device.
    here: bool,
}

/// Who is playing what right now (from RomM; this needs the server).
#[tauri::command]
pub async fn activity(state: State<'_, AppState>) -> Res<Vec<Activity>> {
    let (client, cache) = crate::games::session_parts(&state).await?;
    let device = client
        .credentials()
        .await
        .and_then(|c| c.device_id().map(str::to_string));
    let list = match tokio::time::timeout(Duration::from_secs(10), client.activity()).await {
        Ok(Ok(l)) => l,
        Ok(Err(Error::NotFound)) => {
            return Err("This RomM doesn't share activity (5.4 or newer does).".into());
        }
        Ok(Err(e)) => return Err(e.to_string()),
        Err(_) => return Err("RomM did not answer in time.".into()),
    };
    let c = lock(&cache);
    Ok(list
        .into_iter()
        .map(|entry| Activity {
            cover: c
                .rom(entry.rom_id)
                .ok()
                .flatten()
                .and_then(|(r, _)| r.cover_small),
            here: device.as_deref() == Some(entry.device_id.as_str()),
            entry,
        })
        .collect())
}

/// RomM's notifications, newest first: fresh when RomM answers, else as last fetched.
#[tauri::command]
pub async fn notifications(state: State<'_, AppState>) -> Res<Vec<romm_api::Notification>> {
    let (client, cache) = crate::games::session_parts(&state).await?;
    if let Ok(Ok(list)) = tokio::time::timeout(Duration::from_secs(8), client.notifications()).await
    {
        store(&cache, &list);
        return Ok(list);
    }
    Ok(cached(&cache))
}

/// Mark notifications read (all shown ones).
#[tauri::command]
pub async fn mark_notifications_read(state: State<'_, AppState>, ids: Vec<i64>) -> Res<()> {
    let (client, cache) = crate::games::session_parts(&state).await?;
    client
        .mark_notifications_read(&ids)
        .await
        .map_err(|e| e.to_string())?;
    let now = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_default();
    let mut list = cached(&cache);
    for n in list.iter_mut().filter(|n| ids.contains(&n.id)) {
        n.read_at.get_or_insert_with(|| now.clone());
    }
    store(&cache, &list);
    Ok(())
}

fn store(cache: &Mutex<Cache>, list: &[romm_api::Notification]) {
    if let Ok(json) = serde_json::to_string(list) {
        let _ = lock(cache).set_meta(META_NOTIFICATIONS, &json);
    }
}

fn cached(cache: &Mutex<Cache>) -> Vec<romm_api::Notification> {
    lock(cache)
        .meta(META_NOTIFICATIONS)
        .ok()
        .flatten()
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default()
}

#[derive(Clone, Serialize)]
struct Toast {
    title: String,
    body: Option<String>,
    level: String,
}

/// Show new RomM notifications as toasts, every two minutes, until the app closes (or
/// the server turns out not to have notifications).
pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(15)).await;
        loop {
            if !poll(&app).await {
                tracing::info!("this RomM has no notifications (older than 5.4)");
                return;
            }
            tokio::time::sleep(NOTIFICATIONS).await;
        }
    });
}

/// One check. Returns false when the server has no notifications.
async fn poll(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    // Shown after the game, when someone can see them.
    if st.playing.load(Ordering::SeqCst) {
        return true;
    }
    let Ok((client, cache)) = crate::games::session_parts(&st).await else {
        return true;
    };
    let list = match client.notifications().await {
        Ok(l) => l,
        Err(Error::NotFound) => return false,
        Err(e) => {
            tracing::debug!("could not check notifications: {e}");
            return true;
        }
    };
    store(&cache, &list);
    let seen: Option<i64> = lock(&cache)
        .meta(META_SEEN)
        .ok()
        .flatten()
        .and_then(|s| s.parse().ok());
    let newest = list.iter().map(|n| n.id).max();
    // The first check only notes where things stand: old notifications are not news.
    if let Some(seen) = seen {
        let mut fresh: Vec<_> = list
            .iter()
            .filter(|n| n.id > seen && n.read_at.is_none())
            .collect();
        fresh.sort_by_key(|n| n.id);
        for n in fresh.into_iter().take(3) {
            let _ = app.emit(
                "romm-notification",
                Toast {
                    title: n.title.clone().unwrap_or_else(|| n.kind.replace('_', " ")),
                    body: n.body.clone(),
                    level: n.level.clone(),
                },
            );
        }
    }
    if let Some(newest) = newest.filter(|n| seen.is_none_or(|s| *n > s)) {
        let _ = lock(&cache).set_meta(META_SEEN, &newest.to_string());
    } else if seen.is_none() {
        let _ = lock(&cache).set_meta(META_SEEN, "0");
    }
    true
}
