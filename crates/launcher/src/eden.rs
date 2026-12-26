//! Installing Eden (the Switch emulator) into RetroDECK. See docs/DECK_FINDINGS.md, Switch.
//!
//! RetroDECK 0.10.10b ships no Switch emulator, but ES-DE's find rule for Eden accepts
//! `/var/data/retrodeck/external_components/eden/component_launcher.sh` inside its
//! Flatpak, which is `~/.var/app/net.retrodeck.retrodeck/data/retrodeck/
//! external_components/eden/` on the host. Romulus:
//!
//! 1. asks Eden's Forgejo for its latest stable release and picks the AppImage built for
//!    the Steam Deck (or the generic amd64 one on other PCs);
//! 2. downloads it, checking its length and SHA-1 against the release's `.zsync` file
//!    (Eden publishes no other checksums);
//! 3. unpacks it (`--appimage-extract`: AppImages can't mount themselves inside
//!    RetroDECK's sandbox) into `eden/app/` and writes `component_launcher.sh`;
//! 4. makes Eden ES-DE's emulator for `switch` (`<alternativeEmulator>` in the system's
//!    gamelist), since ES-DE lists Ryubing first.
//!
//! A previous install by Romulus is replaced; an `eden` folder from anywhere else is moved
//! aside (`eden.backup-<time>`), never deleted. Eden's own data (keys, NAND, saves) is in
//! RetroDECK's `data/eden` and is not touched.

use crate::retrodeck::FLATPAK_ID;
use crate::{Error, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::path::{Path, PathBuf};
use tokio::io::AsyncWriteExt;

/// Eden's releases on its Forgejo (newest first).
pub const RELEASES_URL: &str =
    "https://git.eden-emu.dev/api/v1/repos/eden-emu/eden/releases?limit=10";
/// ES-DE's label for Eden in `es_systems.xml`.
pub const ES_DE_LABEL: &str = "Eden (Standalone)";
/// Written next to the install; marks it as Romulus' own.
const MARKER: &str = "romulus.json";
/// Smallest plausible Eden AppImage (v0.2.1's is 64 MB).
const MIN_SIZE: u64 = 8 * 1024 * 1024;

const LAUNCHER: &str = r#"#!/bin/bash
# Installed by Romulus. RetroDECK's ES-DE finds Eden through this file
# (/var/data/retrodeck/external_components/eden/component_launcher.sh in its Flatpak).
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
exec "$here/app/AppRun" "$@"
"#;

/// The build to download: `steamdeck` on a Steam Deck, `amd64` elsewhere.
pub fn variant(steam_deck: bool) -> &'static str {
    if steam_deck { "steamdeck" } else { "amd64" }
}

