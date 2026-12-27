//! The controller in Desktop Mode. Steam passes it on as a gamepad only while it thinks its
//! game has the focus, and otherwise plays keyboard and mouse. It can't tell for Wayland
//! windows or for emulators in a Flatpak, so those got no controller at all; Steam can be
//! told instead.

use crate::env::host_command;

/// Steam's own app id for its Desktop Mode layout.
const DESKTOP: u32 = 413_080;

/// The app Steam started this process as, from its `SteamAppId`.
pub fn app_id(var: Option<&str>) -> Option<u32> {
    var?.trim().parse().ok().filter(|n| *n != 0)
}

/// Shell command that makes Steam use the layout of `app`, or go back to choosing by itself.
fn command(app: Option<u32>) -> String {
    let url = |id: u32| format!("steam steam://forceinputappid/{id} >/dev/null 2>&1");
    match app {
        Some(id) => url(id),
        // 0 alone only works from the next change of focus on.
        // Steam may be ending Romulus and all it started: this still has to finish.
        None => format!("trap '' TERM; {}; sleep 1; {}", url(DESKTOP), url(0)),
    }
}

/// Use the gamepad layout of `app`; `None` gives the choice back to Steam. Runs apart from
/// Romulus, so that it is also done when Romulus is closing.
pub fn set(app: Option<u32>) -> std::io::Result<()> {
    host_command("setsid")
        .args(["-f", "env", "-u", "LD_PRELOAD", "sh", "-c", &command(app)])
        .stdin(std::process::Stdio::null())
        .status()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        assert_eq!(app_id(Some("3786571840")), Some(3_786_571_840));
        for none in [None, Some(""), Some("0"), Some("x")] {
            assert_eq!(app_id(none), None);
        }
    }

    #[test]
    fn going_back_ends_the_force() {
        assert!(command(Some(7)).contains("forceinputappid/7 "));
        let back = command(None);
        let (desktop, zero) = (
            back.find("forceinputappid/413080 "),
            back.find("forceinputappid/0 "),
        );
        assert!(desktop.is_some() && desktop < zero);
    }
}
