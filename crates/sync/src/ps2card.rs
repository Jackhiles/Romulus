//! PCSX2 memory cards. Games share a card, and a card that is one file can't sync per
//! game. PCSX2 also takes a folder as a card, with the saves as plain folders in it. This
//! copies a card file's saves into a new folder card and makes PCSX2 use that one. The
//! old card is never changed.
//!
//! The card's file system: a superblock, a FAT reached through two levels of indirection,
//! and directories of 512-byte entries (Ross Ridge, "PlayStation 2 Memory Card File
//! System").

use crate::layout::{formatted_superblock, ini_value};
use std::io::{Error, Result};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const MAGIC: &[u8] = b"Sony PS2 Memory Card Format ";
const ENTRY: usize = 512;
const IN_USE: u16 = 0x8000;
const DIR: u16 = 0x0020;
const FILE: u16 = 0x0010;
/// Deeper than any game goes; a damaged card could loop.
const MAX_DEPTH: usize = 8;

fn bad(m: &str) -> Error {
    Error::other(format!("the memory card is damaged ({m})"))
}

fn u16_at(b: &[u8], o: usize) -> usize {
    u16::from_le_bytes([b[o], b[o + 1]]) as usize
}

fn u32_at(b: &[u8], o: usize) -> usize {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as usize
}

/// A file or folder on the card.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Relative to the card's root, with `/`.
    pub path: String,
    /// None for a folder.
    pub data: Option<Vec<u8>>,
    pub modified: Option<SystemTime>,
}

struct Card {
    /// The pages without their error correction bytes.
    data: Vec<u8>,
    cluster: usize,
    alloc: usize,
    ifc: Vec<usize>,
}

struct Entry {
    mode: u16,
    length: usize,
    cluster: usize,
    modified: Option<SystemTime>,
    name: Vec<u8>,
}

impl Card {
    fn cluster(&self, n: usize) -> Result<&[u8]> {
        n.checked_mul(self.cluster)
            .and_then(|at| self.data.get(at..at.checked_add(self.cluster)?))
            .ok_or_else(|| bad("a link points outside it"))
    }

    /// The cluster after `n` in its chain; None at the end.
    fn next(&self, n: usize) -> Result<Option<usize>> {
        let per = self.cluster / 4;
        let ifc = *self
            .ifc
            .get(n / per / per)
            .ok_or_else(|| bad("a link points outside it"))?;
        let fat = u32_at(self.cluster(ifc)?, (n / per % per) * 4);
        let e = u32_at(self.cluster(fat)?, (n % per) * 4);
        Ok((e != 0xFFFF_FFFF && e & 0x8000_0000 != 0).then_some(e & 0x7FFF_FFFF))
    }

    /// `length` bytes of the chain that starts at `first`.
    fn read(&self, first: usize, length: usize) -> Result<Vec<u8>> {
        if length > self.data.len() {
            return Err(bad("a file is bigger than the card"));
        }
        let mut out = Vec::with_capacity(length);
        let mut at = Some(first);
        while out.len() < length {
            let n = at.ok_or_else(|| bad("a file is cut short"))?;
            let c = self.cluster(self.alloc + n)?;
            out.extend_from_slice(&c[..c.len().min(length - out.len())]);
            if out.len() < length {
                at = self.next(n)?;
            }
        }
        Ok(out)
    }

    fn folder(&self, first: usize, entries: usize) -> Result<Vec<Entry>> {
        let size = entries
            .checked_mul(ENTRY)
            .ok_or_else(|| bad("a folder is too big"))?;
        Ok(self
            .read(first, size)?
            .as_chunks::<ENTRY>()
            .0
            .iter()
            .map(|e| Entry {
                mode: u16_at(e, 0) as u16,
                length: u32_at(e, 4),
                cluster: u32_at(e, 0x10),
                modified: time_of(&e[0x18..0x20]),
                name: e[0x40..0x60]
                    .iter()
                    .copied()
                    .take_while(|c| *c != 0)
                    .collect(),
            })
            .collect())
    }

