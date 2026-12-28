//! What happens around the library (RomM 5.4+): play stats, who is playing right now,
//! and RomM's notifications.
//!
//! - While a game runs, Romulus tells RomM every 30 seconds (with device pairing), so
//!   the game shows as being played in RomM and on the user's other devices.
//! - The play log (for play stats) gets this device's sessions as they end, and RomM's
//!   history from every device at each library sync.
//! - Every minute, Romulus looks who else on the server is playing (friends), and says
//!   when one starts a game.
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
const FRIENDS: Duration = Duration::from_secs(60);
const NOTIFICATIONS: Duration = Duration::from_secs(120);
/// The newest notification already shown (or older than the first check).
const META_SEEN: &str = "notifications_seen";
const META_NOTIFICATIONS: &str = "notifications";
/// Start of the newest play session taken from RomM's history (RFC 3339).
const META_PLAY_LOG: &str = "play_log_after";

/// Tell RomM this device is playing `rom_id` until the game ends, unless the user keeps
/// that to themselves.
pub fn heartbeat(app: AppHandle, client: Client, device: Option<String>, rom_id: i64) {
    let Some(device) = device else { return };
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        if !lock(&st.config).share_activity {
            return;
        }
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

/// Show the game in Discord, if the user wants that, until `state.discord` is told it ended.
pub fn show_in_discord(st: &AppState, cache: &Mutex<Cache>, rom_id: i64) {
    let (row, json) = match lock(cache).rom(rom_id) {
        Ok(Some(r)) => r,
        Ok(None) => return,
        Err(e) => return tracing::warn!("no Discord status for rom {rom_id}: {e}"),
    };
    let field = |k: &str| json[k].as_str().unwrap_or_default().to_string();
    st.discord.set_game(Some(discord::Game {
        name: row.title,
        system: field("platform_display_name"),
        cover: Some(field("url_cover")),
        started: OffsetDateTime::now_utc().unix_timestamp(),
    }));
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
#[derive(Clone, Serialize)]
pub struct Activity {
    #[serde(flatten)]
    entry: romm_api::ActivityEntry,
    /// The game's cover, when the game is in the cache.
    cover: Option<String>,
    /// The game is in this user's library.
    in_library: bool,
    /// This device.
    here: bool,
    /// Someone else (false while RomM hasn't said who the signed-in user is).
    friend: bool,
}

/// Who is playing what right now, from RomM.
async fn playing_now(st: &AppState) -> Result<Vec<Activity>, Error> {
    let Ok((client, cache)) = crate::games::session_parts(st).await else {
        return Ok(Vec::new());
    };
    let device = client
        .credentials()
        .await
        .and_then(|c| c.device_id().map(str::to_string));
    let list = client.activity().await?;
    let me = if list.is_empty() {
        None
    } else {
        user_id(st, &client).await
    };
    let c = lock(&cache);
    Ok(list
        .into_iter()
        .map(|entry| {
            let rom = c.rom(entry.rom_id).ok().flatten();
            Activity {
                in_library: rom.is_some(),
                cover: rom.and_then(|(r, _)| r.cover_small),
                here: device.as_deref() == Some(entry.device_id.as_str()),
                friend: me.is_some_and(|me| me != entry.user_id),
                entry,
            }
        })
        .collect())
}

/// The signed-in user's id, asked for once per sign-in.
async fn user_id(st: &AppState, client: &Client) -> Option<i64> {
    if let Some(id) = st.session.read().await.as_ref().and_then(|s| s.user_id) {
        return Some(id);
    }
    match client.user_id().await {
        Ok(id) => {
            if let Some(s) = st.session.write().await.as_mut() {
                s.user_id = Some(id);
            }
            Some(id)
        }
        Err(e) => {
            tracing::debug!("could not ask RomM who is signed in: {e}");
            None
        }
    }
}

/// Who is playing what right now (from RomM; this needs the server).
#[tauri::command]
pub async fn activity(state: State<'_, AppState>) -> Res<Vec<Activity>> {
    match tokio::time::timeout(Duration::from_secs(10), playing_now(&state)).await {
        Ok(Ok(l)) => Ok(l),
        Ok(Err(Error::NotFound)) => {
            Err("This RomM doesn't share activity (5.4 or newer does).".into())
        }
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("RomM did not answer in time.".into()),
    }
}

/// Friends (everyone else on the RomM server) playing right now, as last checked.
#[tauri::command]
pub fn friends(state: State<'_, AppState>) -> Vec<Activity> {
    lock(&state.friends).clone()
}

/// Remember what friends are playing: RomM only tells while they do.
async fn log_friends(st: &AppState, playing: &[Activity]) {
    let Ok((_, cache)) = crate::games::session_parts(st).await else {
        return;
    };
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let c = lock(&cache);
    for a in playing.iter().filter(|a| a.friend) {
        let e = &a.entry;
        let play = library_cache::FriendPlay {
            user_id: e.user_id,
            username: e.username.clone(),
            rom_id: e.rom_id,
            rom_name: e.rom_name.clone(),
            platform: e.platform_name.clone(),
            started: parse_time(&e.started_at).map_or(now, |t| t.unix_timestamp()),
            last_seen: now,
        };
        if let Err(e) = c.log_friend(&play, now) {
            tracing::warn!("could not note what a friend plays: {e}");
        }
    }
}

/// A game a friend was seen playing, with its cover if it is in the library.
#[derive(Serialize)]
pub struct FriendGame {
    #[serde(flatten)]
    play: library_cache::FriendPlay,
    cover: Option<String>,
    in_library: bool,
}

/// What friends were seen playing in the last four weeks, the latest first; `rom_id` for
/// one game only. Only what this device saw while Romulus was open: RomM doesn't share
/// other people's play history.
#[tauri::command]
pub async fn friend_history(
    state: State<'_, AppState>,
    rom_id: Option<i64>,
) -> Res<Vec<FriendGame>> {
    let (_, cache) = crate::games::session_parts(&state).await?;
    let since = OffsetDateTime::now_utc().unix_timestamp() - 28 * 86_400;
    let c = lock(&cache);
    let plays = c.friend_plays(since, rom_id).map_err(|e| e.to_string())?;
    Ok(plays
        .into_iter()
        .map(|play| {
            let rom = c.rom(play.rom_id).ok().flatten();
            FriendGame {
                in_library: rom.is_some(),
                cover: rom.and_then(|(r, _)| r.cover_small),
                play,
            }
        })
        .collect())
}

/// Keep the list of friends who are playing current, and say when one starts a game.
async fn watch_friends(app: AppHandle) {
    let st = app.state::<AppState>();
    let mut watch = romm_api::FriendWatch::default();
    // Whose friends `watch` knows: a server and an account on it.
    let mut account = None;
    let mut round = 0u32;
    loop {
        round += 1;
        // While a game runs nobody sees the list: only what friends play is noted, less
        // often.
        if st.playing.load(Ordering::SeqCst) {
            if round.is_multiple_of(5)
                && let Ok(Ok(l)) =
                    tokio::time::timeout(Duration::from_secs(20), playing_now(&st)).await
            {
                log_friends(&st, &l).await;
            }
        } else {
            let list = check_friends(&app, &mut watch, &mut account).await;
            *lock(&st.friends) = list.clone();
            let _ = app.emit("friends", list);
        }
        tokio::time::sleep(FRIENDS).await;
    }
}

async fn check_friends(
    app: &AppHandle,
    watch: &mut romm_api::FriendWatch,
    account: &mut Option<(String, i64)>,
) -> Vec<Activity> {
    let st = app.state::<AppState>();
    let signed_in = st
        .session
        .read()
        .await
        .as_ref()
        .is_some_and(|s| s.signed_in);
    if !signed_in {
        return Vec::new();
    }
    let all = match tokio::time::timeout(Duration::from_secs(20), playing_now(&st)).await {
        Ok(Ok(l)) => l,
        Ok(Err(e)) => {
            tracing::debug!("could not check who is playing: {e}");
            return Vec::new();
        }
        Err(_) => return Vec::new(),
    };
    let now_for = st
        .session
        .read()
        .await
        .as_ref()
        .and_then(|s| Some((s.server.clone(), s.user_id?)));
    // The id is only asked for when someone plays, so none is no other account.
    if now_for.is_some() && *account != now_for {
        if account.is_some() {
            *watch = Default::default();
        }
        *account = now_for;
    }
    log_friends(&st, &all).await;
    let friends: Vec<Activity> = all.into_iter().filter(|a| a.friend).collect();
    let entries: Vec<_> = friends.iter().map(|a| a.entry.clone()).collect();
    let started = watch.update(&entries, OffsetDateTime::now_utc().unix_timestamp());
    if lock(&st.config).friend_alerts {
        for f in started.into_iter().take(3) {
            let _ = app.emit(
                "romm-notification",
                Toast {
                    title: format!("{} is playing {}", f.username, f.rom_name),
                    body: None,
                    level: "info".into(),
                },
            );
        }
    }
    friends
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

/// Keep an eye on friends, and show new RomM notifications as toasts, every two minutes, until the app closes (or
/// the server turns out not to have notifications).
pub fn start(app: AppHandle) {
    let friends = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(4)).await;
        watch_friends(friends).await
    });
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
