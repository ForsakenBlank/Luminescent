//! What a theme changes outside Luminescent: the wallpaper, the terminal (kitty, Windows Terminal, fish,
//! fastfetch), the Caelestia shell, window borders and glass, the cursor, and cava's and cmatrix's colours. Every writer here is given the folders it works
//! in ([`Places`]), so tests and `--smoke` point it at a temp folder, and every file outside Luminescent's data
//! folder is backed up before the first write and put back when a theme stops using it.

#[cfg(unix)]
pub mod borders;
pub mod caelestia;
pub mod cava;
pub mod cursor;
pub mod gif_speed;
#[cfg(unix)]
mod kept;
pub mod now;
pub mod places;
pub mod procs;
pub mod service;
pub mod terminal;
pub mod wallpaper;

pub use now::DesktopNow;
pub use places::{Places, Tools};
pub use service::{CaelestiaConfig, Config, ExtrasConfig, Output, TerminalConfig, ThemeDesktop};
