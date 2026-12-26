//! Where Android's emulators keep a game's save.
//!
//! Android lets no app read another app's own folder (`Android/data/...`), not even with
//! "All files access", so only emulators that save in shared storage can sync: RetroArch
//! (`RetroArch/saves`) and PPSSPP (its memory stick folder, when it is a `PSP` folder at the
//! top of the storage).
//!
//! RetroArch's settings are out of reach too, so where it saves is read off its saves
//! folder: it makes a subfolder per core by default (`saves/mGBA`), else one per ROM folder,
//! or none. A save is never written where no save has been made before: with the wrong
//! core's folder the emulator would not find it.

use crate::emulator::Emulator;
use crate::layout::{Located, retroarch_save};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// RetroArch's save folder per core (the core's own name), and the core's ID.
const CORES: &[(&str, &str)] = &[
    ("mGBA", "mgba"),
    ("gpSP", "gpsp"),
    ("VBA-M", "vbam"),
    ("VBA Next", "vba_next"),
    ("Gambatte", "gambatte"),
    ("SameBoy", "sameboy"),
    ("Gearboy", "gearboy"),
    ("TGB Dual", "tgbdual"),
    ("Nestopia", "nestopia"),
    ("FCEUmm", "fceumm"),
    ("Mesen", "mesen"),
    ("QuickNES", "quicknes"),
    ("Snes9x", "snes9x"),
    ("Snes9x 2010", "snes9x2010"),
    ("bsnes", "bsnes"),
    ("bsnes-hd beta", "bsnes_hd_beta"),
    ("Mesen-S", "mesen-s"),
    ("Genesis Plus GX", "genesis_plus_gx"),
    ("PicoDrive", "picodrive"),
    ("SMS Plus GX", "smsplus"),
    ("Gearsystem", "gearsystem"),
    ("Mupen64Plus-Next", "mupen64plus_next"),
    ("ParaLLEl N64", "parallel_n64"),
    ("SwanStation", "swanstation"),
    ("PCSX-ReARMed", "pcsx_rearmed"),
    ("Beetle PSX", "mednafen_psx"),
    ("Beetle PSX HW", "mednafen_psx_hw"),
    ("Beetle PCE", "mednafen_pce"),
    ("Beetle PCE Fast", "mednafen_pce_fast"),
    ("Beetle NeoPop", "mednafen_ngp"),
    ("Beetle WonderSwan", "mednafen_wswan"),
    ("Beetle VB", "mednafen_vb"),
];

/// Core IDs that run a system (ES-DE's folder name) and save to `<game>.srm`.
fn cores_for(system: &str) -> &'static [&'static str] {
    match system {
        "gba" => &["mgba", "gpsp", "vbam", "vba_next"],
        "gb" | "gbc" => &["gambatte", "mgba", "sameboy", "gearboy", "tgbdual", "vbam"],
        "nes" | "famicom" => &["nestopia", "fceumm", "mesen", "quicknes"],
        "snes" | "sfc" | "snesna" => &["snes9x", "snes9x2010", "bsnes", "bsnes_hd_beta", "mesen-s"],
        "genesis" | "megadrive" | "megadrivejp" | "mastersystem" | "gamegear" | "sg-1000" => {
            &["genesis_plus_gx", "picodrive", "smsplus", "gearsystem"]
        }
        "sega32x" | "sega32xjp" | "sega32xna" => &["picodrive"],
        "n64" => &["mupen64plus_next", "parallel_n64"],
        "psx" => &[
            "swanstation",
            "pcsx_rearmed",
            "mednafen_psx",
            "mednafen_psx_hw",
        ],
        "pcengine" | "tg16" => &["mednafen_pce", "mednafen_pce_fast"],
        "ngp" | "ngpc" => &["mednafen_ngp"],
        "wonderswan" | "wonderswancolor" => &["mednafen_wswan"],
        "virtualboy" => &["mednafen_vb"],
        _ => &[],
    }
}

/// Systems whose usual Android emulator is not RetroArch.
const OWN_EMULATOR: &[&str] = &[
    "ps2",
    "ps3",
    "gc",
    "wii",
    "wiiu",
    "switch",
    "switch-2",
    "psvita",
    "n3ds",
    "3ds",
    "dreamcast",
    "windows",
];

fn core_of(folder: &str) -> Option<&'static str> {
    CORES
        .iter()
        .find(|(name, _)| *name == folder)
        // "Mupen64Plus-Next GLES3" on some devices.
        .or_else(|| {
            CORES
                .iter()
                .find(|(n, id)| *id == "mupen64plus_next" && folder.starts_with(n))
        })
        .map(|(_, id)| *id)
}

fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// The save of the game started from `launch`, in ES-DE's `system` folder. `roots` are the
/// shared storages (internal, then cards); `save_target` and `layout` are RomM's. Err says
/// why it doesn't sync.
pub fn locate(
    roots: &[PathBuf],
    system: &str,
    launch: &Path,
    save_target: Option<&str>,
    layout: Option<&str>,
) -> Result<Located, String> {
    if system == "psp" {
        let dir = roots
            .iter()
            .flat_map(|r| ["PSP/SAVEDATA", "PSP/PSP/SAVEDATA"].map(|d| r.join(d)))
            .filter(|d| d.is_dir())
            .max_by_key(|d| modified(d))
            .ok_or(
                "Saves sync when PPSSPP keeps them in a folder named PSP at the top of the storage",
            )?;
        return crate::layout::ppsspp_save(dir, save_target, layout);
    }
    if OWN_EMULATOR.contains(&system) {
        return Err("On Android, saves sync for RetroArch and PPSSPP only".into());
    }
    let stem = launch
        .file_stem()
        .ok_or("game has no file name")?
        .to_string_lossy()
        .into_owned();
    let mut folders = Vec::new();
    for r in roots {
        let saves = r.join("RetroArch/saves");
        for e in std::fs::read_dir(&saves).into_iter().flatten().flatten() {
            if e.path().is_dir() {
                folders.push(e.path());
            }
        }
        if saves.is_dir() {
            folders.push(saves);
        }
    }
    // Where this game has a save already (the newest, if several cores have one).
    let has_save = |d: &PathBuf| modified(&d.join(format!("{stem}.srm")));
    let used = folders
        .iter()
        .filter(|d| has_save(d).is_some())
        .max_by_key(|d| has_save(d));
    // Else where RetroArch has saved this system's games: the core last used for it, the
    // ROM folder's own, or the saves folder itself when it isn't sorted.
    let by_core = || {
        folders
            .iter()
            .filter(|d| core_of(&name(d)).is_some_and(|c| cores_for(system).contains(&c)))
            .max_by_key(|d| modified(d))
    };
    let parent = launch.parent().map(name).unwrap_or_default();
    let by_content = || {
        folders
            .iter()
            .find(|d| !parent.is_empty() && name(d) == parent)
    };
    let unsorted = || {
        folders.iter().find(|d| {
            d.ends_with("RetroArch/saves")
                && std::fs::read_dir(d).is_ok_and(|mut rd| {
                    rd.any(|e| e.is_ok_and(|e| e.path().extension().is_some_and(|x| x == "srm")))
                })
        })
    };
    let dir = used
        .or_else(by_core)
        .or_else(by_content)
        .or_else(unsorted)
        .ok_or("Saves sync once RetroArch has saved a game of this system on this device")?;
    let core = core_of(&name(dir));
    let emulator = core.map_or("retroarch".into(), |c| {
        Emulator::RetroArch { core: c.into() }.romm_name()
    });
    // PS1 cores share the memory card format, whichever made the save.
    let format = if system == "psx" {
        "swanstation"
    } else {
        core.unwrap_or_default()
    };
    Ok(retroarch_save(dir, &stem, format, emulator))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::SaveSpec;

    fn put(p: PathBuf, secs_ago: u64) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"s").unwrap();
        let t = SystemTime::now() - std::time::Duration::from_secs(secs_ago);
        let f = std::fs::File::options().write(true).open(&p).unwrap();
        f.set_modified(t).unwrap();
    }
    fn path(l: &Located) -> PathBuf {
        match &l.spec {
            SaveSpec::File { path } => path.clone(),
            s => panic!("{s:?}"),
        }
    }
    fn at(root: &Path, system: &str, game: &str) -> Result<Located, String> {
        let rom = root.join("ROMs").join(system).join(game);
        locate(&[root.to_path_buf()], system, &rom, None, None)
    }

    #[test]
    fn finds_the_games_save_whatever_the_core() {
        let d = tempfile::tempdir().unwrap();
        let saves = d.path().join("RetroArch/saves");
        put(saves.join("gpSP/Zelda.srm"), 500);
        put(saves.join("mGBA/Zelda.srm"), 100);
        put(saves.join("Snes9x/Mario.srm"), 10);
        let l = at(d.path(), "gba", "Zelda.gba").unwrap();
        assert_eq!(path(&l), saves.join("mGBA/Zelda.srm"));
        assert_eq!(l.emulator, "retroarch-mgba");
        assert_eq!(l.upload_name, "Zelda.srm");
        // No save of this game yet: with the system's other games.
        let l = at(d.path(), "snes", "Metroid.sfc").unwrap();
        assert_eq!(path(&l), saves.join("Snes9x/Metroid.srm"));
        // Never next to another system's saves.
        assert!(at(d.path(), "n64", "Mario 64.z64").is_err());
    }

    #[test]
    fn follows_other_ways_of_sorting() {
        let d = tempfile::tempdir().unwrap();
        let saves = d.path().join("RetroArch/saves");
        put(saves.join("n64/Other.srm"), 10);
        let l = at(d.path(), "n64", "Mario 64.z64").unwrap();
        assert_eq!(path(&l), saves.join("n64/Mario 64.srm"));
        assert_eq!(l.emulator, "retroarch");
        put(saves.join("Loose.srm"), 10);
        let l = at(d.path(), "nes", "Metroid.nes").unwrap();
        assert_eq!(path(&l), saves.join("Metroid.srm"));
    }

    #[test]
    fn ps1_takes_any_memory_card() {
        let d = tempfile::tempdir().unwrap();
        put(d.path().join("RetroArch/saves/PCSX-ReARMed/MGS.srm"), 10);
        let l = at(d.path(), "psx", "MGS.m3u").unwrap();
        assert_eq!(l.emulator, "retroarch-pcsx_rearmed");
        assert!(l.exts.contains(&"mcd"));
    }

    #[test]
    fn psp_needs_a_shared_folder_and_the_games_id() {
        let d = tempfile::tempdir().unwrap();
        let roots = [d.path().to_path_buf()];
        let rom = d.path().join("ROMs/psp/Game.iso");
        let psp = |t| locate(&roots, "psp", &rom, t, Some("folder-prefix"));
        assert!(psp(Some("ULUS10567")).is_err());
        std::fs::create_dir_all(d.path().join("PSP/SAVEDATA")).unwrap();
        assert!(psp(None).is_err());
        assert_eq!(
            psp(Some("ULUS10567")).unwrap().spec,
            SaveSpec::CardFolders {
                card_dir: d.path().join("PSP/SAVEDATA"),
                prefix: "ULUS10567".into()
            }
        );
        assert!(at(d.path(), "ps2", "Game.iso").is_err());
    }
}
