//! Disk cache for cover art and other server assets, with a size limit.

use crate::Result;
use romm_api::Client;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

/// Tries per asset: RomM (behind a proxy) sometimes stalls or answers 5xx under load.
const ATTEMPTS: u32 = 3;
/// How long to wait for the server to start answering before trying again. The body may
/// take longer (a manual is a big PDF); the client's read timeout covers that.
const FIRST_BYTE: Duration = Duration::from_secs(20);
/// Refresh a used file's time at most this often, so browsing doesn't write to disk on
/// every tile.
const TOUCH_AFTER: Duration = Duration::from_secs(6 * 3600);
/// Background warming fills the cache only up to this share of its limit, leaving room
/// for screenshots and big covers.
const WARM_SHARE: f64 = 0.8;

pub struct CoverCache {
    dir: PathBuf,
    max_bytes: u64,
}

impl CoverCache {
    pub fn new(dir: PathBuf, max_bytes: u64) -> Self {
        Self { dir, max_bytes }
    }

    /// File name for a server path. RomM puts `?ts=<updated_at>` on cover paths, so a
    /// changed cover gets a new name and old files age out.
    fn file_for(&self, server_path: &str) -> PathBuf {
        let hash = hex::encode(&Sha256::digest(server_path.as_bytes())[..12]);
        let clean = server_path.split('?').next().unwrap_or_default();
        let ext = Path::new(clean)
            .extension()
            .and_then(|e| e.to_str())
            .filter(|e| e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()))
            .unwrap_or("img");
        self.dir.join(format!("{hash}.{ext}"))
    }

    /// Cached file for `server_path`, if it is on disk already. Marks it as used, so
    /// pruning removes what nobody looked at rather than what was downloaded first.
    pub fn cached(&self, server_path: &str) -> Option<PathBuf> {
        let f = self.file_for(server_path);
        let m = std::fs::metadata(&f).ok().filter(|m| m.is_file())?;
        touch(&f, &m);
        Some(f)
    }

    /// Whether `server_path` is on disk, without marking it as used.
    fn has(&self, server_path: &str) -> bool {
        self.file_for(server_path).is_file()
    }

    /// Local file for `server_path`, downloading it if needed. Network and server errors
    /// are retried a couple of times; a missing asset (404) is not.
    pub async fn get(&self, client: &Client, server_path: &str) -> Result<PathBuf> {
        if let Some(f) = self.cached(server_path) {
            return Ok(f);
        }
        let file = self.file_for(server_path);
        let mut attempt = 0;
        let bytes = loop {
            attempt += 1;
            // Only the wait for an answer is timed here: a big body (a manual) can take
            // much longer to arrive, and the client's read timeout catches a stall.
            let r = match tokio::time::timeout(FIRST_BYTE, client.asset_response(server_path)).await
            {
                Ok(Ok(resp)) => resp.bytes().await.map_err(|e| crate::Error::Api(e.into())),
                Ok(Err(e)) => Err(e.into()),
                Err(_) => Err(crate::Error::Timeout),
            };
            match r {
                Ok(b) => break b,
                Err(e) if attempt < ATTEMPTS && e.is_transient() => {
                    tracing::debug!("asset {server_path}: {e}; trying again");
                    tokio::time::sleep(Duration::from_millis(500 * 3u64.pow(attempt - 1))).await;
                }
                Err(e) => return Err(e),
            }
        };
        tokio::fs::create_dir_all(&self.dir).await?;
        // Unique per download: two requests for one cover must not share a temp file.
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = file.with_extension(format!("part{}-{n}", std::process::id()));
        tokio::fs::write(&tmp, &bytes).await?;
        tokio::fs::rename(&tmp, &file).await?;
        Ok(file)
    }

    /// Total size of the files in the cache.
    fn size(&self) -> u64 {
        std::fs::read_dir(&self.dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok()?.metadata().ok())
                    .filter(|m| m.is_file())
                    .map(|m| m.len())
                    .sum()
            })
            .unwrap_or(0)
    }

    /// Download the given assets that aren't cached yet, a few at a time, so browsing
    /// finds them on disk. Stops when the cache reaches its warming share, when `stop`
    /// is set, and waits while `busy` says the device is needed for something else (a
    /// game or a ROM download). Returns how many files it fetched.
    pub async fn warm(
        &self,
        client: &Client,
        paths: Vec<String>,
        stop: &AtomicBool,
        busy: impl Fn() -> bool,
    ) -> usize {
        let budget = (self.max_bytes as f64 * WARM_SHARE) as u64;
        let mut size = self.size();
        let todo: Vec<String> = paths.into_iter().filter(|p| !self.has(p)).collect();
        let mut fetched = 0;
        // Three at a time: quick enough to fill the cache, while leaving the server and the
        // connection to the tiles the user is looking at.
        for group in todo.chunks(3) {
            if stop.load(Ordering::Relaxed) || size >= budget {
                break;
            }
            while busy() {
                if stop.load(Ordering::Relaxed) {
                    return fetched;
                }
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
            let mut jobs = Vec::with_capacity(group.len());
            for p in group {
                jobs.push(self.get(client, p));
            }
            for f in futures_util::future::join_all(jobs)
                .await
                .into_iter()
                .flatten()
            {
                fetched += 1;
                size += std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
            }
        }
        fetched
    }

    /// Delete least recently used files until the cache is under its size limit.
    /// Returns the number of files removed.
    pub fn prune(&self) -> Result<usize> {
        let Ok(rd) = std::fs::read_dir(&self.dir) else {
            return Ok(0);
        };
        let mut files: Vec<(SystemTime, u64, PathBuf)> = rd
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                m.is_file().then(|| {
                    (
                        m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                        m.len(),
                        e.path(),
                    )
                })
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        files.sort_by_key(|f| f.0);
        let mut removed = 0;
        for (_, len, path) in files {
            if total <= self.max_bytes {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total -= len;
                removed += 1;
            }
        }
        Ok(removed)
    }
}

