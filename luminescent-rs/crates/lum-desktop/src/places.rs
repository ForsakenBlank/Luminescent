//! The folders the desktop writers work in, and the programs they may start.

use std::path::{Path, PathBuf};

use lum_core::paths::user_home;

/// Where the desktop's files live. Tests and `--smoke` use [`Places::under`], so nothing reaches the real
/// `~/.config`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    pub home: PathBuf,
    /// `~/.config` (`$XDG_CONFIG_HOME`).
    pub config: PathBuf,
    /// `~/.local/state` (`$XDG_STATE_HOME`).
    pub state: PathBuf,
    /// `~/.cache` (`$XDG_CACHE_HOME`).
    pub cache: PathBuf,
    /// `~/.local/share` (`$XDG_DATA_HOME`).
    pub share: PathBuf,
    /// Windows: `%LOCALAPPDATA%`, where Windows Terminal looks for fragments.
    pub local_app: PathBuf,
    /// Where open terminals are (`/dev/pts`); `None` keeps colour codes from ever reaching a real terminal.
    pub open_terminals: Option<PathBuf>,
    /// Whether programs that are running may be told to reload (kitty gets SIGUSR1). Off for test copies.
    pub signal_programs: bool,
    /// Luminescent's own data folder: backups of what is changed outside it go here.
    pub data: PathBuf,
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

impl Places {
    /// The user's own folders, with the XDG variables honoured.
    pub fn from_env(data: impl Into<PathBuf>) -> Places {
        let home = user_home();
        Places {
            config: env_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
            state: env_dir("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local").join("state")),
            cache: env_dir("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache")),
            share: env_dir("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local").join("share")),
            local_app: env_dir("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local")),
            open_terminals: cfg!(unix).then(|| PathBuf::from("/dev/pts")),
            signal_programs: true,
            home,
            data: data.into(),
        }
    }

    /// A pretend home folder: `root/.config`, `root/.local/state` and so on.
    pub fn under(root: impl Into<PathBuf>, data: impl Into<PathBuf>) -> Places {
        let home: PathBuf = root.into();
        Places {
            config: home.join(".config"),
            state: home.join(".local").join("state"),
            cache: home.join(".cache"),
            share: home.join(".local").join("share"),
            local_app: home.join("AppData").join("Local"),
            open_terminals: None,
            signal_programs: false,
            home,
            data: data.into(),
        }
    }

    /// The same folders, but nothing running is touched: a test copy of the app (`LUMINESCENT_HOME`) pointed at a
    /// copy of `~/.config` must not recolour the terminals that are open on the real desktop.
    pub fn without_running_programs(mut self) -> Places {
        self.open_terminals = None;
        self.signal_programs = false;
        self
    }

    pub fn terminal_backups(&self) -> PathBuf {
        self.data.join("terminal-backups")
    }

    pub fn caelestia_backups(&self) -> PathBuf {
        self.data.join("caelestia-backups")
    }

    /// Copies of the other files a theme changes (cava's config).
    pub fn desktop_backups(&self) -> PathBuf {
        self.data.join("desktop-backups")
    }
}

/// The folders programs are looked for in. The system's `PATH` normally; tests give a folder of stand-ins.
#[derive(Debug, Clone, Default)]
pub struct Tools {
    dirs: Vec<PathBuf>,
}

impl Tools {
    pub fn system() -> Tools {
        Tools {
            dirs: std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default(),
        }
    }

    pub fn in_dirs(dirs: Vec<PathBuf>) -> Tools {
        Tools { dirs }
    }

    pub fn which(&self, program: &str) -> Option<PathBuf> {
        let program = program.trim();
        if program.is_empty() {
            return None;
        }
        let exts: Vec<String> = if cfg!(windows) {
            vec![String::new(), ".exe".into(), ".cmd".into(), ".bat".into()]
        } else {
            vec![String::new()]
        };
        self.dirs
            .iter()
            .flat_map(|d| exts.iter().map(move |e| d.join(format!("{program}{e}"))))
            .find(|p| is_runnable(p))
    }

    pub fn has(&self, program: &str) -> bool {
        self.which(program).is_some()
    }
}

#[cfg(unix)]
fn is_runnable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_runnable(p: &Path) -> bool {
    p.is_file()
}