/// Is this a Steam Deck (LCD "Jupiter" or OLED "Galileo")?
pub fn is_steam_deck() -> bool {
    let read = |f: &str| {
        std::fs::read_to_string(Path::new("/sys/devices/virtual/dmi/id").join(f))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    read("board_vendor") == "Valve"
        && ["Jupiter", "Galileo"].contains(&read("product_name").as_str())
}

/// RetroDECK's external components folder for the user with home `home`.
pub fn components_dir(home: &Path) -> PathBuf {
    home.join(".var/app")
        .join(FLATPAK_ID)
        .join("data/retrodeck/external_components")
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EdenRelease {
    pub version: String,
    pub file_name: String,
    pub url: String,
    pub zsync_url: String,
}

#[derive(Deserialize)]
struct ApiRelease {
    tag_name: String,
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
}

/// The newest stable release with an AppImage of `variant` (clang PGO build) and its
/// `.zsync`, from Forgejo's releases JSON.
pub fn pick_release(json: &str, variant: &str) -> Result<EdenRelease> {
    let bad = |m: &str| Error::Setup(format!("Eden's release list: {m}"));
    let releases: Vec<ApiRelease> = serde_json::from_str(json).map_err(|e| bad(&e.to_string()))?;
    let suffix = format!("-{variant}-clang-pgo.AppImage");
    for r in releases.into_iter().filter(|r| !r.draft && !r.prerelease) {
        let Some(app) = r
            .assets
            .iter()
            .find(|a| a.name.starts_with("Eden-Linux-") && a.name.ends_with(&suffix))
        else {
            continue;
        };
        let zsync_name = format!("Eden-Linux{suffix}.zsync");
        let zsync = r
            .assets
            .iter()
            .find(|a| a.name == zsync_name || a.name == format!("{}.zsync", app.name));
        let Some(zsync) = zsync else { continue };
        return Ok(EdenRelease {
            version: r.tag_name.trim_start_matches('v').to_string(),
            file_name: app.name.clone(),
            url: app.browser_download_url.clone(),
            zsync_url: zsync.browser_download_url.clone(),
        });
    }
    Err(bad(&format!("no stable release has a {variant} AppImage")))
}

/// What a `.zsync` file's header says about the file: name, length and SHA-1.
#[derive(Debug, PartialEq)]
pub struct ZsyncInfo {
    pub file_name: String,
    pub length: u64,
    pub sha1: String,
}

/// Parse the text header of a `.zsync` file (`Key: value` lines up to a blank line).
pub fn parse_zsync(bytes: &[u8]) -> Option<ZsyncInfo> {
    let end = bytes
        .windows(2)
        .position(|w| w == b"\n\n")
        .unwrap_or(bytes.len());
    let header = std::str::from_utf8(&bytes[..end]).ok()?;
    let get = |k: &str| {
        header.lines().find_map(|l| {
            l.strip_prefix(k)?
                .strip_prefix(':')
                .map(|v| v.trim().to_string())
        })
    };
    let sha1 = get("SHA-1")?.to_ascii_lowercase();
    (sha1.len() == 40 && sha1.bytes().all(|b| b.is_ascii_hexdigit())).then_some(())?;
    Some(ZsyncInfo {
        file_name: get("Filename")?,
        length: get("Length")?.parse().ok()?,
        sha1,
    })
}

/// The published checksum of a download (hex, lower case).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) enum Checksum {
    Sha1(String),
    Sha256(String),
}

enum Hasher {
    Sha1(Sha1),
    Sha256(Sha256),
}

impl Checksum {
    fn hasher(&self) -> Hasher {
        match self {
            Checksum::Sha1(_) => Hasher::Sha1(Sha1::new()),
            Checksum::Sha256(_) => Hasher::Sha256(Sha256::new()),
        }
    }

    fn matches(&self, h: Hasher) -> bool {
        match (self, h) {
            (Checksum::Sha1(want), Hasher::Sha1(h)) => hex::encode(h.finalize()) == *want,
            (Checksum::Sha256(want), Hasher::Sha256(h)) => hex::encode(h.finalize()) == *want,
            _ => false,
        }
    }
}

impl Hasher {
    fn update(&mut self, bytes: &[u8]) {
        match self {
            Hasher::Sha1(h) => h.update(bytes),
            Hasher::Sha256(h) => h.update(bytes),
        }
    }
}

/// An emulator's AppImage to download, and what it must turn out to be.
pub(crate) struct AppImage<'a> {
    /// The emulator's name, for messages.
    pub emulator: &'a str,
    pub file_name: &'a str,
    pub url: &'a str,
    pub length: u64,
    pub checksum: Checksum,
}

/// Download `app` and unpack it to `part/app` (a fresh folder `part`, removed again on
/// failure).
pub(crate) async fn fetch(
    http: &reqwest::Client,
    app: &AppImage<'_>,
    part: &Path,
    progress: &impl Fn(Progress),
) -> Result<()> {
    if part.exists() {
        // Only ever Romulus' own unfinished install.
        std::fs::remove_dir_all(part)?;
    }
    std::fs::create_dir_all(part)?;
    let result = async {
        let appimage = part.join(app.file_name);
        download(http, app, &appimage, progress).await?;
        progress(Progress::Unpacking);
        unpack(app.emulator, &appimage, part).await?;
        std::fs::remove_file(&appimage)?;
        Ok::<(), Error>(())
    }
    .await;
    if result.is_err() {
        let _ = std::fs::remove_dir_all(part);
    }
    result
}

/// What Romulus records about its install.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Installed {
    pub version: String,
    pub file_name: String,
}

/// Eden as installed in RetroDECK's external components.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    /// The emulator (Eden: `component_launcher.sh`) is there (by Romulus or not).
    pub present: bool,
    /// Romulus' install, when it is one.
    pub installed: Option<Installed>,
}

pub fn status(home: &Path) -> Status {
    let dir = components_dir(home).join("eden");
    Status {
        present: dir.join("component_launcher.sh").is_file(),
        installed: read_marker(&dir),
    }
}

/// What Romulus recorded in an emulator folder it installed.
pub(crate) fn read_marker(dir: &Path) -> Option<Installed> {
    serde_json::from_str(&std::fs::read_to_string(dir.join(MARKER)).ok()?).ok()
}

