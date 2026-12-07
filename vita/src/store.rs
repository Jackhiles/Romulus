//! Settings and the RomM sign-in, as JSON files in the data folder.
//!
//! The Vita has no keychain, so the token sits in `credentials.json` next to the cache,
//! readable only by apps that can read `ux0:data`.

use romm_api::Credentials;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub server_url: Option<String>,
    /// Identifies this Vita to RomM (device sign-in); made once.
    pub device_id: String,
}

pub struct Store {
    dir: PathBuf,
}

/// A fresh random-ish identifier, without a random number crate: std's hasher seeds
/// itself from the system's random source.
fn new_device_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::from("vita-");
    for _ in 0..2 {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default(),
        );
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

impl Store {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
        }
    }

    fn read<T: for<'de> Deserialize<'de>>(&self, name: &str) -> Option<T> {
        let text = std::fs::read_to_string(self.dir.join(name)).ok()?;
        match serde_json::from_str(&text) {
            Ok(v) => Some(v),
            Err(e) => {
                tracing::warn!("ignoring unreadable {name}: {e}");
                None
            }
        }
    }

    fn write<T: Serialize>(&self, name: &str, v: &T) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{name}.tmp"));
        std::fs::write(
            &tmp,
            serde_json::to_vec_pretty(v).map_err(std::io::Error::other)?,
        )?;
        std::fs::rename(&tmp, self.dir.join(name))
    }

    pub fn config(&self) -> Config {
        let mut c: Config = self.read("config.json").unwrap_or_default();
        if c.server_url.is_none() {
            // A server address can also be put in a text file before the first start.
            c.server_url = std::fs::read_to_string(self.dir.join("server.txt"))
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        if c.device_id.is_empty() {
            c.device_id = new_device_id();
            if let Err(e) = self.save_config(&c) {
                tracing::warn!("could not save settings: {e}");
            }
        }
        c
    }

    pub fn save_config(&self, c: &Config) -> std::io::Result<()> {
        self.write("config.json", c)
    }

    pub fn credentials(&self) -> Option<Credentials> {
        self.read("credentials.json")
    }

    pub fn save_credentials(&self, c: Option<&Credentials>) -> std::io::Result<()> {
        match c {
            Some(c) => self.write("credentials.json", c),
            None => match std::fs::remove_file(self.dir.join("credentials.json")) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_round_trip_and_server_file() {
        let dir = std::env::temp_dir().join(format!("romulus-vita-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("server.txt"), " http://romm.lan:8080 \n").unwrap();
        let s = Store::new(&dir);
        let c = s.config();
        assert_eq!(c.server_url.as_deref(), Some("http://romm.lan:8080"));
        assert!(c.device_id.starts_with("vita-") && c.device_id.len() == 37);
        // The id sticks.
        assert_eq!(s.config().device_id, c.device_id);
        assert!(s.credentials().is_none());
        let creds = Credentials::ClientToken {
            token: "t".into(),
            device_id: None,
            expires_at: None,
        };
        s.save_credentials(Some(&creds)).unwrap();
        assert_eq!(s.credentials(), Some(creds));
        s.save_credentials(None).unwrap();
        assert!(s.credentials().is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
