# Baseline: the Python app's numbers

What Luminescent 1.9.21 (Python + PyQt6) measures today, so every Rust phase has numbers to beat. The budgets
are in [PERFORMANCE.md](PERFORMANCE.md); this file only records what the Python app does.

## Headless, measured in phase 0

Measured in the cloud session with `luminescent-rs/tools/measure_python.sh` (5 timed starts after one warm-up,
then 60 s idle, then the smoke test). No screen: `QT_QPA_PLATFORM=offscreen`, `LUMINESCENT_NO_HOOK=1` (no
Hyprland, so no hotkeys), a fresh data folder. Python 3.13.18, PyQt6 6.12.1 on Qt 6.12.0, Intel Xeon at 2.1 GHz,
4 threads, 16 GB.

| What | Python 1.9.21 (headless) | Rust budget | Notes |
|---|---|---|---|
| Start to "ready" log line | **276 ms** median, 274 ms best (warm cache) | ≤ 250 ms | `import Launcher` alone is 135 ms of that (Qt widgets, `core.widgets`, `core.theme`). Headless skips Hyprland, the tray and hotkeys, so a real start is slower |
| Idle CPU, overlay hidden, 60 s | **0.70 %** of one core | 0.0 % | Not zero: something still ticks while nothing is shown |
| Wake-ups while idle | **1.2 a second** (context switches, all threads) | under 1 a second | Same lead as above; worth finding which timer, so the Rust app does not copy it |
| Idle memory (RSS) after 60 s | **114 MB** | ≤ 60 MB, 100 MB hard limit | Before the overlay has ever been opened |
| Threads / child processes while idle | 2 / 0 | n/a | |
| `--smoke` (builds every page and pop-up once) | **16.4 s** | n/a | Mostly the smoke test's own waits; a check that nothing breaks, not a speed number |
| Program folder size | PyQt6 alone is 273 MB in the venv | ≤ 30 MB | The PyInstaller build is the number to compare in phase 15 |
| Fixture generator (`make_fixtures.py`) | 3.9 s | n/a | |

### The Rust app, phase 1 (headless core, no UI yet)

Measured with `luminescent-rs/tools/measure_rust.sh` in the same way (start to the "ready:" log line, 5 timed
starts after one warm-up, then 60 s idle). Release build, Intel Xeon at 2.3 GHz, 4 threads (a slightly different
cloud machine from the Python row). Phase 1 has no window, tray, hotkeys or modules yet, so this is the cost of
the core: settings, profiles, logging, the start guard, the ctl socket and two service threads. The comparison
that matters comes in phase 3 (Hello tray) and phase 5 (the overlay).

| What | Python 1.9.21 (headless) | Rust, phase 1 (headless) | Rust budget |
|---|---|---|---|
| Start to "ready" log line | 276 ms median, 274 ms best | **17 ms** median, 16 ms best (fresh folder); 17 / 17 ms with a copy of `fixtures/sample_home` | ≤ 250 ms |
| `main()` to ready (`--bench-startup`, inside the process) | n/a | 1.1 to 2.1 ms | n/a |
| Idle CPU, 60 s | 0.70 % | **0.00 %** | 0.0 % |
| Wake-ups while idle | 1.2 a second | **0.0** a second | under 1 a second |
| Idle memory (RSS) | 114 MB | **5 MB** | ≤ 60 MB |
| Threads / child processes | 2 / 0 | 3 / 0 (main + two service threads) | n/a |
| `--smoke` | 16.4 s | 12 to 14 ms | n/a |
| Program size | PyQt6 alone is 273 MB | 2.8 MB (one binary) | ≤ 30 MB |

Most of the 17 ms is the measuring loop itself (it polls the log every 10 ms and starts `grep` each time); the
app is ready about 2 ms after `main()` starts.

### 2.0.0 against 1.9.21 (phase 15)

The 2.0.0 release build, measured on the same kind of cloud machine as the phase 1 row (Intel Xeon at 2.3 GHz, 4
threads) with `tools/measure_rust.sh` (5 timed starts after a warm-up, then 60 s idle) and `--idle-check 20`. Two
ways: with a window under Xvfb, where Mesa's llvmpipe draws in software, and `--headless`. The container has no GPU,
no Hyprland, no D-Bus session and no sound server, so the tray, hotkeys and audio are off and some services retry
with a back-off. "Fresh" is an empty data folder, "sample" a copy of `fixtures/sample_home` (a 1.9 setup, so the
first start of 2.0 zips it first).