pub(crate) fn write_marker(dir: &Path, installed: &Installed) -> Result<()> {
    let json = serde_json::to_string_pretty(installed).map_err(|e| Error::Setup(e.to_string()))?;
    std::fs::write(dir.join(MARKER), json)?;
    Ok(())
}

/// Stage of [`install`], for progress.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Progress {
    Downloading { done: u64, total: u64 },
    Unpacking,
}

/// Download `release` and install it as RetroDECK's Eden component under `home`.
pub async fn install(
    http: &reqwest::Client,
    home: &Path,
    release: &EdenRelease,
    progress: impl Fn(Progress),
) -> Result<Installed> {
    let net = |e: reqwest::Error| Error::Setup(format!("downloading Eden: {e}"));
    let zsync = http
        .get(&release.zsync_url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(net)?
        .bytes()
        .await
        .map_err(net)?;
    let info = parse_zsync(&zsync)
        .ok_or_else(|| Error::Setup("Eden's .zsync file has no checksum".into()))?;
    if info.file_name != release.file_name || info.length < MIN_SIZE {
        return Err(Error::Setup(format!(
            "Eden's .zsync file describes {} ({} bytes), not {}",
            info.file_name, info.length, release.file_name
        )));
    }

    let components = components_dir(home);
    std::fs::create_dir_all(&components)?;
    let part = components.join("eden.romulus-part");
    let app = AppImage {
        emulator: "Eden",
        file_name: &release.file_name,
        url: &release.url,
        length: info.length,
        checksum: Checksum::Sha1(info.sha1),
    };
    fetch(http, &app, &part, &progress).await?;
    let installed = Installed {
        version: release.version.clone(),
        file_name: release.file_name.clone(),
    };
    write_launcher(&part, &installed)?;
    replace(&components, "eden", &part)?;
    tracing::info!("installed Eden {} into RetroDECK", release.version);
    Ok(installed)
}

async fn download(
    http: &reqwest::Client,
    app: &AppImage<'_>,
    dest: &Path,
    progress: &impl Fn(Progress),
) -> Result<()> {
    let net = |e: reqwest::Error| Error::Setup(format!("downloading {}: {e}", app.emulator));
    let resp = http
        .get(app.url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(net)?;
    let mut file = tokio::fs::File::create(dest).await?;
    let mut hasher = app.checksum.hasher();
    let mut done = 0u64;
    let mut stream = resp.bytes_stream();
    let mut last = 0u64;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(net)?;
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
        done += chunk.len() as u64;
        if done > app.length {
            return Err(Error::Corrupt(app.file_name.to_string()));
        }
        if done - last >= 512 * 1024 || done == app.length {
            last = done;
            progress(Progress::Downloading {
                done,
                total: app.length,
            });
        }
    }
    file.flush().await?;
    file.sync_all().await?;
    if done != app.length || !app.checksum.matches(hasher) {
        return Err(Error::Corrupt(app.file_name.to_string()));
    }
    Ok(())
}

/// `<appimage> --appimage-extract` in `dir`, then `squashfs-root` becomes `dir/app`.
async fn unpack(emulator: &str, appimage: &Path, dir: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(appimage, std::fs::Permissions::from_mode(0o755))?;
    }
    // Runs here, not on the host: the AppImage runtime unpacks without FUSE.
    let run = || {
        let mut cmd = std::process::Command::new(appimage);
        crate::env::clean(&mut cmd);
        cmd.arg("--appimage-extract")
            .current_dir(dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped());
        tokio::process::Command::from(cmd).output()
    };
    let out = tokio::time::timeout(std::time::Duration::from_secs(300), async {
        // A program started elsewhere in the app while the file was being written holds it
        // open for a moment, and until then it can't be run ("text file busy").
        for _ in 0..50 {
            match run().await {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                }
                r => return r,
            }
        }
        run().await
    })
    .await
    .map_err(|_| Error::Setup(format!("unpacking {emulator} took too long")))?
    .map_err(|e| Error::Setup(format!("could not unpack {emulator}: {e}")))?;
    let root = dir.join("squashfs-root");
    if !out.status.success() || !root.join("AppRun").exists() {
        let why = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Setup(format!(
            "could not unpack {emulator} ({}): {}",
            out.status,
            why.lines().last().unwrap_or("no details")
        )));
    }
    // Newer AppImage runtimes unpack to `AppDir` and link `squashfs-root` to it.
    let real = std::fs::canonicalize(&root)?;
    if real != root && real.parent() == std::fs::canonicalize(dir).ok().as_deref() {
        std::fs::remove_file(&root)?;
        std::fs::rename(real, dir.join("app"))?;
    } else {
        std::fs::rename(root, dir.join("app"))?;
    }
    Ok(())
}

