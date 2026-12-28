//! A Wii game's channel from its disc image, with RetroDECK's Dolphin: images are compressed
//! and encrypted in many ways, and it reads them all.

use crate::retrodeck::FLATPAK_ID;
use crate::{Error, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

const IMAGES: &[&str] = &["rvz", "wbfs", "iso", "gcz", "ciso", "wia"];

/// Is `game`, in the folder of `system`, a Wii disc? By the names only.
pub fn is_disc(system: &Path, game: &Path) -> bool {
    system.file_name().is_some_and(|n| n == "wii")
        && game
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| IMAGES.contains(&e.to_ascii_lowercase().as_str()))
}

/// Outside of RetroDECK's own start script the tool doesn't find its libraries by itself.
const SCRIPT: &str = r#"c=/app/retrodeck/components; l=$c/shared-libs
export LD_LIBRARY_PATH="$l:$(printf '%s:' "$l"/org.*.Platform/*)"
exec "$c/dolphin/bin/dolphin-tool" extract -i "$1" -o "$2" -s opening.bnr"#;

/// Write the disc's `opening.bnr` to `to`. Takes a quarter of a second on a Deck.
pub async fn opening(game: &Path, to: &Path) -> Result<()> {
    // Unpacked next to it: RetroDECK has its own /tmp.
    let temp = to.with_extension("unpacking");
    std::fs::create_dir_all(&temp)?;
    let done = unpack(game, &temp).await.and_then(|found| {
        std::fs::rename(found, to)?;
        Ok(())
    });
    let _ = std::fs::remove_dir_all(&temp);
    done
}

async fn unpack(game: &Path, temp: &Path) -> Result<PathBuf> {
    let mut cmd = crate::env::host_command("flatpak");
    cmd.args(["run", "--die-with-parent", "--command=bash", FLATPAK_ID])
        .args(["-c", SCRIPT, "bash"])
        .args([game, temp]);
    let run = tokio::process::Command::from(cmd)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(Duration::from_secs(20), run)
        .await
        .map_err(|_| Error::Launch("Dolphin's tool took too long".into()))?
        .map_err(|e| Error::Launch(e.to_string()))?;
    find(temp).ok_or_else(|| {
        let text = String::from_utf8_lossy(&out.stderr);
        Error::Launch(text.trim().chars().take(300).collect())
    })
}

/// `<partition>/files/opening.bnr`, or without the first folder.
fn find(dir: &Path) -> Option<PathBuf> {
    let inside = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path());
    std::iter::once(dir.to_path_buf())
        .chain(inside)
        .map(|d| d.join("files/opening.bnr"))
        .find(|f| f.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_wii_discs() {
        let is = |s: &str, g: &str| is_disc(Path::new(s), Path::new(g));
        assert!(is("/roms/wii", "/roms/wii/a/New Mario.RVZ"));
        assert!(!is("/roms/gc", "/roms/gc/Luigi.rvz"));
        assert!(!is("/roms/wii", "/roms/wii/channel.wad"));
    }

    #[test]
    fn finds_what_was_unpacked() {
        let dir = tempfile::tempdir().unwrap();
        assert!(find(dir.path()).is_none());
        let files = dir.path().join("DATA/files");
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join("opening.bnr"), "x").unwrap();
        assert!(find(dir.path()).is_some());
    }
}
