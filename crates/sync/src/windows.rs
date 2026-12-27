//! Windows: there is no RetroDECK, so Romulus finds the emulators the player installed,
//! knows which one runs which system, and where each keeps its saves.
//!
//! Commands are written like ES-DE's (`%EMULATOR_PCSX2% -batch %ROM%`), so everything that
//! reads RetroDECK's commands (the emulator, Continue) works on them too; [`argv`] turns one
//! into a program and its arguments. Compiled everywhere, so it is tested on Linux.

use crate::emulator::Emulator;
use crate::layout::{Dirs, cfg_value};
use std::path::{Path, PathBuf};

/// The folders of a Windows user, given by the app.
#[derive(Debug, Clone, Default)]
pub struct Places {
    pub home: PathBuf,
    pub documents: PathBuf,
    /// `%APPDATA%`
    pub roaming: PathBuf,
    /// `%LOCALAPPDATA%`
    pub local: PathBuf,
    /// Program folders (`C:\Program Files`, ...).
    pub programs: Vec<PathBuf>,
    /// `C:\`, `D:\`, ...
    pub drives: Vec<PathBuf>,
    /// The folder that holds `roms`; its `Emulators` folder is searched first.
    pub library: PathBuf,
}

/// An emulator program Romulus can find.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    RetroArch,
    Pcsx2,
    DuckStation,
    Ppsspp,
    Dolphin,
    Cemu,
    Rpcs3,
    Eden,
}

pub const PROGRAMS: &[Program] = &[
    Program::RetroArch,
    Program::Pcsx2,
    Program::DuckStation,
    Program::Ppsspp,
    Program::Dolphin,
    Program::Cemu,
    Program::Rpcs3,
    Program::Eden,
];

impl Program {
    pub fn name(self) -> &'static str {
        match self {
            Program::RetroArch => "RetroArch",
            Program::Pcsx2 => "PCSX2",
            Program::DuckStation => "DuckStation",
            Program::Ppsspp => "PPSSPP",
            Program::Dolphin => "Dolphin",
            Program::Cemu => "Cemu",
            Program::Rpcs3 => "RPCS3",
            Program::Eden => "Eden",
        }
    }

    /// Its program files, preferred first.
    fn files(self) -> &'static [&'static str] {
        match self {
            Program::RetroArch => &["retroarch.exe"],
            Program::Pcsx2 => &["pcsx2-qt.exe", "pcsx2-qtx64-avx2.exe", "pcsx2-qtx64.exe"],
            Program::DuckStation => &[
                "duckstation-qt-x64-ReleaseLTCG.exe",
                "duckstation-qt-x64-ReleaseLTCG-SSE2.exe",
                "duckstation-qt.exe",
            ],
            Program::Ppsspp => &["PPSSPPWindows64.exe"],
            Program::Dolphin => &["Dolphin.exe"],
            Program::Cemu => &["Cemu.exe"],
            Program::Rpcs3 => &["rpcs3.exe"],
            Program::Eden => &["eden.exe"],
        }
    }

    /// Folders it is usually in.
    fn folders(self) -> &'static [&'static str] {
        match self {
            Program::RetroArch => &["RetroArch", "RetroArch-Win64"],
            Program::Pcsx2 => &["PCSX2", "PCSX2-Qt"],
            Program::DuckStation => &["DuckStation"],
            Program::Ppsspp => &["PPSSPP"],
            Program::Dolphin => &["Dolphin", "Dolphin-x64", "Dolphin Emulator"],
            Program::Cemu => &["Cemu"],
            Program::Rpcs3 => &["RPCS3"],
            Program::Eden => &["Eden"],
        }
    }

    /// Its command, like ES-DE's.
    fn command(self) -> &'static str {
        match self {
            // With a core; see [`resolve`].
            Program::RetroArch => "",
            Program::Pcsx2 => "%EMULATOR_PCSX2% -batch -fullscreen %ROM%",
            Program::DuckStation => "%EMULATOR_DUCKSTATION% -batch -fullscreen %ROM%",
            Program::Ppsspp => "%EMULATOR_PPSSPP% --fullscreen %ROM%",
            Program::Dolphin => "%EMULATOR_DOLPHIN% -b -e %ROM%",
            Program::Cemu => "%EMULATOR_CEMU% -f -g %ROM%",
            Program::Rpcs3 => "%EMULATOR_RPCS3% --no-gui %ROM%",
            Program::Eden => "%EMULATOR_EDEN% -f -g %ROM%",
        }
    }
}

