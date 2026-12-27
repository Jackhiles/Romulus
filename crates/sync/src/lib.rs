//! Save sync between the Deck (RetroDECK's emulators) and RomM.
//!
//! - [`engine`]: the pure decision (upload, download, conflict) with table tests.
//! - [`emulator`]: which emulator RetroDECK uses for a game.
//! - [`layout`]: where that emulator keeps the game's save.
//! - [`local`]: reading, packing, backing up and applying the save on the device.
//! - [`run`]: syncing before and after a play session.
//! - [`duckstation`]: which memory card file DuckStation uses for a game.
//! - [`eden`]: where Eden keeps a Switch game's save.
//! - [`disc`]: GameCube and Wii disc IDs, for Dolphin's save names.
//! - [`states`]: save state files, synced one by one.
//! - [`pick`]: using a save from another slot on RomM.
//! - [`ps2card`]: splitting PCSX2's shared memory card file into per-game saves.
//! - [`resume`]: starting a game from its newest save state.
//! - [`android`]: where Android's emulators keep a game's save.
//! - [`cheevos`]: whether the emulators are signed in to RetroAchievements.
//!
//! Saves on the device are never overwritten or removed without a backup first.

pub mod android;
pub mod cheevos;
pub mod disc;
pub mod duckstation;
pub mod eden;
pub mod emulator;
pub mod engine;
pub mod layout;
pub mod local;
pub mod pick;
pub mod ps2card;
pub mod resume;
pub mod run;
pub mod states;
pub mod windows;

pub use engine::Record;
pub use run::{Checked, Choice, ConflictInfo, Ctx, Outcome, after, before, changed_locally, check};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("RomM: {0}")]
    Api(#[from] romm_api::Error),
    #[error("save file: {0}")]
    Io(#[from] std::io::Error),
    #[error("the save changed while syncing; try again")]
    Inconsistent,
}

pub type Result<T> = std::result::Result<T, Error>;
