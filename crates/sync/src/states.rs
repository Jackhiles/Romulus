//! Save states: each state file of a game is synced on its own with RomM.
//!
//! States only load in the emulator (and usually the version) that made them, so only
//! states RomM got from the same emulator are used: ones made in RomM's web player, or
//! with another emulator, are left alone. RomM keeps every uploaded state (each gets a
//! timestamp tag), so an upload never replaces anything there; a download replaces the
//! Deck's file only after it was copied to the backups folder.
//!
//! The decision per file is like the save engine's, except that when both sides
//! changed the newer one wins (the other is backed up): states are snapshots the
//! player makes on purpose, not one save that progresses.

use crate::emulator::Emulator;
use crate::layout::{Dirs, cfg_value, ini_value};
use crate::run::stamp;
use crate::{Ctx, Error, Result};
use md5::{Digest, Md5};
use romm_api::ServerState;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Which files in a folder are this game's states.
#[derive(Debug, Clone, PartialEq)]
pub enum Pattern {
    /// RetroArch: `<stem>.state`, `<stem>.state<N>`, `<stem>.state.auto`.
    RetroArch { stem: String },
    /// `<prefix>…<suffix>`: PCSX2 `SLUS-21008 (CRC).01.p2s`, PPSSPP
    /// `ULUS10567_1.00_0.ppst`, DuckStation `SLUS-00553_1.sav`.
    Affix { prefix: String, suffix: String },
}

impl Pattern {
    pub fn matches(&self, name: &str) -> bool {
        match self {
            Pattern::RetroArch { stem } => name
                .strip_prefix(stem.as_str())
                .and_then(|r| r.strip_prefix(".state"))
                .is_some_and(|r| r == ".auto" || r.chars().all(|c| c.is_ascii_digit())),
            Pattern::Affix { prefix, suffix } => {
                name.len() > prefix.len() + suffix.len()
                    && name.starts_with(prefix.as_str())
                    && name.ends_with(suffix.as_str())
            }
        }
    }
}

impl Pattern {
    /// The slot a state file is for, as its emulator names it.
    pub fn slot(&self, name: &str) -> String {
        let id = match self {
            Pattern::RetroArch { .. } => match name.rsplit_once(".state") {
                Some((_, "")) => "0",
                Some((_, ".auto")) => "auto",
                Some((_, n)) => n,
                None => "",
            },
            Pattern::Affix { prefix, suffix } => name
                .strip_prefix(prefix.as_str())
                .and_then(|n| n.strip_suffix(suffix.as_str()))
                .and_then(|n| n.rsplit(['.', '_']).next())
                .unwrap_or_default(),
        };
        match id.parse::<u32>() {
            // PPSSPP counts from 0 in the file name and from 1 on screen.
            Ok(n) if name.ends_with(".ppst") => format!("Slot {}", n + 1),
            Ok(n) => format!("Slot {n}"),
            Err(_) if id == "auto" || id == "resume" => "Automatic".into(),
            Err(_) => name.to_string(),
        }
    }
}

/// Where a game's states are.
#[derive(Debug, Clone, PartialEq)]
pub struct StateSet {
    pub dir: PathBuf,
    pub pattern: Pattern,
    /// `emulator` on RomM.
    pub emulator: String,
}

/// RetroDECK's `states` folder, next to `saves`.
fn states_root(dirs: &Dirs) -> PathBuf {
    dirs.saves.with_file_name("states")
}

/// PS2 serial from RomM's memory card folder prefix (`BASLUS-21008` → `SLUS-21008`).
fn ps2_serial(save_target: Option<&str>) -> Option<String> {
    let t = save_target?;
    // B + region letter (A, E, I), then the disc serial.
    let s = if t.starts_with('B') { t.get(2..)? } else { t };
    (s.len() > 4 && s.contains('-')).then(|| s.to_string())
}

