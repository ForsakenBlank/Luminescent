//! The root changes Luminescent may ask for, and nothing else. `luminescent-helper` runs as root through pkexec
//! (the desktop asks for the password), reads its arguments into [`Write`]s, checks every one against the
//! allow-list and only then makes them. There is no way to hand it a command or a free path: each write names a
//! known file, setting or process action, and the values are checked as well.
//!
//! The app builds the arguments with [`args`], so both sides share one format.

use std::fmt;

/// One change that needs root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write {
    /// A value into one of the sysfs files on the allow-list (the CPU governor, boost, huge pages...).
    Sysfs {
        path: String,
        value: String,
    },
    /// `vm.swappiness` or `vm.vfs_cache_pressure`.
    Sysctl {
        name: String,
        value: i64,
    },
    /// `sync`, then give the file cache back.
    DropCaches,
    Renice {
        pid: u32,
        nice: i32,
    },
    Taskset {
        pid: u32,
        cores: Vec<usize>,
    },
    Kill {
        pid: u32,
        force: bool,
    },
    /// Watts, through `nvidia-smi -pl`.
    NvidiaPowerLimit(u32),
    NvidiaPersistence(bool),
}

/// The sysfs files that may be written, with `#` standing for a number (a CPU or a card).
const SYSFS: &[(&str, Values)] = &[
    ("/sys/devices/system/cpu/cpu#/cpufreq/scaling_governor", Values::Word),
    ("/sys/devices/system/cpu/cpu#/cpufreq/energy_performance_preference", Values::Word),
    ("/sys/devices/system/cpu/cpu#/cpufreq/scaling_max_freq", Values::Number),
    ("/sys/devices/system/cpu/cpu#/cpufreq/boost", Values::OneOf(&["0", "1"])),
    ("/sys/devices/system/cpu/cpufreq/boost", Values::OneOf(&["0", "1"])),
    ("/sys/devices/system/cpu/intel_pstate/no_turbo", Values::OneOf(&["0", "1"])),
    ("/sys/kernel/mm/transparent_hugepage/enabled", Values::OneOf(&["always", "madvise", "never"])),
    (
        "/sys/class/drm/card#/device/power_dpm_force_performance_level",
        Values::OneOf(&["auto", "low", "high"]),
    ),
];

/// The sysctl settings that may be changed, with the range the Boost page offers.
const SYSCTL: &[(&str, i64, i64)] = &[("vm.swappiness", 0, 200), ("vm.vfs_cache_pressure", 1, 500)];

#[derive(Debug, Clone, Copy)]
enum Values {
    /// A governor or energy preference name: lower-case letters and underscores.
    Word,
    Number,
    OneOf(&'static [&'static str]),
}

impl Values {
    fn allows(self, value: &str) -> bool {
        match self {
            Values::Word => {
                (1..=32).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
            }
            Values::Number => (1..=10).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit()),
            Values::OneOf(list) => list.contains(&value),
        }
    }
}

