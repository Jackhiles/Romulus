//! PS3 games (RetroDECK's `ps3` system, run by RPCS3).
//!
//! RetroDECK's default PS3 command only runs `.desktop` shortcuts, and its launcher
//! refuses folders, so disc dumps (a folder holding `PS3_GAME/USRDIR/EBOOT.BIN`) and
//! `.iso` images are booted by starting RPCS3 directly (`rpcs3 --no-gui <game>`, ES-DE's
//! "RPCS3 Directory" and "RPCS3 ISO" commands). Other PS3 files (`.desktop` shortcuts)
//! still go through RetroDECK. RPCS3 can't read archives, so a `.7z`/`.zip`/`.rar` is
//! unpacked first ([`unpack`]). See docs/DECK_FINDINGS.md, PS3.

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

/// Is this install an archive that has to be unpacked before RPCS3 can start it?
pub fn is_archive(system_dir: &Path, launch: &Path) -> bool {
    is_ps3(system_dir)
        && launch
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| ["7z", "zip", "rar"].contains(&e.to_ascii_lowercase().as_str()))
}

#[cfg(feature = "desktop")]
pub use archive::unpack;

#[cfg(feature = "desktop")]
mod archive {
    use super::disc_root;
    use crate::install::Installed;
    use crate::{Error, Result};
    use std::path::{Component, Path, PathBuf};

    /// Run RetroDECK's 7-Zip (every RetroDECK has it; SteamOS and Romulus' Flatpak may
    /// not) and return what it printed.
    async fn seven_zip(args: &[&str]) -> Result<Vec<u8>> {
        let mut cmd = crate::env::host_command("flatpak");
        cmd.args([
            "run",
            "--die-with-parent",
            "--command=7z",
            crate::retrodeck::FLATPAK_ID,
        ])
        .args(args);
        let out = tokio::process::Command::from(cmd)
            .stdin(std::process::Stdio::null())
            .output()
            .await
            .map_err(|e| Error::Launch(e.to_string()))?;
        if out.status.success() {
            return Ok(out.stdout);
        }
        let text = String::from_utf8_lossy(&out.stderr).into_owned();
        let why = text
            .lines()
            .map(str::trim)
            .rfind(|l| !l.is_empty())
            .unwrap_or("7-Zip gave no reason");
        Err(Error::Setup(format!("could not unpack the game ({why})")))
    }

    /// The files in `7z l -slt -ba` output, with their sizes. Refuses paths that lead
    /// out of the folder and links.
    pub(super) fn parse_list(text: &str) -> Result<Vec<(PathBuf, u64)>> {
        let mut files = Vec::new();
        for entry in text.replace('\r', "").split("\n\n") {
            let field = |k: &str| {
                entry
                    .lines()
                    .find_map(|l| l.strip_prefix(k)?.strip_prefix(" = "))
            };
            let Some(name) = field("Path") else { continue };
            // "D_ drwxr-xr-x", "A_ -rw-r--r--", or only the Windows part ("D").
            let attrs = field("Attributes").unwrap_or_default();
            if attrs.starts_with('D') || field("Folder") == Some("+") {
                continue;
            }
            let path = PathBuf::from(name);
            let plain = path.components().all(|c| matches!(c, Component::Normal(_)));
            let link = attrs.split(' ').nth(1).is_some_and(|m| m.starts_with('l'));
            if !plain || link {
                return Err(Error::BadLayout(format!("unsafe path in archive: {name}")));
            }
            let size = field("Size").and_then(|s| s.parse().ok()).unwrap_or(0);
            files.push((path, size));
        }
        Ok(files)
    }

    /// The one folder everything in the archive is in, if there is one.
    pub(super) fn top_folder(files: &[(PathBuf, u64)]) -> Option<PathBuf> {
        let first = files.first()?.0.components().next()?.as_os_str();
        files
            .iter()
            .all(|(f, _)| f.starts_with(first) && f != Path::new(first))
            .then(|| PathBuf::from(first))
            // The dump itself, without a folder around it.
            .filter(|t| !t.as_os_str().eq_ignore_ascii_case("PS3_GAME"))
    }

