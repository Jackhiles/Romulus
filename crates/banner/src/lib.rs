//! What a console's own menu shows for a game, read from the game's file: for a Nintendo
//! 3DS game the turning 3D model on the upper screen and its short tune.
//!
//! [`read`] finds the banner, [`Banner::scene`] makes the model ready to draw and
//! [`Banner::tune`] the sound. Files come from anywhere, so nothing here trusts a length or
//! an offset: what doesn't fit is an [`Error`], or is left out.

mod bytes;
mod cgfx;
mod cwav;
mod lz11;
mod ncch;
mod scene;
mod texture;

pub use scene::Scene;

use bytes::Bytes;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read the game: {0}")]
    Io(#[from] std::io::Error),
    #[error("the game is encrypted")]
    Encrypted,
    #[error("the banner can't be read: {0}")]
    Format(&'static str),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Endings of 3DS games whose banner can be read. Compressed and installable ones
/// (`.zcci`, `.cia`) are not among them.
const N3DS: &[&str] = &["3ds", "cci", "cxi", "app"];

/// Can `game` have a banner this crate reads? By its name only.
pub fn supported(game: &Path) -> bool {
    game.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| N3DS.contains(&e.to_ascii_lowercase().as_str()))
}

/// A banner is a common part, and parts that add to it for a region and language, often the
/// game's title. In order of preference: American and European English, Japanese.
const LANGUAGES: [usize; 3] = [10, 1, 9];

/// A game's banner, as it is in the file.
pub struct Banner(Vec<u8>);

/// The banner of a 3DS game; None when it has none.
pub fn read(game: &Path) -> Result<Option<Banner>> {
    let Some(data) = ncch::banner(&mut std::fs::File::open(game)?)? else {
        return Ok(None);
    };
    if !data.starts_with(b"CBMD") {
        return Err(Error::Format("not a banner"));
    }
    Ok(Some(Banner(data)))
}

impl Banner {
    /// The model, its textures and its movement.
    pub fn scene(&self) -> Result<Scene> {
        let part = |n: usize| {
            let at = Bytes(&self.0).u32(8 + n * 4).filter(|at| *at != 0)?;
            lz11::unpack(self.0.get(at as usize..)?)
        };
        let mut files = vec![part(0).ok_or(Error::Format("damaged model"))?];
        files.extend(LANGUAGES.iter().find_map(|n| part(*n)));
        cgfx::scene(&files).ok_or(Error::Format("unknown model"))
    }

    /// The tune as a WAV file.
    pub fn tune(&self) -> Result<Vec<u8>> {
        let b = Bytes(&self.0);
        let at = b.u32(0x84).ok_or(Error::Format("too short"))? as usize;
        let sound = self.0.get(at..).filter(|_| at != 0);
        cwav::to_wav(sound.ok_or(Error::Format("no tune"))?).ok_or(Error::Format("unknown tune"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_games_by_name() {
        assert!(supported(Path::new("/x/Mario Kart 7 (U).cxi")));
        assert!(supported(Path::new("/x/Kirby.3DS")));
        assert!(!supported(Path::new("/x/Kirby.zcci")));
        assert!(!supported(Path::new("/x/Kirby")));
    }

    #[test]
    fn damaged_banners_are_errors() {
        for len in [4, 0x84, 0x88, 0x200] {
            let mut d = vec![0xffu8; len];
            d[..4].copy_from_slice(b"CBMD");
            assert!(Banner(d.clone()).scene().is_err());
            assert!(Banner(d).tune().is_err());
        }
    }

    /// Reads real games: `BANNER_GAMES=/folder cargo test -p banner -- --ignored --nocapture`.
    /// `BANNER_OUT` keeps what comes out.
    #[test]
    #[ignore]
    fn real_games() {
        let dir = std::env::var("BANNER_GAMES").unwrap();
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            let name = p.file_stem().unwrap().to_string_lossy().into_owned();
            let banner = match p.extension().and_then(|e| e.to_str()) {
                Some("cbmd") => Banner(std::fs::read(&p).unwrap()),
                _ if supported(&p) => read(&p).unwrap().unwrap(),
                _ => continue,
            };
            let start = std::time::Instant::now();
            let s = banner.scene().unwrap();
            let took = start.elapsed();
            let tune = banner.tune().unwrap();
            println!(
                "{name}: {} draws, {} textures, {} bones, {} moving, tune {} bytes, {took:?}",
                s.draws.len(),
                s.textures.len(),
                s.bones.len(),
                s.motion.len(),
                tune.len()
            );
            assert!(!s.draws.is_empty());
            if let Ok(out) = std::env::var("BANNER_OUT") {
                std::fs::write(format!("{out}/{name}.scene"), s.encode()).unwrap();
                std::fs::write(format!("{out}/{name}.wav"), tune).unwrap();
            }
        }
    }
}
