//! Recomps: native PC versions of games that RecompLauncher installs. Romulus finds the one
//! of a game, starts it through RecompLauncher and keeps the play time. The work itself is
//! in `launcher::recomp`. Linux only.

use crate::games::{self, GameEvent, session_parts};
use crate::state::{AppState, lock};
use launcher::recomp::{CopyUse, Found, Launcher, Recomp, Recomps, Wanted};
use library_cache::Cache;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager, State};

type Res<T> = Result<T, String>;

/// A recomp that ran this long works, so its game file may be offered for removal.
const RAN_MS: u64 = 60_000;

/// What Play starts when a game has an installed recomp as well.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayWith {
    Recomp,
    Emulator,
}

#[derive(Serialize)]
pub struct RecompStatus {
    #[serde(flatten)]
    found: Found,
    /// None until the player has chosen.
    play_with: Option<PlayWith>,
    /// What the installed recomp has to do with the downloaded game file.
    rom: Option<CopyUse>,
    /// The size of that file.
    rom_bytes: u64,
}

fn choice_key(rom_id: i64) -> String {
    format!("play_with:{rom_id}")
}

fn choice(cache: &Mutex<Cache>, rom_id: i64) -> Option<PlayWith> {
    let kept = lock(cache).meta(&choice_key(rom_id)).ok()??;
    serde_json::from_value(kept.into()).ok()
}

/// The player answered "Keep" when asked to remove the game file.
fn keep_key(rom_id: i64) -> String {
    format!("keep_rom:{rom_id}")
}

/// What recomp `id` has to do with a game's downloaded file, and its size.
async fn rom_use(
    cache: &Mutex<Cache>,
    launcher: &Launcher,
    id: &str,
    rom_id: i64,
) -> Option<(CopyUse, u64)> {
    let inst = games::record(cache, rom_id)?;
    let (l, id) = (launcher.clone(), id.to_string());
    let (bytes, files) = (inst.size_bytes, inst.files);
    let used = tokio::task::spawn_blocking(move || launcher::recomp::copy_use(&l, &id, &files))
        .await
        .ok()?;
    match used {
        Ok(used) => Some((used?, bytes)),
        Err(e) => {
            tracing::warn!("could not tell whether the recomp needs its game file: {e}");
            None
        }
    }
}

fn installed_launcher() -> Option<Launcher> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    launcher::recomp::launcher(&games::home(), &dirs::data_dir()?)
}

