//! Two displays (a Deck in Desktop Mode with a TV or monitor): the game on one, its second
//! screen or Romulus on the other.
//!
//! The windows are placed by a small script in KWin, the window manager of the Deck's
//! desktop (Plasma 6). Cemu and Azahar open a window for their second screen when a
//! setting says so; it is switched on for the game and put back afterwards.

use crate::env::host_command;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const SCRIPT: &str = include_str!("displays.kwin.js");
const PLUGIN: &str = "romulus-displays";
const BROWSE_PLUGIN: &str = "romulus-top-screen";
const CLOSE_PLUGIN: &str = "romulus-close";

/// What the KWin script is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// Romulus on both displays.
    Browsing,
    /// A game on one, its second screen or Romulus on the other.
    Game,
    /// A DS game, whose one window goes over both.
    SplitGame,
}

/// The KWin script; `swap` puts the game on the device's own screen instead.
pub fn script(what: Use, swap: bool, romulus_pid: u32) -> String {
    SCRIPT
        .replace("__SWAP__", &swap.to_string())
        .replace("__BROWSING__", &(what == Use::Browsing).to_string())
        .replace("__SPLIT__", &(what == Use::SplitGame).to_string())
        .replace("__PID__", &romulus_pid.to_string())
}

/// Is this the KDE desktop (not Gaming Mode)?
pub fn is_kde() -> bool {
    cfg!(target_os = "linux")
        && std::env::var("XDG_CURRENT_DESKTOP")
            .is_ok_and(|d| d.split(':').any(|d| d.eq_ignore_ascii_case("KDE")))
}

async fn kwin(path: &str, interface: &str, args: &[&str]) -> Result<String, String> {
    let mut c = tokio::process::Command::from(host_command("busctl"));
    c.args(["--user", "call", "org.kde.KWin", path, interface])
        .args(args)
        .stdin(std::process::Stdio::null());
    let out = tokio::time::timeout(std::time::Duration::from_secs(5), c.output())
        .await
        .map_err(|_| "KWin did not answer".to_string())?
        .map_err(|e| format!("could not run busctl: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

const SCRIPTING: (&str, &str) = ("/Scripting", "org.kde.kwin.Scripting");

/// Start placing windows. The script is written to `file`, which KWin reads.
pub async fn start(file: &Path, what: Use, swap: bool) -> Result<(), String> {
    let plugin = if what == Use::Browsing {
        BROWSE_PLUGIN
    } else {
        PLUGIN
    };
    load(file, &script(what, swap, std::process::id()), plugin).await
}

const CLOSE: &str = r#"// Closes the windows of the game Romulus started.
const GAMES = /retrodeck|retroarch|azahar|citra|cemu|dolphin-emu|pcsx2|duckstation|ppsspp|rpcs3|eden|lichii|melonds|xemu|vita3k|primehack|mame|^steam_app_(default|umu)|\.exe$/i
const all = workspace.windowList()
for (let i = 0; i < all.length; i++) {
  const w = all[i]
  if (w.pid !== __PID__ && w.normalWindow && GAMES.test(String(w.resourceClass))) w.closeWindow()
}
"#;

/// Ask the game's windows to close, like their close button.
pub async fn close_games(file: &Path) -> Result<(), String> {
    let js = CLOSE.replace("__PID__", &std::process::id().to_string());
    load(file, &js, CLOSE_PLUGIN).await?;
    // It has done its work once it has run.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    unload(CLOSE_PLUGIN).await;
    Ok(())
}

async fn load(file: &Path, script: &str, plugin: &str) -> Result<(), String> {
    std::fs::write(file, script).map_err(|e| e.to_string())?;
    // One left from before would keep the new one from loading.
    unload(plugin).await;
    let name = file.to_string_lossy();
    let reply = kwin(
        SCRIPTING.0,
        SCRIPTING.1,
        &["loadScript", "ss", &name, plugin],
    )
    .await?;
    // "i 3": the script's number, negative when it could not be loaded.
    if !reply
        .strip_prefix("i ")
        .and_then(|n| n.parse::<i64>().ok())
        .is_some_and(|n| n >= 0)
    {
        return Err(format!("KWin did not load the script ({reply})"));
    }
    // Not `run` on /Scripting/Script<number>: the number is how many scripts there are, so
    // after one was unloaded it can be another script's. This starts those not running yet.
    kwin(SCRIPTING.0, SCRIPTING.1, &["start"]).await.map(|_| ())
}

/// Stop placing a game's windows.
pub async fn stop() {
    unload(PLUGIN).await;
}

/// Stop placing Romulus' own windows.
pub async fn stop_browsing() {
    unload(BROWSE_PLUGIN).await;
}

async fn unload(plugin: &str) {
    let _ = kwin(SCRIPTING.0, SCRIPTING.1, &["unloadScript", "s", plugin]).await;
}

/// An emulator that can show its second screen in a window of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SecondWindow {
    Cemu,
    Azahar,
}

/// The text between `start` and `end`, as a range.
fn between(text: &str, start: &str, end: &str) -> Option<std::ops::Range<usize>> {
    let a = text.find(start)? + start.len();
    Some(a..a + text[a..].find(end)?)
}

impl SecondWindow {
    /// The settings that open the window: where each value is in `text`, and the value.
    fn settings(self) -> &'static [(&'static str, &'static str, &'static str)] {
        match self {
            SecondWindow::Cemu => &[
                ("<open_pad>", "</open_pad>", "true"),
                // Hides its menu bar on the TV, which KWin's full screen doesn't.
                ("<fullscreen>", "</fullscreen>", "true"),
            ],
            // 4: separate windows.
            SecondWindow::Azahar => &[
                ("\nlayout_option=", "\n", "4"),
                ("\nlayout_option\\default=", "\n", "false"),
            ],
        }
    }

    /// `text` with the window switched on, and the values it had. None when the settings
    /// aren't there or it is on already.
    fn switch_on(self, text: &str) -> Option<(String, Vec<String>)> {
        let new: Vec<String> = self.settings().iter().map(|s| s.2.to_string()).collect();
        let (out, old) = self.set(text, &new)?;
        (out != text).then_some((out, old))
    }

    fn set(self, text: &str, values: &[String]) -> Option<(String, Vec<String>)> {
        let mut out = text.to_string();
        let mut old = Vec::new();
        for ((start, end, _), v) in self.settings().iter().zip(values) {
            let at = between(&out, start, end)?;
            old.push(out[at.clone()].to_string());
            out.replace_range(at, v);
        }
        Some((out, old))
    }
}

