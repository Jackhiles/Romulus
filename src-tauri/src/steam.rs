//! "Add Romulus to Steam": one non-Steam shortcut for the app itself (never one per game).
//!
//! Ported from KlikCore2's `launcher/steam_shortcuts.rs`. Steam keeps shortcuts in
//! `userdata/<account>/config/shortcuts.vdf`, a binary key/value file. Steam reads it when
//! it starts and may write it back from memory, so it is only edited while Steam is closed.
//! In Desktop Mode Steam is closed and restarted around the edit; in Gaming Mode (where
//! closing Steam would close Romulus too) the user is asked to do it from Desktop Mode.
//!
//! The shortcut also gets library artwork (capsule, wide capsule, hero, logo and icon) in
//! `userdata/<account>/config/grid`, named after its app id. Artwork the user set
//! themselves is kept. The images come from `tools/steam-art/make.py`.

use crate::app::APP_NAME;
use std::path::{Path, PathBuf};

/// A binary VDF value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Map(Vec<(String, Value)>),
    Str(String),
    Int(u32),
    U64(u64),
}

fn read_cstr(b: &[u8], pos: &mut usize) -> Option<String> {
    let end = b.get(*pos..)?.iter().position(|&c| c == 0)? + *pos;
    let s = String::from_utf8_lossy(&b[*pos..end]).into_owned();
    *pos = end + 1;
    Some(s)
}

fn read_map(b: &[u8], pos: &mut usize) -> Option<Vec<(String, Value)>> {
    let mut out = Vec::new();
    loop {
        let t = *b.get(*pos)?;
        *pos += 1;
        if t == 8 {
            return Some(out);
        }
        let key = read_cstr(b, pos)?;
        let v = match t {
            0 => Value::Map(read_map(b, pos)?),
            1 => Value::Str(read_cstr(b, pos)?),
            2 => {
                let v = u32::from_le_bytes(b.get(*pos..*pos + 4)?.try_into().ok()?);
                *pos += 4;
                Value::Int(v)
            }
            7 => {
                let v = u64::from_le_bytes(b.get(*pos..*pos + 8)?.try_into().ok()?);
                *pos += 8;
                Value::U64(v)
            }
            _ => return None,
        };
        out.push((key, v));
    }
}

pub fn parse(b: &[u8]) -> Option<Vec<(String, Value)>> {
    let mut pos = 0;
    read_map(b, &mut pos)
}

fn write_map(m: &[(String, Value)], out: &mut Vec<u8>) {
    for (k, v) in m {
        out.push(match v {
            Value::Map(_) => 0,
            Value::Str(_) => 1,
            Value::Int(_) => 2,
            Value::U64(_) => 7,
        });
        out.extend_from_slice(k.as_bytes());
        out.push(0);
        match v {
            Value::Map(m) => write_map(m, out),
            Value::Str(s) => {
                out.extend_from_slice(s.as_bytes());
                out.push(0);
            }
            Value::Int(i) => out.extend_from_slice(&i.to_le_bytes()),
            Value::U64(i) => out.extend_from_slice(&i.to_le_bytes()),
        }
    }
    out.push(8);
}

pub fn serialize(root: &[(String, Value)]) -> Vec<u8> {
    let mut out = Vec::new();
    write_map(root, &mut out);
    out
}

/// The id Steam gives a non-Steam shortcut (also the name of its artwork files).
pub fn shortcut_app_id(exe: &str, name: &str) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(exe.as_bytes());
    h.update(name.as_bytes());
    h.finalize() | 0x8000_0000
}

fn quoted(p: &Path) -> String {
    format!("\"{}\"", p.display())
}

fn str_field(m: &[(String, Value)], key: &str) -> Option<String> {
    m.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .and_then(|(_, v)| match v {
            Value::Str(s) => Some(s.trim().to_string()),
            _ => None,
        })
}

