//! Downloading a [`Plan`] onto the device, and removing it again.
//!
//! Each file goes to `<dest>.romulus-part` first. An interrupted download keeps its part
//! file and continues with an HTTP Range request next time. A finished file is checked
//! against RomM's size and SHA-1 before it is renamed into place, so RetroDECK never
//! sees a half-written game. Archives are the exception: RomM's hashes for a `.zip` or
//! `.7z` are of the files inside it, so an archive is checked by size, and a zip also by
//! its table of contents against RomM's list of members (names, sizes and CRCs).

use crate::plan::Plan;
use crate::{Error, Result};
use futures_util::StreamExt;
use romm_api::Client;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Kept free on the device after an install.
const SPACE_MARGIN: u64 = 64 * 1024 * 1024;
const PART_SUFFIX: &str = "romulus-part";

/// What an install put on the device (stored in the cache, used to remove it).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Installed {
    pub rom_id: i64,
    /// The system folder the install lives in; removal never goes outside it.
    pub system_dir: PathBuf,
    pub root: PathBuf,
    pub launch: PathBuf,
    pub files: Vec<PathBuf>,
    pub size_bytes: u64,
    /// Windows installer discs, unpacked (see [`crate::proton`]); `launch` is the
    /// installer on the first until the game is installed in its prefix.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub discs: Vec<PathBuf>,
}

fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(PART_SUFFIX);
    dest.with_file_name(name)
}

fn file_len(p: &Path) -> Option<u64> {
    std::fs::metadata(p)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
}

/// A file already in place with the right size counts as installed (hashing a multi-GB
/// disc image on every check would be too slow).
fn already_there(dest: &Path, size: u64) -> bool {
    file_len(dest).is_some_and(|l| size == 0 || l == size)
}

/// Is everything in `plan` already on disk?
pub fn is_installed(plan: &Plan) -> bool {
    plan.files
        .iter()
        .all(|f| already_there(&f.dest, f.file.file_size_bytes))
}

pub fn installed_record(plan: &Plan, system_dir: &Path) -> Installed {
    Installed {
        rom_id: plan.rom_id,
        system_dir: system_dir.to_path_buf(),
        root: plan.root.clone(),
        launch: plan.launch.clone(),
        files: plan.files.iter().map(|f| f.dest.clone()).collect(),
        size_bytes: plan.total_bytes,
        discs: vec![],
    }
}

/// Bytes still to download, counting partial downloads.
fn remaining(plan: &Plan) -> u64 {
    plan.files
        .iter()
        .filter(|f| !already_there(&f.dest, f.file.file_size_bytes))
        .map(|f| {
            f.file
                .file_size_bytes
                .saturating_sub(file_len(&part_path(&f.dest)).unwrap_or(0))
        })
        .sum()
}

async fn hash_existing(path: &Path, hasher: &mut Sha1) -> std::io::Result<()> {
    let mut f = tokio::fs::File::open(path).await?;
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        hasher.update(&buf[..n]);
    }
}

/// Free and total bytes of the drive holding `dir`.
#[cfg(feature = "desktop")]
pub fn space(dir: &Path) -> std::io::Result<(u64, u64)> {
    Ok((fs4::available_space(dir)?, fs4::total_space(dir)?))
}

/// Free bytes on the drive holding `dir`. Without the desktop feature the caller checks
/// space itself (the PS Vita asks its own system), so this never refuses.
fn available(dir: &Path) -> std::io::Result<u64> {
    #[cfg(feature = "desktop")]
    return fs4::available_space(dir);
    #[cfg(not(feature = "desktop"))]
    {
        let _ = dir;
        Ok(u64::MAX)
    }
}

/// Would `need` more bytes fit on a drive with `free` bytes, leaving the margin every
/// install keeps?
pub fn fits(need: u64, free: u64) -> bool {
    need + SPACE_MARGIN <= free
}

