//! Sound packs: a folder with sound files that replace the menu sounds, bring music for the
//! menus, or both. A pack is only ever read as sound; nothing in it is run.

use std::path::{Path, PathBuf};

/// The menu sounds, by the names their files have (ui/src/lib/sounds.ts has the same).
pub const CUES: &[&str] = &["move", "select", "back", "tab", "error", "launch"];
/// The menu music's file name.
pub const MUSIC: &str = "music";
/// What can be played (see `rodio`'s features in Cargo.toml).
const TYPES: &[&str] = &["wav", "ogg", "mp3", "flac"];
/// Bigger files are not menu sounds.
const MAX_BYTES: u64 = 20 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pack {
    /// The folder's name.
    pub name: String,
    /// Menu sounds it has, with their files.
    pub sounds: Vec<(&'static str, PathBuf)>,
    pub music: Option<PathBuf>,
}

/// The packs in `dir`, by name. Folders without a sound that is known are left out.
pub fn list(dir: &Path) -> Vec<Pack> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut packs: Vec<_> = rd.flatten().filter_map(|e| read(&e.path())).collect();
    packs.sort_by_key(|p| p.name.to_lowercase());
    packs
}

/// The pack of that name. Names come from the settings, so only what [`list`] finds counts.
pub fn find(dir: &Path, name: &str) -> Option<Pack> {
    list(dir).into_iter().find(|p| p.name == name)
}

fn read(dir: &Path) -> Option<Pack> {
    let name = dir.file_name()?.to_str()?.to_string();
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    let of = |what: &str| {
        files.iter().find(|p| {
            let part = |s: Option<&std::ffi::OsStr>| {
                s.and_then(|s| s.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase()
            };
            part(p.file_stem()) == what && TYPES.contains(&part(p.extension()).as_str())
        })
    };
    let pack = Pack {
        name,
        sounds: CUES
            .iter()
            .filter_map(|c| Some((*c, of(c)?.clone())))
            .collect(),
        music: of(MUSIC).cloned(),
    };
    (!pack.sounds.is_empty() || pack.music.is_some()).then_some(pack)
}

/// A pack's menu sounds, ready to play, and the files that can't be.
#[cfg(not(target_os = "android"))]
pub fn load(pack: &Pack) -> (crate::Sounds, Vec<PathBuf>) {
    let mut sounds = crate::Sounds::new();
    let mut broken = Vec::new();
    for (cue, file) in &pack.sounds {
        match decode(file) {
            Some(s) => {
                sounds.insert(cue, s);
            }
            None => broken.push(file.clone()),
        }
    }
    let playable = |p: &PathBuf| {
        let file = std::fs::File::open(p).ok()?;
        rodio::Decoder::new(std::io::BufReader::new(file))
            .ok()?
            .next()
    };
    broken.extend(pack.music.iter().filter(|m| playable(m).is_none()).cloned());
    (sounds, broken)
}

#[cfg(not(target_os = "android"))]
fn decode(file: &Path) -> Option<rodio::buffer::SamplesBuffer> {
    use rodio::Source;
    if std::fs::metadata(file).ok()?.len() > MAX_BYTES {
        return None;
    }
    let data = std::io::Cursor::new(std::fs::read(file).ok()?);
    let d = rodio::Decoder::new(data).ok()?;
    let (channels, rate) = (d.channels(), d.sample_rate());
    let most = crate::MAX_FILE_SOUND * rate.get() as usize * channels.get() as usize;
    let samples: Vec<rodio::Sample> = d.take(most).collect();
    (!samples.is_empty()).then(|| rodio::buffer::SamplesBuffer::new(channels, rate, samples))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A mono WAV file, 8 kHz.
    pub fn wav(samples: usize) -> Vec<u8> {
        let mut d = b"RIFF".to_vec();
        d.extend((36 + samples as u32 * 2).to_le_bytes());
        d.extend(b"WAVEfmt ");
        d.extend(16u32.to_le_bytes());
        d.extend([1, 0, 1, 0]);
        d.extend(8000u32.to_le_bytes());
        d.extend(16000u32.to_le_bytes());
        d.extend([2, 0, 16, 0]);
        d.extend(b"data");
        d.extend((samples as u32 * 2).to_le_bytes());
        d.extend((0..samples).flat_map(|i| ((i % 50) as i16 * 100).to_le_bytes()));
        d
    }

    fn folder() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        let put = |p: &str, data: &[u8]| {
            let p = d.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        put("Wii/Move.WAV", &wav(800));
        put("Wii/select.ogg", b"broken");
        put("Wii/music.mp3", b"broken too");
        put("Wii/run.sh", b"#!/bin/sh");
        put("arcade/music.wav", &wav(80_000));
        put("Empty/readme.txt", b"x");
        put("move.wav", &wav(10));
        d
    }

    #[test]
    fn lists_folders_with_sounds() {
        let d = folder();
        let packs = list(d.path());
        let names: Vec<_> = packs.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["arcade", "Wii"]);
        assert!(packs[0].sounds.is_empty() && packs[0].music.is_some());
        let cues: Vec<_> = packs[1].sounds.iter().map(|s| s.0).collect();
        assert_eq!(cues, ["move", "select"]);
        assert!(list(&d.path().join("none")).is_empty());
    }

    #[test]
    fn finds_only_listed_packs() {
        let d = folder();
        let inner = d.path().join("Empty");
        assert!(find(d.path(), "Wii").is_some());
        for bad in ["", "..", "../Wii", "Empty", "wii"] {
            assert!(find(&inner, bad).is_none() && find(d.path(), bad).is_none());
        }
    }

    #[test]
    fn says_which_files_are_broken() {
        let d = folder();
        let (sounds, broken) = load(&find(d.path(), "Wii").unwrap());
        assert_eq!(sounds.keys().copied().collect::<Vec<_>>(), ["move"]);
        let names: Vec<_> = broken.iter().filter_map(|p| p.file_name()).collect();
        assert_eq!(names, ["select.ogg", "music.mp3"]);
        assert!(load(&find(d.path(), "arcade").unwrap()).1.is_empty());
    }
}
