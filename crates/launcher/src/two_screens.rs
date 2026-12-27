//! "Play on two screens" from Gaming Mode. gamescope, which draws Gaming Mode, drives one
//! display only, so the Deck is switched to Desktop Mode, where Romulus starts by itself,
//! plays the game over both displays (see [`crate::displays`]) and switches back.
//!
//! In Desktop Mode Steam only gives a controller to what it started, so Romulus is started
//! through its own Steam shortcut there.

use crate::env::host_command;
use std::path::Path;

/// SteamOS' older command for switching, still there on newer versions. For `plasma` those
/// start the X11 desktop, and `gamescope` also changes the default login mode, so
/// `steamosctl` goes first: it uses the player's own kind of desktop.
const SWITCH: &str = "steamos-session-select";
const TO_DESKTOP: &str = "steamosctl switch-to-desktop-mode || exec steamos-session-select plasma";
const TO_GAMING_MODE: &str =
    "steamosctl switch-to-game-mode || exec steamos-session-select gamescope";
const AUTOSTART: &str = "$HOME/.config/autostart/romulus-two-screens.desktop";

/// `s` as one word for a shell.
fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// The id in `steam://rungameid/` for a shortcut, from Steam's `SteamGameId` (a shortcut's
/// app id is the upper half).
pub fn game_id(var: &str) -> Option<u64> {
    let n: u64 = var.trim().parse().ok().filter(|n| *n != 0)?;
    Some(if n <= u64::from(u32::MAX) {
        (n << 32) | 0x0200_0000
    } else {
        n
    })
}

/// Connected displays, from `/sys/class/drm`.
pub fn connected(drm: &Path) -> usize {
    std::fs::read_dir(drm)
        .map(|d| {
            d.flatten()
                .filter(|e| {
                    std::fs::read_to_string(e.path().join("status"))
                        .is_ok_and(|s| s.trim() == "connected")
                })
                .count()
        })
        .unwrap_or(0)
}

/// What Desktop Mode runs once after logging in. `job` is the file that says what to play;
/// Romulus removes it when it has started. `direct`: the command that starts Romulus,
/// used when Steam doesn't.
pub fn start_script(job: &Path, steam_id: Option<u64>, direct: &str) -> String {
    let job = quoted(&job.to_string_lossy());
    let steam = steam_id.map_or(String::new(), |id| {
        format!(
            "steam steam://rungameid/{id} >/dev/null 2>&1 &\n\
             i=0\n\
             while [ $i -lt 90 ]; do\n  \
               [ -e {job} ] || exit 0\n  \
               sleep 1\n  \
               i=$((i + 1))\n\
             done\n"
        )
    });
    format!(
        "#!/bin/sh\n\
         # Written by Romulus for \"Play on two screens\"; runs once.\n\
         rm -f \"{AUTOSTART}\"\n\
         # Left from another day: not wanted any more.\n\
         [ -n \"$(find {job} -mmin -10 2>/dev/null)\" ] || exit 0\n\
         {steam}exec {direct}\n"
    )
}

