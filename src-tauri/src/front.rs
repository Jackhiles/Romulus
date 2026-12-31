//! Is Romulus in front in Gaming Mode? Its window isn't told there when another program is
//! shown over it, so this follows what gamescope says on its first X display: the window that
//! is shown, and which program each window belongs to. (In Desktop Mode the window's own
//! focus says it, see `focused` in lib.rs.)

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt, EventMask, Window,
};
use x11rb::rust_connection::RustConnection;

type Error = Box<dyn std::error::Error + Send + Sync>;

/// Where gamescope keeps these for Steam; games get the other display.
const DISPLAY: &str = ":0";

/// Is the window `shown` ours? `windows` has three numbers for each window: its id, its Steam
/// app and its process. None when that can't be told.
fn is_ours(shown: u32, windows: &[u32], pid: u32, app: Option<u32>) -> Option<bool> {
    let all = || windows.as_chunks::<3>().0.iter();
    let front = all().find(|w| w[0] == shown)?;
    if all().any(|w| w[2] == pid) {
        return Some(front[2] == pid);
    }
    // In a sandbox our process has another number outside.
    let app = app.filter(|a| all().any(|w| w[1] == *a))?;
    Some(front[1] == app)
}

struct Gamescope {
    x: RustConnection,
    root: Window,
    shown: Atom,
    windows: Atom,
}

impl Gamescope {
    fn connect() -> Result<Self, Error> {
        let (x, screen) = RustConnection::connect(Some(DISPLAY))?;
        let root = x.setup().roots.get(screen).ok_or("no screen")?.root;
        let atom = |name: &str| -> Result<Atom, Error> {
            Ok(x.intern_atom(false, name.as_bytes())?.reply()?.atom)
        };
        let shown = atom("GAMESCOPE_FOCUSED_WINDOW")?;
        let windows = atom("GAMESCOPE_FOCUSABLE_WINDOWS")?;
        x.change_window_attributes(
            root,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?
        .check()?;
        Ok(Self {
            x,
            root,
            shown,
            windows,
        })
    }

    fn numbers(&self, property: Atom) -> Result<Vec<u32>, Error> {
        let r = self
            .x
            .get_property(false, self.root, property, AtomEnum::CARDINAL, 0, 4096)?
            .reply()?;
        Ok(r.value32().map(Iterator::collect).unwrap_or_default())
    }

    /// Keeps `away` up to date until the connection ends.
    fn follow(&self, away: &AtomicBool) -> Result<(), Error> {
        let app = std::env::var("SteamAppId")
            .ok()
            .and_then(|a| a.parse().ok());
        loop {
            let ours = match self.numbers(self.shown)?.first() {
                Some(w) => is_ours(*w, &self.numbers(self.windows)?, std::process::id(), app),
                None => None,
            };
            let now = ours == Some(false);
            if away.swap(now, Ordering::Relaxed) != now {
                tracing::debug!("in front: {}", !now);
            }
            loop {
                if let Event::PropertyNotify(e) = self.x.wait_for_event()?
                    && (e.atom == self.shown || e.atom == self.windows)
                {
                    break;
                }
            }
        }
    }
}

/// Follow it for as long as Romulus runs. Without an answer Romulus counts as in front.
pub fn watch(away: Arc<AtomicBool>) {
    let run = move || {
        let mut told = false;
        loop {
            let end = Gamescope::connect().and_then(|g| g.follow(&away));
            away.store(false, Ordering::Relaxed);
            if let Err(e) = end
                && !std::mem::replace(&mut told, true)
            {
                tracing::warn!("can't tell which program is in front: {e}");
            }
            std::thread::sleep(Duration::from_secs(10));
        }
    };
    if let Err(e) = std::thread::Builder::new().name("front".into()).spawn(run) {
        tracing::warn!("can't tell which program is in front: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As on a Deck: RecompLauncher started by Romulus (the same Steam app), Romulus, Steam.
    const WINDOWS: [u32; 9] = [10, 378, 3082, 20, 378, 2994, 30, 769, 2757];

    #[test]
    fn only_our_own_window_counts() {
        let ours = |shown| is_ours(shown, &WINDOWS, 2994, Some(378));
        assert_eq!(ours(20), Some(true));
        assert_eq!(ours(30), Some(false), "Steam's menu");
        assert_eq!(ours(10), Some(false), "a program Romulus started");
    }

    #[test]
    fn goes_by_the_steam_app_in_a_sandbox() {
        let ours = |shown| is_ours(shown, &WINDOWS, 7, Some(378));
        assert_eq!(ours(20), Some(true));
        assert_eq!(ours(30), Some(false));
    }

    #[test]
    fn says_nothing_when_it_cannot_tell() {
        assert_eq!(
            is_ours(99, &WINDOWS, 2994, Some(378)),
            None,
            "unknown window"
        );
        assert_eq!(is_ours(30, &WINDOWS, 7, None), None, "we aren't listed");
        assert_eq!(is_ours(20, &[], 2994, Some(378)), None);
    }

    /// In Gaming Mode: `cargo test -p romulus --lib front -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs gamescope"]
    fn reads_gamescope() {
        let g = Gamescope::connect().unwrap();
        let (shown, windows) = (g.numbers(g.shown).unwrap(), g.numbers(g.windows).unwrap());
        println!("shown {shown:?} of {windows:?}");
        for w in windows.as_chunks::<3>().0.iter() {
            println!(
                "{w:?} in front: {:?}",
                is_ours(shown[0], &windows, w[2], None)
            );
        }
        assert!(windows.as_chunks::<3>().0.iter().any(|w| w[0] == shown[0]));
    }
}
