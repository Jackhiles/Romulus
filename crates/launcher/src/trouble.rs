//! Why a game closed right after it was started: known messages in what the emulator
//! printed, and things that are missing on the device.

use serde::Serialize;

/// What the player can do about it from Romulus.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fix {
    /// Get the system's BIOS files from RomM.
    Bios,
    /// Show the folders Romulus or RetroDECK can't write to.
    Folders,
    /// Free some space.
    Storage,
    /// Remove the game's files and download them again.
    Redownload,
    /// Choose another Proton build.
    Proton,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reason {
    pub text: String,
    pub fix: Option<Fix>,
}

/// What is known about a run that ended too soon.
#[derive(Debug, Default)]
pub struct Clues<'a> {
    /// The last lines the emulator printed.
    pub output: &'a str,
    /// The system's name, for the player.
    pub system: &'a str,
    /// BIOS files RomM has for the system that aren't on the device.
    pub missing_bios: Vec<String>,
    /// The system can't start without a BIOS, and the device has none.
    pub no_bios: bool,
    /// Bytes on the device and bytes RomM says the game has.
    pub size: Option<(u64, u64)>,
}

/// (lower-case text in the output, what it means, what to do)
const KNOWN: &[(&str, &str, Option<Fix>)] = &[
    (
        "read-only file system",
        "The emulator couldn't write to one of its folders.",
        Some(Fix::Folders),
    ),
    (
        "permission denied",
        "The emulator wasn't allowed to open one of its files or folders.",
        Some(Fix::Folders),
    ),
    (
        "no space left on device",
        "The drive is full.",
        Some(Fix::Storage),
    ),
    (
        "disk quota exceeded",
        "The drive is full.",
        Some(Fix::Storage),
    ),
    (
        "net.retrodeck.retrodeck/x86_64/stable not installed",
        "RetroDECK isn't installed any more. Install it from Discover, then try again.",
        None,
    ),
    (
        "no valid emulator found",
        "RetroDECK has no emulator for this system.",
        None,
    ),
    (
        "failed to open libretro core",
        "RetroArch's core for this system is missing. Updating RetroDECK usually brings it back.",
        None,
    ),
    (
        "vk_error",
        "The graphics driver refused to start the game. Restart the device; if it still happens, change the emulator's graphics setting to OpenGL.",
        None,
    ),
    (
        "failed to create vulkan",
        "The graphics driver refused to start the game. Restart the device; if it still happens, change the emulator's graphics setting to OpenGL.",
        None,
    ),
    (
        "cannot open display",
        "The emulator couldn't open a window.",
        None,
    ),
    (
        "c0000135",
        "The game needs a Windows component this Proton doesn't have.",
        Some(Fix::Proton),
    ),
    (
        "bad exe format",
        "This Proton can't run the game's program.",
        Some(Fix::Proton),
    ),
];

/// Reasons, the surest first. Empty when nothing points anywhere.
pub fn explain(c: &Clues) -> Vec<Reason> {
    let mut out: Vec<Reason> = Vec::new();
    if c.no_bios {
        out.push(if c.missing_bios.is_empty() {
            Reason {
                text: format!(
                    "{} games need a BIOS, and there is none on this device or on RomM. Add it to RomM, then get it in Settings → Saves, BIOS & emulators.",
                    c.system
                ),
                fix: None,
            }
        } else {
            Reason {
                text: format!(
                    "{} games need a BIOS, and it isn't on this device. RomM has it.",
                    c.system
                ),
                fix: Some(Fix::Bios),
            }
        });
    }
    // Emulators convert nothing in place, so fewer bytes than RomM sent is a cut-off copy.
    if let Some((here, romm)) = c.size
        && here < romm
    {
        out.push(Reason {
            text: "Part of the game's files is missing on this device.".into(),
            fix: Some(Fix::Redownload),
        });
    }
    let output = c.output.to_lowercase();
    for (sign, text, fix) in KNOWN {
        if output.contains(sign) && !out.iter().any(|r| r.text == *text) {
            out.push(Reason {
                text: (*text).into(),
                fix: *fix,
            });
        }
    }
    if out.is_empty() && !c.missing_bios.is_empty() {
        out.push(Reason {
            text: format!(
                "It may be missing a BIOS file: RomM has {} for {} that isn't on this device.",
                c.missing_bios.first().map_or("", String::as_str),
                c.system
            ),
            fix: Some(Fix::Bios),
        });
    }
    out
}

/// Systems (ES-DE folder names) whose games don't start at all without a BIOS.
pub fn needs_bios(system: &str) -> bool {
    matches!(
        system,
        "ps2" | "3do" | "segacd" | "megacd" | "saturn" | "pcfx"
    )
}

/// Does RetroDECK's `bios` folder have a BIOS for one of those systems, by the names their
/// emulators look for?
pub fn has_bios(root: &std::path::Path, system: &str) -> bool {
    let signs: &[&str] = match system {
        "ps2" => &["scph", "ps2"],
        "saturn" => &["sega_101", "mpr-17933", "saturn"],
        "segacd" | "megacd" => &["bios_cd"],
        "3do" => &["panafz", "goldstar", "3do"],
        "pcfx" => &["pcfx"],
        _ => return true,
    };
    std::fs::read_dir(root).is_ok_and(|rd| {
        rd.flatten().any(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            // RetroDECK leaves notes and folders with such names there too.
            signs.iter().any(|s| n.starts_with(s))
                && e.metadata()
                    .is_ok_and(|m| m.is_file() && m.len() >= 0x2_0000)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_bios_by_name_and_size() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("ps2-readme.txt"), "x").unwrap();
        assert!(!has_bios(d.path(), "ps2"));
        std::fs::write(d.path().join("SCPH-39001.bin"), vec![1; 1 << 18]).unwrap();
        assert!(has_bios(d.path(), "ps2"));
        assert!(!has_bios(d.path(), "saturn"));
        assert!(has_bios(d.path(), "snes"));
    }

    #[test]
    fn names_what_is_missing_first() {
        let none = explain(&Clues::default());
        assert!(none.is_empty());
        let r = explain(&Clues {
            output: "x\n[ERROR] Failed to open \"a\": Read-only file system\nbye",
            system: "PlayStation 2",
            missing_bios: vec!["scph39001.bin".into()],
            no_bios: true,
            size: Some((5, 10)),
        });
        let fixes: Vec<_> = r.iter().map(|r| r.fix).collect();
        assert_eq!(
            fixes,
            [Some(Fix::Bios), Some(Fix::Redownload), Some(Fix::Folders)]
        );
        assert!(r[0].text.starts_with("PlayStation 2 games need a BIOS"));
    }

    #[test]
    fn an_optional_bios_is_only_a_guess() {
        let missing = Clues {
            system: "PlayStation",
            missing_bios: vec!["scph5501.bin".into()],
            ..Default::default()
        };
        assert!(explain(&missing)[0].text.contains("may be missing"));
        let full = Clues {
            output: "write failed: No space left on device",
            ..missing
        };
        let r = explain(&full);
        assert_eq!((r.len(), r[0].fix), (1, Some(Fix::Storage)));
        // Nothing to get: say where it has to go.
        let r = explain(&Clues {
            no_bios: true,
            system: "Saturn",
            ..Default::default()
        });
        assert_eq!(r[0].fix, None);
    }
}