    fn walk(
        &self,
        at: &str,
        first: usize,
        entries: usize,
        depth: usize,
        out: &mut Contents,
    ) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(bad("folders are nested too deep"));
        }
        for e in self.folder(first, entries)? {
            if e.mode & IN_USE == 0 || e.name == b"." || e.name == b".." {
                continue;
            }
            let Some(name) = plain_name(&e.name) else {
                out.skipped
                    .push(format!("{at}{}", String::from_utf8_lossy(&e.name)));
                continue;
            };
            let path = format!("{at}{name}");
            if e.mode & DIR != 0 {
                out.items.push(Item {
                    path: path.clone(),
                    data: None,
                    modified: e.modified,
                });
                self.walk(&format!("{path}/"), e.cluster, e.length, depth + 1, out)?;
            } else if e.mode & FILE != 0 {
                out.items.push(Item {
                    path,
                    data: Some(if e.length == 0 {
                        Vec::new()
                    } else {
                        self.read(e.cluster, e.length)?
                    }),
                    modified: e.modified,
                });
            }
        }
        Ok(())
    }
}

/// A name that is the same on the card and on disk. PCSX2 renames the others and keeps
/// their real names in files of its own, which Romulus doesn't write.
fn plain_name(n: &[u8]) -> Option<String> {
    let ok = !n.is_empty()
        && !n.starts_with(b".")
        && n.iter()
            .all(|c| (0x20..0x7F).contains(c) && !b"/\\:*?\"<>|%".contains(c));
    ok.then(|| String::from_utf8_lossy(n).into_owned())
}

/// The card's clock: second, minute, hour, day, month, year, in Japan's time.
fn time_of(b: &[u8]) -> Option<SystemTime> {
    let month = time::Month::try_from(b[5]).ok()?;
    let date =
        time::Date::from_calendar_date(i32::from(u16::from_le_bytes([b[6], b[7]])), month, b[4])
            .ok()?;
    let t = time::Time::from_hms(b[3], b[2], b[1]).ok()?;
    let at = date
        .with_time(t)
        .assume_offset(time::UtcOffset::from_hms(9, 0, 0).ok()?);
    let secs = u64::try_from(at.unix_timestamp()).ok()?;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
}

/// What is on a card.
#[derive(Debug, Default, PartialEq)]
pub struct Contents {
    pub items: Vec<Item>,
    /// Entries whose names can't be plain file names.
    pub skipped: Vec<String>,
}

/// Read a card file (`Mcd001.ps2`). A card that was never formatted is empty.
pub fn read(raw: &[u8]) -> Result<Contents> {
    if raw.len() < ENTRY {
        return Err(bad("it is too small"));
    }
    if !raw.starts_with(MAGIC) {
        return if raw.iter().all(|b| *b == 0xFF) || raw.iter().all(|b| *b == 0) {
            Ok(Contents::default())
        } else {
            Err(Error::other("this isn't a PS2 memory card"))
        };
    }
    let page = u16_at(raw, 0x28);
    let per_cluster = u16_at(raw, 0x2A);
    let clusters = u32_at(raw, 0x30);
    if page != 512 || !(1..=16).contains(&per_cluster) || clusters > 1 << 20 {
        return Err(Error::other("this memory card's size isn't supported"));
    }
    let pages = clusters * per_cluster;
    // Card images have 16 bytes of error correction after each page, or none.
    let data = if raw.len() == pages * (page + 16) {
        raw.chunks_exact(page + 16)
            .flat_map(|p| p[..page].iter().copied())
            .collect()
    } else if raw.len() == pages * page {
        raw.to_vec()
    } else {
        return Err(bad("its size is wrong"));
    };
    let card = Card {
        cluster: page * per_cluster,
        alloc: u32_at(&data, 0x34),
        ifc: (0..32).map(|i| u32_at(&data, 0x50 + i * 4)).collect(),
        data,
    };
    let root = u32_at(&card.data, 0x3C);
    // The root's own entry (".") says how many it has.
    let own = card
        .folder(root, 1)?
        .pop()
        .ok_or_else(|| bad("no root folder"))?;
    let mut out = Contents::default();
    card.walk("", root, own.length, 0, &mut out)?;
    Ok(out)
}

