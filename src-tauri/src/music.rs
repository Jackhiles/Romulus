//! Music for the focused game. Sources, in order: a file in the user's music folder
//! named after the game, then the first soundtrack track RomM has for it (downloaded
//! once and cached). Copyrighted music is never fetched from anywhere else.
//!
//! Also the sound packs (`crates/music/src/pack.rs`) in the `sound-packs` folder.

use crate::state::{AppState, lock};
use std::path::{Path, PathBuf};
use tauri::State;

const AUDIO: &[&str] = &["mp3", "ogg", "flac", "wav", "opus"];

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// A track in `dir` whose name matches one of `names` (ignoring case, spaces and
/// punctuation).
pub fn user_track(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    let wanted: Vec<String> = names
        .iter()
        .map(|n| norm(n))
        .filter(|n| !n.is_empty())
        .collect();
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(str::to_ascii_lowercase)
                .unwrap_or_default();
            AUDIO.contains(&ext.as_str())
                && p.file_stem()
                    .is_some_and(|s| wanted.contains(&norm(&s.to_string_lossy())))
        })
}

/// Play music for this game (keeps playing if it already is). Returns whether a track
/// was found.
#[tauri::command]
pub async fn preview_music(state: State<'_, AppState>, rom_id: i64) -> Result<bool, String> {
    if !lock(&state.config).music || state.playing.load(std::sync::atomic::Ordering::SeqCst) {
        return Ok(false);
    }
    if *lock(&state.music_for) == Some(rom_id) {
        return Ok(true);
    }
    let (client, cache) = {
        let s = state.session.read().await;
        let s = s.as_ref().ok_or("no server set")?;
        (s.client.clone(), s.cache.clone())
    };
    let Some((row, json)) = lock(&cache).rom(rom_id).map_err(|e| e.to_string())? else {
        return Ok(false);
    };
    let music_dir = state.paths.data_dir.join("music");
    let stem = json["fs_name_no_ext"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let mut track = user_track(&music_dir, &[&row.title, &stem]);

    if track.is_none() && json["has_soundtrack"].as_bool() == Some(true) {
        let files = client.rom_files(rom_id).await.map_err(|e| e.to_string())?;
        let mut st: Vec<_> = files
            .files
            .into_iter()
            .filter(|f| f.category.as_deref() == Some("soundtrack"))
            .collect();
        st.sort_by_key(|f| f.file_name.to_lowercase());
        if let Some(f) = st.into_iter().next() {
            let ext = Path::new(&f.file_name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("mp3")
                .to_ascii_lowercase();
            let cached = state
                .paths
                .cache_dir
                .join("music")
                .join(format!("{}.{ext}", f.id));
            if !cached.is_file() {
                std::fs::create_dir_all(cached.parent().unwrap_or(Path::new(".")))
                    .map_err(|e| e.to_string())?;
                let dl = client
                    .download_file(&f, 0)
                    .await
                    .map_err(|e| e.to_string())?;
                let bytes = dl.response.bytes().await.map_err(|e| e.to_string())?;
                let tmp = cached.with_extension("part");
                std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
                std::fs::rename(&tmp, &cached).map_err(|e| e.to_string())?;
            }
            track = Some(cached);
        }
    }
    // The focus may have moved on while downloading.
    match track {
        Some(t) => {
            *lock(&state.music_for) = Some(rom_id);
            state.music.play(t);
            Ok(true)
        }
        None => {
            stop(&state);
            Ok(false)
        }
    }
}

pub fn stop(state: &AppState) {
    if lock(&state.music_for).take().is_some() {
        state.music.stop();
    }
}

#[tauri::command]
pub fn stop_music(state: State<'_, AppState>) {
    stop(&state);
}

/// A note of a menu sound, as `ui/src/lib/sounds.ts` describes it.
#[derive(serde::Deserialize)]
pub struct Note {
    at: f32,
    len: f32,
    freq: f32,
    to: Option<f32>,
    wave: String,
    peak: f32,
}

/// Play a menu sound: the pack's `cue`, or else these notes. False when there is no audio device here (or on Android), where the
/// web view may still have one. The AppImage's web view can't play sound: it has no
/// GStreamer plugins.
#[tauri::command]
pub fn play_sound(state: State<'_, AppState>, cue: &str, notes: Vec<Note>, gain: f32) -> bool {
    let notes: Vec<_> = notes
        .into_iter()
        .map(|n| music::Note {
            at: n.at,
            len: n.len,
            freq: n.freq,
            to: n.to,
            triangle: n.wave == "triangle",
            peak: n.peak,
        })
        .collect();
    state.music.sound(cue, &notes, gain)
}

/// The folder with the user's sound packs, a folder each.
pub fn packs_dir(paths: &crate::paths::Paths) -> PathBuf {
    paths.data_dir.join("sound-packs")
}

/// Use the pack from the settings (again): its menu sounds and menu music. Returns the
/// names of files in it that can't be played.
pub fn use_pack(state: &AppState) -> Vec<String> {
    // One at a time: the last one sees the settings as they are then.
    static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _busy = lock(&BUSY);
    let (name, menu_music) = {
        let c = lock(&state.config);
        (c.sound_pack.clone(), c.menu_music)
    };
    let pack = (!name.is_empty())
        .then(|| music::pack::find(&packs_dir(&state.paths), &name))
        .flatten();
    let Some(pack) = pack else {
        if !name.is_empty() {
            tracing::warn!("the sound pack {name} isn't there; using the built-in sounds");
        }
        state.music.set_sounds(Default::default());
        state.music.menu(None);
        return Vec::new();
    };
    #[cfg(target_os = "android")]
    let (sounds, broken) = (music::Sounds::new(), Vec::<PathBuf>::new());
    #[cfg(not(target_os = "android"))]
    let (sounds, broken) = music::pack::load(&pack);
    state.music.set_sounds(sounds);
    let song = pack.music.filter(|m| menu_music && !broken.contains(m));
    state.music.menu(song);
    let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned());
    broken.iter().filter_map(name).collect()
}

#[derive(serde::Serialize)]
pub struct PackInfo {
    name: String,
    /// How many of the menu sounds it has.
    sounds: usize,
    music: bool,
}

#[derive(serde::Serialize)]
pub struct Packs {
    folder: PathBuf,
    packs: Vec<PackInfo>,
    /// Files of the chosen pack that can't be played.
    broken: Vec<String>,
}

/// The packs there are. The chosen one is read again, for changed files.
#[tauri::command]
pub async fn sound_packs(app: tauri::AppHandle) -> Result<Packs, String> {
    use tauri::Manager;
    let read = move || {
        let state = app.state::<AppState>();
        let folder = packs_dir(&state.paths);
        let packs = music::pack::list(&folder).into_iter().map(|p| PackInfo {
            name: p.name,
            sounds: p.sounds.len(),
            music: p.music.is_some(),
        });
        Packs {
            packs: packs.collect(),
            broken: use_pack(&state),
            folder,
        }
    };
    tauri::async_runtime::spawn_blocking(read)
        .await
        .map_err(|e| e.to_string())
}

const PACKS_HELP: &str = "\
Sound packs for Romulus

Make a folder here for each pack and put sound files in it. Their names say what they are:

  move     the cursor moves
  select   something is chosen
  back     going back
  tab      switching tabs or pages
  error    something went wrong
  launch   a game starts
  music    music for the menus, played over and over

They can be .wav, .ogg, .mp3 or .flac, for example \"move.wav\" and \"music.mp3\".
A pack doesn't need all of them: what is missing keeps Romulus' own sound.
Then choose the pack in Settings > Sound.
";

/// Show the packs' folder in the file manager, with a text that explains it.
#[tauri::command]
pub fn open_sound_packs(state: State<'_, AppState>) -> Result<(), String> {
    let dir = packs_dir(&state.paths);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let help = dir.join("How to make a sound pack.txt");
    if !help.exists() {
        std::fs::write(help, PACKS_HELP).map_err(|e| e.to_string())?;
    }
    let mut cmd = if cfg!(windows) {
        std::process::Command::new("explorer")
    } else {
        launcher::host_command("xdg-open")
    };
    cmd.arg(&dir).spawn().map(drop).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_user_tracks_by_name() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("Katamari Damacy.mp3"), b"x").unwrap();
        std::fs::write(d.path().join("notes.txt"), b"x").unwrap();
        assert!(user_track(d.path(), &["katamari damacy", "Katamari Damacy (USA)"]).is_some());
        assert!(user_track(d.path(), &["KATAMARI-DAMACY"]).is_some());
        assert!(user_track(d.path(), &["Notes"]).is_none());
        assert!(user_track(d.path(), &["Other"]).is_none());
    }
}
