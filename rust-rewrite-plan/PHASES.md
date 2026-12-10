# Phases

Every phase of the rewrite, in order. Each one has:

* **Share**: how much of the whole rewrite it is, by size and difficulty (all shares add up to 100 %).
* **Progress when done**: where the overall progress bar sits once the phase is finished.
* **Checkpoints**: progress *inside* the phase (25 / 50 / 75 / 100 %). Overall progress at any moment is
  `progress before this phase + share × checkpoint %`. Example: phase 6 (share 6 %) at its 50 % checkpoint is
  `37 + 6 × 0.5 = 40 %` overall.
* **Model** and **effort**: what to set the session to. "Helpers" are small side jobs a cheaper model can do.
* **Sessions**: a rough count of focused Claude Code sessions.
* **Read first**: the Python files that are the spec for this phase.
* **Done when**: the definition of done. The phase is not finished until every line is true.
* **Prompt**: paste it as the first message of the session. Every prompt is complete on its own.

Quick table:

| # | Phase | Share | Progress when done | Model | Effort |
|---|---|---|---|---|---|
| 0 | Groundwork | 2 % | 2 % | Sonnet 5.5 | medium |
| 1 | Workspace + core infrastructure | 5 % | 7 % | Opus 5.5 | high |
| 2 | UI foundation + widget kit (decision gate) | 7 % | 14 % | Opus 5.5 | xhigh |
| 3 | Platform layer | 9 % | 23 % | Opus 5.5 | xhigh |
| 4 | Themes | 8 % | 31 % | Sonnet 5.5 | high |
| 5 | Overlay shell, palette, cheat sheet, notifications | 6 % | 37 % | Opus 5.5 | high |
| 6 | Dashboard | 6 % | 43 % | Sonnet 5.5 | high |
| 7 | Settings page, profiles, backups | 4 % | 47 % | Sonnet 5.5 | medium |
| 8 | Everyday tools | 10 % | 57 % | Sonnet 5.5 | high |
| 9 | Screen tools | 5 % | 62 % | Opus 5.5 | high |
| 10 | Automation | 9 % | 71 % | Opus 5.5 | xhigh |
| 11 | System modules | 10 % | 81 % | Opus 5.5 then Sonnet 5.5 | high |
| F | Fix track (asked for 2026-12-02; before phase 12, not in the overall %) | own track | own | Sonnet 5.5 / Opus 5.5 | high / xhigh |
| 12 | Audio + media | 5 % | 86 % | Opus 5.5 | high |
| 13 | Privacy, sync, keybinds | 6 % | 92 % | Opus 5.5 | xhigh |
| 14 | Desktop integration | 4 % | 96 % | Sonnet 5.5 | high |
| 15 | Migration, packaging, release | 4 % | 100 % | Opus 5.5 | high |
| 16 | Beyond parity (own track) | own track | own 0 to 100 % | varies | varies |

---

## Phase 0: Groundwork (baseline numbers + golden fixtures)

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 2 % | **2 %** | Sonnet 5.5 | medium | 1 to 2 | none |

**Goal.** Before writing any Rust, capture what "correct" and "fast enough" mean. Dump the Python app's specs
(settings schema, automation nodes, tables) as JSON, generate golden input/output fixtures for every piece of
pure logic and every file format, and measure the Python app so the Rust one has numbers to beat.

**Read first.** `core/settings.py`, `core/automation.py` (the `@node` lines and `F` fields), `core/events.py`,
`core/hotkeys.py`, `core/timeparse.py`, `core/convert.py`, `modules/calculator.py`, `modules/reminders.py`
(schedule maths), `core/tones.py`, `core/theme.py`, `core/themes.py`, `modules/vault_store.py`,
`core/atlas_sync.py`, `modules/promptlog.py`, `core/hyprbinds.py`, `core/terminal.py`, `core/backup.py`,
`tests/`, `tools/shots.py`.

**Deliverables.**

* `luminescent-rs/tools/make_fixtures.py`: runs with the Python app's venv, `QT_QPA_PLATFORM=offscreen`,
  `LUMINESCENT_NO_HOOK=1` and a throw-away `LUMINESCENT_HOME`. It fixes the clock and randomness where needed
  and writes `luminescent-rs/fixtures/`:
  * **Specs**: `settings_schema.linux.json` and `settings_schema.windows.json` (reload `core.settings` with
    `IS_WIN` patched, since help texts differ), `settings_defaults.json`, `automation_nodes.json` (every node
    type with ports, fields, defaults, static choices, help, width), `events.json`, `pages.json` (nav pages,
    extra pages, start panels, tray items), `theme_presets.json` (presets, colour roles, built-in theme pack),
    `keys.json` (key aliases, keysyms, modifier masks).
  * **Behaviour cases** (input → expected output): calculator (sums, functions, percentages, bases, pins,
    errors, limits), time parsing, reminder next-fire times for every schedule type, hotkey normalise / pretty /
    to-Hyprland / validate, tones and theme generation, gradient sampling, automation `compare()` and token
    expansion, unit / currency (fixed rates) / date conversions.
  * **Format cases**: a vault made with a known password, decoy and recovery key plus files, with what each file
    decrypts to; Atlas frames sealed with a fixed code and nonce plus record fingerprints; shell history samples
    (fish, bash, zsh, PowerShell) with their parsed rows; Hyprland config samples with parsed binds and their
    descriptions, and edit results; terminal / fish / fastfetch output for sample themes; old settings files with
    their migrated result.
  * `fixtures/sample_home/`: a complete data folder with one realistic example of every data file listed in
    DATA_AND_MIGRATION.md.
* `rust-rewrite-plan/BASELINE.md`: the Python app's numbers (see PERFORMANCE.md for the list) measured headless
  here, plus `luminescent-rs/tools/measure_python.sh` (and a PowerShell twin) for the user to run on their real
  Hyprland machine and on Windows, with a table to paste the results into.
* FEATURE_INVENTORY.md checked against the code, README and CHANGELOG; anything missing added.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 0.5 % | Generator skeleton; all spec dumps written |
| 50 % | 1 % | Behaviour fixtures for all pure logic |
| 75 % | 1.5 % | Format fixtures (vault, Atlas, histories, Hyprland configs, terminal, settings migration) and `sample_home/` |
| 100 % | 2 % | BASELINE.md with headless numbers and the measuring scripts; inventory reviewed |

**Done when.**

* Running the generator twice produces no diff (deterministic).
* Every fixture file has a short README line saying what made it and what it pins down.
* BASELINE.md has the headless numbers and clear steps for the real-machine numbers.
* FEATURE_INVENTORY.md has been checked line by line against the code.

**Watch out for.** Modules that import PyQt6 at the top need the offscreen platform. Anything using `datetime.now()`
or `secrets` needs patching for determinism. Never write into the real data folder.

**Prompt.**

```text
We are rewriting Luminescent (this repo: a Python + PyQt6 tray app) as a native Rust app. The whole plan is in
rust-rewrite-plan/. Read rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 0 section),
rust-rewrite-plan/PROGRESS.md, rust-rewrite-plan/TESTING.md, rust-rewrite-plan/DATA_AND_MIGRATION.md and
rust-rewrite-plan/FEATURE_INVENTORY.md before doing anything. If PROGRESS.md shows Phase 0 already started,
continue from its handoff note instead of starting over.

This session is Phase 0: groundwork. No Rust yet. The goal is to capture what "correct" means as golden fixtures
generated from the Python code, and to measure the Python app.

1. Set up the Python app's environment (python -m venv .venv, pip install -r requirements.txt; skip packages that
   only exist on Windows). Use QT_QPA_PLATFORM=offscreen, LUMINESCENT_NO_HOOK=1 and a throw-away
   LUMINESCENT_HOME for everything. Never touch a real data folder.
2. Write luminescent-rs/tools/make_fixtures.py that writes luminescent-rs/fixtures/ exactly as the Phase 0
   "Deliverables" list says: spec dumps (settings schema for Linux and Windows by reloading core.settings with
   IS_WIN patched, defaults, automation node types, events, pages, theme presets, key tables), behaviour cases
   for all pure logic, format cases (vault, Atlas frames, shell histories, Hyprland configs, terminal output,
   settings migrations) and fixtures/sample_home/ with one realistic example of every data file. Patch the clock
   and randomness so output is deterministic. Import the Python modules directly; do not copy their logic.
3. Measure the Python app headless (smoke test time, time to "ready" from the log, RSS and CPU after 60 s idle)
   and write rust-rewrite-plan/BASELINE.md. Add luminescent-rs/tools/measure_python.sh and measure_python.ps1
   so I can measure on my real Hyprland and Windows machines, with a table in BASELINE.md for my numbers.
4. Check FEATURE_INVENTORY.md line by line against the code, README.md and CHANGELOG.md and add anything missing.

Rules: write code the way a careful human developer would (plain names, comments only where they explain why,
no banner comments, no emoji). Never use em dashes in anything you write. Commit after each checkpoint in the
Phase 0 table with a short plain commit message.

Finish: run the generator twice and confirm there is no diff. Update rust-rewrite-plan/PROGRESS.md: tick the
checkpoints you finished, set the phase and overall percentages, and write a handoff note (what is done, what is
left, anything surprising). If you run low on room, stop at a checkpoint boundary and write the handoff note.
```

---

## Phase 1: Cargo workspace + core infrastructure

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 5 % | **7 %** | Opus 5.5 | high | 2 to 3 | Haiku 5.5 (low): CI YAML and crate README stubs |

**Goal.** The skeleton every later phase hangs off: the workspace, CI on Linux and Windows, and `lum-core` with
paths, storage, logging, settings with profiles, the event bus, the action registry, usage tracking, backups,
fault isolation, single instance, the ctl socket and the command line. At the end the binary starts headless,
loads a real settings file and quits cleanly, and `--smoke` passes in CI on both systems.

**Read first.** `core/__init__.py`, `core/settings.py`, `core/module.py`, `modules/__init__.py`, `core/events.py`,
`core/guard.py`, `core/usage.py`, `core/backup.py`, `Launcher.py` (start-up, logging, single instance, safe mode,
shutdown), `.github/workflows/check.yml`.

**Deliverables.**

* `luminescent-rs/` workspace with the crates from ARCHITECTURE.md (empty ones are fine for now), a pinned stable
  `rust-toolchain.toml`, workspace lints (clippy warnings as errors in CI), `rustfmt.toml`, `deny.toml`.
* `luminescent-rs/CLAUDE.md` copied from `rust-rewrite-plan/CLAUDE-for-rust-project.md` (fill in the commands).
* `.github/workflows/rust.yml`: fmt, clippy, tests and `--smoke` on `ubuntu-22.04` and `windows-latest`,
  only when `luminescent-rs/**` changes. The Python workflows stay as they are.
* `lum-core`:
  * paths: the same rules as `core/__init__.py` (`LUMINESCENT_HOME`, `%LOCALAPPDATA%\Luminescent`,
    `~/.local/share/Luminescent`); a dev build defaults to a separate folder so it can never touch real data.
  * storage: atomic `save_json` (tmp + fsync + rename) and `load_json` (default on missing, `.bad` on unreadable).
  * logging: `tracing` to `data/launcher.log` (rotating 512 KB, 2 backups) and stdout on a terminal.
  * settings: schema loaded from the phase 0 dump (embedded per OS), store that keeps unknown sections and keys,
    `get` / `set` / `section`, change notifications, quiet saves, every `_migrate` rule (tested with the migration
    fixtures), profiles (`profiles.json`, `data/profiles/<id>.json`, shared sections).
  * event bus with the names from `events.json`; action registry (`id`, label, hint, callback).
  * usage (`usage.json`, `activity.jsonl`) and backups (the same file list and zip layout as `core/backup.py`,
    weekly automatic backup keeping 5, import that zips the current files first).
  * `Faults` (6 in a minute switches a part off) and `StartGuard` (`starting.json`, safe mode after two failed
    starts); a panic hook that writes `data/crash.log`.
  * the `Module` trait and registry from ARCHITECTURE.md.
* `luminescent` binary: clap CLI (`--smoke`, `--strip-metadata <paths>` stub, `--safe-mode`, `ctl <command>`),
  single instance (lock file + local socket via `interprocess`), a tokio runtime for services, clean shutdown.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 3.25 % | Workspace, toolchain, lints, CI green with empty crates, CLAUDE.md in place |
| 50 % | 4.5 % | Paths, storage, logging, settings + profiles + migrations, all passing the phase 0 fixtures |
| 75 % | 5.75 % | Event bus, actions, usage, backups, guard, start guard, module trait |
| 100 % | 7 % | Binary with CLI, single instance, ctl socket, `--smoke`; CI green on Linux and Windows |

**Done when.**

* `cargo test --workspace` passes, including every settings and migration fixture.
* Loading `fixtures/sample_home/settings.json` and saving it again changes nothing (byte-for-byte after
  normalising whitespace), unknown keys included.
* A second instance hands its command to the first and exits.
* CI is green on both systems, and the Python CI is untouched.

**Watch out for.** Settings help texts differ per OS. `settings.json` sits in `HOME_DIR`, not `DATA_DIR`. The
Python `_merge` drops unknown keys; the Rust store must keep them (the Python app must still be able to read what
Rust writes, and vice versa).

**Prompt.**

```text
We are rewriting Luminescent (this repo: a Python + PyQt6 tray app) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 1 section), rust-rewrite-plan/PROGRESS.md,
rust-rewrite-plan/ARCHITECTURE.md, rust-rewrite-plan/DATA_AND_MIGRATION.md, rust-rewrite-plan/TESTING.md and
rust-rewrite-plan/CLAUDE-for-rust-project.md first. If PROGRESS.md shows Phase 1 already started, continue from
its handoff note.

This session is Phase 1: the Cargo workspace and core infrastructure. The Python code is the spec: read
core/__init__.py, core/settings.py, core/module.py, modules/__init__.py, core/events.py, core/guard.py,
core/usage.py, core/backup.py, Launcher.py and .github/workflows/check.yml before writing Rust.

Build everything in the Phase 1 "Deliverables" list:
- luminescent-rs/ as a Cargo workspace with the crates from ARCHITECTURE.md, a pinned stable toolchain,
  workspace lints, rustfmt and cargo-deny config.
- Copy rust-rewrite-plan/CLAUDE-for-rust-project.md to luminescent-rs/CLAUDE.md and fill in the real commands.
- .github/workflows/rust.yml running fmt, clippy (warnings as errors), tests and the --smoke run on ubuntu-22.04
  and windows-latest, only for changes under luminescent-rs/. Leave the Python workflows alone.
- lum-core: paths, atomic JSON storage, tracing logs, the settings store driven by the schema dumped in
  luminescent-rs/fixtures (keep unknown sections and keys, port every _migrate rule, profiles with shared
  sections), event bus, action registry, usage tracking, backups, Faults, StartGuard, panic hook, Module trait.
- The luminescent binary: clap CLI (--smoke, --strip-metadata stub, --safe-mode, ctl), single instance with a
  local socket, a small tokio runtime for services, clean shutdown.

Test against the phase 0 fixtures: settings defaults, migrations, and a load/save round trip of
fixtures/sample_home/settings.json that changes nothing. Develop with LUMINESCENT_HOME pointing at a temp copy,
never a real data folder.

Rules: follow luminescent-rs/CLAUDE.md once it exists. Code should read like a careful human Rust developer wrote
it: plain names, small functions, comments only where they explain why, no banner comments, no emoji. Never use
em dashes in code, comments, docs or commit messages. Commit after each checkpoint.

Finish: cargo fmt, cargo clippy --workspace -- -D warnings, cargo test --workspace, and --smoke must all pass.
Update rust-rewrite-plan/PROGRESS.md (tick checkpoints, set percentages, handoff note) and add any decision you
made to the decision log in ARCHITECTURE.md. Stop at a checkpoint boundary if you run low on room.
```

---

## Phase 2: UI foundation + widget kit (the decision gate)

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 7 % | **14 %** | Opus 5.5 | xhigh | 3 to 4 | none |

**Goal.** Prove the UI framework on real desktops, then build the widget kit everything else uses. First a spike
that checks the hard requirements on Hyprland and Windows 11 and records the numbers. If egui passes, build the
kit: fonts, theme tokens, every basic widget in Luminescent's look, floating panels, dialogs, menus, the
animator, gradient and glow painting, and a headless snapshot harness.

**Read first.** `UI_OVERVIEW.md`, `core/widgets.py`, `core/theme.py` (tokens and stylesheet), `core/anim.py`,
`core/ux.py`, `ui/toast.py` (for card styling), `Luminescent UI mockups/` (the target look), `assets/fonts/`.

**Deliverables.**

* **Spike** (`luminescent --spike <name>` or a `spikes/` example), measuring on Hyprland and Windows 11:
  1. a transparent, frameless, always-on-top, dimmed window covering every monitor;
  2. switching a window between click-through and normal;
  3. opening a window without stealing keyboard focus;
  4. dropping files from Dolphin / Explorer onto a window;
  5. idle CPU and RAM with nothing changing, for `glow` and `wgpu`;
  6. a 300-field form scrolling smoothly;
  7. 400 bezier wires plus 100 animated pulses at 60 fps;
  8. editing a 50 000 character note without lag.
  Results go into `rust-rewrite-plan/SPIKE_RESULTS.md`, and the decision (egui or iced, glow or wgpu) into the
  decision log. On Hyprland, windows can be placed with a minimal `hyprctl dispatch` for the spike; phase 3 does
  it properly.
* **lum-ui foundation**: eframe app with a hidden root viewport; Geist and Geist Mono embedded; a `Tokens`
  struct built from a palette (hard-coded Dark and Light until phase 4) and applied to `egui::Style`; text scale.
* **Widget kit** in Luminescent's look: labels with tones (primary, secondary, muted, accent, accent2, danger),
  mono caps labels with letter spacing, buttons (primary, ghost, danger, icon), text input, multi-line input,
  combo, spin box, slider, opacity slider, checkbox and switch, colour swatch button, hotkey field (visual only for
  now), cards, section headers, tooltips, context menus, the 9-way anchor bar, rounded dialogs (confirm, ask text,
  message), virtualised lists, a dim overlay.
* **FloatingPanel**: frameless always-on-top panel with header (accent bar, title, buttons, ✕), drag by header,
  edge resize, an "edit" look, opacity, remembered geometry.
* **Animator** (styles Caelestia / Smooth / Snappy, speeds, per-kind switches, off in performance mode) and
  painters for linear / radial / sweep gradients and the cached glow.
* **Tests**: `egui_kittest` snapshot harness; a widget gallery page in Dark and Light; `--smoke` builds it.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 8.75 % | eframe skeleton, fonts, tokens, multi-monitor transparent overlay demo |
| 50 % | 10.5 % | All eight spike checks measured on both systems; gate decision recorded |
| 75 % | 12.25 % | Widget kit, FloatingPanel, dialogs, menus, animator, gradient and glow painters |
| 100 % | 14 % | Gallery in both themes, snapshot tests, `--smoke` builds every widget |

**Done when.**

* SPIKE_RESULTS.md has real numbers from both systems and the gate decision is in the decision log.
* Every widget the Python app's stylesheet styles has a Rust twin in the gallery, in Dark and Light.
* Snapshot tests run in CI; idle CPU is 0 % with the gallery open and nothing moving.

**Watch out for.** The cloud session has no display: write the spike so the user can run it with one command and
paste the numbers back. Transparent windows on Windows behave differently on `glow` and `wgpu`. Wayland file
drops into winit windows may not work; if not, record it and plan the fallback (an "Add files…" button plus a
native drop handler later) instead of switching frameworks over it alone.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 2 section), rust-rewrite-plan/PROGRESS.md
(including the Phase 1 handoff note), rust-rewrite-plan/ARCHITECTURE.md (especially D1, the UI framework, and
the decision log D7 to D17), rust-rewrite-plan/PERFORMANCE.md, rust-rewrite-plan/RISKS.md,
rust-rewrite-plan/BASELINE.md and luminescent-rs/CLAUDE.md first. If PROGRESS.md shows Phase 2 already started,
continue from its handoff note instead of starting over. If luminescent-rs/Cargo.toml is missing on your branch,
Phase 1 is not merged yet: fetch the branch claude/fervent-mayer-9vmvr9 and work from it.

This session is Phase 2: prove the UI framework, then build the widget kit. The look is specified by
UI_OVERVIEW.md, core/widgets.py, core/theme.py, core/anim.py, core/ux.py, ui/toast.py and the mock-ups in
"Luminescent UI mockups/". Read them first.

What Phase 1 left for you (details in the handoff note):
- The binary's main thread runs a crossbeam select! loop in crates/luminescent/src/launcher.rs over ctl
  requests, service messages and the usage flush timer. eframe must own the main thread, so move that loop into
  the eframe app: drain the same channels in update(), and give the tokio services a way to call
  ctx.request_repaint() (keep the egui::Context somewhere they can reach) so a ctl request, a signal or a timer
  wakes the UI without polling. Ctrl+C, `luminescent ctl quit` and closing must still shut down cleanly (usage
  flushed, modules stopped, start guard cleared, socket removed); crates/luminescent/tests/instance.rs checks it.
- The Module trait in lum-core has no show(); add the drawing side in lum-ui on top of it (D12).
- Only lum-ui and luminescent may depend on egui. Platform code stays in lum-platform behind cfg(target_os).
- New crates must pass `cargo deny check` (chrono is out, use jiff; see D7). Check Windows-only lint errors
  locally with `rustup target add x86_64-pc-windows-gnu` and
  `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings`.
- If eframe needs system libraries to build or test on ubuntu-22.04, add them to .github/workflows/rust.yml
  only; leave check.yml alone.

Part A, the spike: build the eight checks from the Phase 2 Deliverables list as `luminescent --spike <name>`
commands. This container has no display, so make each check runnable by me with one command on Hyprland and on
Windows 11, print its numbers, and tell me exactly what to run (with LUMINESCENT_HOME pointing at a temp folder).
Add `--idle-check <secs>` as TESTING.md describes, reusing the method of luminescent-rs/tools/measure_rust.sh, and
compare idle CPU, wake-ups and RSS with the Phase 1 rows in BASELINE.md (the core alone idles at 0 % CPU and
5 MB). Record what I report in rust-rewrite-plan/SPIKE_RESULTS.md and write the decision (egui or iced, glow or
wgpu) into the decision log in ARCHITECTURE.md. If egui fails a hard check that iced would pass, stop and tell me
before switching.

Part B, once the gate passes: build lum-ui's foundation (eframe app with a hidden root viewport, embedded Geist
fonts from assets/fonts, a Tokens struct from a hard-coded Dark and Light palette applied to egui::Style, text
scale from the ui.text_scale setting), the full widget kit, FloatingPanel, dialogs, menus, the Animator (reading
the animations.* settings) and the gradient and glow painters, all in Luminescent's look. Add an egui_kittest
snapshot harness and a widget gallery in Dark and Light, and make --smoke build every widget headless (it must
still pass in CI on both systems, with no display).

Rules: follow luminescent-rs/CLAUDE.md. Code should read like a careful human Rust developer wrote it: comments
only where they explain why, no banner comments, no emoji. Never use em dashes anywhere. No widget may repaint
or tick while nothing changes. Commit after each checkpoint in the Phase 2 table with a short plain commit
message, and push to your session's branch.

Finish: cargo fmt, cargo clippy --workspace --all-targets -- -D warnings, cargo test --workspace and --smoke must
all pass, and CI must be green on both systems. Update rust-rewrite-plan/PROGRESS.md (tick checkpoints, set the
phase and overall percentages, write a handoff note with anything surprising) and add any decision you made to
the decision log in ARCHITECTURE.md. Stop at a checkpoint boundary if you run low on room.