/// Set a file's modified time to now, if it is older than [`TOUCH_AFTER`]. Failure only
/// affects eviction order.
fn touch(f: &Path, m: &std::fs::Metadata) {
    let stale = m
        .modified()
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_none_or(|age| age > TOUCH_AFTER);
    if stale && let Ok(file) = std::fs::File::options().append(true).open(f) {
        let _ = file.set_modified(SystemTime::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[tokio::test]
    async fn downloads_once_and_prunes() {
        let s = MockServer::start().await;
        Mock::given(path("/assets/romm/resources/roms/1/2/cover/small.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![7u8; 100]))
            .expect(1)
            .mount(&s)
            .await;
        let client = Client::new(romm_api::normalize_server_url(&s.uri()).unwrap(), "t").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let cache = CoverCache::new(dir.path().to_path_buf(), 150);
        let p = "/assets/romm/resources/roms/1/2/cover/small.png?ts=2026-11-20";
        let f = cache.get(&client, p).await.unwrap();
        assert_eq!(f.extension().unwrap(), "png");
        assert_eq!(cache.get(&client, p).await.unwrap(), f);
        assert_eq!(cache.cached(p), Some(f.clone()));

        std::fs::write(dir.path().join("other.png"), vec![0u8; 100]).unwrap();
        // Make "other" the older one.
        let old = SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::options()
            .append(true)
            .open(dir.path().join("other.png"))
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert_eq!(cache.prune().unwrap(), 1);
        assert!(f.exists());
    }

    #[tokio::test]
    async fn retries_server_errors_but_not_missing_files() {
        let s = MockServer::start().await;
        Mock::given(path("/c/flaky.png"))
            .respond_with(ResponseTemplate::new(502))
            .up_to_n_times(1)
            .mount(&s)
            .await;
        Mock::given(path("/c/flaky.png"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![1u8; 10]))
            .mount(&s)
            .await;
        Mock::given(path("/c/gone.png"))
            .respond_with(ResponseTemplate::new(404))
            .expect(1)
            .mount(&s)
            .await;
        let client = Client::new(romm_api::normalize_server_url(&s.uri()).unwrap(), "t").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let cache = CoverCache::new(dir.path().to_path_buf(), 1 << 20);
        assert!(cache.get(&client, "/c/flaky.png").await.is_ok());
        assert!(cache.get(&client, "/c/gone.png").await.is_err());
    }

    #[tokio::test]
    async fn warms_missing_covers_within_its_share() {
        let s = MockServer::start().await;
        Mock::given(wiremock::matchers::path_regex("^/c/"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![2u8; 100]))
            .mount(&s)
            .await;
        let client = Client::new(romm_api::normalize_server_url(&s.uri()).unwrap(), "t").unwrap();
        let dir = tempfile::tempdir().unwrap();
        // Room for 1000 bytes, warmed to 80%: eight 100-byte covers, in groups of three.
        let cache = CoverCache::new(dir.path().to_path_buf(), 1000);
        let paths: Vec<String> = (0..20).map(|i| format!("/c/{i}.png")).collect();
        let stop = AtomicBool::new(false);
        let n = cache.warm(&client, paths.clone(), &stop, || false).await;
        assert_eq!(n, 9);
        assert!(cache.has(&paths[0]) && !cache.has(&paths[19]));
        // Already cached ones aren't fetched again.
        let big = CoverCache::new(dir.path().to_path_buf(), 1 << 20);
        assert_eq!(
            big.warm(&client, paths[..9].to_vec(), &stop, || false)
                .await,
            0
        );
    }
}
