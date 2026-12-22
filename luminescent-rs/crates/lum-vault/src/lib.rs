//! Ghost Vault storage and crypto, byte-compatible with the vaults `modules/vault_store.py` makes (no UI in
//! here, so it is tested on its own). [`store::VaultStore`] is the vault folder; [`service::Vault`] runs it on
//! a thread of its own for the window.

pub mod crypto;
pub mod files;
pub mod service;
pub mod store;
pub mod thumbs;

pub use store::{Index, Mode, VaultStore, wipe_left_behind};

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("corrupt data")]
    Corrupt,
    #[error("the key does not open this")]
    WrongKey,
    #[error("the vault is locked")]
    Locked,
    #[error("unlock the real vault first")]
    NotReal,
    #[error("{0} is not a folder")]
    NotAFolder(String),
    #[error("{0} is not a file")]
    NotAFile(String),
    #[error("{0} is not in the vault")]
    Missing(String),
    #[error("cannot move a folder into itself")]
    IntoItself,
    #[error("{0} holds the vault itself or its decrypted files, so it can not go into the vault")]
    OwnFolder(String),
    #[error("this folder has parts of a vault already, and a new one would destroy them")]
    PartsLeft,
    #[error("{0}")]
    Io(#[from] std::io::Error),
}