/// Where `emu` keeps the states of the game started from `launch`. Err says why they
/// aren't synced.
pub fn locate(
    emu: &Emulator,
    launch: &Path,
    dirs: &Dirs,
    save_target: Option<&str>,
) -> std::result::Result<StateSet, String> {
    let emulator = emu.romm_name();
    let set = |dir: PathBuf, pattern| {
        Ok(StateSet {
            dir,
            pattern,
            emulator: emulator.clone(),
        })
    };
    let affix = |prefix: String, suffix: &str| Pattern::Affix {
        prefix,
        suffix: suffix.to_string(),
    };
    let target = save_target.filter(|t| !t.is_empty());
    match emu {
        Emulator::RetroArch { core } => {
            let cfg = std::fs::read_to_string(&dirs.retroarch_cfg).unwrap_or_default();
            let by_core = crate::layout::core_folder(
                &cfg,
                "sort_savestates_enable",
                "sort_savestates_by_content_enable",
                dirs,
                core,
            )?;
            let dir = if cfg_value(&cfg, "savestates_in_content_dir").as_deref() == Some("true") {
                launch.parent().ok_or("game has no folder")?.to_path_buf()
            } else {
                let mut d = cfg_value(&cfg, "savestate_directory")
                    .filter(|d| !d.is_empty() && d != "default")
                    .map(|d| dirs.host_path(&d))
                    .unwrap_or_else(|| states_root(dirs));
                if cfg_value(&cfg, "sort_savestates_by_content_enable").as_deref() == Some("true") {
                    d = d.join(
                        launch
                            .parent()
                            .and_then(|p| p.file_name())
                            .ok_or("game has no folder")?,
                    );
                }
                if let Some(name) = by_core {
                    d = d.join(name);
                }
                d
            };
            let stem = launch
                .file_stem()
                .ok_or("game has no file name")?
                .to_string_lossy()
                .into_owned();
            set(dir, Pattern::RetroArch { stem })
        }
        Emulator::Pcsx2 => {
            let ini = std::fs::read_to_string(&dirs.pcsx2_ini).unwrap_or_default();
            let dir = ini_value(&ini, "Folders", "SaveStates")
                .filter(|p| Path::new(p).is_absolute())
                .map(PathBuf::from)
                .unwrap_or_else(|| dirs.pcsx2_states.clone());
            let serial = ps2_serial(target).ok_or("RomM doesn't know this game's PS2 serial")?;
            set(dir, affix(format!("{serial} ("), ".p2s"))
        }
        Emulator::Ppsspp => {
            let id = target.ok_or("RomM doesn't know this game's PSP ID")?;
            set(
                dirs.ppsspp_memstick.join("PSP/PPSSPP_STATE"),
                affix(format!("{id}_"), ".ppst"),
            )
        }
        Emulator::DuckStation => {
            let serial = target.ok_or("RomM doesn't know this game's PS1 serial")?;
            set(
                dirs.duckstation.join("savestates"),
                affix(format!("{serial}_"), ".sav"),
            )
        }
        Emulator::Dolphin => {
            // `GM8E01.s01` … `.s10` in Dolphin's StateSaves folder.
            let disc =
                crate::disc::read(launch).ok_or("Romulus couldn't read this game's disc ID")?;
            set(
                dirs.dolphin_user.join("StateSaves"),
                affix(format!("{}.s", disc.id), ""),
            )
        }
        Emulator::Cemu => Err("Cemu has no save states".into()),
        Emulator::Vita3k => Err("Vita3K has no save states".into()),
        Emulator::Rpcs3 => Err("state sync for RPCS3 isn't supported yet".into()),
        Emulator::Eden => Err("Eden has no save states".into()),
        Emulator::Lichii => Err("state sync for Lichii isn't supported yet".into()),
        Emulator::Other { label } => Err(format!("state sync for {label} isn't supported yet")),
    }
}

/// One state file as it was when last in sync.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StateRecord {
    /// md5 of the Deck's file.
    pub local: Option<String>,
    /// RomM's state as `id@updated_at`.
    pub server: Option<String>,
    #[serde(default)]
    pub synced_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateAction {
    Nothing,
    InSync,
    Upload,
    Download,
    /// Both changed (or never synced and both exist): compare, then the newer wins.
    Both,
}

pub fn decide(local: Option<&str>, server: Option<&str>, rec: Option<&StateRecord>) -> StateAction {
    use StateAction::*;
    match (local, server, rec) {
        (None, None, _) => Nothing,
        (Some(_), None, _) => Upload,
        (None, Some(_), _) => Download,
        (Some(_), Some(_), None) => Both,
        (Some(l), Some(s), Some(r)) => {
            let lc = r.local.as_deref() != Some(l);
            let sc = r.server.as_deref() != Some(s);
            match (lc, sc) {
                (false, false) => InSync,
                (true, false) => Upload,
                (false, true) => Download,
                (true, true) => Both,
            }
        }
    }
}