/// Whether `path` is `pattern` with each `#` replaced by one or more digits.
fn path_matches(pattern: &str, path: &str) -> bool {
    let mut rest = path;
    for (i, part) in pattern.split('#').enumerate() {
        if i > 0 {
            let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
            if digits == 0 || digits > 4 {
                return false;
            }
            rest = &rest[digits..];
        }
        match rest.strip_prefix(part) {
            Some(r) => rest = r,
            None => return false,
        }
    }
    rest.is_empty()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused(pub String);

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

fn refuse<T>(why: impl Into<String>) -> Result<T, Refused> {
    Err(Refused(why.into()))
}

fn check_pid(pid: u32) -> Result<(), Refused> {
    // 0 means "this process group" to kill(), and 1 is init: neither is ever an app someone picked
    if pid <= 1 || pid > i32::MAX as u32 {
        return refuse(format!("{pid} is not a process that can be changed"));
    }
    Ok(())
}

impl Write {
    /// Whether the allow-list lets this write through.
    pub fn check(&self) -> Result<(), Refused> {
        match self {
            Write::Sysfs { path, value } => {
                let Some((_, values)) = SYSFS.iter().find(|(pattern, _)| path_matches(pattern, path)) else {
                    return refuse(format!("{path} is not on the list"));
                };
                if !values.allows(value) {
                    return refuse(format!("{value:?} can not go into {path}"));
                }
                Ok(())
            }
            Write::Sysctl { name, value } => match SYSCTL.iter().find(|(n, _, _)| n == name) {
                Some((_, lo, hi)) if (lo..=hi).contains(&value) => Ok(()),
                Some((_, lo, hi)) => refuse(format!("{name} has to be between {lo} and {hi}")),
                None => refuse(format!("{name} is not on the list")),
            },
            Write::DropCaches => Ok(()),
            Write::Renice { pid, nice } => {
                check_pid(*pid)?;
                if !(-20..=19).contains(nice) {
                    return refuse(format!("{nice} is not a nice value"));
                }
                Ok(())
            }
            Write::Taskset { pid, cores } => {
                check_pid(*pid)?;
                if cores.is_empty() || cores.iter().any(|&c| c >= 1024) {
                    return refuse("pick at least one core");
                }
                Ok(())
            }
            Write::Kill { pid, .. } => check_pid(*pid),
            Write::NvidiaPowerLimit(watts) => {
                if !(1..=2000).contains(watts) {
                    return refuse(format!("{watts} W is not a power limit"));
                }
                Ok(())
            }
            Write::NvidiaPersistence(_) => Ok(()),
        }
    }

    fn push_args(&self, out: &mut Vec<String>) {
        let mut put = |parts: &[&str]| out.extend(parts.iter().map(|p| (*p).to_owned()));
        match self {
            Write::Sysfs { path, value } => put(&["sysfs", path, value]),
            Write::Sysctl { name, value } => put(&["sysctl", name, &value.to_string()]),
            Write::DropCaches => put(&["drop-caches"]),
            Write::Renice { pid, nice } => put(&["renice", &pid.to_string(), &nice.to_string()]),
            Write::Taskset { pid, cores } => {
                let list: Vec<String> = cores.iter().map(usize::to_string).collect();
                put(&["taskset", &pid.to_string(), &list.join(",")]);
            }
            Write::Kill { pid, force } => put(&["kill", &pid.to_string(), if *force { "9" } else { "15" }]),
            Write::NvidiaPowerLimit(watts) => put(&["nvidia-power-limit", &watts.to_string()]),
            Write::NvidiaPersistence(on) => put(&["nvidia-persistence", if *on { "1" } else { "0" }]),
        }
    }
}

/// The helper's arguments for these writes.
pub fn args(writes: &[Write]) -> Vec<String> {
    let mut out = Vec::new();
    for w in writes {
        w.push_args(&mut out);
    }
    out
}

fn number<T: std::str::FromStr>(text: Option<&String>, what: &str) -> Result<T, Refused> {
    match text.map(|t| t.parse()) {
        Some(Ok(n)) => Ok(n),
        _ => refuse(format!("{what} has to be a number")),
    }
}

/// Reads the helper's arguments. Every write is checked; one that is not allowed refuses the whole lot, so a
/// half-made change never happens because of a bad argument further on.
pub fn parse(args: &[String]) -> Result<Vec<Write>, Refused> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(word) = it.next() {
        let write = match word.as_str() {
            "sysfs" => match (it.next(), it.next()) {
                (Some(path), Some(value)) => Write::Sysfs { path: path.clone(), value: value.clone() },
                _ => return refuse("sysfs needs a file and a value"),
            },
            "sysctl" => match it.next() {
                Some(name) => Write::Sysctl { name: name.clone(), value: number(it.next(), "the value")? },
                None => return refuse("sysctl needs a name and a value"),
            },
            "drop-caches" => Write::DropCaches,
            "renice" => {
                Write::Renice { pid: number(it.next(), "the PID")?, nice: number(it.next(), "nice")? }
            }
            "taskset" => {
                let pid = number(it.next(), "the PID")?;
                let cores = match it.next() {
                    Some(list) => list.split(',').map(|c| c.parse()).collect::<Result<Vec<usize>, _>>(),
                    None => return refuse("taskset needs a PID and cores"),
                };
                match cores {
                    Ok(cores) => Write::Taskset { pid, cores },
                    Err(_) => return refuse("the cores have to be numbers"),
                }
            }
            "kill" => {
                let pid = number(it.next(), "the PID")?;
                match it.next().map(String::as_str) {
                    Some("15") => Write::Kill { pid, force: false },
                    Some("9") => Write::Kill { pid, force: true },
                    _ => return refuse("kill takes 15 or 9"),
                }
            }
            "nvidia-power-limit" => Write::NvidiaPowerLimit(number(it.next(), "the power limit")?),
            "nvidia-persistence" => match it.next().map(String::as_str) {
                Some("1") => Write::NvidiaPersistence(true),
                Some("0") => Write::NvidiaPersistence(false),
                _ => return refuse("nvidia-persistence takes 1 or 0"),
            },
            other => return refuse(format!("{other:?} is not something the helper does")),
        };
        write.check()?;
        out.push(write);
    }
    if out.is_empty() {
        return refuse("nothing to do");
    }
    Ok(out)
}

