//! Discord's local connection: a Unix socket or Windows pipe that the Discord app opens.
//! Each message is an opcode and a length (little-endian u32s), then JSON.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;
/// Answers are small; anything bigger isn't Discord.
const MAX_FRAME: u32 = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Discord isn't running")]
    NotRunning,
    #[error("connection to Discord: {0}")]
    Io(#[from] std::io::Error),
    #[error("Discord refused: {0}")]
    Refused(String),
    #[error("unexpected answer from Discord")]
    Protocol,
}

pub trait Stream: Read + Write + Send {}
impl<T: Read + Write + Send> Stream for T {}

pub struct Connection {
    stream: Box<dyn Stream>,
    nonce: u64,
}

impl Connection {
    /// Connect to the first Discord that answers.
    pub fn open(client_id: &str) -> Result<Self, Error> {
        let mut last = Error::NotRunning;
        for path in candidates() {
            let Ok(stream) = connect(&path) else { continue };
            match Self::handshake(stream, client_id) {
                Ok(c) => return Ok(c),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    pub fn handshake(stream: Box<dyn Stream>, client_id: &str) -> Result<Self, Error> {
        let mut c = Self { stream, nonce: 0 };
        c.write(HANDSHAKE, &json!({"v": 1, "client_id": client_id}))?;
        let ready = c.read()?;
        if ready["evt"] == "READY" {
            Ok(c)
        } else {
            Err(Error::Protocol)
        }
    }

    /// Show `activity`, or nothing with `None`.
    pub fn set_activity(&mut self, activity: Option<&Value>) -> Result<(), Error> {
        self.nonce += 1;
        let nonce = self.nonce.to_string();
        let mut args = json!({"pid": std::process::id()});
        if let Some(a) = activity {
            args["activity"] = a.clone();
        }
        self.write(
            FRAME,
            &json!({"cmd": "SET_ACTIVITY", "args": args, "nonce": nonce}),
        )?;
        loop {
            let answer = self.read()?;
            // Events may come in between.
            if answer["nonce"] != nonce.as_str() {
                continue;
            }
            if answer["evt"] == "ERROR" {
                return Err(refused(&answer["data"]));
            }
            return Ok(());
        }
    }

    fn write(&mut self, op: u32, body: &Value) -> Result<(), Error> {
        let body = body.to_string();
        // In one piece: Discord drops the connection when the header comes alone.
        let mut out = Vec::with_capacity(8 + body.len());
        out.extend(op.to_le_bytes());
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body.as_bytes());
        self.stream.write_all(&out)?;
        Ok(self.stream.flush()?)
    }

    fn read(&mut self) -> Result<Value, Error> {
        loop {
            let (mut op, mut len) = ([0; 4], [0; 4]);
            self.stream.read_exact(&mut op)?;
            self.stream.read_exact(&mut len)?;
            let len = u32::from_le_bytes(len);
            if len > MAX_FRAME {
                return Err(Error::Protocol);
            }
            let mut body = vec![0; len as usize];
            self.stream.read_exact(&mut body)?;
            let body: Value = serde_json::from_slice(&body).map_err(|_| Error::Protocol)?;
            match u32::from_le_bytes(op) {
                FRAME => return Ok(body),
                PING => self.write(PONG, &body)?,
                CLOSE => return Err(refused(&body)),
                _ => {}
            }
        }
    }
}

fn refused(data: &Value) -> Error {
    Error::Refused(data["message"].as_str().unwrap_or("no reason given").into())
}

/// Where Discord's socket may be: numbered (several Discords can run), directly in the
/// runtime folder or in the one a Flatpak or Snap of it has.
#[cfg_attr(windows, allow(dead_code))]
fn sockets_in(dir: &Path) -> Vec<PathBuf> {
    [
        "",
        "app/com.discordapp.Discord",
        "app/com.discordapp.DiscordCanary",
        "app/dev.vencord.Vesktop",
        "snap.discord",
    ]
    .iter()
    .flat_map(|sub| (0..10).map(move |n| dir.join(sub).join(format!("discord-ipc-{n}"))))
    .collect()
}

#[cfg(unix)]
fn candidates() -> Vec<PathBuf> {
    let dir = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(std::env::var_os)
        .unwrap_or_else(|| "/tmp".into());
    sockets_in(Path::new(&dir))
}

#[cfg(unix)]
fn connect(path: &Path) -> std::io::Result<Box<dyn Stream>> {
    let s = std::os::unix::net::UnixStream::connect(path)?;
    let limit = Some(std::time::Duration::from_secs(5));
    s.set_read_timeout(limit)?;
    s.set_write_timeout(limit)?;
    Ok(Box::new(s))
}

#[cfg(windows)]
fn candidates() -> Vec<PathBuf> {
    (0..10)
        .map(|n| PathBuf::from(format!(r"\\?\pipe\discord-ipc-{n}")))
        .collect()
}

#[cfg(windows)]
fn connect(path: &Path) -> std::io::Result<Box<dyn Stream>> {
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)?;
    Ok(Box::new(f))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn looks_in_the_flatpak_folder_too() {
        let all = sockets_in(Path::new("/run/user/1000"));
        assert_eq!(all[0], Path::new("/run/user/1000/discord-ipc-0"));
        assert!(all.contains(&PathBuf::from(
            "/run/user/1000/app/com.discordapp.Discord/discord-ipc-0"
        )));
    }

    /// Against the Discord running here; an unknown app changes nothing in it.
    #[test]
    #[ignore = "needs a running Discord"]
    fn real_discord_refuses_an_unknown_app() {
        match Connection::open("123") {
            Err(Error::Refused(m)) => assert_eq!(m, "Invalid Client ID"),
            Err(e) => panic!("{e}"),
            Ok(_) => panic!("accepted"),
        }
    }

    /// Shows a game in the status of whoever is signed in to Discord here, for some seconds:
    /// `DISCORD_APP_ID=<id> cargo test -p discord shows_in_real -- --ignored`
    #[test]
    #[ignore = "changes the status in a running Discord"]
    fn shows_in_real_discord() {
        let id = std::env::var("DISCORD_APP_ID").unwrap();
        let game = crate::Game {
            name: "Mickey's Speedway USA".into(),
            system: "Nintendo 64".into(),
            cover: None,
            started: 1_798_487_000,
        };
        let mut c = Connection::open(&id).unwrap();
        c.set_activity(Some(&game.activity())).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(3));
        c.set_activity(None).unwrap();
    }
}
