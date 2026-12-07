//! Network and disk work on a background thread, so the screen never waits.
//!
//! The UI sends [`Cmd`]s and reads [`Evt`]s each frame. Library data itself goes
//! through the shared SQLite cache: the backend writes it, the UI reads it.

use crate::platform;
use crate::store::Store;
use crate::systems::{self, Runner};
use library_cache::{Cache, CoverCache, RefreshProgress};
use romm_api::{Client, Credentials, DeviceInfo, DevicePoll};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

const USER_AGENT: &str = concat!("Romulus-Vita/", env!("CARGO_PKG_VERSION"));
/// Covers are decoded no taller than this (the Vita's screen is 544 pixels high).
const COVER_MAX_H: u32 = 400;
/// Adrenaline's title id (TheOfficialFloW's Adrenaline and its forks).
const ADRENALINE: &str = "PSPEMUCFW";
/// Room kept free on the memory card after a download.
const SPACE_MARGIN: u64 = 64 << 20;

#[derive(Debug)]
pub enum Cmd {
    /// Sign in to this server with a code approved on another device.
    Pair(String),
    CancelPair,
    Refresh,
    /// Load a cover (a server asset path) for showing.
    Cover(String),
    Download(i64),
    Cancel(i64),
    Remove(i64),
    Play(i64),
    SignOut,
}

pub enum Evt {
    Toast(String),
    Error(String),
    /// Signed out or never signed in; the server address to suggest.
    NeedsSignIn(Option<String>),
    Pairing {
        code: String,
        url: String,
    },
    SignedIn(String),
    Syncing(String),
    /// The cache changed (sync finished, a game was installed or removed).
    LibraryChanged,
    SyncDone,
    Cover {
        path: String,
        w: u32,
        h: u32,
        rgba: Vec<u8>,
    },
    CoverMissing(String),
    Progress {
        rom: i64,
        done: u64,
        total: u64,
    },
    DownloadEnded(i64),
    /// RetroArch (or another app) is starting; Romulus should quit.
    Launched,
}

pub struct Handle {
    pub tx: UnboundedSender<Cmd>,
}

impl Handle {
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}

struct Backend {
    store: Store,
    data: PathBuf,
    cache: Arc<Mutex<Cache>>,
    covers: Arc<CoverCache>,
    client: Option<Client>,
    evt: Sender<Evt>,
    downloads: HashMap<i64, Arc<AtomicBool>>,
    pairing: Option<tokio::task::AbortHandle>,
    syncing: bool,
    /// Finished background jobs report back here.
    done_tx: UnboundedSender<Done>,
}

enum Done {
    Paired(Client),
    Synced,
    Download(i64),
}

fn lock(m: &Mutex<Cache>) -> std::sync::MutexGuard<'_, Cache> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn start(data: PathBuf, cache: Arc<Mutex<Cache>>, evt: Sender<Evt>) -> Handle {
    let (tx, rx) = unbounded_channel();
    std::thread::Builder::new()
        .name("backend".into())
        .stack_size(1 << 20)
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = evt.send(Evt::Error(format!("could not start: {e}")));
                    return;
                }
            };
            rt.block_on(run(data, cache, evt, rx));
        })
        .ok();
    Handle { tx }
}

async fn run(
    data: PathBuf,
    cache: Arc<Mutex<Cache>>,
    evt: Sender<Evt>,
    mut rx: UnboundedReceiver<Cmd>,
) {
    let (done_tx, mut done_rx) = unbounded_channel();
    let store = Store::new(&data);
    let mut b = Backend {
        covers: Arc::new(CoverCache::new(data.join("covers"), 256 << 20)),
        store,
        data,
        cache,
        client: None,
        evt,
        downloads: HashMap::new(),
        pairing: None,
        syncing: false,
        done_tx,
    };
    b.resume();
    loop {
        tokio::select! {
            cmd = rx.recv() => match cmd {
                Some(c) => b.handle(c),
                None => break,
            },
            Some(d) = done_rx.recv() => b.finished(d),
        }
    }
}