/// A way to run a system: a RetroArch core or a standalone emulator.
enum Way {
    Core(&'static str),
    Alone(Program),
}
use Way::{Alone, Core};

/// ES-DE system folder → what runs it, preferred first. The first one installed is used.
const SYSTEMS: &[(&[&str], &[Way])] = &[
    (
        &["nes", "famicom", "fds"],
        &[Core("mesen"), Core("nestopia"), Core("fceumm")],
    ),
    (
        &["snes", "sfc", "satellaview"],
        &[Core("snes9x"), Core("bsnes")],
    ),
    (
        &["n64", "n64dd"],
        &[Core("mupen64plus_next"), Core("parallel_n64")],
    ),
    (
        &["gb", "gbc"],
        &[Core("gambatte"), Core("sameboy"), Core("mgba")],
    ),
    (&["gba"], &[Core("mgba"), Core("vba_next")]),
    (
        &["nds"],
        &[Core("melondsds"), Core("melonds"), Core("desmume")],
    ),
    (&["virtualboy"], &[Core("mednafen_vb")]),
    (&["pokemini"], &[Core("pokemini")]),
    (&["gc", "wii"], &[Alone(Program::Dolphin), Core("dolphin")]),
    (&["wiiu"], &[Alone(Program::Cemu)]),
    (&["switch"], &[Alone(Program::Eden)]),
    (&["n3ds"], &[Core("azahar"), Core("citra")]),
    (
        &["psx"],
        &[
            Core("swanstation"),
            Alone(Program::DuckStation),
            Core("mednafen_psx_hw"),
            Core("mednafen_psx"),
            Core("pcsx_rearmed"),
        ],
    ),
    (&["ps2"], &[Alone(Program::Pcsx2)]),
    (&["ps3"], &[Alone(Program::Rpcs3)]),
    (&["psp"], &[Alone(Program::Ppsspp), Core("ppsspp")]),
    (
        &[
            "genesis",
            "megadrive",
            "megacd",
            "segacd",
            "mastersystem",
            "gamegear",
            "sg-1000",
        ],
        &[Core("genesis_plus_gx"), Core("picodrive")],
    ),
    (&["sega32x"], &[Core("picodrive")]),
    (
        &["saturn"],
        &[
            Core("mednafen_saturn"),
            Core("kronos"),
            Core("yabasanshiro"),
        ],
    ),
    (&["dreamcast", "naomi", "atomiswave"], &[Core("flycast")]),
    (
        &["pcengine", "pcenginecd", "tg16", "tg-cd", "supergrafx"],
        &[Core("mednafen_pce"), Core("mednafen_pce_fast")],
    ),
    (&["pcfx"], &[Core("mednafen_pcfx")]),
    (&["ngp", "ngpc"], &[Core("mednafen_ngp"), Core("race")]),
    (
        &["neogeo", "fbneo", "cps1", "cps2", "cps3"],
        &[Core("fbneo")],
    ),
    (&["neogeocd"], &[Core("neocd"), Core("fbneo")]),
    (
        &["arcade", "mame"],
        &[Core("mame"), Core("mame2003_plus"), Core("fbneo")],
    ),
    (
        &["wonderswan", "wonderswancolor"],
        &[Core("mednafen_wswan")],
    ),
    (&["atari2600"], &[Core("stella"), Core("stella2014")]),
    (&["atari5200"], &[Core("a5200"), Core("atari800")]),
    (&["atari7800"], &[Core("prosystem")]),
    (&["atarilynx"], &[Core("handy"), Core("mednafen_lynx")]),
    (&["atarijaguar"], &[Core("virtualjaguar")]),
    (&["atarist"], &[Core("hatari")]),
    (&["3do"], &[Core("opera")]),
    (&["amiga", "amigacd32"], &[Core("puae")]),
    (&["c64"], &[Core("vice_x64sc"), Core("vice_x64")]),
    (
        &["colecovision", "msx", "msx1", "msx2"],
        &[Core("bluemsx"), Core("fmsx")],
    ),
    (&["dos"], &[Core("dosbox_pure")]),
    (&["intellivision"], &[Core("freeintv")]),
    (&["odyssey2", "videopac"], &[Core("o2em")]),
    (&["vectrex"], &[Core("vecx")]),
    (&["zxspectrum"], &[Core("fuse")]),
    (&["scummvm"], &[Core("scummvm")]),
];

fn ways(system: &str) -> Option<&'static [Way]> {
    SYSTEMS
        .iter()
        .find(|(s, _)| s.contains(&system))
        .map(|(_, w)| *w)
}

