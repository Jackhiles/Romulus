//! Switch games, run by Eden (see docs/DECK_FINDINGS.md, Switch).
//!
//! RetroDECK no longer ships a Switch emulator. ES-DE still lists Ryubing first and Eden
//! second for `switch`, and RetroDECK runs either from its own components or from
//! `external_components/<name>/component_launcher.sh` in its Flatpak data folder, inside
//! its sandbox. So Eden's folders are RetroDECK's: settings in
//! `<config>/eden/qt-config.ini`, keys in `<data>/eden/keys`, firmware in
//! `<nand>/system/Contents/registered`.
//!
//! RomM's Switch "BIOS" is keys (`prod.keys`, `title.keys`) and firmware (a `.zip` of
//! `.nca` files, or loose `.nca` files). Nothing already there is replaced.

use crate::bios::BiosState;
use crate::retrodeck::FLATPAK_ID;
use crate::{Error, Result};
use md5::{Digest, Md5};
use romm_api::Firmware;
use std::io::Read;
use std::path::{Path, PathBuf};

/// RetroDECK's (ES-DE's) folder and RomM's slug for the Switch.
pub const SYSTEM: &str = "switch";

/// Eden's folders as RetroDECK runs it.
#[derive(Debug, Clone, PartialEq)]
pub struct Eden {
    pub keys: PathBuf,
    /// Installed firmware (`nand/system/Contents/registered`).
    pub firmware: PathBuf,
}

/// `key=value` in `[section]` of a Qt ini file (`Data Storage` is written `Data%20Storage`).
fn qt_value(ini: &str, section: &str, key: &str) -> Option<String> {
    let groups = [
        format!("[{section}]"),
        format!("[{}]", section.replace(' ', "%20")),
    ];
    let mut inside = false;
    for l in ini.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            inside = groups.iter().any(|g| g == l);
        } else if inside
            && let Some((k, v)) = l.split_once('=')
            && k.trim() == key
        {
            let v = v.trim().trim_matches('"');
            return (!v.is_empty()).then(|| v.to_string());
        }
    }
    None
}

impl Eden {
    /// From Eden's settings (may be empty) and its data folder.
    pub fn read(ini: &str, data: &Path) -> Self {
        let nand = qt_value(ini, "Data Storage", "nand_directory")
            .map(PathBuf::from)
            .unwrap_or_else(|| data.join("nand"));
        Self {
            keys: data.join("keys"),
            firmware: nand.join("system/Contents/registered"),
        }
    }

    /// Eden inside RetroDECK's sandbox for the user with home `home`.
    pub fn retrodeck(home: &Path) -> Self {
        let app = home.join(".var/app").join(FLATPAK_ID);
        let ini =
            std::fs::read_to_string(app.join("config/eden/qt-config.ini")).unwrap_or_default();
        Self::read(&ini, &app.join("data/eden"))
    }

    pub fn has_firmware(&self) -> bool {
        std::fs::read_dir(&self.firmware).is_ok_and(|r| {
            r.flatten()
                .any(|e| is_nca(&e.file_name().to_string_lossy()))
        })
    }
}

fn is_nca(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".nca")
}

fn ext(name: &str) -> String {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// What a RomM Switch firmware file is.
enum Kind {
    Keys,
    FirmwareZip,
    Nca,
}

fn kind(name: &str) -> Option<Kind> {
    match ext(name).as_str() {
        "keys" => Some(Kind::Keys),
        "zip" => Some(Kind::FirmwareZip),
        "nca" => Some(Kind::Nca),
        _ => None,
    }
}

fn safe_name(name: &str) -> Result<&str> {
    let backslash = char::from(92);
    if name.is_empty() || name.contains(['/', backslash]) || name.starts_with('.') {
        return Err(Error::BadLayout(format!("unsafe file name {name:?}")));
    }
    Ok(name)
}

/// Is RomM's file one Romulus can place for Eden?
pub fn supported_file(name: &str) -> bool {
    kind(name).is_some()
}

/// Is `fw` in place for Eden? Keys and loose `.nca` files by name (and md5 when RomM
/// has one); a firmware zip counts as present once any firmware is installed.
pub fn check(eden: &Eden, fw: &Firmware) -> BiosState {
    let dir = match kind(&fw.file_name) {
        None => return BiosState::Unsupported,
        Some(Kind::FirmwareZip) => {
            return if eden.has_firmware() {
                BiosState::Present
            } else {
                BiosState::Missing
            };
        }
        Some(Kind::Keys) => &eden.keys,
        Some(Kind::Nca) => &eden.firmware,
    };
    let path = dir.join(&fw.file_name);
    let Ok(bytes) = std::fs::read(&path) else {
        return BiosState::Missing;
    };
    match &fw.md5_hash {
        Some(want) if !hex::encode(Md5::digest(&bytes)).eq_ignore_ascii_case(want) => {
            BiosState::Different
        }
        _ => BiosState::Present,
    }
}

/// Write `bytes` to `dest` unless something is there already.
fn put(dest: &Path, bytes: &[u8]) -> Result<bool> {
    if dest.exists() {
        return Ok(false);
    }
    let dir = dest
        .parent()
        .ok_or_else(|| Error::BadLayout("no folder".into()))?;
    std::fs::create_dir_all(dir)?;
    let mut tmp = dest.as_os_str().to_os_string();
    tmp.push(".romulus-part");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, dest)?;
    Ok(true)
}