/// What a sync did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    pub uploaded: usize,
    pub downloaded: usize,
    /// New records by file name, to store.
    pub records: Vec<(String, StateRecord)>,
}

fn md5_file(p: &Path) -> std::io::Result<String> {
    Ok(hex::encode(Md5::digest(std::fs::read(p)?)))
}

/// The game's state files on the Deck: name → md5.
pub fn local_states(set: &StateSet) -> std::io::Result<HashMap<String, String>> {
    let mut out = HashMap::new();
    let Ok(rd) = std::fs::read_dir(&set.dir) else {
        return Ok(out);
    };
    for e in rd {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        if set.pattern.matches(&name) && e.file_type()?.is_file() {
            out.insert(name, md5_file(&e.path())?);
        }
    }
    Ok(out)
}

/// Names of the game's state files that changed since their last sync (no network).
pub fn changed_locally(
    set: &StateSet,
    records: &HashMap<String, StateRecord>,
) -> std::io::Result<Vec<String>> {
    let mut v: Vec<String> = local_states(set)?
        .into_iter()
        .filter(|(n, h)| records.get(n).and_then(|r| r.local.as_deref()) != Some(h.as_str()))
        .map(|(n, _)| n)
        .collect();
    v.sort();
    Ok(v)
}

/// Newest compatible state on RomM per file name.
fn server_states(list: Vec<ServerState>, set: &StateSet) -> HashMap<String, ServerState> {
    let mut out: HashMap<String, ServerState> = HashMap::new();
    for s in list {
        if s.emulator.as_deref() != Some(set.emulator.as_str()) {
            continue;
        }
        let name = s.base_name();
        if !set.pattern.matches(&name) {
            continue;
        }
        let newer = out
            .get(&name)
            .is_none_or(|o| (s.updated_at.as_str(), s.id) > (o.updated_at.as_str(), o.id));
        if newer {
            out.insert(name, s);
        }
    }
    out
}

/// Where a version of a state is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// In its slot on this device.
    Device,
    /// On RomM, by state ID.
    Romm { id: i64 },
    /// Replaced by Romulus, by backup folder name.
    Backup { label: String },
}

/// A version of one of the game's states, for the picker.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Version {
    pub source: Source,
    pub file_name: String,
    pub slot: String,
    /// When it was made or uploaded, in unix seconds.
    pub at: Option<i64>,
    pub size_bytes: u64,
    /// It is on this device and on RomM.
    pub synced: bool,
    /// Its picture on RomM (server path).
    pub screenshot: Option<String>,
}

/// Every version of the game's states: on this device, on RomM (`server`; from the same
/// emulator only) and in Romulus' backups. By slot, newest first, the device's own first.
pub fn versions(
    set: &StateSet,
    records: &HashMap<String, StateRecord>,
    server: Vec<ServerState>,
    backups: &Path,
    rom_id: i64,
) -> std::io::Result<Vec<Version>> {
    let mut out = Vec::new();
    let mut add = |source, name: &str, path: &Path| {
        out.push(Version {
            source,
            slot: set.pattern.slot(name),
            file_name: name.to_string(),
            at: local_time(path),
            size_bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
            synced: false,
            screenshot: None,
        });
    };
    let local = local_states(set)?;
    for name in local.keys() {
        add(Source::Device, name, &set.dir.join(name));
    }
    let dir = backups.join("states").join(rom_id.to_string());
    for b in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let label = b.file_name().to_string_lossy().into_owned();
        for f in std::fs::read_dir(b.path()).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            if set.pattern.matches(&name) {
                let label = label.clone();
                add(Source::Backup { label }, &name, &f.path());
            }
        }
    }
    for s in server {
        let name = s.base_name();
        if s.emulator.as_deref() != Some(set.emulator.as_str()) || !set.pattern.matches(&name) {
            continue;
        }
        let screenshot = s.screenshot.as_ref().map(|p| p.download_path.clone());
        // The one that is already in the slot is listed once, as the device's.
        let same = records.get(&name).is_some_and(|r| {
            r.server.as_deref() == Some(version(&s).as_str())
                && r.local.as_ref() == local.get(&name)
        });
        if same
            && let Some(v) = out
                .iter_mut()
                .find(|v| v.source == Source::Device && v.file_name == name)
        {
            v.synced = true;
            v.screenshot = screenshot;
            continue;
        }
        out.push(Version {
            source: Source::Romm { id: s.id },
            slot: set.pattern.slot(&name),
            file_name: name,
            at: server_time(&s.updated_at),
            size_bytes: s.file_size_bytes,
            synced: false,
            screenshot,
        });
    }
    out.sort_by(|a, b| {
        a.file_name
            .cmp(&b.file_name)
            .then((a.source != Source::Device).cmp(&(b.source != Source::Device)))
            .then(b.at.cmp(&a.at))
    });
    Ok(out)
}

