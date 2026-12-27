//! Keep ready: lists the player chose (Now playing, Backlog, Favourites, RomM
//! collections) whose games Romulus downloads by itself after each library sync, as long
//! as they fit. A game the player removes stays removed until they download it again, and
//! nothing is ever removed automatically.

use crate::games;
use crate::state::{AppState, lock};
use library_cache::{Cache, UserList};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager};

/// Always left free on the drive, besides what an install itself keeps.
const RESERVE: u64 = 5 << 30;
/// Games the player removed (JSON list of ids).
const META_REMOVED: &str = "keep_ready_removed";

/// Is `v` a list this can keep ready?
pub fn valid(v: &str) -> bool {
    matches!(v, "playing" | "backlog" | "favourites")
        || v.split_once(':').is_some_and(|(kind, id)| {
            matches!(kind, "collection" | "smart") && id.parse::<i64>().is_ok()
        })
}

fn removed(c: &Cache) -> HashSet<i64> {
    c.meta(META_REMOVED)
        .ok()
        .flatten()
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default()
}

/// Remember whether the player wants this game here: false when they remove it.
pub fn wanted(cache: &Mutex<Cache>, rom_id: i64, wanted: bool) {
    let c = lock(cache);
    let mut set = removed(&c);
    let changed = if wanted {
        set.remove(&rom_id)
    } else {
        set.insert(rom_id)
    };
    if changed
        && let Ok(j) = serde_json::to_string(&set)
        && let Err(e) = c.set_meta(META_REMOVED, &j)
    {
        tracing::warn!("could not remember a removed game: {e}");
    }
}

/// The lists' games that should be here and aren't, in the lists' order.
fn missing(c: &Cache, lists: &[String]) -> library_cache::Result<Vec<library_cache::RomRow>> {
    let mut skip = removed(c);
    skip.extend(c.installed_ids()?);
    let mut out = Vec::new();
    for l in lists {
        let roms = match l.as_str() {
            "playing" => c.user_list(UserList::Playing)?,
            "backlog" => c.user_list(UserList::Backlog)?,
            "favourites" => match c.favourites()? {
                Some(f) => c.collection_roms(false, f.id)?,
                None => Vec::new(),
            },
            l => match l.split_once(':').map(|(k, id)| (k, id.parse())) {
                Some((kind, Ok(id))) => c.collection_roms(kind == "smart", id)?,
                _ => Vec::new(),
            },
        };
        for r in roms {
            if skip.insert(r.id) && !c.is_finished(r.id)? {
                out.push(r);
            }
        }
    }
    Ok(out)
}

/// Split games into the ones that fit in `free` bytes, in order, and how many don't.
fn fitting(sizes: &[(i64, u64)], free: u64) -> (Vec<i64>, usize) {
    let mut left = free.saturating_sub(RESERVE);
    let mut fit = Vec::new();
    for (id, size) in sizes {
        if launcher::install::fits(*size, left) {
            left -= size;
            fit.push(*id);
        }
    }
    let rest = sizes.len() - fit.len();
    (fit, rest)
}

#[derive(Clone, Serialize)]
struct Report {
    queued: usize,
    no_space: usize,
}

/// Queue what is missing. Emits `keep-ready` when there was something to do.
pub async fn run(app: &AppHandle) {
    let st = app.state::<AppState>();
    let lists = lock(&st.config).keep_ready.clone();
    if lists.is_empty() || st.playing.load(Ordering::SeqCst) {
        return;
    }
    let (Some(rd), Ok((_, cache))) = (games::retrodeck(&st), games::session_parts(&st).await)
    else {
        return;
    };
    let busy: HashSet<i64> = lock(&st.downloads).keys().copied().collect();
    let sizes: Vec<(i64, u64)> = {
        let c = lock(&cache);
        // What waits already will take its space too.
        let mut sizes: Vec<(i64, u64)> = Vec::new();
        let found = match missing(&c, &lists) {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!("could not look up the games to keep ready: {e}");
                return;
            }
        };
        for r in found {
            let playable = c
                .rom(r.id)
                .ok()
                .flatten()
                .is_some_and(|(_, json)| games::unavailable(&rd, &json).is_none());
            if !busy.contains(&r.id) && playable {
                sizes.push((r.id, r.size_bytes.max(0) as u64));
            }
        }
        sizes
    };
    if sizes.is_empty() {
        return;
    }
    let waiting: u64 = {
        let c = lock(&cache);
        busy.iter()
            .filter_map(|id| c.rom(*id).ok().flatten())
            .map(|(r, _)| r.size_bytes.max(0) as u64)
            .sum()
    };
    let free = match launcher::install::space(&rd.roms) {
        Ok((free, _)) => free.saturating_sub(waiting),
        Err(e) => {
            tracing::warn!("could not check the free space: {e}");
            return;
        }
    };
    let (fit, no_space) = fitting(&sizes, free);
    for id in &fit {
        games::enqueue(app, &st, &cache, *id);
    }
    tracing::info!("keep ready: {} queued, {no_space} don't fit", fit.len());
    let _ = app.emit(
        "keep-ready",
        Report {
            queued: fit.len(),
            no_space,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_lists() {
        for ok in [
            "playing",
            "backlog",
            "favourites",
            "collection:3",
            "smart:12",
        ] {
            assert!(valid(ok), "{ok}");
        }
        for bad in ["", "all", "collection:", "collection:x", "other:3"] {
            assert!(!valid(bad), "{bad}");
        }
    }

    #[test]
    fn takes_what_fits_and_keeps_some_space_free() {
        const G: u64 = 1 << 30;
        let games = [(1, 4 * G), (2, 50 * G), (3, 2 * G)];
        assert_eq!(fitting(&games, 100 * G), (vec![1, 2, 3], 0));
        // The big one is left out; the small one after it still fits.
        assert_eq!(fitting(&games, 20 * G), (vec![1, 3], 1));
        assert_eq!(fitting(&games, 5 * G), (vec![], 3));
        assert_eq!(fitting(&games, 0), (vec![], 3));
    }

    #[test]
    fn a_removed_game_stays_removed_until_it_is_wanted_again() {
        let c = Mutex::new(Cache::open_in_memory().unwrap());
        wanted(&c, 5, false);
        wanted(&c, 6, false);
        assert_eq!(removed(&lock(&c)), HashSet::from([5, 6]));
        wanted(&c, 5, true);
        assert_eq!(removed(&lock(&c)), HashSet::from([6]));
    }
}
