//! Discord Rich Presence: the running game in the user's Discord status.
//!
//! A thread of its own talks to the Discord app on this device, and only while a game runs:
//! nothing is ever sent before that, and closing the connection clears the status. Discord
//! may start, stop or restart at any time, so the status is sent again every so often.

mod ipc;

pub use ipc::{Connection, Error};

use serde_json::{Value, json};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

/// How often a running game's status is sent again (Discord takes one per 15 seconds).
const REFRESH: Duration = Duration::from_secs(30);
/// Discord's limit for a line of text.
const MAX_TEXT: usize = 128;

/// Public sites RomM takes covers from. Discord loads the picture itself, so it only gets
/// addresses from here: never the user's RomM server, nor links with a login in them
/// (ScreenScraper's).
const COVER_HOSTS: &[&str] = &[
    "images.igdb.com",
    "cdn2.steamgriddb.com",
    "thumbnails.libretro.com",
    "retroachievements.org",
    "media.retroachievements.org",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Game {
    pub name: String,
    pub system: String,
    /// The cover's address where RomM got it from.
    pub cover: Option<String>,
    /// Unix seconds.
    pub started: i64,
}

impl Game {
    pub fn activity(&self) -> Value {
        let mut a = json!({
            "type": 0,
            // The member list shows the game instead of the app's name.
            "status_display_type": 2,
            "details": text(&self.name),
            "timestamps": {"start": self.started},
            "instance": false,
        });
        if !self.system.trim().is_empty() {
            a["state"] = text(&self.system).into();
        }
        if let Some(url) = self.cover.as_deref().and_then(public_cover) {
            a["assets"] = json!({"large_image": url, "large_text": text(&self.name)});
        }
        a
    }
}

/// Discord wants 2 to 128 characters (counted in UTF-16, as JavaScript does).
fn text(s: &str) -> String {
    let s = s.trim();
    let mut out = String::new();
    if s.encode_utf16().count() <= MAX_TEXT {
        out.push_str(s);
    } else {
        let mut left = MAX_TEXT - 1;
        for c in s.chars() {
            if c.len_utf16() > left {
                break;
            }
            left -= c.len_utf16();
            out.push(c);
        }
        out.push('…');
    }
    // A blank that Discord doesn't trim.
    while out.encode_utf16().count() < 2 {
        out.push('\u{2800}');
    }
    out
}

fn public_cover(address: &str) -> Option<String> {
    let u = url::Url::parse(address).ok()?;
    let ok = u.scheme() == "https"
        && u.host_str().is_some_and(|h| COVER_HOSTS.contains(&h))
        && u.port().is_none()
        && u.username().is_empty()
        && u.password().is_none()
        && u.query().is_none()
        && u.as_str().len() <= 256;
    ok.then(|| u.to_string())
}

enum Message {
    Enabled(bool),
    Game(Option<Game>),
}

/// The status, kept by a thread; calls return at once.
pub struct Presence {
    tx: Option<Sender<Message>>,
}

impl Presence {
    /// Without a client id (the app isn't registered with Discord) this does nothing.
    pub fn new(client_id: &str, enabled: bool) -> Self {
        if client_id.is_empty() {
            return Self { tx: None };
        }
        let id = client_id.to_string();
        Self::with(enabled, REFRESH, move || Connection::open(&id))
    }

    fn with(
        enabled: bool,
        refresh: Duration,
        open: impl FnMut() -> Result<Connection, Error> + Send + 'static,
    ) -> Self {
        let (tx, rx) = channel();
        let started = std::thread::Builder::new()
            .name("discord".into())
            .spawn(move || run(rx, enabled, refresh, open));
        if let Err(e) = &started {
            tracing::warn!("no Discord status: {e}");
        }
        Self {
            tx: started.is_ok().then_some(tx),
        }
    }

    pub fn set_enabled(&self, on: bool) {
        self.send(Message::Enabled(on));
    }

    /// The game that started, or `None` when it ended.
    pub fn set_game(&self, game: Option<Game>) {
        self.send(Message::Game(game));
    }

    fn send(&self, m: Message) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(m);
        }
    }
}