/// Put a version of `name` into its slot; the state that is there is backed up first.
/// The next sync uploads it, so it becomes the newest on RomM too.
pub async fn put(
    ctx: &Ctx<'_>,
    rom_id: i64,
    set: &StateSet,
    name: &str,
    source: &Source,
) -> Result<()> {
    let plain = |s: &str| !s.is_empty() && !s.starts_with('.') && !s.contains(['/', '\\']);
    if !plain(name) || !set.pattern.matches(name) {
        return Err(Error::Io(std::io::Error::other("not a state of this game")));
    }
    let bytes = match source {
        Source::Device => return Ok(()),
        Source::Romm { id } => ctx.client.download_state(*id).await?,
        Source::Backup { label } if plain(label) => std::fs::read(
            ctx.backups
                .join("states")
                .join(rom_id.to_string())
                .join(label)
                .join(name),
        )?,
        Source::Backup { .. } => {
            return Err(Error::Io(std::io::Error::other("bad backup name")));
        }
    };
    let path = set.dir.join(name);
    replace(ctx, rom_id, set, name, &bytes, "before-switch", None)?;
    tracing::info!("put another version of {} in its slot", path.display());
    Ok(())
}

/// Write a state into its slot, after backing up what is there (and its thumbnail, which
/// no longer fits). `made`: when the state was made (unix seconds), if not just now, so
/// that the newest state can be told.
fn replace(
    ctx: &Ctx<'_>,
    rom_id: i64,
    set: &StateSet,
    name: &str,
    bytes: &[u8],
    reason: &str,
    made: Option<i64>,
) -> Result<()> {
    let path = set.dir.join(name);
    // One folder for the state and its thumbnail, also when the second changes in between.
    let label = format!("{}-{reason}", stamp());
    if path.is_file() {
        backup_file(ctx, rom_id, &label, name, &std::fs::read(&path)?)?;
    }
    std::fs::create_dir_all(&set.dir)?;
    let tmp = set.dir.join(format!("{name}.romulus-tmp"));
    std::fs::write(&tmp, bytes)?;
    if let Some(t) = made {
        set_time(&tmp, t)?;
    }
    std::fs::rename(&tmp, &path)?;
    let shot = format!("{name}.png");
    if let Ok(png) = std::fs::read(set.dir.join(&shot)) {
        backup_file(ctx, rom_id, &label, &shot, &png)?;
        std::fs::remove_file(set.dir.join(&shot))?;
    }
    Ok(())
}

fn version(s: &ServerState) -> String {
    format!("{}@{}", s.id, s.updated_at)
}

fn now() -> Option<String> {
    OffsetDateTime::now_utc().format(&Rfc3339).ok()
}

/// RomM's time ("2026-11-27T10:00:00" or with an offset) as unix seconds.
pub(crate) fn server_time(t: &str) -> Option<i64> {
    OffsetDateTime::parse(t, &Rfc3339)
        .or_else(|_| OffsetDateTime::parse(&format!("{t}Z"), &Rfc3339))
        .ok()
        .map(|t| t.unix_timestamp())
}

pub(crate) fn set_time(p: &Path, unix: i64) -> std::io::Result<()> {
    std::fs::File::options().write(true).open(p)?.set_modified(
        OffsetDateTime::from_unix_timestamp(unix).map_or_else(
            |_| std::time::SystemTime::now(),
            std::time::SystemTime::from,
        ),
    )
}

fn local_time(p: &Path) -> Option<i64> {
    let t = std::fs::metadata(p).and_then(|m| m.modified()).ok()?;
    Some(OffsetDateTime::from(t).unix_timestamp())
}

/// Copy a file into `<backups>/states/<rom>/<label>/`; the label is `<time>-<reason>`.
fn backup_file(ctx: &Ctx<'_>, rom_id: i64, label: &str, name: &str, bytes: &[u8]) -> Result<()> {
    let dir = ctx
        .backups
        .join("states")
        .join(rom_id.to_string())
        .join(label);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join(name), bytes)?;
    Ok(())
}

