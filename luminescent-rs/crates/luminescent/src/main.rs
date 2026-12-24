//! Luminescent: small tools a hotkey away.
//!
//!     luminescent                       start (or, if it is running already, ask it to open)
//!     luminescent --smoke               start, check every part once, then quit (0 when all is well)
//!     luminescent --bench-startup       start, print how long it took to be ready, then quit
//!     luminescent --safe-mode           start without modules and with automations paused
//!     luminescent --idle-check <secs>   start, measure idle CPU, wake-ups and memory, print them, then quit
//!     luminescent --spike <name>        one of the UI framework checks (`--spike list` names them)
//!     luminescent ctl <command>         talk to the running app (`luminescent ctl help` lists the commands)
//!     luminescent --strip-metadata <paths>   clean copies into the Metadata save folder (Dolphin / Explorer menu)

// a release build on Windows starts without a console window, as the PyInstaller build did
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ctl;
mod idle;
mod launcher;
mod layers;
mod shell;
mod smoke;
mod spike;
mod watchdog;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand};
use lum_core::Paths;
use lum_platform::ipc::CtlEndpoint;

#[derive(Parser)]
#[command(name = "luminescent", version, about = "Small tools a hotkey away.")]
struct Cli {
    /// Start, check every part once, then quit with 0 when all is well (used to test a build)
    #[arg(long)]
    smoke: bool,

    /// Start, print the time from start to ready, then quit
    #[arg(long)]
    bench_startup: bool,

    /// Start without modules and with automations paused
    #[arg(long)]
    safe_mode: bool,

    /// Start, sit idle for this many seconds, print CPU, wake-ups and memory, then quit (1 when over budget)
    #[arg(long, value_name = "SECS")]
    idle_check: Option<u64>,

    /// Run without any windows, even with a display
    #[arg(long)]
    headless: bool,

    /// Draw with this renderer: glow (OpenGL) or wgpu (needs a build with --features wgpu)
    #[arg(long, default_value = "glow")]
    renderer: shell::Renderer,

    /// Run one of the UI framework checks instead of the app: list, overlay, clickthrough, nofocus, drop,
    /// idle, form, wires, note
    #[arg(long, value_name = "NAME")]
    spike: Option<String>,

    /// How long a timed spike runs, in seconds
    #[arg(long, value_name = "SECS")]
    secs: Option<u64>,

    /// Make cleaned copies of these files or folders in the Metadata save folder
    #[arg(long, num_args = 1.., value_name = "PATHS", allow_hyphen_values = true)]
    strip_metadata: Option<Vec<PathBuf>>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Send a command to the running Luminescent: overlay [page], toggle, hide, palette, settings, action <id>,
    /// theme <name>, module <key> on|off, notify <title> | <text> and more. `ctl help` lists them all
    Ctl {
        #[arg(required = true, num_args = 1.., allow_hyphen_values = true)]
        command: Vec<String>,
    },
}

fn main() -> ExitCode {
    let started = Instant::now();
    if std::env::args_os().len() > 1 {
        lum_platform::instance::attach_parent_console();
    }
    let cli = Cli::parse();

    if let Some(paths) = cli.strip_metadata {
        // the Dolphin / Explorer menu: no window and no lock needed
        return strip_metadata(&paths);
    }
    if let Some(Command::Ctl { command }) = cli.command {
        if command == ["help"] {
            println!("{}", ctl::HELP);
            return ExitCode::SUCCESS;
        }
        return send_ctl(&command.join(" "));
    }

    if let Some(name) = cli.spike {
        return ExitCode::from(spike::run(&name, cli.renderer, cli.secs));
    }

    let options = launcher::Options {
        smoke: cli.smoke,
        bench: cli.bench_startup,
        safe_mode: cli.safe_mode,
        headless: cli.headless || std::env::var_os("LUMINESCENT_HEADLESS").is_some_and(|v| !v.is_empty()),
        idle_check: cli.idle_check,
        renderer: cli.renderer,
    };
    match launcher::run(options, started) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            tracing::error!(target: "unhandled", "Luminescent could not start: {e:#}");
            eprintln!(
                "Luminescent could not start: {e:#}\nStart it again; after two failed starts it starts in safe mode."
            );
            ExitCode::from(1)
        }
    }
}

/// `--strip-metadata <files or folders>` (the Dolphin and Explorer right-click menus): clean copies into the
/// save folder, then a desktop notification. No window, and no running Luminescent needed. Settings are read
/// straight from settings.json, as the Python app did, so nothing is written but the copies.
fn strip_metadata(paths: &[PathBuf]) -> ExitCode {
    let saved: serde_json::Value = std::fs::read_to_string(Paths::from_env().settings_file())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let section = saved.get("metadata").cloned().unwrap_or_default();
    let out_root = match section.get("save_dir").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
        Some(dir) => PathBuf::from(lum_platform::runner::expand(dir)),
        None => lum_core::paths::user_home().join("Documents").join("MetaStripped"),
    };
    let quality = section.get("jpeg_quality").and_then(|v| v.as_u64()).unwrap_or(95).clamp(1, 100) as u8;
    let on = |key: &str| section.get(key).and_then(|v| v.as_bool()).unwrap_or(true);
    let options = lum_metadata::Options {
        jpeg_quality: quality,
        keep_dates: on("keep_dates"),
        lossless: on("lossless"),
        keep_profile: on("keep_colour_profile"),
    };
    let (done, errors) = lum_metadata::strip_paths(paths, &out_root, &options);
    let message = lum_metadata::summary(done, &errors, &out_root);
    lum_platform::notify::show_now("Metadata Stripper", &message, 6000, None);
    println!("{message}");
    if errors.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) }
}

fn send_ctl(line: &str) -> ExitCode {
    let endpoint = CtlEndpoint::for_home(&Paths::from_env());
    match endpoint.request(line, Duration::from_secs(10)) {
        Ok(answer) => {
            println!("{answer}");
            if answer.starts_with("error:") { ExitCode::from(1) } else { ExitCode::SUCCESS }
        }
        Err(e) => {
            eprintln!("Luminescent is not running ({}: {e}).", endpoint.describe());
            ExitCode::from(2)
        }
    }
}