/// Makes one write. Only the helper (running as root) calls this, after [`parse`] checked it.
#[cfg(target_os = "linux")]
pub fn apply(write: &Write) -> Result<(), String> {
    use std::io::Write as _;

    fn into_file(path: &str, value: &str) -> Result<(), String> {
        // no create, no truncate: the file has to be there already, as every sysfs and procfs file is
        let mut f = std::fs::OpenOptions::new().write(true).open(path).map_err(|e| format!("{path}: {e}"))?;
        f.write_all(value.as_bytes()).map_err(|e| format!("{path}: {e}"))
    }

    fn os_error(what: &str) -> String {
        format!("{what}: {}", std::io::Error::last_os_error())
    }

    match write {
        Write::Sysfs { path, value } => into_file(path, value),
        Write::Sysctl { name, value } => {
            into_file(&format!("/proc/sys/{}", name.replace('.', "/")), &value.to_string())
        }
        Write::DropCaches => {
            // SAFETY: sync takes nothing and can not fail.
            unsafe { libc::sync() };
            into_file("/proc/sys/vm/drop_caches", "3")
        }
        Write::Renice { pid, nice } => {
            // SAFETY: setpriority takes plain numbers.
            let r = unsafe { libc::setpriority(libc::PRIO_PROCESS, *pid, *nice) };
            if r == 0 { Ok(()) } else { Err(os_error("renice")) }
        }
        Write::Taskset { pid, cores } => {
            // SAFETY: a zeroed cpu_set_t is the empty set.
            let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
            for &c in cores {
                // SAFETY: CPU_SET ignores numbers past the set's size.
                unsafe { libc::CPU_SET(c, &mut set) };
            }
            // SAFETY: the set is valid for the size given.
            let r = unsafe {
                libc::sched_setaffinity(*pid as libc::pid_t, std::mem::size_of::<libc::cpu_set_t>(), &set)
            };
            if r == 0 { Ok(()) } else { Err(os_error("taskset")) }
        }
        Write::Kill { pid, force } => {
            let signal = if *force { libc::SIGKILL } else { libc::SIGTERM };
            // SAFETY: kill takes plain numbers; check() refused pids 0 and 1 and anything negative.
            let r = unsafe { libc::kill(*pid as libc::pid_t, signal) };
            if r == 0 { Ok(()) } else { Err(os_error("kill")) }
        }
        Write::NvidiaPowerLimit(watts) => nvidia_smi(&["-pl", &watts.to_string()]),
        Write::NvidiaPersistence(on) => nvidia_smi(&["-pm", if *on { "1" } else { "0" }]),
    }
}