/// Copy the game's states on this device to the backups, before one of them is replaced by
/// the emulator. A state that has a copy already is skipped.
pub fn keep(set: &StateSet, backups: &Path, rom_id: i64, reason: &str) -> std::io::Result<usize> {
    let root = backups.join("states").join(rom_id.to_string());
    let folders: Vec<PathBuf> = std::fs::read_dir(&root)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    let Ok(rd) = std::fs::read_dir(&set.dir) else {
        return Ok(0);
    };
    let to = root.join(format!("{}-{reason}", stamp()));
    let mut kept = 0;
    for e in rd {
        let e = e?;
        let name = e.file_name();
        let meta = e.metadata()?;
        if !meta.is_file() || !set.pattern.matches(&name.to_string_lossy()) {
            continue;
        }
        let made = meta.modified()?;
        // `keep` gives its copies the state's own time.
        let same = |dir: &PathBuf| {
            std::fs::metadata(dir.join(&name))
                .is_ok_and(|m| m.len() == meta.len() && m.modified().is_ok_and(|t| t == made))
        };
        if folders.iter().any(same) {
            continue;
        }
        std::fs::create_dir_all(&to)?;
        std::fs::copy(e.path(), to.join(&name))?;
        std::fs::File::options()
            .write(true)
            .open(to.join(&name))?
            .set_modified(made)?;
        kept += 1;
    }
    Ok(kept)
}

/// When the newest of the game's states was made.
pub fn newest(set: &StateSet) -> Option<std::time::SystemTime> {
    std::fs::read_dir(&set.dir)
        .ok()?
        .flatten()
        .filter(|e| set.pattern.matches(&e.file_name().to_string_lossy()))
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .max()
}

/// Sync the game's states. Before playing (`before`), RomM's newer states come down;
/// after, only the Deck's changes go up (a newer RomM state waits for the next start).
pub async fn sync(
    ctx: &Ctx<'_>,
    rom_id: i64,
    set: &StateSet,
    records: &HashMap<String, StateRecord>,
    before: bool,
) -> Result<Summary> {
    let local = local_states(set)?;
    if !before
        && local
            .iter()
            .all(|(n, h)| records.get(n).and_then(|r| r.local.as_deref()) == Some(h.as_str()))
    {
        return Ok(Summary::default());
    }
    let server = server_states(ctx.client.states(rom_id).await?, set);
    let mut names: Vec<&String> = local.keys().chain(server.keys()).collect();
    names.sort();
    names.dedup();
    let mut sum = Summary::default();
    for name in names {
        let path = set.dir.join(name);
        let l = local.get(name).map(String::as_str);
        let s = server.get(name);
        let ver = s.map(version);
        let mut action = decide(l, ver.as_deref(), records.get(name));
        let mut server_bytes = None;
        if action == StateAction::Both {
            let srv = s.ok_or(Error::Inconsistent)?;
            let bytes = ctx.client.download_state(srv.id).await?;
            action = if Some(hex::encode(Md5::digest(&bytes)).as_str()) == l {
                StateAction::InSync
            } else if server_time(&srv.updated_at) > local_time(&path) {
                StateAction::Download
            } else {
                StateAction::Upload
            };
            server_bytes = Some(bytes);
        }
        if action == StateAction::Download && !before {
            continue;
        }
        let rec = match action {
            StateAction::Nothing => continue,
            StateAction::InSync => StateRecord {
                local: l.map(str::to_string),
                server: ver,
                synced_at: now(),
            },
            StateAction::Upload => {
                let bytes = std::fs::read(&path)?;
                if let Some(old) = &server_bytes {
                    // RomM keeps it too, but keep the replaced version where restores are.
                    backup_file(ctx, rom_id, &format!("{}-romm-version", stamp()), name, old)?;
                }
                let up = ctx
                    .client
                    .upload_state(
                        rom_id,
                        &set.emulator,
                        name,
                        bytes,
                        // RetroArch's thumbnail.
                        std::fs::read(set.dir.join(format!("{name}.png"))).ok(),
                    )
                    .await?;
                tracing::info!("uploaded state {name} for rom {rom_id}");
                sum.uploaded += 1;
                StateRecord {
                    local: l.map(str::to_string),
                    server: Some(version(&up)),
                    synced_at: now(),
                }
            }
            StateAction::Download => {
                let srv = s.ok_or(Error::Inconsistent)?;
                let bytes = match server_bytes {
                    Some(b) => b,
                    None => ctx.client.download_state(srv.id).await?,
                };
                replace(
                    ctx,
                    rom_id,
                    set,
                    name,
                    &bytes,
                    "before-download",
                    server_time(&srv.updated_at),
                )?;
                tracing::info!("restored state {name} for rom {rom_id} from RomM");
                sum.downloaded += 1;
                StateRecord {
                    local: Some(hex::encode(Md5::digest(&bytes))),
                    server: ver,
                    synced_at: now(),
                }
            }
            StateAction::Both => unreachable!("resolved above"),
        };
        sum.records.push((name.clone(), rec));
    }
    Ok(sum)
}