/// Does Romulus know an emulator for this system on Windows?
pub fn supported(system: &str) -> bool {
    ways(system).is_some()
}

impl Places {
    /// The player's own folder for emulators that need no installer.
    pub fn emulators(&self) -> PathBuf {
        self.library.join("Emulators")
    }

    /// Where a program is installed, if it is.
    pub fn find(&self, p: Program) -> Option<PathBuf> {
        let in_dir = |d: &Path| p.files().iter().map(|f| d.join(f)).find(|f| f.is_file());
        // Unpacked zips have any name, sometimes with one more folder inside.
        let own = self.emulators();
        let below = |d: &Path| -> Vec<PathBuf> {
            let mut v: Vec<_> = std::fs::read_dir(d)
                .map(|r| {
                    r.flatten()
                        .map(|e| e.path())
                        .filter(|p| p.is_dir())
                        .collect()
                })
                .unwrap_or_default();
            v.sort();
            v
        };
        let first = below(&own);
        if let Some(f) = std::iter::once(own)
            .chain(first.iter().cloned())
            .chain(first.iter().flat_map(|d| below(d)))
            .find_map(|d| in_dir(&d))
        {
            return Some(f);
        }
        let mut roots = vec![
            // EmuDeck for Windows.
            self.roaming.join("EmuDeck/Emulators"),
            self.local.join("Programs"),
            self.roaming.clone(),
            self.local.clone(),
            // Romulus' folder before another drive was picked for games.
            self.home.join("Romulus/Emulators"),
        ];
        for d in &self.programs {
            roots.push(d.clone());
            roots.push(d.join("Steam/steamapps/common"));
        }
        for d in &self.drives {
            roots.push(d.clone());
            roots.push(d.join("Emulators"));
            roots.push(d.join("Romulus/Emulators"));
            roots.push(d.join("SteamLibrary/steamapps/common"));
        }
        roots
            .iter()
            .flat_map(|r| p.folders().iter().map(move |f| r.join(f)))
            .chain(p.folders().iter().map(|f| {
                self.home
                    .join("scoop/apps")
                    .join(f.to_lowercase())
                    .join("current")
            }))
            .find_map(|d| in_dir(&d))
    }

