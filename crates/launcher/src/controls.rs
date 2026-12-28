//! Controls for a running game, for the touch panel on a second display.
//!
//! RetroDECK gives its emulators the same keyboard shortcuts (Ctrl+S saves a state, …), so
//! a keyboard made with uinput can press them. Pausing doesn't need the emulator at all:
//! its processes are stopped and continued, as Decky's pause plugin does.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    SaveState,
    LoadState,
    /// The emulator's own menu.
    Menu,
    /// Fast forward, on or off.
    Speed,
    Screenshot,
}

impl Control {
    pub const ALL: [Control; 5] = [
        Control::SaveState,
        Control::LoadState,
        Control::Speed,
        Control::Menu,
        Control::Screenshot,
    ];
}

// Key codes from linux/input-event-codes.h.
const P: u16 = 25;
const T: u16 = 20;
const A: u16 = 30;
const S: u16 = 31;
const Z: u16 = 44;
const X: u16 = 45;
const M: u16 = 50;
#[cfg(target_os = "linux")]
const CTRL: u16 = 29;

/// The key that does this together with Ctrl in RetroDECK's setup of `emulator` (its name
/// on RomM, e.g. "retroarch-snes9x"). None: it can't.
pub fn key(emulator: &str, control: Control) -> Option<u16> {
    use Control::*;
    let family = emulator.split('-').next().unwrap_or_default();
    Some(match (family, control) {
        ("retroarch" | "dolphin" | "primehack" | "pcsx2" | "duckstation" | "ppsspp", SaveState) => {
            S
        }
        ("retroarch" | "dolphin" | "primehack" | "pcsx2" | "duckstation" | "ppsspp", LoadState) => {
            A
        }
        ("retroarch" | "dolphin" | "primehack" | "pcsx2" | "duckstation", Screenshot) => X,
        ("retroarch" | "pcsx2" | "duckstation", Menu) => M,
        ("ppsspp", Menu) => P,
        ("pcsx2", Speed) => Z,
        ("duckstation", Speed) => T,
        _ => return None,
    })
}

/// A process as `/proc/<pid>/stat` tells: its id, name and parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: i32,
    pub name: String,
    pub parent: i32,
}

/// Read a line of `/proc/<pid>/stat`. The name is in brackets and can hold any character.
pub fn parse_stat(line: &str) -> Option<Process> {
    let (pid, rest) = line.split_once(" (")?;
    let (name, rest) = rest.rsplit_once(") ")?;
    Some(Process {
        pid: pid.trim().parse().ok()?,
        name: name.to_string(),
        parent: rest.split(' ').nth(1)?.parse().ok()?,
    })
}

/// Everything Romulus (`root`) started for the game: all below it but its own web view.
pub fn game_processes(all: &[Process], root: i32) -> Vec<i32> {
    let mut found = Vec::new();
    let mut look = vec![root];
    while let Some(parent) = look.pop() {
        for p in all.iter().filter(|p| p.parent == parent) {
            if parent == root && p.name.starts_with("WebKit") {
                continue;
            }
            found.push(p.pid);
            look.push(p.pid);
        }
    }
    found
}

/// The volume `wpctl get-volume` prints ("Volume: 0.62 [MUTED]"), 0-100.
pub fn parse_volume(text: &str) -> Option<u8> {
    let v: f32 = text.split_whitespace().nth(1)?.parse().ok()?;
    if text.contains("MUTED") {
        return Some(0);
    }
    Some((v * 100.0).round().clamp(0.0, 100.0) as u8)
}