Last, give me the prompt for the next phase (Phase 3 from rust-rewrite-plan/PHASES.md, updated with anything you
learned in this phase), say which model and effort level to set, and tell me if the branch needs merging first.
Include this same last paragraph at the end of the prompt you give me, so every phase hands over the next one.
```

---

## Phase 3: Platform layer (Hyprland, hotkeys, windows, tray, clipboard, launching)

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 9 % | **23 %** | Opus 5.5 | xhigh | 4 to 6 | Haiku 5.5 (low): key name tables from `keys.json` |

**Goal.** Everything that talks to the operating system, behind traits, on both platforms. Ends with the
**Hello tray** milestone: the Rust app sits in the tray and `Ctrl+Shift+Space` opens an (empty) dimmed overlay on
every monitor, on Hyprland and on Windows.

**Read first.** `core/hypr.py`, `core/hotkeys.py`, `core/hotkeys_win.py`, `core/clip.py`, `core/runner.py`,
`core/terminal.py` (terminal detection only), `core/desktop.py`, `core/desktop_win.py`, `core/autostart.py`,
`core/autostart_win.py`, `core/keepawake.py`, `core/system.py`, `core/sounds.py`, `Launcher.py` (tray menu and
tooltip).

**Deliverables.**

* **lum-hypr**: socket requests without spawning `hyprctl`; `lua()`, `dispatch()`, JSON queries (clients,
  monitors, workspaces); the event socket on a tokio task; the FIFO in `$XDG_RUNTIME_DIR/luminescent/` for bind
  callbacks; the LUMI Lua bootstrap reused verbatim from `_bootstrap_code`; window rules and the invisible title
  markers (NO_ACTIVATE, NO_FOCUS, NO_PIN, BLUR, GLASS); reinstalling binds and rules after a config reload;
  cursor position, monitors, `send_shortcut`, `key_down`, foreign binds. Tests against a fake socket.
* **WindowPlacer** trait with a Hyprland backend (the `WindowSync` logic: move windows where the app thinks they
  are, centre dialogs, float on top, follow) and a Windows backend (native positions, no-activate,
  click-through, tool windows).
* **Hotkeys**: key name normalise / pretty / validate / to-Hyprland passing the fixtures; a `HotkeyManager` trait
  with `register(owner, combo, callback, label, non_consuming)`, `register_hold`, `unregister_all(owner)`,
  `listing`, conflict checks (including your own Hyprland binds), `set_suspended`, `reset_keys`, `send`,
  `release_modifiers`. Backends: Hyprland binds through LUMI and the FIFO; Windows with one `WH_KEYBOARD_LL` hook
  on its own thread that only forwards events, with the stuck-key sanitising and 100 ms hold watchdog from
  `hotkeys_win.py`.
* **Tray**: `ksni` on Linux, `tray-icon` on Windows; the sparkle drawn in the accent colour (tiny-skia); the menu
  built from Settings → General → Tray menu; the tooltip with running timers (wired later).
* **Notifications** (`notify-rust`), **clipboard** (text, image, file lists; set; watch for changes; paste into
  the app you were using), **autostart**, **keep awake**, **idle time**, a basic **process list**, **sounds**
  (`rodio`: chime, alarm, custom file).
* **Runner**: every launch rule from `core/runner.py` (scripts in a terminal that stays open, `.pyw`, `.desktop`,
  executables with arguments, files and folders with the default app, URLs, shell commands; admin through pkexec /
  sudo / UAC; working folder; running-process tracking and Stop; `data/command_log.txt`), terminal detection and
  the preferred terminal, desktop entries and real program / file icons.
* The ctl socket now accepts `overlay`, `palette`, `action <id>`.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 16.25 % | lum-hypr (socket, events, FIFO, bootstrap, rules) and the Hyprland WindowPlacer, tested against a fake socket |
| 50 % | 18.5 % | Hotkeys on Hyprland and Windows, hold keys, stuck-key handling; hotkey fixtures pass |
| 75 % | 20.75 % | Tray, notifications, clipboard, autostart, keep awake, idle, sounds |
| 100 % | 23 % | Runner, terminals, desktop entries and icons; **Hello tray** verified by the user on both systems |

**Done when.**

* Hotkey latency (bind fired → callback) is under 5 ms p99, logged by a debug counter.
* A missed key release can not leave a hold key stuck (tested by killing focus mid-hold on Windows).
* Hello tray works on Hyprland and Windows 11, confirmed by the user.
* No platform `cfg` leaks outside `lum-platform` and `lum-hypr`.

**Watch out for.** The Windows hook callback must return immediately or Windows silently removes the hook. Hyprland
throws away runtime binds on every config reload. Keep the Lua byte-identical so it stays proven.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 3 section), rust-rewrite-plan/PROGRESS.md (the
newest handoff notes first), rust-rewrite-plan/ARCHITECTURE.md (D3, D11 to D13 and D18 to D26 in the decision
log), rust-rewrite-plan/SPIKE_RESULTS.md, rust-rewrite-plan/PLATFORM_MATRIX.md, rust-rewrite-plan/CRATES.md,
rust-rewrite-plan/RISKS.md (R1, R4, R6, R16, R17, R19, R20) and luminescent-rs/CLAUDE.md first. If PROGRESS.md
shows Phase 3 already started, continue from its handoff note. If luminescent-rs/crates/lum-ui/src/gallery.rs is
missing on your branch, phases 1 and 2 are not merged yet: fetch the branch claude/gallant-hypatia-5r8le3 and work
from it. If PROGRESS.md shows the phase 2 gate (the 50 % checkpoint, D26) not recorded, stop and ask me for the
spike results first.

This session is Phase 3: the platform layer. The spec is the Python code: core/hypr.py, core/hotkeys.py,
core/hotkeys_win.py, core/clip.py, core/runner.py, core/terminal.py (terminal detection), core/desktop.py,
core/desktop_win.py, core/autostart.py, core/autostart_win.py, core/keepawake.py, core/system.py,
core/sounds.py and the tray parts of Launcher.py. Read them closely; the stuck-key and config-reload handling in
them came from real bugs.

What phase 2 left for you:
- Every window of ours is an immediate egui viewport drawn from the main window's pass (D19): App::show_modules
  in crates/luminescent/src/launcher.rs calls UiModule::show for each running module. The main window must stay
  "visible" to winit (D18). Where there are no viewports (tests, --smoke) the same code draws areas instead.
- lum-platform::desktop already has the screens (Hyprland JSON / EnumDisplayMonitors), the title markers
  (NO_ACTIVATE, NO_FOCUS), a small rule set in a Lua table LUMRS (kept apart from the Python app's LUMI so both
  apps can run at once), the main window's rule and describe_windows(). lum-hypr::socket has request, j/ queries
  and eval. Replace them with the full bootstrap and WindowPlacer; keep the Python Lua byte-identical, decide
  (and record) whether the Rust app's table is LUMI or its own name while both apps may run.
- lum-ui's FloatingPanel and DimOverlay already put the markers in their titles and pass a position and size;
  on Hyprland the placer has to move them (a Wayland window can not place itself). The overlay demo for Hello
  tray can use widgets::dim::scrim, paint::dot_grid, paint::top_halo and paint::panel_glow.
- The tray sparkle is the same path as lum_ui::paint::sparkle (theme.sparkle_path); draw it with tiny-skia.
- The ctl commands overlay, palette, settings and action are parsed already (crates/luminescent/src/ctl.rs).
- Check Windows-only lint errors with the x86_64-pc-windows-gnu clippy target, run windowed tests under Xvfb
  (xvfb-run -a, libxkbcommon-x11-0 installed), and run cargo deny for every new crate (ksni, tray-icon,
  notify-rust, rodio, the clipboard crate): add licence exceptions per crate only, never globally.
- If Hyprland shows the dims or panels opening late or stuttering in the spikes, see R20 before building on it.

Build everything in the Phase 3 Deliverables list: lum-hypr (socket, event socket, FIFO, the LUMI Lua bootstrap
copied verbatim, rules and title markers, reinstall after reload), the WindowPlacer trait with Hyprland and
Windows backends, the HotkeyManager trait with Hyprland and Windows (WH_KEYBOARD_LL on its own thread) backends
passing luminescent-rs/fixtures key cases (then replace the stand-in widgets::hotkey::pretty_parts with the real
key names), tray (ksni / tray-icon), notifications, clipboard, autostart, keep awake, idle time, process list,
sounds, the runner with every launch rule, terminal detection, desktop entries and icons, and the ctl socket
commands. Test lum-hypr against a fake Hyprland socket.

End with the Hello tray milestone: tray icon, and Ctrl+Shift+Space opens an empty dimmed overlay on every
monitor that Esc closes. This container has no desktop, so give me exact steps to verify it on Hyprland and
Windows 11 and wait for my results before ticking the last checkpoint.

Rules: follow luminescent-rs/CLAUDE.md. Unsafe Win32 code gets a short comment saying why it is sound. The hook
callback only forwards events. Code should read like a careful human Rust developer wrote it: comments only where
they explain why, no banner comments, no emoji. Never use em dashes anywhere. Nothing may poll or repaint while
nothing changes. Commit after each checkpoint with a short plain message and push.

Finish: fmt, clippy -D warnings (Linux and the Windows target), tests and --smoke pass, CI green on both systems.
Update rust-rewrite-plan/PROGRESS.md (checkpoints, percentages, handoff note) and the decision log. Stop at a
checkpoint boundary if you run low on room, and write the handoff note first.

Last, give me the prompt for the next phase (Phase 4 from rust-rewrite-plan/PHASES.md, updated with anything you
learned in this phase), say which model and effort level to set, and tell me if the branch needs merging first.
Include this same last paragraph at the end of the prompt you give me, so every phase hands over the next one.
```

---

## Phase 4: Themes (engine, Themes page, theme editor, colour picker dialog)

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 8 % | **31 %** | Sonnet 5.5 | high | 3 to 5 | none |

**Goal.** Themes work exactly like today: every colour role, gradients, folders, import/export, generation from a
colour, quick tools with undo, per-module looks, theme hotkeys, live switching in one frame. The theme editor's
desktop pages (Caelestia look, Glass, borders, terminal) are stubs until phase 14.

**Read first.** `core/theme.py`, `core/themes.py`, `core/tones.py`, `core/colourpick.py`, `ui/themes_page.py`,
`ui/colour_tools.py`, the Themes parts of `README.md`.

**Deliverables.**

* **lum-theme**: `Palette` with all 16 colour roles, radius, font, glow, background image and opacity, gradients
  (clean, sample at t, mid colour); all of `core/tones.py` (lighter / darker steps, harmony, generate a theme from
  an accent, light ⇄ dark, adjust all, follow the accent, add variance, from a picture) passing the fixtures;
  per-module looks (an accent, or a whole palette and radius) for modules, notifications and on-screen warnings.
* **ThemeStore** over `themes.json`: built-in Dark and Light that can not be deleted, the built-in pack, folders
  with colours and collapse state, apply (tokens swap in one frame, the settings profile switch, the wallpaper
  hook for phase 14), import and export `.lumtheme`, "From a colour…", next / previous theme in the folder, back
  to the theme before, a hotkey per theme, `themes.changed` and `themes.applied` events.
* **Undo / redo** for every theme change, and "Recently changed" (old → new, put just that one back).
* **Themes page**: cards with a painted preview or the theme's picture, folder headers, drag themes into folders,
  right-click menus, the active card's accent border and ✓.
* **Colour picker dialog** (used everywhere a colour is picked): saturation / brightness square, hue strip, old
  and new colour, hex box that also takes `rgb()`, `hsl()` and names, eyedropper hook (phase 9 provides the screen
  pick), text readability on the colour, recent picks (`picker.json`) and theme colours, Gradient mode (stops on a
  bar, drag to move, drag off to remove, Linear / Radial / Sweep, angle, presets, Ideas, ◐ to turn any colour into
  a gradient).
* **Theme editor**: three resizable columns (parts of the theme, that part's settings, live preview) for colours,
  fonts, radius, glow, background image, card icon, wallpaper, settings profile, module looks, notification and
  warning looks, "Copy the look of…", "Match all its colours to it"; desktop pages as stubs.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 25 % | lum-theme engine; tones, generation and gradient fixtures pass |
| 50 % | 27 % | ThemeStore, live apply, theme hotkeys, import/export, undo/redo |
| 75 % | 29 % | Themes page and the colour picker dialog with gradient mode |
| 100 % | 31 % | Theme editor (non-desktop pages); snapshots in Dark, Light and a custom gradient theme |

**Done when.**

* Every tones / generation / gradient fixture passes.
* Loading and saving `fixtures/sample_home/data/themes.json` changes nothing.
* Switching themes restyles everything on screen within one frame, measured.
* A `.lumtheme` exported by the Python app imports in Rust and the other way round.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 4 section), rust-rewrite-plan/PROGRESS.md (the
newest handoff notes first, and "Waiting on the user"), rust-rewrite-plan/ARCHITECTURE.md (the theming pipeline
and D18 to D30 in the decision log), rust-rewrite-plan/DATA_AND_MIGRATION.md and luminescent-rs/CLAUDE.md first.
If PROGRESS.md shows Phase 4 already started, continue from its handoff note. If
luminescent-rs/crates/lum-platform/src/hotkeys/ is missing on your branch, phase 3 is not merged yet: fetch the
branch claude/hopeful-pascal-8kj34a and work from it. If PROGRESS.md shows the phase 3 Hello tray check still
waiting, ask me for my Hyprland and Windows 11 results first, record them (tick phase 3's 100 % when they pass,
fix what they show in lum-platform or lum-hypr first if something fails), then carry on with phase 4.

This session is Phase 4: themes. The spec is core/theme.py, core/themes.py, core/tones.py, core/colourpick.py,
ui/themes_page.py, ui/colour_tools.py and the Themes section of README.md. Read them first.

What phase 3 left for you:
- lum_ui::theme already has Palette (Dark and Light), Gradient, Tokens (installed into the egui context with
  Tokens::install, read with Tokens::of) and the tones; phase 4 replaces the fixed Dark start in
  crates/luminescent/src/shell.rs with the ThemeStore.
- The tray icon is lum_platform::tray::sparkle_icons(rgb) in the accent; the app passes a fixed ACCENT
  (crates/luminescent/src/launcher.rs) and keeps the Tray handle. When a theme applies, call
  tray.set_icons(sparkle_icons(new accent)), as Launcher.py does.
- Hotkeys are events, not callbacks (D29): register with HotkeyManager::register(owner, combo, id, label, opts)
  and handle HotkeyEvent::Fired in App::hotkey. The launcher's own binds live in App::register_hotkeys; add
  "next theme" (ui.theme_cycle_hotkey) and "previous theme" (ui.theme_prev_hotkey) there, and the per-theme
  hotkeys under the owner "themes", with the Python labels. A Refused event means the keys are in the user's own
  Hyprland config.
- Desktop notifications go through the app's Notifier (lum_platform::notify); Luminescent's own cards come in
  phase 5.
- lum_hypr::lua::glass_rule and Hypr::glass_rule exist for phase 14; window borders are not ported yet.
- Every viewport goes through lum_ui::window::shown (the placer, D28); new windows of ours must too.
- Check Windows-only lint errors with the x86_64-pc-windows-gnu clippy target, run windowed tests under Xvfb
  (xvfb-run -a; install libxkbcommon-x11-0 xvfb libegl1 libgl1-mesa-dri mesa-vulkan-drivers libasound2-dev
  pkg-config), and run cargo deny for every new crate (licence exceptions per crate only). The Python .venv for
  tools/make_fixtures.py builds here once libegl1 libgl1 libxkbcommon0 libfontconfig1 libdbus-1-3 are installed.

Build everything in the Phase 4 Deliverables list: the lum-theme engine (palette, gradients, all of tones.py,
per-module looks), ThemeStore over themes.json with every feature listed, undo/redo with "Recently changed", the
Themes page, the shared colour picker dialog with gradient mode, and the theme editor with its desktop pages as
stubs for phase 14. Use the widget kit from phase 2 and the Tokens pipeline so a theme switch restyles everything
in one frame, the tray icon included.

Tests: every tones, generation and gradient case in luminescent-rs/fixtures must pass; themes.json from
fixtures/sample_home must round-trip unchanged; .lumtheme files must move both ways between the Python and Rust
apps. Add snapshot tests of the Themes page and the editor in Dark, Light and a custom gradient theme.

Rules: follow luminescent-rs/CLAUDE.md. User-facing text uses the same labels as the Python app, in its plain
British English. Code should read like a careful human Rust developer wrote it: comments only where they explain
why, no banner comments, no emoji. Never use em dashes anywhere. Nothing may poll or repaint while nothing
changes. Commit after each checkpoint with a short plain message and push.

Finish: fmt, clippy -D warnings (Linux and the Windows target), tests and --smoke pass, CI green on both systems.
Update rust-rewrite-plan/PROGRESS.md (checkpoints, percentages, handoff note), the decision log and the matching
lines in FEATURE_INVENTORY.md. Stop at a checkpoint boundary if you run low on room, and write the handoff note
first.

Last, give me the prompt for the next phase (Phase 5 from rust-rewrite-plan/PHASES.md, updated with anything you
learned in this phase), say which model and effort level to set, and tell me if the branch needs merging first.
Include this same last paragraph at the end of the prompt you give me, so every phase hands over the next one.
```

---

## Phase 5: Overlay shell, command palette, cheat sheet, notifications

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 6 % | **37 %** | Opus 5.5 | high | 3 to 4 | none |

**Goal.** The hub itself: the full-screen overlay on every monitor with its cached backdrop, page switcher,
editable chrome (logo, clock, status chips), the command palette, the hold-to-show cheat sheet, Luminescent's
notification cards and the big on-screen warning. Ends with the **Looks right** milestone.

**Read first.** `ui/overlay.py`, `ui/chrome.py`, `ui/palette.py`, `ui/cheatsheet.py`, `ui/toast.py`,
`ui/alert.py`, `Launcher.py` (overlay, palette and settings hotkeys, prewarm, repair), the overlay sections of
`README.md` and `UI_OVERVIEW.md`.

**Deliverables.**

* **MainOverlay**: one viewport per monitor; the dim, dot grid, background image and glow painted once into a
  cached texture per monitor; the page switcher hanging from the top centre with the sliding marker and its glow;
  nav order and extra pages from settings (Dashboard and Settings always there); Esc, ✕ and a click on the dimmed
  area hide it; `Ctrl+1…9`; opens on the screen with the mouse (or primary); optionally on the last page; frosted
  background (Hyprland blur marker, acrylic on Windows); pages built the first time they show; prewarm a few
  seconds after start; repair (throw away and rebuild) when a page faults.
* **Chrome layer** (`ui.chrome_items`): logo, sparkle, title, clock, time, date, status chips, running timers,
  edit mode (drag anywhere on any screen, ＋ Add, Freeze, Duplicate, bigger / smaller, move to screen, remove,
  Reset, Done / Esc).
* Typing on the Dashboard or Themes page opens the palette with the typed text.
* **Command palette**: fuzzy search with `nucleo-matcher` over pages, actions, dashboard items, themes, settings
  sections, notes, colours, calculator pins and reminders; groups in mono caps on the left and hints on the right;
  inline sums (Enter copies); "remind me in 20m to…" quick reminders (wired to phase 8); recent entries in
  `palette.json`.
* **Cheat sheet**: hold the hotkey, a full-screen grid of cards per module with their hotkeys.
* **Notifications**: Luminescent cards (position, width, accent style glow / stripe / top / outline / none, how
  long they stay, most on screen, background opacity, text size, icon, hover keeps it up, ✕, right-click copies,
  long text grows the card) or desktop notifications; reminders and dose warnings always also go to the desktop.
* **On-screen warning** ("Warning on screen", until Got it) used by automation and performance alerts.
* Placeholder pages for pages not built yet, so navigation is complete.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 32.5 % | Backdrop, switcher, show / hide on every monitor; open latency measured against the budget |
| 50 % | 34 % | Chrome layer with edit mode |
| 75 % | 35.5 % | Command palette and cheat sheet |
| 100 % | 37 % | Notification cards, on-screen warning, prewarm, repair; snapshots; **Looks right** confirmed |

**Done when.** Hotkey → overlay visible within the budget in PERFORMANCE.md; nothing repaints while the overlay
is hidden; the palette returns results within one frame for 2 000 entries; snapshots match the mock-ups' layout.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 5 section), rust-rewrite-plan/PROGRESS.md,
rust-rewrite-plan/ARCHITECTURE.md, rust-rewrite-plan/PERFORMANCE.md and luminescent-rs/CLAUDE.md first. If
PROGRESS.md shows Phase 5 already started, continue from its handoff note.

This session is Phase 5: the overlay shell. The spec is ui/overlay.py, ui/chrome.py, ui/palette.py,
ui/cheatsheet.py, ui/toast.py, ui/alert.py, the overlay, palette and prewarm parts of Launcher.py, and the overlay
sections of README.md and UI_OVERVIEW.md. Read them first; the mock-ups in "Luminescent UI mockups/" show the look.

Build everything in the Phase 5 Deliverables list: MainOverlay with one viewport per monitor and a cached
backdrop texture, the page switcher, the editable chrome layer, type-to-search, the command palette with
nucleo-matcher, the cheat sheet, Luminescent notification cards plus desktop notifications, the on-screen
warning, placeholder pages, prewarm and repair. Use the WindowPlacer and HotkeyManager from phase 3.

What phases 3 and 4 left for you:
- Phase 3's Hello tray check is still unconfirmed (the user said "unsure"); leave it on the waiting list and do not ask
  again unless the user brings it up. The empty overlay (lum_ui::overlay) and its dims exist; replace them with the real one.
- The Themes window is a floating panel for now: lum_ui::themes::ThemesUi (App.themes_ui), drawn from App::show_modules
  and opened by `ctl overlay themes`. Make the Themes page a real page of the overlay (ThemesPage::ui needs a PageCx; the
  editor and colour dialog stay floating windows) and add the page switcher entry. lum_ui::themes::MODULES is the list of
  modules with their icons and titles; reuse it for nav items and the palette. Typing on the Themes page opens the palette.
- Notifications: App has an AppNotifier (launcher.rs) that only does desktop notifications; build Luminescent's own cards
  behind the same Notifier trait. Tray → Restart / Settings and "Quit all" (general.force_quit_hotkey) were left out until
  the confirmation dialog and settings page exist.
- Gotchas found in phase 4: `＋` (U+FF0B) and a few other symbols have no glyph in any bundled font and panic egui's layout
  (use ASCII `+`; the list is in the phase 2 note); an egui Area draws nothing on its first pass, so headless smoke checks
  must run two passes before asserting; FloatingPanel is 85 % opaque, set `opacity = 1.0` on anything that sits over other
  panels; egui_kittest's `Harness::run` fails when a page repaints every frame, which is a useful idle test for each new
  page; use `Id::unique`, not `Id::new`; Windows CI stops at the first failing crate, so a Windows-only failure in an early
  crate hides later ones (look at the log, not just the badge).

Measure hotkey-to-visible latency on Hyprland and Windows (I will run the command you give me) and compare it with
PERFORMANCE.md. Nothing may repaint or tick while the overlay is hidden; prove it with the idle check.

Rules: follow luminescent-rs/CLAUDE.md. Same labels and wording as the Python app. Never use em dashes anywhere.
Code should read like a careful human wrote it. Commit after each checkpoint.

Finish: fmt, clippy -D warnings, tests (including snapshots), --smoke. Update rust-rewrite-plan/PROGRESS.md and
FEATURE_INVENTORY.md. Stop at a checkpoint boundary if you run low on room.

Last, give me the prompt for the next phase (the next phase from rust-rewrite-plan/PHASES.md, updated with anything you
learned in this phase), say which model and effort level to set, and tell me if the branch needs merging first.
Include this same last paragraph at the end of the prompt you give me, so every phase hands over the next one.
```

