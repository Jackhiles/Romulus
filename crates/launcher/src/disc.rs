//! Reading CD/DVD images of Windows installer discs, to unpack them for Proton.
//!
//! An ISO 9660 file system, with Joliet's long names when the disc has them, read from:
//! - `.iso`: 2048-byte sectors (a "cooked" image);
//! - `.bin` (usually with a `.cue`): raw 2352-byte sectors, Mode 1 or Mode 2 (XA, form 1),
//!   recognized by the sync pattern every raw sector starts with. Only the first (data)
//!   track is read; CD audio tracks are not.
//!
//! Names are checked before anything is written: nothing goes outside the destination.

use crate::{Error, Result};
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const SECTOR: usize = 2048;
const RAW: u64 = 2352;
const SYNC: [u8; 12] = [0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0];
/// Nested folders deeper than this are a broken image, not a disc.
const MAX_DEPTH: usize = 32;

/// Extensions of disc images Romulus can unpack.
pub fn is_image(p: &Path) -> bool {
    let e = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(e.as_str(), "iso" | "cue" | "bin")
}

fn bad(msg: impl std::fmt::Display) -> Error {
    Error::BadLayout(format!("disc image: {msg}"))
}

/// The data file a `.cue` sheet points at (its first `FILE`), next to the sheet.
pub fn cue_data_file(cue: &Path) -> Result<PathBuf> {
    let text = std::fs::read_to_string(cue)?;
    let name = text
        .lines()
        .map(str::trim)
        .find(|l| l.len() > 5 && l[..5].eq_ignore_ascii_case("FILE "))
        .and_then(|l| {
            let rest = l[5..].trim();
            if let Some(q) = rest.strip_prefix('"') {
                q.split('"').next()
            } else {
                rest.split_whitespace().next()
            }
        })
        .ok_or_else(|| bad(format!("{} names no data file", cue.display())))?;
    let dir = cue.parent().unwrap_or(Path::new("."));
    // Only a plain name in the same folder; else the one named like the sheet.
    let plain = Path::new(name)
        .file_name()
        .filter(|n| Path::new(n) == Path::new(name));
    let found = plain
        .map(|n| dir.join(n))
        .filter(|p| p.is_file())
        .or_else(|| {
            // Names in cue sheets often differ in case from the file on disk.
            let want = name.to_ascii_lowercase();
            std::fs::read_dir(dir)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .find(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().to_ascii_lowercase() == want)
                })
        });
    found.ok_or_else(|| bad(format!("{} is missing", name)))
}

/// A disc image open for reading 2048-byte data sectors.
pub struct Image {
    file: File,
    /// Bytes per sector in the file, and where the 2048 data bytes start in each.
    stride: u64,
    skip: u64,
}

impl Image {
    pub fn open(path: &Path) -> Result<Image> {
        let path = if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("cue"))
        {
            cue_data_file(path)?
        } else {
            path.to_path_buf()
        };
        let mut file = File::open(&path)?;
        let mut head = [0u8; 16];
        let raw = file.read_exact(&mut head).is_ok() && head[..12] == SYNC;
        let (stride, skip) = if raw {
            // Mode 2 sectors carry an 8-byte subheader after the 16-byte header.
            (RAW, if head[15] == 2 { 24 } else { 16 })
        } else {
            (SECTOR as u64, 0)
        };
        Ok(Image { file, stride, skip })
    }

    fn sector(&mut self, lba: u64, buf: &mut [u8; SECTOR]) -> Result<()> {
        self.file
            .seek(SeekFrom::Start(lba * self.stride + self.skip))?;
        self.file
            .read_exact(buf)
            .map_err(|_| bad(format!("sector {lba} is past the end")))
    }

    /// The root folder and volume name, from the Joliet descriptor when there is one,
    /// else the primary one.
    fn root(&mut self) -> Result<(Entry, bool, String)> {
        let mut buf = [0u8; SECTOR];
        let mut primary = None;
        let mut label = String::new();
        for lba in 16..64 {
            self.sector(lba, &mut buf)?;
            if &buf[1..6] != b"CD001" {
                return Err(bad(
                    "not an ISO 9660 disc (UDF-only discs aren't supported)",
                ));
            }
            match buf[0] {
                1 if primary.is_none() => {
                    label = String::from_utf8_lossy(&buf[40..72]).trim().to_string();
                    primary = Entry::parse(&buf[156..190], false);
                }
                // Joliet: a supplementary descriptor with a UCS-2 escape sequence.
                2 if buf[88] == b'%'
                    && buf[89] == b'/'
                    && matches!(buf[90], b'@' | b'C' | b'E') =>
                {
                    if let Some(root) = Entry::parse(&buf[156..190], true) {
                        return Ok((root, true, label));
                    }
                }
                255 => break,
                _ => {}
            }
        }
        let root = primary.ok_or_else(|| bad("no volume descriptor"))?;
        Ok((root, false, label))
    }

    /// The entries of a folder.
    fn list(&mut self, dir: &Entry, joliet: bool) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        let mut buf = [0u8; SECTOR];
        let sectors = (dir.size as usize).div_ceil(SECTOR);
        for i in 0..sectors as u64 {
            self.sector(dir.lba + i, &mut buf)?;
            let mut pos = 0;
            // Records never cross a sector; a zero length ends the sector.
            while pos < SECTOR && buf[pos] != 0 {
                let len = buf[pos] as usize;
                if len < 34 || pos + len > SECTOR {
                    break;
                }
                if let Some(e) =
                    Entry::parse(&buf[pos..pos + len], joliet).filter(|e| !e.name.is_empty())
                {
                    out.push(e);
                }
                pos += len;
            }
        }
        Ok(out)
    }

    fn copy(&mut self, e: &Entry, out: &mut File) -> Result<()> {
        let mut buf = [0u8; SECTOR];
        let mut left = e.size;
        let mut lba = e.lba;
        while left > 0 {
            self.sector(lba, &mut buf)?;
            let n = left.min(SECTOR as u64) as usize;
            out.write_all(&buf[..n])?;
            left -= n as u64;
            lba += 1;
        }
        Ok(())
    }
}

