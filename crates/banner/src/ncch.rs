//! Finds the banner in a 3DS cartridge image (NCSD) or its program (NCCH). Only the few
//! sectors needed are read.

use crate::bytes::Bytes;
use crate::{Error, Result};
use std::io::{Read, Seek, SeekFrom};

const UNIT: u64 = 0x200;
/// Real ones are up to 1 MB.
const MAX: u32 = 16 << 20;

fn at(f: &mut (impl Read + Seek), at: u64, len: usize) -> Result<Vec<u8>> {
    let mut out = vec![0; len];
    f.seek(SeekFrom::Start(at))?;
    f.read_exact(&mut out)?;
    Ok(out)
}

pub fn banner(f: &mut (impl Read + Seek)) -> Result<Option<Vec<u8>>> {
    const SHORT: Error = Error::Format("too short");
    let head = at(f, 0, UNIT as usize)?;
    let magic = |h: &[u8]| h[0x100..0x104].to_vec();
    let (start, ncch) = if magic(&head) == b"NCSD" {
        // The first partition is the game.
        let start = u64::from(Bytes(&head).u32(0x120).ok_or(SHORT)?) * UNIT;
        (start, at(f, start, UNIT as usize)?)
    } else {
        (0, head)
    };
    if magic(&ncch) != b"NCCH" {
        return Err(Error::Format("not a 3DS game"));
    }
    if ncch[0x18f] & 4 == 0 {
        return Err(Error::Encrypted);
    }
    let files = u64::from(Bytes(&ncch).u32(0x1a0).ok_or(SHORT)?) * UNIT;
    if files == 0 {
        return Ok(None);
    }
    let files = start + files;
    let list = at(f, files, UNIT as usize)?;
    for e in list[..160].as_chunks::<16>().0 {
        if &e[..8] != b"banner\0\0" {
            continue;
        }
        let e = Bytes(e);
        let (offset, size) = (e.u32(8).ok_or(SHORT)?, e.u32(12).ok_or(SHORT)?);
        if size == 0 || size > MAX {
            return Err(Error::Format("odd size"));
        }
        return at(f, files + UNIT + u64::from(offset), size as usize).map(Some);
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn ncch(clear: bool, name: &[u8; 8]) -> Vec<u8> {
        let mut d = vec![0u8; 0x800];
        d[0x100..0x104].copy_from_slice(b"NCCH");
        d[0x18f] = if clear { 4 } else { 0 };
        d[0x1a0] = 1; // files at 0x200
        d[0x200..0x208].copy_from_slice(name);
        d[0x208] = 0x10;
        d[0x20c] = 4;
        d[0x410..0x414].copy_from_slice(b"CBMD");
        d
    }

    #[test]
    fn finds_it_in_both_containers() {
        let game = ncch(true, b"banner\0\0");
        assert_eq!(banner(&mut Cursor::new(&game)).unwrap().unwrap(), b"CBMD");
        let mut card = vec![0u8; 0x400];
        card[0x100..0x104].copy_from_slice(b"NCSD");
        card[0x120] = 2;
        card.extend(game);
        assert_eq!(banner(&mut Cursor::new(&card)).unwrap().unwrap(), b"CBMD");
    }

    #[test]
    fn without_one() {
        let none = banner(&mut Cursor::new(ncch(true, b"icon\0\0\0\0")));
        assert!(none.unwrap().is_none());
        let locked = banner(&mut Cursor::new(ncch(false, b"banner\0\0")));
        assert!(matches!(locked, Err(Error::Encrypted)));
        assert!(banner(&mut Cursor::new(vec![0u8; 0x200])).is_err());
        assert!(banner(&mut Cursor::new(b"short")).is_err());
    }
}