---

## Phase 6: Dashboard

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 6 % | **43 %** | Sonnet 5.5 | high | 3 to 4 | Opus 5.5 (high) if cross-screen drag and drop gets stuck |

**Goal.** The dashboard works like a desktop, exactly as today: boxes of items on every screen, page boxes,
picture boxes, selection, tidy up with undo, several dashboards, a dashboard per screen, drag and drop of items,
files and boxes, item hotkeys that work everywhere.

**Read first.** `ui/dashboard.py` (all of it), the Dashboard section of `README.md`, `core/runner.py` (already
ported), `core/usage.py`.

**Deliverables.**

* **DashboardStore** over `dashboard.json` (layout 3; move layout 1 and 2 files over once, as the Python code
  does): boards, tabs of kind `items` / `page` / picture, items of kind `item` / `group` / `heading` /
  `separator` and `action` items; the built-in Tools tab; `screens` (a board pinned to a screen).
* **Boxes**: tab boxes (accent bar, mono caps title, zero-padded count, fold chevron, resize from the right edge),
  page boxes (any boxable page, resizable from edges and corner, remembering its state), picture boxes (picture
  or GIF, frame, fill, corners, opacity, title bar).
* **Items**: badge (APP / DIR / URL / CMD / FILE / PY / TOOL), real icon, hotkey hint, running dot and Stop,
  double-click runs, right-click Run / Edit / Rename / Change file / Set hotkey / Move / Delete, Open terminal here
  for folders; ItemDialog (name, path with File… / Folder…, arguments, hotkey recorder, working folder, run as
  admin, ask for arguments, run in a terminal window); groups run their items in order.
* **Canvas**: selection rectangle, Ctrl / Shift + click, drag a selection together, Delete, Ctrl+A, right-click
  menus for the selection and the open space; snap grid (8 px default, Off for pixel moves); Tidy up (columns /
  grid / rows; by position / name / size; only the selection when there is one; glide animation; Undo / Ctrl+Z);
  lock; search box that highlights matches; boards in the toolbar folding into a menu when there are many; new
  board (empty / with Tools / copy); "This screen shows" per screen.
* **Drag and drop**: rows within and between boxes, files from the file manager onto a box, boxes and selections
  onto another screen.
* Item hotkeys registered with owner `dashboard` for every board whether the overlay is open or not; runs logged
  to usage and the `dashboard.item_run` event; every item also listed in the tray menu.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 38.5 % | Store, model, migrations, running items and groups |
| 50 % | 40 % | Boxes drawn, dragged, resized, folded, snapped, on every screen |
| 75 % | 41.5 % | Selection, tidy with undo, boards, per-screen boards, page and picture boxes |
| 100 % | 43 % | All drag and drop, dialogs, hotkeys, lock, search; snapshots |

**Done when.** `dashboard.json` from `sample_home` round-trips unchanged; a dashboard of 30 boxes and 300 items
drags at 60 fps; item hotkeys fire with the overlay closed.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 6 section), rust-rewrite-plan/PROGRESS.md,
rust-rewrite-plan/DATA_AND_MIGRATION.md and luminescent-rs/CLAUDE.md first. If PROGRESS.md shows Phase 6
already started, continue from its handoff note.

This session is Phase 6: the dashboard. The spec is ui/dashboard.py (read all of it) and the Dashboard section of
README.md. The runner, hotkeys and window placement already exist from phase 3; the overlay from phase 5.

What phase 5 left for you:
- Phase 3's Hello tray check and phase 5's Looks right check may still be open; leave them on the waiting list and do
  not ask again unless the user brings them up.
- The overlay draws pages through the function the app passes to `MainOverlay::show` (`App::show_overlay` in
  launcher.rs): the Dashboard is a full page (`PageSlot` covers the free part of the screen, under the chrome), and
  every other screen gets a slot with `extra_screen: Some(name)` while the Dashboard is shown. Replace the
  placeholder there with the real page and keep its state in the app. Return `PageFrame { busy: true }` while a
  dialog of the page has the keyboard. A page that panics comes back as `Out::repair`: reset its state in
  `App::repair_page`. Clicking empty dashboard space never closes the overlay (already so); typing on it already
  opens the palette.
- Boxes start below the chrome: `ChromeLayer::bottom_on_host` (the logo, clock and chips, with room for two more
  chips). The chrome and the dashboard share `dashboard.snap`; drag snapping must use `round_ties_even` (Python's
  `round()` rounds halves to even).
- Palette: add `item:<id>` rows in `App::palette_entries` (hint `<tab>` or `<board> › <tab>`, plus ` · <hotkey>`,
  kind "item"; skip separators, headings and action items) and run them in `App::run_palette_entry`. Tray: the
  Dashboard submenu (`dashboard.show_in_tray`, "dashboard" in `general.tray_items`) and "Edit the dashboard…".
- "Apps opened while the overlay is up appear on top of it" (`ui.apps_over_overlay`, Python `_foreign_opened`) was
  left for this phase: float foreign windows that open while the overlay is up, unfloat them when it closes.
- Gotchas found in phase 5: an egui menu or pop-up is drawn inside its window, so a small window (a card) can not
  show one; without Hyprland no screens are listed, so use `window::fallback_screen`; `f32::clamp` panics when its
  bounds cross (screen sizes can be tiny in tests), use `.min().max()`; to recolour a galley lay it out with
  `Color32::PLACEHOLDER`; `ui.put` places a widget in an exact rect; kittest finds only widgets with a
  `widget_info` label (use `Role::Tab`, `ListItem`, `Alert` as fits); text typed into a `TextEdit` changes it during
  the pass, so refresh anything derived from it right after the widget, not before.

Build everything in the Phase 6 Deliverables list: DashboardStore over dashboard.json with the layout migrations,
tab / page / picture boxes, items of every kind with the ItemDialog, the canvas with selection, snapping, tidy up
with undo, lock and search, several boards and per-screen boards, drag and drop of rows, files and boxes across
screens, item hotkeys that work with the overlay closed, usage logging and the dashboard.item_run event.

Tests: round-trip fixtures/sample_home/data/dashboard.json unchanged, migrate a layout 1 and a layout 2 file
the way the Python code does, and add snapshot tests. Measure dragging 30 boxes with 300 items.

Rules: follow luminescent-rs/CLAUDE.md. Same labels as the Python app. Never use em dashes anywhere. Code should
read like a careful human wrote it. Commit after each checkpoint.

Finish: fmt, clippy -D warnings, tests, --smoke. Update rust-rewrite-plan/PROGRESS.md and FEATURE_INVENTORY.md.
Stop at a checkpoint boundary if you run low on room.

Last, give me the prompt for the next phase (the next phase from rust-rewrite-plan/PHASES.md, updated with anything you
learned in this phase), say which model and effort level to set, and tell me if the branch needs merging first.
Include this same last paragraph at the end of the prompt you give me, so every phase hands over the next one.
```

---

## Phase 7: Settings page, profiles, backups

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 4 % | **47 %** | Sonnet 5.5 | medium | 2 to 3 | none |

**Goal.** The Settings page generated from the schema, with search, pinning, profiles, the hotkey recorder, every
custom widget, and Save & Apply that restarts only what changed.

**Read first.** `settings_ui.py`, `core/settings.py`, `core/backup.py`, the Settings section of `README.md`.

**Deliverables.**

* Profile bar (switch, new, rename, delete; a theme can pick the profile it uses).
* Sidebar: search that highlights matches and counts them per section, "Only matching settings", ☆ to pin a
  section to the top, sections built lazily.
* A widget for every field type: hotkey recorder (with a live clash warning), text, folder, file, int, float,
  opacity slider, switch, colour (opens the phase 4 dialog), choice; custom widgets: navigation bar order, Show on
  start, the tray menu editor, Backup (export, import, the weekly backups), Quit everything, "Show a
  notification" test, and slots for module editors (the reminders editor arrives in phase 8, keybind lists in 13).
* A module's page shows buttons for its actions, or **Turn it on** when it is off.
* Bottom bar: Reset page, status line, Undo changes, Save & Apply. Saving restarts only modules whose section
  changed; fields marked `restart` say so.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 44 % | Page layout, sidebar, search with counts, pinning |
| 50 % | 45 % | A widget for every field type, the hotkey recorder with clash warnings |
| 75 % | 46 % | Profiles, Save & Apply, Undo, Reset, module restarts |
| 100 % | 47 % | Custom widgets, backups UI; snapshots of every section in both themes |

**Done when.** Every one of the ~265 fields in the schema dump shows up with the right widget; changing a value
and saving writes the same JSON the Python app would; search finds every label and help text.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 7 section), rust-rewrite-plan/PROGRESS.md and
luminescent-rs/CLAUDE.md first. If PROGRESS.md shows Phase 7 already started, continue from its handoff note.

This session is Phase 7: the Settings page. The spec is settings_ui.py, core/settings.py, core/backup.py and the
Settings section of README.md. The settings store and profiles already exist in lum-core (phase 1).

What phases 3 to 6 left for you:
- Phase 3's Hello tray, phase 5's Looks right and phase 6's Dashboard checks may still be open; leave them on the
  waiting list and do not ask again unless the user brings them up. The work branch holds phases 3 to 6 (main only 1
  and 2), so the user merges before this session starts.
- Pages are drawn by the `sub` closure in `App::show_overlay` (launcher.rs): `match key { "themes" => ..., other =>
  placeholder }`. Add "settings" there. The same closure draws a page that is a box on the dashboard, so the Settings
  page must work in any size from 360 x 220 up and draw into the rect it is given. Return `PageFrame { busy: true }`
  while a dialog or a key recording has the keyboard. A page that panics comes back as `Out::repair`: reset its state
  in `App::repair_page`.
- Settings that other parts already read each frame, so a change shows at once without a restart: `dashboard.snap`,
  `dashboard.tidy_style`, `dashboard.tidy_order`, `dashboard.show_icons` (the page), `dashboard.group_delay_ms`,
  `dashboard.use_terminal`, `dashboard.keep_open`, `dashboard.terminal`, `dashboard.python_path` (when an item runs).
  After Save the app has to refresh what is made from settings: `App::settings_changed()`, the tray
  (`refresh_tray`, for `dashboard.show_in_tray` and `general.tray_items`) and the overlay's `Config`.
- The hotkey recorder: `lum_ui::widgets::HotkeyField` draws it, `lum_ui::themes::editor::combo_of(modifiers, key)` turns
  a key press into a stored combo, `lum_platform::hotkeys::keys::{normalize, validate, pretty}` check it, the app's
  `HotkeyManager::owner_of(combo)` says what else uses it, and `Out.suspend_keys` stops hotkeys firing while one is
  recorded. The dashboard's item dialog does it in `dashboard/dialogs.rs`; move the shared part into the kit.
- More from Notes and Reminders: `tools/notes` is the shape for a tool with a data file, a panel, many small panels, a page and
  a box (`view.rs` draws into any rect, `mod.rs` owns the data); `tools/reminders` is the shape for a module that wakes at a
  moment (`request_repaint_after` until the next due time) and shows pop-up windows (`popup.rs`, drawn like the toasts). A
  module that wants Settings changed sends a `Request` (`ReminderEdit`) and the app applies it; one that needs another module
  asks through a `UiModule` method with a default (`todo_reminder`, `preview_reminder`, `chips` for the status strip). New
  widgets: `widgets::drag_rows` (drag to reorder a list, one dimension), `widgets::when` (date and time picker),
  `AskDialog::ask_choice` / `ask_datetime`; `FloatingPanel::set_back`, `header_height`, `set_accent`; `tools::edit::keep_on_screen`;
  `tools::notes::markdown` draws Markdown. A custom Settings editor lives in `settings/<name>.rs` (see `reminders.rs`).
  Data: `lum_core::notes` and `lum_calc::reminder` are the models for a file kept over raw JSON with typed fields and
  "write the key if it has a value or the file already had it".
- Glyphs: `egui_kittest` panics where the app would draw a box. Fonts lack `＋` (U+FF0B), `⧉`, `⌗` and `⏲`; use `+` or a drawn
  `IconShape`. Probe a new character with `ctx.set_missing_glyph_policy(MissingGlyphPolicy::Panic)` after two passes.
- Gotchas: an egui menu or pop-up is drawn inside its window; `f32::clamp` panics when its bounds cross, use
  `.min().max()`; `ui.put` places a widget in an exact rect; text typed into a `TextEdit` changes it during the pass;
  `⤢ ＋ ⌕ ⌗ ⏯ ⏲ ⏻ ␟ ⓘ ⧉` have no glyph in any bundled font and panic in layout (use `↗` and `+`); `egui::WidgetType` is
  `egui::Role`; give custom-painted widgets `response.widget_info(...)` so kittest can find them (menu entries and
  dashboard rows have it now). In tests: a drag or a recording asks for a frame every frame, so use `step()` there, not
  `run()`; a double click needs `ctx.options_mut(|o| o.input_options.max_double_click_delay = 5.0)`; call `focus()` and
  `run()` before `type_text`.
- The settings schema dump has a Dashboard & Scripts section (use_terminal, terminal, keep_open, python_path,
  show_in_tray, show_icons, group_delay_ms, tidy_style, tidy_order, snap): all of it must show up with its help text.

Build everything in the Phase 7 Deliverables list: the schema-driven page with the profile bar, sidebar search
with match counts, "Only matching settings", pinned sections, lazy sections, a widget for every field type
including the hotkey recorder with live clash warnings, the custom widgets, module action buttons or "Turn it
on", and the bottom bar with Save & Apply that restarts only the modules whose section changed.

Tests: a test that every field in luminescent-rs/fixtures/settings_schema.*.json gets a widget, a test that
saving after a change writes what the Python app would, and snapshot tests of every section in Dark and Light.

Rules: follow luminescent-rs/CLAUDE.md. Labels and help texts come from the schema dump, unchanged. Never use em
dashes anywhere. Code should read like a careful human wrote it. Commit after each checkpoint.

Finish: fmt, clippy -D warnings, tests, --smoke. Update rust-rewrite-plan/PROGRESS.md and FEATURE_INVENTORY.md.
Stop at a checkpoint boundary if you run low on room.

Last, give me the prompt for the next phase (the next phase from rust-rewrite-plan/PHASES.md, updated with anything you
learned in this phase), say which model and effort level to set, and tell me if the branch needs merging first.
Include this same last paragraph at the end of the prompt you give me, so every phase hands over the next one.
```

---

## Phase 8: Everyday tools (Notes, Timers, Calculator, Reminders, Clipboard, QR, Today, Usage, Calendar)

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 10 % | **57 %** | Sonnet 5.5 | high | 5 to 7 (one tool or two per session) | Haiku 5.5 (low): unit and function tables for the calculator from the fixtures |

**Goal.** The tools people use every day, each as a floating panel, an overlay page where the Python app has one,
and a dashboard page box. Ends with the **Daily-drivable alpha** milestone.

**Read first.** `modules/notes.py`, `modules/timer.py`, `core/timeparse.py`, `modules/calculator.py`,
`core/convert.py`, `modules/reminders.py`, `modules/snippets.py`, `modules/qr.py`, `ui/today.py`, `ui/stats.py`,
`ui/calendar_page.py`, the tool sections of `README.md`.

**Deliverables.**

* **lum-calc**: a hand-written parser and evaluator (no `eval`, limits so `9**9**9` can not hang), `×`, `÷`, `^`,
  `%` rules (`54 + 10%` = 59.4), `1,000`, `mod`, functions and constants, degrees / radians, `ans` and sums that
  start with an operator, named pins as variables, bases (`0x1f`, `0b101`, `&`, `|`, `xor`, `<<`, `>>`, DEC / HEX /
  BIN / OCT display), unit conversions, currency (rates fetched once a day from the same API, `currency.json`),
  date maths; time parsing (`5m`, `1h30`, `25m focus`, `at 17:30`). All calculator, conversion and time fixtures
  pass.
* **Calculator**: panel and page with history grouped by day, pins in coloured folders, keypad toggle, live
  preview, ↑ / ↓ history, Ctrl+Enter calculates, copies and closes, ⧉ copy; `calculator.json`.
* **Timers**: as many panels as you like, monotonic timing, restored still running after a restart
  (`timers.json`), countdown ring or bar, stopwatch laps (lap hotkey laps the last started), DONE flash and sound,
  ⏲ to type a new time, running timers in the tray tooltip and the status chip, `timer.finished` event, time
  logged to usage.
* **Notes**: notes and to-do lists, Markdown with the 👁 preview, colours and tags (`#work` in search), drag to
  reorder notes and items, due dates that create reminders, Export .md / .txt, sticky notes (several at once),
  pinned first, Undo for 12 s after deleting, edit mode with anchor bar and dim; `notes.json`; Notes page and box.
* **Reminders**: every schedule type (once, daily, weekly, monthly with last-day rule, every N days, interval with
  optional hours, at startup), the reminder pop-up (Snooze 5 min to 1 h, Done, ✕, the line that runs out, rising
  into place), sounds, desktop notification, Switch theme action, quick reminders from the palette, the Settings
  editor for reminders; definitions in `settings.json`, state in `reminders_state.json`; `reminder.fired` event.
  Next-fire fixtures pass.
* **Clipboard (Snippets)**: the page and the Ctrl+B pop-up grid, thumbnails on a worker thread (images, video
  frames, link previews), breadcrumb, Backspace up, search across folders, ＋ Save clipboard here (text, image,
  files), drag to reorder and into folders, folder colours, favourites row, hover preview, click pastes into the
  app you were using, Ctrl+click also presses Enter and reopens, placeholders (`{date}`, `{time}`, `{datetime}`,
  `{weekday}`, `{clipboard}`) when switched on; `.luminescent.json` in the snippets folder.
* **QR code**: the clipboard as a QR code, editable text, copy as picture, save PNG or SVG.
* **Today, Usage, Calendar** pages: today's log with ‹ › for earlier days, most used items / hotkeys / tools with
  uses per day, Atlas events and tasks next to reminders (read from stored data now, live once phase 13 lands).

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 49.5 % | lum-calc with all fixtures, Calculator panel and page, Timers with restore (done) |
| 50 % | 52 % | Notes complete, with sticky notes, undo delete and export (done; Reminders is done too, so the phase stands at 62 % and 53.2 %) |
| 75 % | 54.5 % | Reminders complete; Clipboard page and Ctrl+B pop-up (done) |
| 100 % | 57 % | QR, Today, Usage, Calendar; page boxes for all (all built, the phase stands at 90 % and 56 %); **Daily-drivable alpha** confirmed |

**Done when.** Every calculator, time and reminder fixture passes; each tool's data file from `sample_home`
round-trips unchanged; the user has used the alpha for a day with a copied data folder.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 8 section), rust-rewrite-plan/PROGRESS.md,
rust-rewrite-plan/DATA_AND_MIGRATION.md and luminescent-rs/CLAUDE.md first. If PROGRESS.md shows Phase 8
already started, continue from its handoff note and take the next tool in the checkpoint order.

This session is Phase 8: the everyday tools. Calculator, timers, Notes and Reminders are built. Work through the rest in the
checkpoint order: Clipboard (Snippets) first, then QR, then Today, Usage and Calendar. For each tool, read its Python
file first (modules/calculator.py with core/convert.py and core/timeparse.py, modules/timer.py, modules/notes.py,
modules/reminders.py, modules/snippets.py, modules/qr.py, ui/today.py, ui/stats.py, ui/calendar_page.py) and its
section of README.md, then build everything the Phase 8 Deliverables list says for it: the logic in its crate
with tests, the floating panel, the overlay page where there is one, and the dashboard page box.

Before anything else check the branch: `git log --oneline -3` must show the Phase 8 commits ("Plan: phase 8 at 62 %",
"Reminders: ...", "Notes: ..."). If PROGRESS.md says less than Phase 8 at 62 %, the branch is main without the later work:
it is on origin/ccr-a4cc2d9e-xg3o3z (or whichever branch the handoff note names), so fast-forward onto it
(`git merge --ff-only origin/<branch>`) and say so.

What phases 3 to 7 left for you:
- Phase 3's Hello tray, phase 5's Looks right, phase 6's Dashboard and phase 7's Settings checks may still be open;
  leave them on the waiting list and do not ask again unless the user brings them up.
- A module is a `UiModule` in `modules()` (launcher.rs, in the order of modules/__init__.py); its actions are
  registered by the host, so the palette, tray, dashboard Tools tab and the Settings page's buttons ("Turn it on" while
  off) pick them up with no extra wiring. Its Settings section is already drawn from the schema; a changed section
  restarts only that module (`apply_changed`, `Module::apply_settings` is a stop and start unless you override it).
- Pages are drawn by the `sub` closure in `App::show_overlay`: a module that returns its page key from
  `UiModule::page_key` and draws in `UiModule::page(ui, rect, cx)` is found there by key, into `ui.max_rect()`, in any
  size from 360 x 220 up (the same closure draws a dashboard page box). Return `PageFrame { busy: true }` while a dialog
  or key recording has the keyboard. A page that panics comes back as `Out::repair`: reset its state in
  `UiModule::reset_page`. File dialogs go out through the page's `Out` and come back as an `AppMsg` (see
  `AppMsg::SettingsFile`); slow work runs on a thread or the tokio runtime and reports back through the module's `Inbox`.
- A custom Settings field gets its editor in `settings/custom.rs` (`custom_control`) and `model::has_editor`; the reminders
  editor (`settings/reminders.rs`) is the example. Settings a module reads each frame show at once; after Save the app calls
  `settings_saved`.
- The hotkey recorder is in the kit: `HotkeyField`, `recorded_key`, `combo_of`; `Out.suspend_keys` pauses the hotkeys.

What phase 8 so far (calculator, timers, Notes, Reminders) left for you, read `lum_ui::module` and `lum_ui::tools` first:
- A tool lives in `crates/lum-ui/src/tools/<tool>/` and the logic that does not draw lives in `lum-calc` or `lum-core`
  with its own tests. Copy the shape of `tools/calculator` (module, `view.rs`) and `tools/timer`.