/// Write `contents` as a new folder card at `dest`, which must not exist.
pub fn write_folder(contents: &Contents, dest: &Path) -> Result<()> {
    if dest.exists() {
        return Err(Error::other("the new memory card already exists"));
    }
    let tmp = dest.with_extension("romulus-tmp");
    // Only ever Romulus' own unfinished copy.
    if tmp.exists() {
        std::fs::remove_dir_all(&tmp)?;
    }
    std::fs::create_dir_all(&tmp)?;
    std::fs::write(tmp.join("_pcsx2_superblock"), formatted_superblock())?;
    for i in &contents.items {
        let to = tmp.join(&i.path);
        match &i.data {
            None => std::fs::create_dir_all(&to)?,
            Some(b) => {
                std::fs::write(&to, b)?;
                if let Some(t) = i.modified {
                    std::fs::File::options()
                        .write(true)
                        .open(&to)?
                        .set_modified(t)?;
                }
            }
        }
    }
    std::fs::rename(&tmp, dest)
}

/// `ini` with `key` in `[section]` set to `value`; None if it isn't there.
fn with_value(ini: &str, section: &str, key: &str, value: &str) -> Option<String> {
    let mut inside = false;
    let mut done = false;
    let mut out = String::with_capacity(ini.len());
    for line in ini.split_inclusive('\n') {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == format!("[{section}]");
        }
        if inside
            && !done
            && let Some((k, _)) = t.split_once('=')
            && k.trim() == key
        {
            let end = &line[line.trim_end_matches(['\r', '\n']).len()..];
            out.push_str(&format!("{key} = {value}{end}"));
            done = true;
        } else {
            out.push_str(line);
        }
    }
    done.then_some(out)
}

/// What [`split`] did.
#[derive(Debug, PartialEq, serde::Serialize)]
pub struct Split {
    /// Save folders copied to the new card.
    pub saves: usize,
    /// Ones that couldn't be; they are still on the old card.
    pub skipped: Vec<String>,
}

/// The card file in PCSX2's slot 1, when it is one.
pub fn shared_card(ini: &str, default_cards: &Path) -> Option<PathBuf> {
    let card = crate::layout::pcsx2_card(ini, default_cards);
    card.is_file().then_some(card)
}