/// Download everything in `plan` that is not there yet. `progress(done, total)` covers
/// the whole install. Setting `cancel` stops it, keeping partial files for a resume.
pub async fn install(
    client: &Client,
    plan: &Plan,
    system_dir: &Path,
    cancel: &AtomicBool,
    progress: impl Fn(u64, u64),
) -> Result<Installed> {
    let total = plan.total_bytes;
    let need = remaining(plan);
    let free = available(system_dir)?;
    if !fits(need, free) {
        return Err(Error::NoSpace {
            need_mb: need.div_ceil(1 << 20),
            free_mb: free / (1 << 20),
        });
    }

    let mut done = total.saturating_sub(need);
    progress(done, total);
    for pf in &plan.files {
        let size = pf.file.file_size_bytes;
        if already_there(&pf.dest, size) {
            continue;
        }
        if let Some(dir) = pf.dest.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        let part = part_path(&pf.dest);
        let mut have = file_len(&part).unwrap_or(0);
        if have > size {
            // Bigger than the real file (or a file whose size RomM doesn't know): not
            // ours to continue.
            tokio::fs::remove_file(&part).await?;
            have = 0;
        }
        let want_sha1 = (!is_archive(&pf.file))
            .then_some(pf.file.sha1_hash.as_deref())
            .flatten()
            .filter(|h| h.len() == 40)
            .map(str::to_ascii_lowercase);
        let mut hasher = Sha1::new();

        if have > 0 && have == size {
            // All of it arrived, but Romulus was stopped before putting it in place. There
            // is nothing left to ask for: a Range past the end is refused with a 416.
            if want_sha1.is_some() {
                hash_existing(&part, &mut hasher).await?;
            }
        } else {
            let dl = client.download_file(&pf.file, have).await?;
            let mut out = if have > 0 && dl.partial {
                if want_sha1.is_some() {
                    hash_existing(&part, &mut hasher).await?;
                }
                tokio::fs::OpenOptions::new()
                    .append(true)
                    .open(&part)
                    .await?
            } else {
                // Fresh start (or the server ignored the Range request).
                done -= have;
                have = 0;
                tokio::fs::File::create(&part).await?
            };

            let mut stream = dl.response.bytes_stream();
            while let Some(chunk) = stream.next().await {
                if cancel.load(Ordering::Relaxed) {
                    out.flush().await?;
                    return Err(Error::Cancelled);
                }
                let chunk = chunk.map_err(romm_api::Error::from)?;
                if want_sha1.is_some() {
                    hasher.update(&chunk);
                }
                out.write_all(&chunk).await?;
                have += chunk.len() as u64;
                done += chunk.len() as u64;
                progress(done, total);
            }
            out.flush().await?;
            out.sync_all().await?;
        }

        let size_ok = size == 0 || have == size;
        let hash_ok = want_sha1
            .as_ref()
            .is_none_or(|w| hex::encode(hasher.finalize()) == *w);
        let members_ok = size_ok && hash_ok && zip_matches(&part, &pf.file).await;
        if !size_ok || !hash_ok || !members_ok {
            tracing::warn!(
                "{} failed its check (size {size_ok}, hash {hash_ok}, members {members_ok})",
                pf.file.file_name
            );
            let _ = tokio::fs::remove_file(&part).await;
            return Err(Error::Corrupt(pf.file.file_name.clone()));
        }
        tokio::fs::rename(&part, &pf.dest).await?;
        tracing::info!("downloaded {}", pf.dest.display());
    }
    Ok(installed_record(plan, system_dir))
}

