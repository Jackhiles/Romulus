//! RetroDECK's folders. The source of truth is `retrodeck.json` in its Flatpak config
//! (object `paths`); see docs/DECK_FINDINGS.md. Folders may be on an SD card whose label
//! contains spaces.

use serde::Serialize;
use std::path::{Path, PathBuf};

pub const FLATPAK_ID: &str = "net.retrodeck.retrodeck";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RetroDeck {
    pub roms: PathBuf,
    pub bios: Option<PathBuf>,
    pub saves: Option<PathBuf>,
    pub states: Option<PathBuf>,
}

impl RetroDeck {
    /// Find RetroDECK for the user whose home is `home`. `roms_override` (from settings)
    /// wins when set.
    pub fn detect(home: &Path, roms_override: Option<&Path>) -> Option<Self> {
        if let Some(r) = roms_override.filter(|p| p.is_dir()) {
            let base = r.parent().map(Path::to_path_buf);
            let sub = |n: &str| base.as_ref().map(|b| b.join(n)).filter(|p| p.is_dir());
            return Some(Self {
                roms: r.to_path_buf(),
                bios: sub("bios"),
                saves: sub("saves"),
                states: sub("states"),
            });
        }
        let config = home
            .join(".var/app")
            .join(FLATPAK_ID)
            .join("config/retrodeck/retrodeck.json");
        if let Some(rd) = std::fs::read_to_string(&config)
            .ok()
            .and_then(|t| Self::from_config(&t))
        {
            return Some(rd);
        }
        let fallback = home.join("retrodeck");
        fallback.join("roms").is_dir().then(|| Self {
            roms: fallback.join("roms"),
            bios: Some(fallback.join("bios")),
            saves: Some(fallback.join("saves")),
            states: Some(fallback.join("states")),
        })
    }

    /// Parse `retrodeck.json`. Only returns a value when the ROM folder exists (an SD
    /// card that is not inserted gives None).
    pub fn from_config(text: &str) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        let p = v.get("paths")?;
        let path = |k: &str| {
            p.get(k)
                .and_then(|x| x.as_str())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        };
        let roms = path("roms_path").filter(|r| r.is_dir())?;
        Some(Self {
            roms,
            bios: path("bios_path"),
            saves: path("saves_path"),
            states: path("states_path"),
        })
    }

    /// RetroDECK's folders Romulus writes to, by name ("roms", "saves", ...).
    pub fn folders(&self) -> Vec<(&'static str, &Path)> {
        let mut v = vec![("roms", self.roms.as_path())];
        for (name, dir) in [
            ("saves", &self.saves),
            ("states", &self.states),
            ("bios", &self.bios),
        ] {
            if let Some(d) = dir {
                v.push((name, d.as_path()));
            }
        }
        v
    }

    /// The folders Romulus can't write to (missing ones are judged by the folder they
    /// would be made in), with why. Inside a Flatpak this is typically a folder outside
    /// what the sandbox was given, which shows up as a read-only file system.
    pub fn unwritable(&self) -> Vec<(&'static str, PathBuf, String)> {
        self.folders()
            .into_iter()
            .filter_map(|(name, dir)| {
                writable(dir)
                    .err()
                    .map(|e| (name, dir.to_path_buf(), e.to_string()))
            })
            .collect()
    }

    /// Is the RetroDECK Flatpak installed (system or user)?
    pub fn flatpak_installed(home: &Path) -> bool {
        Path::new("/var/lib/flatpak/app").join(FLATPAK_ID).is_dir()
            || home
                .join(".local/share/flatpak/app")
                .join(FLATPAK_ID)
                .is_dir()
    }
}

/// Can files be created in `dir` (or, when it doesn't exist yet, in its nearest existing
/// parent)? Checked by creating and removing an empty file of Romulus' own; nothing that
/// is already there is touched.
pub fn writable(dir: &Path) -> std::io::Result<()> {
    let existing = dir
        .ancestors()
        .find(|p| p.is_dir())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no such folder"))?;
    let probe = existing.join(format!(".romulus-write-check-{}", std::process::id()));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)?;
    std::fs::remove_file(&probe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_paths_from_config() {
        let dir = tempfile::tempdir().unwrap();
        let roms = dir.path().join("1TB SD/retrodeck/roms");
        std::fs::create_dir_all(&roms).unwrap();
        let cfg = serde_json::json!({"version": "0.10.10b", "paths": {
            "roms_path": roms, "bios_path": dir.path().join("1TB SD/retrodeck/bios"),
            "saves_path": "", "states_path": dir.path().join("1TB SD/retrodeck/states")
        }});
        let rd = RetroDeck::from_config(&cfg.to_string()).unwrap();
        assert_eq!(rd.roms, roms);
        assert_eq!(rd.saves, None);
        // SD card not inserted: the ROM folder is missing.
        let gone =
            serde_json::json!({"paths": {"roms_path": "/run/media/deck/nope/retrodeck/roms"}});
        assert_eq!(RetroDeck::from_config(&gone.to_string()), None);
    }

    #[cfg(unix)]
    #[test]
    fn finds_read_only_folders() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let roms = dir.path().join("roms");
        let saves = dir.path().join("saves");
        std::fs::create_dir_all(&roms).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        std::fs::write(saves.join("game.srm"), b"save").unwrap();
        let rd = RetroDeck {
            roms: roms.clone(),
            bios: Some(dir.path().join("bios")), // missing: judged by its parent
            saves: Some(saves.clone()),
            states: None,
        };
        assert!(rd.unwritable().is_empty());
        std::fs::set_permissions(&saves, std::fs::Permissions::from_mode(0o555)).unwrap();
        let bad = rd.unwritable();
        std::fs::set_permissions(&saves, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Root ignores permissions; the check is only meaningful for a normal user.
        if !bad.is_empty() {
            assert_eq!(bad.len(), 1);
            assert_eq!(bad[0].0, "saves");
        }
        // The probe leaves nothing behind and the save is untouched.
        let names: Vec<_> = std::fs::read_dir(&saves)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("game.srm")]);
        assert_eq!(std::fs::read(saves.join("game.srm")).unwrap(), b"save");
    }

    #[test]
    fn detect_prefers_override_then_config_then_home() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(RetroDeck::detect(home.path(), None), None);
        std::fs::create_dir_all(home.path().join("retrodeck/roms")).unwrap();
        assert_eq!(
            RetroDeck::detect(home.path(), None).unwrap().roms,
            home.path().join("retrodeck/roms")
        );
        let other = home.path().join("other/roms");
        std::fs::create_dir_all(&other).unwrap();
        assert_eq!(
            RetroDeck::detect(home.path(), Some(&other)).unwrap().roms,
            other
        );
    }
}