    /// Where the emulators found keep their settings and saves.
    pub fn dirs(&self) -> Dirs {
        let dir_of = |p| {
            self.find(p)
                .and_then(|e| e.parent().map(Path::to_path_buf))
                // Not installed: a folder that isn't there.
                .unwrap_or_else(|| self.emulators().join(p.name()))
        };
        // Portable: beside the program, when one of `marks` is there.
        let portable = |d: &Path, marks: &[&str]| marks.iter().any(|m| d.join(m).exists());
        let existing =
            |first: PathBuf, second: PathBuf| if first.is_dir() { first } else { second };

        let ra = dir_of(Program::RetroArch);
        let d = dir_of(Program::Pcsx2);
        let pcsx2 = if portable(&d, &["portable.ini", "portable.txt"]) {
            d
        } else {
            self.documents.join("PCSX2")
        };
        let d = dir_of(Program::Ppsspp);
        let memstick = match std::fs::read_to_string(d.join("installed.txt")) {
            // The installer's version: Documents, or the folder the file names.
            Ok(t) => match t.trim_start_matches('\u{feff}').trim() {
                "" => self.documents.join("PPSSPP"),
                other => PathBuf::from(other),
            },
            Err(_) => d.join("memstick"),
        };
        let ds = dir_of(Program::DuckStation);
        let duckstation = if portable(&ds, &["portable.txt"]) {
            ds.clone()
        } else {
            existing(
                self.documents.join("DuckStation"),
                self.local.join("DuckStation"),
            )
        };
        let d = dir_of(Program::Dolphin);
        let dolphin = if portable(&d, &["portable.txt"]) {
            d.join("User")
        } else {
            existing(
                self.documents.join("Dolphin Emulator"),
                self.roaming.join("Dolphin Emulator"),
            )
        };
        let d = dir_of(Program::Cemu);
        let cemu = if portable(&d, &["portable"]) {
            d.join("portable")
        } else if portable(&d, &["settings.xml"]) {
            d
        } else {
            self.roaming.join("Cemu")
        };
        let rpcs3 = dir_of(Program::Rpcs3);
        let d = dir_of(Program::Eden);
        let eden = if portable(&d, &["user"]) {
            d.join("user")
        } else {
            self.roaming.join("eden")
        };
        Dirs {
            saves: ra.join("saves"),
            retroarch_cfg: ra.join("retroarch.cfg"),
            retroarch_info: ra.join("info"),
            pcsx2_ini: pcsx2.join("inis/PCSX2.ini"),
            pcsx2_cards: pcsx2.join("memcards"),
            pcsx2_states: pcsx2.join("sstates"),
            ppsspp_memstick: memstick,
            duckstation_cards: duckstation.join("memcards"),
            duckstation,
            duckstation_gamedb: ds.join("resources/gamedb.yaml"),
            dolphin_ini: dolphin.join("Config/Dolphin.ini"),
            dolphin_user: dolphin,
            cemu_settings: cemu.join("settings.xml"),
            // Only used for the second display, which needs Linux.
            azahar_settings: PathBuf::new(),
            vita3k_config: self.roaming.join("Vita3K/Vita3K/config.yml"),
            rpcs3_vfs: rpcs3.join("config/vfs.yml"),
            rpcs3_saves: rpcs3.join("dev_hdd0/home/00000001/savedata"),
            eden_config: eden.join("config/qt-config.ini"),
            eden_data: eden,
            lichii_config: self.roaming.join("lichii/config/qt-config.ini"),
            lichii_data: self.roaming.join("lichii"),
            flatpak_data: PathBuf::new(),
            home: self.home.clone(),
        }
    }

    /// The folder the emulator of `system` reads its BIOS from.
    pub fn bios(&self, system: &str) -> PathBuf {
        let dirs = self.dirs();
        let beside = |p: &Path| p.parent().and_then(Path::parent).map(|d| d.join("bios"));
        let alone = match resolve(self, system) {
            Ok(r) => r.emulator,
            Err(_) => Emulator::Other {
                label: String::new(),
            },
        };
        match alone {
            Emulator::Pcsx2 => beside(&dirs.pcsx2_ini).unwrap_or_default(),
            Emulator::DuckStation => dirs.duckstation.join("bios"),
            _ => {
                let cfg = std::fs::read_to_string(&dirs.retroarch_cfg).unwrap_or_default();
                cfg_value(&cfg, "system_directory")
                    .filter(|d| !d.is_empty() && d != "default")
                    .map(|d| dirs.host_path(&d))
                    .unwrap_or_else(|| {
                        dirs.retroarch_cfg
                            .parent()
                            .map(|d| d.join("system"))
                            .unwrap_or_default()
                    })
            }
        }
    }
}

/// How a system's games are started.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub emulator: Emulator,
    pub command: String,
    pub program: PathBuf,
}

fn core_file(retroarch: &Path, core: &str) -> PathBuf {
    let dir = retroarch.parent().unwrap_or(Path::new(""));
    let cfg = std::fs::read_to_string(dir.join("retroarch.cfg")).unwrap_or_default();
    let cores = cfg_value(&cfg, "libretro_directory")
        .filter(|d| !d.is_empty() && d != "default")
        .map(|d| match d.strip_prefix(":\\").or(d.strip_prefix(":/")) {
            Some(rest) => dir.join(rest),
            None => PathBuf::from(d),
        })
        .unwrap_or_else(|| dir.join("cores"));
    cores.join(format!("{core}_libretro.dll"))
}