#[cfg(test)]
mod tests {
    use super::*;
    use StateAction::*;

    /// (name, Deck md5, RomM version, last sync, expected)
    type Case = (
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        Option<StateRecord>,
        StateAction,
    );

    #[test]
    fn keeps_each_state_once() {
        let t = tempfile::tempdir().unwrap();
        let set = StateSet {
            dir: t.path().join("states"),
            pattern: Pattern::Affix {
                prefix: "SMNE01.s".into(),
                suffix: String::new(),
            },
            emulator: "dolphin".into(),
        };
        let backups = t.path().join("backups");
        assert_eq!(keep(&set, &backups, 7, "before-saving").unwrap(), 0);
        assert_eq!(newest(&set), None);
        std::fs::create_dir_all(&set.dir).unwrap();
        std::fs::write(set.dir.join("SMNE01.s01"), "one").unwrap();
        std::fs::write(set.dir.join("OTHER1.s01"), "not this game").unwrap();
        assert!(newest(&set).is_some());
        assert_eq!(keep(&set, &backups, 7, "a").unwrap(), 1);
        assert_eq!(keep(&set, &backups, 7, "b").unwrap(), 0, "has a copy");
        std::fs::write(set.dir.join("SMNE01.s01"), "three").unwrap();
        assert_eq!(keep(&set, &backups, 7, "c").unwrap(), 1);
        let mut all: Vec<String> = std::fs::read_dir(backups.join("states/7"))
            .unwrap()
            .flatten()
            .map(|d| std::fs::read_to_string(d.path().join("SMNE01.s01")).unwrap())
            .collect();
        all.sort();
        assert_eq!(all, ["one", "three"]);
    }

    #[test]
    fn every_case() {
        let rec = |l: &str, s: &str| StateRecord {
            local: Some(l.into()),
            server: Some(s.into()),
            synced_at: None,
        };
        let r = rec("a", "1@t");
        #[rustfmt::skip]
        let cases: Vec<Case> = vec![
            ("nothing anywhere",            None,      None,        None,            Nothing),
            ("only on the Deck",            Some("a"), None,        None,            Upload),
            ("only on RomM",                None,      Some("1@t"), None,            Download),
            ("deleted on the Deck",         None,      Some("1@t"), Some(r.clone()), Download),
            ("both, never synced",          Some("a"), Some("1@t"), None,            Both),
            ("nothing changed",             Some("a"), Some("1@t"), Some(r.clone()), InSync),
            ("saved on the Deck",           Some("b"), Some("1@t"), Some(r.clone()), Upload),
            ("saved on another device",     Some("a"), Some("2@u"), Some(r.clone()), Download),
            ("saved on both",               Some("b"), Some("2@u"), Some(r.clone()), Both),
        ];
        for (name, l, s, rec, want) in cases {
            assert_eq!(decide(l, s, rec.as_ref()), want, "{name}");
        }
    }

    #[test]
    fn names_slots_as_the_emulator_does() {
        let ra = Pattern::RetroArch { stem: "G".into() };
        assert_eq!(ra.slot("G.state"), "Slot 0");
        assert_eq!(ra.slot("G.state12"), "Slot 12");
        assert_eq!(ra.slot("G.state.auto"), "Automatic");
        let affix = |p: &str, s: &str| Pattern::Affix {
            prefix: p.into(),
            suffix: s.into(),
        };
        let ps2 = affix("SLUS-21008 (", ".p2s");
        assert_eq!(ps2.slot("SLUS-21008 (1A2B3C4D).01.p2s"), "Slot 1");
        assert_eq!(ps2.slot("SLUS-21008 (1A2B3C4D).resume.p2s"), "Automatic");
        assert_eq!(affix("U1_", ".ppst").slot("U1_1.00_0.ppst"), "Slot 1");
        assert_eq!(affix("S1_", ".sav").slot("S1_resume.sav"), "Automatic");
        assert_eq!(affix("S1_", ".sav").slot("S1_3.sav"), "Slot 3");
        assert_eq!(affix("GM8E01.s", "").slot("GM8E01.s02"), "Slot 2");
    }

