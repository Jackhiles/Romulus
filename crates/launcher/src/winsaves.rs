//! Backups of a Windows game's saves.
//!
//! Windows games save wherever they like, so there is no one save file to copy. What
//! counts as the save:
//! - everything in the Windows user's folders and `ProgramData`, without caches, logs and
//!   Wine's own files;
//! - files elsewhere on `C:` and in the game's own folder that changed after the game was
//!   installed (old games save beside their program, or in `C:\windows\<game>.ini`);
//! - `user.reg`, the user's half of the registry.
//!
//! A backup is made before and after playing, when something changed since the last one, in
//! `<backups>/<rom>/<time>-<reason>/{drive_c,game,user.reg}`. Nothing is ever deleted; a
//! file that is the same as in the last backup is a hard link to it, so it takes no room.

use crate::{Error, Result};
use md5::{Digest, Md5};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Bigger files are game data, not saves.
const MAX_FILE: u64 = 256 * 1024 * 1024;
/// Installers go on writing files for a while after the program itself.
const INSTALL_TIME: Duration = Duration::from_secs(10 * 60);
const C: &str = "drive_c";
const GAME: &str = "game";
const REGISTRY: &str = "user.reg";

/// Where a Windows game can have saves.
#[derive(Debug, Clone)]
pub struct WinGame {
    /// Its Wine prefix (holds `pfx`).
    pub prefix: PathBuf,
    /// The game's own folder among the ROMs; none for a game that is a single file.
    pub folder: Option<PathBuf>,
    /// The program that Play starts; its age says when the game was installed.
    pub exe: PathBuf,
}

/// What the last backup held (`<prefix>/romulus-saves.json`).
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Known {
    /// Every file outside the user's folders that ever counted as a save.
    tracked: BTreeSet<String>,
    /// The last backup's folder name, and its files with their hashes.
    label: String,
    files: BTreeMap<String, String>,
}

impl WinGame {
    fn known_path(&self) -> PathBuf {
        self.prefix.join("romulus-saves.json")
    }