| What | Python 1.9.21 | Rust 2.0.0 | Budget |
|---|---|---|---|
| Start to "ready" log line | 276 ms median, 274 ms best | **15 ms** median, 15 ms best (fresh); 16 / 15 ms (sample, the safety zip included) | ≤ 250 ms: met |
| `main()` to ready (`--bench-startup`) | n/a | 5.2 ms (fresh), 4.7 ms (sample) | n/a |
| Overlay first frame (`--idle-check` opens and hides it once) | n/a here | 22.8 ms (fresh), 17.0 ms (sample), on llvmpipe | ≤ 50 ms: met |
| Idle CPU, `--idle-check 20` | 0.70 % | **0.00 %** headless and with a window (sample); 0.28 % with a window on a fresh folder | 0.0 %: met, except the fresh window (below) |
| Wake-ups while idle | 1.2 a second | **0.4** headless, **0.3** with a window (sample); 14.0 with a window on a fresh folder | under 1: met, except the fresh window |
| Idle memory (RSS) | 114 MB | **25 MB** headless (3 MB private); 142 to 150 MB with a window, of which 43 to 44 MB private and the rest llvmpipe's libraries and buffers | ≤ 60 MB: met headless; with a window waits on a real GPU |
| Idle on Hyprland (the user's PC, RTX 4060, two screens, `--idle-check 20`, sample setup without a running timer or an open panel) | n/a | **0.00 to 0.01 %** CPU, **0 painted** passes, **2.2 to 2.5** wake-ups a second, 138 to 140 MB RSS of which **28 to 29 MB private** | CPU and painting: met. Wake-ups: explained (below). Memory: met by the private part, the rest is NVIDIA's driver |
| Threads / child processes | 2 / 0 | 19 headless, 23 to 29 with a window / 0 | n/a |
| `--smoke` (every page, panel and pop-up once) | 16.4 s | 3.8 to 3.9 s | n/a |
| Program folder | 316.2 MB unpacked (download 120.8 MB; Windows zip 78.6 MB) | **45.6 MB** (download 19.3 MB) | ≤ 30 MB: **missed** (below) |
| `opt-level = "s"` instead of 3 | n/a | 34.3 MB binary (24 % smaller), 34.7 MB folder | still over 30 MB |

**How to read it.** Start-up is 18 times faster, and a headless start needs a fifth of the memory. The idle budget
holds in the steady state: a 70 s trace of the window build sits at 0 wake-ups a second outside short bursts (the
first 10 s of start-up and prewarm, one around 30 s, and on a fresh folder one around 70 s), and the bursts come
from services that retry what this container does not have. The fresh-folder window run is over budget because the
first start shows "Bring your setup over?", a real window that paints twice, on top of the prewarm burst that every
phase since 11 has seen here; it has to be checked on a real desktop (`--idle-check 20`), as PROGRESS.md lists.

**On a real Hyprland desktop.** The first runs on the user's PC were far over budget (up to 486 painted passes and
1 200 wake-ups a second), and `--idle-check` gained a "woken by" line to say why. Most of it was not idle at all: the
sample setup opens the Notes panel at start and pins a sticky note (as Python does), so moving the mouse over them
repainted them; Zen, Roblox Studio and Sober had sound playing, so Hearing Guard was metering (9 wake-ups a second,
0.10 % CPU, the "with music" budget); and the sample's running timer refreshes the tray tooltip every 15 s. Three
leaks were real and are fixed: Reminders woke the UI thread once a minute to look at the clock (a pass paints, so it
now waits on a clock thread of its own and wakes the UI only when one is due), and Atlas Sync's first calendar check at
5 s and the Calculator's currency rates at 8 s landed inside the measuring (`--idle-check` now waits 12 s, and skips the
daily update check). What is left, 2.2 to 2.5 wake-ups a second, is Hyprland asking every window whether it still
answers (`xdg_wm_base.ping`, about every 1.5 s, seen with `WAYLAND_DEBUG=client`; nothing else arrived while
measuring): each ping wakes the Wayland reader and the UI thread to answer it, and nothing paints. Every program with a
window gets the same pings, so this is written up as explained rather than missed. With a GPU driver loaded the RSS
holds the driver's libraries (about 110 MB for NVIDIA's), so `--idle-check` now judges the private part when windows
are drawn, as it already did for llvmpipe.

