//! System sampling and tweaks: CPU (every core, clock, temperature), memory and swap, every GPU (NVML, the
//! DRM files on Linux, PDH counters on Windows), disks, network, sensors, battery and every process, plus what
//! can be done to a process, the speed settings (Boost and Game mode), startup apps and the alerts and rules. [`Perf`] runs the [`Sampler`] on a thread of its own only while something wants it.

pub mod actions;
pub mod clean;
#[cfg(target_os = "linux")]
mod drm;
pub mod format;
pub mod game;
#[cfg(target_os = "linux")]
mod linux;
pub mod names;
mod nvidia;
#[cfg(not(any(target_os = "linux", windows)))]
mod other;
#[cfg(any(windows, test))]
mod pdh;
pub mod power;
pub mod reads;
pub mod root;
pub mod sample;
mod sampler;
mod service;
pub mod settings;
pub mod startup;
pub mod tweaks;
pub mod watch;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod winset;

pub use nvidia::stuck as nvidia_stuck;
pub use sample::{
    Battery, Cpu, Disk, Drive, Gpu, Memory, Net, Priority, Proc, ProcMeta, Sample, Sensor, System,
};
pub use sampler::{Sampler, cpu_temp};
pub use service::{Perf, Waker, Want};

/// The battery now, without a sampler. It reads files, so not on the UI thread. `None` without one, and on Windows,
/// where only the sampler asks.
pub fn battery() -> Option<sample::Battery> {
    #[cfg(target_os = "linux")]
    return linux::battery();
    #[cfg(not(target_os = "linux"))]
    None
}
