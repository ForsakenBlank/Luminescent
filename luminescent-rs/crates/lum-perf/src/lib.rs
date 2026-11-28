//! System sampling and tweaks: CPU (every core, clock, temperature), memory and swap, every GPU (NVML, the
//! DRM files on Linux, PDH counters on Windows), disks, network, sensors, battery and every process, plus what
//! can be done to a process. [`Perf`] runs the [`Sampler`] on a thread of its own only while something wants it.

pub mod actions;
#[cfg(target_os = "linux")]
mod drm;
pub mod format;
#[cfg(target_os = "linux")]
mod linux;
pub mod names;
mod nvidia;
#[cfg(not(any(target_os = "linux", windows)))]
mod other;
#[cfg(any(windows, test))]
mod pdh;
pub mod sample;
mod sampler;
mod service;
#[cfg(windows)]
mod windows;

pub use sample::{
    Battery, Cpu, Disk, Drive, Gpu, Memory, Net, Priority, Proc, ProcMeta, Sample, Sensor, System,
};
pub use sampler::{Sampler, cpu_temp};
pub use service::{Perf, Waker, Want};