/// Extensions RomM reads as archives (its `ARCHIVE_READERS` and single-file readers).
const ARCHIVE_EXTS: &[&str] = &["zip", "7z", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz"];

/// Is RomM's hash for this file one of its contents rather than of the file itself?
fn is_archive(file: &romm_api::RomFile) -> bool {
    let ext = Path::new(&file.file_name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    file.archive_members.as_ref().is_some_and(|m| !m.is_empty())
        || ARCHIVE_EXTS.contains(&ext.as_str())
}

/// Does the downloaded zip at `path` hold every member RomM lists for `file`, with the
/// same size and CRC? Reads only the zip's central directory. True when there is nothing
/// to compare (not a zip, no member list, or no zip support in this build).
async fn zip_matches(path: &Path, file: &romm_api::RomFile) -> bool {
    let Some(members) = file.archive_members.clone().filter(|m| !m.is_empty()) else {
        return true;
    };
    if !file.file_name.to_ascii_lowercase().ends_with(".zip") {
        return true;
    }
    #[cfg(feature = "desktop")]
    {
        let path = path.to_path_buf();
        tokio::task::spawn_blocking(move || zip_members_match(&path, &members))
            .await
            .unwrap_or(false)
    }
    #[cfg(not(feature = "desktop"))]
    {
        let _ = (path, members);
        true
    }
}

#[cfg(feature = "desktop")]
fn zip_members_match(path: &Path, members: &[romm_api::ArchiveMember]) -> bool {
    let Ok(f) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(mut zip) = zip::ZipArchive::new(std::io::BufReader::new(f)) else {
        return false;
    };
    let mut have = std::collections::HashMap::new();
    for i in 0..zip.len() {
        if let Ok(e) = zip.by_index_raw(i) {
            let (size, crc) = (e.size(), e.crc32());
            if let Ok(name) = e.name() {
                have.insert(name.into_owned(), (size, crc));
            }
        }
    }
    members.iter().all(|m| {
        let Some(&(size, crc)) = have.get(&m.name) else {
            return false;
        };
        let crc_ok = m
            .crc_hash
            .as_deref()
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .is_none_or(|want| want == crc);
        size == m.size && crc_ok
    })
}

/// Remove an install's files (and its folder once empty). Only paths inside its system
/// folder are touched; saves and states live elsewhere and are never affected.
pub fn remove(inst: &Installed) -> Result<()> {
    let inside = |p: &Path| p.starts_with(&inst.system_dir) && p != inst.system_dir;
    // A Vita archive's game, read before the archive goes, to find its `.psvita` file.
    #[cfg(feature = "desktop")]
    let vita_id = crate::vita::is_archive(&inst.system_dir, &inst.launch)
        .then(|| crate::vita::archive_title_id(&inst.launch).ok())
        .flatten();
    for f in &inst.files {
        if !inside(f) {
            return Err(Error::BadLayout(format!(
                "{} is outside {}",
                f.display(),
                inst.system_dir.display()
            )));
        }
        for p in [f.clone(), part_path(f)] {
            match std::fs::remove_file(&p) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
    // The `.psvita` file Romulus wrote for a Vita archive (the game stays in Vita3K).
    #[cfg(feature = "desktop")]
    if let Some(id) = &vita_id {
        crate::vita::remove_ticket(&inst.launch, id)?;
    }
    // Empty folders left behind, deepest first, up to and including the game folder.
    if inside(&inst.root) && inst.root.is_dir() {
        let mut dirs: Vec<PathBuf> = inst
            .files
            .iter()
            // Every folder up to the game's, also those that only hold folders.
            .flat_map(|f| f.ancestors().skip(1))
            .filter(|d| d.starts_with(&inst.root))
            .map(Path::to_path_buf)
            .collect();
        dirs.push(inst.root.clone());
        dirs.sort_by_key(|d| (std::cmp::Reverse(d.components().count()), d.clone()));
        dirs.dedup();
        for d in dirs {
            if inside(&d) && d.starts_with(&inst.root) {
                // Fails (and is left alone) when something else is still in it.
                let _ = std::fs::remove_dir(&d);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::plan;
    use romm_api::{Credentials, RomFiles, normalize_server_url};
    use serde_json::json;
    use wiremock::matchers::{header, path_regex};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn client(s: &MockServer) -> Client {
        let c = Client::new(normalize_server_url(&s.uri()).unwrap(), "t").unwrap();
        c.set_credentials(Some(Credentials::ClientToken {
            token: "rmm_t".into(),
            device_id: None,
            expires_at: None,
        }))
        .await;
        c
    }

    fn sha1(b: &[u8]) -> String {
        hex::encode(Sha1::digest(b))
    }

    fn rom(files: Vec<(i64, &str, &[u8])>) -> RomFiles {
        let files: Vec<_> = files
            .iter()
            .map(|(id, name, data)| {
                json!({"id": id, "file_name": name, "file_path": "roms/psx/Game (USA)",
                "file_size_bytes": data.len(), "category": "game", "sha1_hash": sha1(data)})
            })
            .collect();
        serde_json::from_value(
            json!({"id": 9, "fs_name": "Game (USA)", "fs_path": "roms/psx",
            "platform_fs_slug": "psx", "files": files}),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn installs_resumes_verifies_and_removes() {
        let s = MockServer::start().await;
        let disc = b"0123456789abcdef".to_vec();
        Mock::given(path_regex("/api/roms/1/files/content/.*"))
            .and(header("range", "bytes=6-"))
            .respond_with(
                ResponseTemplate::new(206)
                    .insert_header("content-range", "bytes 6-15/16")
                    .set_body_bytes(disc[6..].to_vec()),
            )
            .mount(&s)
            .await;
        Mock::given(path_regex("/api/roms/2/files/content/.*"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"FILE \"d.chd\"".to_vec()))
            .mount(&s)
            .await;
        let c = client(&s).await;
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("psx");
        std::fs::create_dir(&sys).unwrap();
        let r = rom(vec![
            (1, "Game (USA).chd", &disc),
            (2, "Game (USA).m3u", b"FILE \"d.chd\""),
        ]);
        let p = plan(&r, &sys).unwrap();
        assert!(!is_installed(&p));

        // Six bytes from an earlier, interrupted download.
        let game_dir = sys.join("Game (USA)");
        std::fs::create_dir_all(&game_dir).unwrap();
        std::fs::write(part_path(&game_dir.join("Game (USA).chd")), &disc[..6]).unwrap();

        let last = std::sync::Mutex::new((0, 0));
        let inst = install(&c, &p, &sys, &AtomicBool::new(false), |d, t| {
            *last.lock().unwrap() = (d, t)
        })
        .await
        .unwrap();
        assert_eq!(
            std::fs::read(game_dir.join("Game (USA).chd")).unwrap(),
            disc
        );
        assert_eq!(*last.lock().unwrap(), (p.total_bytes, p.total_bytes));
        assert!(is_installed(&p));
        assert_eq!(inst.launch, game_dir.join("Game (USA).m3u"));

        // A save next to the game is not ours: removal leaves it, and the folder with it.
        std::fs::write(game_dir.join("Game (USA).srm"), b"save").unwrap();
        remove(&inst).unwrap();
        assert!(!game_dir.join("Game (USA).chd").exists());
        assert!(game_dir.join("Game (USA).srm").exists());
        std::fs::remove_file(game_dir.join("Game (USA).srm")).unwrap();
        remove(&inst).unwrap();
        assert!(!game_dir.exists());
        assert!(sys.exists());
    }

    #[tokio::test]
    async fn finishes_a_file_that_was_fully_downloaded() {
        // Nothing is served: like RomM's 416, any request would fail the install.
        let s = MockServer::start().await;
        let c = client(&s).await;
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("psx");
        std::fs::create_dir_all(sys.join("Game (USA)")).unwrap();
        let data: &[u8] = b"0123456789abcdef";
        let p = plan(&rom(vec![(1, "Game (USA).chd", data)]), &sys).unwrap();
        let dest = p.files[0].dest.clone();

        std::fs::write(part_path(&dest), data).unwrap();
        install(&c, &p, &sys, &AtomicBool::new(false), |_, _| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), data);
        assert!(!part_path(&dest).exists());

        // The right size but the wrong bytes: still checked, and thrown away.
        std::fs::remove_file(&dest).unwrap();
        std::fs::write(part_path(&dest), b"XXXXXXXXXXXXXXXX").unwrap();
        let e = install(&c, &p, &sys, &AtomicBool::new(false), |_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(e, Error::Corrupt(_)));
        assert!(!dest.exists() && !part_path(&dest).exists());
    }

    #[test]
    fn removes_folders_that_only_hold_folders() {
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("ps3");
        let root = sys.join("Game");
        let trophy = root.join("PS3_GAME/TROPDIR/NPWR1/TROPHY.TRP");
        std::fs::create_dir_all(trophy.parent().unwrap()).unwrap();
        std::fs::write(&trophy, b"t").unwrap();
        remove(&Installed {
            rom_id: 1,
            system_dir: sys.clone(),
            root: root.clone(),
            launch: trophy.clone(),
            files: vec![trophy],
            size_bytes: 1,
            discs: vec![],
        })
        .unwrap();
        assert!(!root.exists() && sys.exists());
    }

    #[tokio::test]
    async fn corrupt_download_is_discarded() {
        let s = MockServer::start().await;
        Mock::given(path_regex("/api/roms/1/files/content/.*"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"XXXXXXXXXXXXXXXX".to_vec()))
            .mount(&s)
            .await;
        let c = client(&s).await;
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("psx");
        std::fs::create_dir(&sys).unwrap();
        let r = rom(vec![(1, "Game (USA).chd", b"0123456789abcdef")]);
        let p = plan(&r, &sys).unwrap();
        let e = install(&c, &p, &sys, &AtomicBool::new(false), |_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(e, Error::Corrupt(_)));
        assert!(!p.files[0].dest.exists());
        assert!(!part_path(&p.files[0].dest).exists());
    }

    /// A zip as RomM 5.4.1 describes it: its hashes are of the members, not the zip.
    #[cfg(feature = "desktop")]
    fn zip_rom(zip: &[u8], members: &[(&str, &[u8])]) -> RomFiles {
        let members: Vec<_> = members
            .iter()
            .map(|(n, d)| {
                json!({"name": n, "size": d.len(),
                       "crc_hash": format!("{:08x}", crc32fast_hash(d))})
            })
            .collect();
        serde_json::from_value(
            json!({"id": 9, "fs_name": "Downwell.zip", "fs_path": "roms/psvita",
            "platform_fs_slug": "psvita", "files": [{"id": 1, "file_name": "Downwell.zip",
            "file_path": "roms/psvita", "file_size_bytes": zip.len(), "category": "game",
            "sha1_hash": sha1(b"the members, not the zip"), "archive_members": members}]}),
        )
        .unwrap()
    }

    #[cfg(feature = "desktop")]
    fn crc32fast_hash(d: &[u8]) -> u32 {
        // CRC-32 (IEEE), as zip and RomM use it.
        let mut crc = !0u32;
        for &b in d {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    #[cfg(feature = "desktop")]
    fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        let mut z = zip::ZipWriter::new(&mut buf);
        for (n, d) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap();
        buf.into_inner()
    }

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn zips_are_checked_by_their_members_not_romms_hash() {
        let files: &[(&str, &[u8])] = &[("eboot.bin", b"game code"), ("sce_sys/param.sfo", b"sfo")];
        let good = make_zip(files);
        let s = MockServer::start().await;
        Mock::given(path_regex("/api/roms/1/files/content/.*"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(good.clone()))
            .mount(&s)
            .await;
        let c = client(&s).await;
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("psvita");
        std::fs::create_dir(&sys).unwrap();
        // RomM's sha1 is of the members: installing must not compare it with the zip's.
        let r = zip_rom(&good, files);
        let p = plan(&r, &sys).unwrap();
        install(&c, &p, &sys, &AtomicBool::new(false), |_, _| {})
            .await
            .unwrap();
        assert_eq!(std::fs::read(&p.files[0].dest).unwrap(), good);

        // Same size, different contents: caught by the members' CRCs.
        let other = make_zip(&[("eboot.bin", b"GAME CODE"), ("sce_sys/param.sfo", b"SFO")]);
        assert_eq!(other.len(), good.len());
        let s2 = MockServer::start().await;
        Mock::given(path_regex("/api/roms/1/files/content/.*"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(other))
            .mount(&s2)
            .await;
        let c2 = client(&s2).await;
        let sys2 = dir.path().join("psvita2");
        std::fs::create_dir(&sys2).unwrap();
        let p2 = plan(&r, &sys2).unwrap();
        let e = install(&c2, &p2, &sys2, &AtomicBool::new(false), |_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(e, Error::Corrupt(_)));
        assert!(!p2.files[0].dest.exists());
    }

    #[tokio::test]
    async fn cancel_keeps_the_part_file() {
        let s = MockServer::start().await;
        Mock::given(path_regex("/api/roms/1/files/content/.*"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(b"0123456789abcdef".to_vec()))
            .mount(&s)
            .await;
        let c = client(&s).await;
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("psx");
        std::fs::create_dir(&sys).unwrap();
        let r = rom(vec![(1, "Game (USA).chd", b"0123456789abcdef")]);
        let p = plan(&r, &sys).unwrap();
        let e = install(&c, &p, &sys, &AtomicBool::new(true), |_, _| {})
            .await
            .unwrap_err();
        assert!(matches!(e, Error::Cancelled));
        assert!(part_path(&p.files[0].dest).exists());
        assert!(!p.files[0].dest.exists());
    }

    #[test]
    fn remove_refuses_paths_outside_the_system_folder() {
        let inst = Installed {
            rom_id: 1,
            system_dir: PathBuf::from("/sd/roms/psx"),
            root: PathBuf::from("/sd/roms/psx/G"),
            launch: PathBuf::from("/sd/saves/psx/G.srm"),
            files: vec![PathBuf::from("/sd/saves/psx/G.srm")],
            size_bytes: 1,
            discs: vec![],
        };
        assert!(matches!(remove(&inst), Err(Error::BadLayout(_))));
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn removing_a_vita_archive_removes_its_psvita_file() {
        let dir = tempfile::tempdir().unwrap();
        let sys = dir.path().join("psvita");
        std::fs::create_dir(&sys).unwrap();
        let game = sys.join("Tearaway (USA).vpk");
        crate::vita::tests::archive(
            &game,
            &[(
                "sce_sys/param.sfo",
                &crate::sfo::tests::build(&[("TITLE_ID", "PCSA00099")]),
            )],
        );
        let other = sys.join("Other.psvita");
        std::fs::write(&other, "PCSE00001").unwrap();
        let ticket = crate::vita::write_ticket(&game, "PCSA00099").unwrap();
        let inst = Installed {
            rom_id: 1,
            system_dir: sys.clone(),
            root: game.clone(),
            launch: game.clone(),
            files: vec![game.clone()],
            size_bytes: 2,
            discs: vec![],
        };
        remove(&inst).unwrap();
        assert!(!game.exists());
        assert!(!ticket.exists());
        assert!(other.exists());
    }
}