/// The emulator for a system. Err says what to install.
pub fn resolve(at: &Places, system: &str) -> Result<Resolved, String> {
    let ways = ways(system).ok_or("Romulus knows no emulator for this system on Windows")?;
    let retroarch = at.find(Program::RetroArch);
    for w in ways {
        match w {
            Core(core) => {
                if let Some(ra) = &retroarch
                    && core_file(ra, core).is_file()
                {
                    return Ok(Resolved {
                        emulator: Emulator::RetroArch {
                            core: (*core).into(),
                        },
                        command: format!(
                            "%EMULATOR_RETROARCH% -f -L %CORE_RETROARCH%/{core}_libretro.so %ROM%"
                        ),
                        program: ra.clone(),
                    });
                }
            }
            Alone(p) => {
                if let Some(program) = at.find(*p) {
                    return Ok(Resolved {
                        emulator: Emulator::from_command(p.name(), p.command()),
                        command: p.command().into(),
                        program,
                    });
                }
            }
        }
    }
    let names: Vec<String> = ways
        .iter()
        .take(2)
        .map(|w| match w {
            Core(c) => format!("RetroArch with its {c} core"),
            Alone(p) => p.name().into(),
        })
        .collect();
    Err(format!(
        "This system needs {}. Install it, or put it in {}",
        names.join(" or "),
        at.emulators().display()
    ))
}

/// Split a command the way a shell would: blanks part words, `'...'` and `\x` are literal.
fn words(command: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' => out.extend(word.take()),
            '\'' => word
                .get_or_insert_default()
                .extend(chars.by_ref().take_while(|c| *c != '\'')),
            '\\' => word.get_or_insert_default().extend(chars.next()),
            c => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    out
}