    /// What RPCS3 starts: a disc dump's boot file, else an `.iso`.
    pub(super) fn boot_file(files: &[(PathBuf, u64)]) -> Option<&Path> {
        let find = |ok: &dyn Fn(&Path) -> bool| {
            files
                .iter()
                .map(|(f, _)| f.as_path())
                .filter(|f| ok(f))
                .min_by_key(|f| f.components().count())
        };
        find(&|f| disc_root(f).is_some())
            .or_else(|| find(&|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("iso"))))
    }

    /// Unpack a PS3 archive into a folder named after it, beside it. The archive stays:
    /// remove it once the returned install is stored.
    pub async fn unpack(inst: &Installed) -> Result<Installed> {
        let archive = &inst.launch;
        let arc = archive.to_string_lossy();
        let stem = archive
            .file_stem()
            .ok_or_else(|| Error::BadLayout("archive without a name".into()))?;
        let dir = archive.parent().unwrap_or(&inst.system_dir);
        // In the system folder the archive's name makes the game's folder; inside a game
        // folder it is unpacked into a folder of its own there.
        let dest = dir.join(stem);

        let list = seven_zip(&["l", "-slt", "-ba", "-sccUTF-8", "--", &arc]).await?;
        let listed = parse_list(&String::from_utf8_lossy(&list))?;
        let top = top_folder(&listed);
        let files: Vec<(PathBuf, u64)> = match &top {
            Some(t) => listed
                .into_iter()
                .filter_map(|(f, s)| Some((f.strip_prefix(t).ok()?.to_path_buf(), s)))
                .collect(),
            None => listed,
        };
        let launch = boot_file(&files).map(|f| dest.join(f)).ok_or_else(|| {
            Error::Setup(
                "this archive holds no PS3 disc (PS3_GAME folder) or .iso; .pkg games \
                     have to be installed in RPCS3"
                    .into(),
            )
        })?;
        let there = |root: &Path| {
            files
                .iter()
                .all(|(f, s)| std::fs::metadata(root.join(f)).is_ok_and(|m| m.len() == *s))
        };
        let size_bytes: u64 = files.iter().map(|(_, s)| s).sum();

        // Already unpacked when Romulus was stopped before it could note that.
        if !(dest.is_dir() && there(&dest)) {
            if dest.exists() {
                return Err(Error::Setup(format!(
                    "could not unpack the game: {} already exists",
                    dest.display()
                )));
            }
            let mut name = std::ffi::OsString::from(".");
            name.push(stem);
            name.push(".romulus-unpack");
            let tmp = dir.join(name);
            if tmp.exists() {
                // Cut short last time.
                std::fs::remove_dir_all(&tmp)?;
            }
            let free = fs4::available_space(dir)?;
            if !crate::install::fits(size_bytes, free) {
                return Err(Error::NoSpace {
                    need_mb: size_bytes.div_ceil(1 << 20),
                    free_mb: free / (1 << 20),
                });
            }
            tracing::info!("unpacking {} into {}", archive.display(), dest.display());
            let out = format!("-o{}", tmp.display());
            let done = seven_zip(&["x", "-y", "-bd", "-bso0", "-bsp0", &out, "--", &arc]).await;
            let from = top.map_or_else(|| tmp.clone(), |t| tmp.join(t));
            let done = done.and_then(|_| {
                if !there(&from) {
                    return Err(Error::Corrupt(arc.to_string()));
                }
                Ok(std::fs::rename(&from, &dest)?)
            });
            if tmp.exists() {
                let _ = std::fs::remove_dir_all(&tmp);
            }
            done?;
            tracing::info!("unpacked {}", archive.display());
        }
        let others = inst.files.iter().filter(|f| *f != archive).cloned();
        let in_system = dir == inst.system_dir;
        Ok(Installed {
            root: if in_system {
                dest.clone()
            } else {
                inst.root.clone()
            },
            launch,
            files: files
                .iter()
                .map(|(f, _)| dest.join(f))
                .chain(others)
                .collect(),
            size_bytes,
            ..inst.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ps3_archives_are_unpacked() {
        let sys = Path::new("/sd/roms/ps3");
        assert!(is_archive(sys, &sys.join("Persona 5 (USA).7z")));
        assert!(is_archive(sys, &sys.join("Game.ZIP")));
        assert!(!is_archive(sys, &sys.join("Game.iso")));
        assert!(!is_archive(
            Path::new("/sd/roms/psvita"),
            Path::new("/sd/roms/psvita/Game.zip")
        ));
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn reads_7zips_list() {
        use super::archive::{boot_file, parse_list, top_folder};
        // p7zip 17.04 (RetroDECK 0.10.10b).
        let list = "Path = Game (USA)\nSize = 0\nAttributes = D_ drwxr-xr-x\nCRC = \n\n\
                    Path = Game (USA)/PS3_DISC.SFB\nSize = 1536\nPacked Size = 12\nAttributes = A_ -rw-r--r--\n\n\
                    Path = Game (USA)/PS3_GAME/USRDIR/EBOOT.BIN\nSize = 6\nPacked Size = \nAttributes = A\n\n";
        let files = parse_list(list).unwrap();
        let eboot = PathBuf::from("Game (USA)/PS3_GAME/USRDIR/EBOOT.BIN");
        assert_eq!(files.len(), 2);
        assert_eq!(files[1], (eboot.clone(), 6));
        assert_eq!(top_folder(&files), Some("Game (USA)".into()));
        assert_eq!(boot_file(&files), Some(eboot.as_path()));

        let bare = [(PathBuf::from("PS3_GAME/USRDIR/EBOOT.BIN"), 1)];
        assert_eq!(top_folder(&bare), None);
        let iso = [(PathBuf::from("Game.iso"), 1)];
        assert_eq!(top_folder(&iso), None);
        assert_eq!(boot_file(&iso), Some(Path::new("Game.iso")));
        assert_eq!(boot_file(&[(PathBuf::from("Game.pkg"), 1)]), None);

        for bad in [
            "Path = ../x\nSize = 1\nAttributes = A\n",
            "Path = /etc/x\nSize = 1\nAttributes = A\n",
            "Path = x\nSize = 1\nAttributes = A_ lrwxrwxrwx\n",
        ] {
            assert!(parse_list(bad).is_err(), "{bad}");
        }
    }

    /// Needs RetroDECK and an archive with a disc dump: `PS3_ARCHIVE=<copy> cargo test
    /// -p launcher --all-features unpacks_with_retrodeck -- --ignored`.
    #[cfg(feature = "desktop")]
    #[tokio::test]
    #[ignore]
    async fn unpacks_with_retrodeck() {
        let archive = PathBuf::from(std::env::var("PS3_ARCHIVE").unwrap());
        let sys = archive.parent().unwrap().to_path_buf();
        let inst = crate::Installed {
            rom_id: 1,
            system_dir: sys.clone(),
            root: archive.clone(),
            launch: archive.clone(),
            files: vec![archive.clone()],
            size_bytes: 1,
            discs: vec![],
        };
        let new = unpack(&inst).await.unwrap();
        assert!(archive.is_file() && new.launch.is_file());
        assert_eq!(boot_target(&sys, &new.launch), Some(new.root.clone()));
        // Again, as after a stop in between: it takes what is there.
        assert_eq!(unpack(&inst).await.unwrap(), new);
        crate::remove(&new).unwrap();
        assert!(!new.root.exists() && archive.is_file());
        assert_eq!(std::fs::read_dir(&sys).unwrap().count(), 1);
    }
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