/// What the shortcut starts: the AppImage, or `flatpak run <id>` for the Flatpak.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// Quoted, as Steam stores it.
    pub exe: String,
    pub start_dir: String,
    pub options: String,
    /// The Flatpak's app id, if it is one.
    pub flatpak: Option<String>,
}

impl Target {
    pub fn appimage(exe: &Path) -> Self {
        Self {
            exe: quoted(exe),
            start_dir: exe.parent().map(quoted).unwrap_or_default(),
            options: String::new(),
            flatpak: None,
        }
    }

    pub fn flatpak(id: &str) -> Self {
        Self {
            exe: "\"/usr/bin/flatpak\"".into(),
            start_dir: "\"/usr/bin\"".into(),
            options: format!("run {id}"),
            flatpak: Some(id.to_string()),
        }
    }

    /// This copy of Romulus.
    pub fn current() -> std::io::Result<Self> {
        if launcher::env::in_flatpak()
            && let Ok(id) = std::env::var("FLATPAK_ID")
        {
            return Ok(Self::flatpak(&id));
        }
        Ok(Self::appimage(&updater::program_path()?))
    }
}

/// Does this shortcut entry start `t` (Steam may store the exe with or without quotes)?
/// For the Flatpak the launch options must name it too, since every Flatpak shortcut
/// starts `/usr/bin/flatpak`.
fn launches(m: &[(String, Value)], t: &Target) -> bool {
    let e = str_field(m, "Exe").unwrap_or_default();
    let exe = e == t.exe || format!("\"{e}\"") == t.exe;
    exe && t.flatpak.as_ref().is_none_or(|id| {
        str_field(m, "LaunchOptions")
            .unwrap_or_default()
            .split_whitespace()
            .any(|w| w == id)
    })
}

/// Add (or update) the Romulus shortcut in a `shortcuts.vdf` image. Returns the new file
/// and the shortcut's app id.
pub fn add_to_vdf(
    existing: Option<&[u8]>,
    target: &Target,
    icon: Option<&Path>,
) -> Result<(Vec<u8>, u32), String> {
    let mut root = match existing {
        Some(b) if !b.is_empty() => parse(b).ok_or("Steam's shortcuts file couldn't be read")?,
        _ => Vec::new(),
    };
    if root.is_empty() {
        root.push(("shortcuts".into(), Value::Map(Vec::new())));
    }
    let Some((_, Value::Map(list))) = root
        .iter_mut()
        .find(|(k, _)| k.eq_ignore_ascii_case("shortcuts"))
    else {
        return Err("Steam's shortcuts file has an unexpected layout".into());
    };
    let id = shortcut_app_id(&target.exe, APP_NAME);
    let entry = vec![
        ("appid".to_string(), Value::Int(id)),
        ("appname".into(), Value::Str(APP_NAME.into())),
        ("Exe".into(), Value::Str(target.exe.clone())),
        ("StartDir".into(), Value::Str(target.start_dir.clone())),
        (
            "icon".into(),
            Value::Str(icon.map(|p| p.display().to_string()).unwrap_or_default()),
        ),
        ("ShortcutPath".into(), Value::Str(String::new())),
        ("LaunchOptions".into(), Value::Str(target.options.clone())),
        ("IsHidden".into(), Value::Int(0)),
        ("AllowDesktopConfig".into(), Value::Int(1)),
        ("AllowOverlay".into(), Value::Int(1)),
        ("OpenVR".into(), Value::Int(0)),
        ("Devkit".into(), Value::Int(0)),
        ("DevkitGameID".into(), Value::Str(String::new())),
        ("DevkitOverrideAppID".into(), Value::Int(0)),
        ("LastPlayTime".into(), Value::Int(0)),
        (
            "FlatpakAppID".into(),
            Value::Str(target.flatpak.clone().unwrap_or_default()),
        ),
        ("tags".into(), Value::Map(Vec::new())),
    ];
    let same = list
        .iter_mut()
        .find(|(_, v)| matches!(v, Value::Map(m) if launches(m, target)));
    match same {
        Some((_, v)) => *v = Value::Map(entry),
        None => {
            let next = list
                .iter()
                .filter_map(|(k, _)| k.parse::<usize>().ok())
                .max()
                .map_or(0, |n| n + 1);
            list.push((next.to_string(), Value::Map(entry)));
        }
    }
    Ok((serialize(&root), id))
}

