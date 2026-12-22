//! Measures the sampler the way PERFORMANCE.md's budget says: once a second, with processes, for a while.
//! Starts `sleep` processes until there are at least as many as asked (400 by default), so a quiet machine is
//! measured with a busy machine's process list.
//!
//! cargo run --release -p lum-perf --example measure -- [processes] [seconds]

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use lum_perf::Sampler;

/// This process's CPU time in seconds (user and system together).
#[cfg(target_os = "linux")]
fn cpu_time() -> Option<f64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let rest = &stat[stat.rfind(')')? + 2..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    let ticks: f64 = f.get(11)?.parse::<f64>().ok()? + f.get(12)?.parse::<f64>().ok()?;
    Some(ticks / 100.0)
}

#[cfg(not(target_os = "linux"))]
fn cpu_time() -> Option<f64> {
    None
}

fn spawn_sleeper() -> Option<Child> {
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args(["-NoProfile", "-Command", "Start-Sleep 600"]);
        c
    } else {
        let mut c = Command::new("sleep");
        c.arg("600");
        c
    };
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let want: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(400);
    let seconds: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(20);

    lum_perf::reads::configure(true, true, false);
    let mut sampler = Sampler::new();
    let first = sampler.sample(true, true);
    let have = first.procs.as_ref().map_or(0, Vec::len);
    let mut children = Vec::new();
    for _ in have..want {
        match spawn_sleeper() {
            Some(c) => children.push(c),
            None => break,
        }
    }
    std::thread::sleep(Duration::from_millis(500));
    // the first round over the new processes reads their names once; that is not the steady cost
    sampler.sample(true, true);

    let start_cpu = cpu_time();
    let start = Instant::now();
    let mut times = Vec::new();
    let mut procs = 0;
    let mut gpus = 0;
    while start.elapsed() < Duration::from_secs(seconds) {
        let t = Instant::now();
        let s = sampler.sample(true, true);
        times.push(t.elapsed());
        procs = s.procs.as_ref().map_or(0, Vec::len);
        gpus = s.gpus.len();
        std::thread::sleep(Duration::from_secs(1).saturating_sub(t.elapsed()));
    }
    let wall = start.elapsed().as_secs_f64();
    let used = start_cpu.zip(cpu_time()).map(|(a, b)| b - a);
    for mut c in children {
        let _ = c.kill();
        let _ = c.wait();
    }

    times.sort();
    let avg = times.iter().map(Duration::as_secs_f64).sum::<f64>() / times.len().max(1) as f64;
    let p95 = times.get(times.len() * 95 / 100).copied().unwrap_or_default();
    let max = times.last().copied().unwrap_or_default();
    println!("processes      {procs}");
    println!("GPUs           {gpus} (NVML: {})", if sampler.uses_nvml() { "yes" } else { "no" });
    println!("samples        {} over {wall:.1} s", times.len());
    println!(
        "per sample     avg {:.2} ms, p95 {:.2} ms, max {:.2} ms",
        avg * 1e3,
        p95.as_secs_f64() * 1e3,
        max.as_secs_f64() * 1e3
    );
    match used {
        Some(cpu) => println!("CPU            {:.2} % of one core (budget: 1 %)", 100.0 * cpu / wall),
        None => println!(
            "CPU            about {:.2} % of one core (time inside sample(); budget: 1 %)",
            100.0 * avg
        ),
    }
}