    fn known(&self) -> Known {
        std::fs::read(self.known_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn remember(&self, k: &Known) -> Result<()> {
        std::fs::create_dir_all(&self.prefix)?;
        let json = serde_json::to_vec(k).map_err(|e| Error::Setup(e.to_string()))?;
        let tmp = self.prefix.join("romulus-saves.json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, self.known_path())?;
        Ok(())
    }

    /// Where a backup's file belongs. None for a name that isn't one of ours.
    fn place(&self, rel: &str) -> Option<PathBuf> {
        if rel == REGISTRY {
            return Some(self.prefix.join("pfx").join(REGISTRY));
        }
        let (top, rest) = rel.split_once('/')?;
        match top {
            C => Some(crate::proton::drive_c(&self.prefix).join(rest)),
            GAME => self.folder.as_ref().map(|f| f.join(rest)),
            _ => None,
        }
    }
}

fn is(name: &str, any: &[&str]) -> bool {
    any.iter().any(|x| name.eq_ignore_ascii_case(x))
}

/// Folders that never hold saves: caches, logs, and Windows' own.
fn junk_dir(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("cache")
        || is(
            &n,
            &[
                "temp",
                "tmp",
                "logs",
                "crashes",
                "crashdumps",
                "crashpad",
                "wine_gecko",
                "microsoft",
            ],
        )
}

fn junk_file(name: &str) -> bool {
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or_default();
    is(ext, &["exe", "dll", "log", "tmp", "dmp", "mdmp", "lnk"])
        || is(name, &["desktop.ini", "system.ini", "thumbs.db"])
}

/// Programs Wine puts in every prefix.
const WINE_PROGRAMS: &[&str] = &[
    "common files",
    "internet explorer",
    "windows media player",
    "windows nt",
];

/// Add the files under `dir` to `out`, named from `rel`. `wanted` picks by name and
/// modification time. Links are never followed: they can lead out of the prefix.
fn walk(
    dir: &Path,
    rel: &str,
    skip: &dyn Fn(&str, &str) -> bool,
    wanted: &dyn Fn(&str, SystemTime) -> bool,
    out: &mut BTreeMap<String, PathBuf>,
) {
    let mut stack = vec![(dir.to_path_buf(), rel.to_string())];
    while let Some((dir, rel)) = stack.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let child = format!("{rel}/{name}");
            let Ok(m) = std::fs::symlink_metadata(e.path()) else {
                continue;
            };
            if m.is_dir() {
                if !junk_dir(&name) && !skip(&rel, &name) {
                    stack.push((e.path(), child));
                }
            } else if m.is_file()
                && !junk_file(&name)
                && wanted(&child, m.modified().unwrap_or(SystemTime::UNIX_EPOCH))
            {
                if m.len() > MAX_FILE {
                    tracing::warn!("not backing up {child}: too big for a save");
                } else {
                    out.insert(child, e.path());
                }
            }
        }
    }
}

/// When the game was ready to play; what changed later can be a save. None if the file
/// system doesn't keep creation times.
fn installed_at(g: &WinGame) -> Option<SystemTime> {
    let meta = |p: &Path| std::fs::metadata(p).ok();
    let exe = meta(&g.exe)?.created().ok()?;
    let ready = if g.exe.starts_with(crate::proton::drive_c(&g.prefix)) {
        // Romulus notes the program right after its installer ends. Before 0.10.13 the
        // note had no time, but it was seldom written again.
        crate::proton::installed_time(&g.prefix)
            .or_else(|| meta(&g.prefix.join("romulus.json"))?.modified().ok())
    } else {
        // Any other game's prefix is made when it is first played.
        meta(&g.prefix.join("pfx")).and_then(|m| m.created().ok())
    };
    // The program is newer when the game was downloaded again since.
    Some(ready.filter(|t| *t >= exe).unwrap_or(exe + INSTALL_TIME))
}

/// The game's save files now. `started` is when play began, if it just ended.
fn collect(g: &WinGame, known: &Known, started: Option<SystemTime>) -> BTreeMap<String, PathBuf> {
    let mut out = BTreeMap::new();
    let c = crate::proton::drive_c(&g.prefix);
    walk(
        &c.join("users"),
        "drive_c/users",
        &|_, _| false,
        &|_, _| true,
        &mut out,
    );
    walk(
        &c.join("ProgramData"),
        "drive_c/ProgramData",
        &|_, _| false,
        &|_, _| true,
        &mut out,
    );

    // Elsewhere: what changed since the game was installed.
    let since = match (installed_at(g), started) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    let wanted =
        |rel: &str, t: SystemTime| known.tracked.contains(rel) || since.is_some_and(|s| t >= s);
    let skip = |rel: &str, name: &str| match rel {
        C => is(
            name,
            &["users", "ProgramData", "windows", "openxr", "vrclient"],
        ),
        _ => {
            rel.starts_with("drive_c/Program Files")
                && rel.matches('/').count() == 1
                && is(name, WINE_PROGRAMS)
        }
    };
    walk(&c, C, &skip, &wanted, &mut out);
    let ini =
        |rel: &str, t: SystemTime| rel.to_ascii_lowercase().ends_with(".ini") && wanted(rel, t);
    walk(
        &c.join("windows"),
        "drive_c/windows",
        &|_, _| true,
        &ini,
        &mut out,
    );
    if let Some(f) = &g.folder {
        walk(f, GAME, &|_, _| false, &wanted, &mut out);
    }
    let reg = g.prefix.join("pfx").join(REGISTRY);
    if reg.is_file() {
        out.insert(REGISTRY.into(), reg);
    }
    out
}

/// The hash that tells whether a file changed. Wine stamps registry keys with times
/// (`[key] 1234`, `#time=...`), which change without the values changing.
fn hash(rel: &str, path: &Path) -> std::io::Result<String> {
    let mut md5 = Md5::new();
    if rel == REGISTRY {
        for l in std::fs::read(path)?.split(|b| *b == b'\n') {
            if l.starts_with(b"#time=") {
                continue;
            }
            let end = match l.first() {
                Some(b'[') => l
                    .iter()
                    .rposition(|b| *b == b']')
                    .map_or(l.len(), |i| i + 1),
                _ => l.len(),
            };
            md5.update(&l[..end]);
            md5.update(b"\n");
        }
    } else {
        let mut f = std::fs::File::open(path)?;
        let mut buf = vec![0; 1 << 16];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            md5.update(&buf[..n]);
        }
    }
    Ok(hex::encode(md5.finalize()))
}