fn steam_roots() -> Vec<PathBuf> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    vec![
        home.join(".steam/steam"),
        home.join(".local/share/Steam"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ]
}

/// The `userdata/<account>/config` folder of the account that last signed in to Steam.
pub fn user_config_dir() -> Option<PathBuf> {
    for root in steam_roots() {
        let userdata = root.join("userdata");
        // loginusers.vdf: "<SteamID64>" { ... "MostRecent" "1" ... }
        let mut recent = None;
        if let Ok(text) = std::fs::read_to_string(root.join("config").join("loginusers.vdf")) {
            let mut current: Option<u64> = None;
            for line in text.lines() {
                let parts: Vec<&str> = line.split('"').collect();
                if parts.len() == 3 && parts[1].len() == 17 {
                    current = parts[1].parse().ok();
                } else if parts.len() >= 5
                    && parts[1].eq_ignore_ascii_case("mostrecent")
                    && parts[3] == "1"
                {
                    recent = current;
                }
            }
        }
        if let Some(id64) = recent {
            let dir = userdata
                .join((id64.wrapping_sub(76_561_197_960_265_728) as u32).to_string())
                .join("config");
            if dir.is_dir() {
                return Some(dir);
            }
        }
        let newest = std::fs::read_dir(&userdata)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .chars()
                    .all(|c| c.is_ascii_digit())
                    && e.file_name() != "0"
            })
            .filter_map(|e| {
                Some((
                    e.path().join("config").metadata().ok()?.modified().ok()?,
                    e.path().join("config"),
                ))
            })
            .max_by_key(|(t, _)| *t);
        if let Some((_, dir)) = newest {
            return Some(dir);
        }
    }
    None
}

/// The app id of the shortcut in `vdf` that starts `target`, if there is one.
fn find_shortcut(vdf: &[(String, Value)], target: &Target) -> Option<u32> {
    let list = vdf.iter().find_map(|(k, v)| match v {
        Value::Map(list) if k.eq_ignore_ascii_case("shortcuts") => Some(list),
        _ => None,
    })?;
    list.iter().find_map(|(_, e)| match e {
        Value::Map(m) if launches(m, target) => Some(
            m.iter()
                .find_map(|(k, v)| match v {
                    Value::Int(id) if k.eq_ignore_ascii_case("appid") => Some(*id),
                    _ => None,
                })
                .unwrap_or_else(|| {
                    let name = str_field(m, "appname").unwrap_or_else(|| APP_NAME.into());
                    shortcut_app_id(&target.exe, &name)
                }),
        ),
        _ => None,
    })
}

/// The Steam config folder and app id of the shortcut that starts this copy of Romulus.
fn current_shortcut() -> Option<(PathBuf, u32)> {
    let target = Target::current().ok()?;
    let config = user_config_dir()?;
    let vdf = parse(&std::fs::read(config.join("shortcuts.vdf")).ok()?)?;
    let id = find_shortcut(&vdf, &target)?;
    Some((config, id))
}

/// Is there already a shortcut that starts this copy of Romulus?
pub fn has_shortcut() -> bool {
    current_shortcut().is_some()
}

/// Library artwork, by the suffix Steam expects after the app id.
const ARTWORK: [(&str, &[u8]); 5] = [
    ("p.png", include_bytes!("../icons/steam/capsule.png")),
    (".png", include_bytes!("../icons/steam/wide.png")),
    ("_hero.png", include_bytes!("../icons/steam/hero.png")),
    ("_logo.png", include_bytes!("../icons/steam/logo.png")),
    ("_icon.png", ICON_PNG),
];