/// Place a downloaded file for Eden: keys into its keys folder, firmware into its NAND
/// (a zip is unpacked, only when no firmware is installed yet). Checks RomM's md5 first
/// and never replaces a file. Returns where it went.
pub fn install(eden: &Eden, fw: &Firmware, bytes: &[u8]) -> Result<PathBuf> {
    let name = safe_name(&fw.file_name)?;
    let kind = kind(name)
        .ok_or_else(|| Error::BadLayout(format!("{name} isn't a Switch key or firmware file")))?;
    if let Some(want) = &fw.md5_hash
        && !hex::encode(Md5::digest(bytes)).eq_ignore_ascii_case(want)
    {
        return Err(Error::Corrupt(name.to_string()));
    }
    match kind {
        Kind::Keys | Kind::Nca => {
            let dir = if matches!(kind, Kind::Keys) {
                &eden.keys
            } else {
                &eden.firmware
            };
            let dest = dir.join(name);
            if !put(&dest, bytes)? {
                return Err(Error::BadLayout(format!(
                    "{name} is already there; not replacing it"
                )));
            }
            tracing::info!("installed Switch file {}", dest.display());
            Ok(dest)
        }
        Kind::FirmwareZip => {
            if eden.has_firmware() {
                return Err(Error::BadLayout(
                    "Eden already has firmware; not mixing in another version".into(),
                ));
            }
            let bad = |e: &dyn std::fmt::Display| Error::BadLayout(format!("{name}: {e}"));
            let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| bad(&e))?;
            let mut placed = 0;
            for i in 0..zip.len() {
                let mut entry = zip.by_index(i).map_err(|e| bad(&e))?;
                if entry.is_dir() {
                    continue;
                }
                // Firmware NCAs are named by their hash; keep only the file name.
                let file = entry
                    .enclosed_name()
                    .and_then(|p| p.file_name().map(|f| f.to_string_lossy().into_owned()))
                    .filter(|f| is_nca(f))
                    .ok_or(());
                let Ok(file) = file else { continue };
                let mut data = Vec::with_capacity(entry.size() as usize);
                entry.read_to_end(&mut data)?;
                if put(&eden.firmware.join(safe_name(&file)?), &data)? {
                    placed += 1;
                }
            }
            if placed == 0 {
                return Err(bad(&"no firmware (.nca) files in it"));
            }
            tracing::info!("installed {placed} Switch firmware files from {name}");
            Ok(eden.firmware.clone())
        }
    }
}

/// The game's title ID for a Switch content ID: an update (`...800`) or DLC
/// (`<game + 0x1000> + n`) belongs to the game whose ID ends in `000`.
fn base_title(id: u64) -> u64 {
    match id & 0xFFF {
        0 => id,
        0x800 => id & !0xFFF,
        _ => (id & !0xFFF).wrapping_sub(0x1000),
    }
}

/// A Switch title ID from RomM's `title_id`, else from `[0100ABCD12340000]` in the name
/// of the game's file or of another file of the install (an update or DLC beside it).
/// Updates and DLC give their game's ID.
pub fn title_id(romm: Option<&str>, launch: &Path, files: &[PathBuf]) -> Option<String> {
    let valid = |t: &str| t.len() == 16 && t.bytes().all(|b| b.is_ascii_hexdigit());
    let in_name = |p: &Path| {
        let name = p.file_name()?.to_string_lossy().into_owned();
        name.split(['[', ']', '(', ')', ' ', '_', '.'])
            .find(|p| valid(p) && p.starts_with("01"))
            .map(str::to_string)
    };
    let id = romm
        .map(str::trim)
        .filter(|t| valid(t))
        .map(str::to_string)
        .or_else(|| in_name(launch))
        .or_else(|| files.iter().find_map(|f| in_name(f)))?;
    let id = u64::from_str_radix(&id, 16).ok()?;
    Some(format!("{:016X}", base_title(id)))
}

