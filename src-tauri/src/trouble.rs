//! Looks for what went wrong when a game closes right after it was started (the rules
//! are in `launcher::trouble`).

use crate::games;
use crate::state::AppState;
use launcher::bios::BiosState;
use launcher::trouble::{Clues, Reason, explain, has_bios, needs_bios};
use launcher::{Installed, Session};
use std::time::Duration;

/// A game that ran for less than this and quit normally may still never have started.
pub const TOO_SHORT_MS: u64 = 12_000;

/// Reasons the player can act on, the surest first; often none.
pub async fn look(st: &AppState, inst: &Installed, s: &Session) -> Vec<Reason> {
    let system = inst
        .system_dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let (mut name, mut missing_bios) = (system.clone(), Vec::new());
    let mut no_bios = false;
    if let Some(root) = games::retrodeck(st).map(|rd| games::bios_folder(&rd)) {
        no_bios = needs_bios(&system) && !has_bios(&root, &system);
        if let Some((slug, label, files)) = firmware(st, inst.rom_id).await {
            name = label;
            missing_bios = files
                .into_iter()
                .filter(|f| launcher::bios::check(&root, &slug, f) == BiosState::Missing)
                .map(|f| f.file_name)
                .collect();
        }
    }
    explain(&Clues {
        output: &s.stderr_tail,
        system: &name,
        missing_bios,
        no_bios,
        size: here(inst).map(|n| (n, inst.size_bytes)),
    })
}

/// Bytes of the game's files on the device. None for games that were unpacked, whose
/// size isn't RomM's.
fn here(inst: &Installed) -> Option<u64> {
    if launcher::proton::is_install(&inst.system_dir) || inst.files.is_empty() {
        return None;
    }
    let found = inst
        .files
        .iter()
        .map(|f| std::fs::metadata(f).map(|m| m.len()).unwrap_or(0))
        .sum();
    Some(found)
}

/// RomM's BIOS files for the game's system: (slug, name, files).
async fn firmware(st: &AppState, rom_id: i64) -> Option<(String, String, Vec<romm_api::Firmware>)> {
    let (client, cache) = games::session_parts(st).await.ok()?;
    let platform = {
        let c = crate::state::lock(&cache);
        let (rom, _) = c.rom(rom_id).ok()??;
        c.platforms_all()
            .ok()?
            .into_iter()
            .find(|p| p.id == rom.platform_id)?
    };
    let files = tokio::time::timeout(Duration::from_secs(8), client.firmware(Some(platform.id)))
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    Some((platform.slug, platform.name, files))
}