async fn host(program: &str, args: &[&str]) -> Result<(), String> {
    let mut c = tokio::process::Command::from(host_command(program));
    c.args(args).stdin(std::process::Stdio::null());
    let out = c
        .output()
        .await
        .map_err(|e| format!("could not run {program}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Can this system switch modes?
pub async fn can_switch() -> bool {
    cfg!(target_os = "linux")
        && host("sh", &["-c", &format!("command -v {SWITCH}")])
            .await
            .is_ok()
}

/// Make Desktop Mode run `script` (a file) once after logging in.
pub async fn set_autostart(script: &Path) -> Result<(), String> {
    // The Exec key: a double-quoted word, with these characters escaped.
    let path = script.to_string_lossy();
    if path.contains(['"', '`', '$', '\\', '%', '\n']) {
        return Err(format!("unexpected folder name: {path}"));
    }
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Romulus: play on two screens\nExec=/bin/sh \"{path}\"\n"
    );
    let write = format!(
        "mkdir -p \"$HOME/.config/autostart\" && printf %s {} > \"{AUTOSTART}\"",
        quoted(&entry)
    );
    host("sh", &["-c", &write]).await
}

pub async fn clear_autostart() -> Result<(), String> {
    host("sh", &["-c", &format!("rm -f \"{AUTOSTART}\"")]).await
}

/// Switch to the other mode, which ends everything that is running, Romulus included. It
/// runs apart from Romulus, so that it can finish.
async fn switch(command: &str) -> Result<(), String> {
    host(
        "setsid",
        &["-f", "env", "-u", "LD_PRELOAD", "sh", "-c", command],
    )
    .await
}

pub async fn to_desktop() -> Result<(), String> {
    switch(TO_DESKTOP).await
}

pub async fn to_gaming_mode() -> Result<(), String> {
    switch(TO_GAMING_MODE).await
}

/// Log out of the desktop, as SteamOS' "Return to Gaming Mode" icon does.
pub async fn log_out() -> Result<(), String> {
    host(
        "busctl",
        &[
            "--user",
            "call",
            "org.kde.Shutdown",
            "/Shutdown",
            "org.kde.Shutdown",
            "logout",
        ],
    )
    .await
}

/// End RetroDECK, when its game didn't close when asked to.
pub async fn end_retrodeck() -> Result<(), String> {
    host("flatpak", &["kill", crate::retrodeck::FLATPAK_ID]).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_ids() {
        assert_eq!(game_id("16263201196833079296"), Some(16263201196833079296));
        assert_eq!(
            game_id("3786571840"),
            Some((3786571840 << 32) | 0x0200_0000)
        );
        assert_eq!(game_id("0"), None);
        assert_eq!(game_id("x"), None);
    }

    #[test]
    fn counts_connected_displays() {
        let t = tempfile::tempdir().unwrap();
        for (n, s) in [
            ("card0-eDP-1", "connected\n"),
            ("card0-DP-1", "disconnected\n"),
        ] {
            std::fs::create_dir(t.path().join(n)).unwrap();
            std::fs::write(t.path().join(n).join("status"), s).unwrap();
        }
        std::fs::create_dir(t.path().join("card0")).unwrap();
        assert_eq!(connected(t.path()), 1);
        assert_eq!(connected(&t.path().join("none")), 0);
    }

    /// Runs the script with stand-ins for Steam and Romulus.
    #[cfg(target_os = "linux")]
    #[test]
    fn script_starts_romulus_once_and_only_when_wanted() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().join("it's home");
        let auto = home.join(".config/autostart/romulus-two-screens.desktop");
        std::fs::create_dir_all(auto.parent().unwrap()).unwrap();
        let bin = t.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        let (job, log) = (home.join("job.json"), t.path().join("log"));
        let steam = bin.join("steam");
        // Steam starts Romulus, which takes the job.
        std::fs::write(
            &steam,
            format!(
                "#!/bin/sh\necho \"steam $1\" >> '{}'\nrm -f \"$HOME/job.json\"\n",
                log.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&steam, std::fs::Permissions::from_mode(0o755)).unwrap();
        let run = |id: Option<u64>| {
            std::fs::write(&auto, "").unwrap();
            let _ = std::fs::remove_file(&log);
            let direct = format!("sh -c 'echo direct >> {}'", log.display());
            let ok = std::process::Command::new("sh")
                .args(["-c", &start_script(&job, id, &direct)])
                .env("HOME", &home)
                .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
                .status()
                .unwrap()
                .success();
            assert!(ok && !auto.exists());
            std::fs::read_to_string(&log).unwrap_or_default()
        };
        assert_eq!(run(Some(7)), "", "no job");
        std::fs::write(&job, "").unwrap();
        assert_eq!(run(Some(7)), "steam steam://rungameid/7\n");
        std::fs::write(&job, "").unwrap();
        assert_eq!(run(None), "direct\n");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::open(&job)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert_eq!(run(None), "", "an old job");
    }
}
