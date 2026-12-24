//! "Is there a newer Luminescent?", the Rust side of `core/updates.py`.
//!
//! The app asks GitHub for the latest release a little after it starts and then once a day, and compares its
//! tag with this version; nothing else is sent. [`install`] does the update in one click: it downloads the
//! release archive for this system, unpacks it next to the program folder and swaps the two (on Windows a
//! small script does the swap once Luminescent has quit, because a running program's files can not be moved).
//!
//! The release archives keep the names and the layout the 1.9.x downloads had (`Luminescent-windows.zip`
//! with `Luminescent/Luminescent.exe`, `Luminescent-linux.tar.gz` with `Luminescent/Luminescent`), so a 1.9.x
//! copy installs 2.0 with its own updater, and this one installs whatever comes after.
//!
//! Nothing here picks its own folders or reaches the network by itself: the program folder is a [`Program`]
//! and the network a [`Net`], so tests and `--smoke` work on temp folders and local files.

mod changes;
mod install;
mod net;
mod release;

pub use changes::{CHANGELOG, changes_markdown, changes_since};
pub use install::{Installed, Program, Step, UpdateError, clean_old, install, pack, roll_back};
pub use net::{Files, Net, NetError, Offline, Web};
pub use release::{ASSET, Release, latest, list, parse_latest, parse_list};

use lum_core::paths::REPO;

pub fn latest_api() -> String {
    format!("https://api.github.com/repos/{REPO}/releases/latest")
}

pub fn all_api() -> String {
    format!("https://api.github.com/repos/{REPO}/releases?per_page=30")
}

/// The page of the newest release, for "What changed" and when this copy can not update itself.
pub fn release_page() -> String {
    format!("https://github.com/{REPO}/releases/latest")
}

/// Every release, for when a chosen one has no page of its own.
pub fn releases_page() -> String {
    format!("https://github.com/{REPO}/releases")
}