**Size.** The program folder misses the 30 MB budget: one 45.2 MB binary plus the 0.4 MB root helper. `opt-level = "s"` takes the binary to 34.3 MB, still over, at the cost of slower code in the hot paths (the audio meters, the sampler, drawing), so the release profile stays at `opt-level = 3`.
The download is still a sixth of 1.9.21's and the unpacked folder a seventh, so the budget is written up as missed
on purpose rather than chased by dropping features or the panic isolation (`panic = "unwind"`).

### Not measurable without a screen

These need a real desktop and are filled in from the table below, or by the phase that owns them:

| What | Rust budget | How to measure on the Python app |
|---|---|---|
| Overlay open (hotkey to first frame) | ≤ 50 ms | screen recording at 60 fps or more, count frames from the key press to the dim |
| Page switch | ≤ 16 ms | same, `Ctrl+1` to `Ctrl+2` |
| Theme switch | ≤ 16 ms | same, click a theme on the Themes page |
| Hotkey dispatch | ≤ 5 ms p99 | `data/launcher.log` with debug logging, or the Rust phase 3 tracer |
| Memory with the overlay open on two monitors | ≤ 150 MB | RSS from `/proc/<pid>/status` (Linux) or Task Manager (Windows) while it is open |
| Palette search with 2 000 entries | ≤ 5 ms | not measured in Python; the Rust benchmark sets it |
| Dashboard drag with 30 boxes and 300 items | 60 fps | screen recording while dragging |
| Settings page open | ≤ 30 ms | screen recording |
| Performance sampler at 1 Hz | ≤ 1 % of one core, no child processes | CPU of the app with the Performance window open for 60 s (the Python one spawns `nvidia-smi`) |
| Hearing Guard with music / silence | ≤ 0.5 % / 0 % | CPU of the app for 60 s with music playing, then with nothing playing |

## On your machines

Run these on your real setup and paste the row each one prints into the table. They copy your data folder (or
start fresh) into a temporary folder, so your real data is never used or changed. By default the copy runs next to
your normal Luminescent without hotkeys (`LUMINESCENT_NO_HOOK=1`); add `WITH_HOTKEYS=1` / `-WithHotkeys` after
quitting your normal Luminescent to include hotkey set-up in the start time.

Hyprland (from the repo folder, with the `.venv` from the README):

```bash
COPY_FROM=~/.local/share/Luminescent luminescent-rs/tools/measure_python.sh
```

The downloaded build instead of the source:

```bash
COPY_FROM=~/.local/share/Luminescent luminescent-rs/tools/measure_python.sh ~/Luminescent/Luminescent
```

Windows 11 (PowerShell, from the repo folder):

```powershell
powershell -ExecutionPolicy Bypass -File luminescent-rs\tools\measure_python.ps1 -CopyFrom "$env:LOCALAPPDATA\Luminescent"
```

The PowerShell script could not be run in the cloud session (no PowerShell there); if it fails, the error is
the first thing to fix. It has no wake-up count (Windows does not show context switches per process without
extra tools).

| Machine | Desktop | Data | Hotkeys | Start to ready (median / best of 5) | Idle CPU (60 s) | Wake-ups/s | Idle RSS | Threads | Child processes | Smoke test |
|---|---|---|---|---|---|---|---|---|---|---|
| Intel Xeon 2.1 GHz, 4 threads (cloud) | headless | fresh | no | 276 / 274 ms | 0.70 % | 1.2 | 114 MB | 2 | 0 | 16396 ms (ok) |
| _your Hyprland PC_ | | | | | | | | | | |
| _your Windows PC_ | | | | | | | | | | |

Also worth noting by hand on each machine, from a screen recording or a stopwatch feel: how long the overlay takes
to appear the first time and the second time, and how long a theme switch takes on the Themes page.
