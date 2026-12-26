//! Shared infrastructure every other crate builds on: where files live, how JSON is read and written, the
//! settings store with its profiles, logging, and the small services the Python app keeps in `core/`.

pub mod actions;
pub mod backup;
pub mod clock;
pub mod dashboard;
pub mod daylight;
pub mod events;
pub mod guard;
pub mod history;
pub mod logging;
pub mod looks;
pub mod migrate;
pub mod module;
pub mod notes;
pub mod notices;
pub mod overview;
pub mod paths;
pub mod pyjson;
pub mod qr;
pub mod settings;
pub mod snippets;
pub mod store;
pub mod sun;
pub mod usage;
pub mod version;
pub mod wallpaper;

pub use paths::{APP_NAME, Paths, VERSION};