fn write_launcher(dir: &Path, installed: &Installed) -> Result<()> {
    let script = dir.join("component_launcher.sh");
    std::fs::write(&script, LAUNCHER)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
    }
    write_marker(dir, installed)
}

/// Put the finished `part` folder in place as `parent/<name>`. Romulus' previous install
/// is removed; anything else there is kept as `<name>.backup-<unix time>`.
pub(crate) fn replace(parent: &Path, name: &str, part: &Path) -> Result<()> {
    let target = parent.join(name);
    let mut old_ours = None;
    if target.exists() || target.is_symlink() {
        let ours = target.join(MARKER).is_file() && !target.is_symlink();
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or_default();
        let aside = if ours {
            parent.join(format!("{name}.romulus-old"))
        } else {
            parent.join(format!("{name}.backup-{secs}"))
        };
        if ours && aside.exists() {
            std::fs::remove_dir_all(&aside)?;
        }
        std::fs::rename(&target, &aside)?;
        if ours {
            old_ours = Some(aside);
        } else {
            tracing::info!("kept the previous {name} folder as {}", aside.display());
        }
    }
    std::fs::rename(part, &target)?;
    if let Some(old) = old_ours {
        std::fs::remove_dir_all(old)?;
    }
    Ok(())
}

/// `gamelist` (ES-DE's `gamelists/<system>/gamelist.xml`, or None when there is none)
/// with `label` as the system's alternative emulator, the way ES-DE writes it.
pub fn with_alternative_emulator(gamelist: Option<&str>, label: &str) -> String {
    let esc = label
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let block = format!("<alternativeEmulator>\n\t<label>{esc}</label>\n</alternativeEmulator>");
    let Some(text) = gamelist.filter(|t| !t.trim().is_empty()) else {
        return format!("<?xml version=\"1.0\"?>\n{block}\n<gameList />\n");
    };
    if let (Some(s), Some(e)) = (
        text.find("<alternativeEmulator>"),
        text.find("</alternativeEmulator>"),
    ) && s < e
    {
        let end = e + "</alternativeEmulator>".len();
        return format!("{}{block}{}", &text[..s], &text[end..]);
    }
    // After the XML declaration, before <gameList>.
    let lead = text.len() - text.trim_start().len();
    if text[lead..].starts_with("<?xml")
        && let Some(i) = text[lead..].find("?>")
    {
        let end = lead + i + 2;
        return format!("{}\n{block}{}", &text[..end], &text[end..]);
    }
    format!("{block}\n{text}")
}

/// Make `label` ES-DE's emulator for `system`, backing the gamelist up into `backups`
/// first. Returns false when it already was.
pub fn choose_emulator(
    gamelists: &Path,
    system: &str,
    label: &str,
    backups: &Path,
) -> Result<bool> {
    let path = gamelists.join(system).join("gamelist.xml");
    let old = std::fs::read_to_string(&path).ok();
    let new = with_alternative_emulator(old.as_deref(), label);
    if old.as_deref() == Some(new.as_str()) {
        return Ok(false);
    }
    if let Some(old) = &old {
        std::fs::create_dir_all(backups)?;
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or_default();
        std::fs::write(backups.join(format!("{system}-gamelist-{secs}.xml")), old)?;
    }
    std::fs::create_dir_all(path.parent().unwrap_or(gamelists))?;
    let tmp = path.with_extension("xml.romulus-part");
    std::fs::write(&tmp, new)?;
    std::fs::rename(&tmp, &path)?;
    tracing::info!("set {label} as ES-DE's {system} emulator");
    Ok(true)
}

/// The Steam Virtual Gamepad, which Steam Input shows games in Gaming Mode (SDL GUID).
const STEAM_PAD: &str = "03000000de280000ff11000001000000";

