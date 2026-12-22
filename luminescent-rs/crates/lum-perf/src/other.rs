//! Systems Luminescent does not support: everything reads as missing, so the app still builds and runs.

use std::collections::HashMap;
use std::sync::Arc;

use crate::sample::{Battery, Cpu, Drive, GpuUse, Memory, Proc, Sensor};

pub(crate) struct Other;

impl Other {
    pub fn new() -> Other {
        Other
    }

    pub fn cpu(&mut self, name: &Arc<str>) -> Cpu {
        Cpu { logical: 1, name: name.clone(), ..Cpu::default() }
    }

    pub fn memory(&mut self) -> Memory {
        Memory::default()
    }

    pub fn disk_rates(&mut self, _dt: f64) -> (f64, f64) {
        (0.0, 0.0)
    }

    pub fn drives(&mut self) -> Vec<Drive> {
        Vec::new()
    }

    pub fn net_bytes(&mut self) -> Option<(u64, u64)> {
        None
    }

    pub fn battery(&mut self) -> Option<Battery> {
        None
    }

    pub fn sensors(&mut self, _gpu: bool) -> Vec<Sensor> {
        Vec::new()
    }

    pub fn uptime(&mut self) -> Option<f64> {
        None
    }

    pub fn process_count(&mut self) -> Option<usize> {
        None
    }

    pub fn processes(&mut self, _now: f64, _gpu: &HashMap<u32, GpuUse>) -> Vec<Proc> {
        Vec::new()
    }
}