fn client_for(url: &str) -> Result<Client, String> {
    let base = romm_api::normalize_server_url(url).map_err(|e| e.to_string())?;
    Client::new(base, USER_AGENT).map_err(|e| e.to_string())
}

impl Backend {
    fn emit(&self, e: Evt) {
        let _ = self.evt.send(e);
    }

    /// Signed in before: carry on with the saved server and token.
    fn resume(&mut self) {
        let cfg = self.store.config();
        match (cfg.server_url.as_deref(), self.store.credentials()) {
            (Some(url), Some(creds)) => match client_for(url) {
                Ok(c) => {
                    let c = self.with_listener(c);
                    let c2 = c.clone();
                    tokio::spawn(async move { c2.set_credentials(Some(creds)).await });
                    self.client = Some(c);
                    self.emit(Evt::SignedIn(url.to_string()));
                    self.refresh();
                }
                Err(e) => {
                    self.emit(Evt::Error(e));
                    self.emit(Evt::NeedsSignIn(cfg.server_url));
                }
            },
            _ => self.emit(Evt::NeedsSignIn(cfg.server_url)),
        }
    }

    /// Save credentials whenever RomM issues new ones.
    fn with_listener(&self, c: Client) -> Client {
        let dir = self.data.clone();
        c.with_credentials_listener(Arc::new(move |creds: &Credentials| {
            if let Err(e) = Store::new(&dir).save_credentials(Some(creds)) {
                tracing::warn!("could not save the sign-in: {e}");
            }
        }))
    }

    fn handle(&mut self, cmd: Cmd) {
        tracing::debug!("command {cmd:?}");
        match cmd {
            Cmd::Pair(url) => self.pair(url),
            Cmd::CancelPair => {
                if let Some(h) = self.pairing.take() {
                    h.abort();
                }
            }
            Cmd::Refresh => self.refresh(),
            Cmd::Cover(path) => self.cover(path),
            Cmd::Download(id) => self.download(id),
            Cmd::Cancel(id) => {
                if let Some(c) = self.downloads.get(&id) {
                    c.store(true, Ordering::Relaxed);
                }
            }
            Cmd::Remove(id) => self.remove(id),
            Cmd::Play(id) => self.play(id),
            Cmd::SignOut => {
                if let Err(e) = self.store.save_credentials(None) {
                    self.emit(Evt::Error(format!("could not sign out: {e}")));
                }
                self.client = None;
                self.emit(Evt::NeedsSignIn(self.store.config().server_url));
            }
        }
    }

    fn finished(&mut self, d: Done) {
        match d {
            Done::Paired(c) => {
                self.pairing = None;
                let url = c.base().to_string();
                let mut cfg = self.store.config();
                cfg.server_url = Some(url.clone());
                if let Err(e) = self.store.save_config(&cfg) {
                    self.emit(Evt::Error(format!("could not save settings: {e}")));
                }
                self.client = Some(c);
                self.emit(Evt::SignedIn(url));
                self.refresh();
            }
            Done::Synced => self.syncing = false,
            Done::Download(id) => {
                self.downloads.remove(&id);
            }
        }
    }