/// A directory record.
#[derive(Debug, Clone)]
struct Entry {
    name: String,
    lba: u64,
    size: u64,
    dir: bool,
    /// More extents of the same file follow (files over 4 GB).
    more: bool,
}

impl Entry {
    /// `.` and `..` come back with an empty name.
    fn parse(r: &[u8], joliet: bool) -> Option<Entry> {
        if r.len() < 34 {
            return None;
        }
        let lba = u32::from_le_bytes(r[2..6].try_into().ok()?) as u64;
        let size = u32::from_le_bytes(r[10..14].try_into().ok()?) as u64;
        let flags = r[25];
        let n = r[32] as usize;
        let raw = r.get(33..33 + n)?;
        // `.` and `..` (and the root record of a volume descriptor).
        if raw == [0] || raw == [1] {
            return Some(Entry {
                name: String::new(),
                lba,
                size,
                dir: true,
                more: false,
            });
        }
        let mut name = if joliet {
            let units: Vec<u16> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_be_bytes(*c))
                .collect();
            String::from_utf16_lossy(&units)
        } else {
            String::from_utf8_lossy(raw).into_owned()
        };
        if let Some(i) = name.rfind(';') {
            name.truncate(i);
        }
        if flags & 2 == 0 && name.ends_with('.') {
            name.pop();
        }
        Some(Entry {
            name,
            lba,
            size,
            dir: flags & 2 != 0,
            more: flags & 0x80 != 0,
        })
    }
}

/// A name from the disc that is safe as one path component.
fn safe(name: &str) -> Option<&str> {
    (!name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && !name.contains(':'))
    .then_some(name)
}

/// What [`unpack`] wrote.
#[derive(Debug)]
pub struct Unpacked {
    /// Files written, with their sizes.
    pub files: Vec<(PathBuf, u64)>,
    /// The disc's volume name (installers check it to find the disc).
    pub label: String,
}

/// Total bytes of the files on the disc in `path`.
pub fn data_size(path: &Path) -> Result<u64> {
    let mut img = Image::open(path)?;
    let (root, joliet, _) = img.root()?;
    let mut total = 0;
    let mut stack = vec![(root, 0)];
    let mut seen = HashSet::new();
    while let Some((dir, depth)) = stack.pop() {
        if depth > MAX_DEPTH || !seen.insert(dir.lba) {
            continue;
        }
        for e in img.list(&dir, joliet)? {
            if e.dir {
                stack.push((e, depth + 1));
            } else {
                total += e.size;
            }
        }
    }
    Ok(total)
}