/// RecompLauncher and the recomps it has for a game. None without RecompLauncher.
async fn look(cache: &Mutex<Cache>, rom_id: i64) -> Res<Option<(Launcher, Found)>> {
    let row = lock(cache).rom(rom_id).map_err(|e| e.to_string())?;
    let (row, json) = row.ok_or("unknown game")?;
    let want = Wanted {
        titles: std::iter::once(row.title)
            .chain(
                json["alternative_names"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|n| n.as_str().map(str::to_string)),
            )
            .collect(),
        platform_slug: json["platform_slug"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        igdb: json["igdb_id"].as_i64(),
    };
    tokio::task::spawn_blocking(move || {
        static RECOMPS: std::sync::LazyLock<Recomps> = std::sync::LazyLock::new(Recomps::default);
        let Some(l) = installed_launcher() else {
            return Ok(None);
        };
        let found = RECOMPS.find(&l, &want).map_err(|e| e.to_string())?;
        Ok(Some((l, found)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The recomps of a game, for its page. None when there are none.
#[tauri::command]
pub async fn recomp_status(state: State<'_, AppState>, rom_id: i64) -> Res<Option<RecompStatus>> {
    let (_, cache) = session_parts(&state).await?;
    let (l, found) = match look(&cache, rom_id).await {
        Ok(Some((l, f))) if f != Found::default() => (l, f),
        Ok(_) => return Ok(None),
        // RecompLauncher is a beta: its files can change. The game still plays as before.
        Err(e) => {
            tracing::warn!("could not look for recomps: {e}");
            return Ok(None);
        }
    };
    let used = match &found.installed {
        Some(r) => rom_use(&cache, &l, &r.id, rom_id).await,
        None => None,
    };
    Ok(Some(RecompStatus {
        found,
        play_with: choice(&cache, rom_id),
        rom: used.map(|u| u.0),
        rom_bytes: used.map_or(0, |u| u.1),
    }))
}

/// Remove the downloaded game file its recomp no longer needs. Looked at again here: an
/// update of the recomp may have come in since the player was asked.
#[tauri::command]
pub async fn remove_spare_rom(state: State<'_, AppState>, rom_id: i64) -> Res<()> {
    let (_, cache) = session_parts(&state).await?;
    if state.playing.load(Ordering::SeqCst) {
        return Err("a game is running".into());
    }
    let (l, found) = look(&cache, rom_id)
        .await?
        .ok_or("RecompLauncher was not found")?;
    let recomp = found
        .installed
        .ok_or("the recomp isn't installed anymore")?;
    match rom_use(&cache, &l, &recomp.id, rom_id).await {
        Some((CopyUse::Spare, _)) => games::remove(&state, rom_id).await,
        _ => Err(format!(
            "not removed: {} needs the game file again",
            recomp.name
        )),
    }
}

/// Don't ask again after playing whether the game file can go.
#[tauri::command]
pub async fn keep_rom(state: State<'_, AppState>, rom_id: i64) -> Res<()> {
    let (_, cache) = session_parts(&state).await?;
    lock(&cache)
        .set_meta(&keep_key(rom_id), "1")
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_play_with(
    state: State<'_, AppState>,
    rom_id: i64,
    play_with: PlayWith,
) -> Res<()> {
    let (_, cache) = session_parts(&state).await?;
    let value = match play_with {
        PlayWith::Recomp => "recomp",
        PlayWith::Emulator => "emulator",
    };
    lock(&cache)
        .set_meta(&choice_key(rom_id), value)
        .map_err(|e| e.to_string())
}

/// Open RecompLauncher where it asks whether to install this game's recomp.
///
/// In Gaming Mode Romulus isn't told that another window is in front, and would act on the
/// controller behind it. So there it waits, as for a game, until RecompLauncher is closed.
#[tauri::command]
pub async fn get_recomp(app: AppHandle, state: State<'_, AppState>, rom_id: i64) -> Res<()> {
    let (_, cache) = session_parts(&state).await?;
    let (l, found) = look(&cache, rom_id)
        .await?
        .ok_or("RecompLauncher was not found")?;
    let recomp = found.available.ok_or("there is no recomp to install")?;
    let gaming = crate::steam::in_gaming_mode();
    let big = lock(&state.config).wants_fullscreen(gaming);
    if gaming {
        if state.playing.swap(true, Ordering::SeqCst) {
            return Err("a game is already running".into());
        }
        crate::music::stop(&state);
        state.input_paused.store(true, Ordering::Relaxed);
        for event in [
            GameEvent::Started {
                rom_id,
                companion: false,
                can_quit: false,
                panel: Default::default(),
            },
            GameEvent::Preparing {
                rom_id,
                message: Some("RecompLauncher is open. Quit it to come back to Romulus.".into()),
            },
        ] {
            let _ = app.emit("game", event);
        }
    }
    tauri::async_runtime::spawn(async move {
        let opened = launcher::recomp::open_install(&l, &recomp.id, big).await;
        if let Err(e) = &opened {
            tracing::warn!("{e}");
        }
        if !gaming {
            return;
        }
        games::back_to_romulus(&app);
        app.state::<AppState>()
            .playing
            .store(false, Ordering::SeqCst);
        crate::steam_input::update(&app);
        let event = match opened {
            Ok(()) => GameEvent::Closed { rom_id },
            Err(e) => GameEvent::Failed {
                rom_id,
                message: e.to_string(),
                reasons: Vec::new(),
            },
        };
        let _ = app.emit("game", event);
    });
    Ok(())
}

/// Start a game's installed recomp. Its saves are RecompLauncher's: they are not the
/// emulator's, and nothing here touches either. Events: `game`, as for `play_rom`.
#[tauri::command]
pub async fn play_recomp(app: AppHandle, state: State<'_, AppState>, rom_id: i64) -> Res<()> {
    let (client, cache) = session_parts(&state).await?;
    let (l, found) = look(&cache, rom_id)
        .await?
        .ok_or("RecompLauncher was not found")?;
    let Recomp { id, name, .. } = found
        .installed
        .ok_or("the recomp isn't installed anymore")?;
    if state.playing.swap(true, Ordering::SeqCst) {
        return Err("a game is already running".into());
    }
    let device = client
        .credentials()
        .await
        .and_then(|c| c.device_id().map(str::to_string));
    crate::music::stop(&state);
    state.input_paused.store(true, Ordering::Relaxed);
    crate::steam_input::update(&app);
    let _ = app.emit(
        "game",
        GameEvent::Started {
            rom_id,
            companion: false,
            can_quit: crate::displays::supported(),
            panel: Default::default(),
        },
    );
    let _ = app.emit(
        "game",
        GameEvent::Preparing {
            rom_id,
            message: Some(format!("Starting {name} with RecompLauncher…")),
        },
    );
    tauri::async_runtime::spawn(async move {
        let st = app.state::<AppState>();
        st.game_open.store(true, Ordering::SeqCst);
        let result = launcher::recomp::play(&l, &id, crate::steam::in_gaming_mode(), || {
            let _ = app.emit(
                "game",
                GameEvent::Preparing {
                    rom_id,
                    message: None,
                },
            );
            if let Err(e) = lock(&cache).mark_played_now(rom_id) {
                tracing::warn!("could not record last played: {e}");
            }
            crate::social::heartbeat(app.clone(), client.clone(), device, rom_id);
            crate::social::show_in_discord(&st, &cache, rom_id);
        })
        .await;
        st.game_open.store(false, Ordering::SeqCst);
        st.discord.set_game(None);
        games::back_to_romulus(&app);
        st.playing.store(false, Ordering::SeqCst);
        crate::steam_input::update(&app);
        // Only once it has shown that it runs.
        let ran = matches!(&result, Ok(Some(s)) if s.duration_ms >= RAN_MS);
        let event = match result {
            Ok(Some(s)) => {
                games::keep_session(&client, &cache, rom_id, &s);
                GameEvent::Ended {
                    rom_id,
                    duration_ms: s.duration_ms,
                    save: None,
                    states: 0,
                }
            }
            Ok(None) => GameEvent::Failed {
                rom_id,
                message: format!(
                    "{name} isn't set up yet. Play it again to finish that in RecompLauncher"
                ),
                reasons: Vec::new(),
            },
            Err(e) => GameEvent::Failed {
                rom_id,
                message: e.to_string(),
                reasons: Vec::new(),
            },
        };
        let _ = app.emit("game", event);
        let kept = lock(&cache).meta(&keep_key(rom_id)).ok().flatten();
        if ran
            && kept.is_none()
            && let Some((CopyUse::Spare, bytes)) = rom_use(&cache, &l, &id, rom_id).await
        {
            let _ = app.emit(
                "game",
                GameEvent::Spare {
                    rom_id,
                    name,
                    bytes,
                },
            );
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_what_play_starts() {
        let cache = Mutex::new(Cache::open_in_memory().unwrap());
        assert_eq!(choice(&cache, 7), None);
        for (text, with) in [
            ("recomp", PlayWith::Recomp),
            ("emulator", PlayWith::Emulator),
        ] {
            lock(&cache).set_meta(&choice_key(7), text).unwrap();
            assert_eq!(choice(&cache, 7), Some(with));
            assert_eq!(choice(&cache, 8), None);
        }
    }
}