/// The path, inside RetroDECK's Flatpak, of Eden's start script: bundled with RetroDECK,
/// or added as an external component (by Romulus or the player). None when there is none.
pub fn eden_launcher(home: &Path) -> Option<String> {
    let bundled = "net.retrodeck.retrodeck/current/active/files/retrodeck/components/eden/component_launcher.sh";
    if home
        .join(".local/share/flatpak/app")
        .join(bundled)
        .is_file()
        || Path::new("/var/lib/flatpak/app").join(bundled).is_file()
    {
        return Some("/app/retrodeck/components/eden/component_launcher.sh".into());
    }
    crate::eden::components_dir(home)
        .join("eden/component_launcher.sh")
        .is_file()
        .then(|| "/var/data/retrodeck/external_components/eden/component_launcher.sh".into())
}

/// Why Eden can't run Switch games yet (no `prod.keys`), or None.
pub fn keys_problem(eden: &Eden) -> Option<String> {
    if eden.keys.join("prod.keys").is_file() {
        return None;
    }
    Some(format!(
        "Eden needs your Switch's prod.keys. Get it from RomM in Settings → Saves & BIOS → \
         BIOS files, or copy it to {}, then try again.",
        eden.keys.display()
    ))
}

/// Is RetroDECK able to run emulator component `name` (`eden`, `ryubing`): bundled, or
/// added by the player as an external component?
pub fn component_installed(home: &Path, name: &str) -> bool {
    let bundled = format!(
        "net.retrodeck.retrodeck/current/active/files/retrodeck/components/{name}/component_launcher.sh"
    );
    let external = crate::eden::components_dir(home)
        .join(name)
        .join("component_launcher.sh");
    home.join(".local/share/flatpak/app")
        .join(&bundled)
        .is_file()
        || Path::new("/var/lib/flatpak/app").join(&bundled).is_file()
        || external.is_file()
}