#[cfg(target_os = "linux")]
fn nvidia_smi(args: &[&str]) -> Result<(), String> {
    // pkexec runs us with a clean, safe PATH, so this finds the driver's own nvidia-smi
    let out = std::process::Command::new("nvidia-smi")
        .args(args)
        .output()
        .map_err(|e| format!("nvidia-smi: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let text =
        String::from_utf8_lossy(if out.stderr.is_empty() { &out.stdout } else { &out.stderr }).into_owned();
    Err(text.trim().lines().last().unwrap_or("nvidia-smi failed").to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn every_kind_of_write_goes_there_and_back() {
        let writes = vec![
            Write::Sysfs {
                path: "/sys/devices/system/cpu/cpu12/cpufreq/scaling_governor".into(),
                value: "performance".into(),
            },
            Write::Sysfs {
                path: "/sys/kernel/mm/transparent_hugepage/enabled".into(),
                value: "madvise".into(),
            },
            Write::Sysfs {
                path: "/sys/class/drm/card1/device/power_dpm_force_performance_level".into(),
                value: "high".into(),
            },
            Write::Sysctl { name: "vm.swappiness".into(), value: 10 },
            Write::DropCaches,
            Write::Renice { pid: 4242, nice: -5 },
            Write::Taskset { pid: 4242, cores: vec![0, 2, 3] },
            Write::Kill { pid: 4242, force: true },
            Write::NvidiaPowerLimit(250),
            Write::NvidiaPersistence(false),
        ];
        assert_eq!(parse(&args(&writes)), Ok(writes));
    }

    #[test]
    fn only_files_on_the_list() {
        let refused = [
            ["sysfs", "/etc/shadow", "x"],
            ["sysfs", "/sys/devices/system/cpu/cpu/cpufreq/scaling_governor", "performance"],
            ["sysfs", "/sys/devices/system/cpu/cpu0/../../../../etc/passwd", "x"],
            ["sysfs", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor/../x", "performance"],
            ["sysfs", "/sys/devices/system/cpu/cpu0x/cpufreq/scaling_governor", "performance"],
            ["sysfs", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_setspeed", "1000"],
            ["sysfs", "/sys/power/state", "mem"],
            ["sysfs", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor ", "performance"],
        ];
        for parts in refused {
            assert!(parse(&strings(&parts)).is_err(), "{parts:?} got through");
        }
        let fine = strings(&["sysfs", "/sys/devices/system/cpu/cpufreq/boost", "1"]);
        assert!(parse(&fine).is_ok());
    }

    #[test]
    fn only_sensible_values() {
        let refused = [
            ["sysfs", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor", "perf; rm -rf /"],
            ["sysfs", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor", "Performance"],
            ["sysfs", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor", ""],
            ["sysfs", "/sys/devices/system/cpu/cpu0/cpufreq/scaling_max_freq", "-1"],
            ["sysfs", "/sys/devices/system/cpu/cpu0/cpufreq/boost", "2"],
            ["sysfs", "/sys/kernel/mm/transparent_hugepage/enabled", "[always]"],
            ["sysfs", "/sys/class/drm/card0/device/power_dpm_force_performance_level", "manual"],
            ["sysctl", "vm.swappiness", "201"],
            ["sysctl", "vm.vfs_cache_pressure", "0"],
            ["sysctl", "kernel.sysrq", "1"],
            ["sysctl", "vm.swappiness", "ten"],
        ];
        for parts in refused {
            assert!(parse(&strings(&parts)).is_err(), "{parts:?} got through");
        }
    }

    #[test]
    fn processes_and_the_rest() {
        let refused: &[&[&str]] = &[
            &["kill", "1", "9"],
            &["kill", "0", "15"],
            &["kill", "-1", "9"],
            &["kill", "4242", "2"],
            &["renice", "4242", "-21"],
            &["renice", "4242", "20"],
            &["taskset", "4242", ""],
            &["taskset", "4242", "0,x"],
            &["nvidia-power-limit", "0"],
            &["nvidia-persistence", "yes"],
            &["sh", "-c", "id"],
            &[],
        ];
        for parts in refused {
            assert!(parse(&strings(parts)).is_err(), "{parts:?} got through");
        }
    }

    #[test]
    fn one_bad_write_refuses_them_all() {
        let mixed = strings(&["drop-caches", "sysfs", "/etc/hostname", "x"]);
        assert!(parse(&mixed).is_err());
        let short = strings(&["drop-caches", "kill", "4242"]);
        assert!(parse(&short).is_err());
    }
}
