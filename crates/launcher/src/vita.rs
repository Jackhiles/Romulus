//! PS Vita games (RetroDECK's `psvita` system, run by Vita3K).
//!
//! RetroDECK starts a Vita game from `roms/psvita/<name>.psvita`, a text file holding its
//! title ID, as `Vita3K -r <TITLE_ID>`: the game itself has to be installed in Vita3K
//! (`<pref-path>/ux0/app/<TITLE_ID>/`). RomM keeps Vita games as `.vpk` or `.zip`
//! archives of that folder. The first time such a game is played Romulus hands the
//! archive to Vita3K, which installs it (decrypting NoNpDrm dumps with their licence) and
//! runs it; Romulus then writes the `.psvita` file next to the archive, so later plays go
//! through RetroDECK like every other game. See docs/DECK_FINDINGS.md, PS Vita.

use crate::{Error, Result};
use std::io::Read;
use std::path::{Path, PathBuf};

/// RetroDECK's (ES-DE's) folder for the Vita.
pub const SYSTEM: &str = "psvita";
/// The file RetroDECK starts a Vita game from.
pub const TICKET_EXT: &str = "psvita";
/// Archives of an app folder, which Vita3K installs itself.
const ARCHIVES: &[&str] = &["vpk", "zip"];
/// Where a Vita app's metadata is, relative to the app folder.
const PARAM_SFO: &str = "sce_sys/param.sfo";

fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Is `launch`, installed into `system_dir`, a Vita app archive Vita3K has to install?
pub fn is_archive(system_dir: &Path, launch: &Path) -> bool {
    system_dir.file_name().is_some_and(|n| n == SYSTEM) && ARCHIVES.contains(&ext(launch).as_str())
}

/// The `.psvita` file for an archive: same folder and name (RetroDECK looks for
/// `%BASENAME%.psvita` next to the file it is given).
pub fn ticket_path(archive: &Path) -> PathBuf {
    archive.with_extension(TICKET_EXT)
}

/// Write the `.psvita` file RetroDECK starts `title_id` from (only when it differs, so
/// a file the player wrote with the same ID is left as it is).
pub fn write_ticket(archive: &Path, title_id: &str) -> Result<PathBuf> {
    let ticket = ticket_path(archive);
    let same = std::fs::read_to_string(&ticket).is_ok_and(|t| t.trim() == title_id);
    if !same {
        std::fs::write(&ticket, title_id)?;
    }
    Ok(ticket)
}

/// Remove the `.psvita` file Romulus wrote for an archive, if it names the archive's game.
/// The game stays installed in Vita3K, and its saves are never touched.
pub fn remove_ticket(archive: &Path) -> Result<()> {
    let ticket = ticket_path(archive);
    if ticket == archive {
        return Ok(());
    }
    match std::fs::remove_file(&ticket) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// The title ID of a Vita game installed at `launch` in `system_dir`: from its `.psvita`
/// file (the game itself, or the one Romulus wrote next to an archive), else from the
/// archive. None for other systems or when it can't be read.
pub fn game_title_id(system_dir: &Path, launch: &Path) -> Option<String> {
    if system_dir.file_name().is_none_or(|n| n != SYSTEM) {
        return None;
    }
    let ticket = if ext(launch) == TICKET_EXT {
        launch.to_path_buf()
    } else if is_archive(system_dir, launch) {
        ticket_path(launch)
    } else {
        return None;
    };
    let from_ticket = std::fs::read_to_string(&ticket)
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| valid_title_id(t));
    from_ticket.or_else(|| {
        is_archive(system_dir, launch)
            .then(|| archive_title_id(launch).ok())
            .flatten()
    })
}

/// Vita3K's `ux0` folder in RetroDECK: `pref-path` in Vita3K's `config.yml` (RetroDECK
/// sets it to `<storage>/psvita/Vita3K/`), else Vita3K's default next to the config.
pub fn ux0(home: &Path) -> Option<PathBuf> {
    let config = home
        .join(".var/app")
        .join(crate::retrodeck::FLATPAK_ID)
        .join("config/Vita3K");
    let pref = std::fs::read_to_string(config.join("config.yml"))
        .ok()
        .and_then(|t| pref_path(&t))
        .unwrap_or_else(|| config.clone());
    Some(pref.join("ux0")).filter(|p| p.is_dir())
}

/// `pref-path` from Vita3K's `config.yml` (a flat YAML file of `key: value` lines).
fn pref_path(config: &str) -> Option<PathBuf> {
    config.lines().find_map(|l| {
        let v = l.strip_prefix("pref-path:")?.trim();
        let v = v
            .strip_prefix(['"', '\''])
            .and_then(|s| s.strip_suffix(['"', '\'']))
            .unwrap_or(v);
        (!v.is_empty()).then(|| PathBuf::from(v))
    })
}