- Actions, hotkeys, palette rows and worker threads reach a module through its `Inbox<Cmd>` (`inbox.action(id, label,
  || Cmd::X)` makes an action); the module takes its commands at the top of `show` / `page`. What a module wants from the
  app (a card, an event, the overlay closed, a usage or activity line, the tray's tooltip redone) goes back as a
  `Request` through `Services::send`; the app answers them in `launcher/tools.rs`. Hotkeys: return them from
  `UiModule::binds` (the setting inside the section, an id, a label) and handle `bind_pressed`; the app registers them
  after start, after Save and after "Turn it on". Palette rows: `palette_entries` (always) and `palette_live(text)`;
  `run_palette` runs a row whose id starts with the module's prefix (add the prefix to `run_palette_entry`, as `calc:`).
  The tray menu takes `tray_actions`, the tray tooltip and the overlay's chips take `status_lines`.
- Panels: `FloatingPanel::show_with(ctx, header, body)`; `flash(n)` blinks its border. Dialogs from a panel go through
  `tools::dialog_window`. Edit mode with the nine anchors: `tools::edit::anchor_window` and `snap_all` (Notes adds the
  dim). Copying: `tools::clip::copy` (never on the UI thread). Icons the fonts lack are drawn: `IconButton::shape(
  IconShape::Copy | Keypad | Clock | Eye)`, so `⧉ ⌗ ⏲` are no longer a problem there.
- Data files are kept over raw JSON (`Map<String, Value>` wrapped in typed getters) so unknown fields and key order
  survive; save through `lum_core::store::Writer` with `pyjson::to_string(.., Style::indented(n))`. The sample file must
  save back byte for byte (see `the_sample_calculator_file_is_saved_back_unchanged`).
- Gotchas: an egui menu or pop-up is drawn inside its window; `f32::clamp` panics when its bounds cross, use
  `.min().max()`; `ui.put` places a widget in an exact rect; `egui::WidgetType` is `egui::Role`; give custom-painted
  widgets `response.widget_info(...)` so kittest can find them; `Ui::id` is deprecated, pass an `Id` salt down;
  `Id::new` is deprecated, use `Id::unique`; jiff 1.0 names it `ZonedDateTime`; a single-line `TextEdit` loses focus on
  Enter, so test `response.lost_focus()` with the key, or `consume_key` before drawing it. In tests: a drag or a
  recording asks for a frame every frame, so use `step()`, not `run()`; call `focus()` and `run()` before `type_text`;
  look widgets up by role and label (`get_by_role_and_label`), names repeat; a widget below the fold can not be clicked,
  so make the test window tall; `UPDATE_SNAPSHOTS=1` leaves a picture alone while it is within the tolerance, so delete
  the PNG first when a layout moved a little. This container needs `libasound2-dev pkg-config libxkbcommon-x11-0
  mesa-vulkan-drivers xvfb` installed (and `gcc-mingw-w64-x86-64` for the Windows clippy run because of `ring`, and
  `cargo install cargo-deny --locked` for the licence check).

Tests: all calculator, conversion, time and reminder fixtures in luminescent-rs/fixtures must pass, and every
tool's data file from fixtures/sample_home must round-trip unchanged. Snapshot each panel in Dark and Light.

Rules: follow luminescent-rs/CLAUDE.md. Same labels, hotkeys and wording as the Python app. The calculator is a
hand-written parser, never an eval. Never use em dashes anywhere. Code should read like a careful human wrote it.
Commit after each tool.

Finish each session: fmt, clippy -D warnings (and the Windows target), tests, --smoke, cargo deny check. Update
rust-rewrite-plan/PROGRESS.md (checkpoints, percentages, handoff note naming the next tool) and FEATURE_INVENTORY.md.

Last, give me the prompt for the next phase (the next phase from rust-rewrite-plan/PHASES.md, updated with anything you
learned in this phase), say which model and effort level to set, and tell me if the branch needs merging first.
Include this same last paragraph at the end of the prompt you give me, so every phase hands over the next one.
```

---

## Phase 9: Screen tools (Doodle, Colour picker, Text grab, Ruler, Snapper)

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 5 % | **62 %** | Opus 5.5 | high | 3 to 4 | none |

**Goal.** Everything that freezes or draws over the screen, on every monitor, with correct scaling.

**Read first.** `modules/doodle.py`, `modules/colorpicker.py`, `modules/textgrab.py`, `modules/ruler.py`,
`modules/snapper.py`, the matching settings sections, `core/hypr.py` (float / move / resize).

**Deliverables.**

* **Screen capture backend**: every monitor grabbed once at its real scale (`xcap`; on Hyprland use wlr-screencopy
  if `xcap` is slow; Windows through `xcap`), shown as a frozen full-screen viewport per monitor.
* **Colour picker**: loupe of 11 × 11 pixels at 13×, ringed centre cell, swatch, HEX and RGB; click copies in the
  chosen format; arrows nudge 1 px; Esc or right-click cancels; last 10 colours (`colours.json`) in the tray and
  palette, which can become the theme accent or a new theme; also the eyedropper for the phase 4 colour dialog.
* **Text grab**: frozen dimmed screens, drag a box, OCR on a worker (Windows OCR through the `windows` crate;
  Tesseract on Linux as today), optional edit box (Ctrl+Enter copies).
* **Ruler**: crosshairs, drag to measure W × H and the distance in real pixels, Shift keeps it level, click copies
  W × H, Ctrl+click the distance, arrows 1 px (Shift 10 px).
* **Doodle**: transparent canvas per monitor, click-through when not drawing; hold-Alt via `register_hold` with
  the solo delay and cancel-on-other-hotkey rules; tools (pen, highlighter, line, rectangle, circle, arrow, text,
  fill toggle), Shift for straight lines, wheel for brush size with the "N px" label, a circle cursor of the real
  size, one undo history across screens, clear, blackboard, copy screen + drawing, panic and Esc, passive opacity,
  every doodle setting.
* **Snapper**: Hyprland (float, then move and size to half, third, two thirds or a corner inside the reserved
  area with a gap; pressing again cycles; back into the tiling layout) and Windows (work area, restore maximised
  first, Windows 11 invisible borders allowed for; back to where it was); every spot in the palette.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 58.25 % | Capture backends and the frozen multi-monitor picker base |
| 50 % | 59.5 % | Colour picker, ruler, text grab |
| 75 % | 60.75 % | Doodle complete |
| 100 % | 62 % | Snapper on both systems; palette entries; tests |

**Done when.** Each tool works on a two-monitor setup with different scales (user-verified); doodle drawing stays
at 60 fps with 500 strokes; picker opens within 150 ms of the hotkey.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 9 section), rust-rewrite-plan/PROGRESS.md,
rust-rewrite-plan/PLATFORM_MATRIX.md, rust-rewrite-plan/PERFORMANCE.md and luminescent-rs/CLAUDE.md first. If
PROGRESS.md shows Phase 9 already started, continue from its handoff note and take the next checkpoint in order.

Before anything else check the branch: `git log --oneline -3` must show the end of Phase 8 ("Today, Usage and
Calendar: ...", "QR code: ...", "Clipboard: ..."). If PROGRESS.md says less than "Phase 8 at 90 %", the branch is main
without the later work: it is on origin/claude/pensive-galileo-6ms969 (or whichever branch the handoff note names), so
fast-forward onto it (`git merge --ff-only origin/<branch>`) and say so.

This session is Phase 9: the screen tools. The spec is modules/doodle.py (946 lines), modules/colorpicker.py,
modules/textgrab.py, modules/ruler.py, modules/snapper.py, their settings sections in core/settings.py, and the window
moving parts of core/hypr.py. Read each Python file first, with its section of README.md; the doodle's hold-key rules
came from real bugs. Work in the checkpoint order (capture backends and the frozen multi-monitor picker base, then the
colour picker, ruler and text grab, then the doodle, then the snapper) and build everything the Phase 9 Deliverables list
says: the screen capture backend with one frozen viewport per monitor at its real scale, the colour picker (also the
eyedropper for the theme colour dialog), text grab with Windows OCR and Tesseract on Linux, the ruler, the doodle with
every tool and setting, and the snapper on Hyprland and Windows. The logic that does not draw (colour formats and
nudging, measuring, the snap geometry, the doodle's stroke model and undo history) goes in a crate with its own tests;
capture, window moving and the hold key go in `lum-platform` / `lum-hypr` behind `cfg(target_os)`.

What phases 3 to 8 left for you:
- Phase 3's Hello tray, phase 5's Looks right, phase 6's Dashboard, phase 7's Settings and phase 8's Daily-drivable
  alpha checks may still be open; leave them on the waiting list and do not ask again unless the user brings them up.
- A module is a `UiModule` in `modules()` (launcher.rs, in the order of modules/__init__.py: doodle sits after notes,
  colorpicker, textgrab, snapper and ruler after calculator, in that file's order); its actions are registered by the
  host, so the palette, tray, dashboard Tools tab and the Settings page's buttons ("Turn it on" while off) pick them up
  with no extra wiring. Its Settings section is already drawn from the schema; a changed section restarts only that
  module (`Module::apply_settings` is a stop and start unless you override it).
- Copy the shape of `crates/lum-ui/src/tools/`: `calculator`, `timer`, `notes` (many small panels, edit mode with the
  dim and anchor bar), `reminders` (pop-up windows), `snippets` (a pop-up over a dim, worker threads, drag and drop) and
  `qr` (one panel). Commands from actions, hotkeys and worker threads reach a module through its `Inbox<Cmd>`
  (`inbox.action(id, label, || Cmd::X)`); what it wants from the app goes back as a `Request` through `Services::send`
  (a card, an event, the overlay closed, a usage or activity line, `SendKeys`, `SetSetting`, `ApplyTheme`), answered in
  `launcher/tools.rs`. Hotkeys come from `UiModule::binds` + `bind_pressed`; `HotkeyManager::register_hold(owner, key,
  interruptible)` and `watch_release` already exist for the doodle's hold-Alt. Palette rows: `palette_entries`,
  `palette_live` and `run_palette`; the tray takes `tray_actions`.
- Screens: `lum_ui::window::screens()` gives `Screen { name, rect, work }` in desktop pixels and has NO scale yet. Add it
  (Hyprland's monitors report one; Windows has per-monitor DPI) before capturing at real pixels. `DimOverlay` is one
  see-through window per screen (click-through or not); `window::placer(ctx)` / `shown` / `crate::window::fallback_screen`
  place windows; cover titles (`desktop::cover_title`) make Hyprland open a window full size on its own screen, and
  `marker::NO_ACTIVATE` keeps it from taking the keyboard.
- The colour dialog already has the eyedropper hook: `ColourDialog::screen_picker`, `take_screen_request` and
  `picked_from_screen`, and `colours.json` (the last 10 picks) is the file it reads next to `picker.json`.
  `lum_platform::clipboard` has `set_text`, `set_picture` and `set_files`; copying never happens on the UI thread
  (`tools::clip::copy`). `lum_platform::dialogs` has `open_file`, `save_file` and `pick_folder`; `lum_platform::frame`
  runs `ffmpeg` for a video frame; `tools::draw` has painter helpers (one line cut to a width, mono caps, a card).
- Data files are kept over raw JSON so unknown fields and key order survive; save through `lum_core::store::Writer`
  with `pyjson::to_string(.., Style::indented(n))`. Every file from fixtures/sample_home must save back byte for byte
  (see `the_sample_meta_file_is_saved_back_unchanged` for the shape of the test).
- Gotchas: an egui menu or pop-up is drawn inside its window; `f32::clamp` panics when its bounds cross, use
  `.min().max()`; `ui.put` places a widget in an exact rect; `egui::WidgetType` is `egui::Role`; give custom-painted
  widgets AND painted text rows `response.widget_info(...)` so kittest can find them; `Ui::id` and `Id::new` are
  deprecated, use `Id::unique((salt, ...))` and put the rect's position in it when two boxes can show the same page; jiff
  1.0 names are `ZonedDateTime`, `to_zoned_datetime`, `DateTime::since((Unit::Second, other))`; fonts lack `＋` (U+FF0B),
  `⧉`, `⌗` and `⏲`, so use `+` or `IconButton::shape(IconShape::...)` and probe a new character with
  `ctx.set_missing_glyph_policy(MissingGlyphPolicy::Panic)` after two passes. In tests: a drag or a recording asks for a
  frame every frame, so use `step()`, not `run()`; call `focus()` and `run()` before `type_text`; look widgets up by role
  and label; a widget below the fold can not be clicked, so make the test window tall; `DimOverlay` paints over the
  panel it dims in the harness, so set the dim to 0 for a picture; `UPDATE_SNAPSHOTS=1` leaves a picture alone while it is
  within the tolerance, so delete the PNG first when a layout moved a little. This container needs
  `apt-get update` and then `apt-get install -y libasound2-dev pkg-config libxkbcommon-x11-0 mesa-vulkan-drivers xvfb`
  (and `gcc-mingw-w64-x86-64` for the Windows clippy run because of `ring`, `rustup target add
  x86_64-pc-windows-gnu`, and `cargo install cargo-deny --locked` for the licence check).

This container has no display. Test capture against a fake and the geometry with unit tests, snapshot every panel in Dark
and Light, and give me exact commands to try each tool on two monitors with different scales on Hyprland and on Windows
11; wait for my results before ticking the last checkpoint. Check the budgets: doodle drawing at 60 fps with 500 strokes
(write the test), the picker open within 150 ms of the hotkey (give me the command to measure it), nothing polling while
a tool is closed (`--idle-check`).

Rules: follow luminescent-rs/CLAUDE.md. Same labels, hotkeys and behaviour as the Python app. Never use em dashes
anywhere. Code should read like a careful human wrote it. Commit after each checkpoint.

Finish each session: fmt, clippy -D warnings (and the Windows target), tests, --smoke, cargo deny check. Update
rust-rewrite-plan/PROGRESS.md (checkpoints, percentages, handoff note naming the next checkpoint) and
FEATURE_INVENTORY.md. Stop at a checkpoint boundary if you run low on room.

Last, give me the prompt for the next phase (the next phase from rust-rewrite-plan/PHASES.md, updated with anything you
learned in this phase), say which model and effort level to set, and tell me if the branch needs merging first.
Include this same last paragraph at the end of the prompt you give me, so every phase hands over the next one.
```

---

## Phase 10: Automation engine + node editor

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 9 % | **71 %** | Opus 5.5 | xhigh | 4 to 6 | Sonnet 5.5 (high) for the simple value and action nodes once the engine is done |

**Goal.** The Automation page: the engine (all 65 node types, pulses, value wires, variables, rate limiting)
running in the background, and the node editor with animated pulses.

**Read first.** `core/automation.py` (all of it), `ui/automation.py` (all of it), `core/events.py`, the
Automation section of `README.md`, `luminescent-rs/fixtures/automation_nodes.json`.

**Deliverables.**

* **lum-automation (no UI)**: the `automation.json` model (version 1, workspaces with on / off, view, nodes,
  wires, variables); a `NodeRuntime` trait; pulses delivered on the next loop pass so a node wired into itself
  can not recurse; value pulls through ◆ pins; token expansion (`{input}`, `{var:name}`, `{date}`, `{time}`,
  `{now}`, `{clipboard}`, `{newline}`, other braces left alone); `MAX_TEXT`; the `automation.max_rate` safety stop
  that switches a workspace off; pause everything (setting, tray, hotkey); node status lines and progress; saved
  node state; runs on the services runtime and sends `Command`s for anything that needs the UI.
* **All 65 node types** from `automation_nodes.json`, grouped as the Python file groups them:
  * triggers (13): every N seconds, time of day, date, hotkey, button, Luminescent event, program starts / stops,
    file or folder changes, clipboard changes, idle / back, CPU / GPU / temperature / memory / battery thresholds,
    window focused, internet on / off;
  * actions (30): run command (background or terminal, one command per line, each after the last), open, close a
    program, Luminescent tool, open / close Luminescent, run a dashboard item, switch dashboard, switch theme,
    start a timer, workspace on / off, notification, big message, ask me, play a sound, say it out loud, type
    text, press keys, copy to clipboard, web request, download, copy / move / delete, write to a file, warning on
    screen, set wallpaper, volume, lock / sleep / shut down, keep awake, open a note, show; plus set variable;
  * logic (10): wait, if, gate, count, only once, cooldown, sequence, take turns, random chance, repeat;
  * values (11): text, number, variable, join text, maths, date / time, clipboard text, read a file, replace
    text, change text, random number;
  * other (1): the note.
  Threshold triggers start the phase 11 sampler only while such a trigger exists.
* **Editor**: an endless canvas (right / middle drag or Space + drag to pan, wheel zooms smoothly), round flow
  ports and diamond value ports, bezier wires, drag between compatible ports, drop a wire on empty space to pick a
  node that fits, the node picker (search, categories), field editors for every field kind, ◆ pins, glowing pulse
  dots with a peek at what they carry, status lines and progress bars, selection, undo / redo, copy / paste /
  duplicate, Delete, `F` to fit, the workspaces panel (switches, rename, export / import `.lumflow`), the
  variables panel, ▶ on button nodes.
* Buttons in the palette and the tray; the Automation page in the nav bar.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 64.25 % | Model, engine core, logic and value nodes, token expansion; compare / expand fixtures pass |
| 50 % | 66.5 % | All triggers and actions wired to services and modules |
| 75 % | 68.75 % | Editor canvas, nodes, wires, picker, field editors |
| 100 % | 71 % | Pulse animation, undo / redo, clipboard, workspaces and `.lumflow`, palette and tray; perf check |

**Done when.** `automation.json` from `sample_home` round-trips and runs; graph trace tests with a fake clock
pass; 1 000 pulses a second do not hitch the UI; a wire loop trips the safety stop instead of hanging.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 10 section), rust-rewrite-plan/PROGRESS.md,
rust-rewrite-plan/ARCHITECTURE.md (threads and data flow, the decision log), rust-rewrite-plan/PERFORMANCE.md and
luminescent-rs/CLAUDE.md first. If PROGRESS.md shows Phase 10 already started, continue from its handoff note and take
the next checkpoint in order.

Before anything else check the branch: `git log --oneline -3` must show the end of Phase 9 ("Plan: phase 9 at 75 %",
"Snapper: ...", "Doodle: ..."). If PROGRESS.md says less than "Phase 9 at 75 %", the branch is main without the later
work: it is on origin/claude/luminescent-phase-9-screen-tools-s65lah (or whichever branch the handoff note names), so
fast-forward onto it (`git merge --ff-only origin/<branch>`) and say so.

This session is Phase 10: automation. The spec is core/automation.py and ui/automation.py (read both in full),
core/events.py, the Automation section of README.md, and luminescent-rs/fixtures/automation_nodes.json (all 65 node
types with their ports and fields), automation_compare_cases.json, automation_expand_cases.json and
automation_load_cases.json.

Build everything in the Phase 10 Deliverables list, in checkpoint order. First lum-automation with no UI (the crate exists
as an empty shell): the automation.json model over raw JSON (unknown fields and key order survive; the sample file saves
back byte for byte through `lum_core::store` and `pyjson::to_string`), the engine with next-pass pulse delivery, value
pulls, token expansion, the max_rate safety stop, pause, status and saved state, on the services runtime with a fake
clock for tests. Then every node type, wired to the services and modules that exist (stub any that need a later phase
behind a clear "not available yet" status). Then the node editor with pulse animation, undo / redo, clipboard,
workspaces and .lumflow export / import.

What phases 3 to 9 left for you:
- Phase 3's Hello tray, phase 5's Looks right, phase 6's Dashboard, phase 7's Settings, phase 8's Daily-drivable alpha and
  phase 9's two-monitor checks may still be open; leave them on the waiting list and do not ask again unless the user
  brings them up.