/// Unpack the disc in `path` (`.iso`, `.bin` or `.cue`) into `dest`. Wine shows the
/// volume name of a folder used as a drive from its `.windows-label` file, so one is
/// written with the disc's name.
pub fn unpack(path: &Path, dest: &Path) -> Result<Unpacked> {
    let mut img = Image::open(path)?;
    let (root, joliet, label) = img.root()?;
    std::fs::create_dir_all(dest)?;
    let mut files = Vec::new();
    let mut stack = vec![(root, dest.to_path_buf(), 0)];
    let mut seen = HashSet::new();
    while let Some((dir, at, depth)) = stack.pop() {
        if depth > MAX_DEPTH || !seen.insert(dir.lba) {
            continue;
        }
        let entries = img.list(&dir, joliet)?;
        let mut prev: Option<String> = None;
        for e in entries {
            let Some(name) = safe(&e.name) else {
                continue;
            };
            let p = at.join(name);
            if e.dir {
                std::fs::create_dir_all(&p)?;
                stack.push((e.clone(), p, depth + 1));
                continue;
            }
            // Later extents of a big file continue it.
            let cont = prev.as_deref() == Some(name);
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(cont)
                .truncate(!cont)
                .open(&p)?;
            img.copy(&e, &mut f)?;
            prev = e.more.then(|| name.to_string());
            match files
                .iter_mut()
                .find(|(q, _): &&mut (PathBuf, u64)| *q == p)
            {
                Some((_, size)) => *size += e.size,
                None => files.push((p, e.size)),
            }
        }
    }
    if !label.is_empty() {
        std::fs::write(dest.join(".windows-label"), &label)?;
    }
    Ok(Unpacked { files, label })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `tests/data/disc.iso`: made with pycdlib, Joliet, volume "HOLLOW_QUEST":
    /// SETUP.EXE, AUTORUN.INF, "Long File Name.txt", DATA/LEVEL1.PAK (3000 bytes).
    fn fixture() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/disc.iso")
    }

    fn check(dest: &Path, u: &Unpacked) {
        assert_eq!(u.label, "HOLLOW_QUEST");
        let mut names: Vec<String> = u
            .files
            .iter()
            .map(|(p, _)| {
                p.strip_prefix(dest)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "AUTORUN.INF",
                "DATA/LEVEL1.PAK",
                "Long File Name.txt",
                "SETUP.EXE"
            ]
        );
        let pak = std::fs::read(dest.join("DATA/LEVEL1.PAK")).unwrap();
        assert_eq!(pak.len(), 3000);
        assert!(pak.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8));
        assert_eq!(
            std::fs::read_to_string(dest.join(".windows-label")).unwrap(),
            "HOLLOW_QUEST"
        );
    }

    #[test]
    fn unpacks_an_iso_with_joliet_names() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("disc");
        let u = unpack(&fixture(), &dest).unwrap();
        check(&dest, &u);
        assert_eq!(
            data_size(&fixture()).unwrap(),
            u.files.iter().map(|f| f.1).sum::<u64>()
        );
    }

    /// The same disc as a raw image: each 2048-byte sector inside a 2352-byte one.
    fn raw(mode: u8) -> Vec<u8> {
        let iso = std::fs::read(fixture()).unwrap();
        let mut out = Vec::new();
        for s in iso.chunks(SECTOR) {
            out.extend_from_slice(&SYNC);
            out.extend_from_slice(&[0, 2, 0, mode]);
            if mode == 2 {
                out.extend_from_slice(&[0; 8]);
            }
            out.extend_from_slice(s);
            out.resize(
                out.len() + (RAW as usize - 16 - if mode == 2 { 8 } else { 0 } - s.len()),
                0,
            );
        }
        out
    }

    #[test]
    fn unpacks_raw_bin_cue_images() {
        for mode in [1, 2] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("Game (Disc 1).bin"), raw(mode)).unwrap();
            let cue = dir.path().join("Game (Disc 1).cue");
            std::fs::write(
                &cue,
                format!(
                    "FILE \"game (disc 1).BIN\" BINARY\n  TRACK 01 MODE{mode}/2352\n    INDEX 01 00:00:00\n"
                ),
            )
            .unwrap();
            let dest = dir.path().join("out");
            let u = unpack(&cue, &dest).unwrap();
            check(&dest, &u);
        }
    }

    #[test]
    fn refuses_what_is_not_a_disc() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.iso");
        std::fs::write(&p, vec![0u8; 40 * 2048]).unwrap();
        assert!(unpack(&p, &dir.path().join("o")).is_err());
        std::fs::write(&p, b"tiny").unwrap();
        assert!(unpack(&p, &dir.path().join("o")).is_err());
    }
}
