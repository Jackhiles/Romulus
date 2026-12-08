//! Where Eden (Switch) keeps a game's save. See docs/DECK_FINDINGS.md, Switch.
//!
//! Eden (a yuzu fork) keeps a title's save in
//! `<save root>/user/save/0000000000000000/<user ID>/<title ID>/`, or in the newer
//! `<save root>/user/save/account/<user UUID>/<title ID>/0/` when that folder exists.
//! The save root is `save_directory`, else `nand_directory`, from `[Data%20Storage]` in
//! `qt-config.ini`, else `<data>/nand`. Users are listed in `profiles.dat` in the NAND.

use std::path::{Path, PathBuf};

const USER_SAVES: &str = "user/save/0000000000000000";
const ACCOUNT_SAVES: &str = "user/save/account";
const PROFILES: &str = "system/save/8000000000000010/su/avators/profiles.dat";

/// A Switch title ID: 16 hex digits (`0100ABCD12340000`).
pub fn valid_title_id(t: &str) -> bool {
    t.len() == 16 && t.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Eden's folders, read from its settings.
#[derive(Debug, Clone, PartialEq)]
pub struct EdenDirs {
    pub nand: PathBuf,
    pub save_root: PathBuf,
    /// `[System] current_user`, the profile slot games run as.
    pub current_user: usize,
}

fn setting(ini: &str, section: &str, key: &str) -> Option<String> {
    // Qt writes the group "Data Storage" as `[Data%20Storage]`.
    let v = crate::layout::ini_value(ini, section, key)
        .or_else(|| crate::layout::ini_value(ini, &section.replace(' ', "%20"), key))?;
    let v = v.trim_matches('"').to_string();
    (!v.is_empty()).then_some(v)
}

impl EdenDirs {
    /// From `qt-config.ini` (may be empty) and Eden's data folder.
    pub fn read(ini: &str, data: &Path) -> Self {
        let nand = setting(ini, "Data Storage", "nand_directory")
            .map(PathBuf::from)
            .unwrap_or_else(|| data.join("nand"));
        let save_root = setting(ini, "Data Storage", "save_directory")
            .map(PathBuf::from)
            .unwrap_or_else(|| nand.clone());
        let current_user = setting(ini, "System", "current_user")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        Self {
            nand,
            save_root,
            current_user,
        }
    }
}

/// The save folder name of profile slot `index` in `profiles.dat` (0x10 bytes of header,
/// then 0xC8-byte users starting with a 16-byte UUID). Eden formats the UUID as two
/// little-endian u64s, high half first.
pub fn profile_folder(profiles: &[u8], index: usize) -> Option<String> {
    let at = index.checked_mul(0xC8)?.checked_add(0x10)?;
    let uuid = profiles.get(at..at.checked_add(16)?)?;
    if uuid.iter().all(|&b| b == 0) {
        return None;
    }
    let lo = u64::from_le_bytes(uuid[..8].try_into().ok()?);
    let hi = u64::from_le_bytes(uuid[8..].try_into().ok()?);
    Some(format!("{hi:016X}{lo:016X}"))
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn newest(dirs: Vec<PathBuf>) -> Option<PathBuf> {
    dirs.into_iter()
        .max_by_key(|d| std::fs::metadata(d).and_then(|m| m.modified()).ok())
}

/// The folder holding `title`'s save. An existing one wins (the newer layout first, the
/// most recently changed if several users have one); otherwise the folder Eden would
/// create for its current user. Err says why there is none.
pub fn save_dir(dirs: &EdenDirs, title: &str) -> Result<PathBuf, String> {
    if !valid_title_id(title) {
        return Err(format!("{title:?} is not a Switch title ID"));
    }
    let title = title.to_ascii_uppercase();
    // Newer layout: the title ID with its low byte cleared.
    let id = u64::from_str_radix(&title, 16).map_err(|e| e.to_string())?;
    let masked = format!("{:016X}", id & !0xFF);
    let account = subdirs(&dirs.save_root.join(ACCOUNT_SAVES))
        .into_iter()
        .map(|u| u.join(&masked).join("0"))
        .filter(|d| d.is_dir())
        .collect();
    if let Some(d) = newest(account) {
        return Ok(d);
    }
    let users_dir = dirs.save_root.join(USER_SAVES);
    let users = subdirs(&users_dir);
    let existing = users
        .iter()
        .map(|u| u.join(&title))
        .filter(|d| d.is_dir())
        .collect();
    if let Some(d) = newest(existing) {
        return Ok(d);
    }
    let profile = std::fs::read(dirs.nand.join(PROFILES))
        .ok()
        .and_then(|p| profile_folder(&p, dirs.current_user));
    let user = match profile {
        Some(p) => users_dir.join(p),
        None if users.len() == 1 => users[0].clone(),
        None => {
            return Err(
                "Eden has no user profile yet; start any game in Eden once, then try again".into(),
            );
        }
    };
    Ok(user.join(title))
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = "[Data%20Storage]\nnand_directory\\default=false\nnand_directory=/sd/eden/nand/\nsave_directory\\default=true\nsave_directory=\n\n[System]\ncurrent_user\\default=false\ncurrent_user=1\n";

    fn profiles(uuids: &[[u8; 16]]) -> Vec<u8> {
        let mut b = vec![0u8; 0x650];
        for (i, u) in uuids.iter().enumerate() {
            let at = 0x10 + i * 0xC8;
            b[at..at + 16].copy_from_slice(u);
        }
        b
    }

    #[test]
    fn reads_eden_settings() {
        let d = EdenDirs::read(INI, Path::new("/home/deck/.local/share/eden"));
        assert_eq!(d.nand, PathBuf::from("/sd/eden/nand/"));
        assert_eq!(d.save_root, PathBuf::from("/sd/eden/nand/"));
        assert_eq!(d.current_user, 1);
        let d = EdenDirs::read("", Path::new("/data/eden"));
        assert_eq!(d.nand, PathBuf::from("/data/eden/nand"));
        assert_eq!(d.save_root, d.nand);
        assert_eq!(d.current_user, 0);
        let d = EdenDirs::read(
            "[Data%20Storage]\nsave_directory=\"/sd/saves/switch\"\n",
            Path::new("/data/eden"),
        );
        assert_eq!(d.save_root, PathBuf::from("/sd/saves/switch"));
    }

    #[test]
    fn profile_folders_are_two_little_endian_halves() {
        let mut u = [0u8; 16];
        for (i, b) in u.iter_mut().enumerate() {
            *b = i as u8 + 1;
        }
        let p = profiles(&[u]);
        assert_eq!(
            profile_folder(&p, 0).as_deref(),
            Some("100F0E0D0C0B0A090807060504030201")
        );
        assert_eq!(profile_folder(&p, 1), None);
        assert_eq!(profile_folder(&p[..0x18], 0), None);
        assert_eq!(profile_folder(&p, usize::MAX), None);
    }

    #[test]
    fn finds_or_plans_the_titles_save_folder() {
        let d = tempfile::tempdir().unwrap();
        let dirs = EdenDirs {
            nand: d.path().join("nand"),
            save_root: d.path().join("nand"),
            current_user: 0,
        };
        let title = "0100F2C0115B6000";
        // No profile and no user folder: nowhere to put it.
        assert!(save_dir(&dirs, title).is_err());
        assert!(save_dir(&dirs, "../../etc").is_err());
        // A profile: the folder Eden would make for it.
        let profiles_path = dirs.nand.join(PROFILES);
        std::fs::create_dir_all(profiles_path.parent().unwrap()).unwrap();
        std::fs::write(&profiles_path, profiles(&[[0xAB; 16]])).unwrap();
        let user = dirs
            .save_root
            .join(USER_SAVES)
            .join("ABABABABABABABABABABABABABABABAB");
        assert_eq!(save_dir(&dirs, title).unwrap(), user.join(title));
        // An existing save (another user's) wins, lowercase IDs included.
        let other = dirs
            .save_root
            .join(USER_SAVES)
            .join("00000000000000010000000000000002");
        std::fs::create_dir_all(other.join(title)).unwrap();
        assert_eq!(
            save_dir(&dirs, &title.to_lowercase()).unwrap(),
            other.join(title)
        );
        // The newer account layout wins over the old one.
        let account = dirs
            .save_root
            .join(ACCOUNT_SAVES)
            .join("abababababababababababababababab")
            .join("0100F2C0115B6000/0");
        std::fs::create_dir_all(&account).unwrap();
        assert_eq!(save_dir(&dirs, title).unwrap(), account);
    }

    #[test]
    fn single_user_folder_is_used_without_profiles() {
        let d = tempfile::tempdir().unwrap();
        let dirs = EdenDirs {
            nand: d.path().join("nand"),
            save_root: d.path().join("saves"),
            current_user: 0,
        };
        let user = dirs
            .save_root
            .join(USER_SAVES)
            .join("11112222333344445555666677778888");
        std::fs::create_dir_all(&user).unwrap();
        assert_eq!(
            save_dir(&dirs, "01007EF00011E000").unwrap(),
            user.join("01007EF00011E000")
        );
    }
}