/// Is `title_id` installed in Vita3K?
pub fn is_installed(ux0: &Path, title_id: &str) -> bool {
    ux0.join("app").join(title_id).join("eboot.bin").is_file()
}

/// A Vita title ID: four capital letters and five digits (`PCSE00082`).
fn valid_title_id(id: &str) -> bool {
    id.len() == 9
        && id[..4].bytes().all(|b| b.is_ascii_uppercase())
        && id[4..].bytes().all(|b| b.is_ascii_digit())
}

/// The title ID of the app in a `.vpk`/`.zip` archive, from its `sce_sys/param.sfo` (the
/// app may sit in a folder inside the archive; the shallowest one counts).
pub fn archive_title_id(archive: &Path) -> Result<String> {
    let bad = |why: &str| Error::BadLayout(format!("{}: {why}", archive.display()));
    let file = std::fs::File::open(archive)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| bad(&e.to_string()))?;
    let sfo = zip
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .filter(|n| {
            let n = n.to_ascii_lowercase();
            n == PARAM_SFO || n.ends_with(&format!("/{PARAM_SFO}"))
        })
        .min_by_key(|n| n.len())
        .ok_or_else(|| bad("not a PS Vita app (no sce_sys/param.sfo)"))?;
    let mut bytes = Vec::new();
    zip.by_name(&sfo)
        .map_err(|e| bad(&e.to_string()))?
        .take(1 << 20)
        .read_to_end(&mut bytes)?;
    let id = sfo_string(&bytes, "TITLE_ID").ok_or_else(|| bad("param.sfo has no TITLE_ID"))?;
    if !valid_title_id(&id) {
        return Err(bad(&format!("unexpected title ID {id:?}")));
    }
    Ok(id)
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// A text value from a PSF (`param.sfo`) file: header `\0PSF`, version, key table
/// offset, data table offset, entry count; then 16-byte entries (key offset u16, format
/// u16, length u32, max length u32, data offset u32).
pub fn sfo_string(b: &[u8], key: &str) -> Option<String> {
    if b.get(..4)? != b"\0PSF" {
        return None;
    }
    let keys = u32_at(b, 8)?;
    let data = u32_at(b, 12)?;
    let count = u32_at(b, 16)?;
    (0..count.min(1024)).find_map(|i| {
        let e = 20 + i * 16;
        let k = keys.checked_add(u16_at(b, e)?)?;
        let name = b.get(k..)?.split(|&c| c == 0).next()?;
        if name != key.as_bytes() {
            return None;
        }
        // UTF-8 text (0x0204) or UTF-8 without terminator (0x0004); not integers.
        if !matches!(u16_at(b, e + 2)?, 0x0204 | 0x0004) {
            return None;
        }
        let len = u32_at(b, e + 4)?;
        let at = data.checked_add(u32_at(b, e + 12)?)?;
        let v = b.get(at..at.checked_add(len)?)?;
        let v = v.split(|&c| c == 0).next()?;
        Some(String::from_utf8_lossy(v).trim().to_string())
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// A param.sfo with the given text entries.
    pub fn sfo(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut keys = Vec::new();
        let mut data = Vec::new();
        let mut table = Vec::new();
        for (k, v) in entries {
            let len = v.len() as u32 + 1;
            table.extend((keys.len() as u16).to_le_bytes());
            table.extend(0x0204u16.to_le_bytes());
            table.extend(len.to_le_bytes());
            table.extend(len.to_le_bytes());
            table.extend((data.len() as u32).to_le_bytes());
            keys.extend(k.as_bytes());
            keys.push(0);
            data.extend(v.as_bytes());
            data.push(0);
        }
        while keys.len() % 4 != 0 {
            keys.push(0);
        }
        let key_start = 20 + table.len() as u32;
        let data_start = key_start + keys.len() as u32;
        let mut out = b"\0PSF".to_vec();
        out.extend(0x0101u32.to_le_bytes());
        out.extend(key_start.to_le_bytes());
        out.extend(data_start.to_le_bytes());
        out.extend((entries.len() as u32).to_le_bytes());
        out.extend(table);
        out.extend(keys);
        out.extend(data);
        out
    }

    /// A zip with the given files.
    pub fn archive(path: &Path, files: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, bytes) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(bytes).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn reads_text_from_param_sfo() {
        let b = sfo(&[
            ("CATEGORY", "gd"),
            ("CONTENT_ID", "UP9000-PCSE00082_00-0000000000000000"),
            ("TITLE", "Example"),
            ("TITLE_ID", "PCSE00082"),
        ]);
        assert_eq!(sfo_string(&b, "TITLE_ID").as_deref(), Some("PCSE00082"));
        assert_eq!(sfo_string(&b, "TITLE").as_deref(), Some("Example"));
        assert_eq!(sfo_string(&b, "VERSION"), None);
        assert_eq!(sfo_string(b"junk", "TITLE_ID"), None);
        // Truncated files never panic.
        for n in 0..b.len() {
            let _ = sfo_string(&b[..n], "TITLE_ID");
        }
    }

    #[test]
    fn finds_the_title_id_in_an_archive() {
        let dir = tempfile::tempdir().unwrap();
        let sfo_bytes = sfo(&[("TITLE_ID", "PCSB00245")]);
        // At the top (VPK) or in the app's folder (NoNpDrm zip).
        for prefix in ["", "PCSB00245/"] {
            let p = dir.path().join("game.vpk");
            let name = format!("{prefix}sce_sys/param.sfo");
            let eboot = format!("{prefix}eboot.bin");
            archive(&p, &[(&eboot, b"SCE"), (&name, &sfo_bytes)]);
            assert_eq!(archive_title_id(&p).unwrap(), "PCSB00245");
        }
        let p = dir.path().join("other.zip");
        archive(&p, &[("readme.txt", b"hi")]);
        assert!(matches!(archive_title_id(&p), Err(Error::BadLayout(_))));
        let p = dir.path().join("evil.vpk");
        archive(
            &p,
            &[("sce_sys/param.sfo", &sfo(&[("TITLE_ID", "../../x")]))],
        );
        assert!(archive_title_id(&p).is_err());
    }

    #[test]
    fn reads_vita3k_pref_path() {
        let cfg =
            "log-level: 2\npref-path: /run/media/deck/1TB SD/retrodeck/storage/psvita/Vita3K/\n";
        assert_eq!(
            pref_path(cfg),
            Some(PathBuf::from(
                "/run/media/deck/1TB SD/retrodeck/storage/psvita/Vita3K/"
            ))
        );
        assert_eq!(
            pref_path("pref-path: '/a b/'"),
            Some(PathBuf::from("/a b/"))
        );
        assert_eq!(pref_path("pref-path: \"\"\n"), None);
        assert_eq!(pref_path("log-level: 2"), None);
    }

    #[test]
    fn finds_ux0_and_installed_games() {
        let home = tempfile::tempdir().unwrap();
        let config = home
            .path()
            .join(".var/app/net.retrodeck.retrodeck/config/Vita3K");
        std::fs::create_dir_all(&config).unwrap();
        assert_eq!(ux0(home.path()), None);
        let storage = home.path().join("retrodeck/storage/psvita/Vita3K");
        std::fs::create_dir_all(storage.join("ux0/app/PCSE00082")).unwrap();
        std::fs::write(
            config.join("config.yml"),
            format!("pref-path: {}/\n", storage.display()),
        )
        .unwrap();
        let u = ux0(home.path()).unwrap();
        assert_eq!(u, storage.join("ux0"));
        assert!(!is_installed(&u, "PCSE00082"));
        std::fs::write(u.join("app/PCSE00082/eboot.bin"), b"SCE").unwrap();
        assert!(is_installed(&u, "PCSE00082"));
    }

    #[test]
    fn title_id_comes_from_the_ticket_else_the_archive() {
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("psvita");
        std::fs::create_dir(&sys).unwrap();
        let game = sys.join("Persona 4 Golden (USA).vpk");
        archive(
            &game,
            &[("sce_sys/param.sfo", &sfo(&[("TITLE_ID", "PCSE00120")]))],
        );
        assert_eq!(game_title_id(&sys, &game).as_deref(), Some("PCSE00120"));
        write_ticket(&game, "PCSE00121").unwrap();
        assert_eq!(game_title_id(&sys, &game).as_deref(), Some("PCSE00121"));
        // A .psvita file from RomM is the game.
        let own = sys.join("Own.psvita");
        std::fs::write(&own, "PCSB00001\n").unwrap();
        assert_eq!(game_title_id(&sys, &own).as_deref(), Some("PCSB00001"));
        std::fs::write(&own, "not an id").unwrap();
        assert_eq!(game_title_id(&sys, &own), None);
        assert_eq!(game_title_id(&dir.path().join("psx"), &game), None);
    }

    #[test]
    fn tickets_sit_next_to_the_archive() {
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("psvita");
        std::fs::create_dir(&sys).unwrap();
        let game = sys.join("Gravity Rush (USA).vpk");
        assert!(is_archive(&sys, &game));
        assert!(!is_archive(&sys, &sys.join("Gravity Rush (USA).psvita")));
        assert!(!is_archive(&dir.path().join("psx"), &game));
        let t = write_ticket(&game, "PCSA00011").unwrap();
        assert_eq!(t, sys.join("Gravity Rush (USA).psvita"));
        assert_eq!(std::fs::read_to_string(&t).unwrap(), "PCSA00011");
        remove_ticket(&game).unwrap();
        assert!(!t.exists());
        remove_ticket(&game).unwrap();
    }
}