    #[tokio::test]
    async fn lists_versions_and_puts_one_back() {
        let d = tempfile::tempdir().unwrap();
        let set = StateSet {
            dir: d.path().join("states"),
            pattern: Pattern::RetroArch { stem: "G".into() },
            emulator: "retroarch-mgba".into(),
        };
        std::fs::create_dir_all(&set.dir).unwrap();
        std::fs::write(set.dir.join("G.state"), b"now").unwrap();
        std::fs::write(set.dir.join("G.state.png"), b"png").unwrap();
        let backups = d.path().join("backups");
        let old = backups.join("states/7/1-before-download");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("G.state"), b"old").unwrap();
        let srv = |id: i64, at: &str, emu: &str| ServerState {
            id,
            rom_id: 7,
            file_name: "G [2026-01-15 23-09-20-955].state".into(),
            emulator: Some(emu.into()),
            file_size_bytes: 3,
            updated_at: at.into(),
            screenshot: None,
        };
        let server = vec![
            srv(1, "2026-01-15T23:09:20", "retroarch-mgba"),
            srv(2, "2026-02-15T23:09:20", "retroarch-mgba"),
            srv(3, "2026-02-16T23:09:20", "emulatorjs"),
        ];
        let rec = StateRecord {
            local: Some(hex::encode(Md5::digest(b"now"))),
            server: Some(version(&server[1])),
            synced_at: None,
        };
        let recs = HashMap::from([("G.state".to_string(), rec)]);
        let v = versions(&set, &recs, server, &backups, 7).unwrap();
        let backup = Source::Backup {
            label: "1-before-download".into(),
        };
        let sources: Vec<_> = v.iter().map(|v| v.source.clone()).collect();
        assert_eq!(
            sources,
            [Source::Device, backup.clone(), Source::Romm { id: 1 }]
        );
        assert!(v[0].synced);

