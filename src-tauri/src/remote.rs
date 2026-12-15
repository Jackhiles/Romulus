//! Games sent to this device from RomM's web interface (RomM 5.5 install requests).
//!
//! Every minute, while signed in with device pairing and not playing, Romulus claims the
//! requests RomM holds for this device and queues their games like any other download.
//! When a download ends, it tells RomM how (done, cancelled or failed), which ends the
//! request. A game that is already here is reported as such without downloading.

use crate::games::{self, DownloadEvent};
use crate::state::{AppState, lock};
use romm_api::{Error, InstallStatus};
use serde::Serialize;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// How often to ask RomM for new requests.
const POLL: Duration = Duration::from_secs(60);

#[derive(Clone, Serialize)]
struct Sent {
    rom_id: i64,
    title: String,
}

/// Check for games sent to this device, every minute, until the app closes (or the
/// server turns out to be older than RomM 5.5).
pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Let start-up (library, resumed downloads) settle first.
        tokio::time::sleep(Duration::from_secs(10)).await;
        loop {
            if !poll(&app).await {
                tracing::info!("this RomM has no install requests (older than 5.5)");
                return;
            }
            tokio::time::sleep(POLL).await;
        }
    });
}

/// One check. Returns false when the server doesn't support install requests.
async fn poll(app: &AppHandle) -> bool {
    let st = app.state::<AppState>();
    // A game is running: leave the requests waiting, so nothing competes with it.
    if st.playing.load(Ordering::SeqCst) || games::retrodeck(&st).is_none() {
        return true;
    }
    let Ok((client, cache)) = games::session_parts(&st).await else {
        return true;
    };
    // Requests belong to a device, which only device pairing gives Romulus.
    let Some(device) = client
        .credentials()
        .await
        .and_then(|c| c.device_id().map(str::to_string))
    else {
        return true;
    };
    let requests = match client.claim_install_requests(&device).await {
        Ok(r) => r,
        Err(Error::NotFound) => return false,
        Err(e) => {
            tracing::debug!("could not check for games sent from RomM: {e}");
            return true;
        }
    };
    for r in requests {
        if r.status != InstallStatus::Taken {
            continue;
        }
        // Already being handled (queued or downloading for this request).
        if lock(&st.remote_requests).contains_key(&r.rom_id) {
            continue;
        }
        let downloading = lock(&st.downloads).contains_key(&r.rom_id);
        if !downloading && games::is_installed(&cache, r.rom_id) {
            if let Err(e) = client
                .finish_install_request(&device, &r.id, InstallStatus::AlreadyInstalled, None)
                .await
            {
                tracing::warn!("could not report rom {} as installed: {e}", r.rom_id);
            }
            continue;
        }
        tracing::info!("RomM sent rom {} to this device", r.rom_id);
        lock(&st.remote_requests).insert(r.rom_id, r.id.clone());
        games::enqueue(app, &st, &cache, r.rom_id);
        let title = lock(&cache)
            .rom(r.rom_id)
            .ok()
            .flatten()
            .map(|(row, _)| row.title)
            .unwrap_or_else(|| "A game".into());
        let _ = app.emit(
            "remote-install",
            Sent {
                rom_id: r.rom_id,
                title,
            },
        );
    }
    true
}

/// A download ended: if RomM asked for it, report how.
pub async fn finished(app: &AppHandle, rom_id: i64, event: &DownloadEvent) {
    let st = app.state::<AppState>();
    let (status, reason) = match event {
        DownloadEvent::Done { .. } => (InstallStatus::Done, None),
        DownloadEvent::Cancelled { .. } => (
            InstallStatus::Cancelled,
            Some("stopped on the device".to_string()),
        ),
        DownloadEvent::Failed { message, .. } => (InstallStatus::Failed, Some(message.clone())),
        _ => return,
    };
    let Some(request) = lock(&st.remote_requests).remove(&rom_id) else {
        return;
    };
    let Ok((client, _)) = games::session_parts(&st).await else {
        return;
    };
    let Some(device) = client
        .credentials()
        .await
        .and_then(|c| c.device_id().map(str::to_string))
    else {
        return;
    };
    if let Err(e) = client
        .finish_install_request(&device, &request, status, reason.as_deref())
        .await
    {
        // RomM still holds it as taken: the next check claims it again and reports it.
        tracing::warn!("could not report the download of rom {rom_id} to RomM: {e}");
    }
}
