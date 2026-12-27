//! RomM platform → RetroDECK system folder.
//!
//! RetroDECK uses ES-DE's folder names. Most RomM slugs are the same; this table covers
//! the ones that differ. A folder is only returned if it exists, because RetroDECK works
//! out the system (and emulator) from the folder a game is in.

use std::path::Path;

/// RomM slug → RetroDECK folder, where they differ.
const ALIASES: &[(&str, &str)] = &[
    ("dc", "dreamcast"),
    ("ngc", "gc"),
    ("3ds", "n3ds"),
    ("sms", "mastersystem"),
    ("sega32", "sega32x"),
    ("tg16", "pcengine"),
    ("turbografx-cd", "pcenginecd"),
    ("neo-geo-pocket", "ngp"),
    ("neo-geo-pocket-color", "ngpc"),
    ("neogeoaes", "neogeo"),
    ("neogeomvs", "neogeo"),
    ("neo-geo-cd", "neogeocd"),
    ("atari-jaguar", "atarijaguar"),
    ("lynx", "atarilynx"),
    ("jaguar", "atarijaguar"),
    ("win3x", "windows3x"),
    // RomM 5.5 splits arcade by emulator family; the others (mame, fbneo, naomi, ...)
    // already match ES-DE folder names.
    ("mame-advmame", "mame"),
];

/// Folder names a platform may use, preferred first. Only safe single names.
fn candidates<'a>(fs_slug: &'a str, slug: &'a str) -> impl Iterator<Item = &'a str> {
    ALIASES
        .iter()
        .filter(move |(from, _)| *from == fs_slug || *from == slug)
        .map(|(_, to)| *to)
        .chain([fs_slug, slug])
        .filter(|c| !c.is_empty() && !c.contains(['/', '\\']) && *c != "." && *c != "..")
}

/// The RetroDECK folder name for a platform, if one exists under `roms`.
pub fn folder_for(roms: &Path, fs_slug: &str, slug: &str) -> Option<String> {
    candidates(fs_slug, slug)
        .find(|c| roms.join(c).is_dir())
        .map(str::to_string)
}

/// The ES-DE folder name for a platform, for making the folder where none exists yet
/// (Android, where the ROMs folder starts empty).
pub fn folder_name(fs_slug: &str, slug: &str) -> Option<String> {
    candidates(fs_slug, slug).next().map(str::to_string)
}

/// The first of a platform's folder names that `ok` accepts.
pub fn folder_where(fs_slug: &str, slug: &str, ok: impl Fn(&str) -> bool) -> Option<String> {
    candidates(fs_slug, slug)
        .find(|c| ok(c))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_aliases_and_identity_only_when_the_folder_exists() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["dreamcast", "gc", "psx"] {
            std::fs::create_dir(dir.path().join(f)).unwrap();
        }
        assert_eq!(
            folder_for(dir.path(), "dc", "dc").as_deref(),
            Some("dreamcast")
        );
        assert_eq!(folder_for(dir.path(), "ngc", "ngc").as_deref(), Some("gc"));
        assert_eq!(folder_for(dir.path(), "psx", "psx").as_deref(), Some("psx"));
        assert_eq!(folder_for(dir.path(), "win", "win"), None);
        assert_eq!(folder_for(dir.path(), "..", ".."), None);
    }

    #[test]
    fn folder_name_prefers_es_de_names() {
        assert_eq!(folder_name("dc", "dc").as_deref(), Some("dreamcast"));
        assert_eq!(folder_name("snes", "snes").as_deref(), Some("snes"));
        assert_eq!(folder_name("", "gba").as_deref(), Some("gba"));
        assert_eq!(folder_name("..", "a/b"), None);
    }
}
