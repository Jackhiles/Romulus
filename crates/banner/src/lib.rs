//! What a console's own menu shows for a game, read from the game's file: for a Nintendo
//! 3DS game the turning 3D model on the upper screen and its short tune, for a Wii game its
//! channel, for a Wii U game the picture and sound it starts with.
//!
//! [`read`] finds it, [`Banner::picture`] makes it ready to draw and [`Banner::tune`] the
//! sound. Files come from anywhere, so nothing here trusts a length or an offset: what
//! doesn't fit is an [`Error`], or is left out.

mod bytes;
mod cgfx;
mod layout;
mod lz;
mod ncch;
mod scene;
mod sound;
mod texture;
mod tpl;
mod wii;
mod wiiu;

pub use layout::Layout;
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

/// Endings of games whose banner can be read. Compressed or encrypted ones (`.zcci`, `.cia`,
/// `.wux`) are not among them.
const N3DS: &[&str] = &["3ds", "cci", "cxi", "app"];
const WII_U: &[&str] = &["wua", "rpx"];

fn is(game: &Path, endings: &[&str]) -> bool {
    game.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| endings.contains(&e.to_ascii_lowercase().as_str()))
}

/// Can `game` have a banner that [`read`] finds? By its name only. The channel of a Wii game
/// has to be taken out of the disc first: see [`Banner::from_opening`].
pub fn supported(game: &Path) -> bool {
    is(game, N3DS) || is(game, WII_U)
}

/// A banner is a common part, and parts that add to it for a region and language, often the
/// game's title. In order of preference: American and European English, Japanese.
const LANGUAGES: [usize; 3] = [10, 1, 9];

/// A game's banner, as it is in the file.
pub enum Banner {
    N3ds(Vec<u8>),
    /// The channel's archive and its sound.
    Wii(Vec<u8>, Vec<u8>),
    /// The picture and the sound.
    WiiU(Vec<u8>, Vec<u8>),
}

/// The banner of a 3DS or Wii U game; None when it has none.
pub fn read(game: &Path) -> Result<Option<Banner>> {
    if is(game, WII_U) {
        let (picture, sound) = wiiu::open(game)?;
        return Ok((!picture.is_empty()).then_some(Banner::WiiU(picture, sound)));
    }
    let Some(data) = ncch::banner(&mut std::fs::File::open(game)?)? else {
        return Ok(None);
    };
    if !data.starts_with(b"CBMD") {
        return Err(Error::Format("not a banner"));
    }
    Ok(Some(Banner::N3ds(data)))
}

impl Banner {
    /// From a Wii disc's file `opening.bnr`.
    pub fn from_opening(d: &[u8]) -> Result<Self> {
        let (channel, sound) = wii::open(d).ok_or(Error::Format("not a channel"))?;
        Ok(Self::Wii(channel, sound))
    }

    /// Packed for the UI: a [`Scene`] or a [`Layout`].
    pub fn picture(&self) -> Result<Vec<u8>> {
        match self {
            Self::N3ds(d) => scene(d).map(|s| s.encode()),
            Self::Wii(d, _) => wii::layout(d)
                .map(|l| l.encode())
                .ok_or(Error::Format("unknown channel")),
            Self::WiiU(d, _) => wiiu::tga(d)
                .map(|(w, h, rgba)| Layout::still(w, h, rgba).encode())
                .ok_or(Error::Format("unknown picture")),
        }
    }

    /// The tune as a WAV file.
    pub fn tune(&self) -> Result<Vec<u8>> {
        let sound = match self {
            Self::N3ds(d) => {
                let at = Bytes(d).u32(0x84).ok_or(Error::Format("too short"))? as usize;
                d.get(at..).filter(|_| at != 0).and_then(sound::cwav)
            }
            Self::Wii(_, d) => sound::bns(d),
            Self::WiiU(_, d) => sound::btsnd(d),
        };
        sound.ok_or(Error::Format("unknown tune"))
    }
}

/// The model of a 3DS game, its textures and its movement.
fn scene(d: &[u8]) -> Result<Scene> {
    let part = |n: usize| {
        let at = Bytes(d).u32(8 + n * 4).filter(|at| *at != 0)?;
        lz::unpack(d.get(at as usize..)?)
    };
    let mut files = vec![part(0).ok_or(Error::Format("damaged model"))?];
    files.extend(LANGUAGES.iter().find_map(|n| part(*n)));
    cgfx::scene(&files).ok_or(Error::Format("unknown model"))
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
        assert!(supported(Path::new("/x/Splatoon.wua")));
        assert!(!supported(Path::new("/x/NES Remix.wux")));
    }

    #[test]
    fn damaged_banners_are_errors() {
        for len in [4, 0x84, 0x88, 0x200] {
            let mut d = vec![0xffu8; len];
            d[..4].copy_from_slice(b"CBMD");
            let b = Banner::N3ds(d);
            assert!(b.picture().is_err());
            assert!(b.tune().is_err());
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
                Some("cbmd") => Banner::N3ds(std::fs::read(&p).unwrap()),
                Some("bnr") => Banner::from_opening(&std::fs::read(&p).unwrap()).unwrap(),
                _ if supported(&p) => read(&p).unwrap().unwrap(),
                _ => continue,
            };
            let start = std::time::Instant::now();
            let picture = banner.picture().unwrap();
            let took = start.elapsed();
            let tune = banner.tune().unwrap();
            println!(
                "{name}: {} bytes, tune {} bytes, {took:?}",
                picture.len(),
                tune.len()
            );
            if let Ok(out) = std::env::var("BANNER_OUT") {
                std::fs::write(format!("{out}/{name}.scene"), picture).unwrap();
                std::fs::write(format!("{out}/{name}.wav"), tune).unwrap();
            }
        }
    }

    /// Real games with bytes changed here and there: errors are fine, crashes are not.
    #[test]
    #[ignore]
    fn damaged_real_games() {
        let dir = std::env::var("BANNER_GAMES").unwrap();
        let mut seed = 1u32;
        let mut random = move |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as usize % below
        };
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            // What is inside, unpacked, where damage gets further.
            let whole = match p.extension().and_then(|e| e.to_str()) {
                Some("cbmd") => {
                    let d = std::fs::read(&p).unwrap();
                    let at = Bytes(&d).u32(8).unwrap() as usize;
                    lz::unpack(&d[at..]).unwrap()
                }
                Some("bnr") => wii::open(&std::fs::read(&p).unwrap()).unwrap().0,
                _ => continue,
            };
            for _ in 0..300 {
                let mut d = whole.clone();
                for _ in 0..1 + random(8) {
                    let reach = if random(2) == 0 { 0x4000 } else { d.len() };
                    let at = random(reach.min(d.len()));
                    d[at] = random(256) as u8;
                }
                let _ = cgfx::scene(&[d.clone()]);
                let _ = wii::layout(&d);
            }
        }
    }
}
