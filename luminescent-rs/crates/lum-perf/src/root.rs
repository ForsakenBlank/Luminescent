//! Changes that need root go through `luminescent-helper` under pkexec, which asks for the password in the
//! desktop's own dialog (once per change). The helper accepts only what is on its allow-list (`lum_helper`).

pub use lum_helper::Write;

/// Makes these writes as root. Blocks until the password dialog is answered: call it on a worker thread.
pub fn run(writes: &[Write]) -> Result<(), String> {
    if writes.is_empty() {
        return Ok(());
    }
    imp::run(writes)
}

#[cfg(target_os = "linux")]
mod imp {
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    use super::Write;
    use crate::nvidia::find_program;

    /// The helper ships next to the app; a distribution package may put it on the PATH instead.
    fn helper() -> Option<PathBuf> {
        let beside = std::env::current_exe().ok()?.with_file_name("luminescent-helper");
        if beside.is_file() {
            return Some(beside);
        }
        find_program("luminescent-helper")
    }

    pub fn run(writes: &[Write]) -> Result<(), String> {
        let Some(pkexec) = find_program("pkexec") else {
            return Err("pkexec is not installed (sudo pacman -S polkit)".into());
        };
        let Some(helper) = helper() else {
            return Err("luminescent-helper is missing next to Luminescent".into());
        };
        let out = Command::new(pkexec)
            .arg(&helper)
            .args(lum_helper::args(writes))
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("pkexec: {e}"))?;
        if out.status.success() {
            return Ok(());
        }
        // pkexec's own codes for a dialog that was closed or a password that was not given
        if matches!(out.status.code(), Some(126 | 127)) {
            return Err("cancelled (no password given)".into());
        }
        let text = String::from_utf8_lossy(if out.stderr.is_empty() { &out.stdout } else { &out.stderr })
            .into_owned();
        Err(text.trim().lines().last().unwrap_or("it did not work").to_owned())
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::Write;

    pub fn run(_writes: &[Write]) -> Result<(), String> {
        Err("only on Linux".into())
    }
}
