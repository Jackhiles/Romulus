//! What a Wii U shows and plays while a game starts: `meta/bootTvTex.tga` and
//! `meta/bootSound.btsnd`, from a ZArchive (`.wua`) or the game's folder. Disc images
//! (`.wud`, `.wux`) are encrypted.

use crate::bytes::Big;
use crate::{Error, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const PICTURE: &str = "bootTvTex.tga";
const SOUND: &str = "bootSound.btsnd";

/// Either can be missing.
pub fn open(game: &Path) -> Result<(Vec<u8>, Vec<u8>)> {
    if game
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("wua"))
    {
        let mut z = Archive::open(File::open(game)?)?;
        let meta = z.meta()?;
        return Ok((z.file(meta, PICTURE)?, z.file(meta, SOUND)?));
    }
    // .../code/game.rpx
    let meta = game.parent().and_then(Path::parent).map(|d| d.join("meta"));
    let read = |name| {
        let d = meta.as_ref().and_then(|m| std::fs::read(m.join(name)).ok());
        d.unwrap_or_default()
    };
    Ok((read(PICTURE), read(SOUND)))
}

const BLOCK: usize = 64 << 10;
const FOOTER: u64 = 144;
/// More than any archive's lists.
const MAX: u64 = 256 << 20;

/// A ZArchive: files cut into blocks that are compressed on their own, so little has to be
/// read for a small one.
struct Archive<F> {
    f: F,
    /// Where each run of 16 blocks starts, and how long they are.
    runs: Vec<u8>,
    names: Vec<u8>,
    tree: Vec<u8>,
    data: u64,
}

/// A folder: its first entry and how many.
type Folder = (u32, u32);

const BAD: Error = Error::Format("damaged archive");

impl<F: Read + Seek> Archive<F> {
    fn open(mut f: F) -> Result<Self> {
        let size = f.seek(SeekFrom::End(0))?;
        let mut read = |at: u64, len: u64| -> Result<Vec<u8>> {
            if len > MAX || at.checked_add(len).is_none_or(|end| end > size) {
                return Err(BAD);
            }
            let mut d = vec![0; len as usize];
            f.seek(SeekFrom::Start(at))?;
            f.read_exact(&mut d)?;
            Ok(d)
        };
        let foot = read(size.checked_sub(FOOTER).ok_or(BAD)?, FOOTER)?;
        let foot = Big(&foot);
        if foot.u32(140) != Some(0x169f_52d6) {
            return Err(BAD);
        }
        let mut part = |i: usize| {
            read(
                foot.u64(i * 16).ok_or(BAD)?,
                foot.u64(i * 16 + 8).ok_or(BAD)?,
            )
        };
        let (runs, names, tree) = (part(1)?, part(2)?, part(3)?);
        let data = foot.u64(0).ok_or(BAD)?;
        Ok(Self {
            f,
            runs,
            names,
            tree,
            data,
        })
    }

    /// The folder `meta` of the game itself, not of its update or extras.
    fn meta(&self) -> Result<Folder> {
        let root = self.folder(0).ok_or(BAD)?;
        let title = self
            .find(root, |n| n.starts_with("00050000"))
            .or_else(|| self.find(root, |n| n.starts_with("0005")))
            .ok_or(BAD)?;
        let title = self.folder(title).ok_or(BAD)?;
        let meta = self.find(title, |n| n.eq_ignore_ascii_case("meta"));
        meta.and_then(|m| self.folder(m)).ok_or(BAD)
    }

    fn folder(&self, i: u32) -> Option<Folder> {
        let (b, at) = (Big(&self.tree), i as usize * 16);
        // The first bit is set for a file.
        (b.u32(at)? >> 31 == 0).then_some((b.u32(at + 4)?, b.u32(at + 8)?))
    }

    fn name(&self, i: u32) -> Option<String> {
        let at = (Big(&self.tree).u32(i as usize * 16)? & 0x7fff_ffff) as usize;
        let b = Big(&self.names);
        let short = usize::from(b.u8(at)?);
        let name = if short & 0x80 == 0 {
            b.get(at + 1, short)?
        } else {
            b.get(at + 2, short & 0x7f | usize::from(b.u8(at + 1)?) << 7)?
        };
        Some(String::from_utf8_lossy(name).into_owned())
    }

    fn find(&self, (first, count): Folder, is: impl Fn(&str) -> bool) -> Option<u32> {
        (first..first.checked_add(count.min(100_000))?)
            .find(|i| self.name(*i).is_some_and(|n| is(&n)))
    }

    /// Empty when there is none.
    fn file(&mut self, folder: Folder, name: &str) -> Result<Vec<u8>> {
        let Some(i) = self.find(folder, |n| n.eq_ignore_ascii_case(name)) else {
            return Ok(Vec::new());
        };
        let (b, at) = (Big(&self.tree), i as usize * 16);
        let word = |k: usize| b.u32(at + k * 4).map(u64::from).ok_or(BAD);
        let (from, size, high) = (word(1)?, word(2)?, word(3)?);
        let (from, size) = (from | (high & 0xffff) << 32, size | (high >> 16) << 32);
        if size > MAX {
            return Err(BAD);
        }
        let (from, size) = (from as usize, size as usize);
        let mut out = Vec::with_capacity(size + BLOCK);
        for n in from / BLOCK..(from + size).div_ceil(BLOCK) {
            out.extend(self.block(n)?);
        }
        let start = from % BLOCK;
        out.get(start..start + size).map(<[u8]>::to_vec).ok_or(BAD)
    }