/// The arguments for `program` that `command` stands for, to run `rom`.
pub fn argv(command: &str, program: &Path, rom: &Path) -> Vec<String> {
    words(command)
        .into_iter()
        .filter(|w| !w.starts_with("%EMULATOR_"))
        .map(|w| {
            if w == "%ROM%" {
                rom.to_string_lossy().into_owned()
            } else if let Some(core) = w
                .strip_prefix("%CORE_RETROARCH%/")
                .and_then(|c| c.strip_suffix("_libretro.so"))
            {
                core_file(program, core).to_string_lossy().into_owned()
            } else {
                w
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(p: PathBuf) -> PathBuf {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "").unwrap();
        p
    }

    fn places(d: &Path) -> Places {
        Places {
            home: d.join("home"),
            documents: d.join("home/Documents"),
            roaming: d.join("roaming"),
            local: d.join("local"),
            programs: vec![d.join("pf")],
            drives: vec![d.join("c")],
            library: d.join("lib"),
        }
    }

    #[test]
    fn picks_the_first_emulator_that_is_installed() {
        let t = tempfile::tempdir().unwrap();
        let at = places(t.path());
        let e = resolve(&at, "psx").unwrap_err();
        assert!(
            e.contains("RetroArch with its swanstation core or DuckStation"),
            "{e}"
        );
        assert!(resolve(&at, "nothing").is_err());

        let ds = touch(
            at.local
                .join("Programs/DuckStation/duckstation-qt-x64-ReleaseLTCG.exe"),
        );
        assert_eq!(resolve(&at, "psx").unwrap().program, ds);
        // RetroArch without the core doesn't count.
        let ra = touch(at.drives[0].join("RetroArch-Win64/retroarch.exe"));
        assert_eq!(resolve(&at, "psx").unwrap().emulator, Emulator::DuckStation);
        let core = touch(ra.with_file_name("cores").join("swanstation_libretro.dll"));
        let r = resolve(&at, "psx").unwrap();
        assert_eq!(r.program, ra);
        assert_eq!(r.emulator.romm_name(), "retroarch-swanstation");
        assert_eq!(
            argv(&r.command, &r.program, Path::new("/g/It's a game.chd")),
            ["-f", "-L", &core.to_string_lossy(), "/g/It's a game.chd"]
        );
        // The player's own folder wins, whatever the zip's folder is called.
        let own = touch(
            at.library
                .join("Emulators/ra 1.22/RetroArch-Win64/retroarch.exe"),
        );
        assert_eq!(at.find(Program::RetroArch), Some(own));
    }

    #[test]
    fn every_command_names_its_emulator() {
        for p in PROGRAMS.iter().filter(|p| **p != Program::RetroArch) {
            let e = Emulator::from_command(p.name(), p.command());
            assert!(!matches!(e, Emulator::Other { .. }), "{}", p.name());
            assert_eq!(e.label(), p.name());
        }
    }

    #[test]
    fn quoted_paths_stay_whole() {
        // What Continue adds (see resume.rs).
        let args = argv(
            r"%EMULATOR_PPSSPP% --state='C:\My States\it'\''s.ppst' %ROM%",
            Path::new("x"),
            Path::new(r"D:\a b.iso"),
        );
        assert_eq!(args, [r"--state=C:\My States\it's.ppst", r"D:\a b.iso"]);
        assert_eq!(words("  a ''  b"), ["a", "", "b"]);
    }

    #[test]
    fn follows_portable_and_installed_emulators() {
        let t = tempfile::tempdir().unwrap();
        let at = places(t.path());
        let docs = &at.documents;
        assert_eq!(at.dirs().pcsx2_cards, docs.join("PCSX2/memcards"));
        assert_eq!(at.dirs().dolphin_user, at.roaming.join("Dolphin Emulator"));

        let pcsx2 = touch(at.programs[0].join("PCSX2/pcsx2-qt.exe"));
        touch(pcsx2.with_file_name("portable.ini"));
        touch(at.programs[0].join("PPSSPP/PPSSPPWindows64.exe"));
        let dir = pcsx2.parent().unwrap();
        assert_eq!(at.dirs().pcsx2_ini, dir.join("inis/PCSX2.ini"));
        assert_eq!(at.bios("ps2"), dir.join("bios"));
        let stick = at.programs[0].join("PPSSPP/memstick");
        assert_eq!(at.dirs().ppsspp_memstick, stick);
        std::fs::write(stick.with_file_name("installed.txt"), "").unwrap();
        assert_eq!(at.dirs().ppsspp_memstick, docs.join("PPSSPP"));
    }

    #[test]
    fn retroarch_saves_are_found_by_core_name() {
        let t = tempfile::tempdir().unwrap();
        let at = places(t.path());
        let ra = touch(at.drives[0].join("RetroArch/retroarch.exe"));
        let dir = ra.parent().unwrap();
        touch(dir.join("cores/snes9x_libretro.dll"));
        touch(dir.join("info/snes9x_libretro.info"));
        std::fs::write(
            dir.join("info/snes9x_libretro.info"),
            "display_name = \"Nintendo - SNES / SFC (Snes9x)\"\ncorename = \"Snes9x\"\n",
        )
        .unwrap();
        let emu = resolve(&at, "snes").unwrap().emulator;
        let game = Path::new("/roms/snes/Game.sfc");
        let find = |cfg: &str| {
            std::fs::write(dir.join("retroarch.cfg"), cfg).unwrap();
            let d = at.dirs();
            (
                crate::layout::locate(&emu, game, &d, None, None).map(|l| l.spec),
                crate::states::locate(&emu, game, &d, None).map(|s| s.dir),
            )
        };
        let file = |p: PathBuf| crate::local::SaveSpec::File { path: p };
        let (save, states) = find(
            "savefile_directory = \":\\saves\"\nsavestate_directory = \":\\states\"\nsort_savefiles_enable = \"true\"\nsort_savestates_enable = \"true\"\n",
        );
        assert_eq!(save.unwrap(), file(dir.join("saves/Snes9x/Game.srm")));
        assert_eq!(states.unwrap(), dir.join("states/Snes9x"));
        let (save, _) = find("savefile_directory = \":\\saves\"\n");
        assert_eq!(save.unwrap(), file(dir.join("saves/Game.srm")));
        // Sorted both ways: which folder comes first isn't known.
        let (save, _) =
            find("sort_savefiles_enable = \"true\"\nsort_savefiles_by_content_enable = \"true\"\n");
        assert!(save.is_err());
    }
}
