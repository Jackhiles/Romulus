//! Lichii, the Switch 2 emulator (see docs/DECK_FINDINGS.md, Switch 2).
//!
//! RetroDECK and ES-DE have no Switch 2 system, so Romulus installs Lichii in its own data
//! folder (`emulators/lichii/`) and starts it itself, on the host. Lichii is built from
//! Eden: its settings, keys, firmware and saves have Eden's layout, in Lichii's usual
//! folders (`~/.config/lichii`, `~/.local/share/lichii`), which a copy of Lichii the player
//! installed shares.
//!
//! Only its stable GitHub releases are used, checked against the SHA-256 GitHub gives.

use crate::eden::{self, AppImage, Checksum, Installed, Progress, Status};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The newest stable release (nightlies are pre-releases, which GitHub leaves out here).
pub const LATEST_URL: &str = "https://api.github.com/repos/zortos293/Lichii/releases/latest";
const DOWNLOADS: &str = "https://github.com/zortos293/Lichii/releases/download/";
/// The x86-64 builds, preferred first (PGO is the one Lichii recommends).
const BUILDS: &[&str] = &[
    "lichii-linux-x86_64-pgo.AppImage",
    "lichii-linux-x86_64.AppImage",
];
const NAME: &str = "lichii";
/// Smallest plausible AppImage (2026.12.5's is 172 MB).
const MIN_SIZE: u64 = 8 * 1024 * 1024;

/// Lichii has a build for this device (Linux on x86-64).
pub fn supported() -> bool {
    cfg!(all(target_os = "linux", target_arch = "x86_64"))
}

/// Lichii's settings for the user with home `home`.
pub fn config(home: &Path) -> PathBuf {
    home.join(".config/lichii/qt-config.ini")
}

/// Lichii's data folder (keys, NAND, saves).
pub fn data(home: &Path) -> PathBuf {
    home.join(".local/share/lichii")
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Release {
    pub version: String,
    pub file_name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
    name: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<ApiAsset>,
}

#[derive(Deserialize)]
struct ApiAsset {
    name: String,
    browser_download_url: String,
    size: u64,
    /// `sha256:<hex>`.
    digest: Option<String>,
}

/// The AppImage to install, from GitHub's release JSON.
pub fn pick_release(json: &str) -> Result<Release> {
    let bad = |m: &str| Error::Setup(format!("Lichii's latest release: {m}"));
    let r: ApiRelease = serde_json::from_str(json).map_err(|e| bad(&e.to_string()))?;
    if r.draft || r.prerelease {
        return Err(bad("it isn't a stable one"));
    }
    let asset = BUILDS
        .iter()
        .find_map(|b| r.assets.iter().find(|a| a.name == *b))
        .ok_or_else(|| bad("it has no Linux AppImage"))?;
    let sha256 = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| bad("its AppImage has no checksum"))?;
    if !asset.browser_download_url.starts_with(DOWNLOADS) || asset.size < MIN_SIZE {
        return Err(bad("its AppImage isn't what was expected"));
    }
    // "Lichii 2026.12.5" (tag `build-817`).
    let version = r
        .name
        .as_deref()
        .map(|n| n.trim().trim_start_matches("Lichii").trim())
        .filter(|v| !v.is_empty())
        .unwrap_or(&r.tag_name);
    Ok(Release {
        version: version.to_string(),
        file_name: asset.name.clone(),
        url: asset.browser_download_url.clone(),
        size: asset.size,
        sha256: sha256.to_ascii_lowercase(),
    })
}

fn program(emulators: &Path) -> PathBuf {
    emulators.join(NAME).join("app/AppRun")
}

/// Romulus' Lichii in `emulators` (its folder for emulators).
pub fn status(emulators: &Path) -> Status {
    Status {
        present: program(emulators).is_file(),
        installed: eden::read_marker(&emulators.join(NAME)),
    }
}

/// Download `release` and install it as `emulators/lichii`, replacing the previous one.
/// Lichii's own folders (settings, keys, saves) are not touched.
pub async fn install(
    http: &reqwest::Client,
    emulators: &Path,
    release: &Release,
    progress: impl Fn(Progress),
) -> Result<Installed> {
    std::fs::create_dir_all(emulators)?;
    let part = emulators.join(format!("{NAME}.romulus-part"));
    let app = AppImage {
        emulator: "Lichii",
        file_name: &release.file_name,
        url: &release.url,
        length: release.size,
        checksum: Checksum::Sha256(release.sha256.clone()),
    };
    eden::fetch(http, &app, &part, &progress).await?;
    let installed = Installed {
        version: release.version.clone(),
        file_name: release.file_name.clone(),
    };
    eden::write_marker(&part, &installed)?;
    eden::replace(emulators, NAME, &part)?;
    tracing::info!("installed Lichii {}", release.version);
    Ok(installed)
}

/// Player 1 on the Steam Deck's controller, unless Lichii has a controller set up. The old
/// settings are copied into `backups` first.
pub fn set_deck_controls(home: &Path, backups: &Path) -> Result<bool> {
    eden::set_controls(&config(home), backups)
}

