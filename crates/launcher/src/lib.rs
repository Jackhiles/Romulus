//! Getting games from RomM onto the device and running them through RetroDECK.
//!
//! - [`retrodeck`]: where RetroDECK keeps ROMs, BIOS, saves and states.
//! - [`systems`]: which RetroDECK folder a RomM platform goes in.
//! - [`plan`]: which files of a ROM to download, where to, and which one to launch.
//! - [`eden`]: downloading Eden and installing it into RetroDECK.
//! - [`install`]: downloading (resumable, checked) and removing installs.
//! - [`lichii`]: downloading Lichii, which runs Switch 2 games.
//! - [`play`]: starting a game and timing the session.
//! - [`ps3`]: PS3 disc dumps and ISOs, which RPCS3 boots directly.
//! - [`ps3_pad`]: the controller for RPCS3.
//! - [`proton`]: Windows games, run with Steam's Proton.
//! - [`recomp`]: native PC versions of games, through RecompLauncher.
//! - [`steam_input`]: the controller in Desktop Mode.
//! - [`sfo`]: reading `param.sfo` (PS3 and Vita title IDs).
//! - [`switch`]: Switch keys, firmware and emulator checks for Eden and Lichii.
//! - [`trouble`]: why a game closed right after it was started.
//! - [`vita`]: PS Vita games, which Vita3K installs before RetroDECK can start them.
//!
//! Nothing here touches save data: installs only ever create and remove the ROM files
//! they downloaded, inside the ROM folder.

pub mod bios;
#[cfg(feature = "desktop")]
pub mod controls;
pub mod disc;
#[cfg(feature = "desktop")]
pub mod displays;
#[cfg(feature = "desktop")]
pub mod eden;
#[cfg(feature = "desktop")]
pub mod env;
pub mod install;
#[cfg(feature = "desktop")]
pub mod lichii;
pub mod plan;
#[cfg(feature = "desktop")]
pub mod play;
pub mod proton;
pub mod ps3;
#[cfg(feature = "desktop")]
pub mod ps3_pad;
#[cfg(feature = "desktop")]
pub mod recomp;
pub mod retrodeck;
pub mod sfo;
#[cfg(feature = "desktop")]
pub mod steam_input;
#[cfg(feature = "desktop")]
pub mod switch;
pub mod systems;
pub mod trouble;
#[cfg(feature = "desktop")]
pub mod two_screens;
#[cfg(feature = "desktop")]
pub mod vita;
#[cfg(feature = "desktop")]
pub mod wii;
pub mod winsaves;

#[cfg(feature = "desktop")]
pub use env::host_command;
pub use install::{Installed, install, remove};
pub use plan::{Plan, PlannedFile, plan};
#[cfg(feature = "desktop")]
pub use play::{
    Session, has_gamescope, install_from_discs, play, play_eden, play_lichii, play_proton,
    play_rpcs3, play_vita, play_with, play_x11,
};
pub use retrodeck::RetroDeck;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("RetroDECK was not found on this device")]
    NoRetroDeck,
    #[error("RetroDECK has no folder for {0}")]
    NoSystemFolder(String),
    #[error("RomM sent an unexpected file layout: {0}")]
    BadLayout(String),
    #[error("not enough free space: {need_mb} MB needed, {free_mb} MB free")]
    NoSpace { need_mb: u64, free_mb: u64 },
    #[error("download cancelled")]
    Cancelled,
    #[error("{0} is damaged (checksum or size mismatch); try again")]
    Corrupt(String),
    #[error("RomM: {0}")]
    Api(#[from] romm_api::Error),
    #[error("file: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not start RetroDECK: {0}")]
    Launch(String),
    /// Setting up an emulator (Eden) failed; the message says why.
    #[error("{0}")]
    Setup(String),
}

pub type Result<T> = std::result::Result<T, Error>;