#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use std::os::fd::AsRawFd;
    use std::time::Duration;

    const EV_SYN: u16 = 0;
    const EV_KEY: u16 = 1;
    // From linux/uinput.h.
    const UI_SET_EVBIT: libc::c_ulong = 0x4004_5564;
    const UI_SET_KEYBIT: libc::c_ulong = 0x4004_5565;
    const UI_DEV_CREATE: libc::c_ulong = 0x5501;

    /// A keyboard that isn't there. Gone when dropped. The desktop needs a moment to
    /// notice a new one, so it is made when the game starts.
    pub struct Keyboard(File);

    impl Keyboard {
        pub fn new() -> std::io::Result<Self> {
            let f = File::options().write(true).open("/dev/uinput")?;
            let set = |request, value: libc::c_int| {
                // SAFETY: the file is open, and these requests take a plain number.
                match unsafe { libc::ioctl(f.as_raw_fd(), request as _, value) } {
                    r if r < 0 => Err(std::io::Error::last_os_error()),
                    _ => Ok(()),
                }
            };
            set(UI_SET_EVBIT, EV_KEY.into())?;
            // All the usual keys: with a few only, it isn't taken for a keyboard.
            for k in 1..=120 {
                set(UI_SET_KEYBIT, k)?;
            }
            // struct uinput_user_dev: name[80], id (bus, vendor, product, version),
            // ff_effects_max, then four arrays of 64 for axes.
            let mut dev = vec![0u8; 80 + 8 + 4 + 4 * 64 * 4];
            let name = b"Romulus game controls";
            dev[..name.len()].copy_from_slice(name);
            dev[80..82].copy_from_slice(&6u16.to_ne_bytes()); // BUS_VIRTUAL
            (&f).write_all(&dev)?;
            set(UI_DEV_CREATE, 0)?;
            Ok(Self(f))
        }

        fn send(&self, kind: u16, code: u16, value: i32) -> std::io::Result<()> {
            // struct input_event; the kernel fills in the time.
            let mut e = vec![0u8; std::mem::size_of::<libc::timeval>()];
            e.extend(kind.to_ne_bytes());
            e.extend(code.to_ne_bytes());
            e.extend(value.to_ne_bytes());
            (&self.0).write_all(&e)
        }

        fn key(&self, code: u16, down: bool) -> std::io::Result<()> {
            self.send(EV_KEY, code, down.into())?;
            self.send(EV_SYN, 0, 0)
        }

        /// Press Ctrl and `key`, long enough for emulators that look once per frame.
        pub fn with_ctrl(&self, key: u16) -> std::io::Result<()> {
            let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
            self.key(CTRL, true)?;
            wait(60);
            let pressed = self.key(key, true);
            wait(120);
            let released = self.key(key, false);
            wait(30);
            self.key(CTRL, false)?;
            pressed.and(released)
        }
    }

    fn processes() -> Vec<Process> {
        let Ok(dir) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        dir.flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .bytes()
                    .all(|b| b.is_ascii_digit())
            })
            .filter_map(|e| std::fs::read_to_string(e.path().join("stat")).ok())
            .filter_map(|s| parse_stat(&s))
            .collect()
    }

    /// Stop (or continue) everything started for the game. How many processes that were.
    pub fn freeze(stop: bool) -> usize {
        let signal = if stop { libc::SIGSTOP } else { libc::SIGCONT };
        game_processes(&processes(), std::process::id() as i32)
            .into_iter()
            // SAFETY: only sends a signal to a process below this one.
            .filter(|pid| unsafe { libc::kill(*pid, signal) } == 0)
            .count()
    }

    const SINK: &str = "@DEFAULT_AUDIO_SINK@";

    async fn wpctl(args: &[&str]) -> Result<String, String> {
        let mut c = tokio::process::Command::from(crate::env::host_command("wpctl"));
        let out = c
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .await
            .map_err(|e| format!("could not run wpctl: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }

    /// The system's volume, 0-100.
    pub async fn volume() -> Option<u8> {
        parse_volume(&wpctl(&["get-volume", SINK]).await.ok()?)
    }

    pub async fn set_volume(percent: u8) -> Result<(), String> {
        let v = format!("{:.2}", f32::from(percent.min(100)) / 100.0);
        wpctl(&["set-volume", SINK, &v]).await?;
        wpctl(&["set-mute", SINK, "0"]).await.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_by_emulator() {
        assert_eq!(key("retroarch-snes9x", Control::SaveState), Some(S));
        assert_eq!(key("dolphin", Control::LoadState), Some(A));
        assert_eq!(key("dolphin", Control::Menu), None);
        assert_eq!(key("duckstation", Control::Speed), Some(T));
        for c in Control::ALL {
            assert_eq!(key("rpcs3", c), None);
            assert_eq!(key("", c), None);
        }
    }

    #[test]
    fn stat_lines() {
        assert_eq!(
            parse_stat("6397 (dolphin (emu) x) S 6300 6397 0"),
            Some(Process {
                pid: 6397,
                name: "dolphin (emu) x".into(),
                parent: 6300
            })
        );
        assert_eq!(parse_stat(""), None);
    }

    #[test]
    fn finds_the_games_processes_only() {
        let p = |pid, name: &str, parent| Process {
            pid,
            name: name.into(),
            parent,
        };
        let all = [
            p(1, "init", 0),
            p(10, "romulus", 1),
            p(11, "WebKitWebProces", 10),
            p(12, "child", 11),
            p(20, "bwrap", 10),
            p(21, "bwrap", 20),
            p(22, "dolphin-emu", 21),
            p(30, "firefox", 1),
        ];
        let mut found = game_processes(&all, 10);
        found.sort_unstable();
        assert_eq!(found, [20, 21, 22]);
    }

    #[test]
    fn volumes() {
        assert_eq!(parse_volume("Volume: 0.62\n"), Some(62));
        assert_eq!(parse_volume("Volume: 1.20"), Some(100));
        assert_eq!(parse_volume("Volume: 0.40 [MUTED]"), Some(0));
        assert_eq!(parse_volume(""), None);
    }
}