- A module is a `UiModule` in `modules()` (launcher.rs, in the order of modules/__init__.py). Actions it registers reach
  the palette, tray, dashboard Tools tab and Settings with no extra wiring; nodes that "run a Luminescent tool" can call
  `App::run_action("<module>:<id>")` (every screen tool and the snapper's 15 spots are actions now). Commands from
  actions, hotkeys and worker threads reach a module through its `Inbox<Cmd>`; what it wants from the app goes back as a
  `Request` through `Services::send` (Notify, Toast, Emit an event, SendKeys, SetSetting, ApplyTheme, ThemeAccent,
  ThemeFromColour...), answered in `launcher/tools.rs`. Hotkeys: `UiModule::binds` + `bind_pressed`, `fixed_binds` for
  keys that are not settings, `hold_setting` + `hold_event` for a hold key. Tray: `tray_actions`, or `tray_menu` for
  submenus (an entry id `row:<id>` runs the module's palette row). Palette: `palette_entries`, `palette_live`,
  `run_palette`. A page is `page_key` + `page`.
- Screens: `lum_ui::window::screens()` (with `scale` now), `screens_in(ctx)` (tests install their own with
  `install_screens`), `DimOverlay`, `tools::frozen` (screenshots of every monitor, `lum_platform::capture`),
  `WindowPlacer::cover` for a window that must cover a monitor exactly on Windows. `lum_platform::snap`, `ocr`,
  `clipboard` (text, picture, files), `dialogs`, `desktop::cursor` / `move_cursor` exist for action nodes.
- Copy the shape of `crates/lum-ui/src/tools/` (`doodle` is the most complex: overlays per screen, state machine in a
  crate, `Act`s collected during a frame and applied after). Keep the logic that draws nothing in its own crate with tests
  (here lum-automation), and anything that talks to the OS in lum-platform / lum-hypr behind `cfg(target_os)`, never on the
  UI thread (sockets, processes and the clipboard go to worker threads or the services runtime).
- Gotchas: `Settings::get` takes `section.key` only, a whole section is `Settings::section`; `ctx.data_mut` must not call
  other `ctx` methods inside (deadlock); `IdTypeMap::remove_temp` needs `Default`, use `remove::<T>(id)`; egui 0.37 has no
  `raw_scroll_delta` (read `Event::MouseWheel`, which has `phase` and `source`); `f32::clamp` panics when its bounds
  cross, use `.min().max()`; give custom-painted widgets AND painted text `response.widget_info(...)` so kittest can find
  them; `Id::unique((salt, ...))`, not `Id::new`; fonts lack `＋`, `⧉`, `⌗` and `⏲`, probe new characters with
  `MissingGlyphPolicy::Panic`. In tests: kittest's `run()` lets time pass until nothing wants a repaint (a short timer fires
  inside it), so use `step()` around timers and drags; modifiers for a drag are `Event::ModifiersChanged`, and code should
  read a key's modifiers from its `Event::Key`; one harness per test when taking pictures; worker threads need a wait loop
  with a generous limit (the full suite under Xvfb is slow); delete a PNG before `UPDATE_SNAPSHOTS=1` when a layout moved a
  little. This container needs `apt-get update` and then `apt-get install -y libasound2-dev pkg-config libxkbcommon-x11-0
  mesa-vulkan-drivers xvfb gcc-mingw-w64-x86-64` (plus `rustup target add x86_64-pc-windows-gnu` and
  `cargo install cargo-deny --locked`); `sway`, `grim` and `tesseract-ocr` also install if a real compositor helps.

Tests: compare() and expansion fixtures, graph trace tests driven by a fake clock, a loop that must trip the safety stop,
a round trip of fixtures/sample_home/data/automation.json, snapshots of the editor in Dark and Light, and a benchmark of
1 000 pulses a second without a UI hitch. Check the budgets in PERFORMANCE.md (nothing polling while no workspace needs
it: `--idle-check`).

Rules: follow luminescent-rs/CLAUDE.md. Node titles, field labels and help texts come from the fixtures, unchanged. Never
use em dashes anywhere. Code should read like a careful human wrote it. Commit after each checkpoint.

Finish each session: fmt, clippy -D warnings (and the Windows target), tests, --smoke, cargo deny check. Update
rust-rewrite-plan/PROGRESS.md (checkpoints, percentages, handoff note naming the next checkpoint) and
FEATURE_INVENTORY.md. Stop at a checkpoint boundary if you run low on room.

Last, give me the prompt for the next phase (the next phase from rust-rewrite-plan/PHASES.md, updated with anything you
learned in this phase), say which model and effort level to set, and tell me if the branch needs merging first.
Include this same last paragraph at the end of the prompt you give me, so every phase hands over the next one.
```

---

## Phase 11: System Monitor, Performance, System Settings, Workspace sets

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 10 % | **81 %** | Opus 5.5 for the sampler, tweaks and system backends; Sonnet 5.5 for the pages | high | 5 to 7 | Haiku 5.5 (low): option tables (labels, ranges) from the Python files |

**Goal.** Everything about the computer itself: the small System Monitor panel, the Performance window (widgets,
processes, boost, game mode, alerts and rules, startup apps, gaming HUD), System Settings (displays, brightness,
night light, input, desktop, appearance, power, sound, about) and workspace sets.

**Read first.** `modules/sysmon.py`, `modules/performance.py`, `core/perfstats.py`, `core/perftweaks.py`,
`ui/performance_ui.py`, `modules/syscontrol.py`, `core/syscontrol.py`, `core/workspaces.py`,
`tests/test_workspaces.py`, `tests/test_system_1_8_3.py`, the matching sections of `README.md`.

**Deliverables.**

* **lum-perf sampler** on its own thread, running only while something shows it or alerts, rules, automatic game
  mode or automation thresholds need it: CPU (every core, clock, temperature), memory and swap, GPUs (NVIDIA
  through NVML with `nvidia-smi` as fallback, AMD and Intel from `/sys/class/drm`, hwmon and each process's DRM
  fdinfo, every GPU on Windows through PDH counters), disks, network, sensors, battery, processes (icon, script
  names like `python · bot.py`, Wine names, CPU, memory, GPU, VRAM, disk, threads, priority, user) and process
  actions (end, force quit, priority, cores, open folder, copy command line).
* **Tweaks**: everything in `perftweaks.py` on Linux and Windows. Root changes go through one small pkexec helper
  with an allow-list, never a free-form root shell.
* **Performance window**: Overview widgets (every type, the widget editor, 1 to 4 columns, add / move / widen /
  duplicate / remove, `performance.json`), Processes (grouped tree, search, sort, tinted cells, right-click
  actions), Boost, Game mode (switch and key, start by itself when a listed game runs, lower priority and close
  lists, puts everything back even after a crash), Alerts & rules, Startup apps, the gaming HUD (click-through,
  corner, on top of games).
* **System Monitor panel** with a minute of history (`sysmon.json`).
* **System Settings**: displays (drag with snapping, resolution, refresh, scale, rotation, main display, variable
  refresh, mirroring, off, Identify, Apply with the 15 s keep-or-revert, Copy as config), brightness (DDC/CI
  written by hand, D80; laptop backlight), night light (hyprsunset / gammastep / wlsunset, the colour ramp on Windows),
  mouse / touchpad / keyboard, windows & desktop (Hyprland), Explorer & taskbar (Windows), appearance, power,
  sound devices and volume, This computer with Copy all; Keep my changes after a Hyprland reload; Back to my
  Hyprland config.
* **Workspace sets**: the Lua from `core/workspaces.py` generated the same way, its settings page, and the
  existing Lua tests ported to Rust with `mlua` (no system `lua` needed).

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 73.5 % | Sampler on Linux and Windows inside its CPU budget |
| 50 % | 76 % | Performance Overview, Processes, HUD, System Monitor panel |
| 75 % | 78.5 % | Boost, Game mode, Alerts & rules, Startup apps, the pkexec helper |
| 100 % | 81 % | System Settings in full; workspace sets with the mlua tests passing |

**Done when.** Sampling once a second with 400 processes stays under 1 % CPU; no `nvidia-smi` process is spawned
when NVML is available; display changes always revert after 15 s without a confirm; the workspace Lua tests pass.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 11 section), rust-rewrite-plan/PROGRESS.md (the newest handoff
notes first), rust-rewrite-plan/ARCHITECTURE.md (threads and data flow, the decision log, D72 to D79 above all),
rust-rewrite-plan/PLATFORM_MATRIX.md, rust-rewrite-plan/CRATES.md, rust-rewrite-plan/PERFORMANCE.md and luminescent-rs/CLAUDE.md first.
PROGRESS.md shows Phase 11 at 75 %: continue from its handoff note and take the last checkpoint (100 %).

Before anything else check the branch: `git log --oneline -4` must show "Plan: the fix track and the 2026-12-02 asks",
"Plan: phase 11 at 75 %, the rest of phase 11" and "Workspace sets: the Lua generated as Python does...". If the first is missing,
the plan update is on origin/claude/wonderful-mendel-ja7ksn (or whichever branch the newest handoff note names), so fast-forward
onto it (`git merge --ff-only origin/<branch>`) and say so. If your checkout has
uncommitted work of the user's on another branch, leave it alone and work in a git worktree on a new branch cut from origin/main.

This session finishes Phase 11: System Settings. The spec is modules/syscontrol.py (the module, `SystemPanel`, `DisplaysPage` with
`MonitorMap`, `place`, `normalise`, `side_by_side`, Identify and `KeepDialog`, `OptionsPage`, `ScreenPage`, `SoundPage`,
`WorkspacesPage`, `AboutPage`), core/syscontrol.py (monitors on Hyprland / xrandr / Windows, `config_text`, the Hyprland, GNOME and
Windows options, cursor themes, idle and power (Caelestia, hypridle, GNOME, powercfg), date and time, network and system,
brightness, `NightLight`, the gamma ramp, sound devices, `about`, `settings_uri`) and tests/test_system_1_8_3.py. Read them before
writing code.

Build System Settings in full, as a `lum_ui::system::settings` module beside `system::perf` (a window and an overlay page with a
`View` each, D75): displays (drag with snapping, resolution, refresh, scale, rotation, main display, variable refresh, mirroring,
off, Identify, Apply with the 15 s keep-or-revert that reverts by itself without a confirm, Copy as config writing `monitors.lua`
lines), brightness (DDC/CI through `ddc-hi`, the laptop backlight through logind's SetBrightness over D-Bus), night light
(hyprsunset / gammastep / wlsunset, the gamma ramp on Windows), mouse / touchpad / keyboard, windows & desktop (Hyprland), Explorer
& taskbar (Windows), appearance, power & sleep, date & time, network & system, sound devices and volume, This computer with Copy
all; Keep my changes after a Hyprland reload (reapply on `configreloaded`); Back to my Hyprland config. The Workspaces page draws
`lum_hypr::workspaces::layout` and calls `workspaces::apply` / `turn_off` (on a worker; at start and after every Hyprland config
reload too, as Python's module does).

What earlier sessions left for you:
- `lum_hypr::workspaces` is the whole engine of workspace sets with its mlua tests (12 pass); nothing calls `apply` yet.
- `lum_perf::tweaks` has the pieces System Settings shares with Boost: `Val`, `Kind`, `Tweak` (group, key, label, kind, help, value
  read now), `hypr_read` / `hypr_set` (`Hypr::option` / `set_option` in lum-hypr: `j/getoption` and `hl.config`), and on Windows the
  registry and `SystemParametersInfo` helpers in `tweaks/win.rs` (make them `pub(crate)` or move them into a shared module rather
  than copying). `lum_perf::power` has the power modes and plans (D-Bus, powercfg) and `powercfg_value`. Model System Settings'
  options the same way (read all on a worker, set one on a worker, read again when refused); put platform code in lum-platform or
  lum-perf, never in lum-ui.
- `lum_ui::system::perf::pages` has the page scaffold (`scroll_page`, `hint`, `heading`, `wide_card`, `split_row`) and
  `perf/boost.rs` has the option rows (switch, list, slider that waits 600 ms); reuse them (move them to `system/` if that reads
  better).
- Any write that needs root goes through `luminescent-helper` (D77): add it to `lum-helper`'s allow-list with tests that run
  without root, and never pass a free-form path or command.
- `lum_platform::control` has the volume (wpctl / pactl on Linux; Windows says "not available yet" until `IAudioEndpointVolume`
  comes) and power actions; System Settings' sound devices and volume should extend it, and then the automation Volume node works
  on Windows too.
- Waiting on the user (leave them on the list, do not ask again unless the user brings them up): the Hello tray, Looks right,
  Dashboard, Settings, Daily-drivable alpha, two-monitor, automation, sampler, Performance window, and the Boost / Game mode /
  Alerts / Startup checks.

Gotchas: `Settings::get` takes `section.key` only; `ctx.data_mut` must not call other `ctx` methods inside; `IdTypeMap::remove_temp`
needs `Default`, use `remove::<T>(id)`; egui 0.37 has no `raw_scroll_delta` (read `Event::MouseWheel`), uses `egui::Role` (not
`WidgetType`), `Context::egui_wants_keyboard_input`, `Ui::scope_id` (not `Ui::id`), `Id::unique((salt, ...))` (`Id::new` is
deprecated); give widgets that a window and an overlay page can both draw in one pass ids from `ui.scope_id().with(...)`, or egui
panics that the id changed layer; `f32::clamp` panics when its bounds cross; give painted widgets and text
`response.widget_info(...)`; fonts lack `＋`, `⧉`, `⌗`, `⏲`, `⏻` and `🧹` (🎮, 🔔, ⚡, ▦, ▤, ◆, ✦ and ✧ are there), probe new
characters with `ctx.fonts_mut(|f| f.has_glyph(&font, c))` after `lum_ui::headless_pass` (as `lum-ui/tests/system.rs` does); kittest's
`run()` lets timers fire, use `step()`; it steps a quarter of a second a frame; one harness per test when taking pictures, and paint
the theme's background behind a page; worker threads need a wait loop with a generous limit (`wait_for` in `tests/system.rs`);
`AskDialog::ask_text`'s typed text is `window.dialog.text()`, read it before the window is dropped; a popup opened by a click sees
that click in the same frame; a viewport drawn with embedded viewports (tests, `--smoke`) needs its size allocated or an `Area`;
`--smoke` counts tessellated meshes, so compare before and after, and it must never change a real desktop's settings (no Apply, no
Game mode, no night light there); `luminescent` has two binaries now (`default-run` keeps `cargo run -p luminescent` working);
`git stash` leaves new files behind, so do not use it to compare builds; `lum-automation`'s throughput test can fail once when the
whole workspace tests in parallel on a loaded machine (it passes alone). In a cloud container: `apt-get update`, then `apt-get
install -y libasound2-dev pkg-config libxkbcommon-x11-0 mesa-vulkan-drivers xvfb gcc-mingw-w64-x86-64`, `cargo install cargo-deny
--locked`, and `rustup target add x86_64-pc-windows-gnu` inside luminescent-rs/; run the tests under `xvfb-run -a`. On the user's own
desktop install nothing system-wide: run tests with `HYPRLAND_INSTANCE_SIGNATURE` unset, expect the screen tool pictures to differ
without lavapipe, and if `x86_64-w64-mingw32-gcc` is missing run the Windows clippy only for crates without ureq or mlua.

Anything that changes system settings must be reversible the way the Python code makes it reversible; display changes must revert by
themselves after 15 seconds unless kept (test that with a fake Hyprland and a made-up clock, never on a real screen). Give the user
commands to verify on Hyprland and Windows 11 (there is no real desktop in a cloud session, and on the user's desktop do not change
their displays, brightness or night light, or run root helpers, without asking first).

Rules: follow luminescent-rs/CLAUDE.md. Same labels as the Python app. Never use em dashes anywhere. Code should read like a careful
human wrote it. Commit after the checkpoint.

Finish the session: fmt, clippy -D warnings (and the Windows target), tests, --smoke, --idle-check, cargo deny check. Update
rust-rewrite-plan/PROGRESS.md (checkpoints, percentages, handoff note naming the next checkpoint) and FEATURE_INVENTORY.md. When
Phase 11 is at 100 %, the next step is the fix track (PHASES.md, "Fix track", item F1), then Phase 12 (Hearing Guard, Media
controls, sounds, speech): update the fix track's and Phase 12's prompts in PHASES.md with what this phase learned. Stop at a
checkpoint boundary if you run low on room.

Last, give me the prompt for the next step (the fix track's F1 once Phase 11 is done, from rust-rewrite-plan/PHASES.md, updated
with anything you learned in this phase, as full and detailed as this one) and say which model and effort level to set. You have my permission to merge: once the session's work is committed,
every check passes and your branch is a fast-forward of main, push it to main yourself (`git push origin HEAD:main`) and tell me
you did; if it is not a fast-forward, stop and ask me. Include this same last paragraph at the end of the prompt you give me, so
every phase hands over the next one and keeps this permission.
```

---

## Fix track: fixes and extras asked for during the rewrite (2026-12-02)

| Share | Progress | Model | Effort | Sessions |
|---|---|---|---|---|
| own track (not in the overall %) | ticked items done ÷ items, in PROGRESS.md | per item | per item | 4 to 6 |

The user asked for these on 2026-12-02. They are not parity work, so they do not move the overall bar, but they
come **before Phase 12** (after Phase 11 is done), because the overlay rework touches every window and is cheaper
before phases 12 to 14 add more. Items that write outside Luminescent (cursor, cava, cmatrix, Caelestia glow, GIF
speed of wallpapers) are folded into Phase 14 instead, listed there. Most of this is for Hyprland + Caelestia; the
Windows column of each item says what Windows gets.

**Order**: F1, F2, F3. Each is one prompt, given below. Every behaviour change has a Settings toggle (the
project's rule), on by default here because the user asked for them.

### F1: Theme and dialog fixes (1 session, Sonnet 5.5 high)

* **Smarter shades.** Changing a main colour (Background above all) in the theme editor's main colours makes the
  derived roles (headers, frames, card hover, muted text) a dull grey instead of a darker or lighter shade of
  that colour: a blue background gives grey headers, not dark blue. Cause: `lum_theme::palette` derives them by
  mixing in RGB with white, black or a neutral card colour (`colours_from_roles`, around `bg_frame`, `bg_header`,
  `bg_card_hover`, `text_muted`; also `accent_roles` and `generate`), which drains the hue. Fix: derive in OKLCH
  with the helpers already in `lum_theme::tones` (`oklch`, `at_tone`, `with_tone`, `shift_tone`): keep the hue,
  keep most of the chroma (never below a set share of the source's unless the source is grey, `GREY_CHROMA`),
  move only the tone; check text contrast stays at least 4.5 : 1. Setting: Themes → "Keep my colour in the
  shades" (on). The old path stays for the Python parity fixtures. Tests: blue, green, red, purple, grey and
  near-black backgrounds in dark and light themes, with snapshot pictures before and after. Windows: same.
* **Enter saves and closes.** In the theme editor, the colour picker dialog and every edit dialog of the widget
  kit (item editor, widget editor, rule editor and the rest), Enter saves and closes instead of closing and then
  asking "Save changes?". Esc keeps today's behaviour (asks when there is something unsaved). In a multi-line text
  box Enter is a new line and Ctrl+Enter saves. Built once in the dialog kit so every dialog gets it. Setting:
  Settings → General → "Enter saves and closes" (on). Windows: same.
* **GIF speed inside the app.** Settings → Appearance → "GIF speed" (0.25× to 4×, with Pause) for every GIF the
  app plays itself: dashboard picture boxes, the overlay and theme background pictures, anywhere else egui plays
  one. A picture box can override it in its own options. We decode GIFs ourselves, so this only scales each
  frame's delay (keep a 20 ms floor). Windows: same. GIFs played by other programs (wallpapers, Caelestia's lock
  screen) are Phase 14.

**Done (2026-12-03), what it learned.** New settings that the Python app does not have go in
`lum-core/src/settings/rust_only.json` (merged by `Schema::get()`, stripped by the fixture test). `lum_ui::dialog::enter_saves`
is the one place a dialog asks about Enter. Background pictures did not animate before; a GIF there now plays under the GIF speed
setting (`Backdrop` is shared by all screens, which matters for F2 and F3). egui keeps a key press for the whole frame, so a handler
that uses Enter or Esc must consume it.

### F2: Overlay rework, research spike (1 session, Opus 5.5 xhigh)

What goes wrong today (both on Hyprland):

1. **SUPER + drag moves and resizes our windows.** Every Luminescent window (overlay backdrop, doodle canvas,
   notes and the other panels, HUD, toasts) is a normal app window (an `xdg_toplevel`) that window rules float
   and pin. So Hyprland's own mouse binds (`bindm` SUPER + left = `movewindow`, SUPER + right = `resizewindow`)
   work on them: the notepad can be dragged off the overlay, the doodle canvas shrunk, and then you can draw on
   things outside it. No window rule is known that blocks mouse binds for one window.
2. **Doodles block every click until they are all deleted.** The doodle canvas takes the mouse while drawing or
   typing and should go click-through (an empty input region) otherwise. winit's `set_cursor_hittest` sets the
   region but does not commit the surface; Wayland only applies it on the next commit, which with
   repaint-on-change may not come (SPIKE_RESULTS.md, Hyprland 2026-11-24, and D26). So the canvas keeps catching
   clicks until it closes, which happens when the last doodle goes. The same root broke the click-through spike.

The direction to test: **wlr-layer-shell surfaces** (`zwlr_layer_shell_v1`) on Wayland compositors that have it
(Hyprland, Sway, river, KDE, niri; not GNOME). A layer surface is not a window, so `movewindow`, `resizewindow`,
tiling, focus rules and window rules never touch it. Each overlay covers its output (anchored on all four edges,
exclusive zone -1, the `overlay` or `top` layer), and we set its input region ourselves and commit at once, so
click-through is exact: only the doodle tool strip (and strokes while drawing) catch the mouse. Keyboard
interactivity is `none` while click-through and `on_demand` when a panel needs typing; never `exclusive` while
click-through, because Hyprland has a reported problem where an exclusive-keyboard layer surface still catches
the pointer with an empty input region ([hyprwm/Hyprland discussion 14136](https://github.com/hyprwm/Hyprland/discussions/14136)).
Panels (notes, timers, calculator and the rest) are drawn inside the overlay's layer surface and only move by
their own title bars; pinned panels that stay up with the overlay closed get small layer surfaces of their own,
moved by setting margins.

The catch: winit (so eframe) has no layer-shell support. Options to try, in this order:

* (a) **Our own small Wayland host** for the overlay windows only: smithay-client-toolkit for the layer surfaces,
  outputs, pointer and keyboard, egui run by us (`egui::Context::run`) and drawn with `egui_glow` over EGL (the
  approach of the `wlr-chooser` crate) or `egui-wgpu` (the `wayapp` crate). Normal windows (Settings,
  Performance, System Settings) stay on eframe. Needs a design for sharing module state with D19's immediate
  viewports (one UI thread, both loops on it, or the host on its own thread with a channel).
* (b) **`wayapp` as the host** if it is maintained and fits; check its recent commits first.
* (c) **The quick fix only**: keep winit, and after every hit-test change ask for a repaint of that window so the
  surface commits (D26 already asks for this; check doodle does it). Fixes clicks, not SUPER + drag. Do this in
  F2 anyway, so the user gets the click fix even if the full rework waits.

The spike measures, on Hyprland with two monitors: click-through right after toggling (the `--spike
clickthrough` test on a layer surface), SUPER + left and right drag do nothing, show latency of the overlay,
idle wake-ups and memory against PERFORMANCE.md, typing into a note, fractional scaling, file drops onto a panel,
blur through a Hyprland `layerrule`, and Caelestia's bar staying above or below as it should. It ends with
decision **D83** in ARCHITECTURE.md (which option, which windows move, what stays on eframe), and updates R1 in
RISKS.md. Windows is not affected by either bug (no SUPER + drag; `WS_EX_TRANSPARENT` applies at once) and keeps
its windows. X11 and GNOME keep today's windows.

**Done (2026-12-03), what it learned.** The quick fix is `lum_ui::window::click_through(ctx, key, through)`: it remembers each
window's last state and asks for one more pass when it changes, because eframe sends the hit-test change after that viewport's
frame is swapped, so the region only commits with the next frame (doodle, dims and HUD use it). The spike chose option (a),
drawn inside eframe's pass: decision D83, the results and the user's commands in SPIKE_RESULTS.md ("Layer-shell overlay"). Two
spikes stay in the binary as references for F3: `crates/luminescent/src/spike/layer.rs` (standalone host: layer surfaces,
outputs, pointer, keyboard through xkbcommon-dl, data device drops, fractional scale, virtual-pointer self test) and
`layer_shared.rs` (the D83 design: winit's connection, the `eframe::external` hook, the reader thread and the queue waker). Things
to know: hide by destroying the layer surface (a null buffer kills the connection on wlroots); keep `wl_surface.commit` right
after `set_input_region`; never wake egui on `ReadEventsGuard::read`'s count (EGL's `delete_id` makes it repaint for ever), use
`EventQueue::poll_dispatch_pending` with a waker; eframe drops repaint requests for viewport ids it has no window for, so forward
`repaint_delay` to the parent with `request_repaint_after_for`; the hook only exists for glow. A headless Sway in the container
(below, in the F3 prompt) runs the spikes, with `LUM_SPIKE_DRIVE=1` clicking through a virtual pointer and `wtype` typing.

### F3: Overlay rework, build (2 to 3 sessions, Opus 5.5 xhigh)

Build what D83 says. One kind of window per commit, each behind the new setting and with today's windows as the fallback
(no layer-shell global, no Wayland display, the wgpu renderer, or the setting off). Windows, X11 and GNOME keep their windows.

* **The setting**: `ui.layer_surfaces` in `rust_only.json`, shown with the overlay's settings as "Draw the overlay as a desktop
  layer" (on). Help: "On Hyprland and other Wayland desktops that allow it, the overlay, doodles, the HUD and notifications are
  drawn as a layer of the desktop instead of as windows, so SUPER + drag can not move them and clicks go exactly where they
  should. Turn it off to use normal windows as before." It takes effect the next time a window opens; off, the host is never
  made and nothing runs.
* **The host** (checkpoint F3.1): a new crate `lum-layer` (Linux only; add it to CLAUDE.md's list of crates that may hold
  platform code and to the map), grown from `spike/layer_shared.rs`. It implements `eframe::external::ExternalViewports` and is
  installed by `shell` when the renderer is glow, the display is Wayland, `zwlr_layer_shell_v1` is there and the setting is on.
  lum-ui stays platform-free: it describes a viewport's layer with a small call in `lum_ui::window` (for example
  `window::layer(ctx, viewport_id, LayerSpec { screen, layer, zone, keyboard, input })`, where input is through, whole, or a
  list of rects in points), and the host claims exactly the viewports that have one this pass. The host must add what the
  spikes left out: key repeat (`wl_keyboard.repeat_info`, a timer only while a key is held), the clipboard for copy and paste
  in notes (egui's `copied_text` and `Event::Paste`; reuse lum-platform's clipboard), cursor shapes (`wp_cursor_shape_v1` when
  present), scroll with `v120`, screens coming and going (`new_output`, `output_destroyed`), scale changes, and egui's viewport
  commands that make sense (close, focus). Window rules and title markers stay for the fallback; the placer skips claimed
  viewports.
* **Backdrop** (`overlay/mod.rs`): one surface per screen, layer `top`, exclusive zone 0 (bars keep their room, as the Python
  overlay leaves them visible; switch to -1 if the user's Caelestia check says the bar must be covered), keyboard `exclusive`
  while open, input whole. The chrome insets become 0 there because the surface already leaves the bar's room.
* **Doodle** (`tools/doodle`): layer `top`, zone 0 (or -1 to draw over the bar, the user's call), input region the tool strip
  while not drawing and the whole screen while drawing or typing text, keyboard `on_demand` (the text tool types).
* **Dims and the HUD** (`widgets/dim.rs`, `system/perf/hud.rs`): keyboard `none`, input none when click-through.
* **Frozen-screen pickers** (`tools/frozen.rs`: colour picker, ruler, text grab): layer `overlay`, zone -1 (the frozen
  picture covers everything), keyboard `exclusive`.
* **Notification cards, toasts, alerts and reminder pop-ups** (`toast.rs`, `alert.rs`, `tools/reminders/popup.rs`): small
  surfaces anchored at their corner, placed with margins, keyboard `none` (`on_demand` for a pop-up with a text box).
* **Panels and the anchor bar** (`panel.rs`, `tools/edit.rs`), **palette and cheat sheet** (`palette.rs`, `cheatsheet.rs`): small
  surfaces anchored top-left and moved by margins (dragging a title bar sets the margins and commits), keyboard `on_demand`.
* **System Settings** (`system/settings/mod.rs`): Identify numbers on `overlay` with keyboard `none` and no input; "Keep these
  display settings?" on `overlay`, `on_demand`, centred, so it shows above everything while a screen is being changed.
* **Checkpoints**: F3.1 is the host, the setting, backdrop, doodle, dims and HUD (the two bugs the user asked about); F3.2 is
  every other kind, the cleanup and the user's two-monitor check.

Tests: the layer spec each kind asks for (layer, zone, keyboard, input rects) as plain unit tests in lum-ui; the host's pure
parts (key translation, margins for a panel position, the fallback choice) in `lum-layer`; `--smoke` and the snapshots keep
using embedded drawing and must not change. On a headless Sway in the container: every kind shows, click-through is exact, idle
is zero. Done when: on Hyprland SUPER + drag does nothing to any overlay window, doodles never block clicks outside drawing
mode, idle cost is unchanged, and the user has checked it on their own two-monitor setup.

**F3.1 done (2026-12-03), what it learned.** The host is `lum-layer` (`Host`, installed by `luminescent/src/layers.rs`); a kind
asks with `lum_ui::window::layer(ctx, id, LayerSpec)` right before `show_viewport_immediate` and, when it gets true, skips
`window::shown`, the placer's `cover` and `focus`. `LayerSpec::cover(screen, layer, zone)` and `LayerSpec::at(screen, rect, layer)`
(a rect in desktop coordinates; the host anchors it top-left and moves it with margins, zone -1) cover every kind F3.2 needs; a
cover surface with zone 0 starts below a top bar, so draw from `spec.origin(screen)`. Each kind keeps its layer and zone as
constants next to a `layer_spec` function with a unit test (see `overlay::layer_spec`, `doodle::layer_spec`, `dim::layer_spec`,
`hud::layer_spec`). The HUD went on `overlay` so full-screen games do not cover it (D84). Without Hyprland the host's outputs are
the screen list. For F3.2: panels move by `ViewportCommand::StartDrag` today (`panel.rs`), which a layer surface can not do: drag
in egui and change the `Place::At` rect each frame instead; an alert resizes itself with `ViewportCommand::InnerSize`
(`alert.rs`), which becomes a new rect; blur needs a Hyprland layer rule for `luminescent-overlay` from lum-hypr (window titles mean
nothing to a layer). On a headless Sway, `wtype -s 1000` gives the virtual keyboard time to exist, `swaymsg seat seat0 cursor set
X Y` and `cursor press button1` click, and the Sway IPC socket path must be short (an `XDG_RUNTIME_DIR` like `/tmp/lx`).

**F3.2 done (2026-12-03), what it learned.** Every overlay window is a layer surface where the desktop allows it (D85): the
backdrop, doodle, dims, HUD, frozen-screen pickers, toasts and cards, alerts, reminder pop-ups, panels and the anchor bar, the
palette, the cheat sheet, dialog windows and System Settings' Identify numbers; the spikes are deleted. A new kind asks the same
way: a `LAYER` constant (and `ZONE` for a cover) and a `layer_spec(screen, ...)` next to its code with a unit test, then
`window::layer(ctx, id, spec)` or `window::layer_with(ctx, id, || ...)` (the closure only runs when it is to be a layer; None
makes it a window for life) right before `show_viewport_immediate`, `window::layer_screen(at)` for the screen a small surface goes
on, and when it gets true: no `window::shown`, no placer, and `window::focus_layer(ctx, id)` instead of the placer's `focus`.
Viewport commands never reach the host (egui hands every immediate viewport's commands to the root pass), so a layer resizes by
giving a new `Place::At` rect and closes by no longer showing. Keyboard: `Exclusive` for anything short and modal (the palette,
dialog windows, the toggle-mode cheat sheet, pickers, the open overlay), `OnDemand` plus a focus kick for panels and alerts,
`None` for the rest; Sway 1.9 gives the keys back to the window when a kicked surface goes back to `on_demand` (Hyprland keeps
them) and puts the newest surface of a layer at the bottom, so anything that must sit over the overlay goes in `Layer::Overlay`.
Panels drag in egui and add up the relative pointer's movement (egui's `pointer.motion()`), as Sway measures a held mouse from
where the surface was at the press. Blur is the namespace `luminescent-overlay-blur` with a runtime `hl.layer_rule` in the LUMRS
table (the API is modelled on `hl.window_rule`; the user's check confirms it). On a headless Sway the seat has no keyboard until a
virtual one exists and wtype drops the first keys when it swaps keymaps: use a long-lived virtual pointer and keyboard of your
own (zwlr_virtual_pointer_v1, zwp_virtual_keyboard_v1 with a keymap from `xkbcomp`) fed from a FIFO, and grim with `-s 1`.

**Prompt.** (the same for F1, F2 and F3)

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (the "Fix track" section, and the Phase 11 section's gotchas),
rust-rewrite-plan/PROGRESS.md (the newest handoff notes first), rust-rewrite-plan/ARCHITECTURE.md (threads and data flow, the
"Windows on screen" section, the decision log with D3, D18, D19, D26 and D75 to D83), rust-rewrite-plan/SPIKE_RESULTS.md (the
Hyprland click-through findings), rust-rewrite-plan/PLATFORM_MATRIX.md, rust-rewrite-plan/PERFORMANCE.md and luminescent-rs/CLAUDE.md
first.

Before anything else check the branch: PROGRESS.md must say "Phase 11 done" and tick every fix track item before this one, and
`git log --oneline -5` must show the commit of the item before this one near the top (for F3: "Plan: fix track F2 done, D83 and
F3's plan"). If it says less, fast-forward onto the branch
the newest handoff note names (`git merge --ff-only origin/<branch>`) and say so. Also run `git fetch` and look at the origin
branches newer than main (`git for-each-ref --sort=-committerdate refs/remotes/origin | head`): Phase 11's System Settings was built
twice because a finished branch was never merged, so if one holds this item's work already, build on it (cherry-pick its code
commits, review them against the spec, run every check) instead of starting again, and say so. If your checkout has uncommitted
work of the user's on another branch, leave it alone and work in a git worktree on a new branch cut from origin/main.

This session does the first fix track item (F1, F2 or F3) that PROGRESS.md does not tick. These were asked for by the user on
2026-12-02 and are not in the Python app, so PHASES.md, not the Python code, is the spec for what changes; the Python code is still
the spec for everything around it.

- F1 (theme and dialog fixes):
  * Smarter shades in lum-theme: `lum_theme::palette` derives the shade roles by mixing in RGB with white, black or a neutral card
    colour (`colours_from_roles` around `bg_frame`, `bg_header`, `bg_card_hover`, `text_muted`; also `accent_roles` and
    `generate`), which drains the hue, so a blue background gives grey headers. Derive them in OKLCH with the helpers already in
    `lum_theme::tones` (`oklch`, `at_tone`, `with_tone`, `shift_tone`): keep the hue, keep most of the chroma (never below a set
    share of the source's unless the source is grey, `GREY_CHROMA`), move only the tone; text contrast at least 4.5 : 1. The old
    path stays for the Python parity fixtures (they must keep passing untouched). Setting: Themes → "Keep my colour in the shades"
    (on). Tests: blue, green, red, purple, grey and near-black backgrounds in dark and light themes, numbers (hue kept, contrast)
    and snapshot pictures before and after (`UPDATE_SNAPSHOTS=1` only for the new pictures).
  * Enter saves and closes, built once in the dialog kit (`lum-ui/src/dialog.rs`: `AskDialog`, `DialogWindow`, `Outcome`; Enter
    already accepts the default button there) so the theme editor (`themes/editor`), the colour picker dialog (`picker.rs`) and
    every edit dialog (dashboard item editor in `dashboard/dialogs.rs`, the Performance widget editor in
    `system/perf/overview.rs`, the rule editor, the reminder editor in `settings/reminders.rs` and the rest; grep for the ones that
    ask "Save changes?") save and close on Enter instead of closing and then asking. Esc keeps today's behaviour (asks when
    something is unsaved). In a multi-line text box Enter is a new line and Ctrl+Enter saves. Setting: Settings → General → "Enter
    saves and closes" (on); off gives today's behaviour exactly.
  * GIF speed inside the app: Settings → Appearance → "GIF speed" (0.25x to 4x, and Pause) for every GIF the app plays itself
    (`dashboard/gif.rs` decodes them for picture boxes; the overlay and theme background pictures; grep for other `gif` users).
    It only scales each frame's delay (keep the 20 ms floor, `MIN_DELAY`). A picture box can override it in its own options
    (stored in the box's JSON with unknown fields kept, so the Python app still reads `dashboard.json`). Pause shows the first
    frame and asks for no repaints.
- F2 (overlay rework spike): first the quick click fix (after every hit-test change, repaint that window so the input region
  commits; check doodle, the dims and the HUD), then a spike of layer-shell surfaces in the order PHASES.md gives (our own
  smithay-client-toolkit host with egui_glow or egui-wgpu, then `wayapp`), measuring everything the F2 list names. Record
  decision D83 in ARCHITECTURE.md (D80 to D82 are System Settings'), update R1 in RISKS.md and SPIKE_RESULTS.md, and write F3's
  plan into PHASES.md. Build and `cargo deny check` any new crate here before adopting it (Phase 11 dropped `ddc-hi` because it
  needed libudev at build time and pulled in unmaintained crates).
- F3 (overlay rework build): what D83 says and the F3 plan in PHASES.md, one kind of window per commit, each with today's
  windows as the fallback where layer-shell is missing (and with the wgpu renderer or the setting off); Windows, X11 and GNOME
  keep their windows. Do the first unticked checkpoint: F3.1 (the `lum-layer` host grown from `spike/layer_shared.rs`, the
  setting, backdrop, doodle, dims and HUD) or F3.2 (pickers, notification cards, toasts, alerts, reminder pop-ups, panels, the
  anchor bar, palette, cheat sheet, System Settings' Identify numbers and "Keep these display settings?", then the cleanup). Read
  the user's Hyprland results in PROGRESS.md first if they are there: they decide the backdrop's exclusive zone and layer. If
  they are not, build with D83's defaults and keep both easy to change. F3.1 built the host (`lum-layer`), the setting
  (`ui.layer_surfaces`), `lum_ui::window::layer` and `LayerSpec` (D84), and the backdrop, doodle, dims and HUD; F3.2 uses the same
  call for every other kind (`LayerSpec::at` for the small ones), replaces `ViewportCommand::StartDrag` and `InnerSize` with a
  new rect for layered viewports, adds a Hyprland layer rule for blur, and deletes the spikes.

Start by writing a short plan (which crates change, the setting each change adds and its label, how it stays off when switched off,
how it is tested) and go ahead without waiting unless something in it needs my answer. Every behaviour change gets a Settings
toggle, on by default for these because I asked for them. Keep idle cost at zero when a feature is off. New settings go into the
settings schema with help texts in the app's voice, so Settings shows and searches them like the rest.

What earlier sessions left for you:
- Phase 11 is done: `lum_ui::system::settings` (System Settings with Displays, Brightness & night light, Sound, Workspaces, the
  option groups and This computer), `lum_perf::settings` (its platform side, D80 to D82), `lum_platform::sound` (devices and the
  Windows volume through `IAudioEndpointVolume`), `UiModule::desktop_event` (Hyprland reloads and monitor changes reach modules).
  The page scaffold is `lum_ui::system::pages` (`scroll_page`, `hint`, `heading`, `wide_card`, `split_row`, `side_button`) and the
  option rows with a waiting slider are `lum_ui::system::rows` (`Pending` debounces a value until it has been still for a while).
- `SystemModule::set_clock` shows how to test anything timed with a made-up clock instead of sleeping; `AskDialog::set_message`
  changes a dialog's text while it shows.
- The `--idle-check` result in a cloud container: read the newest handoff note (it says whether the two painted passes come from
  the start-up prewarm or from a module); a real desktop measures the budget.
- F2 (fix track): `lum_ui::window::click_through` (one more pass when a window's click-through changes, because eframe sends
  the hit-test change after the frame); D83; the vendored eframe with the `eframe::external` hook (`luminescent-rs/vendor/README.md`);
  `--spike layer` and `--spike layer-shared` (`crates/luminescent/src/spike/`) with the variants in SPIKE_RESULTS.md. Move the
  spike code into `lum-layer` rather than writing it again, and leave the spikes working (or delete them once F3.2 is done and
  say so).
- Waiting on the user (leave them on the list, do not ask again unless the user brings them up): the F1 and F2 checks, the Hello tray, Looks right,
  Dashboard, Settings, Daily-drivable alpha, two-monitor, automation, sampler, Performance window, Boost / Game mode / Alerts /
  Startup, and System Settings checks.

Gotchas: `Settings::get` takes `section.key` only; `ctx.data_mut` must not call other `ctx` methods inside; `IdTypeMap::remove_temp`
needs `Default`, use `remove::<T>(id)`; egui 0.37 has no `raw_scroll_delta` (read `Event::MouseWheel`), uses `egui::Role` (not
`WidgetType`), `Context::egui_wants_keyboard_input`, `Ui::scope_id` (not `Ui::id`), `Id::unique((salt, ...))` (`Id::new` is
deprecated); give widgets that a window and an overlay page can both draw in one pass ids from `ui.scope_id().with(...)`, or egui
panics that the id changed layer; `f32::clamp` panics when its bounds cross; `allocate_ui_with_layout` gives back only the room used,
so call `ui.set_min_width` inside it for columns; give painted widgets and text `response.widget_info(...)`; a popup opened by a
click sees that click in the same frame, and a key press reaches every widget that reads `key_pressed` in that frame (consume Enter
with `ctx.input_mut(|i| i.consume_key(...))` once it has saved, or the next dialog sees it too); fonts lack `＋`, `⧉`, `⌗`, `⏲`, `⏻`,
`🧹`, `ⓘ`, `🗂`, `🕒` and `📶` (🎮, 🔔, ⚡, ▦, ▤, ◆, ✦, ✧, ☀, ♪, ℹ, ◷ and ◉ are there), probe new characters with
`ctx.fonts_mut(|f| f.has_glyph(&font, c))` after `lum_ui::headless_pass` (as `lum-ui/tests/syssettings.rs` does); kittest's `run()`
lets timers fire, use `step()`; it steps a quarter of a second a frame; one harness per test when taking pictures, and paint the
theme's background behind a page; worker threads need a wait loop with a generous limit (`wait_for`); `AskDialog::ask_text`'s typed
text is `window.dialog.text()`, read it before the window is dropped; a viewport drawn with embedded viewports (tests, `--smoke`)
needs its size allocated or an `Area`; `--smoke` counts tessellated meshes, so compare before and after, and it must never change a
real desktop's settings; `luminescent` has two binaries (`default-run` keeps `cargo run -p luminescent` working); `git stash` leaves
new files behind, so do not use it to compare builds (a `git worktree` of main with its own `CARGO_TARGET_DIR` does); a crate can be
yanked between sessions and fail `cargo deny check`: `cargo update -p <that crate>` and nothing wider; `lum-automation`'s throughput
test can fail once when the whole workspace tests in parallel on a loaded machine (it passes alone). In a cloud container: `apt-get
update`, then `apt-get install -y libasound2-dev pkg-config libxkbcommon-x11-0 mesa-vulkan-drivers xvfb gcc-mingw-w64-x86-64`,
`cargo install cargo-deny --locked`, and `rustup target add x86_64-pc-windows-gnu` inside luminescent-rs/; run the tests under
`xvfb-run -a`. For layer-shell work run a headless Sway: `apt-get install -y sway grim wtype wayland-utils libwayland-dev
libxkbcommon-dev`, a config with `output HEADLESS-1 mode 1280x800 scale 1`, `output HEADLESS-2 mode 1024x768 position 1280,0
scale 1.5` and `floating_modifier Mod4 normal`, then `WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=2 WLR_RENDERER=pixman
WLR_LIBINPUT_NO_DEVICES=1 sway -c <config>` in the background with its own `XDG_RUNTIME_DIR`, and run the app with that
`XDG_RUNTIME_DIR`, `WAYLAND_DISPLAY=wayland-1`, `DISPLAY` unset and `LIBGL_ALWAYS_SOFTWARE=1`; `grim` takes pictures, `wtype`
types, `LUM_SPIKE_DRIVE=1` makes the spikes click through a virtual pointer. Stop Sway before the session ends. On the user's own desktop
install nothing system-wide: run tests with `HYPRLAND_INSTANCE_SIGNATURE` unset, expect the screen tool pictures to differ without
lavapipe, and if `x86_64-w64-mingw32-gcc` is missing run the Windows clippy only for crates without ureq or mlua.

Never change my real desktop without asking: no overlay windows left on screen, nothing written to ~/.config. Test with embedded
drawing (tests, --smoke) and give me commands to check on Hyprland and Windows 11 myself (F1: a blue and a near-black background
in the theme editor, Enter in each edit dialog, a GIF box at 0.5x, 2x and Pause; F2 and F3 with two monitors: SUPER + left and right
drag on the overlay, doodle then click outside drawing mode, typing into a note, idle wake-ups).

Rules: follow luminescent-rs/CLAUDE.md. Plain British English labels in the app's voice. Never use em dashes anywhere. Code should
read like a careful human wrote it. Commit after the item.

Finish the session: fmt, clippy -D warnings (and the Windows target), tests, --smoke, --idle-check, cargo deny check. Update
rust-rewrite-plan/PROGRESS.md (tick the item, handoff note naming the next item), CHANGELOG.md and FEATURE_INVENTORY.md where a
feature changed. When F3 is done, the next phase is Phase 12 (Hearing Guard, Media controls, sounds, speech): update its prompt in
PHASES.md with what the fix track learned (above all, which windows are layer surfaces now). Stop at a clean point if you run low
on room.

Last, give me the prompt for the next step (the next fix track item, or once F3 is done, Phase 12 from
rust-rewrite-plan/PHASES.md, updated with anything you learned, as full and detailed as this one) and say which model and effort
level to set. You have my permission to merge: once the session's work is committed, every check passes and your branch is a
fast-forward of main, push it to main yourself (`git push origin HEAD:main`) and tell me you did; if it is not a fast-forward, stop
and ask me. Include this same last paragraph at the end of the prompt you give me, so every phase hands over the next one and
keeps this permission.
```

---

## Phase 12: Hearing Guard, Media controls, sounds, speech

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 5 % | **86 %** | Opus 5.5 | high | 3 to 4 | none |

**Goal.** Real-time audio done natively: Hearing Guard's dB estimate, limiter, cap, dose and history on PipeWire /
PulseAudio and Windows, plus Media controls on MPRIS and Windows media sessions.

**Read first.** `modules/hearing.py`, `modules/hearing_win.py`, `modules/media.py`, `modules/media_win.py`,
`core/sounds.py`, the Hearing Guard and Media sections of `README.md`.

**Deliverables.**

* **lum-audio capture**: the default output's monitor on Linux (PipeWire, or PulseAudio through
  `libpulse-binding`), recorded only while the sink is running and stopped after a few seconds of silence; WASAPI
  loopback on Windows with the endpoint peak meter as stand-in while it starts.
* **DSP**: A-weighting (IIR biquads to IEC 61672, checked within 1 dB of the Python FIR across 31.5 Hz to 16 kHz
  using fixture signals), RMS in dBFS, master volume in dB, calibration per output device, the headset's own volume,
  estimated dB(A).
* **Hearing Guard logic**: limit mode (dip the master volume on Linux, the app sessions on Windows, slow
  recovery), the hard cap up to 150 %, record mode, NIOSH dose, today's levels and the week (`hearing.json`), the
  APPS view with each stream's peak and its own volume slider, the `hearing.over_limit` event, the status chip.
* **Hearing Guard UI**: big dB readout, level bar, the safe-time curve, DAY / WEEK / APPS, mode controls, the
  calibration dialog; panel, page and dashboard box.
* **Media controls**: MPRIS over D-Bus (players list, switch player, title, artist, cover, progress,
  previous / play-pause / next), Windows media sessions through the `windows` crate (media keys as fallback),
  optional hotkeys, panel / page / box, `media.json`.
* **Speech** for the automation "Say it out loud" node (`tts` crate).

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 82.25 % | Capture on both systems and the DSP with its accuracy fixtures |
| 50 % | 83.5 % | Limiter, cap, dose, history, APPS levels and volumes |
| 75 % | 84.75 % | Hearing Guard UI with calibration |
| 100 % | 86 % | Media controls on both systems, speech |

**Done when.** The dB estimate matches the Python app within 1 dB on the same audio; Hearing Guard uses under 0.5 %
CPU while music plays and nothing while silent; the limiter never leaves the volume dipped after the app quits.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 12 section), rust-rewrite-plan/PROGRESS.md (the newest handoff
notes first), rust-rewrite-plan/ARCHITECTURE.md (threads and data flow, the "Windows on screen" section, the decision log, D72 to
D85 above all: D83 to D85 are the overlay's layer surfaces),
rust-rewrite-plan/PLATFORM_MATRIX.md, rust-rewrite-plan/CRATES.md, rust-rewrite-plan/PERFORMANCE.md and luminescent-rs/CLAUDE.md first.
If PROGRESS.md shows Phase 12 already started, continue from its handoff note.

Before anything else check the branch: PROGRESS.md must say "Phase 11 done" and tick F1, F2, F3.1 and F3.2 of the fix track
(F3 as a whole waits only on the user's two-monitor check, which does not block Phase 12), and `git log --oneline -5` must show
"Plan: fix track F3.2 done, D85 and the Phase 12 prompt" near the top. If it says less, fast-forward onto the branch the newest
handoff note names (`git merge --ff-only origin/<branch>`) and say so; if the fix track is not finished, do its next item first
(its prompt is in PHASES.md, "Fix track"). Also look at the origin branches newer than main (`git for-each-ref
--sort=-committerdate refs/remotes/origin | head`): if one holds finished Phase 12 work that was never merged, build on it instead
of starting again, and say so. If your checkout has uncommitted work of the user's on another branch, leave it alone and work in a
git worktree on a new branch cut from origin/main.

This session is Phase 12: audio and media. The spec is modules/hearing.py (read the long docstring carefully: it explains the dB
estimate), modules/hearing_win.py, modules/media.py, modules/media_win.py and core/sounds.py. Read them before writing code.

Build everything in the Phase 12 Deliverables list: lum-audio capture (PipeWire or PulseAudio monitor on Linux, WASAPI loopback on
Windows), the DSP with A-weighting checked against fixture signals generated from the Python FIR, the Hearing Guard logic and UI
(panel, overlay page with a `View` each as D75, dashboard box), Media controls on MPRIS and Windows media sessions, and speech for
the automation node. The audio thread must never allocate or lock in its hot loop.

If the phase 0 fixtures lack the audio test signals, add them to luminescent-rs/tools/make_fixtures.py first (sine sweeps and pink
noise through the Python A-weighting and RMS code).

What earlier sessions left for you:
- `lum_platform::sound` lists outputs and inputs and switches the default (pactl JSON on Linux; the audio endpoints and the
  undocumented IPolicyConfig on Windows) and reads and sets the speakers' volume through `IAudioEndpointVolume` (COM started per
  worker thread with `CoInitializeEx(COINIT_MULTITHREADED)`; the `windows` crate's `interface` macro needs `windows-core` as a direct
  dependency). `lum_platform::control::volume` / `set_volume` use it on Windows and still spawn wpctl / pactl on Linux: Hearing
  Guard's master volume in dB and the limiter want libpulse (or PipeWire) instead, so move `control` onto that and keep its API.
- `lum_ui::system::rows::Pending` debounces sliders (a value waits until it has been still for a moment, the module asks every
  frame); `lum_ui::system::pages` has the page scaffold (`scroll_page`, `hint`, `heading`, `wide_card`, `split_row`, `fixed_label`,
  `side_button`). `UiModule::desktop_event` tells modules about Hyprland reloads and monitors coming and going (D82).
- Settings a module stores quietly go through `Request::SetSetting` (`hearing.calibration` and the like); keep a snapshot in the
  module, as `SystemModule` does with `Saved`.
- Every overlay window is a layer surface of the desktop on Wayland when "Draw the overlay as a desktop layer"
  (`ui.layer_surfaces`) is on, drawn by the host in `lum-layer` (D83 to D85); windows elsewhere. Hearing Guard's and Media's
  panels are `FloatingPanel`s and dashboard boxes, so they need nothing new. A new kind of pop-up (a calibration window, say) asks
  for a layer the way the others do: a `LAYER` constant and a `layer_spec` with a unit test next to its code, then
  `lum_ui::window::layer` or `layer_with` right before `show_viewport_immediate`; when it gets true it skips `window::shown` and
  the placer, and asks for the keyboard with `window::focus_layer` (viewport commands never reach the host). Short modal things
  take `Keyboard::Exclusive`, things above the overlay go in `Layer::Overlay` (see the F3.2 note under "Fix track").
- Waiting on the user (leave them on the list, do not ask again unless the user brings them up): the F1, F2 and F3 checks of the
  fix track, the Hello tray, Looks right, Dashboard, Settings, Daily-drivable alpha, two-monitor, automation, sampler, Performance
  window, Boost / Game mode / Alerts / Startup, and System Settings checks.

Gotchas: a layer surface has no window, so `ViewportCommand`s (`InnerSize`, `Focus`, `StartDrag`, `Close`) do nothing to it; test
a pop-up with the setting on and off. Before adopting a crate, build it here and run `cargo deny check`: `ddc-hi` needed libudev at build time and pulled in
unmaintained crates, so it was dropped (D80); a crate can be yanked between sessions and fail `cargo deny check`: `cargo update -p <that
crate>` and nothing wider; `libpulse-binding` needs `libpulse-dev` (apt) in a cloud container and the library at
run time, so load it at run time or keep a pactl fallback when it is missing. `Settings::get` takes `section.key` only;
`ctx.data_mut` must not call other `ctx` methods inside; `IdTypeMap::remove_temp` needs `Default`, use `remove::<T>(id)`; egui 0.37
has no `raw_scroll_delta` (read `Event::MouseWheel`), uses `egui::Role` (not `WidgetType`), `Context::egui_wants_keyboard_input`,
`Ui::scope_id` (not `Ui::id`), `Id::unique((salt, ...))` (`Id::new` is deprecated); give widgets that a window and an overlay page
can both draw in one pass ids from `ui.scope_id().with(...)`; `f32::clamp` panics when its bounds cross; `allocate_ui_with_layout`
gives back only the room used, so call `ui.set_min_width` inside it for columns; give painted widgets and text
`response.widget_info(...)`; fonts lack `＋`, `⧉`, `⌗`, `⏲`, `⏻`, `🧹`, `ⓘ`, `🗂`, `🕒` and `📶` (🎮, 🔔, ⚡, ▦, ▤, ◆, ✦, ✧, ☀, ♪, ℹ, ◷
and ◉ are there), probe new characters with `ctx.fonts_mut(|f| f.has_glyph(&font, c))` after `lum_ui::headless_pass` (as
`lum-ui/tests/syssettings.rs` does); kittest's `run()` lets timers fire, use `step()`; one harness per test when taking pictures,
and paint the theme's background behind a page; worker threads need a wait loop with a generous limit (`wait_for`); a clock the
test moves by hand (`SystemModule::set_clock`) tests anything timed without sleeping; `AskDialog::set_message` changes a dialog's
text while it shows; a viewport drawn with embedded viewports (tests, `--smoke`) needs its size allocated or an `Area`; `--smoke`
counts tessellated meshes, so compare before and after, and it must never change a real desktop's settings (no volume changes, no
limiter dips there); `luminescent` has two binaries (`default-run` keeps `cargo run -p luminescent` working); `git stash` leaves new
files behind; `lum-automation`'s throughput test can fail once when the whole workspace tests in parallel on a loaded machine (it
passes alone). In a cloud container: `apt-get update`, then `apt-get install -y libasound2-dev pkg-config libxkbcommon-x11-0
mesa-vulkan-drivers xvfb gcc-mingw-w64-x86-64` (plus what the audio crates need), `cargo install cargo-deny --locked`, and `rustup
target add x86_64-pc-windows-gnu` inside luminescent-rs/; run the tests under `xvfb-run -a`. On the user's own desktop install
nothing system-wide: run tests with `HYPRLAND_INSTANCE_SIGNATURE` unset, expect the screen tool pictures to differ without lavapipe,
and if `x86_64-w64-mingw32-gcc` is missing run the Windows clippy only for crates without ureq or mlua.

Rules: follow luminescent-rs/CLAUDE.md. Same labels as the Python app. The limiter must restore volumes on quit and on a
crash-restart, as the Python code does. Never use em dashes anywhere. Code should read like a careful human wrote it. Commit after
each checkpoint.

Finish the session: fmt, clippy -D warnings (and the Windows target), tests, --smoke, --idle-check, cargo deny check. Update
rust-rewrite-plan/PROGRESS.md (checkpoints, percentages, handoff note naming the next checkpoint) and FEATURE_INVENTORY.md. When
Phase 12 is at 100 %, the next phase is Phase 13 (Ghost Vault, Metadata Stripper, Atlas Sync, Prompt Log, Keybinds): update its
prompt in PHASES.md with what this phase learned. Stop at a checkpoint boundary if you run low on room.

Last, give me the prompt for the next phase (the next phase from rust-rewrite-plan/PHASES.md, updated with anything you learned in
this phase) and say which model and effort level to set. You have my permission to merge: once the session's work is committed,
every check passes and your branch is a fast-forward of main, push it to main yourself (`git push origin HEAD:main`) and tell me
you did; if it is not a fast-forward, stop and ask me. Include this same last paragraph at the end of the prompt you give me, so
every phase hands over the next one and keeps this permission.
```

---

## Phase 13: Ghost Vault, Metadata Stripper, Atlas Sync, Prompt Log, Keybinds

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 6 % | **92 %** | Opus 5.5 | xhigh | 3 to 4 | none |

**Goal.** The parts where a mistake costs data: the encrypted vault (must open every existing vault), metadata
stripping, the Atlas phone sync protocol, shell history editing and Hyprland config editing.

**Read first.** `modules/vault_store.py`, `modules/vault.py`, `modules/metadata.py`, `core/atlas_sync.py`,
`modules/atlas_sync.py`, `tests/test_atlas_sync.py`, `modules/promptlog.py`, `core/hyprbinds.py`,
`modules/keybinds.py`, DATA_AND_MIGRATION.md (crypto parameters).

**Deliverables.**

* **lum-vault**, byte-compatible with today's vaults: `.salt`, `.master`, `.dmaster`, `.recovery`, `.meta`,
  `.dmeta` and the blob files; PBKDF2-HMAC-SHA256 with 480 000 rounds; AES-256-GCM with the 12-byte nonce in front;
  the exact AAD strings (`master`, `dmaster`, `recovery`, `index`, none for blobs, none for pre-rewrite indexes);
  recovery keys formatted as hex groups of 4 and turned into a key with SHA-256(salt + cleaned key); decoy vaults
  completely separate; secure delete for moved originals; keys zeroised on lock. Operations: create, unlock,
  unlock with recovery, change passwords, regenerate the recovery key, add files and folders (copy or move),
  decrypt to a folder or temporarily, read into memory, rename, move, delete, search names.
* **Vault UI**: password dialogs with Forgot password?, file-card grid, breadcrumb, drop zone, progress, search,
  thumbnails decrypted in memory only. The vault never runs elevated and never goes into backups.
* **Metadata Stripper**: the metadata table (EXIF, GPS, ICC, XMP; video through `ffprobe`), strip images with the
  same re-encode and quality rules as today (orientation applied, animated images kept), videos through `ffmpeg`,
  whole folders to copies or in place after a confirm, the save folder, `--strip-metadata` on the command line, the
  Dolphin service menu and the Explorer context menu.
* **Atlas Sync**: the TCP host on port 47830, `ATLS` frames (type byte, big-endian length), PBKDF2-SHA256 of the
  code with salt `atlas-sync-1` and 120 000 rounds, AES-GCM, records and fingerprints with the shadow store in
  `atlas_sync.json`, notes both ways (to-dos as checklists), timer time adding up, themes, calendar events and
  tasks into the Calendar page (with skipped dates), the "Let Atlas connect" UI with address and 6-digit code.
  `tests/test_atlas_sync.py` ported.
* **Prompt Log**: fish, bash, zsh, PowerShell and Luminescent's own log with times, search, Hide repeats, copy,
  run again in a terminal, delete lines (atomic rewrite), clear, pins (`promptlog.json`), Save to Dashboard.
* **Keybinds**: Hyprland binds parsed with their real meaning (`hyprbinds.py` passing its fixtures: sources,
  variables, loop binds, descriptions), Luminescent's hotkeys, clashes in red, edit keys and action, remove
  (comment out), add; backups in `data/hypr-backups` and automatic undo when Hyprland reports a config error; My
  keybinds (keys or mouse buttons up to Extra button 12, does: app / command / tool / media / keys, "works while
  other keys are held"); on Windows, Luminescent's hotkeys and custom binds through the hook.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 87.5 % | lum-vault with cross-compatibility tests both ways, and the vault UI |
| 50 % | 89 % | Metadata Stripper, the CLI and the file manager menus |
| 75 % | 90.5 % | Atlas host passing its fixtures, the UI and the calendar feed |
| 100 % | 92 % | Prompt Log and Keybinds, with config edits verified on a copy of a real config |

**Done when.** The fixture vault made by Python opens in Rust and a vault made by Rust opens in Python; Atlas
frames match the fixtures byte for byte (given the same nonce); every hyprbinds fixture passes; no test writes
outside a temp folder.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 13 section), rust-rewrite-plan/PROGRESS.md (the newest handoff
notes first), rust-rewrite-plan/ARCHITECTURE.md (threads and data flow, the "Windows on screen" section, the decision log, D75 and
D83 to D88 above all), rust-rewrite-plan/DATA_AND_MIGRATION.md (the crypto parameters), rust-rewrite-plan/RISKS.md,
rust-rewrite-plan/PLATFORM_MATRIX.md, rust-rewrite-plan/CRATES.md, rust-rewrite-plan/PERFORMANCE.md and luminescent-rs/CLAUDE.md
first. If PROGRESS.md shows Phase 13 already started, continue from its handoff note.

Before anything else check the branch: PROGRESS.md must say "Phase 12 at 100 %" and `git log --oneline -5` must show "Plan: Phase
12 done, D86 to D88 and the Phase 13 prompt" near the top. If it says less, fast-forward onto the branch the newest handoff note
names (`git merge --ff-only origin/<branch>`) and say so. Also look at the origin branches newer than main (`git for-each-ref
--sort=-committerdate refs/remotes/origin | head`): if one holds finished Phase 13 work that was never merged, build on it instead
of starting again, and say so. If your checkout has uncommitted work of the user's on another branch, leave it alone and work in a
git worktree on a new branch cut from origin/main.

This session is Phase 13: vault, metadata, Atlas Sync, Prompt Log and Keybinds. These parts can destroy user data if they are
wrong, so read the spec closely before writing code: modules/vault_store.py, modules/vault.py, modules/metadata.py,
core/atlas_sync.py, modules/atlas_sync.py, tests/test_atlas_sync.py, modules/promptlog.py, core/hyprbinds.py and
modules/keybinds.py.

Build everything in the Phase 13 Deliverables list, in checkpoint order. lum-vault must be byte-compatible with existing vaults:
same files, PBKDF2 rounds, nonce layout and AAD strings as vault_store.py. Prove it both ways: the Python-made vault in
luminescent-rs/fixtures/vault_fixture (with vault_cases.json) opens in Rust, and add a small script under luminescent-rs/tools that
opens a Rust-made vault with the Python code. Atlas frames must match fixtures/atlas_cases.json byte for byte given the same nonce.
Every case in fixtures/hyprbinds_cases passes; fixtures/promptlog_cases pins the history parsers. Hyprland config edits always back
up first (data/hypr-backups) and undo themselves on a config error.

Never point any test or manual check at a real vault, real shell history or real Hyprland config: use temp copies. `--smoke` must
never open, write or delete a real vault, history file or config.

What earlier sessions left for you:
- lum-atlas is an empty crate waiting for this phase; lum-hypr has the sockets, the LUMI Lua table, workspaces and a
  pretend Hyprland (`fake.rs`) to test against, but no hyprbinds parser yet (the CLAUDE.md map says it lives there).
- Slow work goes on a thread of its own that a module owns and talks to over a channel, publishing a snapshot behind a mutex and
  waking the UI with `Services::wake` only when something changed: `lum_audio::service::Hearing` and `lum_audio::media::Media`
  are small examples, and their tests show how to check "nobody watches, so nobody asks". Key derivation (480 000 PBKDF2 rounds)
  and bulk encryption must run there, never on the UI thread; report progress through the snapshot.
- A module that must do nothing real under `--smoke` and `--bench-startup` takes a `live` flag from `launcher::modules()` (see
  `HearingModule::new(services, live)` and `MediaModule::new(services, live)`) and swaps in a stand-in; `smoke.rs` has a step per
  module that opens its panel and page and counts meshes before and after.
- A panel that remembers where it was saves `{x, y, w, h}` to its own JSON file through a `Writer`, 500 ms after the last move
  (`SysmonModule` and `MediaModule`). The overlay's line boxes get their lines from `UiModule::overlay_lines(kind)`.
- Dialogs: `dialog::rounded` for the body, `AskDialog` for confirms, a cover viewport with `crate::window::layer(ctx, viewport,
  layer_spec)`, `window::shown`, `window::placer(ctx).focus` and `window::focus_layer` (see `audio::hearing::calibrate`, which
  is a whole dialog with its own `LAYER`, `layer_spec` and tests). Password fields and the Forgot password? flow are new widgets:
  put them in the gallery.
- `Request::SetSetting` stores a setting quietly and does not call `apply_settings`; a module that needs its own settings applied
  sends itself a command.
- `SpinBox::special(text)` shows a word ("Off") at the bottom of a range.
- Waiting on the user (leave them on the list, do not ask again unless the user brings them up): the F1, F2 and F3 checks of the
  fix track, the Hello tray, Looks right, Dashboard, Settings, Daily-drivable alpha, two-monitor, automation, sampler, Performance
  window, Boost / Game mode / Alerts / Startup, System Settings, and now the Hearing Guard and Media checks on a real desktop
  (both built and tested here on a PulseAudio null sink and a pretend MPRIS player; the Windows side is clippy-clean and untried).

- Checkpoint 25 % is done (Ghost Vault): `lum-vault` (`store::VaultStore` is vault_store.py line for line, `service::Vault` is
  its thread), `lum_ui::password` (`PasswordDialog`, `RecoveryKeyDialog`), `lum_ui::vault` (`VaultModule`, the window), and
  `dialog::in_window`, which puts any dialog body in a window of its own. `python3 luminescent-rs/tools/check_vault_python.py`
  needs only `cryptography` (the system python3 has it), not the `.venv`.
- Checkpoint 50 % is done (Metadata Stripper, D90): `lum-metadata`, `lum_ui::metadata`, `--strip-metadata`,
  `lum_platform::shell_menu` (synced only when the Metadata settings are saved). `python3
  luminescent-rs/tools/check_metadata_python.py` (Pillow only) compares tables and clean copies with Python's; it shows the
  trick for Python files that import Qt: take the functions out with `ast` and run them alone.
- Checkpoint 75 % is done (Atlas Sync, D91): `lum-atlas` (wire, records, store, host, notices) matches atlas_cases.json byte
  for byte, `lum_ui::atlas::AtlasModule` reaches the notes through `Request::Atlas`. Prompt Log is done too (`lum_core::history`,
  `lum_ui::promptlog`, `Request::DashboardBoxes` / `DashboardAdd` with a `Reply<T>` the app answers), and so is the hyprbinds
  engine: `lum_hypr::hyprbinds` (lex, eval, parse, list, edit, the `Hyprland` trait with `Hypr`'s `runtime_binds`) passes every
  case in fixtures/hyprbinds_cases. Continue at 100 % with the Keybinds module (`modules/keybinds.py`), My keybinds and the
  Windows hook; PROGRESS.md's newest note lists what the panel and the keys dialog need.
- A module that needs something only the app has (the boxes on the board, the hotkey list) sends a request carrying a
  `Reply<T>` and looks for the answer on its next passes, asking for a repaint while it waits (`PromptLogModule::boxes_arrived`).
- A job that is one call long (read a table, strip a file) runs on a short-lived thread that pushes its answer into the
  module's `Inbox` (`MetadataModule::spawn`); a service thread like the vault's is for work with state between calls.
- In kittest 0.37 a harness is `Harness::new_ui(|ui| ...)` or `Harness::builder()...build_ui_state(...)`; a text box needs
  `focus()` and a `step()` before `type_text`; a test drops files with `input_mut().dropped_files` (an `Arc<dyn DroppedFile>`).

Gotchas: the cloud container's disk allowance is far smaller than a debug `target/` with debug info (it filled at 46 GB while
linking the test binaries): if a build fails with "No space left on device", remove `target/debug` and build with
`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`. Before adopting a crate, build it here and run `cargo
deny check`; prefer pure-Rust crates (the RustCrypto ones for the vault and Atlas; `tts` and libpulse were dropped for needing C
libraries, D86, D88); a crate can be yanked between sessions and fail `cargo deny check`: `cargo update -p <that crate>` and
nothing wider. Generic crypto (pbkdf2) compiles into the crate that calls it, so the dev profile builds lum-vault, sha2, aes and
ghash at opt-level 3; give lum-atlas the same if its 120 000 rounds make tests slow. The `windows` crate does not re-export `windows-future` (add it to call `.join()` on WinRT operations) and needs
`windows-core` as a direct dependency for its `interface` macro. In tests, `std::env::set_var` is unsafe in edition 2024: only
set a variable no other test in that binary reads, with a `// SAFETY:` line. `Settings::get` takes `section.key` only;
`ctx.data_mut` must not call other `ctx` methods inside; `IdTypeMap::remove_temp` needs `Default`, use `remove::<T>(id)`; egui
0.37 has no `raw_scroll_delta` (read `Event::MouseWheel`), uses `egui::Role` (not `WidgetType`), `Context::egui_wants_keyboard_input`,
`Ui::scope_id` (not `Ui::id`), `Id::unique((salt, ...))` (`Id::new` is deprecated); give widgets that a window and an overlay page
can both draw in one pass ids from `ui.scope_id().with(...)` (`segmented` still keys by label, harmless while each copy has its own
`View`); a closure passed to two `FloatingPanel::show_with` slots can not both borrow one `Vec` mutably, use one per slot and
merge; `f32::clamp` panics when its bounds cross; `allocate_ui_with_layout` gives back only the room used, so call
`ui.set_min_width` inside it for columns; give painted widgets and text `response.widget_info(...)`; fonts lack `＋`, `⧉`, `⌗`,
`⏲`, `⏻`, `⏯`, `🧹`, `ⓘ`, `🗂`, `🕒`, `📶` and `🗜` (🎧, ⏮, ⏭, ⏸, ▶, 🎮, 🔔, ⚡, ▦, ▤, ◆, ✦, ✧, ☀, ♪, ℹ, ◷ and ◉ are there; the Media
panel paints its ⏯), probe new characters with `ctx.fonts_mut(|f| f.has_glyph(&font, c))` after `lum_ui::headless_pass` and
`crate::fonts::install` (as the Hearing Guard and Media tests do); kittest's `run()` lets timers fire, use `step()`; one harness per
test when taking pictures, and paint the theme's background behind a page; worker threads need a wait loop with a generous limit;
a clock the test moves by hand tests anything timed without sleeping; in kittest a row with a tooltip can make the next click need
a few more `step()`s, and `query_all_by_label` finds a dialog's label when its text box carries the same one; this jiff spells it
`jiff::ZonedDateTime` (there is no `Zoned`); `AskDialog::set_message` changes a dialog's text while it
shows; `--smoke` counts tessellated meshes, so compare before and after; `luminescent` has two binaries (`default-run` keeps
`cargo run -p luminescent` working); `git stash` leaves new files behind; `lum-automation`'s throughput test can fail once when
the whole workspace tests in parallel on a loaded machine (it passes alone). In a cloud container: `apt-get update`, then
`apt-get install -y libasound2-dev pkg-config libxkbcommon-x11-0 mesa-vulkan-drivers xvfb gcc-mingw-w64-x86-64 dbus`,
`cargo install cargo-deny --locked`, and `rustup target add x86_64-pc-windows-gnu` inside luminescent-rs/; run the tests under
`xvfb-run -a`. The Python check scripts in luminescent-rs/tools need only the system python3 (`cryptography`, Pillow). On the user's own desktop
install nothing system-wide: run tests with `HYPRLAND_INSTANCE_SIGNATURE` unset and without `LUM_AUDIO_LIVE`, and if
`x86_64-w64-mingw32-gcc` is missing run the Windows clippy only for crates without ureq or mlua.

Rules: follow luminescent-rs/CLAUDE.md. Use the RustCrypto crates (aes-gcm, pbkdf2, sha2) and zeroize keys. The vault never runs
elevated and never goes into backups. Same labels as the Python app. Never use em dashes anywhere. Code should read like a careful
human wrote it. Commit after each checkpoint.

Finish the session: fmt, clippy -D warnings (and the Windows target), tests, --smoke, --idle-check, cargo deny check. Update
rust-rewrite-plan/PROGRESS.md (checkpoints, percentages, handoff note naming the next checkpoint) and FEATURE_INVENTORY.md. When
Phase 13 is at 100 %, the next phase is Phase 14 (Desktop integration: Caelestia, Glass, borders, terminal, wallpapers): update its
prompt in PHASES.md with what this phase learned. Stop at a checkpoint boundary if you run low on room.

Last, give me the prompt for the next phase (the next phase from rust-rewrite-plan/PHASES.md, updated with anything you learned in
this phase) and say which model and effort level to set. You have my permission to merge: once the session's work is committed,
every check passes and your branch is a fast-forward of main, push it to main yourself (`git push origin HEAD:main`) and tell me
you did; if it is not a fast-forward, stop and ask me. Include this same last paragraph at the end of the prompt you give me, so
every phase hands over the next one and keeps this permission.
```

---

## Phase 14: Desktop integration (Caelestia, Glass, borders, terminal, wallpapers)

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 4 % | **96 %** | Sonnet 5.5 | high | 3 to 4 (one more for the 2026-12-02 asks) | Haiku 5.5 (low): the Caelestia colour names and groups tables |

**Goal.** Everything a theme changes outside Luminescent: the Caelestia shell (colours, look, extras), glass
windows, window borders, the terminal (kitty, Windows Terminal, fish, fastfetch) and the wallpaper. Ends with the
**Feature-complete beta** milestone.

**Read first.** `modules/caelestia.py`, `modules/caelestia_look.py`, `ui/theme_extras.py`, `ui/colour_tools.py`
(Caelestia page), `core/terminal.py`, `core/wallpaper.py`, `core/wallpaper_win.py`, `core/hypr.py` (borders,
glass rule), the matching README sections.

**Deliverables.**

* **Wallpapers**: Caelestia, Noctalia, swww (GIFs), hyprpaper, swaybg, mpvpaper (videos), linux-wallpaperengine
  and Wallpaper Engine projects, Windows' own setting, the custom wallpaper command (`mytool set {file}`), moving
  wallpapers stopped when a still one is set; the automation Set wallpaper node wired up.
* **Terminal**: the kitty include line (asks first, keeps a backup, fixes a broken line), Windows Terminal
  fragment, Caelestia's fish sequences file updated and sent to open terminals, the start-up text in
  `~/.config/fish/conf.d/luminescent-greeting.fish` and `~/.config/fastfetch/luminescent.jsonc` (removed as soon
  as the theme stops); all terminal fixtures pass.
* **Caelestia & Glass**: every file in `~/.config/caelestia` as a form or text with backups; scheme colours
  (grouped, named, searchable, favourites, hover to light up the preview), Apply to Caelestia with a backup, keep
  colours per scheme or per theme, put my colours back; glass per app (focused / unfocused opacity, blur), every
  other app, Add the app I click next, blur strength; Lock the screen.
* **Caelestia look per theme**: `shell.json` keys with the old values remembered, and the extras (the patched
  `~/.config/quickshell/caelestia` copy made of links plus two patched files, the state file in
  `~/.local/state/luminescent/caelestia.json`, left alone when an update no longer fits the patch).
* **Window borders** per theme (active colour or two-colour gradient, inactive colour; put back after a reload).
* The theme editor's desktop pages filled in (Caelestia look, Glass, Window borders, Terminal) and the Caelestia
  quick tools.

**Asked for on 2026-12-02** (new, beyond the Python app; each behind a Settings toggle and a theme editor field,
backed up and put back like everything else here; most are Hyprland + Caelestia only):

* **Cursor per theme**: a cursor theme, size and optional colour for each Luminescent theme (theme editor →
  Desktop → Cursor). Hyprland: `hyprctl setcursor <theme> <size>`, the XCursor variables for XWayland apps and the
  GTK `cursor-theme` key, with the old values remembered and put back. Style is the cursor theme (the list Phase 11's
  appearance page builds); colour is a tinted copy of an SVG-based theme (hyprcursor or Bibata-style sources) written once
  per colour to `~/.local/share/icons/luminescent-<name>/`, so it is cached, not rebuilt on every switch. Windows:
  a cursor scheme per theme through `HKCU\Control Panel\Cursors` and `SystemParametersInfoW(SPI_SETCURSORS)`;
  colour by writing tinted `.cur` files the same way.
* **cava colours per theme**: the `[color]` section of `~/.config/cava/config` (foreground, background, and a
  gradient of up to 8 colours made from the theme's accent shades), other keys kept, a backup first;
  `pkill -USR2 cava` reloads the colours of a running cava (USR1 reloads the whole config). Caelestia's own
  visualiser already follows its scheme. Windows: only if cava is installed there (check where its config lives).
* **cmatrix colours per theme**: cmatrix only takes 8 named colours (`-C green`, `red`, `blue`, `white`,
  `yellow`, `cyan`, `magenta`, `black`), no hex. So: a fish function in the greeting file that runs
  `command cmatrix -C <nearest named colour>`, and in kitty the exact colour by setting that one palette slot with
  `kitty @ set-colors` while cmatrix runs and putting it back after (needs kitty's remote control; otherwise the
  nearest named colour). Windows: not available (cmatrix is not a Windows program).
* **Glow on Caelestia**: Hyprland can not add glow to layer surfaces (layer rules have blur, no shadow), so it has
  to be done in Caelestia's QML. Extend the patched `~/.config/quickshell/caelestia` copy this phase already makes:
  wrap the backgrounds of the bar, panels, launcher and notifications in a `MultiEffect` with `shadowEnabled`,
  the theme's glow colour, blur and no offset, with strength from the theme's Glow settings and off in
  Performance mode. Left alone, with a one-line note, when a Caelestia update no longer fits the patch (the rule
  the extras already follow). Check it against the user's Caelestia version before building. Windows: n/a.
* **GIF speed outside the app** (F1 does the app's own GIFs, with the same "GIF speed" setting): wallpapers
  through a re-timed copy of the GIF in `~/.cache/luminescent/gif-speed/` (works for swww and any backend that
  plays GIFs), `--speed` for mpvpaper videos, and the `speed` property of Qt's `AnimatedImage` in the patched
  Caelestia files for the lock screen picture and the picture instead of lyrics. Windows: Windows' own wallpaper
  does not play GIFs; Wallpaper Engine keeps its own speed setting.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 93 % | Wallpaper backends wired into theme apply and the automation node |
| 50 % | 94 % | Terminal, fish and fastfetch output passing fixtures |
| 75 % | 95 % | Caelestia module, look and extras |
| 100 % | 96 % | Glass, borders and the theme editor's desktop pages; **Feature-complete beta** |

**Done when.** Every file written outside Luminescent's data folder is backed up first and put back when the theme
stops using it, exactly as the Python app does; terminal fixtures pass; the user has switched themes on their real
Caelestia setup without surprises.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app. Read
rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 14 section), rust-rewrite-plan/PROGRESS.md,
rust-rewrite-plan/PLATFORM_MATRIX.md, rust-rewrite-plan/ARCHITECTURE.md (the decision log, D92 is the newest) and
luminescent-rs/CLAUDE.md first. If PROGRESS.md shows Phase 14 already started, continue from its handoff note. If your checkout
has uncommitted work of the user's on another branch, leave it alone and work in a git worktree on a new branch cut from
origin/main.

This session is Phase 14: desktop integration. The spec is modules/caelestia.py, modules/caelestia_look.py,
ui/theme_extras.py, the Caelestia page in ui/colour_tools.py, core/terminal.py, core/wallpaper.py,
core/wallpaper_win.py and the border and glass parts of core/hypr.py.

Build everything in the Phase 14 Deliverables list, in checkpoint order: wallpaper backends, terminal theming (kitty, Windows
Terminal, fish, fastfetch), the Caelestia & Glass module, Caelestia looks and extras per theme, window borders, and the theme
editor's desktop pages that phase 4 left as stubs. Then the "Asked for on 2026-12-02" list: cursor per theme, cava and cmatrix
colours, glow on Caelestia, and GIF speed outside the app (each behind a setting).

Every file outside Luminescent's data folder must be backed up before the first write and restored when the theme stops using
it, exactly like the Python code. Test against temp copies of ~/.config, never the real one: give every writer the folder it
works in (as `hyprbinds::Places` and `keybinds::config_dir()` do with XDG_CONFIG_HOME) so tests and `--smoke` point it at a temp
folder. `--smoke` must never write to the real ~/.config, start a wallpaper program or reload the real Hyprland. Terminal output
must match the fixtures in luminescent-rs/fixtures/terminal_cases.

What earlier sessions left for you:
- Phase 13 is done (Ghost Vault, Metadata Stripper, Atlas Sync, Prompt Log, Keybinds). PROGRESS.md's newest note says what
  Keybinds built.
- Where this phase plugs in: `Launcher::theme_applied` in crates/luminescent/src/launcher.rs runs when a theme is applied
  (lum-theme's store says `ThemeEvent::Applied` and leaves the wallpaper and the desktop to the app); the theme editor's
  `Page::Desktop(key)` in crates/lum-ui/src/themes/editor/pages.rs shows "This page comes in a later build." for
  `caelestia_colours`, `caelestia_look`, `glass`, `borders` and `terminal`; the automation Set wallpaper node is the
  `Unavailable` runtime in crates/lum-automation/src/nodes/mod.rs; `lum_platform::terminal` has `which`, `wt`, `find` and
  `command` (the terminal launch lines), not the theming; lum-hypr has the sockets (`Hypr`, keywords, `reload`) and a pretend
  Hyprland to test against.
- The backup-then-write-then-undo pattern for a config file is `lum_hypr::hyprbinds::edit` (a backup in a data folder, the
  write, Hyprland's reload, the file put back on a config error); copy its shape for the kitty include line, the Caelestia files
  and shell.json.
- `lum_platform::runner` now has `start_detached` (spawn and reap a program on a small thread), `reap`, `run_shell` and
  `open_in_editor` (an editor at a line, then `$VISUAL` / `$EDITOR` in a terminal): use them for swww, mpvpaper, `pkill -USR2
  cava` and the like rather than spawning by hand.
- A module that needs something only the app has sends a request carrying a `Reply<T>` and looks for the answer on its next
  passes, asking for a repaint while it waits (`Request::Hotkeys`, `Request::Tools`, `Request::DashboardBoxes`). New in phase
  13: `Request::SaveSetting { key, value }` stores a setting and applies its section like Settings does (`Request::SetSetting`
  stays quiet), `Request::RunAction(id)` runs a palette action, `Request::SuspendKeys(bool)` pauses every hotkey while a combo is
  recorded, and `UiModule::custom_binds` gives the app hotkeys to register for a module.
- A job that is one call long (read a config, write a file) runs on a short thread that pushes its answer into the module's
  `Inbox` with a serial number so a stale answer is dropped (`KeybindsModule`, `MetadataModule::spawn`); allow one write at a
  time. A module that must do nothing real under `--smoke` takes a `live` flag from `launcher::modules()` and swaps in a
  stand-in (`KeybindsModule::new(services, live)` reads `data/smoke-home/.config/hypr` and has no Hyprland); `smoke.rs` has
  `panel_opens_and_closes(app, key, action)` for a step per panel.
- Slow work with state between calls goes on a service thread a module owns (`lum_audio::service::Hearing`,
  `lum_vault::service::Vault`), publishing a snapshot and waking the UI with `Services::wake` only on a change.
- Dialogs: `dialog::rounded` for a body, `AskDialog` for confirms (a danger confirm's yes is not the default button, so Enter does
  not confirm it), `dialog::in_window` for a dialog in a window of its own. `lum_ui::keybinds::dialog` has a text box with
  suggestion rows (`Search`) that fits the app and font pickers here.
- Waiting on the user (leave them on the list, do not ask again unless the user brings them up): the F1, F2 and F3 checks of the
  fix track, the Hello tray, Looks right, Dashboard, Settings, Daily-drivable alpha, two-monitor, automation, sampler, Performance
  window, Boost / Game mode / Alerts / Startup, System Settings, Hearing Guard, Media, Ghost Vault, Metadata Stripper, the Atlas
  phone check, the Prompt Log desktop check and now the Keybinds desktop check.
- In kittest 0.37 a harness is `Harness::new_ui(|ui| ...)` or `Harness::builder()...build_ui_state(...)`; a text box needs
  `focus()` and a `step()` before `type_text`; rows of a `virtual_list` below the fold are not built, so search or scroll before
  looking for one; when two nodes share a label (a column header and a text box) take the last match; a hotkey field's label
  carries the raw combo ("Hotkey: windows+f"); a row tooltip can make the next click need a few more `step()`s; `run()` lets
  timers fire, use `step()`.

Gotchas: the cloud container's disk allowance is far smaller than a debug `target/` with debug info: build and test with
`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0` from the start (a run without them rebuilds
everything with debug info), and if a build fails with "No space left on device", remove `target/debug`. Before adopting a crate,
build it here and run `cargo deny check`; prefer pure-Rust crates (for the GIF re-timing, the workspace's `image` crate already decodes
and encodes GIFs, see `lum_ui::gif`); a crate can be yanked between sessions and fail `cargo deny check`: `cargo update -p <that crate>`
and nothing wider. A crate both systems use must be a plain dependency, not a unix-only one, or the Windows clippy fails (lum-hypr
moved for this in phase 13). In tests, `std::env::set_var` is unsafe in edition 2024: pass folders in instead of setting
XDG_CONFIG_HOME. `Settings::get` takes `section.key` only; egui 0.37 uses `egui::Role` (not `WidgetType`),
`Context::egui_wants_keyboard_input`, `Ui::scope_id`, `Id::unique((salt, ...))`; give painted widgets and text
`response.widget_info(...)`; fonts lack `＋`, `⧉`, `⌗`, `⏲`, `⏻`, `⏯`, `🧹`, `ⓘ`, `🗂`, `🕒`, `📶` and `🗜` (probe new
characters with `ctx.fonts_mut(|f| f.has_glyph(&font, c))` after `lum_ui::headless_pass` and `crate::fonts::install`);
`--smoke` counts tessellated meshes, so compare before and after; `luminescent` has two binaries (`default-run` keeps `cargo run
-p luminescent` working); `git stash` leaves new files behind; `lum-automation`'s throughput test can fail once when the whole
workspace tests in parallel on a loaded machine (it passes alone). In a cloud container: `apt-get update`, then `apt-get install
-y libasound2-dev pkg-config libxkbcommon-x11-0 mesa-vulkan-drivers xvfb gcc-mingw-w64-x86-64 dbus`, `cargo install cargo-deny
--locked`, and `rustup target add x86_64-pc-windows-gnu` inside luminescent-rs/; run the tests under `xvfb-run -a`. On the
user's own desktop install nothing system-wide: run tests with `HYPRLAND_INSTANCE_SIGNATURE` unset and without
`LUM_AUDIO_LIVE`. The checks on the user's real Caelestia setup are theirs to run: give exact commands with
`XDG_CONFIG_HOME` pointing at a copy where the program allows it, and say plainly when a step changes the real desktop and how it
goes back.

Rules: follow luminescent-rs/CLAUDE.md. Same labels as the Python app. Never use em dashes anywhere. Code should read like a
careful human wrote it. Commit after each checkpoint.

Finish the session: fmt, clippy -D warnings (and the Windows target), tests, --smoke, --idle-check (OVER BUDGET at about 6 to 7
wake-ups a second is the baseline since phase 11: the prewarm burst), cargo deny check. Update rust-rewrite-plan/PROGRESS.md
(checkpoints, percentages, handoff note naming the next checkpoint) and FEATURE_INVENTORY.md. When Phase 14 is at 100 %, the
next phase is Phase 15 (Migration, packaging, updater, parity audit, release 2.0): update its prompt in PHASES.md with what this
phase learned. Stop at a checkpoint boundary if you run low on room.

Last, give me the prompt for the next phase (the next phase from rust-rewrite-plan/PHASES.md, updated with anything you learned in
this phase) and say which model and effort level to set. You have my permission to merge: once the session's work is committed,
every check passes and your branch is a fast-forward of main, push it to main yourself (`git push origin HEAD:main`) and tell me
you did; if it is not a fast-forward, stop and ask me. Include this same last paragraph at the end of the prompt you give me, so
every phase hands over the next one and keeps this permission.
```

---

## Phase 15: Migration, packaging, updater, parity audit, release 2.0

| Share | Progress when done | Model | Effort | Sessions | Helpers |
|---|---|---|---|---|---|
| 4 % | **100 %** | Opus 5.5 | high | 2 to 4 | Haiku 5.5 (low): CHANGELOG and README wording drafts |

**Goal.** Users of 1.9.x move to 2.0 with one click and lose nothing; the release workflow builds the Rust app;
every feature is checked off; the numbers beat the baseline; the Python app retires.

**Read first.** `core/updates.py`, `build.py`, `.github/workflows/release.yml`, `core/__init__.py`
(`_first_frozen_run`), `core/backup.py`, DATA_AND_MIGRATION.md, PERFORMANCE.md, BASELINE.md.

**Deliverables.**

* **First run of 2.0**: find the existing data (the data folder; or ask for a source-run folder, like
  `_first_frozen_run`), make `data/backups/before-2.0-<date>.zip` of everything before the first write, check every
  file loads, show a short "what is new in 2.0" message and how to go back.
* **Packaging**: `.github/workflows/release.yml` builds the Rust app. Keep the archive names
  (`Luminescent-windows.zip`, `Luminescent-linux.tar.gz`) and the executable path (`Luminescent.exe`,
  `Luminescent/Luminescent`) so the 1.9.x updater can install 2.0 by itself. Windows icon and version info
  embedded; Linux built on Ubuntu 22.04 for the glibc 2.35 baseline; the release text still comes from
  CHANGELOG.md.
* **Updater**: the daily check and one-click update from `core/updates.py`, rebuilt in Rust; tested from a real
  1.9.21 build to 2.0 on both systems.
* **Parity audit**: every line of FEATURE_INVENTORY.md ticked or written up as a known gap with a reason; every
  fixture passing; PERFORMANCE.md numbers measured and compared with BASELINE.md in a short report.
* **Docs**: README.md, UI_OVERVIEW.md and CHANGELOG.md (2.0) rewritten for the Rust app; the Python app tagged
  `v1.9.21-final` and moved to `legacy-python/` (or removed, the user decides); the Python CI retired.

**Checkpoints.**

| In phase | Overall | What is done |
|---|---|---|
| 25 % | 97 % | First-run migration, the safety backup, load checks |
| 50 % | 98 % | Release workflow and the 1.9.x → 2.0 update path tested on both systems |
| 75 % | 99 % | Parity audit complete, gaps fixed or written up |
| 100 % | 100 % | Performance report, docs, release 2.0 |

**Done when.** A 1.9.21 install on Windows and on Linux updates itself to 2.0 and everything is still there; the
inventory is complete; every budget in PERFORMANCE.md is met or explained.

**Learned in Phase 14** (for whoever runs Phase 15):

* Everything that writes outside the data folder lives in `lum-desktop` behind `Places` and `Tools` (D93). The first-run migration
  and the updater should follow the same shape: a crate or module that takes its folders as arguments, so tests and `--smoke` run
  in a temp folder and can prove they never touch the real data folder or `~/.config`.
* Backups before the first write already exist in three places (`data/backups` zips from `lum-core::backup`, `data/desktop-backups`,
  `data/caelestia-backups`). The "before 2.0" zip should use `lum_core::backup` and leave the other two alone.
* `cargo deny check` can fail between sessions on a crate that was yanked upstream (serde 1.0.229 in this phase): `cargo update -p
  <that crate>` and nothing wider, then build and test again.
* The settings schema for Rust-only settings is `crates/lum-core/src/settings/rust_only.json` (`section`, `before`, `field`);
  a new setting there changes the Settings snapshots, so update them on purpose with `UPDATE_SNAPSHOTS=1` and look at the pictures.
* Fonts lack some symbols (`⏻`, `⌕`, half-width katakana and the ones listed in the Phase 14 prompt): `lum_ui::fonts` has a test
  that every symbol in the theme editor's files has a glyph; add any new UI file with symbols to it.
* `FEATURE_INVENTORY.md` rows marked *(new in Rust)* are features the Python app never had: the parity audit ticks them against the
  Rust app alone. The real-desktop checks still open are listed in PROGRESS.md; the audit should name each one as waiting, not
  fail it.

**Prompt.**

```text
We are rewriting Luminescent (a Python + PyQt6 tray app in this repo) as a native Rust app, and this is the last
phase. Read rust-rewrite-plan/README.md, rust-rewrite-plan/PHASES.md (Phase 15 section, including "Learned in
Phase 14"), rust-rewrite-plan/PROGRESS.md, rust-rewrite-plan/DATA_AND_MIGRATION.md, rust-rewrite-plan/PERFORMANCE.md,
rust-rewrite-plan/BASELINE.md, rust-rewrite-plan/FEATURE_INVENTORY.md, rust-rewrite-plan/ARCHITECTURE.md (the decision
log, D93 and D94 are the newest) and luminescent-rs/CLAUDE.md first. If PROGRESS.md shows Phase 15 already started,
continue from its handoff note. Work in /home/user/Luminescent/luminescent-rs on branch claude/kind-keller-skgq38.

This session is Phase 15: migration, packaging, the updater, the parity audit and the 2.0 release. The spec is
core/updates.py, build.py, .github/workflows/release.yml, core/__init__.py (_first_frozen_run) and
core/backup.py.

Build everything in the Phase 15 Deliverables list, one checkpoint at a time, committing after each. The release
archives must keep their names and executable paths so the 1.9.x updater can install 2.0 by itself. The first run
of 2.0 must back up everything before it writes anything (use lum_core::backup). Give the migration and the updater
the folders they work in, as lum-desktop does with Places, so tests and --smoke run on temp copies and never touch
the real data folder, ~/.config or the network. Then go through FEATURE_INVENTORY.md line by line: tick what works,
fix what does not, and write up any gap with a reason; the real-desktop checks still waiting in PROGRESS.md stay
listed as waiting. Measure every number in PERFORMANCE.md and write a short comparison with BASELINE.md.

Ask me before deleting or moving the Python app, before the changed release workflow reaches main, and before
publishing a release or a tag.

Rules: follow luminescent-rs/CLAUDE.md. Never use em dashes anywhere. Code and docs should read like a careful
human wrote them. Test only on temp copies (give every writer the folder it works in); --smoke must never write the
real data folder or ~/.config, start a program outside the app or reach the network. Commit when each checkpoint is
done.

Finish with cargo fmt, clippy -D warnings (Linux and --target x86_64-pc-windows-gnu), the tests under xvfb-run -a,
--smoke, --idle-check 20, cargo deny check (if a crate was yanked, cargo update -p that crate and nothing wider, or
tell me) and a dry run of the release workflow. Update rust-rewrite-plan/PROGRESS.md and FEATURE_INVENTORY.md; at
100 % write the final note. If the phase ends before 100 %, write the handoff note and give me the prompt to carry
on with the model and effort to set.

Last: you may merge. Once the work is committed, every check passes and the branch is a fast-forward of main, run git push origin HEAD:main yourself and tell me. If it is not a fast-forward, stop and ask. Also push git push -u origin claude/kind-keller-skgq38. Put this same last paragraph at the end of the prompt you give for the next phase.
```

---

## Phase 16: Beyond parity (its own track)

| Share | Progress | Model | Effort | Sessions |
|---|---|---|---|---|
| own track | measured in [NEW_FEATURES.md](NEW_FEATURES.md) by ticked items done | per feature (listed there) | per feature | ongoing |

Once 2.0 ships, pick features from [NEW_FEATURES.md](NEW_FEATURES.md) by ticking their boxes. Each one is a small
phase of its own with the model and effort listed next to it. Progress for this track is "ticked features done ÷
ticked features". Use this prompt for each feature:

```text
Luminescent is now a Rust app in luminescent-rs/. Read rust-rewrite-plan/NEW_FEATURES.md,
rust-rewrite-plan/ARCHITECTURE.md, rust-rewrite-plan/PERFORMANCE.md and luminescent-rs/CLAUDE.md first.

Build this feature from NEW_FEATURES.md: <paste the feature's line here>.

Start by writing a short plan (which crates change, the settings it needs, how it stays off when switched off,
how it is tested) and wait for my OK. Every new behaviour gets a Settings toggle and is off by default unless I
say otherwise. Keep idle cost at zero when the feature is off. Same plain British English wording as the rest of
the app.

Rules: follow luminescent-rs/CLAUDE.md. Never use em dashes anywhere. Code should read like a careful human wrote
it. Commit when done; tick the feature in NEW_FEATURES.md, add it to CHANGELOG.md, and update the Phase 16 line
in rust-rewrite-plan/PROGRESS.md.
```
