//! Hearing Guard's capture and sums, the media players, and speech (phase 12). Nothing in here draws: lum-ui
//! shows what these report.

pub mod dsp;
pub mod guard;
pub mod output;
#[cfg(target_os = "linux")]
pub mod pulse;