/// SHA-256 of artwork that earlier versions added; it is replaced with today's.
const OLD_ARTWORK: &[&str] = &[
    // Until 0.21.0: a white R on orange and pink.
    "e2a668db4f93d0651b20965a53d704d9429013ba69b623bfdc3476047c89dd70",
    "2728bf241799f140ad85fb6eb173d23fe4d32990f02633c71592394c2ca66492",
    "2f536f17527c9fb5ba7abe058a23d90b6f59ab7ee5af9a928473a021d9d02079",
    "351e6768ebe749ec1113de649e8f4dfb161306d54b1737423796e9e56a709c2b",
    "49ee3d4bcc4116ec481e97873224a7027c5ae7075d24995d49b48ca3a416ae7c",
];

/// Did an earlier version of Romulus put this image here (and nobody changed it since)?
fn is_old_artwork(path: &Path) -> bool {
    use sha2::{Digest, Sha256};
    std::fs::read(path)
        .is_ok_and(|b| OLD_ARTWORK.contains(&hex::encode(Sha256::digest(&b)).as_str()))
}

/// Put the artwork for shortcut `app_id` in `config/grid`. Any image already there for
/// that slot (in any format: the user's own artwork) is left alone, except Romulus' old one. Returns how many
/// files were written. Steam picks them up without a restart.
pub fn write_artwork(config: &Path, app_id: u32) -> std::io::Result<usize> {
    let grid = config.join("grid");
    std::fs::create_dir_all(&grid)?;
    let mut written = 0;
    for (suffix, bytes) in ARTWORK {
        let stem = format!("{app_id}{}", suffix.trim_end_matches(".png"));
        let taken = ["png", "jpg", "jpeg", "webp", "ico"]
            .iter()
            .map(|ext| grid.join(format!("{stem}.{ext}")))
            .any(|p| p.exists() && !is_old_artwork(&p));
        if !taken {
            std::fs::write(grid.join(format!("{stem}.png")), bytes)?;
            written += 1;
        }
    }
    Ok(written)
}

/// At start-up: give an existing Romulus shortcut any artwork it is missing (shortcuts
/// added by versions before the artwork existed), and the new one after it changed.
pub fn ensure_artwork(data_dir: &Path) {
    if updater::is_dev_build() {
        return;
    }
    let Some((config, id)) = current_shortcut() else {
        return;
    };
    let icon = data_dir.join(SHORTCUT_ICON);
    if is_old_artwork(&icon)
        && let Err(e) = std::fs::write(&icon, ICON_PNG)
    {
        tracing::warn!("could not renew the Steam shortcut's icon: {e}");
    }
    match write_artwork(&config, id) {
        Ok(0) => {}
        Ok(n) => tracing::info!("added {n} artwork images to the Steam shortcut"),
        Err(e) => tracing::warn!("could not add Steam artwork: {e}"),
    }
}

pub fn steam_running() -> bool {
    // A Flatpak only sees its own processes: ask the host.
    if launcher::env::in_flatpak() {
        return launcher::host_command("pgrep")
            .args(["-x", "steam"])
            .stdout(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
    }
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            std::fs::read_to_string(e.path().join("comm"))
                .is_ok_and(|c| matches!(c.trim(), "steam" | "steamwebhelper"))
        })
}

/// Running inside Steam's Gaming Mode (where closing Steam would close Romulus too).
pub fn in_gaming_mode() -> bool {
    gaming_mode(
        std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref(),
        std::env::var_os("SteamGamepadUI").is_some(),
    )
}

/// The desktop's name decides. On a Deck, Steam sets `SteamGamepadUI` for what it starts in
/// Desktop Mode too, so that only counts when no desktop is named.
fn gaming_mode(desktop: Option<&str>, gamepad_ui: bool) -> bool {
    match desktop.map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => d.split(':').any(|d| d.eq_ignore_ascii_case("gamescope")),
        None => gamepad_ui,
    }
}