/// Player 1 on the Steam Deck's controller, Nintendo layout (A right, B bottom), as
/// RetroDECK's yuzu config had it, with Eden's key names.
fn deck_controls() -> Vec<(&'static str, String)> {
    let b = |n: u8| format!("\"button:{n},guid:{STEAM_PAD},port:0,engine:sdl\"");
    let hat = |d: &str| format!("\"hat:0,direction:{d},guid:{STEAM_PAD},port:0,engine:sdl\"");
    let trigger = |a: u8| {
        format!("\"threshold:0.500000,axis:{a},guid:{STEAM_PAD},port:0,invert:+,engine:sdl\"")
    };
    let stick = |x: u8, y: u8| {
        format!(
            "\"deadzone:0.150000,invert_y:+,invert_x:+,offset_y:0.000000,axis_y:{y},offset_x:-0.000000,axis_x:{x},guid:{STEAM_PAD},port:0,engine:sdl\""
        )
    };
    vec![
        ("player_0_type", "0".into()),
        ("player_0_connected", "true".into()),
        ("player_0_button_a", b(1)),
        ("player_0_button_b", b(0)),
        ("player_0_button_x", b(3)),
        ("player_0_button_y", b(2)),
        ("player_0_button_lstick", b(9)),
        ("player_0_button_rstick", b(10)),
        ("player_0_button_l", b(4)),
        ("player_0_button_r", b(5)),
        ("player_0_button_zl", trigger(2)),
        ("player_0_button_zr", trigger(5)),
        ("player_0_button_plus", b(7)),
        ("player_0_button_minus", b(6)),
        ("player_0_button_dleft", hat("left")),
        ("player_0_button_dup", hat("up")),
        ("player_0_button_dright", hat("right")),
        ("player_0_button_ddown", hat("down")),
        ("player_0_button_slleft", b(4)),
        ("player_0_button_srleft", b(5)),
        ("player_0_button_slright", b(4)),
        ("player_0_button_srright", b(5)),
        ("player_0_button_home", b(8)),
        ("player_0_lstick", stick(0, 1)),
        ("player_0_rstick", stick(3, 4)),
    ]
}

/// `ini` (Eden's `qt-config.ini`, empty when Eden hasn't run yet) with player 1 on the
/// Steam Deck's controller. None when player 1 already uses a controller (the player's
/// own bindings are kept): only Eden's keyboard defaults are replaced.
pub fn with_deck_controls(ini: &str) -> Option<String> {
    let mut lines: Vec<String> = ini.lines().map(str::to_string).collect();
    let start = lines.iter().position(|l| l.trim() == "[Controls]");
    let end = |start: usize, lines: &[String]| {
        lines[start + 1..]
            .iter()
            .position(|l| l.trim_start().starts_with('['))
            .map_or(lines.len(), |i| start + 1 + i)
    };
    if let Some(st) = start {
        let section = &lines[st + 1..end(st, &lines)];
        let a = section
            .iter()
            .find_map(|l| l.strip_prefix("player_0_button_a="));
        if a.is_some_and(|v| !v.contains("engine:keyboard")) {
            return None;
        }
    }
    let st = match start {
        Some(st) => st,
        None => {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push("[Controls]".into());
            lines.len() - 1
        }
    };
    let controls = deck_controls();
    let ours = |l: &str| {
        controls.iter().any(|(k, _)| {
            l.strip_prefix(k)
                .is_some_and(|r| r.starts_with('=') || r.starts_with("\\default="))
        })
    };
    let e = end(st, &lines);
    let mut section: Vec<String> = lines[st + 1..e]
        .iter()
        .filter(|l| !ours(l))
        .cloned()
        .collect();
    let mut add = Vec::new();
    for (k, v) in &controls {
        add.push(format!("{k}\\default=false"));
        add.push(format!("{k}={v}"));
    }
    add.append(&mut section);
    lines.splice(st + 1..e, add);
    let mut out = lines.join("\n");
    out.push('\n');
    Some(out)
}

/// Give Eden (in RetroDECK, user `home`) Steam Deck controls for player 1 unless it has a
/// controller set up already; the old `qt-config.ini` is copied into `backups` first.
/// Returns whether anything changed.
pub fn set_deck_controls(home: &Path, backups: &Path) -> Result<bool> {
    let path = home
        .join(".var/app")
        .join(FLATPAK_ID)
        .join("config/eden/qt-config.ini");
    set_controls(&path, backups)
}