    fn block(&mut self, n: usize) -> Result<Vec<u8>> {
        let (b, at) = (Big(&self.runs), n / 16 * 40);
        let len = |i: usize| b.u16(at + 8 + i * 2).map(|l| u64::from(l) + 1);
        let mut start = self.data.saturating_add(b.u64(at).ok_or(BAD)?);
        for i in 0..n % 16 {
            start = start.saturating_add(len(i).ok_or(BAD)?);
        }
        let mut d = vec![0; len(n % 16).ok_or(BAD)? as usize];
        self.f.seek(SeekFrom::Start(start))?;
        self.f.read_exact(&mut d)?;
        // Blocks that don't get smaller are kept as they are.
        if d.len() == BLOCK {
            return Ok(d);
        }
        let mut out = Vec::with_capacity(BLOCK);
        ruzstd::decoding::StreamingDecoder::new(d.as_slice())
            .map_err(|_| BAD)?
            .take(BLOCK as u64)
            .read_to_end(&mut out)?;
        if out.len() == BLOCK {
            Ok(out)
        } else {
            Err(BAD)
        }
    }
}

/// An uncompressed TGA picture, to RGBA.
pub fn tga(d: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let le = |at: usize| {
        Some(usize::from(u16::from_le_bytes([
            *d.get(at)?,
            *d.get(at + 1)?,
        ])))
    };
    let (w, h, bytes) = (le(12)?, le(14)?, usize::from(*d.get(16)?) / 8);
    if d[2] != 2 || !(3..=4).contains(&bytes) || w == 0 || h == 0 || w > 2048 || h > 2048 {
        return None;
    }
    let from = 18 + usize::from(d[0]);
    let pixels = d.get(from..from + w * h * bytes)?;
    let mut out = Vec::with_capacity(w * h * 4);
    // The bottom row is first, unless a bit says otherwise.
    let down = d[17] & 0x20 != 0;
    for y in 0..h {
        let y = if down { y } else { h - 1 - y };
        for p in pixels[y * w * bytes..(y + 1) * w * bytes].chunks_exact(bytes) {
            // The screen has nothing behind it to see.
            out.extend([p[2], p[1], p[0], 255]);
        }
    }
    Some((w, h, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// An archive with one folder in another and a file, in one block kept as it is.
    fn archive() -> Vec<u8> {
        let mut d = vec![0u8; BLOCK];
        d[5..8].copy_from_slice(b"abc");
        let mut part = vec![(0u64, d.len() as u64)];
        let mut add = |d: &mut Vec<u8>, p: Vec<u8>| {
            part.push((d.len() as u64, p.len() as u64));
            d.extend(p);
        };
        let mut runs = vec![0; 40];
        runs[8..10].copy_from_slice(&[0xff, 0xff]);
        add(&mut d, runs);
        let mut names = vec![0u8];
        let mut at = Vec::new();
        for n in ["0005000e0_v1", "000500000_v0", "meta", PICTURE] {
            at.push(names.len() as u32);
            names.push(n.len() as u8);
            names.extend(n.bytes());
        }
        add(&mut d, names);
        let tree: Vec<u8> = [
            [0, 1, 2, 0],
            [at[0], 0, 0, 0],
            [at[1], 3, 1, 0],
            [at[2], 4, 1, 0],
            [at[3] | 1 << 31, 5, 3, 0],
        ]
        .into_iter()
        .flatten()
        .flat_map(u32::to_be_bytes)
        .collect();
        add(&mut d, tree);
        let mut foot = Vec::new();
        for (a, b) in part {
            foot.extend(a.to_be_bytes());
            foot.extend(b.to_be_bytes());
        }
        foot.resize(140, 0);
        foot.extend(0x169f_52d6u32.to_be_bytes());
        d.extend(foot);
        d
    }

    #[test]
    fn finds_the_games_own_files() {
        let mut z = Archive::open(Cursor::new(archive())).unwrap();
        let meta = z.meta().unwrap();
        assert_eq!(z.file(meta, PICTURE).unwrap(), b"abc");
        assert!(z.file(meta, SOUND).unwrap().is_empty());
    }

    #[test]
    fn damaged_archives() {
        assert!(Archive::open(Cursor::new(vec![0; 10])).is_err());
        assert!(Archive::open(Cursor::new(vec![0; 500])).is_err());
        let mut d = archive();
        let n = d.len();
        d[n - 144 + 16] = 0xff; // a list far outside
        assert!(Archive::open(Cursor::new(d)).is_err());
    }

    #[test]
    fn unpacked_games() {
        let dir = tempfile::tempdir().unwrap();
        for d in ["code", "meta"] {
            std::fs::create_dir(dir.path().join(d)).unwrap();
        }
        std::fs::write(dir.path().join("meta").join(PICTURE), "x").unwrap();
        let (p, s) = open(&dir.path().join("code/game.rpx")).unwrap();
        assert_eq!((p.as_slice(), s.len()), (b"x".as_slice(), 0));
    }

    #[test]
    fn pictures_start_at_the_bottom() {
        let mut d = vec![0u8; 18];
        (d[2], d[12], d[14], d[16]) = (2, 1, 2, 24);
        d.extend([1, 2, 3, 4, 5, 6]);
        assert_eq!(tga(&d).unwrap(), (1, 2, vec![6, 5, 4, 255, 3, 2, 1, 255]));
        assert!(tga(&d[..20]).is_none());
    }
}