/// Why a Switch game won't start with the emulator RetroDECK picked (its ES-DE label),
/// or None when it can. `installed` says whether a component is available.
pub fn launch_problem(label: &str, installed: impl Fn(&str) -> bool) -> Option<String> {
    let label = label.to_ascii_lowercase();
    let wanted = ["eden", "ryubing"]
        .into_iter()
        .find(|n| label.starts_with(n))?;
    if installed(wanted) {
        return None;
    }
    Some(if wanted == "ryubing" && installed("eden") {
        "RetroDECK starts Switch games with Ryubing, which isn't installed. Choose Eden in \
         Settings → Saves & BIOS → Switch emulator, then try again."
            .to_string()
    } else {
        "RetroDECK no longer includes a Switch emulator. Install Eden in Settings → Saves & \
         BIOS → Switch emulator, then try again."
            .to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fw(name: &str, data: &[u8]) -> Firmware {
        Firmware {
            id: 1,
            platform_id: 1,
            file_name: name.into(),
            file_size_bytes: data.len() as u64,
            is_verified: true,
            md5_hash: Some(hex::encode(Md5::digest(data))),
            sha1_hash: None,
        }
    }

    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (n, b) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn reads_eden_folders() {
        let e = Eden::read(
            "[Data%20Storage]\nnand_directory\\default=false\nnand_directory=/sd/eden nand/\n",
            Path::new("/data/eden"),
        );
        assert_eq!(e.keys, PathBuf::from("/data/eden/keys"));
        assert_eq!(
            e.firmware,
            PathBuf::from("/sd/eden nand/system/Contents/registered")
        );
        let e = Eden::read("", Path::new("/data/eden"));
        assert_eq!(
            e.firmware,
            PathBuf::from("/data/eden/nand/system/Contents/registered")
        );
    }

    #[test]
    fn places_keys_and_firmware_without_replacing() {
        let d = tempfile::tempdir().unwrap();
        let eden = Eden::read("", d.path());
        let keys = fw("prod.keys", b"master_key_00 = 00");
        assert_eq!(check(&eden, &keys), BiosState::Missing);
        assert!(install(&eden, &keys, b"corrupt").is_err());
        install(&eden, &keys, b"master_key_00 = 00").unwrap();
        assert_eq!(check(&eden, &keys), BiosState::Present);
        assert!(install(&eden, &keys, b"master_key_00 = 00").is_err());
        // The player's own keys are left alone and reported as different.
        std::fs::write(eden.keys.join("title.keys"), b"mine").unwrap();
        let title = fw("title.keys", b"theirs");
        assert_eq!(check(&eden, &title), BiosState::Different);
        assert!(install(&eden, &title, b"theirs").is_err());
        assert_eq!(
            std::fs::read(eden.keys.join("title.keys")).unwrap(),
            b"mine"
        );

        // Firmware zip: its NCAs (folders flattened, other files skipped).
        let zip = zip_of(&[
            ("Firmware 19.0.1/0a1b.nca", b"one"),
            ("2c3d.cnmt.nca", b"two"),
            ("readme.txt", b"hi"),
        ]);
        let fwzip = fw("Firmware 19.0.1.zip", &zip);
        assert_eq!(check(&eden, &fwzip), BiosState::Missing);
        install(&eden, &fwzip, &zip).unwrap();
        assert_eq!(check(&eden, &fwzip), BiosState::Present);
        assert_eq!(
            std::fs::read(eden.firmware.join("0a1b.nca")).unwrap(),
            b"one"
        );
        assert!(eden.firmware.join("2c3d.cnmt.nca").is_file());
        assert!(!eden.firmware.join("readme.txt").exists());
        // A second firmware version is never mixed in.
        let other = zip_of(&[("ffff.nca", b"new")]);
        assert!(install(&eden, &fw("Firmware 20.0.0.zip", &other), &other).is_err());
        assert!(!eden.firmware.join("ffff.nca").exists());

        let empty = zip_of(&[("readme.txt", b"hi")]);
        let e2 = Eden::read("", &d.path().join("other"));
        assert!(install(&e2, &fw("x.zip", &empty), &empty).is_err());
        assert_eq!(check(&eden, &fw("BOOT0", b"x")), BiosState::Unsupported);
        assert!(install(&eden, &fw("../prod.keys", b"x"), b"x").is_err());
    }

    #[test]
    fn title_ids_from_romm_or_the_file_name() {
        let game = Path::new("/sd/roms/switch/Celeste [01002B30028F6000][v0].nsp");
        assert_eq!(
            title_id(None, game, &[]).as_deref(),
            Some("01002B30028F6000")
        );
        assert_eq!(
            title_id(Some("0100f2c0115b6000"), game, &[]).as_deref(),
            Some("0100F2C0115B6000")
        );
        // An update's ID gives the game's.
        assert_eq!(
            title_id(Some("01002B30028F6800"), game, &[]).as_deref(),
            Some("01002B30028F6000")
        );
        assert_eq!(
            title_id(Some("SLUS-20152"), Path::new("/x/Game.xci"), &[]),
            None
        );
        assert_eq!(title_id(None, Path::new("/x/Game.xci"), &[]), None);
    }

    #[test]
    fn title_ids_from_updates_and_dlc_beside_the_game() {
        // As RomM sent 13 Sentinels to the Deck: the game has no ID, its update does.
        let dir = PathBuf::from("/sd/roms/switch/13 Sentinels Aegis Rim");
        let game = dir.join("13 Sentinels Aegis Rim.nsp");
        let update =
            dir.join("update/13 Sentinels_ Aegis Rim 1.10 [01003FC01670C800][v65536][UPD].nsp");
        let files = vec![game.clone(), update];
        assert_eq!(
            title_id(None, &game, &files).as_deref(),
            Some("01003FC01670C000")
        );
        let dlc = dir.join("dlc/Extra [01003FC01670D001][DLC].nsp");
        assert_eq!(
            title_id(None, &game, &[game.clone(), dlc]).as_deref(),
            Some("01003FC01670C000")
        );
    }

    #[test]
    fn finds_edens_launcher_and_keys() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(eden_launcher(home.path()), None);
        let ext = crate::eden::components_dir(home.path()).join("eden");
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("component_launcher.sh"), "#!/bin/sh").unwrap();
        assert_eq!(
            eden_launcher(home.path()).as_deref(),
            Some("/var/data/retrodeck/external_components/eden/component_launcher.sh")
        );
        let eden = Eden {
            keys: home.path().join("keys"),
            firmware: home.path().join("fw"),
        };
        assert!(keys_problem(&eden).unwrap().contains("prod.keys"));
        std::fs::create_dir_all(&eden.keys).unwrap();
        std::fs::write(eden.keys.join("prod.keys"), "k").unwrap();
        assert_eq!(keys_problem(&eden), None);
    }

    #[test]
    fn explains_a_missing_switch_emulator() {
        let none = |_: &str| false;
        let eden_only = |n: &str| n == "eden";
        assert_eq!(launch_problem("Eden (Standalone)", eden_only), None);
        assert_eq!(launch_problem("RetroArch", none), None);
        assert!(
            launch_problem("Eden (Standalone)", none)
                .unwrap()
                .contains("Install Eden")
        );
        assert!(
            launch_problem("Ryubing (Standalone)", eden_only)
                .unwrap()
                .contains("Choose Eden")
        );
        assert!(
            launch_problem("Ryubing (Standalone)", none)
                .unwrap()
                .contains("Install Eden")
        );
        let home = tempfile::tempdir().unwrap();
        assert!(!component_installed(home.path(), "eden"));
        let ext = home
            .path()
            .join(".var/app/net.retrodeck.retrodeck/data/retrodeck/external_components/eden");
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("component_launcher.sh"), "#!/bin/sh").unwrap();
        assert!(component_installed(home.path(), "eden"));
    }
}