/// What to put back after the game; kept in a file, so it also happens after a crash.
#[derive(Serialize, Deserialize)]
struct Changed {
    emulator: SecondWindow,
    settings: PathBuf,
    old: Vec<String>,
}

/// Make `emulator` open its second screen as a window. `note` remembers what it was.
pub fn open_second(emulator: SecondWindow, settings: &Path, note: &Path) -> std::io::Result<bool> {
    let text = std::fs::read_to_string(settings)?;
    let Some((new, old)) = emulator.switch_on(&text) else {
        // On already (the player's own choice), or the emulator has never run.
        return Ok(emulator
            .settings()
            .iter()
            .all(|(a, b, v)| between(&text, a, b).is_some_and(|r| &text[r] == *v)));
    };
    let changed = Changed {
        emulator,
        settings: settings.into(),
        old,
    };
    std::fs::write(note, serde_json::to_string(&changed)?)?;
    std::fs::write(settings, new)?;
    Ok(true)
}

/// Put the emulator's setting back as it was, if [`open_second`] changed it. Only that
/// value: the emulator saves its settings when it closes.
pub fn restore(note: &Path) -> std::io::Result<()> {
    let text = match std::fs::read_to_string(note) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if let Ok(c) = serde_json::from_str::<Changed>(&text) {
        let now = std::fs::read_to_string(&c.settings)?;
        if let Some((new, _)) = c.emulator.set(&now, &c.old) {
            std::fs::write(&c.settings, new)?;
        }
    }
    std::fs::remove_file(note)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_window_is_switched_on_and_back() {
        let t = tempfile::tempdir().unwrap();
        let (cfg, note) = (t.path().join("settings"), t.path().join("note.json"));
        for (emu, before, during) in [
            (
                SecondWindow::Cemu,
                "<fullscreen>false</fullscreen>\n<open_pad>false</open_pad>\n",
                "<fullscreen>true</fullscreen>\n<open_pad>true</open_pad>\n",
            ),
            (
                SecondWindow::Azahar,
                "[Layout]\nlayout_option=0\nlayout_option\\default=true\nportrait_layout_option=0\n",
                "[Layout]\nlayout_option=4\nlayout_option\\default=false\nportrait_layout_option=0\n",
            ),
        ] {
            std::fs::write(&cfg, before).unwrap();
            assert!(open_second(emu, &cfg, &note).unwrap());
            assert_eq!(std::fs::read_to_string(&cfg).unwrap(), during);
            // The emulator changes something else while it runs.
            std::fs::write(&cfg, format!("{during}volume=3\n")).unwrap();
            restore(&note).unwrap();
            let after = std::fs::read_to_string(&cfg).unwrap();
            assert_eq!(after, format!("{before}volume=3\n"));
            assert!(!note.exists());
            restore(&note).unwrap();
        }
    }

    #[test]
    fn the_players_own_choice_is_left_alone() {
        let t = tempfile::tempdir().unwrap();
        let (cfg, note) = (t.path().join("settings"), t.path().join("note.json"));
        std::fs::write(
            &cfg,
            "<fullscreen>true</fullscreen><open_pad>true</open_pad>",
        )
        .unwrap();
        assert!(open_second(SecondWindow::Cemu, &cfg, &note).unwrap());
        assert!(!note.exists());
        std::fs::write(&cfg, "<new/>").unwrap();
        assert!(!open_second(SecondWindow::Cemu, &cfg, &note).unwrap());
    }

    #[test]
    fn script_is_filled_in() {
        let s = script(Use::Game, true, 42);
        assert!(s.contains("SWAP = true") && s.contains("PID = 42") && !s.contains("__"));
        assert!(s.contains("SPLIT = false") && s.contains("BROWSING = false"));
        assert!(script(Use::SplitGame, false, 1).contains("SPLIT = true"));
        assert!(script(Use::Browsing, false, 1).contains("BROWSING = true"));
    }
}