fn run(
    rx: Receiver<Message>,
    mut enabled: bool,
    refresh: Duration,
    mut open: impl FnMut() -> Result<Connection, Error>,
) {
    let mut game: Option<Game> = None;
    let mut connection: Option<Connection> = None;
    let mut refused = false;
    // What the log last said about this game: shown, or not reachable.
    let mut said: Option<bool> = None;
    loop {
        let shown = game.as_ref().filter(|_| enabled && !refused);
        let message = if shown.is_some() {
            rx.recv_timeout(refresh)
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match message {
            Ok(Message::Enabled(on)) => {
                enabled = on;
                said = None;
            }
            Ok(Message::Game(g)) => {
                game = g;
                refused = false;
                said = None;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let Some(g) = game.as_ref().filter(|_| enabled && !refused) else {
            if let Some(mut c) = connection.take() {
                // Closing would do; this is quicker to show.
                let _ = c.set_activity(None);
            }
            continue;
        };
        match show(&mut connection, g, &mut open) {
            Ok(()) => {
                if said != Some(true) {
                    tracing::info!("Discord shows the game");
                }
                said = Some(true);
            }
            Err(e) => {
                connection = None;
                // Asking again after a refusal would get the same answer.
                refused = matches!(e, Error::Refused(_));
                if refused || said != Some(false) {
                    tracing::warn!("no Discord status: {e}");
                }
                said = Some(false);
            }
        }
    }
}

fn show(
    connection: &mut Option<Connection>,
    game: &Game,
    open: &mut impl FnMut() -> Result<Connection, Error>,
) -> Result<(), Error> {
    let activity = game.activity();
    if let Some(c) = connection {
        match c.set_activity(Some(&activity)) {
            // Discord was closed or restarted: connect again.
            Err(Error::Io(_)) => *connection = None,
            other => return other,
        }
    }
    let mut c = open()?;
    c.set_activity(Some(&activity))?;
    *connection = Some(c);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(name: &str) -> Game {
        Game {
            name: name.into(),
            system: "Nintendo 64".into(),
            cover: None,
            started: 1_700_000_000,
        }
    }

    #[test]
    fn activity_has_the_game_system_and_time() {
        let a = Game {
            cover: Some("https://images.igdb.com/a/co1.webp".into()),
            ..game("Mickey's Speedway USA")
        }
        .activity();
        assert_eq!(a["details"], "Mickey's Speedway USA");
        assert_eq!(a["state"], "Nintendo 64");
        assert_eq!(a["timestamps"]["start"], 1_700_000_000);
        assert_eq!(
            a["assets"]["large_image"],
            "https://images.igdb.com/a/co1.webp"
        );
        assert!(game("x").activity().get("assets").is_none());
    }

    #[test]
    fn only_public_covers_are_sent() {
        for (address, ok) in [
            ("https://cdn2.steamgriddb.com/grid/a.png", true),
            ("http://images.igdb.com/a.png", false),
            ("https://romm.example.net/assets/romm/a.png", false),
            ("https://images.igdb.com.example.net/a.png", false),
            ("https://images.igdb.com:8443/a.png", false),
            ("https://me:secret@images.igdb.com/a.png", false),
            ("https://images.igdb.com/a.png?password=x", false),
            ("https://neoclone.screenscraper.fr/a?devpassword=x", false),
            ("/assets/romm/a.png", false),
            ("", false),
        ] {
            assert_eq!(public_cover(address).is_some(), ok, "{address}");
        }
    }

    #[test]
    fn text_fits_discord() {
        assert_eq!(text(" Okami "), "Okami");
        assert_eq!(text("N").chars().count(), 2);
        let long = text(&"🎮".repeat(100));
        assert!(long.encode_utf16().count() <= MAX_TEXT && long.ends_with('…'));
        assert_eq!(text(&"a".repeat(128)), "a".repeat(128));
    }

    #[test]
    fn does_nothing_without_a_client_id() {
        let p = Presence::new("", true);
        assert!(p.tx.is_none());
        p.set_game(Some(game("a")));
    }

    #[cfg(unix)]
    mod with_discord {
        use super::*;
        use std::io::{Read, Write};
        use std::os::unix::net::{UnixListener, UnixStream};
        use std::path::Path;
        use std::sync::mpsc;

        const SOON: Duration = Duration::from_secs(5);

        fn read(s: &mut UnixStream) -> Option<(u32, Value)> {
            let mut h = [0; 8];
            s.read_exact(&mut h).ok()?;
            let n = u32::from_le_bytes(h[4..].try_into().unwrap());
            let mut b = vec![0; n as usize];
            s.read_exact(&mut b).ok()?;
            Some((
                u32::from_le_bytes(h[..4].try_into().unwrap()),
                serde_json::from_slice(&b).unwrap(),
            ))
        }

        fn write(s: &mut UnixStream, op: u32, v: Value) {
            let b = v.to_string();
            let mut out = op.to_le_bytes().to_vec();
            out.extend((b.len() as u32).to_le_bytes());
            out.extend(b.as_bytes());
            let _ = s.write_all(&out);
        }

        /// What a pretend Discord saw: a status (null when cleared), or a closed connection.
        #[derive(Debug, PartialEq)]
        enum Seen {
            Status(Value),
            Closed,
        }

        /// Takes connections one after another; hangs up after `per` statuses.
        fn discord(path: &Path, per: usize) -> mpsc::Receiver<Seen> {
            let l = UnixListener::bind(path).unwrap();
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                for s in l.incoming() {
                    let mut s = s.unwrap();
                    let (op, hello) = read(&mut s).unwrap();
                    assert_eq!((op, &hello["client_id"]), (0, &json!("42")));
                    write(&mut s, 1, json!({"cmd": "DISPATCH", "evt": "READY"}));
                    for _ in 0..per {
                        let Some((_, m)) = read(&mut s) else { break };
                        // A ping first: it must be answered and not taken for the answer.
                        write(&mut s, 3, json!({"n": 1}));
                        write(&mut s, 1, json!({"evt": null, "nonce": m["nonce"]}));
                        assert_eq!(read(&mut s).unwrap(), (4, json!({"n": 1})));
                        let shown = m["args"]["activity"]["details"].clone();
                        if tx.send(Seen::Status(shown)).is_err() {
                            return;
                        }
                    }
                    let _ = tx.send(Seen::Closed);
                }
            });
            rx
        }

        fn presence(path: &Path, enabled: bool, refresh: Duration) -> Presence {
            let path = path.to_path_buf();
            Presence::with(enabled, refresh, move || {
                let s = UnixStream::connect(&path)?;
                Connection::handshake(Box::new(s), "42")
            })
        }

        fn status(name: &str) -> Seen {
            Seen::Status(name.into())
        }

        #[test]
        fn shows_a_game_and_clears_it() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("s");
            let seen = discord(&path, 99);
            let p = presence(&path, true, REFRESH);
            p.set_game(Some(game("Okami")));
            assert_eq!(seen.recv_timeout(SOON).unwrap(), status("Okami"));
            p.set_game(None);
            assert_eq!(seen.recv_timeout(SOON).unwrap(), Seen::Status(Value::Null));
            assert_eq!(seen.recv_timeout(SOON).unwrap(), Seen::Closed);
        }

        #[test]
        fn the_setting_works_during_a_game() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("s");
            let seen = discord(&path, 99);
            let p = presence(&path, false, Duration::from_millis(20));
            p.set_game(Some(game("Okami")));
            // Off: Discord isn't even connected to.
            assert!(seen.recv_timeout(Duration::from_millis(200)).is_err());
            p.set_enabled(true);
            assert_eq!(seen.recv_timeout(SOON).unwrap(), status("Okami"));
            p.set_enabled(false);
            while seen.recv_timeout(SOON).unwrap() != Seen::Closed {}
            assert!(seen.recv_timeout(Duration::from_millis(200)).is_err());
        }

        #[test]
        fn finds_a_discord_that_starts_or_restarts_later() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("s");
            let p = presence(&path, true, Duration::from_millis(20));
            p.set_game(Some(game("Okami")));
            std::thread::sleep(Duration::from_millis(60));
            let seen = discord(&path, 1);
            for _ in 0..2 {
                assert_eq!(seen.recv_timeout(SOON).unwrap(), status("Okami"));
                assert_eq!(seen.recv_timeout(SOON).unwrap(), Seen::Closed);
            }
        }

        #[test]
        fn a_refusal_is_reported() {
            let (ours, mut theirs) = UnixStream::pair().unwrap();
            write(&mut theirs, 2, json!({"message": "Invalid Client ID"}));
            match Connection::handshake(Box::new(ours), "1") {
                Err(Error::Refused(m)) => assert_eq!(m, "Invalid Client ID"),
                _ => panic!("not refused"),
            };
        }
    }
}