/// Give PCSX2 a folder card with everything on its shared card, in slot 1. The old card
/// stays where it is; it and PCSX2's settings are also copied to `backup`.
pub fn split(ini_path: &Path, default_cards: &Path, backup: &Path) -> Result<Split> {
    // RetroDECK may link its settings elsewhere: replace the file, not the link.
    let ini_path = std::fs::canonicalize(ini_path)?;
    let ini = std::fs::read_to_string(&ini_path)?;
    let old = shared_card(&ini, default_cards)
        .ok_or_else(|| Error::other("PCSX2 isn't using a memory card file"))?;
    if ini_value(&ini, "MemoryCards", "Slot1_Filename").is_none() {
        return Err(Error::other("PCSX2's settings don't name its memory card"));
    }
    let contents = read(&std::fs::read(&old)?)?;
    let dir = old.parent().ok_or_else(|| Error::other("no card folder"))?;
    let name = (1..100)
        .map(|n| match n {
            1 => "Romulus.ps2".to_string(),
            n => format!("Romulus {n}.ps2"),
        })
        .find(|n| !dir.join(n).exists())
        .ok_or_else(|| Error::other("too many memory cards"))?;
    let new_ini = with_value(&ini, "MemoryCards", "Slot1_Filename", &name)
        .ok_or_else(|| Error::other("PCSX2's settings don't name its memory card"))?;
    std::fs::create_dir_all(backup)?;
    std::fs::copy(&old, backup.join(old.file_name().unwrap_or_default()))?;
    std::fs::copy(&ini_path, backup.join("PCSX2.ini"))?;
    write_folder(&contents, &dir.join(&name))?;
    let tmp = ini_path.with_extension("ini.romulus-tmp");
    std::fs::write(&tmp, new_ini)?;
    std::fs::rename(&tmp, &ini_path)?;
    tracing::info!("PCSX2 now uses the folder card {name}");
    Ok(Split {
        saves: contents
            .items
            .iter()
            .filter(|i| i.data.is_none() && !i.path.contains('/'))
            .count(),
        skipped: contents.skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLUSTER: usize = 1024;
    const ALLOC: usize = 41;

    fn entry(mode: u16, len: usize, cluster: usize, name: &str) -> Vec<u8> {
        let mut e = vec![0u8; ENTRY];
        e[0..2].copy_from_slice(&(mode | IN_USE).to_le_bytes());
        e[4..8].copy_from_slice(&(len as u32).to_le_bytes());
        e[0x10..0x14].copy_from_slice(&(cluster as u32).to_le_bytes());
        // 2005-03-04 09:06:07 in Japan
        e[0x18..0x20].copy_from_slice(&[0, 7, 6, 9, 4, 3, 0xD5, 0x07]);
        e[0x40..0x40 + name.len()].copy_from_slice(name.as_bytes());
        e
    }

    /// An 8 MB card with one save of two files, the second over two clusters that are
    /// not next to each other. `ecc`: with the bytes a real card has after each page.
    fn card(ecc: bool) -> Vec<u8> {
        let mut c = vec![0xFFu8; 8192 * CLUSTER];
        let sb = formatted_superblock();
        c[..sb.len()].copy_from_slice(&sb);
        let put = |c: &mut Vec<u8>, n: usize, b: &[u8]| {
            c[n * CLUSTER..n * CLUSTER + b.len()].copy_from_slice(b)
        };
        // The FAT is in cluster 9, listed in the indirect cluster 8.
        put(&mut c, 8, &9u32.to_le_bytes());
        let link = |c: &mut Vec<u8>, n: usize, to: u32| {
            c[9 * CLUSTER + n * 4..9 * CLUSTER + n * 4 + 4].copy_from_slice(&to.to_le_bytes())
        };
        let end = 0xFFFF_FFFFu32;
        let next = |n: u32| 0x8000_0000 | n;
        // Root: ".", "..", the save, a name PCSX2 would have to change.
        let root = [
            entry(DIR, 4, 0, "."),
            entry(DIR, 0, 0, ".."),
            entry(DIR, 4, 2, "BASLUS-21008KATAMARI"),
            entry(DIR, 2, 9, "BAD:NAME"),
        ]
        .concat();
        put(&mut c, ALLOC, &root[..CLUSTER]);
        put(&mut c, ALLOC + 1, &root[CLUSTER..]);
        link(&mut c, 0, next(1));
        link(&mut c, 1, end);
        let save = [
            entry(DIR, 0, 0, "."),
            entry(DIR, 0, 0, ".."),
            entry(FILE, 5, 4, "icon.sys"),
            entry(FILE, 1500, 5, "BASLUS-21008KATAMARI"),
        ]
        .concat();
        put(&mut c, ALLOC + 2, &save[..CLUSTER]);
        put(&mut c, ALLOC + 3, &save[CLUSTER..]);
        link(&mut c, 2, next(3));
        link(&mut c, 3, end);
        put(&mut c, ALLOC + 4, b"icon!");
        link(&mut c, 4, end);
        put(&mut c, ALLOC + 5, &[1; CLUSTER]);
        put(&mut c, ALLOC + 7, &[2; CLUSTER]);
        link(&mut c, 5, next(7));
        link(&mut c, 7, end);
        if !ecc {
            return c;
        }
        c.chunks(512)
            .flat_map(|p| p.iter().copied().chain([0xEE; 16]))
            .collect()
    }

    #[test]
    fn reads_a_card_with_and_without_error_correction() {
        for ecc in [true, false] {
            let c = read(&card(ecc)).unwrap();
            let names: Vec<&str> = c.items.iter().map(|i| i.path.as_str()).collect();
            assert_eq!(
                names,
                [
                    "BASLUS-21008KATAMARI",
                    "BASLUS-21008KATAMARI/icon.sys",
                    "BASLUS-21008KATAMARI/BASLUS-21008KATAMARI",
                ]
            );
            assert_eq!(c.items[1].data.as_deref(), Some(&b"icon!"[..]));
            let big = c.items[2].data.as_ref().unwrap();
            assert_eq!(big.len(), 1500);
            assert_eq!((big[1023], big[1024]), (1, 2));
            assert_eq!(
                c.items[1].modified,
                Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_109_894_767))
            );
            assert_eq!(c.skipped, ["BAD:NAME"]);
        }
    }

    #[test]
    fn damaged_and_foreign_cards_are_refused() {
        assert_eq!(read(&vec![0xFF; 1 << 20]).unwrap(), Contents::default());
        assert!(read(b"short").is_err());
        assert!(read(&[7u8; 4096]).is_err());
        let mut c = card(false);
        // The big file's chain points back at itself, past its length: still fine; one
        // that ends too early isn't.
        c[9 * CLUSTER + 5 * 4..9 * CLUSTER + 5 * 4 + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(read(&c).is_err());
        let mut c = card(false);
        c[0x3C..0x40].copy_from_slice(&9_000_000u32.to_le_bytes());
        assert!(read(&c).is_err());
    }

    #[test]
    fn splits_the_card_and_keeps_the_old_one() {
        let d = tempfile::tempdir().unwrap();
        let cards = d.path().join("memcards");
        std::fs::create_dir_all(&cards).unwrap();
        let old = card(true);
        std::fs::write(cards.join("Mcd001.ps2"), &old).unwrap();
        let ini = d.path().join("PCSX2.ini");
        let text = format!(
            "[Other]\r\nSlot1_Filename = leave me\r\n[MemoryCards]\r\nSlot1_Enable = true\r\nSlot1_Filename = Mcd001.ps2\r\nSlot2_Filename = Mcd002.ps2\r\n[Folders]\r\nMemoryCards = {}\r\n",
            cards.display()
        );
        std::fs::write(&ini, &text).unwrap();
        let backup = d.path().join("backup");
        let s = split(&ini, Path::new("/none"), &backup).unwrap();
        assert_eq!(s.saves, 1);
        assert_eq!(s.skipped, ["BAD:NAME"]);
        assert_eq!(
            std::fs::read_to_string(&ini).unwrap(),
            text.replace("= Mcd001.ps2", "= Romulus.ps2")
        );
        // Nothing of the old card is lost.
        assert_eq!(std::fs::read(cards.join("Mcd001.ps2")).unwrap(), old);
        assert_eq!(std::fs::read(backup.join("Mcd001.ps2")).unwrap(), old);
        assert_eq!(
            std::fs::read_to_string(backup.join("PCSX2.ini")).unwrap(),
            text
        );
        let new = cards.join("Romulus.ps2");
        assert!(crate::layout::folder_card_formatted(&new));
        assert_eq!(
            std::fs::read(new.join("BASLUS-21008KATAMARI/icon.sys")).unwrap(),
            b"icon!"
        );
        // Now it is a folder: nothing left to split.
        assert!(split(&ini, Path::new("/none"), &backup).is_err());
    }

    /// `ROMULUS_PS2_CARD=<file> cargo test -p sync reads_a_real_card -- --ignored --nocapture`
    #[test]
    #[ignore = "needs a card file"]
    fn reads_a_real_card() {
        let p = std::env::var("ROMULUS_PS2_CARD").unwrap();
        let c = read(&std::fs::read(p).unwrap()).unwrap();
        for i in &c.items {
            println!("{} {:?}", i.path, i.data.as_ref().map(Vec::len));
        }
        println!("skipped: {:?}", c.skipped);
    }
}
