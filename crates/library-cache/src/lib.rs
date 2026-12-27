//! Local SQLite cache of one RomM server's library.
//!
//! The UI reads only from here. [`refresh`] brings it up to date with the server using
//! `updated_after` for changed rows and the identifier lists for deletions, so a refresh
//! with no changes costs four small requests.

mod covers;
mod db;
mod filter;
pub mod group;
mod refresh;
mod stats;

pub use covers::CoverCache;
pub use db::{
    Cache, CollectionRow, DiscoverPool, FriendPlay, InstalledGame, PlatformRow, QueuedSession,
    RomRow, SortOrder, UserList,
};
pub use filter::{FilterOptions, RomFilter, Show};
pub use refresh::{RefreshProgress, RefreshStats, refresh};
pub use stats::{PlayStats, TopGame};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("RomM: {0}")]
    Api(#[from] romm_api::Error),
    #[error("file: {0}")]
    Io(#[from] std::io::Error),
    #[error("data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the server did not answer in time")]
    Timeout,
}

impl Error {
    /// Worth trying again: the network or the server had a problem, not the request.
    pub fn is_transient(&self) -> bool {
        match self {
            Error::Api(e) => e.is_transient(),
            Error::Timeout => true,
            _ => false,
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