    fn pair(&mut self, url: String) {
        if let Some(h) = self.pairing.take() {
            h.abort();
        }
        let client = match client_for(&url) {
            Ok(c) => self.with_listener(c),
            Err(e) => {
                self.emit(Evt::Error(format!("That address doesn't work: {e}")));
                return;
            }
        };
        let evt = self.evt.clone();
        let done = self.done_tx.clone();
        let device_id = self.store.config().device_id;
        let store_dir = self.data.clone();
        let task = tokio::spawn(async move {
            let info = DeviceInfo {
                client_device_identifier: &device_id,
                name: "PS Vita",
                client: "Romulus",
                platform: "psvita",
                client_version: env!("CARGO_PKG_VERSION"),
            };
            tracing::info!("pairing: asking {} for a code", client.base());
            let init =
                match tokio::time::timeout(Duration::from_secs(30), client.device_auth_init(&info))
                    .await
                {
                    Ok(Ok(i)) => i,
                    Ok(Err(e)) => {
                        tracing::warn!("pairing failed: {e:?}");
                        let _ = evt.send(Evt::Error(format!("Could not reach RomM: {e}")));
                        return;
                    }
                    Err(_) => {
                        tracing::warn!("pairing: no answer in 30 s");
                        let _ = evt.send(Evt::Error(
                            "RomM didn't answer in 30 seconds. Check the address and the Wi-Fi."
                                .into(),
                        ));
                        return;
                    }
                };
            tracing::info!("pairing: got a code");
            let _ = evt.send(Evt::Pairing {
                code: init.user_code.clone(),
                url: client.verification_url(&init),
            });
            let mut interval = Duration::from_secs(init.interval.max(2));
            let deadline = Instant::now() + Duration::from_secs(init.expires_in.max(60));
            while Instant::now() < deadline {
                tokio::time::sleep(interval).await;
                match client.device_auth_poll(&init.device_code).await {
                    Ok(DevicePoll::Pending) => {}
                    Ok(DevicePoll::SlowDown) => interval += Duration::from_secs(2),
                    Ok(DevicePoll::Approved(creds)) => {
                        if let Err(e) = Store::new(&store_dir).save_credentials(Some(&creds)) {
                            let _ =
                                evt.send(Evt::Error(format!("could not save the sign-in: {e}")));
                        }
                        client.set_credentials(Some(creds)).await;
                        let _ = done.send(Done::Paired(client));
                        return;
                    }
                    Ok(DevicePoll::Denied) => {
                        let _ = evt.send(Evt::Error("Sign-in was declined.".into()));
                        return;
                    }
                    Ok(DevicePoll::Expired) => break,
                    Err(e) if e.is_transient() => {}
                    Err(e) => {
                        let _ = evt.send(Evt::Error(format!("Sign-in failed: {e}")));
                        return;
                    }
                }
            }
            let _ = evt.send(Evt::Error(
                "The code expired. Get a new one with Cross.".into(),
            ));
        });
        self.pairing = Some(task.abort_handle());
    }

    fn refresh(&mut self) {
        let Some(client) = self.client.clone() else {
            return;
        };
        if self.syncing {
            return;
        }
        self.syncing = true;
        let cache = self.cache.clone();
        let evt = self.evt.clone();
        let done = self.done_tx.clone();
        tokio::spawn(async move {
            let _ = evt.send(Evt::Syncing("Syncing…".into()));
            let progress = |p: RefreshProgress| {
                let text = match p {
                    RefreshProgress::Platforms => "Syncing systems…".to_string(),
                    RefreshProgress::Roms { done, total } => match total {
                        Some(t) if t > 0 => format!("Syncing games {done}/{t}"),
                        _ => format!("Syncing games {done}"),
                    },
                    RefreshProgress::Cleanup => "Tidying up…".to_string(),
                };
                let _ = evt.send(Evt::Syncing(text));
            };
            match library_cache::refresh(&client, &cache, progress).await {
                Ok(stats) => tracing::info!("synced: {stats:?}"),
                Err(e) => {
                    tracing::warn!("sync failed: {e}");
                    let _ = evt.send(Evt::Error(format!("Sync failed: {e}")));
                }
            }
            let _ = evt.send(Evt::LibraryChanged);
            let _ = evt.send(Evt::SyncDone);
            let _ = done.send(Done::Synced);
        });
    }

    fn cover(&mut self, path: String) {
        let Some(client) = self.client.clone() else {
            self.emit(Evt::CoverMissing(path));
            return;
        };
        let covers = self.covers.clone();
        let evt = self.evt.clone();
        tokio::spawn(async move {
            let file = match covers.get(&client, &path).await {
                Ok(f) => f,
                Err(e) => {
                    tracing::debug!("cover {path}: {e}");
                    let _ = evt.send(Evt::CoverMissing(path));
                    return;
                }
            };
            let decoded = tokio::task::spawn_blocking(move || decode(&file)).await;
            match decoded {
                Ok(Some((w, h, rgba))) => {
                    let _ = evt.send(Evt::Cover { path, w, h, rgba });
                }
                _ => {
                    let _ = evt.send(Evt::CoverMissing(path));
                }
            }
        });
    }