/// How to start a game.
#[derive(Debug, PartialEq)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// Start `game` full screen; None when Lichii isn't installed. The folders are passed
/// along, so Lichii uses the ones Romulus put the keys in and syncs saves from.
pub fn launch(emulators: &Path, home: &Path, game: &Path) -> Option<Launch> {
    let program = program(emulators);
    program.is_file().then(|| Launch {
        program: program.to_string_lossy().into_owned(),
        args: vec![
            "-f".into(),
            "-g".into(),
            game.to_string_lossy().into_owned(),
        ],
        env: [
            ("XDG_CONFIG_HOME", ".config"),
            ("XDG_DATA_HOME", ".local/share"),
        ]
        .map(|(k, d)| (k.to_string(), home.join(d).to_string_lossy().into_owned()))
        .into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(target_os = "linux")]
    use sha2::{Digest, Sha256};
    #[cfg(target_os = "linux")]
    use wiremock::matchers::path;
    #[cfg(target_os = "linux")]
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn json(name: &str, digest: &str, url: &str) -> String {
        format!(
            r#"{{"tag_name":"build-817","name":"Lichii 2026.12.5","draft":false,"prerelease":false,"assets":[
            {{"name":"lichii-windows-x86_64.zip","size":112242027,"digest":null,"browser_download_url":"{DOWNLOADS}build-817/w"}},
            {{"name":"{name}","size":171543032,"digest":{digest},"browser_download_url":"{url}"}}]}}"#
        )
    }

    #[test]
    fn picks_the_checked_pgo_appimage() {
        let sum = "F8e70e12b5fc4cbee8380a06bf3e5ce3c11036ef27a4ae05dbc0bfc64237b82f";
        let digest = format!("\"sha256:{sum}\"");
        let url = format!("{DOWNLOADS}build-817/lichii-linux-x86_64-pgo.AppImage");
        let r = pick_release(&json(BUILDS[0], &digest, &url)).unwrap();
        assert_eq!(r.version, "2026.12.5");
        assert_eq!(r.size, 171543032);
        assert_eq!(r.sha256, sum.to_lowercase());
        assert_eq!(r.url, url);
        // The standard build when there is no PGO one.
        assert!(pick_release(&json(BUILDS[1], &digest, &url)).is_ok());
        // No checksum, another site, no Linux build, a nightly.
        assert!(pick_release(&json(BUILDS[0], "null", &url)).is_err());
        assert!(pick_release(&json(BUILDS[0], &digest, "https://lichii.org/x")).is_err());
        assert!(pick_release(&json("x.dmg", &digest, &url)).is_err());
        let nightly =
            json(BUILDS[0], &digest, &url).replace("\"prerelease\":false", "\"prerelease\":true");
        assert!(pick_release(&nightly).is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn installs_updates_and_refuses_a_wrong_checksum() {
        // A stand-in AppImage: a script that unpacks itself, like the real runtime.
        let body =
            "#!/bin/sh\nmkdir -p squashfs-root\nprintf '#!/bin/sh\\n' > squashfs-root/AppRun\n";
        let server = MockServer::start().await;
        Mock::given(path("/a"))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .mount(&server)
            .await;
        let mut rel = Release {
            version: "1".into(),
            file_name: "lichii.AppImage".into(),
            url: format!("{}/a", server.uri()),
            size: body.len() as u64,
            sha256: hex::encode(Sha256::digest(body)),
        };
        let d = tempfile::tempdir().unwrap();
        let emus = d.path().join("emulators");
        let http = reqwest::Client::new();
        let game = Path::new("/roms/switch-2/Game.nsp");
        assert_eq!(launch(&emus, d.path(), game), None);
        install(&http, &emus, &rel, |_| {}).await.unwrap();
        rel.version = "2".into();
        install(&http, &emus, &rel, |_| {}).await.unwrap();
        let s = status(&emus);
        assert!(s.present);
        assert_eq!(s.installed.unwrap().version, "2");
        // A bad download leaves the installed one alone, and nothing behind.
        rel.version = "3".into();
        rel.sha256 = "0".repeat(64);
        let e = install(&http, &emus, &rel, |_| {}).await.unwrap_err();
        assert!(matches!(e, Error::Corrupt(_)), "{e}");
        assert_eq!(status(&emus).installed.unwrap().version, "2");
        assert_eq!(std::fs::read_dir(&emus).unwrap().count(), 1);

        let l = launch(&emus, d.path(), game).unwrap();
        assert!(l.program.ends_with("emulators/lichii/app/AppRun"));
        assert_eq!(l.args, ["-f", "-g", "/roms/switch-2/Game.nsp"]);
        let data_home = &l.env.iter().find(|(k, _)| k == "XDG_DATA_HOME").unwrap().1;
        assert_eq!(Path::new(data_home).join("lichii"), data(d.path()));
    }

    #[test]
    fn deck_controls_go_into_lichiis_settings() {
        let home = tempfile::tempdir().unwrap();
        assert!(set_deck_controls(home.path(), &home.path().join("b")).unwrap());
        let ini = std::fs::read_to_string(config(home.path())).unwrap();
        assert!(ini.contains("player_0_button_a=\"button:1,"));
        assert!(!set_deck_controls(home.path(), &home.path().join("b")).unwrap());
    }
}