/// Copy a file with its modification time: games pick their newest save by it.
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::copy(from, to)?;
    if let Ok(t) = std::fs::metadata(from).and_then(|m| m.modified()) {
        // Best effort: some SD card file systems refuse.
        let _ = std::fs::File::options()
            .write(true)
            .open(to)
            .and_then(|f| f.set_modified(t));
    }
    Ok(())
}

/// Back the game's saves up into `<backups>/<label>`, when they changed since the last
/// backup. `backups` is this game's folder; `started` is when play began, if it just ended.
pub fn backup(
    g: &WinGame,
    backups: &Path,
    label: &str,
    started: Option<SystemTime>,
) -> Result<Option<PathBuf>> {
    let mut known = g.known();
    let files = collect(g, &known, started);
    let mut hashes = BTreeMap::new();
    for (rel, path) in &files {
        hashes.insert(rel.clone(), hash(rel, path)?);
    }
    let last = backups.join(&known.label);
    let have_last = !known.label.is_empty() && last.is_dir();
    if hashes.is_empty() || (have_last && hashes == known.files) {
        return Ok(None);
    }
    // Under a hidden name until it is complete, so a half-made backup is never offered.
    let dest = backups.join(label);
    let part = backups.join(format!(".{label}"));
    std::fs::create_dir_all(&part)?;
    for (rel, path) in &files {
        let to = part.join(rel);
        // The registry's hash ignores times, so a "same" one may differ: always copied.
        if have_last && rel != REGISTRY && known.files.get(rel) == hashes.get(rel) {
            if let Some(p) = to.parent() {
                std::fs::create_dir_all(p)?;
            }
            if std::fs::hard_link(last.join(rel), &to).is_ok() {
                continue;
            }
        }
        copy(path, &to)?;
    }
    std::fs::rename(&part, &dest)?;
    known.tracked.extend(files.keys().cloned());
    known.label = label.to_string();
    known.files = hashes;
    g.remember(&known)?;
    Ok(Some(dest))
}

