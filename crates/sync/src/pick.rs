//! Picking one of a game's saves on RomM by hand: ones in other slots than Romulus' own
//! (uploaded in the browser, or by another app), and older versions.

use crate::engine::Record;
use crate::layout::Located;
use crate::run::{Ctx, SLOT, compatible, is_empty_save, record_of, sides, stamp};
use crate::states::server_time;
use crate::{Error, Result, local};
use romm_api::ServerSave;
use serde::Serialize;

/// A save on RomM, for the picker.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SaveVersion {
    pub id: i64,
    pub file_name: String,
    /// RomM's slot; None for saves uploaded without one.
    pub slot: Option<String>,
    pub emulator: Option<String>,
    /// When it was uploaded, in unix seconds.
    pub at: Option<i64>,
    pub size_bytes: u64,
    /// The device's save is the same.
    pub current: bool,
    /// Why the game's emulator can't use it, if it can't.
    pub problem: Option<&'static str>,
}

fn problem(s: &ServerSave, game: &Located, blank_here: Option<&str>) -> Option<&'static str> {
    if !compatible(s, game.exts) {
        Some("made for another emulator")
    } else if is_empty_save(s, blank_here) {
        Some("empty")
    } else {
        None
    }
}

/// Every save RomM has for the game, newest first.
pub fn versions(saves: &[ServerSave], game: &Located) -> Result<Vec<SaveVersion>> {
    let here = local::read(&game.spec)?.map(|l| l.hash);
    let blank = match local::read_save(&game.spec)? {
        None => here.clone(),
        Some(_) => None,
    };
    let mut out: Vec<SaveVersion> = saves
        .iter()
        .map(|s| SaveVersion {
            id: s.id,
            file_name: s.file_name.clone(),
            slot: s.slot.clone(),
            emulator: s.emulator.clone(),
            at: server_time(&s.updated_at),
            size_bytes: s.file_size_bytes,
            current: here.is_some() && s.content_hash == here,
            problem: problem(s, game, blank.as_deref()),
        })
        .collect();
    out.sort_by(|a, b| b.at.cmp(&a.at).then(b.id.cmp(&a.id)));
    Ok(out)
}

/// How many usable saves are only in slots Romulus doesn't sync: not the device's save,
/// and not in Romulus' own slot either.
pub fn elsewhere(saves: &[ServerSave], game: &Located) -> Result<usize> {
    let ours = |s: &ServerSave| s.slot.as_deref() == Some(SLOT);
    let known: Vec<&str> = saves
        .iter()
        .filter(|s| ours(s))
        .filter_map(|s| s.content_hash.as_deref())
        .collect();
    let theirs: Vec<ServerSave> = saves.iter().filter(|s| !ours(s)).cloned().collect();
    let ids: Vec<i64> = theirs
        .iter()
        .filter(|s| {
            s.content_hash
                .as_deref()
                .is_none_or(|h| !known.contains(&h))
        })
        .map(|s| s.id)
        .collect();
    Ok(versions(&theirs, game)?
        .iter()
        .filter(|v| !v.current && v.problem.is_none() && ids.contains(&v.id))
        .count())
}

/// Make save `id` the device's save; the one that is there is backed up first. The next
/// sync uploads it into Romulus' slot, so the player's other devices get it too.
pub async fn use_save(ctx: &Ctx<'_>, rom_id: i64, game: &Located, id: i64) -> Result<Record> {
    let refuse = |m: String| Error::Io(std::io::Error::other(m));
    let saves = ctx.client.saves(rom_id, ctx.device_id).await?;
    let save = saves
        .iter()
        .find(|s| s.id == id)
        .ok_or_else(|| refuse("that save is no longer on RomM".into()))?;
    if !compatible(save, game.exts) {
        return Err(refuse("this save was made for another emulator".into()));
    }
    let newest = sides(&saves, game)?.server;
    let bytes = ctx.client.download_save(id, None).await?;
    if local::is_blank(&bytes) {
        return Err(refuse("this save is empty".into()));
    }
    local::backup(
        &game.spec,
        &ctx.backups.join(rom_id.to_string()),
        &format!("{}-before-switch", stamp()),
    )?;
    local::apply(&game.spec, &bytes)?;
    tracing::info!("put save {} of rom {rom_id} in place", save.file_name);
    // "Changed here since the last sync": it goes up, instead of RomM's coming down or
    // the player being asked about a choice they have just made.
    let mut record = record_of(None, newest.as_ref());
    if newest.is_some_and(|n| n.id == id) {
        record.local_fp = local::read(&game.spec)?.map(|l| l.fp);
    }
    Ok(record)
}
