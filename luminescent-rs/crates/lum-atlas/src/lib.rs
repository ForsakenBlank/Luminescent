//! Atlas Sync (Python's `core/atlas_sync.py`): swaps notes and timer time with the Atlas app (phone or PC) over
//! Wi-Fi. Timer time adds up: an hour on the PC timer and 20 minutes on the phone shows 1h 20m on both. Notes go
//! both ways, to-do lists travel as checklist notes ("- [x] milk") and come back as to-do lists.
//!
//! `wire` is the frame format and the crypto, `records` the fingerprints and the turning of notes and themes into
//! Atlas's fields, `store` what is remembered between syncs (`atlas_sync.json`), `host` the listening thread.

pub mod host;
pub mod notices;
pub mod records;
pub mod store;
pub mod wire;

pub use host::{Answerer, Change, Host, Local, Snapshot, local_addresses};
pub use store::{Applied, Store, calendar};

/// What goes wrong in a sync. The message is what Atlas shows, so it is plain words.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("{0}")]
    Message(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

impl SyncError {
    pub fn new(message: &str) -> SyncError {
        SyncError::Message(message.to_owned())
    }
}
