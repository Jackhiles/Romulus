//! Starting a game from its newest save state ("Continue").
//!
//! RetroDECK runs the ES-DE command it is given, so Continue uses the command the game
//! would start with anyway, plus the emulator's own option for loading a state.

use crate::emulator::Emulator;
use crate::layout::{Dirs, cfg_value};
use crate::states::{Source, StateSet, Version};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// RetroArch loads `<game>.state<N>.entry` when told `-e N`. A number nobody's slots
/// reach, so the player's own entry states stay alone.
const ENTRY_SLOT: u32 = 9901;

/// The newest of the game's states on the device.
pub fn newest(set: &StateSet) -> Option<(String, SystemTime)> {
    std::fs::read_dir(&set.dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let m = e.metadata().ok()?;
            (m.is_file() && set.pattern.matches(&name)).then_some((name, m.modified().ok()?))
        })
        .max_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)))
}

/// The version Continue would start from: the newest one on the device or RomM.
pub fn best(versions: &[Version]) -> Option<&Version> {
    versions
        .iter()
        .filter(|v| !matches!(v.source, Source::Backup { .. }) && v.at.is_some())
        .max_by_key(|v| (v.at, v.source == Source::Device))
}

/// Why this emulator can't start from a state, if it can't.
pub fn problem(emu: &Emulator, dirs: &Dirs) -> Option<&'static str> {
    match emu {
        Emulator::RetroArch { .. } => {
            let cfg = std::fs::read_to_string(&dirs.retroarch_cfg).unwrap_or_default();
            let on = |k| cfg_value(&cfg, k).as_deref() == Some("true");
            (on("cheevos_enable") && on("cheevos_hardcore_mode_enable")).then_some(
                "RetroAchievements' hardcore mode is on in RetroArch, and it doesn't allow save states",
            )
        }
        Emulator::Pcsx2 | Emulator::Ppsspp | Emulator::DuckStation | Emulator::Dolphin => None,
        _ => Some("this emulator can't start from a save state"),
    }
}

/// A command for RetroDECK that starts the game from a state.
#[derive(Debug, PartialEq)]
pub struct Start {
    pub command: String,
    /// Romulus' own copy of the state, to remove after the game.
    pub temporary: Option<PathBuf>,
}

/// Quoted for the shell RetroDECK runs the command with.
fn quoted(p: &Path) -> Option<String> {
    let p = p.to_str()?;
    // `%` would start one of ES-DE's placeholders.
    (!p.contains(['%', '\n'])).then(|| format!("'{}'", p.replace('\'', r"'\''")))
}

/// `command` (the game's ES-DE command) changed to load `state`, one of `set`'s files.
pub fn start(
    emu: &Emulator,
    command: &str,
    set: &StateSet,
    state: &str,
) -> std::io::Result<Option<Start>> {
    let path = set.dir.join(state);
    if !command.contains("%ROM%") {
        return Ok(None);
    }
    let mut temporary = None;
    let option = match emu {
        Emulator::RetroArch { .. } => {
            let Some((game, _)) = state.rsplit_once(".state") else {
                return Ok(None);
            };
            let entry = set.dir.join(format!("{game}.state{ENTRY_SLOT}.entry"));
            std::fs::copy(&path, &entry)?;
            temporary = Some(entry);
            format!("-e {ENTRY_SLOT}")
        }
        emu => {
            let Some(p) = quoted(&path) else {
                return Ok(None);
            };
            match emu {
                Emulator::Pcsx2 | Emulator::DuckStation => format!("-statefile {p}"),
                Emulator::Ppsspp => format!("--state={p}"),
                Emulator::Dolphin => {
                    // Dolphin's `-e` takes the game that follows it.
                    let command = format!("{command} -s {p}");
                    return Ok(Some(Start { command, temporary }));
                }
                _ => return Ok(None),
            }
        }
    };
    Ok(Some(Start {
        command: command.replacen("%ROM%", &format!("{option} %ROM%"), 1),
        temporary,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::states::Pattern;
    use std::time::Duration;

    fn set(dir: &Path) -> StateSet {
        StateSet {
            dir: dir.into(),
            pattern: Pattern::RetroArch {
                stem: "It's a Game".into(),
            },
            emulator: "x".into(),
        }
    }

    #[test]
    fn retroarch_gets_a_copy_as_its_entry_state() {
        let d = tempfile::tempdir().unwrap();
        let s = set(d.path());
        let write = |n: &str, age: u64| {
            let p = d.path().join(n);
            std::fs::write(&p, n).unwrap();
            let f = std::fs::File::options().write(true).open(p).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(age))
                .unwrap();
        };
        assert_eq!(newest(&s), None);
        write("It's a Game.state1", 50);
        write("It's a Game.state.auto", 10);
        write("It's a Game.state", 90);
        write("Another.state", 0);
        let (name, _) = newest(&s).unwrap();
        assert_eq!(name, "It's a Game.state.auto");
        let emu = Emulator::RetroArch { core: "c".into() };
        let r = start(
            &emu,
            "%EMULATOR_RETROARCH% -L %CORE_RETROARCH%/c_libretro.so %ROM%",
            &s,
            &name,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            r.command,
            "%EMULATOR_RETROARCH% -L %CORE_RETROARCH%/c_libretro.so -e 9901 %ROM%"
        );
        let entry = r.temporary.unwrap();
        assert_eq!(entry, d.path().join("It's a Game.state9901.entry"));
        assert_eq!(std::fs::read_to_string(&entry).unwrap(), name);
        // The copy is not one of the game's states: it is never synced or listed.
        assert_eq!(newest(&s).unwrap().0, name);
    }

    #[test]
    fn the_others_are_given_the_file() {
        let s = set(Path::new("/s d"));
        let go = |emu: Emulator, cmd: &str| {
            start(&emu, cmd, &s, "it's.p2s")
                .unwrap()
                .map(|r| (r.command, r.temporary))
        };
        let sep = std::path::MAIN_SEPARATOR;
        let p = format!(r"'/s d{sep}it'\''s.p2s'");
        assert_eq!(
            go(Emulator::Pcsx2, "%EMULATOR_PCSX2% -batch %ROM%"),
            Some((
                format!("%EMULATOR_PCSX2% -batch -statefile {p} %ROM%"),
                None
            ))
        );
        assert_eq!(
            go(Emulator::Ppsspp, "%EMULATOR_PPSSPP% %ROM%"),
            Some((format!("%EMULATOR_PPSSPP% --state={p} %ROM%"), None))
        );
        assert_eq!(
            go(Emulator::Dolphin, "%EMULATOR_DOLPHIN% -b -e %ROM%"),
            Some((format!("%EMULATOR_DOLPHIN% -b -e %ROM% -s {p}"), None))
        );
        assert_eq!(go(Emulator::Cemu, "%EMULATOR_CEMU% -g %ROM%"), None);
        assert_eq!(go(Emulator::Pcsx2, "no game"), None);
        let odd = set(Path::new("/100%ROM%"));
        assert_eq!(
            start(&Emulator::Pcsx2, "x %ROM%", &odd, "a.p2s").unwrap(),
            None
        );
    }
}