    /// Where a platform's games go on the Vita.
    fn system_dir(&self, slug: &str, fs_slug: &str) -> PathBuf {
        match systems::runner(slug, fs_slug) {
            Runner::Adrenaline => platform::psp_iso_dir(),
            Runner::Vita => self.data.join("vita"),
            _ => self
                .data
                .join("roms")
                .join(if fs_slug.is_empty() { slug } else { fs_slug }),
        }
    }

    /// The platform (slug, fs_slug) of a cached ROM.
    fn platform_of(&self, rom: i64) -> Option<(String, String)> {
        let c = lock(&self.cache);
        let (row, _) = c.rom(rom).ok()??;
        let p = c
            .platforms_all()
            .ok()?
            .into_iter()
            .find(|p| p.id == row.platform_id)?;
        Some((p.slug, p.fs_slug))
    }

    fn download(&mut self, rom: i64) {
        if self.downloads.contains_key(&rom) {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some((slug, fs_slug)) = self.platform_of(rom) else {
            self.emit(Evt::Error(
                "That game isn't in the library any more.".into(),
            ));
            return;
        };
        let system_dir = self.system_dir(&slug, &fs_slug);
        let cancel = Arc::new(AtomicBool::new(false));
        self.downloads.insert(rom, cancel.clone());
        let cache = self.cache.clone();
        let evt = self.evt.clone();
        let done = self.done_tx.clone();
        tokio::spawn(async move {
            let r = install(&client, rom, &system_dir, &cancel, &evt).await;
            match r {
                Ok(inst) => {
                    let stored = serde_json::to_string(&inst)
                        .map_err(|e| e.to_string())
                        .and_then(|j| {
                            lock(&cache)
                                .set_install(rom, &j, inst.size_bytes)
                                .map_err(|e| e.to_string())
                        });
                    match stored {
                        Ok(()) => {
                            let _ = evt.send(Evt::Toast("Downloaded. Ready to play.".into()));
                        }
                        Err(e) => {
                            let _ =
                                evt.send(Evt::Error(format!("Could not record the download: {e}")));
                        }
                    }
                    let _ = evt.send(Evt::LibraryChanged);
                }
                Err(e) if cancel.load(Ordering::Relaxed) => {
                    tracing::info!("download of {rom} cancelled: {e}");
                    let _ = evt.send(Evt::Toast("Download stopped.".into()));
                }
                Err(e) => {
                    let _ = evt.send(Evt::Error(format!("Download failed: {e}")));
                }
            }
            let _ = evt.send(Evt::DownloadEnded(rom));
            let _ = done.send(Done::Download(rom));
        });
    }

    fn installed(&self, rom: i64) -> Option<launcher::Installed> {
        let data = lock(&self.cache).install(rom).ok()??;
        serde_json::from_str(&data).ok()
    }

    fn remove(&mut self, rom: i64) {
        let Some(inst) = self.installed(rom) else {
            return;
        };
        // Only the downloaded ROM files go; saves and states are never touched.
        if let Err(e) = launcher::remove(&inst) {
            self.emit(Evt::Error(format!("Could not delete it: {e}")));
            return;
        }
        if let Err(e) = lock(&self.cache).remove_install(rom) {
            self.emit(Evt::Error(format!("Could not update the list: {e}")));
        }
        self.emit(Evt::Toast("Deleted from the Vita. Saves are kept.".into()));
        self.emit(Evt::LibraryChanged);
    }

    fn play(&mut self, rom: i64) {
        let Some(inst) = self.installed(rom) else {
            self.emit(Evt::Error("Download it first.".into()));
            return;
        };
        let Some((slug, fs_slug)) = self.platform_of(rom) else {
            return;
        };
        match systems::runner(&slug, &fs_slug) {
            Runner::RetroArch(core) => {
                let game = inst.launch.to_string_lossy();
                let Some(uri) = systems::retroarch_uri(core, &game) else {
                    self.emit(Evt::Error(
                        "RetroArch can't open a file with '&' in its name.".into(),
                    ));
                    return;
                };
                match platform::launch_uri(&uri) {
                    Ok(()) => {
                        let _ = lock(&self.cache).mark_played_now(rom);
                        if let Some(c) = self.client.clone() {
                            let evt = self.evt.clone();
                            tokio::spawn(async move {
                                // Best effort: tell RomM, but don't hold the launch up.
                                let _ = tokio::time::timeout(
                                    Duration::from_secs(3),
                                    c.mark_played(rom),
                                )
                                .await;
                                let _ = evt.send(Evt::Launched);
                            });
                        } else {
                            self.emit(Evt::Launched);
                        }
                    }
                    Err(e) => self.emit(Evt::Error(format!(
                        "Could not start RetroArch: {e}. Is RetroArch 1.9.4 or newer installed?"
                    ))),
                }
            }
            Runner::Adrenaline => {
                // Adrenaline lists everything in ux0:pspemu/ISO under Game → Memory
                // Stick. Starting one game directly needs a helper bubble (later).
                match platform::launch_uri(&format!("psgm:play?titleid={ADRENALINE}")) {
                    Ok(()) => {
                        let _ = lock(&self.cache).mark_played_now(rom);
                        self.emit(Evt::Launched);
                    }
                    Err(e) => self.emit(Evt::Error(format!(
                        "Could not start Adrenaline: {e}. Is Adrenaline installed?"
                    ))),
                }
            }
            Runner::Vita => self.emit(Evt::Toast(format!(
                "Install it with VitaShell from {}.",
                inst.launch.display()
            ))),
            Runner::Unsupported => self.emit(Evt::Toast(
                "No emulator for this system on the Vita yet.".into(),
            )),
        }
    }
}

async fn install(
    client: &Client,
    rom: i64,
    system_dir: &std::path::Path,
    cancel: &AtomicBool,
    evt: &Sender<Evt>,
) -> Result<launcher::Installed, String> {
    let files = client.rom_files(rom).await.map_err(|e| e.to_string())?;
    let plan = launcher::plan(&files, system_dir).map_err(|e| e.to_string())?;
    if let Some(dev) = platform::device_of(system_dir)
        && let Some(free) = platform::free_space(&dev)
        && plan.total_bytes + SPACE_MARGIN > free
    {
        return Err(format!(
            "not enough space on {dev}: needs {} MB, {} MB free",
            plan.total_bytes.div_ceil(1 << 20),
            free >> 20
        ));
    }
    let last = Mutex::new((Instant::now() - Duration::from_secs(1), Instant::now()));
    let progress = |done: u64, total: u64| {
        let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if now.duration_since(l.0) >= Duration::from_millis(250) || done == total {
            l.0 = now;
            let _ = evt.send(Evt::Progress { rom, done, total });
        }
        if now.duration_since(l.1) >= Duration::from_secs(5) {
            l.1 = now;
            platform::keep_awake();
        }
    };
    launcher::install(client, &plan, system_dir, cancel, progress)
        .await
        .map_err(|e| e.to_string())
}

/// Decode an image file to RGBA, scaled down to at most [`COVER_MAX_H`] high.
pub fn decode(file: &std::path::Path) -> Option<(u32, u32, Vec<u8>)> {
    let img = image::ImageReader::open(file)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let img = if img.height() > COVER_MAX_H {
        img.thumbnail(img.width() * COVER_MAX_H / img.height(), COVER_MAX_H)
    } else {
        img
    };
    let rgba = img.into_rgba8();
    Some((rgba.width(), rgba.height(), rgba.into_raw()))
}