        let client = romm_api::Client::new("http://127.0.0.1:9".parse().unwrap(), "test").unwrap();
        let ctx = Ctx {
            client: &client,
            device_id: None,
            backups: &backups,
        };
        put(&ctx, 7, &set, "G.state", &backup).await.unwrap();
        assert_eq!(std::fs::read(set.dir.join("G.state")).unwrap(), b"old");
        assert!(!set.dir.join("G.state.png").exists());
        // What was there (and its picture) is a backup now, and the sync will upload.
        let v = versions(&set, &recs, vec![], &backups, 7).unwrap();
        let Some(Source::Backup { label }) = v
            .iter()
            .map(|v| &v.source)
            .find(|s| matches!(s, Source::Backup { label } if label.ends_with("before-switch")))
        else {
            panic!("no backup of the replaced state");
        };
        let kept = backups.join("states/7").join(label);
        assert_eq!(std::fs::read(kept.join("G.state")).unwrap(), b"now");
        assert_eq!(std::fs::read(kept.join("G.state.png")).unwrap(), b"png");
        assert_eq!(changed_locally(&set, &recs).unwrap(), ["G.state"]);
        for bad in ["../G.state", "H.state", ""] {
            assert!(put(&ctx, 7, &set, bad, &backup).await.is_err());
        }
    }

    #[test]
    fn patterns() {
        let ra = Pattern::RetroArch {
            stem: "Alundra (USA)".into(),
        };
        for n in [
            "Alundra (USA).state",
            "Alundra (USA).state3",
            "Alundra (USA).state.auto",
        ] {
            assert!(ra.matches(n), "{n}");
        }
        for n in [
            "Alundra (USA).state.png",
            "Alundra (USA) (Rev 1).state",
            "Alundra (USA).srm",
        ] {
            assert!(!ra.matches(n), "{n}");
        }
        let p2 = Pattern::Affix {
            prefix: "SLUS-21008 (".into(),
            suffix: ".p2s".into(),
        };
        assert!(p2.matches("SLUS-21008 (1A2B3C4D).01.p2s"));
        assert!(!p2.matches("SLUS-21008 (1A2B3C4D).01.p2s.backup"));
        assert!(!p2.matches("SLUS-21009 (1A2B3C4D).01.p2s"));
        assert_eq!(
            ps2_serial(Some("BASLUS-21008")).as_deref(),
            Some("SLUS-21008")
        );
        assert_eq!(
            ps2_serial(Some("BESLES-50330")).as_deref(),
            Some("SLES-50330")
        );
        assert_eq!(ps2_serial(None), None);
    }

    #[test]
    fn locates_each_emulators_states() {
        let d = tempfile::tempdir().unwrap();
        let cfg = d.path().join("retroarch.cfg");
        // RetroDECK 0.10.10b's settings on the Deck.
        std::fs::write(
            &cfg,
            "savestate_directory = \"/sd/retrodeck/states\"\nsort_savestates_by_content_enable = \"true\"\nsort_savestates_enable = \"false\"\nsavestates_in_content_dir = \"false\"\n",
        )
        .unwrap();
        let ini = d.path().join("PCSX2.ini");
        // Absolute paths have a drive on Windows.
        let ps2 = if cfg!(windows) {
            "C:/sd/retrodeck/states/ps2/pcsx2"
        } else {
            "/sd/retrodeck/states/ps2/pcsx2"
        };
        std::fs::write(&ini, format!("[Folders]\nSaveStates = {ps2}\n")).unwrap();
        let dirs = Dirs {
            saves: PathBuf::from("/sd/retrodeck/saves"),
            retroarch_info: PathBuf::from("/x"),
            pcsx2_cards: PathBuf::from("/x"),
            pcsx2_states: PathBuf::from("/x"),
            duckstation_cards: PathBuf::from("/x"),
            rpcs3_saves: PathBuf::from("/x"),
            retroarch_cfg: cfg,
            pcsx2_ini: ini,
            ppsspp_memstick: PathBuf::from("/cfg/ppsspp"),
            duckstation: PathBuf::from("/cfg/duckstation"),
            duckstation_gamedb: PathBuf::from("/x"),
            dolphin_ini: PathBuf::from("/x"),
            dolphin_user: PathBuf::from("/data/dolphin-emu"),
            cemu_settings: PathBuf::from("/x"),
            azahar_settings: PathBuf::from("/x"),
            vita3k_config: PathBuf::from("/x"),
            rpcs3_vfs: PathBuf::from("/x"),
            eden_config: PathBuf::from("/x"),
            eden_data: PathBuf::from("/x"),
            lichii_config: PathBuf::from("/x"),
            lichii_data: PathBuf::from("/x"),
            flatpak_data: PathBuf::from("/data"),
            home: PathBuf::from("/home/deck"),
        };
        let swan = Emulator::RetroArch {
            core: "swanstation".into(),
        };
        let mgs = Path::new("/sd/retrodeck/roms/psx/MGS (USA)/MGS (USA).m3u");
        let s = locate(&swan, mgs, &dirs, None).unwrap();
        assert_eq!(s.dir, PathBuf::from("/sd/retrodeck/states/MGS (USA)"));
        assert_eq!(s.emulator, "retroarch-swanstation");
        // RetroDECK in the home folder: RetroArch shortens that to `~`.
        let text = std::fs::read_to_string(&dirs.retroarch_cfg).unwrap();
        std::fs::write(&dirs.retroarch_cfg, text.replace("/sd/", "~/")).unwrap();
        let s = locate(&swan, mgs, &dirs, None).unwrap();
        assert_eq!(s.dir, Path::new("/home/deck/retrodeck/states/MGS (USA)"));
        let kd = Path::new("/sd/retrodeck/roms/ps2/Katamari.chd");
        let s = locate(&Emulator::Pcsx2, kd, &dirs, Some("BASLUS-21008")).unwrap();
        assert_eq!(s.dir, PathBuf::from(ps2));
        assert!(s.pattern.matches("SLUS-21008 (ABCD1234).01.p2s"));
        let s = locate(&Emulator::Ppsspp, kd, &dirs, Some("ULUS10567")).unwrap();
        assert_eq!(s.dir, PathBuf::from("/cfg/ppsspp/PSP/PPSSPP_STATE"));
        assert!(s.pattern.matches("ULUS10567_1.00_0.ppst"));
        let s = locate(&Emulator::DuckStation, mgs, &dirs, Some("SLUS-00594")).unwrap();
        assert_eq!(s.dir, PathBuf::from("/cfg/duckstation/savestates"));
        assert!(s.pattern.matches("SLUS-00594_resume.sav"));
        assert!(locate(&Emulator::DuckStation, mgs, &dirs, None).is_err());
    }
}