/// Put a backup's files back. The game's current files are backed up first (as
/// `<now>-before-restore`); files the backup doesn't have stay as they are.
pub fn restore(g: &WinGame, from: &Path, backups: &Path, now: &str) -> Result<()> {
    let mut saved = BTreeMap::new();
    for top in [C, GAME] {
        let mut stack = vec![(from.join(top), top.to_string())];
        while let Some((dir, rel)) = stack.pop() {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let child = format!("{rel}/{}", e.file_name().to_string_lossy());
                if e.file_type()?.is_dir() {
                    stack.push((e.path(), child));
                } else {
                    saved.insert(child, e.path());
                }
            }
        }
    }
    if from.join(REGISTRY).is_file() {
        saved.insert(REGISTRY.into(), from.join(REGISTRY));
    }
    if saved.is_empty() {
        return Err(Error::Setup("this backup isn't of a Windows game".into()));
    }
    // Proton sets up a new prefix only when it finds none; don't leave it half of one.
    let needs_prefix = saved.keys().any(|r| !r.starts_with("game/"));
    if needs_prefix && !g.prefix.join("pfx").join(REGISTRY).is_file() {
        return Err(Error::Setup(
            "start the game once first, so that its Windows folders exist".into(),
        ));
    }
    let mut places = Vec::new();
    for (rel, path) in &saved {
        let to = g
            .place(rel)
            .ok_or_else(|| Error::Setup(format!("there is no place for {rel}")))?;
        places.push((path, to));
    }
    // Whatever is about to be replaced must be in the backup made now.
    let mut known = g.known();
    known.tracked.extend(saved.keys().cloned());
    g.remember(&known)?;
    backup(g, backups, &format!("{now}-before-restore"), None)?;
    for (path, to) in places {
        let mut tmp = to.clone().into_os_string();
        tmp.push(".romulus-tmp");
        let tmp = PathBuf::from(tmp);
        copy(path, &tmp)?;
        std::fs::rename(&tmp, &to)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
    fn age(p: &Path, secs: u64) {
        let t = SystemTime::now() - Duration::from_secs(secs);
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(t).unwrap();
    }
    fn text(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    /// A game with saves in all the places games use, and things that aren't saves.
    fn game(d: &Path) -> (WinGame, PathBuf, PathBuf) {
        let g = WinGame {
            prefix: d.join("proton/7"),
            folder: Some(d.join("windows/Game")),
            exe: d.join("windows/Game/game.exe"),
        };
        let c = crate::proton::drive_c(&g.prefix);
        for old in [
            d.join("windows/Game/game.exe"),
            d.join("windows/Game/data.pak"),
            c.join("Program Files/Game/readme.txt"),
        ] {
            put(&old, "x");
            age(&old, 3600);
        }
        put(&c.join("users/steamuser/Documents/Game/slot1.sav"), "one");
        put(&c.join("users/steamuser/AppData/Local/Temp/x.dat"), "junk");
        put(
            &c.join("users/steamuser/AppData/Local/ShaderCache/x"),
            "junk",
        );
        put(&c.join("Program Files/Game/PLAYER.DAT"), "p1");
        put(&c.join("Program Files/Windows NT/x.txt"), "wine");
        put(&c.join("windows/GAME.INI"), "ini");
        put(&c.join("windows/system32/x.ini"), "wine");
        put(&d.join("windows/Game/profile.bin"), "prof");
        put(
            &g.prefix.join("pfx/user.reg"),
            "WINE\n[Soft] 1\n#time=1\n\"a\"=\"b\"\n",
        );
        (g, c, d.join("backups/7"))
    }
    fn started() -> Option<SystemTime> {
        Some(SystemTime::now() - Duration::from_secs(60))
    }

    #[test]
    fn finds_saves_wherever_the_game_put_them() {
        let d = tempfile::tempdir().unwrap();
        let (g, _, _) = game(d.path());
        let names: Vec<_> = collect(&g, &Known::default(), started())
            .into_keys()
            .collect();
        assert_eq!(
            names,
            [
                "drive_c/Program Files/Game/PLAYER.DAT",
                "drive_c/users/steamuser/Documents/Game/slot1.sav",
                "drive_c/windows/GAME.INI",
                "game/profile.bin",
                "user.reg",
            ]
        );
    }

    /// Lists what a real game's backup would hold, changing nothing:
    /// `PREFIX=... EXE=... [FOLDER=...] cargo test -p launcher list_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn list_real() {
        let var = |k| std::env::var_os(k).map(PathBuf::from);
        let g = WinGame {
            prefix: var("PREFIX").unwrap(),
            folder: var("FOLDER"),
            exe: var("EXE").unwrap(),
        };
        for (rel, p) in collect(&g, &g.known(), None) {
            println!("{:>10}  {rel}", std::fs::metadata(p).unwrap().len());
        }
    }

    #[test]
    fn counts_saves_made_right_after_the_install() {
        let d = tempfile::tempdir().unwrap();
        let prefix = d.path().join("proton/7");
        let dir = crate::proton::drive_c(&prefix).join("KA/2G");
        let g = WinGame {
            exe: dir.join("2G.EXE"),
            folder: None,
            prefix,
        };
        put(&g.exe, "x");
        put(&dir.join("INSTALLED.LOG2"), "by the installer");
        let gap = || std::thread::sleep(Duration::from_millis(30));
        gap();
        crate::proton::remember_exe(&g.prefix, &g.exe).unwrap();
        gap();
        put(&dir.join("plyr9811.ini"), "progress");
        if installed_at(&g).is_none() {
            return; // no creation times here
        }
        let names: Vec<_> = collect(&g, &Known::default(), None).into_keys().collect();
        assert_eq!(names, ["drive_c/KA/2G/plyr9811.ini"]);
        // A later change of the game's settings keeps the time.
        crate::proton::set_screen_size(&g.prefix, Some("640x480")).unwrap();
        assert_eq!(collect(&g, &Known::default(), None).len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn never_follows_links_out_of_the_prefix() {
        let d = tempfile::tempdir().unwrap();
        let (g, c, _) = game(d.path());
        put(&d.path().join("home/private.txt"), "mine");
        std::os::unix::fs::symlink(d.path().join("home"), c.join("users/steamuser/Desktop"))
            .unwrap();
        let files = collect(&g, &Known::default(), started());
        assert!(!files.keys().any(|k| k.contains("private")));
    }

    #[test]
    fn backs_up_only_when_a_save_changed() {
        let d = tempfile::tempdir().unwrap();
        let (g, c, b) = game(d.path());
        let first = backup(&g, &b, "1-after-playing", started())
            .unwrap()
            .unwrap();
        assert_eq!(text(&first.join("game/profile.bin")), "prof");
        assert!(backup(&g, &b, "2-before-playing", None).unwrap().is_none());
        // Only the registry's times moved.
        put(
            &g.prefix.join("pfx/user.reg"),
            "WINE\n[Soft] 2\n#time=9\n\"a\"=\"b\"\n",
        );
        assert!(backup(&g, &b, "2-before-playing", None).unwrap().is_none());

        put(&c.join("users/steamuser/Documents/Game/slot1.sav"), "two");
        let second = backup(&g, &b, "3-after-playing", started())
            .unwrap()
            .unwrap();
        let slot = "drive_c/users/steamuser/Documents/Game/slot1.sav";
        assert_eq!(text(&first.join(slot)), "one");
        assert_eq!(text(&second.join(slot)), "two");
        // Unchanged files are still in it, and once a save, a file stays one.
        assert_eq!(text(&second.join("game/profile.bin")), "prof");
        age(&d.path().join("windows/Game/profile.bin"), 9999);
        put(&c.join("users/steamuser/Documents/Game/slot1.sav"), "three");
        let third = backup(&g, &b, "4-before-playing", None).unwrap().unwrap();
        assert_eq!(text(&third.join("game/profile.bin")), "prof");
        // A last backup that is gone doesn't count.
        std::fs::remove_dir_all(&third).unwrap();
        assert!(backup(&g, &b, "5-before-playing", None).unwrap().is_some());
    }

    #[test]
    fn restore_puts_files_back_and_keeps_the_current_ones() {
        let d = tempfile::tempdir().unwrap();
        let (g, c, b) = game(d.path());
        let first = backup(&g, &b, "1-after-playing", started())
            .unwrap()
            .unwrap();
        let slot = c.join("users/steamuser/Documents/Game/slot1.sav");
        let newer = c.join("users/steamuser/Documents/Game/slot2.sav");
        put(&slot, "two");
        put(&newer, "new slot");
        restore(&g, &first, &b, "2").unwrap();
        assert_eq!(text(&slot), "one");
        assert_eq!(text(&newer), "new slot");
        let kept = b.join("2-before-restore/drive_c/users/steamuser/Documents/Game");
        assert_eq!(text(&kept.join("slot1.sav")), "two");
        assert_eq!(text(&kept.join("slot2.sav")), "new slot");
        // Restoring never writes through into the backup (hard links).
        put(&slot, "four");
        assert_eq!(
            text(&first.join("drive_c/users/steamuser/Documents/Game/slot1.sav")),
            "one"
        );
    }

    #[test]
    fn restore_waits_for_a_prefix() {
        let d = tempfile::tempdir().unwrap();
        let (g, _, b) = game(d.path());
        let first = backup(&g, &b, "1-after-playing", started())
            .unwrap()
            .unwrap();
        let fresh = WinGame {
            prefix: d.path().join("proton/8"),
            ..g
        };
        assert!(restore(&fresh, &first, &b, "2").is_err());
        assert!(!fresh.prefix.join("pfx").exists());
        assert!(restore(&fresh, &d.path().join("nothing"), &b, "2").is_err());
    }
}
