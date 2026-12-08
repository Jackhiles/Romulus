//! PS3 games (RetroDECK's `ps3` system, run by RPCS3).
//!
//! RetroDECK's default PS3 command only runs `.desktop` shortcuts, and its launcher
//! refuses folders, so disc dumps (a folder holding `PS3_GAME/USRDIR/EBOOT.BIN`) and
//! `.iso` images are booted by starting RPCS3 directly (`rpcs3 --no-gui <game>`, ES-DE's
//! "RPCS3 Directory" and "RPCS3 ISO" commands). Other PS3 files (`.desktop` shortcuts)
//! still go through RetroDECK. See docs/DECK_FINDINGS.md, PS3.

use std::path::{Path, PathBuf};

/// RetroDECK's (ES-DE's) folder for the PS3.
pub const SYSTEM: &str = "ps3";
/// Where a disc dump's boot file is, relative to the dump's folder.
pub const DISC_EBOOT: [&str; 3] = ["PS3_GAME", "USRDIR", "EBOOT.BIN"];

fn is_ps3(system_dir: &Path) -> bool {
    system_dir.file_name().is_some_and(|n| n == SYSTEM)
}

/// The dump folder of a disc game started from `launch` (its `PS3_GAME/USRDIR/EBOOT.BIN`).
pub fn disc_root(launch: &Path) -> Option<&Path> {
    let mut p = launch;
    for part in DISC_EBOOT.iter().rev() {
        if !p.file_name()?.to_str()?.eq_ignore_ascii_case(part) {
            return None;
        }
        p = p.parent()?;
    }
    Some(p)
}

/// What to hand RPCS3 for a game installed at `launch` in `system_dir`: a disc dump's
/// folder or an `.iso`. None when RetroDECK should start the game instead.
pub fn boot_target(system_dir: &Path, launch: &Path) -> Option<PathBuf> {
    if !is_ps3(system_dir) {
        return None;
    }
    if let Some(root) = disc_root(launch) {
        return Some(root.to_path_buf());
    }
    launch
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("iso"))
        .then(|| launch.to_path_buf())
}

/// A disc game's serial (`BLUS30443`), from `PS3_GAME/PARAM.SFO` in its dump folder.
/// RPCS3 names save folders after it (`BLUS30443-SAVE00`).
pub fn serial(system_dir: &Path, launch: &Path) -> Option<String> {
    if !is_ps3(system_dir) {
        return None;
    }
    let root = disc_root(launch)?;
    let bytes = std::fs::read(root.join("PS3_GAME/PARAM.SFO")).ok()?;
    crate::sfo::string(&bytes, "TITLE_ID").filter(|id| crate::sfo::valid_title_id(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sfo::tests::build as sfo;

    #[test]
    fn boots_disc_folders_and_isos() {
        let sys = Path::new("/sd/roms/ps3");
        let eboot = sys.join("Demon's Souls (USA)/PS3_GAME/USRDIR/EBOOT.BIN");
        assert_eq!(
            boot_target(sys, &eboot),
            Some(sys.join("Demon's Souls (USA)"))
        );
        let iso = sys.join("Demon's Souls (USA).iso");
        assert_eq!(boot_target(sys, &iso), Some(iso.clone()));
        assert_eq!(boot_target(sys, &sys.join("Game.desktop")), None);
        assert_eq!(boot_target(Path::new("/sd/roms/ps2"), &iso), None);
        assert_eq!(disc_root(&sys.join("Game/USRDIR/EBOOT.BIN")), None);
    }

    #[test]
    fn reads_the_serial_from_param_sfo() {
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("ps3");
        let game = sys.join("Demon's Souls (USA)/PS3_GAME");
        std::fs::create_dir_all(game.join("USRDIR")).unwrap();
        let eboot = game.join("USRDIR/EBOOT.BIN");
        std::fs::write(&eboot, b"SCE").unwrap();
        assert_eq!(serial(&sys, &eboot), None);
        std::fs::write(
            game.join("PARAM.SFO"),
            sfo(&[("TITLE", "Demon's Souls"), ("TITLE_ID", "BLUS30443")]),
        )
        .unwrap();
        assert_eq!(serial(&sys, &eboot).as_deref(), Some("BLUS30443"));
        assert_eq!(serial(&dir.path().join("psp"), &eboot), None);
        std::fs::write(game.join("PARAM.SFO"), sfo(&[("TITLE_ID", "../x")])).unwrap();
        assert_eq!(serial(&sys, &eboot), None);
    }
}
