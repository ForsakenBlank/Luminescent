//! Everything that talks to the operating system: the single-instance lock, the ctl socket, quit signals, the
//! screens and the desktop session (window rules, placing windows), hotkeys, the tray, notifications, the
//! clipboard, launching and the small system services.

pub mod apps;
pub mod autostart;
pub mod capture;
pub mod clipboard;
pub mod control;
pub mod desktop;
pub mod devices;
pub mod dialogs;
pub mod fonts;
pub mod frame;
pub mod heard;
pub mod hotkeys;
#[cfg(target_os = "linux")]
mod idle;
pub mod instance;
pub mod ipc;
pub mod keepawake;
pub mod launcher_entry;
pub mod notify;
pub mod ocr;
pub mod power;
pub mod process;
pub mod record;
pub mod runner;
pub mod script;
pub mod shell_menu;
pub mod signals;
pub mod snap;
pub mod sound;
pub mod sounds;
pub mod system;
pub mod terminal;
pub mod trash;
pub mod tray;
pub mod window;