/// Ask Steam to close and wait (up to ~40 s) until it has.
fn shutdown_steam() -> bool {
    let _ = launcher::host_command("steam").arg("-shutdown").spawn();
    for _ in 0..80 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if !steam_running() {
            // Give it a moment to finish writing its files.
            std::thread::sleep(std::time::Duration::from_secs(1));
            return true;
        }
    }
    false
}

fn start_steam() {
    let _ = launcher::host_command("steam")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

/// The shortcut's icon, in the data folder.
const SHORTCUT_ICON: &str = "steam-icon.png";
const ICON_PNG: &[u8] = include_bytes!("../icons/icon.png");

/// Add Romulus to Steam (blocking: may wait for Steam to close). `data_dir` holds the icon
/// file the shortcut points to. Returns a message for the user.
pub fn add_romulus(data_dir: &Path) -> Result<String, String> {
    let target = Target::current().map_err(|e| e.to_string())?;
    if !launcher::env::in_flatpak() && updater::is_dev_build() {
        return Err("development builds can't be added to Steam; use the AppImage".into());
    }
    if in_gaming_mode() {
        return Err("switch to Desktop Mode and add Romulus from there (Steam has to be closed while its shortcut list is edited)".into());
    }
    let config = user_config_dir().ok_or("no Steam account found on this device")?;
    let icon = data_dir.join(SHORTCUT_ICON);
    let icon = std::fs::write(&icon, ICON_PNG).ok().map(|_| icon);

    let restart = steam_running();
    if restart && !shutdown_steam() {
        return Err("Steam didn't close; close it and try again".into());
    }
    let result = (|| {
        let file = config.join("shortcuts.vdf");
        let existing = std::fs::read(&file).ok();
        let (bytes, id) = add_to_vdf(existing.as_deref(), &target, icon.as_deref())?;
        if let Err(e) = write_artwork(&config, id) {
            tracing::warn!("could not add Steam artwork: {e}");
        }
        if let Some(old) = &existing {
            // Keep the user's original list once, before we ever touched it.
            let backup = config.join("shortcuts.vdf.romulus-backup");
            if !backup.exists() {
                std::fs::write(&backup, old).map_err(|e| e.to_string())?;
            }
        }
        let tmp = config.join("shortcuts.vdf.romulus-tmp");
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &file).map_err(|e| e.to_string())
    })();
    if restart {
        start_steam();
    }
    result?;
    tracing::info!("added {} {} to Steam", target.exe, target.options);
    Ok(format!(
        "{APP_NAME} was added to Steam. You'll find it under Non-Steam in your library."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaming_mode_is_told_by_the_desktop() {
        // (XDG_CURRENT_DESKTOP, SteamGamepadUI set, Gaming Mode?)
        for (desktop, gamepad_ui, expected) in [
            (Some("gamescope"), true, true),
            (Some("gamescope"), false, true),
            // Started by Steam in the Deck's Desktop Mode.
            (Some("KDE"), true, false),
            (Some("KDE"), false, false),
            (Some("ubuntu:GNOME"), true, false),
            (None, true, true),
            (Some(""), true, true),
            (None, false, false),
        ] {
            assert_eq!(
                gaming_mode(desktop, gamepad_ui),
                expected,
                "{desktop:?} {gamepad_ui}"
            );
        }
    }

    #[test]
    fn round_trip_and_idempotent_add() {
        let other = vec![(
            "shortcuts".to_string(),
            Value::Map(vec![(
                "0".into(),
                Value::Map(vec![
                    ("appname".into(), Value::Str("Other".into())),
                    ("Exe".into(), Value::Str("\"/usr/bin/other\"".into())),
                    ("LastPlayTime".into(), Value::Int(5)),
                ]),
            )]),
        )];
        let bytes = serialize(&other);
        assert_eq!(parse(&bytes).unwrap(), other);

        let exe = Target::appimage(Path::new("/home/deck/Applications/Romulus-x86_64.AppImage"));
        let (once, id) = add_to_vdf(Some(&bytes), &exe, None).unwrap();
        let (twice, id2) = add_to_vdf(Some(&once), &exe, None).unwrap();
        assert_eq!(id, id2);
        assert_eq!(
            once, twice,
            "adding again replaces the entry instead of duplicating it"
        );
        let Value::Map(list) = &parse(&twice).unwrap()[0].1 else {
            panic!()
        };
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].0, "1");
        assert!(id & 0x8000_0000 != 0);
    }

    #[test]
    fn finds_the_shortcut_and_its_id() {
        let exe = Target::appimage(Path::new("/home/deck/Applications/Romulus-x86_64.AppImage"));
        let (bytes, id) = add_to_vdf(None, &exe, None).unwrap();
        let vdf = parse(&bytes).unwrap();
        assert_eq!(find_shortcut(&vdf, &exe), Some(id));
        assert_eq!(
            find_shortcut(&vdf, &Target::appimage(Path::new("/other"))),
            None
        );
    }

    #[test]
    fn flatpak_shortcut_runs_the_flatpak_and_ignores_other_flatpaks() {
        // Another Flatpak game added to Steam the usual way.
        let other = vec![(
            "shortcuts".to_string(),
            Value::Map(vec![(
                "0".into(),
                Value::Map(vec![
                    ("appname".into(), Value::Str("Firefox".into())),
                    ("Exe".into(), Value::Str("\"/usr/bin/flatpak\"".into())),
                    (
                        "LaunchOptions".into(),
                        Value::Str("run org.mozilla.firefox".into()),
                    ),
                ]),
            )]),
        )];
        let t = Target::flatpak("io.github.jackhiles.romulus");
        let vdf = parse(&serialize(&other)).unwrap();
        assert_eq!(find_shortcut(&vdf, &t), None);
        let (bytes, id) = add_to_vdf(Some(&serialize(&other)), &t, None).unwrap();
        let vdf = parse(&bytes).unwrap();
        assert_eq!(find_shortcut(&vdf, &t), Some(id));
        let Value::Map(list) = &vdf[0].1 else {
            panic!()
        };
        assert_eq!(list.len(), 2, "Firefox's shortcut stays");
        let Value::Map(m) = &list[1].1 else { panic!() };
        assert_eq!(
            str_field(m, "LaunchOptions").as_deref(),
            Some("run io.github.jackhiles.romulus")
        );
        assert_eq!(
            str_field(m, "FlatpakAppID").as_deref(),
            Some("io.github.jackhiles.romulus")
        );
    }

    #[test]
    fn artwork_fills_gaps_and_keeps_custom_images() {
        let d = tempfile::tempdir().unwrap();
        let grid = d.path().join("grid");
        std::fs::create_dir_all(&grid).unwrap();
        std::fs::write(grid.join("123_hero.jpg"), b"mine").unwrap();
        assert_eq!(write_artwork(d.path(), 123).unwrap(), 4);
        for f in ["123p.png", "123.png", "123_logo.png", "123_icon.png"] {
            assert!(grid.join(f).is_file(), "{f}");
        }
        assert!(!grid.join("123_hero.png").exists());
        assert_eq!(std::fs::read(grid.join("123_hero.jpg")).unwrap(), b"mine");
        assert_eq!(write_artwork(d.path(), 123).unwrap(), 0);
    }

    #[test]
    fn artwork_of_today_is_not_taken_for_old() {
        let d = tempfile::tempdir().unwrap();
        for (i, (_, bytes)) in ARTWORK.iter().enumerate() {
            let p = d.path().join(i.to_string());
            std::fs::write(&p, bytes).unwrap();
            assert!(!is_old_artwork(&p), "{i}");
        }
    }

    #[test]
    fn empty_file_gets_a_list() {
        let (bytes, _) = add_to_vdf(
            None,
            &Target::appimage(Path::new("/x/Romulus.AppImage")),
            None,
        )
        .unwrap();
        let root = parse(&bytes).unwrap();
        assert_eq!(root[0].0, "shortcuts");
    }
}