/// [`set_deck_controls`] for the settings file `path` of Eden or an emulator made from it.
pub(crate) fn set_controls(path: &Path, backups: &Path) -> Result<bool> {
    let old = match std::fs::read_to_string(path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        // Never replace settings that can't be read (and so not backed up).
        Err(e) => return Err(e.into()),
    };
    let Some(new) = with_deck_controls(old.as_deref().unwrap_or_default()) else {
        return Ok(false);
    };
    if let Some(old) = &old {
        std::fs::create_dir_all(backups)?;
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or_default();
        std::fs::write(backups.join(format!("qt-config-{secs}.ini")), old)?;
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("ini.romulus-part");
    std::fs::write(&tmp, new)?;
    std::fs::rename(&tmp, path)?;
    tracing::info!(
        "set player 1 to the Steam Deck controller in {}",
        path.display()
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASES: &str = r#"[
      {"tag_name": "v0.3.0-rc1", "prerelease": true, "draft": false, "assets": [
        {"name": "Eden-Linux-v0.3.0-rc1-steamdeck-clang-pgo.AppImage", "browser_download_url": "https://x/rc"}]},
      {"tag_name": "v0.2.1", "prerelease": false, "draft": false, "assets": [
        {"name": "Eden-Linux-steamdeck-clang-pgo.AppImage.zsync", "browser_download_url": "https://stable.eden-emu.dev/v0.2.1/Eden-Linux-steamdeck-clang-pgo.AppImage.zsync"},
        {"name": "Eden-Linux-v0.2.1-steamdeck-clang-pgo.AppImage", "browser_download_url": "https://stable.eden-emu.dev/v0.2.1/Eden-Linux-v0.2.1-steamdeck-clang-pgo.AppImage"},
        {"name": "Eden-Linux-v0.2.1-steamdeck-gcc-standard.AppImage", "browser_download_url": "https://x/gcc"},
        {"name": "Eden-Linux-amd64-clang-pgo.AppImage.zsync", "browser_download_url": "https://x/amd64.zsync"},
        {"name": "Eden-Linux-v0.2.1-amd64-clang-pgo.AppImage", "browser_download_url": "https://x/amd64"}]}
    ]"#;

    #[test]
    fn picks_the_newest_stable_build_for_the_device() {
        let r = pick_release(RELEASES, "steamdeck").unwrap();
        assert_eq!(r.version, "0.2.1");
        assert_eq!(
            r.file_name,
            "Eden-Linux-v0.2.1-steamdeck-clang-pgo.AppImage"
        );
        assert!(
            r.zsync_url
                .ends_with("Eden-Linux-steamdeck-clang-pgo.AppImage.zsync")
        );
        assert_eq!(
            pick_release(RELEASES, "amd64").unwrap().url,
            "https://x/amd64"
        );
        assert!(pick_release(RELEASES, "rog-ally").is_err());
        assert!(pick_release("not json", "amd64").is_err());
        assert_eq!(variant(true), "steamdeck");
    }

    #[test]
    fn reads_the_zsync_header() {
        // The start of v0.2.1's Steam Deck .zsync, then binary block checksums.
        let mut z = b"zsync: 0.6.2\nFilename: Eden-Linux-v0.2.1-steamdeck-clang-pgo.AppImage\nBlocksize: 2048\nLength: 67544163\nHash-Lengths: 2,2,5\nURL: Eden-Linux-v0.2.1-steamdeck-clang-pgo.AppImage\nSHA-1: F388cd957caf934f2a9c33ad786ab7ef7775c85d\n\n".to_vec();
        z.extend([0xff, 0x00, 0x12]);
        assert_eq!(
            parse_zsync(&z),
            Some(ZsyncInfo {
                file_name: "Eden-Linux-v0.2.1-steamdeck-clang-pgo.AppImage".into(),
                length: 67544163,
                sha1: "f388cd957caf934f2a9c33ad786ab7ef7775c85d".into(),
            })
        );
        assert_eq!(
            parse_zsync(b"zsync: 0.6.2\nFilename: x\nLength: 1\n\n"),
            None
        );
        assert_eq!(parse_zsync(b"<html>not found</html>"), None);
    }

    #[test]
    fn sets_the_alternative_emulator_like_es_de() {
        assert_eq!(
            with_alternative_emulator(None, ES_DE_LABEL),
            "<?xml version=\"1.0\"?>\n<alternativeEmulator>\n\t<label>Eden (Standalone)</label>\n</alternativeEmulator>\n<gameList />\n"
        );
        let games = "<?xml version=\"1.0\"?>\n<gameList>\n\t<game>\n\t\t<path>./Celeste.nsp</path>\n\t</game>\n</gameList>\n";
        let with = with_alternative_emulator(Some(games), ES_DE_LABEL);
        assert_eq!(
            with,
            "<?xml version=\"1.0\"?>\n<alternativeEmulator>\n\t<label>Eden (Standalone)</label>\n</alternativeEmulator>\n<gameList>\n\t<game>\n\t\t<path>./Celeste.nsp</path>\n\t</game>\n</gameList>\n"
        );
        // An existing choice is replaced, and doing it again changes nothing.
        let ryu = with.replace("Eden (Standalone)", "Ryubing (Standalone)");
        assert_eq!(with_alternative_emulator(Some(&ryu), ES_DE_LABEL), with);
        assert_eq!(with_alternative_emulator(Some(&with), ES_DE_LABEL), with);
        // No declaration: the block goes first.
        assert!(
            with_alternative_emulator(Some("<gameList />\n"), ES_DE_LABEL)
                .starts_with("<alternativeEmulator>")
        );
    }

    #[test]
    fn choosing_backs_up_the_gamelist() {
        let d = tempfile::tempdir().unwrap();
        let gl = d.path().join("gamelists");
        let backups = d.path().join("backups");
        // No gamelist yet: made, nothing to back up.
        assert!(choose_emulator(&gl, "switch", ES_DE_LABEL, &backups).unwrap());
        assert!(!backups.exists());
        assert!(!choose_emulator(&gl, "switch", ES_DE_LABEL, &backups).unwrap());
        let path = gl.join("switch/gamelist.xml");
        let mine = "<?xml version=\"1.0\"?>\n<gameList>\n\t<game><path>./A.nsp</path></game>\n</gameList>\n";
        std::fs::write(&path, mine).unwrap();
        assert!(choose_emulator(&gl, "switch", ES_DE_LABEL, &backups).unwrap());
        let saved: Vec<_> = std::fs::read_dir(&backups).unwrap().flatten().collect();
        assert_eq!(saved.len(), 1);
        assert_eq!(std::fs::read_to_string(saved[0].path()).unwrap(), mine);
        assert!(std::fs::read_to_string(&path).unwrap().contains("./A.nsp"));
    }

    #[test]
    fn replaces_its_own_install_and_keeps_others() {
        let d = tempfile::tempdir().unwrap();
        let comps = d.path();
        let installed = Installed {
            version: "0.2.1".into(),
            file_name: "Eden.AppImage".into(),
        };
        let make = |name: &str, ours: bool| {
            let p = comps.join(name);
            std::fs::create_dir_all(p.join("app")).unwrap();
            std::fs::write(p.join("app/AppRun"), name).unwrap();
            if ours {
                write_launcher(&p, &installed).unwrap();
            }
            p
        };
        // Someone else's Eden: kept aside.
        make("eden", false);
        let part = make("eden.romulus-part", true);
        replace(comps, "eden", &part).unwrap();
        assert_eq!(
            std::fs::read_to_string(comps.join("eden/app/AppRun")).unwrap(),
            "eden.romulus-part"
        );
        let kept: Vec<String> = std::fs::read_dir(comps)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("eden.backup-"))
            .collect();
        assert_eq!(kept.len(), 1);
        // Romulus' own: replaced, nothing left over.
        let part = make("eden.romulus-part", true);
        std::fs::write(part.join("app/AppRun"), "second").unwrap();
        replace(comps, "eden", &part).unwrap();
        assert_eq!(
            std::fs::read_to_string(comps.join("eden/app/AppRun")).unwrap(),
            "second"
        );
        assert!(!comps.join("eden.romulus-old").exists());
        assert!(!part.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(comps.join("eden/component_launcher.sh"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o111, 0o111);
        }
    }

    #[test]
    fn status_tells_romulus_installs_apart() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(
            status(home.path()),
            Status {
                present: false,
                installed: None
            }
        );
        let dir = components_dir(home.path()).join("eden");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("component_launcher.sh"), "#!/bin/sh").unwrap();
        assert_eq!(status(home.path()).installed, None);
        assert!(status(home.path()).present);
        let i = Installed {
            version: "0.2.1".into(),
            file_name: "x".into(),
        };
        write_launcher(&dir, &i).unwrap();
        assert_eq!(status(home.path()).installed, Some(i));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unpacks_with_the_appimage_runtime() {
        // A stand-in AppImage: a script that makes squashfs-root/AppRun, like the runtime.
        let d = tempfile::tempdir().unwrap();
        let fake = d.path().join("Eden.AppImage");
        std::fs::write(
            &fake,
            "#!/bin/sh\n[ \"$1\" = --appimage-extract ] || exit 2\nmkdir -p squashfs-root\nprintf '#!/bin/sh\\n' > squashfs-root/AppRun\n",
        )
        .unwrap();
        unpack("Eden", &fake, d.path()).await.unwrap();
        assert!(d.path().join("app/AppRun").is_file());
        // Newer runtimes: AppDir, with squashfs-root linking to it.
        let d2 = tempfile::tempdir().unwrap();
        let linked = d2.path().join("Eden.AppImage");
        std::fs::write(
            &linked,
            "#!/bin/sh\nmkdir -p AppDir\nprintf '#!/bin/sh\\n' > AppDir/AppRun\nln -s ./AppDir squashfs-root\n",
        )
        .unwrap();
        unpack("Eden", &linked, d2.path()).await.unwrap();
        assert!(d2.path().join("app/AppRun").is_file());
        assert!(!d2.path().join("app").is_symlink());
        assert!(!d2.path().join("squashfs-root").exists());
        // Still open for writing for a moment: waited for.
        let d3 = tempfile::tempdir().unwrap();
        let busy = d3.path().join("Eden.AppImage");
        std::fs::copy(&fake, &busy).unwrap();
        let held = std::fs::OpenOptions::new()
            .append(true)
            .open(&busy)
            .unwrap();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            drop(held);
        });
        unpack("Eden", &busy, d3.path()).await.unwrap();
        assert!(d3.path().join("app/AppRun").is_file());
        let broken = d.path().join("Broken.AppImage");
        std::fs::write(&broken, "#!/bin/sh\necho 'not an AppImage' >&2\nexit 1\n").unwrap();
        let e = unpack("Eden", &broken, d.path())
            .await
            .unwrap_err()
            .to_string();
        assert!(e.contains("not an AppImage"), "{e}");
    }

    #[test]
    fn deck_controls_replace_only_keyboard_defaults() {
        // As Eden wrote it on the Deck: player 1 on the keyboard.
        let ini = "[Controls]\ntouch_from_button_maps\\size=1\nplayer_0_type\\default=true\nplayer_0_type=0\nplayer_0_button_a\\default=true\nplayer_0_button_a=\"engine:keyboard,code:67,toggle:0\"\nplayer_0_button_screenshot=\"engine:keyboard,code:0,toggle:0\"\n\n[Core]\nuse_multi_core=true\n";
        let out = with_deck_controls(ini).unwrap();
        assert!(out.contains(&format!(
            "player_0_button_a\\default=false\nplayer_0_button_a=\"button:1,guid:{STEAM_PAD},port:0,engine:sdl\""
        )));
        assert!(out.contains("player_0_button_zr=\"threshold:0.500000,axis:5,"));
        assert_eq!(out.matches("player_0_button_a=").count(), 1);
        assert_eq!(out.matches("player_0_type=").count(), 1);
        // Other settings stay, in their sections.
        assert!(out.contains("touch_from_button_maps\\size=1"));
        assert!(out.contains("player_0_button_screenshot=\"engine:keyboard,code:0"));
        assert!(out.contains("[Core]\nuse_multi_core=true"));
        assert!(out.find("player_0_button_a=").unwrap() < out.find("[Core]").unwrap());
        // Once on a controller (ours or the player's), it's left alone.
        assert_eq!(with_deck_controls(&out), None);
        // No config yet: just the controls.
        let fresh = with_deck_controls("").unwrap();
        assert!(fresh.starts_with("[Controls]\nplayer_0_type\\default=false\n"));
    }

    #[test]
    fn deck_controls_back_up_the_config() {
        let home = tempfile::tempdir().unwrap();
        let backups = home.path().join("backups");
        let cfg = home
            .path()
            .join(".var/app/net.retrodeck.retrodeck/config/eden/qt-config.ini");
        // Eden hasn't run: the file is made, nothing to back up.
        assert!(set_deck_controls(home.path(), &backups).unwrap());
        assert!(!backups.exists());
        assert!(!set_deck_controls(home.path(), &backups).unwrap());
        let mine = "[Controls]\nplayer_0_button_a=\"engine:keyboard,code:67,toggle:0\"\n";
        std::fs::write(&cfg, mine).unwrap();
        assert!(set_deck_controls(home.path(), &backups).unwrap());
        let saved: Vec<_> = std::fs::read_dir(&backups).unwrap().flatten().collect();
        assert_eq!(saved.len(), 1);
        assert_eq!(std::fs::read_to_string(saved[0].path()).unwrap(), mine);
    }
}
