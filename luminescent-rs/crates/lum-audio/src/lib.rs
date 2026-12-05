//! Hearing Guard's capture and sums, the media players, and speech (phase 12). Nothing in here draws: lum-ui
//! shows what these report.

pub mod dsp;
pub mod guard;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod media;
#[cfg(target_os = "linux")]
pub mod mpris;
pub mod output;
#[cfg(target_os = "linux")]
pub mod pulse;
pub mod service;
#[cfg(windows)]
pub mod sessions;
pub mod speech;
#[cfg(target_os = "linux")]
pub mod volume;
pub mod wake;
#[cfg(windows)]
pub mod wasapi;

/// The sound system this computer has, for Hearing Guard.
pub fn system_monitor() -> Box<dyn service::Monitor> {
    #[cfg(target_os = "linux")]
    return Box::new(linux::PulseMonitor::new());
    #[cfg(windows)]
    return Box::new(wasapi::WasapiMonitor::new());
    #[cfg(not(any(target_os = "linux", windows)))]
    return Box::new(service::NoMonitor);
}
