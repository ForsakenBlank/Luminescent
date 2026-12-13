# Progress

The live tracker. Every session reads this first and updates it last: tick the checkpoints it finished, set the
phase and overall percentages, and write a handoff note.

**Overall progress = progress before the current phase + the phase's share × its checkpoint %.**
Example: Phase 6 (share 6 %, starts at 37 %) at its 50 % checkpoint → 37 + 6 × 0.5 = **40 %**.

## Overall

```
Overall: 99 %   [###################.]   Current phase: Phase 15 at 75 % (100 % built: first start of 2.0 with the safety backup, the updater and release archives, the parity audit, the performance report and the docs; the 2.0.0 release waits on the Windows check and your go-ahead); phase 3's Hello tray, phase 5's Looks right, phase 6's Dashboard, phase 7's Settings, phase 8's Daily-drivable alpha and phase 9's two-monitor checks are still unconfirmed, and the 23 open rows of FEATURE_INVENTORY.md wait on them
```

| # | Phase | Share | Starts at | Done at | Phase progress | Status |
|---|---|---|---|---|---|---|
| 0 | Groundwork | 2 % | 0 % | 2 % | 100 % | done |
| 1 | Workspace + core infrastructure | 5 % | 2 % | 7 % | 100 % | done |
| 2 | UI foundation + widget kit | 7 % | 7 % | 14 % | 100 % | done (gate provisional, D26) |
| 3 | Platform layer | 9 % | 14 % | 23 % | 75 % (100 % built, waiting on the Hello tray check) | in progress |
| 4 | Themes | 8 % | 23 % | 31 % | 100 % (built, CI to confirm) | done |
| 5 | Overlay shell | 6 % | 31 % | 37 % | 75 % (100 % built, waiting on the Looks right check) | in progress |
| 6 | Dashboard | 6 % | 37 % | 43 % | 75 % (100 % built, waiting on the Dashboard check) | in progress |
| 7 | Settings page | 4 % | 43 % | 47 % | 100 % (built, waiting on the Settings check) | in progress |
| 8 | Everyday tools | 10 % | 47 % | 57 % | 90 % (100 % built, waiting on the Daily-drivable alpha check) | in progress |
| 9 | Screen tools | 5 % | 57 % | 62 % | 75 % (100 % built, waiting on the two-monitor check) | in progress |
| 10 | Automation | 9 % | 62 % | 71 % | 100 % | done |
| 11 | System modules | 10 % | 71 % | 81 % | 100 % (built, the real-desktop checks are waiting) | done |
| F | Fix track (before 12, not in the overall %) | n/a | n/a | n/a | 3 of 3 items built (F3 waits on the user's check) | in progress |
| 12 | Audio + media | 5 % | 81 % | 86 % | 100 % (built, the real-desktop checks are waiting) | done |
| 13 | Privacy, sync, keybinds | 6 % | 86 % | 92 % | 100 % (built, the real-desktop checks are waiting) | done |
| 14 | Desktop integration | 4 % | 92 % | 96 % | 100 % (built, the real-desktop checks are waiting) | done |
| 15 | Migration, packaging, release | 4 % | 96 % | 100 % | 75 % (100 % built, the release waits on the Windows check and your go-ahead) | in progress |
| 16 | Beyond parity (own track) | n/a | n/a | n/a | 0 of 0 ticked features | waiting for 2.0 |

## Milestones

- [ ] 23 %: **Hello tray** (tray icon, hotkey opens the empty overlay on every monitor)
- [ ] 37 %: **Looks right** (overlay, palette, cheat sheet, notifications in Luminescent's look)
- [ ] 57 %: **Daily-drivable alpha** (dashboard, settings, themes, notes, timers, calculator, reminders, clipboard)
- [ ] 96 %: **Feature-complete beta** (everything 1.9.21 does)
- [ ] 100 %: **2.0 release**

## Checkpoints

### Phase 0: Groundwork
- [x] 25 %: generator skeleton, all spec dumps
- [x] 50 %: behaviour fixtures for all pure logic
- [x] 75 %: format fixtures and `sample_home/`
- [x] 100 %: BASELINE.md, measuring scripts, inventory reviewed

### Phase 1: Workspace + core infrastructure
- [x] 25 %: workspace, toolchain, lints, CI green, CLAUDE.md in place
- [x] 50 %: paths, storage, logging, settings + profiles + migrations passing fixtures
- [x] 75 %: event bus, actions, usage, backups, guard, start guard, module trait
- [x] 100 %: binary with CLI, single instance, ctl socket, `--smoke`, CI green on both systems

### Phase 2: UI foundation + widget kit
- [x] 25 %: eframe skeleton, fonts, tokens, multi-monitor transparent overlay demo
- [x] 50 %: gate decision recorded (D26: egui kept; only Hyprland click-through measured, the rest re-run with Hello tray)
- [x] 75 %: widget kit, FloatingPanel, dialogs, menus, animator, gradient and glow painters (built before the gate, see the note)
- [x] 100 %: gallery in both themes, snapshot tests, `--smoke` builds every widget (built before the gate)

### Phase 3: Platform layer
- [x] 25 %: lum-hypr and the Hyprland WindowPlacer, tested against a fake socket
- [x] 50 %: hotkeys on Hyprland and Windows, hold keys, stuck-key handling, fixtures pass
- [x] 75 %: tray, notifications, clipboard, autostart, keep awake, idle, sounds
- [ ] 100 %: runner, terminals, desktop entries and icons, Hello tray verified on both systems

### Phase 4: Themes
- [x] 25 %: lum-theme engine, tones / generation / gradient fixtures pass
- [x] 50 %: ThemeStore, live apply, theme hotkeys, import / export, undo / redo
- [x] 75 %: Themes page and the colour picker dialog with gradient mode
- [x] 100 %: theme editor (non-desktop pages), snapshots in three themes

### Phase 5: Overlay shell
- [x] 25 %: backdrop, switcher, show / hide on every monitor, latency measured
- [x] 50 %: chrome layer with edit mode
- [x] 75 %: command palette and cheat sheet
- [ ] 100 %: notification cards, on-screen warning, prewarm, repair, Looks right confirmed

### Phase 6: Dashboard
- [x] 25 %: store, model, migrations, running items and groups
- [x] 50 %: boxes drawn, dragged, resized, folded, snapped, on every screen
- [x] 75 %: selection, tidy with undo, boards, per-screen boards, page and picture boxes
- [ ] 100 %: all drag and drop, dialogs, hotkeys, lock, search, snapshots (built and tested here; ticked once the Dashboard check below is in)

### Phase 7: Settings page
- [x] 25 %: layout, sidebar, search with counts, pinning
- [x] 50 %: a widget for every field type, hotkey recorder with clash warnings
- [x] 75 %: profiles, Save & Apply, Undo, Reset, module restarts
- [x] 100 %: custom widgets, backups UI, snapshots of every section (built and tested here; the Settings check below is on the waiting list)

### Phase 8: Everyday tools
- [x] 25 %: lum-calc with all fixtures, Calculator panel and page, Timers with restore
- [x] 50 %: Notes complete
- [x] 75 %: Reminders complete, Clipboard page and Ctrl+B pop-up
- [ ] 100 %: QR, Today, Usage, Calendar, page boxes (all built and tested here; ticked once the Daily-drivable alpha check below is in)

### Phase 9: Screen tools
- [x] 25 %: capture backends, frozen multi-monitor picker base
- [x] 50 %: colour picker, ruler, text grab
- [x] 75 %: doodle complete
- [ ] 100 %: snapper on both systems, palette entries, tests (all built and tested here; ticked once the two-monitor check below is in)

### Phase 10: Automation
- [x] 25 %: model, engine core, logic and value nodes, expansion; fixtures pass
- [x] 50 %: all triggers and actions wired
- [x] 75 %: editor canvas, nodes, wires, picker, field editors
- [x] 100 %: pulse animation, undo / redo, clipboard, workspaces and `.lumflow`, perf check

### Phase 11: System modules
- [x] 25 %: sampler on Linux and Windows within budget
- [x] 50 %: Performance Overview, Processes, HUD, System Monitor panel
- [x] 75 %: Boost, Game mode, Alerts & rules, Startup apps, pkexec helper
- [x] 100 %: System Settings in full, workspace sets with mlua tests

### Fix track (asked for 2026-12-02; after Phase 11, before Phase 12)
- [x] F1: smarter shades (OKLCH, keep the hue), Enter saves and closes, GIF speed inside the app
- [x] F2: overlay rework spike (layer-shell), the doodle click fix, decision D83
- [x] F3.1: the layer-shell host, its setting, backdrop, doodle, dims and HUD as layer surfaces
- [x] F3.2: every other overlay kind, cleanup (F3 is done once the user's two-monitor check is in: no SUPER + drag on overlay windows, doodles never block clicks)

### Phase 12: Audio + media
- [x] 25 %: capture on both systems, DSP with accuracy fixtures
- [x] 50 %: limiter, cap, dose, history, APPS
- [x] 75 %: Hearing Guard UI with calibration
- [x] 100 %: Media controls on both systems, speech

### Phase 13: Privacy, sync, keybinds
- [x] 25 %: lum-vault with cross-compatibility both ways, vault UI
- [x] 50 %: Metadata Stripper, CLI, file manager menus
- [x] 75 %: Atlas host passing fixtures, UI, calendar feed
- [x] 100 %: Prompt Log and Keybinds, config edits verified on a copy

### Phase 14: Desktop integration
- [x] 25 %: wallpaper backends wired into themes and automation
- [x] 50 %: terminal, fish and fastfetch output passing fixtures
- [x] 75 %: Caelestia module, look and extras
- [x] 100 %: Glass, borders, theme editor desktop pages, Feature-complete beta (built; the beta milestone waits on the real-desktop checks)

### Phase 15: Migration, packaging, release
- [x] 25 %: first-run migration, safety backup, load checks
- [x] 50 %: release workflow, 1.9.x → 2.0 update tested on both systems *(Linux: 1.9.21's own updater installed the packed 2.0 archive here and the program it swapped in passed `--smoke` (`tools/check_update_python.py`); the Windows update and a real-desktop update wait on the user)*
- [x] 75 %: parity audit complete *(190 rows ticked; the 23 open rows are built and wait on the real-desktop checks, each row names which)*
- [ ] 100 %: performance report, docs, release 2.0 *(the report (BASELINE.md, "2.0.0 against 1.9.21") and the docs are done, version 2.0.0 is set and the release workflow passed a dry run here; publishing waits on the Windows check and the user)*

## Handoff notes

Newest first. Each note: date, phase and checkpoint, what is done, what is left, anything surprising, and any
manual check waiting on the user.

### 2026-12-13, Phase 15: the Hyprland idle check is in, three idle leaks fixed (overall 99 %)

**Confirmed on the user's PC** (Hyprland, RTX 4060, two screens, through Remote Control, in a clone in `/tmp` and temp
data folders only): `--smoke` OK on 03c82a2 and on 9481e71, nothing written to `~/.config` or the real data folder;
`--idle-check 20` with the sample setup (no running timer, no panel open at start): 0.00 to 0.01 % CPU, 0 painted
passes, 28 to 29 MB private memory, 2.2 to 2.5 wake-ups a second, all of them Hyprland's `xdg_wm_base.ping` (explained in
BASELINE.md, "On a real Hyprland desktop").

**Fixed**: Reminders no longer wakes the UI thread once a minute (`tools/reminders/clock.rs`, a clock thread that wakes
it only when a reminder is due, with a test that fails on the old code); `--idle-check` waits 12 s (Atlas Sync's first
calendar check at 5 s and the Calculator's currency rates at 8 s), skips the daily update check, judges the private part
of the memory when a GPU driver is loaded, and prints a "woken by" line (messages, requests, repaint asks by file and
line, input events) so an over-budget run says where to look.

**Learned**: a pass of the UI thread always paints the hidden main window, so anything that only needs a timer belongs
on a thread that wakes the UI when there is work. egui's `repaint_causes()` lists every ask made during the last pass,
delayed ones included, so the trigger is not always the first; a backtrace in `Waker::wake` (release build with
`CARGO_PROFILE_RELEASE_DEBUG=line-tables-only CARGO_PROFILE_RELEASE_STRIP=none`) finds senders that post no message.

**Still waiting on the user**: the Windows build and `--smoke` on Windows, the real-desktop checks from phases 3, 5, 6,
7, 8 and 9, then the go-ahead to publish.

### 2026-12-10, Phase 15 at 75 %, everything built; the 2.0.0 release waits on the Windows check (overall 99 %)

**What is built.** The first start of 2.0 (D95): `lum_core::migrate::first_run` zips settings.json and the whole data
folder (not the vault) into `data/backups/before-2.0-<date>.zip` before anything is written, names unreadable files, and
the app shows "Welcome to Luminescent 2.0" with how to go back; a fresh folder is asked "Bring your setup over?" and
`copy_from_source` copies a 1.9 source folder in. The updater (D96, crate `lum-update`): the daily check, tray → Update
now, the palette's Check for updates / Update Luminescent now, Settings → General → Updates with every release
(Update, Reinstall, Downgrade), the folder swap on Linux and Python's waiting `.bat` on Windows, a build from source
or a read-only folder opening the release page. The release workflow builds the Rust app into the 1.9 archive names
and layout; `tools/check_update_python.py` runs 1.9.21's own updater on the packed archive here and the program it
swapped in passes `--smoke`. Packaging: `tools/package.sh`, the Windows icon and version info (`build.rs`, MSVC only),
no console window on Windows (`windows_subsystem`, attaching to the parent console for `ctl` and the checks).
Luminescent's own launcher entry and hicolor icons (`lum_platform::launcher_entry`; the Start menu shortcut on
Windows), synced at start with Run at login and the file manager's menu (D30's "phase 15 turns that on").

**The audit** ticked 190 rows of FEATURE_INVENTORY.md; the 23 open rows are built and wait on the real-desktop checks
(each says which). Fixed on the way: Tray → Modules was missing, Recent colours ignored its tray item, a turned-off
module's page and Clipboard's "Turn it on" now match Python. Gap on purpose: a build from source does not `git pull`.

**CI was red before this phase** (since 2026-12-07): System Settings' Displays picture read the time, network, GTK and
cursor settings of the machine running the test, and the wallpaper test expected a video on Windows. Both fixed
(`Desk::stand_in`). The Python `check.yml` is retired.

**Numbers** (BASELINE.md, "2.0.0 against 1.9.21"): start to ready 15 ms (1.9.21: 276 ms), idle 0.00 % CPU and 0.3 to
0.4 wake-ups a second, 25 MB headless (114 MB), `--smoke` 3.8 s (16.4 s). Over budget: the program folder is 45.6 MB
against 30 MB (`opt-level = "s"` gives 34.3 MB, still over, so the profile stays at 3), written up there as missed on purpose; with a window under Xvfb the memory
is llvmpipe's, and a fresh folder's first start (the welcome question plus prewarm) is over the idle budget here, as
every phase since 11.

**Checks run**: cargo fmt; clippy -D warnings on Linux and on x86_64-pc-windows-gnu (that target now needs
`gcc-mingw-w64-x86-64` for ring); `cargo test --workspace` under `xvfb-run -a`: 1088 passed in 101 binaries; `--smoke` OK; `--idle-check 20` as above; cargo deny: bans, licences and
sources ok, advisories list unmaintained or unsound crates in the all-features graph with no safe upgrade (glib 0.18,
lru 0.16, proc-macro-error, ttf-parser, zbus_names, zvariant), none yanked, while CI's deny job passes; the release
workflow's Linux half and its version and notes steps ran here (`luminescent 2.0.0`, 47 lines of notes).

**Done with the user's go-ahead**: nothing pushed beyond the branch and main. The tag `v1.9.21-final` (on 9242faf, the
last commit with the Python app as the main app) is made but could not be pushed from the session (the git proxy
refused it and the API call was not allowed); the Release workflow was paused for that and enabled again. The Python
app stays at the root for now (a 1.9 copy run from source updates with `git pull`).

**Waiting on the user**: (1) push `v1.9.21-final` with the Release workflow paused (the old Python release.yml in that
commit would otherwise rebuild v1.9.21's downloads); (2) the Windows build and a 1.9.21 → 2.0 update on Windows, and a
real-desktop update on Hyprland; (3) `--idle-check 20` on a real desktop (done on Hyprland 2026-12-13, see the note above); (4) then publish: Actions → Release → Run
workflow, or push `v2.0.0`; (5) the open checks from phases 3, 5, 6, 7, 8 and 9.

### 2026-12-10, Phase 14 at 100 %: the theme editor's desktop pages, glass, borders, cursor, cava, cmatrix, glow and GIF speed (overall 96 %; 97.25 % with the open checks)

**What is built**: the theme editor's DESKTOP pages (`crates/lum-ui/src/themes/editor/desktop/`, `Page::Desktop(key)`), each with
its preview on the right: **Caelestia colours** (every colour grouped and named from `CAEL_GROUPS`, search with families and `#hex`,
Only ones set, favourites, collapsible groups, recently changed with put-back, hover a row to light it up in the preview and click the
preview to jump to its row, More: Match to this theme, fold groups, Caelestia's own colours back), **Caelestia look** (every option of
`caelestia_look.OPTIONS`, the extras switch behind a question, glow and its strength, Try the lock screen), **Glass** (every app's
focused and unfocused glass, Luminescent's own windows, Make these the default for every theme, blur strength), **Window borders**
(active colour or gradient with angle, inactive, Use this theme's colours, Keep Hyprland's own), **Terminal** (where your terminal
gets its colours with Make them follow and Put it right, every colour with Same as Caelestia's, opacity, start-up picture and the
greeting with info lines and narrow rules) and **Cursor and more** (new in Rust: cursor theme, size and colour; cava on, steps and
background; cmatrix colour; the theme's own GIF speed). The quick tools work on Caelestia's and the terminal's colours too
(`tools::Scope`), with Python's groups, main colours, Variance ladder and pictures. The app reads a `DesktopNow` on the desktop thread
while the editor is open (D94) and carries out the pages' `EditorAsk`s. Luminescent's own glass (`lum_ui::glass`, Python
`_apply_glass`): panels, notes, notifications, dialogs and warnings follow the theme or Settings, off in performance mode. Module
windows draw in the look the theme gives their module (Python's `module_colours`). New settings, each with its help text:
`ui.theme_cursor`, `ui.theme_cava`, `ui.theme_cmatrix`, `caelestia.glow`, `appearance.gif_speed_desktop`; the cursor and cava keep
what was there before in `ui.cursor_before` / `ui.cava_before` and get it back when a theme stops asking. Also done from the 75 % list:
a wallpaper set through Caelestia clears `caelestia.before_theme`, the Windows Terminal icon is drawn, and on Windows the cursor
schemes come from the registry.

**Proof**: lum-desktop tests (cursor, cava, GIF speed and `DesktopNow` added; the service test waits for the greeting to go), lum-ui
`tests/themes.rs` (snapshots of all six desktop pages; the quick tools on Caelestia's and the terminal's colours saved with the theme;
every desktop page draws), a font test that every symbol the editor writes has a glyph, `--smoke` (every editor page including the
desktop ones, every quick tool in all three scopes, panel glass on and off in performance mode).

**Differences from Python, on purpose**: "Cursor and more" is a page of its own (the cursor, cava, cmatrix and GIF speed asks are new
in Rust); the Caelestia picture uses `◉` for the power button and `🔍` for search, and cmatrix's preview uses Greek and Cyrillic letters
(no bundled font has `⏻`, `⌕` or half-width katakana).

**Waiting on the user** (with the earlier list): the Phase 14 desktop check. On Linux, copy first: `cp -r ~/.config
~/.config-lum-test`, then `XDG_CONFIG_HOME=$HOME/.config-lum-test LUMINESCENT_HOME=$(mktemp -d) cargo run -p luminescent`. Open
Themes, edit a theme, go through the six DESKTOP pages and switch themes. The cursor (`gsettings`, `hyprctl setcursor`), the window
borders and a kitty colour push change the running desktop even with the copy; switching to a theme without those keys puts them
back, and every file is in `<data>/desktop-backups` or `<data>/caelestia-backups`. On Windows: the cursor scheme in the registry and
the Windows Terminal fragment.

**Checks**: fmt, clippy `-D warnings` (Linux and `x86_64-pc-windows-gnu`), every workspace test under xvfb (99 test binaries), `--smoke`
OK and nothing written outside the temp home. `cargo deny check`: the yanked serde 1.0.229 is fixed with `cargo update -p serde -p
serde_derive -p serde_core` (1.0.230, nothing else moved). `--idle-check 20` OVER BUDGET
as the baseline since phase 11 (7.8 wake-ups a second, down from 8.1 at 75 %, 0.08 % CPU, 2 painted passes): the desktop thread
sleeps until a job comes and the editor's desktop read happens only while the editor is open.

**Next: Phase 15, checkpoint 25 %**: first-run migration, the safety backup and load checks (see the Phase 15 prompt in PHASES.md,
with what Phase 14 learned).

### 2026-12-09, Phase 14 at 75 %: wallpapers, terminals and the Caelestia & Glass module (overall 95 %; 96.25 % with the open checks)

**What is built** (all in the new crate `lum-desktop`, which holds every writer that touches files outside Luminescent's data
folder, plus `lum_ui::caelestia`): one worker thread, `ThemeDesktop`, takes a theme job and does, in Python's order, the
wallpaper (Caelestia, Noctalia, swww, hyprpaper, swaybg, mpvpaper, Wallpaper Engine; the automation Set wallpaper node), the window
borders, the terminal stage (kitty, Windows Terminal fragment, fish greeting, fastfetch logo, colours pushed to open terminals) and
the Caelestia stage (shell settings per theme, scheme colours with `caelestia.before_theme` put back by the next theme, glass,
extras, `scheme.json` watcher that gives kept colours back when Caelestia switches scheme). Every writer takes a `Places` (home,
config, state, cache, share, data, plus `open_terminals` and `signal_programs`), so tests and `--smoke` use a stand-in home and never
start a program or touch the real `~/.config`. Files outside our folder are backed up before the first write
(`data/caelestia-backups`, newest 40 per file; the terminal files have their own backup folder) and put back when a theme stops using
them. The Caelestia & Glass panel (Shell files with a JSON form and Edit as text, Glass with per-app rules, Colours of the scheme
with Apply, Undo and Save for scheme / theme) has a hotkey, a Lock the screen action and tray entries.

**Proof**: `lum-desktop` tests (wallpaper 9, terminal 10 incl. every fixture in `fixtures/terminal_cases/cases.json`, caelestia 8,
borders 2, service 3, unit tests) and `lum-ui/tests/caelestia.rs` (3 tests). `--smoke` opens the panel on a stand-in home.

**Differences from Python, on purpose**: a theme's `caelestia.colours` only replace that key, so `shell` and `extras` already saved
for the theme stay (Python replaced the whole dict); the terminal colours follow the Settings toggle `ui.terminal_scheme` (Python's
quirk differed); the Colours tab uses hex text boxes with swatches (no colour picker popup, no wallpaper thumbnail yet); the Windows
Terminal icon PNG is not drawn; the worker sleeps 400 ms before pushing colours only when our own terminal is linked.

**Still open inside 75 %** (carry into the 100 % checkpoint): a wallpaper set through Caelestia should clear
`caelestia.before_theme` when the scheme changes and make the theme colours wait for Caelestia; the extras on/off switch has a
backend (`CaelestiaAsk::Extras`) but no control until the editor page exists; Luminescent's own panel glass (`ui.panel_glass`,
Python `Launcher._apply_glass`) has no Rust handling yet; module panels do not re-theme on a theme change.

**Waiting on the user** (with the earlier list): the Caelestia check on the real desktop. Copy first:
`cp -r ~/.config ~/.config-lum-test` and run `XDG_CONFIG_HOME=$HOME/.config-lum-test LUMINESCENT_HOME=$(mktemp -d) cargo run -p luminescent`.
Anything run without those variables changes the real desktop (`~/.config/caelestia`, `~/.config/kitty`, Hyprland); backups are in
`<data>/caelestia-backups` and switching the theme to one without Caelestia settings puts the files back.

**Checks**: fmt, clippy `-D warnings` (Linux and `x86_64-pc-windows-gnu`), every workspace test under xvfb, `--smoke` OK.
`cargo deny check`: advisories FAIL on a yanked `serde 1.0.229` (with `serde_core`, `serde_derive`) that was already in
`Cargo.lock` before this session (it fails the same with this session's changes stashed); bans, licences and sources are ok.
`--idle-check 20` OVER BUDGET as since phase 11 (8.1 wake-ups a second against 7.5 at the end of phase 13, 2 painted passes,
0.10 % CPU); the Caelestia worker sleeps until a job comes, and its folder watcher only runs while Caelestia is running, so the
extra half wake-up a second is likely the prewarm burst plus noise and is worth a look in the 100 % checkpoint.

**Next: Phase 14, checkpoint 100 %**: read `ui/theme_extras.py` and the Caelestia page of `ui/colour_tools.py`; build the theme
editor pages `caelestia_colours`, `caelestia_look`, `glass`, `borders`, `terminal` (`Page::Desktop(key)` in
`crates/lum-ui/src/themes/editor/pages.rs`), the open items above, Caelestia quick tools, then the 2026-12-02 asks (cursor, cava,
cmatrix, glow on Caelestia, GIF speed outside the app), each behind a Settings toggle and a theme editor field and backed up.

### 2026-12-07, Phase 13 at 100 %: Keybinds and My keybinds (overall 92 %; 93.25 % with the open checks)

**What is built**: `lum_ui::keybinds::KeybindsModule` (D92), Python's `modules/keybinds.py`. The panel: the search, the five
filters, Refresh, the Keys / Action / Details / Where table (a `virtual_list`, sorted by a header click) with ✎ and ✕ per row,
clashes in red, the count line ("19 shown · 19 keybinds · 2 clashing"), "+  New keybind", Add to Hyprland config…, Edit…, Open in
editor, Remove… and the two hints. Hyprland binds come from `lum_hypr::hyprbinds::load` on a short thread; Luminescent's hotkeys
and tools come from the app (`Request::Hotkeys`, `Request::Tools`). Editing a Luminescent hotkey saves its setting
(`setting_path` walks the schema's hotkey fields; `Request::SaveSetting` applies that section like Settings does). Hyprland edits
(new keys, a new command, comment out, add under the mark) run on a thread, one at a time, through `hyprbinds::edit`: backup to
`data/hypr-backups`, write, reload, undo on a config error. The keys dialog (`keybinds/dialog.rs`): the key caps (a click turns
them into a text box for raw names like `code:94`), Record (pauses every hotkey through `Request::SuspendKeys`), the mouse pad
(clicked with the middle or a side button) and the list up to Extra button 12, Runs, and for My keybinds Does (open an app with a search over the
installed apps, run a command, a Luminescent tool, a media / video shortcut, press keys), the value, Name and "Works while other
keys are held"; Enter saves when no field is being typed in. My keybinds live in `keybinds.custom` exactly as Python keeps them
(old "volume" entries are read as shortcuts); the app registers them last under the owner "mykeys" (`UiModule::custom_binds`,
`launcher/tools.rs`), and `keybinds/run.rs` does what they say (tools through `Request::RunAction`, keys through `SendKeys`, media
through playerctl and the sound server, the microphone through wpctl, apps through `runner::launch`, commands through
`runner::run_shell`, errors as a notification). On Windows the same binds go through the low-level keyboard hook, the mouse
buttons and "press keys" are hidden as in Python, and the media shortcuts are sent as media keys. New in `lum_platform::runner`:
`start_detached`, `reap`, `run_shell` and `open_in_editor` (VS Code, VSCodium, Zed, Kate, gedit at the line, then `$VISUAL` /
`$EDITOR` in a terminal, then the file manager). `--smoke` opens and closes the panel on a stand-in config in `data/smoke-home`.

**Proof**: `crates/lum-ui/tests/keybinds.rs` (7 tests) runs on a temp copy of `fixtures/hyprbinds_cases`' sample config with a
stand-in Hyprland that counts reloads: the list with its clashes and a search; removing SUPER + SHIFT + E (commented out), new
keys for SUPER + F (kept as `mainMod .. " + SHIFT + f"`) and a new bind under the mark, one backup each; a config error putting
the file back after two reloads; a Luminescent hotkey changed through `notes.hotkey`; a My keybind from the dialog to the saved
entry, with the clash message ("Super+C is already a Luminescent hotkey (Notes)."); a pressed bind sending the right requests; and
the smoke stand-in reading no real config. The real `~/.config/hypr` was never read or written.

**Surprising**: a danger confirm's yes button is not the default, so Enter does not confirm it (the tests click it); the hotkey
field's label carries the raw combo ("Hotkey: windows+f"); the stand-in Hyprland's binds are fixed, so a removed or added bind does
not leave or join the list in tests (the file text is checked instead); ALT + R in the sample can not be removed because a comment
follows it on the same line (Python's SHARED_LINE refusal, kept); the column header "Keys" and the dialog's "Keys" text box share a
label, so a kittest query takes the last match; rows below the fold are not built, so search before looking for one.

**Waiting on the user** (with the earlier list): the Keybinds check below, and the Phase 13 checks in the notes before this one
(Ghost Vault, Metadata Stripper, Atlas on the phone, Prompt Log).

**Checks**: fmt, clippy `-D warnings` (Linux and `x86_64-pc-windows-gnu`), every workspace test under xvfb (91 result lines,
992 tests), `--smoke` OK (no smoke-home or hypr-backups left in the temp home), `cargo deny` ok; `--idle-check 20` OVER BUDGET as since phase 11 (7.5 wake-ups a
second, 2 painted passes, 0.07 % CPU: the prewarm burst; Keybinds reads nothing until it is opened).

**Next: Phase 14, checkpoint 25 %**: the wallpaper backends wired into theme apply and the automation Set wallpaper node (the
prompt in PHASES.md, Sonnet 5.5 high).

### 2026-12-07, Phase 13 at 75 %, most of the way to 100 %: Prompt Log and the hyprbinds engine (overall 90.5 %; 91.75 % with the open checks)

**What is built**: `lum_ui::promptlog::PromptLogModule` on `lum_core::history`: the panel (source list, Hide repeats from
`promptlog.dedupe`, the search, the mono list newest first with pins on top and times right-aligned, multi-select with Ctrl and
Shift, double-click copies, the right-click menu, Copy / Run in a terminal / 📌 Pin / unpin / Save to Dashboard… / Delete
selected… / Clear all… with Python's confirms and messages), the hotkey and both actions ("open", "terminal"). Files are read
and written on short threads (a serial number drops a stale read); with `live` off it looks in `data/smoke-home`, never at the
real histories. Save to Dashboard asks the app for the boxes (`Request::DashboardBoxes`, a `Reply`), then which box and the
name, then sends `Request::DashboardAdd`. `lum_hypr::hyprbinds` is `core/hyprbinds.py`: `lex` (the Lua tokenizer, byte
offsets), `eval` (the expression evaluator with Python's quirks: 0 counts as false, `%` takes the divisor's sign), `parse` (the
`hl.bind` calls, file-level variables, helpers and loop locals; locals count as globals too, as in Python), `list` (matching
Hyprland's binds to calls in config order, `describe`, flags, clashes, `find_conf_line`, `runs_command`), `edit` (backup to
`data/hypr-backups`, write, reload, undo on a config error; change keys keeping `mainMod .. "..."`, a new command, comment out,
add under the "-- added with Luminescent" mark) and the `Hyprland` trait, implemented for `Hypr` with `runtime_binds` (the Lua
registry dump through `repl`).

**Proof**: `crates/lum-hypr/tests/hyprbinds.rs` passes every case in `fixtures/hyprbinds_cases` (tokens, parsed calls, all 21
listed rows, the nine edits with their exact file text or error, `find_conf_line`) on temp copies of the sample config with a
stand-in Hyprland that counts reloads and reports a config error when told to; each write leaves one backup, a refused edit none.
`crates/lum-ui/tests/promptlog.rs` drives the panel on a temp home (repeats hidden, the search, deleting every copy of a command
with its time line, a pin saved, Save to Dashboard through two dialogs). A smoke step opens and closes the panel.

**Left for 100 %**: the Keybinds module (`modules/keybinds.py`): the panel (search, the five filters, Refresh, the Keys / Action /
Details / Where table with ✎ and ✕ per row, red clashes, the count line, ＋ New keybind (the font lacks ＋: use "+"), Add to Hyprland
config…, Edit…, Open in editor, Remove…, the two hints), the keys dialog (keys field, mouse pad and mouse button list, Runs, and
for My keybinds Does / value / Name / "Works while other keys are held"), editing Luminescent's own hotkeys through their setting
(`setting_path` over the schema), My keybinds in `keybinds.custom` registered under owner "mykeys" and run by `run_custom` (tool,
app, command, keys through Hyprland's `send_shortcut`, media shortcuts through playerctl / wpctl, Windows media keys),
`open_in_editor`, and on Windows the custom binds through the hook. The app has the hotkey list (`HotkeyManager::listing`,
`owner_of`), so the module needs requests for it like Prompt Log's.

**Surprising**: in kittest a row tooltip can make the next click need a few more `step()`s; this jiff is `jiff::ZonedDateTime`
(no `Zoned`). Python's parser records `local NAME = ...` as a global too (the `local` token and the name both match the
assignment rule), and the fixtures depend on it, so it stays.

**Waiting on the user** (with the earlier list): with `LUMINESCENT_HOME=/tmp/lumhome`, open the Prompt Log (no hotkey by default:
`luminescent ctl action promptlog:open` or the overlay), browse fish / bash / zsh, copy and pin; try Delete only on a copy (`cp
~/.bash_history /tmp/h; HISTFILE=/tmp/h SHELL=/bin/bash`, then start the app from that shell).

**Checks**: fmt, clippy `-D warnings` (Linux and `x86_64-pc-windows-gnu`), every workspace test under xvfb (73
binaries, 981 tests), `--smoke` OK, `cargo deny` ok; `--idle-check 20` OVER BUDGET as since phase 11 (6.4 wake-ups a
second, 2 painted passes, 0.06 % CPU: the prewarm burst; Prompt Log reads nothing until it is opened).

**Next: Phase 13, checkpoint 100 %**: the Keybinds module and My keybinds as above, then Phase 13 is done.

### 2026-12-07, Phase 13 at 75 %: Atlas Sync (overall 90.5 %; 91.75 % with the open checks)

**What is built**: `lum-atlas` (D91): `wire` (the `ATLS` frames, PBKDF2-HMAC-SHA256 with "atlas-sync-1" and 120 000 rounds,
AES-256-GCM with the nonce first and the tag last, zeroized keys, the six-digit code), `records` (canonical JSON with
Python's float text, fingerprints, baseline digests, colours as Atlas ints, notes as checklists and back, themes both ways),
`store` (`atlas_sync.json` kept as the raw map so unknown keys and Python's key order survive; shadow, peers, baselines,
note and timer uids, the activity log as timer logs, `apply`, `remember`, the calendar from the stored records), `host`
(`Answerer` answers hello / records / apply with Python's statuses; `Host` serves one connection at a time on a thread of
its own, 300 s timeouts, ten wrong codes stop hosting, Stop frees the port at once) and `notices` (events about to start and
tasks due, with the next time anything is due so the UI sleeps until then instead of Python's 30 s poll). The app side is
`lum_ui::atlas::AtlasModule`: the "Sync with Atlas" panel ("Let Atlas connect" / Stop, the addresses, the code, the status,
the last sync), the hotkey, tray entry and actions, Settings' Sync with Atlas button, notifications for a sync that brought
something and for calendar notices. The host thread reaches notes, the activity log and themes through the app
(`Request::Atlas`, answered on the UI thread against the Notes module or notes.json when Notes is off); incoming themes are
saved as "Atlas: name".

`lum_core::history` is in too (ahead of the 100 % checkpoint): fish, bash, zsh, PowerShell and Luminescent's command log
read and written as Python's Prompt Log does, the sources list and the pins file, with `crates/lum-core/tests/history.rs`
pinning `fixtures/promptlog_cases`. `Request::DashboardBoxes` / `DashboardAdd` are the app side of Prompt Log's
Save to Dashboard….

**Proof**: `crates/lum-atlas/tests/fixtures.rs` matches `fixtures/atlas_cases.json`: keys, sealed frames and the error
frame byte for byte, bad frames, fingerprints, colours, notes, themes, and a whole hello / records / apply conversation
with Python's seeded ids and clock (every reply, the notes after, the activity added, the themes and the saved
`atlas_sync.json` byte for byte). `tests/socket.rs` is `tests/test_atlas_sync.py` over a real socket, plus ten wrong codes.
`tests/notices.rs` checks the calendar notices; `crates/lum-ui/tests/atlas.rs` drives the panel through a full sync and Stop.
A smoke step opens the panel without hosting.

**Surprising**: PBKDF2 at 120 000 rounds takes seconds in a debug build, so `lum-atlas` is built with opt-level 3 in dev
too. serde_json keeps insertion order here (preserve_order), so removing a key must use `shift_remove` to keep Python's
order in the saved store. The key is derived on the host thread, so the panel never waits for it.

**Waiting on the user** (with the earlier list): on the desktop with `LUMINESCENT_HOME=/tmp/lumhome` (a copy of the real
home is fine) and the Atlas app on a phone on the same Wi-Fi: open Sync with Atlas, press Let Atlas connect, allow port
47830 through the firewall if asked, type the code in Atlas and sync both ways (a note, a to-do list, timer time, a calendar
event a few minutes ahead to see the notice). Never point it at the real home until 2.0.

**Checks**: fmt, clippy `-D warnings` (Linux and `x86_64-pc-windows-gnu`), every workspace test under xvfb,
`--smoke` OK, `cargo deny` ok after `serde_json` went to 1.0.157 (RUSTSEC-2026-0649 and 0650 came out today);
`--idle-check 20` OVER BUDGET as since phase 11 (7.9 wake-ups a second, 2 painted passes, 0.07 % CPU: the prewarm
burst; Atlas Sync sleeps until the next calendar notice is due).

**Next: Phase 13, checkpoint 100 %** (Prompt Log: the panel on `lum_core::history`; Keybinds: the hyprbinds parser and
edits passing `fixtures/hyprbinds_cases` with backups to `data/hypr-backups` and undo on a config error, the Keybinds
module, My keybinds, Windows hooks).

### 2026-12-07, Phase 13 at 50 %: Metadata Stripper (overall 89 %; 90.25 % with the open checks)

**What is built**: `lum-metadata` (D90): `read` makes the table with Pillow's keys and texts (`Image:` rows from the
file's own blocks: JFIF, dpi, EXIF / ICC / XMP sizes, comments, PNG text, GIF loop and frames, WebP animation, BMP and
TIFF headers; `EXIF:` from the first IFD with Pillow's tag names, pointers included; `GPS:`), `container` walks JPEG,
PNG, WebP and GIF blocks, `strip` makes the clean copies (EXIF turn applied, JPEG at the chosen quality, GIFs and
unturned WebPs keep their frames and lose only their metadata blocks), `media_in` / `strip_folder` / `strip_paths` /
`summary` are Python's folder and command-line functions, `video` asks `ffprobe` and `ffmpeg` with Python's time limits.
`luminescent --strip-metadata <paths>` reads settings.json directly, cleans into the save folder, shows a notification
(`notify::show_now`, which waits so the process can exit) and prints the summary. `lum_platform::shell_menu` writes the
Dolphin service menu (executable, for Plasma 6) or the Explorer keys under HKCU, and takes them away; the app syncs it only
when the Metadata Stripper's settings are saved, never at start (D30's rule, so a Python app in use keeps its entry).
`lum_ui::metadata::MetadataModule`: the panel (drop zone, Strip a whole folder…, preview, the table with Copy as text,
the status line, Strip & copy to clipboard (the file itself), Strip & save file), the folder flow (Save clean copies /
Replace the originals, then the danger confirm), the hotkey, tray entry and action. `lum_platform::frame::tool_command`
finds ffmpeg / ffprobe and hides their console on Windows.

**Proof**: `python3 luminescent-rs/tools/check_metadata_python.py` (needs Pillow only; it takes `read_image_meta`,
`strip_image` and `read_video_meta` out of metadata.py without Qt) makes ten pictures with Pillow (a phone photo with EXIF,
GPS, ICC and a comment, grey progressive and CMYK JPEGs, PNGs with text, XMP, ICC, EXIF and a palette, an animated GIF,
still and animated WebPs, BMP, TIFF) and a clip with ffmpeg: every table row matches Python's, and the Rust copies have no
metadata, the same size, the same frames and the same pixels give or take JPEG noise as Python's copies. Tests:
`crates/lum-metadata/tests/strip.rs` (a hand-made EXIF JPEG, folders, the command line), the container and Python-text
unit tests, `crates/lum-ui/tests/metadata.rs` (a dropped photo, Save, an unknown file, a dropped folder copied then
replaced after the confirm, an empty folder) and the `metadata_panel_dark` picture; a smoke step opens and closes the panel.

**Surprising**: kamadak-exif follows the EXIF and GPS pointers without listing them, but Pillow lists them as
`ExifOffset` / `GPSInfo` with their offsets, so the first IFD is read by hand for those two. Pillow reads every WebP
through its animation decoder, so even a still one has `background` and `loop` rows. Python's status after Strip & copy
had an em dash before "paste it anywhere"; it is a colon here. 🧹 is not
in the fonts, so "Strip & copy to clipboard" has ✨.

**Waiting on the user** (with the earlier list): on the desktop, with a copy of a few photos (`cp -r ~/Pictures/some-trip
/tmp/striptest`) and `LUMINESCENT_HOME=/tmp/lumhome`: open the panel (Ctrl+Shift+M), drop a photo from the file manager
(drops onto a layer-surface panel are untried), Strip & copy to clipboard and paste it in a chat or the file manager, strip
`/tmp/striptest` in place. Then turn on Settings → Metadata Stripper → Right-click → Strip metadata in Dolphin (Explorer on
Windows) without `LUMINESCENT_HOME` only if the Python app's entry may be replaced, and right-click a picture.

**Checks**: fmt, clippy `-D warnings` (Linux and `x86_64-pc-windows-gnu`), every workspace test under xvfb,
`tools/check_metadata_python.py` OK, `--smoke` OK, `cargo deny` ok; `--idle-check 20` OVER BUDGET as since phase 11
(7.0 wake-ups a second, 2 painted passes, 0.06 % CPU: the prewarm burst; the panel does nothing until it is opened).

**Next: Phase 13, checkpoint 75 %** (Atlas Sync: the host on port 47830 passing `fixtures/atlas_cases.json` byte for byte,
`tests/test_atlas_sync.py` ported, the "Let Atlas connect" UI and the calendar feed).

### 2026-12-07, Phase 13 at 25 %: Ghost Vault (overall 87.5 %; 88.75 % with the open checks)

**What is built**: `lum-vault` (`crypto`, `files`, `store`, `thumbs`, `service`): `VaultStore` is `vault_store.py` line for
line (create, unlock real / decoy / pre-rewrite, recovery key, change password, decoy set / replace / remove, new recovery key,
add files and folders by copy or move with secure delete after the index is saved, decrypt temp / keep, decrypt a folder, read
into memory, re-encrypt, rename, move, unpack, new folder, delete, search names). `service::Vault` runs it on a "vault" thread
(D89): jobs in, a snapshot and events out, thumbnails decoded there behind every other job. `lum_ui::password` has the new
`PasswordDialog` (confirm box, Show password, "Forgot password? Use recovery key", a busy line while 480 000 rounds run) and
`RecoveryKeyDialog` (Copy, Save to file…, the copy in the output folder), both in the gallery; `dialog::in_window` puts any
dialog body in a window of its own (DialogWindow uses it now). `lum_ui::vault`: the opening flow (create, optional decoy,
recovery key, unlock with five tries, Forgot password, upgrade note), the window (breadcrumb with search, four-wide card grid with
thumbnails and lock marks, drag a card onto a folder or "..", drop zone and file drops, right-click menus, the action bar, the
progress row, ⚙ options, auto-lock with "🔐 locks in N min", the dim that locks on a click), the hotkey and tray action.
`lum_platform::system::elevated()` (root / an elevated token): the vault refuses to open then. `dialogs::open_files` (several).

**Proof both ways**: `crates/lum-vault/tests/fixture_vault.rs` opens `fixtures/vault_fixture` (real, decoy, recovery key, the
legacy index without AAD saved back with it, the pre-rewrite vault moved over on a temp copy) and checks the AAD strings;
`python3 luminescent-rs/tools/check_vault_python.py` makes a vault with the `make_vault` example and opens it with
`vault_store.py` (password, decoy, recovery key, then adds a file from Python): OK. The crypto primitives match
`vault_cases.json`. UI: `crates/lum-ui/tests/vault.rs` (create, a dropped file, search, Esc locks, a wrong password, unlock) and
the `vault_window_dark` picture; a smoke step opens the create dialog on the stand-in folder and cancels it.

**Surprising**: pbkdf2 is generic, so its rounds compile into lum-vault itself: the dev profile now builds lum-vault, sha2, aes
and ghash at opt-level 3 (a test unlock went from about a second to a few milliseconds). Python's `decrypt_folder` puts a
sub-folder's files in the output folder under the sub-folder's own name, not inside its parent's copy; kept as it is (parity).
No bundled font has 🗜, so archives show 📦.

**Checks**: fmt, clippy `-D warnings` (Linux and `x86_64-pc-windows-gnu`), every workspace test under xvfb (the gallery
pictures redone for the two new buttons, nothing else moved), `--smoke` OK (the stand-in vault folder stays empty), `cargo deny`
ok. `--idle-check 20` is OVER BUDGET in this container as in every phase since 11 (6.8 wake-ups a second, 2 painted passes,
0.06 % CPU, 133 MB): the same prewarm burst, nothing from the vault, whose thread only starts when it opens.

**Waiting on the user** (with the earlier list): on the Hyprland desktop and on Windows, with a copy of a real vault
(`cp -r ~/.local/share/.idx /tmp/vaultcopy` and Settings → Ghost Vault → Vault folder set to it in a `LUMINESCENT_HOME=/tmp/lumhome`
run): unlock, thumbnails, drop a file from the file manager onto the window (layer-surface panels may not get drops), open a file,
lock, and open the same copy with the Python app afterwards.

**Next**: done at 50 % (see above).

### 2026-12-05, Phase 12 at 100 %: Media controls and speech (overall 86 %; 87.25 % with the open checks)

**What is built**: `lum_audio::media` (the "media" thread: asks once a second only while the panel, page or a box is on screen,
once for the overlay's "Now playing" line at most once a second, sleeps on its channel otherwise; covers cut to a 168 px square
and decoded there once per track), `mpris` (zbus straight to the session bus, no playerctl: player names as playerctl's
`playerName`, playerctld left out, the bus connection dropped while nothing watches), `sessions` (Windows media sessions, the media
keys when a session can not be told), `speech` (SSIP to speech-dispatcher's socket, waiting for its END event, with spd-say /
espeak-ng / espeak as the fallback when the daemon is not running; SAPI's `ISpVoice` on Windows instead of PowerShell).
`lum_ui::audio::media::MediaModule`: the panel (380 x 170 at the bottom right, `media.json`), its page and box, ⏮ ⏯ ⏭ (⏯ is
painted: no bundled font has it), a click on the player's name switches player, the four hotkeys and actions, the overlay's "Now
playing" line through the new `UiModule::overlay_lines`. Decisions D86 (Hearing Guard's thread and crash-safe dips), D87 (media
without playerctl) and D88 (speech without the `tts` crate) are in ARCHITECTURE.md; CRATES.md and PLATFORM_MATRIX.md follow.

**Tests**: media's thread asks only when asked or watched; MPRIS parsing and names; `tests/mpris_live.rs` (a pretend player served
with zbus on a real session bus: listed, told to skip, `LUM_AUDIO_LIVE=1` under `dbus-run-session`); speech against a pretend
speech-dispatcher; the Media lines like Python; glyph checks; smoke steps for both panels and pages. The Windows side of both is
clippy-clean for x86_64-pc-windows-gnu and untried on Windows.

**Checks**: fmt, clippy -D warnings (Linux and x86_64-pc-windows-gnu), the workspace tests under xvfb (76 binaries), the live
lum-audio tests on a PulseAudio null sink and a pretend MPRIS player, `--smoke` (with Hearing Guard and Media steps) and `cargo deny`
all OK. `--idle-check 20` is OVER BUDGET as in every phase since 11 in this container (7.1 to 7.3 wake-ups a second, 2 painted
passes, 0.06 % CPU, 28 threads) and the same with a sound server and session bus present, so Hearing Guard and Media add nothing
while idle. The debug `target/` filled the disk allowance at 46 GB; CLAUDE.md now says how to build without debug info.

**Waiting on the user** (not blocking Phase 13): on the Hyprland desktop, open Hearing Guard with music playing and check the dB
reading against the Python app on the same track (within 1 dB), that a limit dip comes back when the app quits and after `kill
-9`, and the Media panel with Spotify or Firefox (title, cover, buttons, switching players); on Windows the same two, plus an
automation "Say it out loud".

**Next: Phase 13** (Ghost Vault, Metadata Stripper, Atlas Sync, Prompt Log, Keybinds; the prompt in PHASES.md, Opus 5.5 xhigh).

### 2026-12-05, Phase 12 at 75 %: the Hearing Guard UI (overall 84.75 %; 86 % with the open checks)

**What is built** (lum-ui `audio::hearing`, one commit): the panel (440 x 820, centred on the cursor's screen the first time),
its overlay page and so its dashboard box, each with its own `View` (D75): the big dB readout, the level bar and segment meter,
the dose line, the safe-time curve with the current point, TODAY / WEEK / APPS (APPS asks the service for per-app peaks only while
that tab is on screen, with a volume slider per app), the mode controls (limit, cap, record, headset volume) and the calibration
dialog (measure for at least 5 s, values outside 80 to 135 dB ask first, as Python). The chip reads "{level} dB · {dose} % of
today's dose" from 40 dB up; 🎧 is in egui's emoji font (a test checks). `SpinBox` gained `.special(text)` for "Off" at the bottom
of a range. The service runs only while something wants it: the panel or page on screen, a dip, the APPS tab or calibration.
`--smoke` and `--bench-startup` give the module a silent stand-in output, so they never touch the real volume; a smoke step opens
the panel and the page.

**Surprising**: `segmented` keys its buttons by label, so the panel and the page drawn in one pass share ids; harmless now (each
has its own `View`), worth fixing if a third copy appears.

**Next: Phase 12, checkpoint 100 %** (Media controls over MPRIS and Windows media sessions, the speech node, D86 in
ARCHITECTURE.md, the final checks), then Phase 13.

### 2026-12-05, Phase 12 at 50 %: Hearing Guard's capture, sums and limiter (overall 83.5 %; 84.75 % with the open checks)

**What is built** (lum-audio, four commits): `dsp` (A-weighting as two bilinear high-pass sections and a matched low-pass, within
0.5 dB of IEC 61672 to 16 kHz at 44.1, 48 and 96 kHz; the `Meter` weighs interleaved samples as they come, carries a partial frame
over, never allocates); `pulse` (our own PulseAudio protocol client over the pure-Rust `pulseaudio` crate's message types, so
nothing links libpulse and pipewire-pulse works the same: subscribe, sinks, app streams, volumes, a monitor recording into the
meter, peak-detect streams per app); `output` (the `Output` trait, the `Dipper` shared by both systems, `CubicOutput` over a
`Server` trait so the tests drive Python's scenarios against a pretend server); `guard` (Python's `_tick`, `_enforce`, release,
the cap, dose toasts, `hearing.over_limit`, hearing.json days, calibration and headset volume, the TODAY bars); `service` (the
`hearing` thread: commands in, a `Snapshot` out, a 200 ms tick while something plays and a real sleep while nothing does, on
Linux in `poll` on the server's socket and a wake pipe, so silence costs no wake-ups); `linux` (device tracking with backoff,
the loopback's lifecycle, APPS); `wasapi` (loopback, endpoint volume, session dips, the peak meter with the learnt crest as
stand-in, APPS from session meters); `volume` (the volume actions: `lum_platform::control::volume` / `set_volume` use it on Linux
and keep wpctl / pactl only for a PipeWire without its pulse server).

**Crash-safe dips (D86 to write up)**: while a dip lasts, `data/hearing_dips.json` lists each turned-down stream and the volume
it goes back to (written only when that list changes); quitting puts them back and removes the file; the next start after a
crash puts back every listed stream that is still below its volume.

**Tests**: `tests/weighting.rs` (fixture signals: within 0.5 dB of Python everywhere but 31.5 Hz, where Python's FIR is itself
1.2 dB off IEC and Rust is held to the curve), `tests/guard.rs` (ten of Python's scenarios tick by tick: levels, dose, volumes,
dips, every notification; hearing.json load and save byte for byte; the TODAY bars). Live tests against a real server
(`pulse_live`, `service_live`: a loud app is turned down, given back on stop and after a crash, silence means no ticks;
`volume_live`) only run with `LUM_AUDIO_LIVE=1`, never on someone's own desktop; this container runs them on PulseAudio with a
null sink. The Windows side is clippy-clean for x86_64-pc-windows-gnu and untried on Windows.

**Next: Phase 12, checkpoint 75 %** (the Hearing Guard UI: panel, page, box, chip, calibration dialog), then 100 % (Media, speech).

### 2026-12-03, fix track F3.2 done: every overlay window is a layer of the desktop (overall unchanged at 81.0 %)

**What is built** (one commit per kind, then the fixes the headless Sway check found): the frozen-screen pickers (colour picker,
ruler, text grab), toasts and notification cards, alerts, reminder pop-ups, panels and the anchor bar, the palette, the cheat
sheet, dialog windows and System Settings' Identify numbers ask the host for layer surfaces, each with today's window as the
fallback (setting off, wgpu, X11, GNOME, Windows, no layer-shell). Blur: with "Frosted (blurred) background" and the layer setting
on, the backdrop uses the namespace `luminescent-overlay-blur` and lum-hypr adds `hl.layer_rule` for it to the LUMRS table at
run time (`Hypr::layer_blur`, `Desktop::set_layer_blur`; put back after a reload or a monitor change, removed when either setting
goes off and at quit; nothing written to `~/.config`). `--spike layer` and `--spike layer-shared` are deleted (their code lives in
`lum-layer`); SPIKE_RESULTS.md says so. No new settings: everything is under `ui.layer_surfaces`.

**How a kind asks** (D85, and the F3.2 note in PHASES.md, "Fix track"): a `LAYER` constant and `layer_spec` next to its code with a
unit test; `window::layer` or the new `window::layer_with` (the spec closure only runs when it is to be a layer, so screens are
only looked up then; None makes it a window for life) right before `show_viewport_immediate`; `window::layer_screen(at)` picks the
screen of a small surface; when layered, no `window::shown`, no placer, and `window::focus_layer` for the keyboard. Panels drag
and resize in egui: the `Place::At` rect follows the mouse each pass, the panel keeps the screen it started on, and the saved
position keeps the same JSON shape.

**Found on the way** (all fixed): (1) `ViewportCommand::Focus` and `Close` never reached the host, F3.1's included: egui hands
every immediate viewport's commands to the root pass, which eframe answers. The kick now goes through `window::focus_layer`, and
counts its 150 ms from the surface's first frame (llvmpipe's first frame took longer than the kick). (2) Even then Sway 1.9 takes
the keys back when a surface goes from `exclusive` to `on_demand` (Hyprland keeps them), so the palette, dialog windows and the
toggle-mode cheat sheet hold the keyboard `Exclusive` while open, as Wayland launchers do; panels and alerts keep the kick (on Sway
they get the keys when clicked). (3) Sway 1.9 puts the newest surface of a layer at the bottom: the palette went under an open
panel. The palette and dialog windows are in the `overlay` layer now (`DialogWindow::above_everything` is gone, every dialog is
above everything). (4) A held panel ran away: while a button is held Sway reports the mouse from where the surface was at the
press. The host passes on `zwp_relative_pointer_v1` as egui's `MouseMoved` and the panel adds that up (with the place on the
surface as the fallback without the protocol). (5) The palette's `fresh` flag was taken by its own pass before the code that
focuses it ran, so it never asked for focus, as a window either; it is read before the pass now.

**Tested here**: unit tests for every kind's spec, `layer_with`, `focus_layer`, the held panel's movement (`Hold::step`, Sway's
and the other way of reporting), `held_to`, the blur rule's Lua, the host's placed size before configure. On headless Sway (two
screens, one at 1.5; a virtual pointer and keyboard of my own, as wtype drops keys): toasts, an alert, the Notes panel, the
palette, the cheat sheet and the colour picker show and none is in `swaymsg -t get_tree` (only the hidden root window); the Notes
panel dragged by 280 x 140 points lands exactly there (`notes.json` 380, 240 from 100, 100); the alert's button and the backdrop's
tabs take clicks; the palette takes typing right after it opens and Esc closes it, likewise the cheat sheet and the picker; with
the setting off the panels and toasts are windows again. Not tried here: Identify (needs Hyprland's monitor list), blur (needs
Hyprland), the doodle (unchanged since F3.1's check). `--smoke` and the snapshots are unchanged.

**Idle check**: on headless Sway with the host: 2 painted passes, 4.0 wake-ups a second, 0.08 % CPU, 133 MB (F3.1: 2, 4.2 to 4.5,
0.17 to 0.21 %, 143 MB), still OVER BUDGET from the same prewarm burst as on main.

**Not tried on a real machine**: everything. The check is under "Waiting on the user" (F3); the blur rule's Lua is modelled on
`hl.window_rule` and needs that check most.

**Next: Phase 12** (Hearing Guard, Media controls, sounds, speech; the prompt in PHASES.md, Opus 5.5 high). F3 is done once the
user's two-monitor check is in; it does not block Phase 12.

### 2026-12-03, fix track F3.1 done: the layer-shell host, the backdrop, doodle, dims and HUD as layers (overall unchanged at 81.0 %)

**What is built** (one commit per kind): the new crate `lum-layer` (Linux only; empty elsewhere) grown from `spike/layer_shared.rs`
and the spike's `Keys`; Settings → Overlay & Interface → "Draw the overlay as a desktop layer" (`ui.layer_surfaces` in
`rust_only.json`, on); the overlay backdrop, the doodle canvas, the dims and the HUD ask for layer surfaces. The spikes are untouched
and still run (`--spike layer`, `--spike layer-shared`); F3.2 can delete them with the cleanup.

**How it fits together.** A viewport asks with `lum_ui::window::layer(ctx, id, LayerSpec)` just before `show_viewport_immediate`;
true means the host draws it, and the kind then skips the placer, the cover rule and focus calls. `LayerSpec` is the screen's
name, `Layer::Top` or `Overlay`, the exclusive zone, `Keyboard::None / OnDemand / Exclusive`, `Input::Through / Whole / Rects`
and `Place::Cover` or `Place::At(rect)` (screen-local points; the host anchors top-left and moves it with margins, which F3.2's
panels, cards and toasts need). The answer is latched for a viewport's life, so the setting changes the next time a window opens
(eframe would leave a window it made frozen on screen); turning the setting off drops the host and forgets every claim at once.
`lum_ui::window::layer_request` is what the host reads in `claims` and `render`. The shell (`luminescent/src/layers.rs`) makes the
host when the setting is on, the renderer glow and the display Wayland, and logs once why not otherwise (`lum_layer::choose`);
`Host::begin_pass` / `end_pass` go round the root pass, and a surface not drawn in a pass is destroyed at its end. A cover surface
with zone 0 starts below a top bar, so `LayerSpec::origin` says where the screen's corner is and the kinds draw from there (marks
and the doodle strip keep their places). The host adds what the spikes left out: key repeat (`lum_layer::repeat`, a repaint when the
next repeat is due, only while a key is held), Ctrl+C / X / V and the Insert / Delete forms as egui's Copy / Cut / Paste (the
clipboard is read and written on a worker thread), cursor shapes (`wp_cursor_shape_v1`), its own `wl_pointer` with
`axis_value120` and `axis_discrete` (smithay-client-toolkit's pointer drops value120), screens coming and going, integer and
fractional scale changes, `ViewportCommand::Close` (the viewport's next pass sees a close, as does a surface the compositor closed)
and `ViewportCommand::Focus` (an on-demand surface holds the keyboard exclusively for 150 ms). Modifiers go to egui as
`Event::ModifiersChanged` (0.37's `RawInput` has no modifiers field).

**Decisions made here** (D84 in ARCHITECTURE.md): the backdrop is `top`, zone 0, the host screen `Exclusive` while open and the other
screens `None` (their windows never activated either), `None` while it fades out; the doodle is `top`, zone 0, `OnDemand` and the
whole screen while drawing or typing and nothing at all otherwise (the strip only shows while drawing, so "the strip while not
drawing" never comes up); dims are `top`, zone 0, `None`; **the HUD is on `overlay`**, not `top` as D83 said, because a full-screen
game covers the top layer. All of these are constants next to each kind's `layer_spec` (`overlay::LAYER` / `ZONE`, `doodle::LAYER`
/ `ZONE`, `hud::LAYER`). Without Hyprland nothing listed the screens (desktop::monitors() is Hyprland only), so the host hands its
outputs to `lum_ui::window::screens()` (`set_host_screens`, used only when the system list is empty): Sway, river and KDE now get
the overlay on every screen.

**Found on the way**: on Sway the app could not start its windows at all: the hidden main window was 1 x 1 and not resizable, and
winit's smallest Wayland window is 2 x 1, so it asked for a maximum below its minimum and Sway ended the connection. It is 2 x 1 now
(no setting: a bug fix). wtype's virtual keyboard only exists once wtype runs, so on a headless Sway use `wtype -s 1000 -k Escape`
(the key otherwise goes before the seat has a keyboard).

**Tested here**: unit tests for every kind's spec (`overlay`, `doodle`, `dim`, `hud`), the latch and the request's pass
(`window`), and the host's pure parts (`lum-layer`: the fallback choice, key repeat, keysyms, clipboard shortcuts, wheel steps,
cursor shapes, margins, input region rects). On headless Sway (two screens, one at 1.5): the overlay opens as two layer surfaces and
none of them is in `swaymsg -t get_tree`, both screens drawn (the 1.5 one sharp), Esc closes it through the exclusive keyboard;
the doodle blackboard covers both screens and a click on a window below it reaches that window (Sway's seat cursor); the HUD sits
at its corner over a window. `--smoke` and the snapshots are unchanged (they draw embedded, where no host exists).

**Idle check**: `--idle-check 20` is still OVER BUDGET, the same prewarm burst as on main. Under xvfb (no host, X11):
2 painted passes, 6.5 to 6.9 wake-ups a second, 0.06 to 0.07 % CPU, 134 MB. On headless Sway with the host made (two
screens): 2 painted passes, 4.2 to 4.5 wake-ups a second, 0.17 to 0.21 % CPU, 143 MB. The host's reader thread sleeps in
`poll` and wakes egui only when the compositor sends something; with no overlay shown it owns no surface.

**Not done here, for F3.2**: the other kinds (frozen-screen pickers, notification cards, toasts, alerts, reminder pop-ups, panels
and the anchor bar, palette, cheat sheet, System Settings' Identify numbers and "Keep these display settings?"), the cleanup
(the spikes, title markers that only the fallback needs), and blur: "Frosted (blurred) background" puts a marker in a window's
title for a Hyprland window rule, which a layer surface does not have; it needs a layer rule for the namespace
`luminescent-overlay` written by lum-hypr's LUMI rules (`layerrule = blur, luminescent-overlay` and `ignorezero`), once the user's
check says blur works on a layer. Not tried on a real machine: everything. The check is under "Waiting on the user".

**Next: the fix track, checkpoint F3.2** (the rest of the overlay rework; the plan in PHASES.md, "Fix track", Opus 5.5 xhigh), then Phase 12.

### 2026-12-03, fix track F2 done: the doodle click fix, the layer-shell spike, decision D83 (overall unchanged at 81.0 %)

**The quick fix** (commit "Doodle: clicks go through the moment drawing ends"). The real cause, read in eframe 0.37: an immediate
viewport's builder is patched while it is drawn, but the `ViewportCommand`s that come out of it (the hit-test change among them)
are sent to winit after that viewport's frame was swapped, and winit's `set_cursor_hittest` sets the input region without a
commit. So the region only applied with the next frame, which with repaint-on-change might never come. `lum_ui::window::
click_through(ctx, key, through)` remembers each window's last state and asks for one more pass when it changes; the doodle
canvas, the dims and the HUD use it (the dims had their own copy of this, now gone). It is a bug fix that D26 already asked for,
so it has no setting. Tested with a headless pass that counts repaint requests.

**The spike** (D83 in ARCHITECTURE.md, the numbers in SPIKE_RESULTS.md, "Layer-shell overlay"). There is a Wayland compositor in
the container after all: Sway 1.9 runs headless (`WLR_BACKENDS=headless`, two outputs, one at scale 1.5) and `grim` takes
pictures, `wtype` types, and the spikes click by themselves through a wlr virtual pointer (`LUM_SPIKE_DRIVE=1`). Two spikes:
`--spike layer` (a standalone host) and `--spike layer-shared` (the chosen design). In both, click-through is exact the instant it
switches, typing reaches a note on either screen, fractional scaling is sharp, a show takes 44 ms the first time and 28 ms after,
and idle is 0.00 % CPU, 0.1 wake-ups a second, 0 frames. Layer surfaces are not in the window tree, so window binds have nothing to
move; Hyprland must confirm that. **The choice**: our own host on winit's Wayland connection, drawn inside eframe's own pass
through a small hook in a vendored eframe (`luminescent-rs/vendor/eframe`, `[patch.crates-io]`, every change marked
`Luminescent:` and described in `vendor/README.md`), so modules keep D19's plain `&mut` state and one set of textures. `wayapp`
was not tried (its own connection and loop, wgpu only, a second smithay-client-toolkit). No new crates: everything the spikes use
was already in Cargo.lock through eframe and winit; `cargo deny check` is clean with the vendored eframe.

**Surprises**: hiding a layer surface by attaching no buffer kills the connection on wlroots (destroy and make it again); waking
egui on `ReadEventsGuard::read`'s count repainted for ever because libwayland counts EGL's `delete_id` (use the queue's waker,
`poll_dispatch_pending`); eframe drops repaint requests for a viewport id it has no window for (forward them to the parent);
egui removes child viewports not opened with `show_viewport_*` each pass, which is why the host has to sit inside eframe rather
than run its own `run_ui` for our ids.

**Idle check**: `--idle-check 20` is still OVER BUDGET in this container: 2 painted passes and 6.9 to 8.6 wake-ups a second over three
runs, against 2 painted passes and 6.5 to 6.7 on main before F2 (63ce4af, built in a worktree with its own target dir). The same
prewarm burst as before; the spikes and the hook do nothing unless a `--spike layer*` runs, and claim no viewport otherwise.

**Not tried on a real machine**: Hyprland itself (SUPER + drag, the exclusive-keyboard pointer problem, blur by a layer rule,
Caelestia's bar, file drops) and the quick fix on Hyprland and Windows 11. The commands are in "Waiting on the user"; F3.1 can
start without them, F3 is not done until they are in.

**Next: the fix track, item F3** (overlay rework build, checkpoint F3.1 first; the plan in PHASES.md, "Fix track", Opus 5.5 xhigh), then Phase 12.

### 2026-12-03, fix track F1 done: smarter shades, Enter saves and closes, GIF speed (overall unchanged at 81.0 %)

All three parts are built, each behind a Settings toggle that is on by default. 846 tests pass; fmt, clippy -D warnings (Linux and
`x86_64-pc-windows-gnu`), `--smoke` and `cargo deny check` are clean. Existing snapshots are untouched; four new pictures were added
(`shades_dark`, `shades_light`, `settings_appearance_dark`, `settings_appearance_light`).

**Smarter shades** (Settings → Appearance → "Keep my colour in the shades"). `lum_theme::tones::lum_roles_keeping` derives the roles
in OKLCH: the hue is kept, the chroma stays at 85 % of the source's (`KEEP_CHROMA`, never lifted for greys), only the tone moves
(`shade_at_tone`), and `ensure_contrast` pushes `text_secondary`, `text_muted` and `primary_text` to at least 4.5 : 1 against the
card. The new `lum_theme::shades` module does the same for the frame, header, card hover, muted text, accent roles and `generate`
(Quick tools: Main colours, Harmony, Surprise me and so on go through it). The old path is untouched, so the Python parity fixtures
pass as they were: `ThemeStore::keep_shades` defaults to false in the library and the app sets it from the setting
(`launcher::settings_changed`). The plan blamed `palette.rs`, but the Main colours tool really uses `tones::lum_roles` (a 0.04 chroma
cap and heavy easing near black), so both paths are fixed. `crates/lum-ui/tests/shades.rs` has blue, green, red, purple, grey and
near-black backgrounds in dark and light, with numbers (hue kept, contrast) and two pictures. One honest limit: an on-primary colour
over a mid-tone accent cannot always reach 4.5 : 1, so the test accepts the best contrast that is possible there.

**Enter saves and closes** (Settings → General → "Enter saves and closes"). One function, `lum_ui::dialog::enter_saves(ctx)`: true
when Enter was pressed, the setting is on and no multi-line box has the keyboard (`TextArea` notes its focus; Ctrl+Enter still
saves there). It also uses the key up, because egui keeps key events for the whole frame. Wired into the theme editor (a quick
tool uses its colours and leaves the editor open), the colour picker dialog (Done), the perf widget editor, the cores dialog, the
automation variables dialog, the dashboard item dialog and the reminders editor. Esc is unchanged, with one fix: `cancel()` now
uses the Esc up, because the "Discard changes?" ask used to be dismissed by the same Esc that opened it. With the setting off it
is today's behaviour exactly (the colour picker's hex box still takes Enter as Done, as it always did).

**GIF speed** (Settings → Appearance → "GIF speed": Pause, 0.25x to 4x). `dashboard/gif.rs` moved to `lum_ui::gif`; `Tokens::gif_speed`
scales each frame's delay only (the 20 ms `MIN_DELAY` floor stays) and Pause shows the first frame and asks for no repaints. A picture
box can override it in its own options (stored as `gif_speed` in the box's JSON; unknown fields are kept so the Python app still
reads `dashboard.json`). **Surprise: background pictures did not animate before** (the overlay and theme backgrounds were still
images), so a GIF there now plays, at 1280 px and under the same speed. Pause gives the old still look. A byte budget keeps a long GIF
from filling memory.

**New for later sessions**: the Rust-only settings mechanism. `lum-core/src/settings/rust_only.json` holds fields and sections the
Python app does not have; `Schema::get()` merges them, `Schema::is_rust_only` tells them apart, and the fixture test strips them
before comparing with the Python dump, so the fixtures stay as the Python app made them. Use it for every new setting from now on.
`dialog::enter_saves` is the one place a new dialog asks about Enter.

**Idle check**: `--idle-check 20` is still OVER BUDGET in this container (6.5 wake-ups a second, 2 painted passes, 0.07 % CPU),
the same prewarm burst measured before F1 (7.1 earlier); nothing F1 added runs when idle. F2 touches the overlay, so start
measuring after the prewarm there.

**Not tried on a real machine**: everything visual. The check is in "Waiting on the user" (a blue and a near-black background in
the theme editor, Enter in each edit dialog, a GIF box at 0.5x, 2x and Pause).

**Next: the fix track, item F2** (overlay rework spike, layer-shell; the prompt in PHASES.md, "Fix track", Opus 5.5 xhigh), then F3 and Phase 12.

### 2026-12-02, Phase 11 at 100 %: System Settings (overall 81.0 %; 82.25 % with the open checks)

Branch `claude/quirky-hypatia-cwnmv2` (on top of "Plan: the Phase 11 branch check looks four commits back"), a cloud container
(lavapipe, MinGW).

**Where the code came from.** System Settings had already been built on 2026-11-28 on
`claude/luminescent-phase-11-settings-b2tz1j` ("System Settings: displays, brightness, ..." and its plan commit), which was never
merged, so the 2026-12-02 plan still showed Phase 11 at 75 %. This session cherry-picked that code commit (it applied cleanly on the
newer plan), reviewed it against `modules/syscontrol.py`, `core/syscontrol.py` and `tests/test_system_1_8_3.py` (every label of the
Python pages is there; `place`, `normalise`, `side_by_side`, `resize` and `config_text` match), ran every check again and carried
its plan changes over (D80 to D82, CRATES, PLATFORM_MATRIX, FEATURE_INVENTORY). The fix track's open decision moved from D80 to D83.
The old branch can be deleted once this is on main.

**Done** (D80 to D82). **`lum_perf::settings`**: the platform side of `core/syscontrol.py`, as Boost's `Tweak`s (now with `Float`,
`Text` and a `keep` flag; `Val::Float`), read all at once with `read_all(desk)`, changed one at a time with `set(desk, key, value)`
and read again with `read(desk, key)` when refused. A `Desk` says which desktop it is (Hyprland with its `Hypr`, X11, GNOME,
Windows) so tests hand in a pretend Hyprland. `displays`: the monitor model, `layout_size`, `place` (snapping), `normalise`,
`side_by_side`, `resize`, `config_text` (Python's `hl.monitor` lines for monitors.lua, an xrandr line on X11), Hyprland's
`j/monitors all` and one `hl.monitor` Lua call with the switched-on screens first, xrandr parse and arguments, Windows through
`EnumDisplaySettingsExW` / `ChangeDisplaySettingsExW` with the main screen at 0, 0. `options`: every Hyprland option of Python's
table (0 / 1 switches get numbers), the cursor (`setcursor` and gsettings), GNOME input and GTK appearance through gsettings.
`idle`: power mode, then Caelestia's shell.json (when its background layer is on screen), hypridle.conf (restarted to read it) or
GNOME; Windows' powercfg timeouts, buttons and the screen-saver login. `system`: timedatectl, nmcli, bluetoothctl, hostnamectl;
tzutil and the International registry on Windows. `brightness`: the backlight through logind's `SetBrightness` (no root) and
DDC/CI written by hand (D80: `ddc-hi` needs libudev to build and pulls in unmaintained crates) on `/dev/i2c-N` per DRM connector,
dxva2 and WMI on Windows. `night`: hyprsunset / gammastep / wlsunset kept running, the gamma ramp on Windows. `about`: This
computer with Copy all. The shared Windows registry, SPI and powercfg helpers moved to `lum_perf::winset` (Boost uses them too).
**`lum_platform::sound`**: outputs and inputs (pactl JSON; the audio endpoints and IPolicyConfig on Windows) and the speakers'
volume through `IAudioEndpointVolume`, so `control::volume` / `set_volume` and the automation Volume node now work on Windows.
**`lum_ui::system::settings`**: the module (key `syscontrol`, the three hotkeys, the actions with Power mode per profile, the tray
entries), its window and overlay page with a `View` each, Displays (the map with drag and snap, the form, Identify as a big number
per screen, Copy as config, Undo, Apply with the 15 s keep-or-revert that counts on the module's clock in every frame, whatever is
open, and goes back by itself, D81; stopping the module puts them back on the spot), Brightness & night light, Sound, Workspaces
(`lum_hypr::workspaces::layout` drawn, `apply` 450 ms after a change, `turn_off` when switched off), every options group with Back
to my Hyprland config, This computer. Keep my changes: what Hyprland forgets is saved in `syscontrol.saved` / `syscontrol.monitors`
and put back 1.5 s after start and 400 ms after Hyprland's `configreloaded`; workspace sets go back 1.8 s after start, 600 ms after a
reload and 1.2 s after a monitor comes or goes (D82: `UiModule::desktop_event`). The page scaffold moved to `system::pages` and the
option row to `system::rows` (Boost uses it too). Nothing needs root, so the helper's list is unchanged. ⓘ is not in the fonts:
This computer has ℹ; 🗂, 🕒 and 📶 became ▤, ◷ and ◉. **This session added**: the Brightness page's "no screen answers" hint
names ddcutil again (we talk DDC/CI ourselves, but `/dev/i2c-*` is root's without the udev rule ddcutil's package ships), and
`pin-project-lite` 0.2.18 was yanked upstream, so `cargo update -p pin-project-lite` (0.2.19) keeps `cargo deny` green.

Tests: `lum-perf` (+22: monitors, snapping, config lines, xrandr, hypridle and Caelestia as `tests/test_system_1_8_3.py`,
gsettings values, DDC packets and replies, EDID names, kelvin ramp, about; `tests/settings.rs` with a pretend Hyprland),
`lum-platform` (pactl devices), `lum-ui` (`tests/syssettings.rs`, 8: new display settings go back after 15 s on a made-up clock
with nobody answering, kept ones are remembered, Keep my changes after a reload and off, workspace sets after a reload, every page
draws, the side bar's characters, a picture of Displays (Dark)). `--smoke` opens System Settings and its page and applies nothing.
The full suite: 821 passed; clippy clean on Linux and `x86_64-pc-windows-gnu`; `cargo deny` ok; `--smoke` OK.

**`--idle-check 20` is OVER BUDGET in this container, and it is not this phase**: 7.1 wake-ups a second and 2 painted passes here;
main without System Settings (3af2085, built in a worktree with its own target dir) gives 6.8 and the same 2 painted passes in the
same container. The old branch measured 3.4 a second over 40 s with the same 2 passes, so it is one burst at the start of the
window (the overlay's open-and-hide and the prewarm on this slow software renderer), not a steady rate; containers before Phase 11's
75 % measured 0.7. Check it on a real desktop (`cargo run --release -p luminescent -- --idle-check 20`); if it is over there too,
start measuring after the prewarm has painted (the fix track's F2 touches the overlay anyway).

**Not tried on a real machine**: everything that changes the system (monitors, options, brightness, night light, sound devices,
the Windows volume). The check is in "Waiting on the user".

**Next: the fix track, item F1** (smarter shades, Enter saves and closes, GIF speed inside the app; the prompt in PHASES.md, "Fix
track", Sonnet 5.5 high), then F2 and F3, then Phase 12.

### 2026-12-02, plan update: the fix track and new asks for Phase 14

No code changed. Phase 11's prompt is unchanged except its branch check and its last step (the fix track's F1
comes next, before Phase 12). The user's asks of 2026-12-02 are planned: the **fix track** (F1 smarter shades, Enter saves and
closes, GIF speed in the app; F2 overlay rework spike; F3 overlay rework build) runs after Phase 11 and before
Phase 12, and **Phase 14** gains cursor per theme, cava and cmatrix colours, glow on Caelestia and GIF speed
outside the app. The overlay findings (SUPER + drag moves our windows because they are normal Hyprland windows;
doodles block clicks because winit does not commit the input region) are in the fix track's F2 section.

**Next: Phase 11, checkpoint 100 %** (System Settings in full; the prompt in PHASES.md, Opus 5.5 high). Done in the note above.

### 2026-11-28, Phase 11 at 75 %: Boost, Game mode, Alerts & rules, Startup apps and the root helper (overall 78.5 %; 79.75 % with the open checks)

Branch `claude/youthful-planck-gvwc78` (on top of "Plan: phase 11 at 50 %"), a cloud container (lavapipe, MinGW).

**Done** (D77 to D79). **The helper**: `lum-helper` is the allow-list (sysfs patterns with their values, `vm.swappiness` 0 to 200
and `vm.vfs_cache_pressure` 1 to 500, `drop-caches`, renice / taskset / kill of a PID above 1, the NVIDIA power limit and
persistence); `luminescent-helper` is a second binary of the `luminescent` package (`default-run` keeps `cargo run -p luminescent`
working), so it is built next to the app; `lum_perf::root::run` runs it through pkexec, one call (one password) per change.
**Tweaks** (`lum_perf::tweaks`, `power`): every option of `perftweaks.py` with Python's labels, help, ranges and groups, on Linux
(power modes over D-Bus, governor, energy preference, boost or Intel's no_turbo, top speed, the two sysctls, huge pages, NVIDIA
power limit and persistence (NVML reads, `nvidia-smi` only without NVML; Windows sets the limit through NVML), AMD level, Hyprland
effects, blur passes, direct scanout, VFR) and Windows (power plans, top and lowest processor speed, Game Mode, transparency,
animations, background apps, Game Bar recording, the Ultimate plan). `lum-hypr` gained `Hypr::option` / `set_option`.
**Boost page**: grouped cards (switch, list, slider that waits 600 ms), unreadable ones greyed with Python's tooltip, Clean up (free
cached memory, the thumbnail cache with its size and Empty after a confirm; Windows: Temporary files and the Ultimate plan). 🧹 is
not in the fonts, so the heading has ✧. **Game mode** (`lum_perf::game`, the page, the `game_hotkey`, the "Game mode on / off"
action and tray entry): power, effects (Hyprland or Windows), do not disturb (Caelestia, swaync, dunst, mako), free memory, close
list, lower list (put back when it stops), the HUD, start by itself when a listed game runs and stop when it closes; `game_saved`
in Python's shape, put back 3 s after a start that finds one, and at once when the module stops. **Alerts & rules**
(`lum_perf::watch`, the page): the eight alerts with Python's texts as cards (10 minutes quiet), rules once per new process, the
rule editor (name, priority, cores like `0-3`). **Startup apps** (`lum_perf::startup`, the page): the autostart folders (yours
override the system's, `OnlyShowIn`, `Hidden=` written into your own copy), the Run keys and Startup folder with
`StartupApproved` on Windows. **Processes**: End task on another user's process asks "End as administrator", and a refused
priority or cores change goes through the helper (as Python's `root_ok`). Background measuring follows `_background_needs`.
`--smoke` opens Boost and runs the helper directly to see it refuse `/etc/hostname`; it leaves Game mode alone (it would change a
real desktop). Tests: `lum-helper` (5: the allow-list, round trips, one bad write refuses all), `lum-perf` (tweaks on a made-up
/sys, the writes are all on the helper's list, Intel turbo, powercfg parsing, startup folders, clean up, alerts and their texts,
rules, game lists, cores), `lum-hypr` (options), `lum-ui/tests/system.rs` (+8: the four pages draw, Game mode keeps and puts back,
a crash leaves nothing changed, background needs, alerts as cards, rules and automatic Game mode on a real child process, pictures
of Game mode (Dark) and Alerts (Light)). The full suite: 773 passed; clippy clean on Linux and `x86_64-pc-windows-gnu`; `cargo
deny` ok; `--smoke` OK; `--idle-check 20` OK (0.7 wake-ups a second, the sampler not running).

**Not tried on a real machine**: anything that writes (the helper under pkexec, power-profiles-daemon, Hyprland options,
powercfg, the registry). The check is in "Waiting on the user".

**Started on 100 %: workspace sets' engine** (`lum_hypr::workspaces`): `config` (Python's defaults, limits and the 1.9.0 names),
`monitor_order`, `layout`, `lua_code` (Python's Lua copied as it is, with the same placeholders), `stray`, `anim_of`,
`slide_parts`, `apply` / `turn_off` / `available` against a running Hyprland, and Caelestia's `bar.workspaces.shown` (other keys
kept). `lum-hypr/tests/workspaces.rs` runs all ten of `tests/test_workspaces.py` (the same pretend Hyprland, the same scripts and
answers) plus two more inside `mlua`'s vendored Lua 5.4: 12 passed, no `lua` program needed. With them the full suite is 785 passed (fmt, both
clippy runs, `--smoke`, `--idle-check 20` at 0.7 wake-ups a second and `cargo deny` all OK). The container's disk allowance filled up
twice from build output; deleting `target/x86_64-pc-windows-gnu` and `target/debug/incremental` frees it. Nothing calls `apply` yet: the System
Settings module does that (at start, on Hyprland's `configreloaded`, and from its Workspaces page), so the user sees no change.

**Next: Phase 11, checkpoint 100 %** (System Settings in full: the module, its window and overlay page, every page, the Workspaces
page calling `lum_hypr::workspaces`; read
`modules/syscontrol.py`, `core/syscontrol.py`, `core/workspaces.py`, `tests/test_workspaces.py` and `tests/test_system_1_8_3.py`
first; reuse `lum_perf::power` for Power & sleep, `lum_perf::tweaks::Val` / `hypr_read` / `hypr_set` for the Hyprland options, the
helper for any root write (add to its allow-list, with a test), and extend `lum_platform::control` for sound devices and the
Windows volume).

### 2026-11-28, Phase 11 at 50 %: the Performance window, the HUD and the System Monitor (overall 76.0 %; 77.25 % with the open checks)

Same branch and container as the 25 % note below.

**Done** (D75, D76): `lum_ui::system`. **Performance** (`system/perf`): the window (sidebar, mini numbers, Options & HUD at
the bottom) and the same pages as the overlay's Performance page and dashboard box; the module keeps the 900-sample history
(`data::History`, Python's keys) and `performance.json` merged over Python's defaults (unknown keys kept). **Overview**: all ten
widget types with every element, ring gauges, graphs (filled / line / bars, history length, size), core bars, drives, top apps and
VRAM apps with icons, 1 to 4 columns, + Add widget (a submenu per GPU when there are several), Arrange (◀ ▶ ✕), the ⋯ / right-click
menu (edit, move, wider, narrower, duplicate, remove), double-click to edit, the widget editor (title, graphics card, sort and how
many, what it shows, graph, history, size, width, colour), Layout ▾ (columns, back to the standard widgets with a confirm).
**Processes**: grouped by app with open / close, every column, Columns ▾, sort by any heading, search (name, PID, command line,
program), Only mine, tinted cells, summary line, End task with the confirm, and the right-click menu: End task, Force quit,
Priority, CPU cores… (a dialog with every core), Always give … priority (saves a rule), Game mode (saves to the auto / lower /
close lists), Open file location, Copy command line, Copy PID. **Options & HUD**: measure interval, CPU % of an app, the HUD's
items, corner, layout, text size, background and click-through. **The HUD**: an always-on-top, click-through window in its corner.
**System Monitor** (`system/sysmon.rs`): the panel with its five rows and a minute of history, `sysmon.json` for where it is, the
page and box. Both modules ask `Perf` for numbers only while something is on screen (`Perf::wanted` in the tests says so).
`lum_platform::apps::process_icon` finds a process's icon the way the Python icon finder does. `lum_perf::Perf::offline` and
`publish` feed made-up samples to tests. `--smoke` opens the window, the HUD and the panel, waits for a real sample and draws both
pages. Tests: `lum-ui/tests/system.rs` (10: pictures of the Overview in Dark and Light, Processes, the HUD with the System Monitor,
the System Monitor in Light; sorting, grouping and searching; the editor; what is asked of the sampler; every side page; every
character in the fonts). The full suite: 744 passed, clippy clean on Linux and `x86_64-pc-windows-gnu`, `cargo deny` ok, `--smoke`
OK, `--idle-check` OK (0.8 wake-ups a second, 13 threads: no sampler thread while nothing shows numbers). Once, with the whole
workspace testing in parallel, `lum-automation`'s `a_thousand_pulses_a_second_cost_little` went over its time limit; it passes alone
and on the next full run (its code is unchanged).

**Left for 75 %**: Boost, Game mode, Alerts & rules (and applying the rules), Startup apps (they say "not in this build yet" on
their side page), the pkexec helper (ending another user's process as administrator, root tweaks), and the Game mode hotkey and
action.

**Next: Phase 11, checkpoint 75 %** (Boost, Game mode, Alerts & rules, Startup apps, the pkexec helper with its allow-list; read
`core/perftweaks.py`, `modules/performance.py`'s alerts, rules and Game mode, and `ui/performance_ui.py`'s Boost, Game, Alerts and
Startup pages first).

### 2026-11-28, Phase 11 at 25 %: the sampler (overall 73.5 %; 74.75 % with the open checks)

Branch `claude/phase-11-system-modules-eubj1f` (on top of "Plan: phase 10 done"), a cloud container (lavapipe, MinGW).

**Done** (D72 to D74): `lum-perf` is the whole of `core/perfstats.py`. `Sampler::sample(procs, proc_gpu)` gives a `Sample`: CPU
(every core, clock, temperature from the sensors, load average, cores, name), memory and swap, GPUs (NVML for NVIDIA with
`nvidia-smi` only when NVML can not be loaded; `/sys/class/drm` + hwmon + each process's DRM fdinfo for AMD and Intel; PDH
`\GPU Engine`, `\GPU Process Memory`, `\GPU Adapter Memory` and the registry's adapters on Windows), disks (rates and drives),
network, sensors (every 3 s), battery, uptime and processes (display names like `python · bot.py` and Wine programs, CPU, memory,
threads, priority, user, parent, disk, GPU, VRAM). Linux reads `/proc` by hand with reused buffers; Windows reads every process
with one `NtQuerySystemInformation` call. `lum_perf::actions`: priority, cores (read and set), end / force quit (no root yet: the
helper is checkpoint 75 %). `lum_perf::Perf` runs it on a thread only while something wants it (`want` / `lease`; the thread ends
10 s after the last demand). `lum_perf::names::matches` is the rules / Game mode matcher. The app owns a `Perf`; the automation
threshold trigger reads it through a lease, so CPU temperature, GPU load and GPU temperature work, and `lum_perf::levels` is gone.
`--smoke` checks a sample with this process in it and a threshold trigger firing on the memory reading.

**Measured** (`cargo run --release -p lum-perf --example measure -- 400 20`, this container, no GPU): 400 processes once a second,
0.55 % of one core (budget 1 %), 6.0 ms a sample on average, p95 12.6 ms. Run as root here, so every `/proc/<pid>/io` was
readable; as a normal user most are refused once and skipped. NVML's cost is not in that number (no NVIDIA card here).

**Not tried on a real machine**: Windows (the code only passes clippy for `x86_64-pc-windows-gnu`), NVML, AMD / Intel DRM files.
The commands are in the check list at the end of this file.

**Next** was checkpoint 50 %, done above.

### 2026-11-28, Phase 10 done: every node runs, and the editor (overall 69.75 %; 71 % with the open checks)

Branch `claude/phase-10-automation`, cut from `origin/main` (which already held "Plan: phase 10 at 25 %"). This session ran on the
user's own CachyOS + Hyprland machine, not a cloud container: no `apt-get`, no lavapipe, no MinGW (see below). The checks from phases 3
to 9 were left alone.

**Done and green** (fmt, clippy on Linux, the Windows clippy for `lum-platform` and `lum-perf` (see below), `cargo deny check`,
`--smoke`, `--idle-check`; the test counts are in the commit that closes the phase):
* **Checkpoint 50 %, every trigger and action wired** (D66 to D69). `lum-automation`: `work.rs` (jobs on worker threads with a way
  back into the node; `Watch` polls; `Readings`; `Level`), `Out` with a variant for everything the app does, `Reply` / `Answer`,
  `Host` readings and OS hooks with test-friendly defaults, `Engine::event`, `hotkey_nodes` / `hotkey_pressed` (the app re-registers
  on `Out::HotkeysChanged`), `buttons`, `answer`, `set_status`, `replace_vars`, `Handle` (from any thread). Triggers: At a time of day
  and On a date sleep until their minute; Hotkey; Luminescent event; Program starts / stops; File or folder changes (`notify`);
  Clipboard changes; Idle / back; thresholds (CPU, memory, battery now; temperatures and GPU "not available yet" until phase 11);
  Window focused; Internet on / off. Actions: all 30; Run command runs each line after the last on a worker (both streams together, a
  `line` pulse per line, the timeout, stop, a queue of 20, or a script in a terminal with its marker file). Only Set wallpaper says
  "not available yet" (phase 14). `lum_platform::control` (shell command per OS, terminal script, close program, focused window,
  online, volume and set volume (Linux; Windows "not available yet"), power, speech, typing), `lum_perf::levels` (CPU, memory,
  battery on Linux and Windows). The app (`launcher/automation.rs`): starts the engine with `data/automation.json`, Settings →
  Automation (safe mode pauses), the event bus; `AppHost`; every `Out` answered (cards, the warning with its sound, message / ask /
  confirm dialogs, tool actions, overlay, themes, dashboard items and boards, timers (`UiModule::start_timer`), notes
  (`show_note`), open, sounds, speech, typing (wtype, ydotool, else paste), keys, clipboard, keep awake (and `keepawake.changed`
  on the bus, which nothing emitted before), volume, power); the pause hotkey and every Hotkey trigger registered under the owner
  `automation`; settings saved follow at once; `--smoke` checks an event reaching an event trigger through the engine's thread.
* **Checkpoint 75 %, the editor** (`lum_ui::automation`, D70): the canvas (right / middle / Space + drag, the wheel with the smooth
  glide around the mouse, the dot grid, Fit), nodes as Python lays them out (header bar in the category colour, ▶, ports with labels,
  field editors for every kind with ◆ wires greying their box, status line, progress), bezier wires (dashed for values), wiring by
  dragging (out of an input picks the wire up again; dropped on open space opens the picker for nodes that fit), the picker (search,
  categories, help lines, arrows and Enter), right-click menus, selection (click, Ctrl, the box), moving on the snap grid (Python's
  round-half-to-even), rename, turn off, Delete, Esc, file and folder pickers for fields, the hotkey recorder suspending the app's keys.
* **Checkpoint 100 %**: pulses as glowing dots with a peek at their text (up to 300 at once, only with Settings → Animations →
  pulses on), nodes glowing and wires heating up, undo / redo (60 steps a workspace, typing in one field is one step), copy / paste /
  duplicate, the workspace tabs and their ▾ menu (switch, new, duplicate, rename, export and import `.lumflow`, delete), the Variables
  panel, palette rows (▶ buttons, pause) and the tray's ⚡ Automation submenu (pause, buttons, each workspace, the page).
* Tests: `lum-automation/tests/wired.rs` (24 graph traces with a fake desktop: every trigger, the shared polls only while wanted,
  dialogs answered, a stale answer dropped, commands, the terminal marker, HTTP and downloads against a local server, file copies),
  `lum-ui/tests/automation.rs` (11: wiring, picking a wire up, the picker on the grid, move / select / delete, the wheel and F, undo /
  redo, duplicate with wires, every character drawn, pulses, and the example workspace in Dark and Light), `lum-perf` levels, and the
  editor's node helpers.
* Budgets: **1 000 pulses a second**: the engine side was measured at 25 %; the UI side (`pulses_glide_along_their_wires...`) has a
  Repeat every millisecond feeding two wires (about 1 900 pulses a second) while the page draws at 60 frames a second: p95 1.4 ms,
  max 1.6 ms a frame in a debug build, up to 100 dots on screen. **Idle** (`--headless --idle-check 20`, debug): 0.01 % of a core,
  0.6 wake-ups a second, 0 frames painted, 13 threads; the engine thread sleeps while no workspace needs it.

**Left out on purpose or not done.**
* Volume on Windows, the temperature and GPU thresholds, and Set wallpaper (D69). Speech uses spd-say / espeak like Python; phase 12
  may move it to the `tts` crate.
* Not tried on a real desktop: the editor by hand, Hotkey triggers on Hyprland and Windows, typing, power, the tray submenu (see the
  check below; it does not block phase 11).
* Text in the editor gets soft when zoomed far in (D70).

**Surprising, worth knowing.**
* On a desktop session, `cargo test` must run with `HYPRLAND_INSTANCE_SIGNATURE` unset: four dashboard drag tests read the real
  Hyprland cursor. Without lavapipe (`vulkan-swrast` on Arch, `mesa-vulkan-drivers` on Debian), eight screen tool pictures differ on a
  real GPU (D71); they were not touched in this phase. The automation pictures were made on this machine's GPU; if CI's lavapipe
  disagrees, delete `lum-ui/tests/snapshots/automation_example_*.png` and make them again there.
* The Windows clippy needs `x86_64-w64-mingw32-gcc` for `ring` (rustls, through ureq) in every crate that does HTTP; without it only
  crates without ureq can be checked (`cargo clippy -p lum-platform -p lum-perf --target x86_64-pc-windows-gnu`).
* The full suite here: 683 passed; the eight screen tool pictures failed as above. The `lum-ui` themes test binary crashed once
  (SIGSEGV inside a picture test on this machine's GPU) and passed its 13 tests in six runs after; nothing in it changed in this phase.
* kittest steps a quarter of a second a frame: raise `max_double_click_delay` for double clicks, and a pulse lives two or three frames.
* A popup opened by a click sees that click in the same frame: ignore "clicked outside" on its first frame.
* egui 0.37: `Context::egui_wants_keyboard_input`, `egui::Role` (not `WidgetType`), `MouseWheel` has `source`, `Id::unique`,
  `Ui::scope_id`; layer transforms (`set_transform_layer` + `set_sublayer`) move input too.

**Next: Phase 11, checkpoint 25 %** (the lum-perf sampler on Linux and Windows inside its CPU budget). It replaces the stand-in readings
in `lum_perf::levels` and lets the threshold trigger read temperatures and GPU load.

### 2026-11-28, Phase 10 at 25 %: the automation engine (overall 63.0 %; 64.25 % with the open checks)

Branch `claude/bold-babbage-kscm6j`, started from `main` after `main` was fast-forwarded onto the Phase 9 branch (so `main`
now holds phases 3 to 9). The waiting checks from phases 3 to 9 were left alone.

**Done and green** (fmt, clippy on Linux and the Windows target, `cargo deny check`; 30 tests in lum-automation):
* **`lum-automation`** (no UI): `spec` (all 65 node types read from `fixtures/automation_nodes.json`, embedded in the build, with the
  four Windows help texts swapped in, D61), `doc` (automation.json as raw JSON, repaired in the same order as `_load` so key order
  matches; the first-start example, blank and copied workspaces, `.lumflow` import repaired straight away, D65), `text` (token
  expansion, `compare`, `hm`, `days`, `left`, Python's `%g` and `str()`, `splitlines`, `title`, `re.sub` templates through
  fancy-regex, `expanduser`), `engine` (D60, D62, D63: `Engine` with `step` / `next_deadline` on a `Clock`, `FakeClock` for tests,
  pulses delivered on the next pass through one queue, value pulls with Python's depth limit, the `max_rate` safety stop, pause
  through `Config.enabled`, status lines and progress through `info`, saved node state, variables, `run_node` with Python's
  "paused" / "switched off" cards, `edited` (a field change restarts only a trigger) and `replaced` (undo: everything restarts),
  `watch_pulses` and `take_updates` for the editor, `Host` for the clipboard and `Out` requests) and `runner` (`Automation`: one
  thread asleep until the next timer or a poke, `with` / `read` for the UI, saves 600 ms after the first change through
  `store::Writer`, D64, and once more at `shutdown`).
* Node types that run: every logic node (Wait, If, Gate, Count, Only once, Cooldown, Sequence, Take turns, Random chance, Repeat),
  every value node (Text, Number, Variable, Join text, Maths, Date / time, Clipboard text, Read a file, Replace text, Change text,
  Random number), Every…, Button, Set variable, Show and Note. The other 43 start with the status "not available yet".
* Tests: `tests/fixtures.rs` (compare, days, hm, number formatting, every expansion case, the three load cases with made-up ids
  lined up, and `sample_home/data/automation.json` saving back byte for byte), `tests/engine.rs` (14 graph traces on a fake clock:
  interval timing and progress, next-pass order, pulls, a value loop, the safety stop on a wire loop, Wait, Repeat, a count kept
  across a restart, paused and switched-off cards, edits, pulses only while watched, every logic node, every value node),
  `tests/runner.rs` (the real thread runs, wakes a watching editor, saves on the way out and picks up again) and
  `tests/throughput.rs`.
* Budget, engine side: **1 000 pulses a second** (Repeat every 1 ms through If, Show, Count and Set variable with a pull, 4 000
  deliveries) take 29 ms of work per simulated second in a debug build, the longest pass 0.5 ms. The UI side of the budget is
  measured with the editor (checkpoint 100 %).

**Left for the next checkpoints.**
* The app does not start the engine yet: nothing in `luminescent` or `lum-ui` uses `Automation`. Checkpoint 50 % starts it from the
  launcher (`data/automation.json`, Settings → Automation into `Config`, the clipboard through `lum_platform::clipboard` off the UI
  thread), answers `Out` in `launcher/tools.rs`, and wires the triggers and actions.
* `Out` only has `Notify` so far; the actions add their own variants.

**Surprising, worth knowing.**
* `jiff` 1.x calls it `ZonedDateTime`, not `Zoned`.
* Python's `setdefault("id", _id())` makes an id even when the key is there, so load fixtures can not be matched by feeding ids in
  order; `tests/fixtures.rs` lines up made-up ids instead.
* `rustup target add` must run inside `luminescent-rs/` (the pinned toolchain), or the Windows clippy finds no `core`.

**Next: Phase 10, checkpoint 50 %** (all triggers and actions wired to services and modules).

### 2026-11-27, Phase 9 built to 100 %, the two-monitor check waits on you (overall 60.75 %; 62 % with the check)

Branch `claude/luminescent-phase-9-screen-tools-s65lah`. It started at "Plan: phase 8 at 25 %" (main), so the session first
fast-forwarded it onto `origin/claude/pensive-galileo-6ms969` (phases 3 to 8 at 90 %, nothing lost, no force). **This branch holds
phases 3 to 9. Merge it into `main` (a fast-forward) before the next session starts.** The Hello tray, Looks right, Dashboard,
Settings and Daily-drivable alpha checks are still on the waiting list; nothing asked for them again.

**Done and green** (fmt, clippy on Linux and the Windows target, 626 tests under Xvfb with snapshots, `--smoke`, `cargo deny check`):
* **`lum-screen`** (new crate, no drawing): `colour` (HEX / RGB / HSL exactly as `colorsys` rounds, the nudge, `colours.json` as
  `Recent`; the sample saves back byte for byte), `frame` (a monitor's picture at real pixels, layout point to real pixel, crops,
  PNG), `loupe` (card, zoom, ringed cell, hint), `ruler` (Shift lock, W x H and distance in real pixels, the tag, what is copied),
  `snap` (the 15 spots, gaps, `usable_area`, the cycles, Windows' invisible borders), `ocr` (Tesseract languages, line joining,
  enlarging small boxes, the messages, the review size), `font` (Geist SemiBold through `ab_glyph`), and `doodle`: `Tool`,
  `Settings` (the whole section), `mark` (pen, pixel brush, highlighter, shapes, arrow, text, Clear, painted with tiny-skia),
  `canvas` (one per screen at its real scale, the stroke under way painted as it goes, dirty rectangles, undo by painting the
  marks again over a base that holds marks older than the history), `History` (one for every screen), `hold` (the hold-key rules
  as a state machine; every rule from the Python docstring has a test), `strip` (the tool strip's layout and hits) and `compose`
  (copy screen + drawing). 46 unit tests and the budget test.
* **`lum_platform::capture`**: every monitor at its real pixels through the wlr-screencopy protocol (wayland-client was already in the
  tree), `grim -o NAME -t ppm` when that fails, GDI on Windows; one thread per monitor; a `Fake` for tests. Checked against a real
  headless sway (two outputs, one at scale 2: 640x480 and 800x600 real pixels, right colours, 22 ms for both); the example
  `cargo run -p lum-platform --example grab` writes each monitor to a PNG. Also `ocr` (Tesseract through stdin, no temp file;
  `Windows.Media.Ocr` through the `windows` crate, Tesseract only when Windows has no OCR language; a real Tesseract read the test
  picture back here), `snap` (active window and its monitor's free area, float, size and move in one Lua call, back into tiling;
  Windows: foreground window, work area, restore a maximised window, invisible borders), `desktop::move_cursor`, `active_window`,
  `refocus`, `hotkeys::other_modifiers_down` and `mask_menu_key` (Windows), and `WindowPlacer::cover` (Windows puts a cover window
  exactly over its monitor in real pixels, up to three tries since a move to a monitor with another scale resizes it once more).
* **`lum_ui`**: `Screen.scale`, `window::install_capture` / `install_screens` / `screens_in` (tests put two monitors with different
  scales side by side in one window), `tools::frozen` (each screen's picture in its own window over its monitor, cover prefixes per
  tool, keys to the screen with the mouse, the time from the hotkey to the screens in the log), and the modules, in Python's order:
  **Doodle** (after Notes), **Colour Picker**, **Text Grab**, **Window Snapper**, **Screen Ruler** (after Calculator). The colour
  picker is also the colour dialog's eyedropper (`tools::colorpicker::eyedropper`, the dialog and the picker meet in the context's
  memory, so no owner needs wiring), with Recent colours in the tray (a submenu; `row:` ids run palette rows) and the palette (copy,
  accent, new theme; `Request::ThemeAccent` and `ThemeFromColour`). Text grab has the review panel (Ctrl+Enter copies). The doodle
  has every tool and setting, the strip, the circle pointer, the "N px" label, the wheel (saved quietly a second later through
  `Request::SetSetting`), the text box, blackboard, copy screen + drawing (saved to ~/Pictures/Luminescent when asked), panic, Esc,
  clear on release, start tool, the Windows Alt menu mask, and the keyboard handed back to the window that had it on Hyprland. The
  snapper's every spot is an action (palette, tray, dashboard Tools tab), the four directions cycle.
* **`UiModule`** gained `tray_menu`, `fixed_binds` (Doodle's Esc and Alt+Esc, not consuming) and `hold_setting` / `hold_event`
  (`HoldEvent::Down`, `Up`, `Interrupted`, `Refused`); the launcher registers holds first and tells a module when the key was
  refused (it then toggles, as Python does), and routes `HoldDown`, `HoldUp` and `Interrupted`.
* Tests: `crates/lum-ui/tests/frozen.rs` (3), `screen_tools.rs` (21: picker, ruler, text grab, the eyedropper), `doodle.rs` (12),
  snapper (3), capture, OCR, snap against the fake Hyprland, and `lum-screen`. Pictures in Dark and Light of the loupe, the ruler
  (crosshairs and a measure), text grab (selecting, review) and the doodle (every tool with the strip, the blackboard). `--smoke`
  opens the picker, the ruler and text grab on stand-in screens, closes them with Esc, checks the snapper's actions, and puts the
  doodle's blackboard up and takes it down with panic.
* Budgets: **doodle at 60 fps with 500 strokes**: `crates/lum-screen/tests/doodle_budget.rs` draws over 500 strokes on a 1920 x 1080
  canvas: a frame's work (painting the new piece and copying out what changed) is 11 µs mean, 15 µs p95 in a debug build, and the
  same as with no strokes (ratio 0.99). An undo paints all 500 again in 87 ms (debug), once. **Nothing polling while closed**:
  `--idle-check 20` (debug, Xvfb, llvmpipe) gives 0.08 % of a core, 7.9 wake-ups a second, 2 passes painted and 21 threads, against
  0.12 %, 11.3, 2 and 21 measured the same way at the end of phase 8: the screen tools add no thread and no wake-up while closed. The
  **picker within 150 ms of the hotkey** needs your desktop: the command is under "Waiting on the user".

**Left out on purpose or not done.**
* No `xcap` (D55). On desktops without screencopy or `grim` (KDE, GNOME on Wayland) the screen tools say they could not grab the
  screen; the portal is phase 16.
* The doodle's pointer is painted (egui can not make a cursor from a picture), so moving the mouse while drawing repaints; Python's
  pixmap cursor did not. Only while drawing is on.
* The highlighter's live preview is an egui line, which can darken where it crosses itself until the button comes up (the finished
  stroke is right).
* Panic records a Clear step, so Alt+F after panic brings the drawing back (Python's panic left the undo snapshots and the history
  half in step).
* Copy screen + drawing paints the drawings by hand everywhere but Linux, as Python did; if Windows' GDI copy already shows our
  overlay windows the drawing would show twice (see the check below).
* Not tried on a real desktop: anything with real windows, hotkeys, scaling or Windows (the check below).

**Surprising, worth knowing.**
* `Settings::get` only takes `section.key`; a whole section is `Settings::section`.
* kittest's `run()` lets time pass until nothing wants a repaint, so a 120 ms timer fires inside it; use `step()` to stay before it.
  Modifier keys for a drag are `Event::ModifiersChanged`; a key's own modifiers come with `key_press_modifiers`, and a module should
  read them from the key event (`i.modifiers` may not have them). Two harnesses in one test must not both take pictures.
* `IdTypeMap::remove_temp` needs `Default`; `remove::<T>(id)` does not. Calling `ctx.cumulative_pass_nr()` inside `ctx.data_mut`
  deadlocks.
* egui 0.37 has no `raw_scroll_delta`; wheel notches come from `Event::MouseWheel` (which has `phase` and `source` now).
* The Python label's HSL example (`hsl(246, 89%, 69%)` for #7B6CF6) is not what `colorsys` gives (`hsl(247, 88%, 69%)`); Rust
  matches `colorsys`.
* `sway` and `tesseract-ocr` install fine in this container (`apt-get install -y sway grim tesseract-ocr tesseract-ocr-eng`): headless
  sway (`WLR_BACKENDS=headless WLR_RENDERER=pixman`) is a real screencopy compositor for checks.

**Next: Phase 10, Automation** (Opus 5.5, xhigh), checkpoint 25 % (model, engine core, logic and value nodes, expansion;
fixtures pass). Phase 9's last checkpoint waits for the two-monitor check below; it does not block Phase 10.

### 2026-11-27, Phase 8 built to 100 %, the Daily-drivable alpha check waits on you (overall 56.0 %; 57 % with the check)

Branch `claude/pensive-galileo-6ms969`. It started at "Plan: phase 8 at 25 %", not at the 62 % the prompt expected, so the session
first fast-forwarded it onto `origin/ccr-a4cc2d9e-xg3o3z` (Notes and Reminders; nothing lost, no force). **This branch now holds
phases 3 to 8. Merge it into `main` (a fast-forward) before the next session starts**, or the next one finds Phase 8 at 25 % again.
The Hello tray, Looks right, Dashboard and Settings checks are still on the waiting list; nothing asked for them again.

**Done and green** (fmt, clippy on Linux and the Windows target, every test under Xvfb with snapshots, `--smoke`, `cargo deny check`):
* **Clipboard (Snippets).** `lum_core::snippets`: what a file is (`classify`: image, video, link, colour, code, text, file, from the
  extension and the first 600 characters), the folder listing (favourites row, folders by name, clips in the kept order), search
  across every folder (names and what text clips say, 200 matches), `Meta` over `.luminescent.json` (folder colours, favourites,
  order, `path_moved` after a move or rename; the sample file saves back byte for byte), moving and copying (`move_into` picks a
  free name and refuses a folder into itself), `fill_placeholders`, `save_clipboard` (files, then a picture, then text, named as
  Python names them), ages and sizes. `lum_platform::trash` (gio, trash-put or kioclient5; PowerShell on Windows) and
  `lum_platform::frame` (a video's first frame through `ffmpeg`, optional). `lum_ui::tools::snippets`: `view.rs` draws the
  breadcrumb, search (Ctrl+F, 220 ms pause), New folder / Open folder / Paste here, FAVOURITES, folder and clip cards (text, code,
  link, colour swatch, file glyph, picture) with only the rows in view; drag a card onto a folder, a folder in the breadcrumb or
  another card; right-click menus with the Python labels; hover preview after 650 ms; Backspace goes up. `mod.rs` is the module:
  the Ctrl+B pop-up (960 x 560 by default, dim behind it, closes on click, Esc or use), the "clipboard" overlay page (five columns, fewer in a
  small box), "No snippets folder yet" with Make this folder / Use another folder…, listing, thumbnails (`thumbs.rs`, EXIF turned,
  fitted to 720 x 520), copy, paste, save and Trash all on threads. Pasting waits 220 ms, Ctrl+click adds Enter at 340 ms and reopens
  the pop-up in the same folder at 450 ms. Actions "Open Snippets" and "Save the clipboard to Snippets", the hotkey and a tray entry.
  New `Request::SendKeys` and `Request::SetSetting`, answered in `launcher/tools.rs`.
* **QR code.** `lum_core::qr` (the `qrcode` crate: smallest version that fits, level M below 2 000 bytes and L above, 2 900 bytes at
  most, the Python wording for every message, an RGBA picture and an SVG writer) and `lum_ui::tools::qr`: the panel with the white code
  card, the line under it, the text box (code follows 250 ms after typing stops), From clipboard, Copy image (picture on the
  clipboard), Save as… (PNG, or SVG when the name ends in .svg), the hotkey and the "QR code of the clipboard" action. A real
  decoder (`rqrr`, dev dependency) reads the text back from the picture and from what the panel draws on screen.
* **Today, Usage, Calendar.** `lum_core::overview` (summary, timeline kinds, most used, day titles, "5m ago", the 30 day series, the
  top 25 rows) and `lum_calc::calendar` (the Atlas events and tasks in `atlas_sync.json`, repeat rules, a day's agenda with
  reminders, the month's weeks; all 12 `occurrences` cases of `atlas_cases.json` pass). `lum_ui::tools::overview` draws the three
  pages into any rect (they are not modules: the app's page closure calls `Overview::show`, so a dashboard box is the same call).
  Today: four boxes, timeline by the hour, MOST USED, ‹ ›. Usage: the 30 day bars, three columns with bars, Reset… (asks first).
  Calendar: the month with a dot on busy days, the day's agenda (Atlas events with their colour, tasks, reminders), the Atlas line,
  Sync with Atlas. In a small box each page stacks its parts.
* Tests: `crates/lum-ui/tests/snippets.rs` (20), `qr.rs` (7), `overview.rs` (22), plus 22 in `lum_core::snippets`, 9 in `qr`, 9 in
  `overview`, 7 in `lum_calc::calendar`, and the thumbnail, trash, frame and file-writing tests. Snapshots in Dark and Light of each
  panel and page, and of each page as a small box. `--smoke` now opens the Snippets and QR actions and draws the clipboard, today,
  stats and calendar pages.

* Numbers: `--idle-check 12` (debug build, Xvfb, llvmpipe; the 12 seconds include the one currency fetch 8 s after the start) gives 0.12 % of
  a core and 11.3 wake-ups a second with 2 passes painted, and 21 threads. The commit before this session, measured the same way
  in a second build, gives 0.13 %, 10.9, 2 painted and 20 threads, so the tools added here cost one thread (the Snippets file writer)
  and nothing else while closed. A longer run without the fetch is what the budget is judged on.

**Left out on purpose or not done.**
* Snippets: dragging a card out to another app (egui can not start an outgoing drag; Python handed the file over); link previews on
  cards (Python's thumbnail worker could fetch them, but the grid only ever asked for pictures and videos, so none ever showed);
  video thumbnails need `ffmpeg` (optional; Python used OpenCV); the hover preview stays inside the window (Qt's tooltip window could
  stick out of the pop-up); an animated GIF or WebP shows its first frame; a dashboard box does not remember its folder (`PageFrame`
  has no state, as with Notes); a rename onto a name that exists is refused (Python's `os.rename` replaced the file on Linux); a moved
  folder's own order list is not moved with it (as Python). The top-level order is stored under `.` as Python writes it; a file
  that has `""` there (the sample does) is read and kept under that name.
* QR: segno's SVG and PNG bytes differ from `qrcode`'s (same picture, may differ in mask or version choice; both scan). There is no
  page or box for it (Python has none).
* Today and Usage read the log when the page comes up (a scan of up to 2 MB on the UI thread, once per show) and do not refresh
  while open, as Python.
* Calendar: **Sync with Atlas opens Settings → Atlas Sync** until phase 13 (the Rust app has no Atlas module; Python's button starts
  hosting). The stored calendar is shown only while `atlas_sync.enabled` is on, as Python shows it while its module runs.
  Notifications for events about to start are phase 13.
* Not tried on a real desktop: the Ctrl+B hotkey and pasting into another app, the Wayland clipboard, Trash and Recycle Bin, the file
  dialogs, dragging with a real mouse, the dim window behind the pop-up. See "Waiting on the user".

**Surprising, worth knowing.**
* Text drawn with the painter has no accessibility node: give painted rows `widget_info` (`Role::ListItem` or `Button`) or kittest can
  not find them. `DimOverlay` in the harness paints over the panel it dims, so the pop-up snapshots set the dim to 0.
* A card below the fold can not be clicked by kittest (the test window was too short for the second row); the pop-up test clicks a
  card in the first row.
* Python's `_rel` of the top folder is `.` while the sample `.luminescent.json` has an empty name for it. Python never reads the
  sample's key; Rust reads both.
* `Counter.most_common` keeps first-seen order for ties; `top_rows` and `most_used` do too. The Python agenda sorts tasks (key 1)
  before timed events (key = milliseconds); kept.
* The `atlas_cases.json` repeat cases keep only the first 30 times of a long repeat; the test compares that prefix.
* jiff 1.0: `to_zoned_datetime` (not `to_zoned`), `ZonedDateTime`, `Date::first_of_month`, `DateTime::since((Unit::Second, other))`.
* `apt-get install` of the build packages failed until `apt-get update` ran; `cargo install cargo-deny --locked` takes a few minutes.
* The QR commit has one clippy lint inside a test (`manual_is_multiple_of`), fixed in the next commit.

**Next: Phase 9, the screen tools** (Opus 5.5, high). Before it, the Daily-drivable alpha check below (a day of use with a copied data
folder); it does not block starting Phase 9 but the 57 % milestone waits for it.

### 2026-11-27, Phase 8 at 62 %: Notes and Reminders (overall 53.2 %)

Branch `ccr-a4cc2d9e-xg3o3z`. The session first merged `origin/ccr-f1a7eeae-uxz8sm` (phases 3 to 8 at 25 %) into `main` by
fast-forward and pushed it, as asked, so `main` now has everything up to the Calculator and Timers. **This branch has Notes and
Reminders on top of that; merge it into `main` before the next session.** The Hello tray, Looks right, Dashboard and Settings
checks are still on the waiting list; nothing asked for them again.

**Done and green** (fmt, clippy on Linux and the Windows target, every test under Xvfb with snapshots, `--smoke`, `cargo deny check`):
* `lum_core::notes` (`notes.json` over raw JSON, so unknown keys and key order survive): `Notes`, `Note`, `Item`, search with
  `#tag`, `parse_tags`, `due_text` / `overdue`, Export text, the 12 second Undo trash, `Notes::order` (pinned first), `reorder`,
  sticky places read as a list or as `{x, y, w, h, screen}` and written in the shape found, `open` read as an index or an id and
  written as an index, `todo_changes` / `sync_for` (what Reminders must do when a due date changes). The sample file saves back
  byte for byte. 18 tests.
* `lum_ui::tools::notes` (`mod.rs`, `view.rs`, `markdown.rs`): the panel (list with cards, drag to reorder, Undo line, note
  text, 👁 preview, to-do rows with tick box, handle, inline edit on double click, due dates, right-click menus, progress line,
  Clear done), any number of sticky notes (own panels, note colour on the header tick, saved places), edit mode (side buttons,
  dim of the screens, anchor bar), the overlay page (list left, note right; one column under 640 px so it fits a dashboard box),
  palette rows `note:<id>`, tray entry, hotkeys, Export through the save dialog on a worker thread. `markdown.rs` parses with
  `pulldown-cmark` into a small block tree (tested) and draws headings, emphasis, strike, code, links (only http, https and
  mailto open), lists, tasks, quotes, tables, rules.
* `lum_calc::reminder`: `next_due` for every schedule type, `describe`, `new_reminder`, `parse_quick` (with `fancy-regex`,
  because Python's patterns use lookahead), the `State` engine (`prime`, `tick` with the catch-up window, snooze, "last in the
  future", `next_reminder`, `next_wake`), `Edit` / `apply_edit` / `quick_reminder`. All 150 next-due, 41 describe and 23 quick
  cases pass; `reminders_state.json` saves back byte for byte and the schedule signature equals Python's `json.dumps(sort_keys)`.
* `lum_ui::tools::reminders`: the module wakes at the moment the next reminder is due (never polls every 10 s), fires (event
  `reminder.fired`, theme switch, sound repeated every 3 s, desktop notification, pop-up), the pop-up window (card in the toasts'
  colours, rises into place at bottom anchors, runs out by itself, Snooze with the 5 to 60 minute menu, Done, ✕, stacking per
  anchor, primary or cursor screen), startup reminders once per run, palette rows `remind:quick:...`, `todo_reminder` for Notes,
  `preview_reminder`, the `⏰` status chip (`UiModule::chips`), tray entry "Reminders…".
* Settings → Reminders editor (`settings/reminders.rs`): list with Add, Duplicate, Delete; REMINDER, WHEN and HOW IT TELLS YOU
  cards; changes only the keys that were edited; Browse for the sound file; "Test this reminder now". `Env.themes` and
  `Out.preview_reminder` are new.
* App side: `Request::TodoReminder`, `ReminderEdit`, `ApplyTheme`, `SystemNotice`; edits to the list are stored through
  `save_quiet`; widget kit gets `drag_rows` (drag to reorder), `when` (date and time picker) and `AskDialog::ask_choice` /
  `ask_datetime`; `FloatingPanel` gets a back arrow, a header height and a coloured tick; `tools::edit::keep_on_screen`.
* Tests: `crates/lum-ui/tests/notes.rs` and `reminders.rs` (snapshots Dark and Light of the list, to-do, text, preview, sticky, edit
  mode, page and pop-up; typing, ticking, clearing, adding, search, delete with Undo, reminders dropped with a note, a reminder
  going off, Snooze, quick reminders, to-do reminders, theme switch), `settings.rs` (editor add, duplicate, delete, edit one key,
  test button, two pictures with the sample reminders), `--smoke` check "everyday tools".

**Left out on purpose or not done.**
* Notes: no Delete in a sticky's menu (Python has none either); the page's last open note is not kept in a dashboard box
  (`PageFrame` has no state); the page's list has no drag (Python's has none); the 👁 preview has no images; Export has no
  `.txt` filter choice beyond the dialog's two filters.
* Reminders: the pop-up does not answer Esc or Enter (it never takes the keyboard, so Qt's key handler could not either in
  practice); the date field in the editor is a text box (`YYYY-MM-DD`) and the time a text box (`HH:MM`), not Qt's calendar pop-up;
  a missed "once" reminder fires only inside the catch-up window, as before; the Settings page shows the new list after
  `QuietlySaved` only when it reloads, as the other quiet saves.
* `＋` (U+FF0B) is not in the bundled fonts, so the Python labels "＋ New note" and "＋ Add" are "+ New note" and "+ Add".
* Not tried on a real desktop: global hotkeys, sound, the pop-up windows on Hyprland and Windows, Export's file dialog, the dim and
  anchor bar of Notes' edit mode, sticky windows.

**Surprising, worth knowing.**
* `egui_kittest` panics on a glyph no font has while the app draws a box: probe suspicious characters with
  `ctx.set_missing_glyph_policy(MissingGlyphPolicy::Panic)` after two passes (fonts apply from the second one).
* `ui.scope` is no place to set `interact_size.y` for a `horizontal_wrapped` row: the row height is taken when the row starts.
* Python's `datetime.fromisoformat("2026-11-24T09:00")` and jiff's `DateTime` parse agree for every file in the fixtures; a due date
  six days away still reads as a weekday ("Mon 08:05"), seven as "01 Dec 08:05".
* `cargo deny` is not preinstalled here: `cargo install cargo-deny --locked`.

**Next: Clipboard (Snippets)** (checkpoint 75 %): `modules/snippets.py` (1 313 lines). Plan it as `lum-core` or `lum-calc`-side data
(`.luminescent.json` in the snippets folder, folder colours, favourites, order, placeholders), then `tools/snippets` (the page and
the Ctrl+B pop-up grid, thumbnails on a worker thread, breadcrumb, search across folders, "+ Save clipboard here", drag to reorder
and into folders, hover preview, paste into the app you were using through `lum_platform`). Then QR, Today, Usage, Calendar.

### 2026-11-27, Phase 8 at 25 %: lum-calc, Calculator and Timers (overall 49.5 %)

Branch `ccr-f1a7eeae-uxz8sm`. It started at `main` (phases 1 and 2), not at the phase 7 branch the prompt expected, so this
session first fast-forwarded it onto `origin/ccr-6cfe5063-2qz557` (phases 3 to 7, nothing lost, no force). **This branch
now holds phases 3 to 8 so far, and `main` has only 1 and 2. Merge it before the next session starts**, or the next
one will find Phase 3 at 0 % again. The Hello tray, Looks right, Dashboard and Settings checks are still on the waiting
list; nothing asked for them again.

**Done and green** (fmt, clippy on Linux and the Windows target, every test under Xvfb with snapshots, `--smoke`,
`cargo deny check`):
* `lum-calc` (new content): `num` (Python's int and float rules on `num-bigint`: `/` is always a decimal, `//` and `%`
  follow the divisor, whole numbers as big as they like), `eval` (hand-written lexer, Pratt-style parser with Python's
  precedence and `-2**2`, tree walk, limits `MAX_POW` 10 000 and shifts 4 096, `fact` 1 000, nesting depth 150; strings,
  lists, comparisons, attributes and other calls read fine and answer "not allowed in a sum" as Python does), `funcs`,
  `format` (`fmt`, `pin_name`), `convert` (157 units, temperatures, symbols, currency, date sums), `rates` (`ureq` into
  `currency.json`, at most once a day), `timeparse`, `book` (history, pins, panel over raw JSON, `compute` with `ans`,
  pins, conversions and dates, `reformat`, pin, rename, recalc, folders and colours), `timer` (the timer state
  machine on `Instant`, laps, restore from the wall clock, `timers.json` keeping unknown keys, `parse_entry`).
  Tests: every case of `calc_cases.json` (206 sums x both angle modes, 576 formats, 48 computes, 12 plain, pin names),
  `convert_cases.json` (106 conversions with and without rates, the unit table, 38 date sums, 9 dates),
  `timeparse_cases.json` (78 durations, 38 clocks, 16 `fmt_secs`), and `sample_home/data/calculator.json` saved back
  byte for byte. On Linux floats must match to the last digit; other systems allow 1e-13.
* `lum_ui::module`: `Services` and `Request` (what a module asks of the app), `Inbox<Cmd>` (commands from actions,
  hotkeys and worker threads), `Bind`, and on `UiModule`: `binds`, `bind_pressed`, `page_key`, `page`, `reset_page`,
  `tray_actions`, `status_lines`, `palette_entries`, `palette_live`, `run_palette`. `ModuleHost::running_refs` and
  `running_module`. The app side is `launcher/tools.rs`: hotkeys registered after start, Save and "Turn it on" (owner =
  the module key), requests answered once per pass, module rows in the palette and the tray menu, the tray tooltip made
  again every 15 s while a timer counts, pages found by key in `show_overlay` (Settings' module info is made first so the
  page can borrow the module), the overlay's chips from `status_lines`, repair resets a module's page.
* `lum_ui::tools`: `calculator` (CalcPanel as `View::show` into any rect, so the panel, the page and a dashboard box
  share it; pins in folders with colours, history grouped by day, DEC / HEX / BIN / OCT, keypad, live preview, up and
  down through the history, Ctrl+Enter, Ctrl+C on an empty box, right-click menus, the dialogs, `⋯` menu, palette sums and
  pins, "Update currency rates"), `timer` (panels with ring or bar, laps, DONE title and tone, flash, sound, `timer.finished`,
  activity lines, typing a time into the panel or the page, ⏲, edit mode with the Reset and switch buttons and the anchor
  bar, restore still running, a late finish 1.5 s after the start, the Timers page with cards), `edit` (anchor bar window,
  `snap_all`), `clip`. Widget kit: `IconShape` (Copy, Keypad, Clock, Eye drawn with the painter) and
  `IconButton::shape`; `FloatingPanel::flash`.
* Tests: `crates/lum-ui/tests/calculator.rs` and `timer.rs` (snapshots of both panels and pages in Dark and Light,
  the keypad, edit mode with the bar style; typing, keypad, Ctrl+Enter asking the overlay to close, a bad sum, the
  palette, a typed time, a refused time, restore of a running timer, a timer that ran out while closed, closing),
  `--smoke` check "calculator and timers".
* Numbers: idle with both modules on and the currency fetch off is 0.01 % CPU and 0.2 wake-ups a second (debug build,
  Xvfb); the one fetch 8 s after the start shows as extra wake-ups in a short `--idle-check`, as in Python.

**Left out on purpose or not done.**
* The panel's "DONE" and the run dot: the green dot sits with the header buttons, not after the title; the flash blinks the
  border only (the Python one restyled the whole panel the same way).
* Pins and history values past 64 bits (`fact(100)`) are written to `calculator.json` as the nearest decimal; Python wrote the
  exact whole number. They still calculate exactly while the app runs.
* `(-8)**0.5` says "no finite answer"; Python answered with a complex number the panel could not show anyway.
* Calculator pins are not draggable into folders (only the menu); the page has no fade between pages.
* The `calculator.panel` "visible" flag is saved when the panel is toggled; the tray entry is "Calculator" under Settings
  → General → Tray menu → actions.
* Not tried on a real desktop: the global hotkeys, the sound, the flash, edit mode's anchor window and focus on DONE.

**Surprising, worth knowing.**
* **The branch premise was wrong** (see the first paragraph). Check `git log` and the Overall line before building.
* `ureq` with rustls pulls in `ring` (a C compiler for the Windows clippy run: `gcc-mingw-w64-x86-64`) and `webpki-roots`,
  whose licence CDLA-Permissive-2.0 is now allowed in `deny.toml` (Mozilla's list of certificate authorities).
* Python's `round(2.5)` through the calculator's `round(x, 0)` gives `2.0`, a decimal; `fmt_secs` of a negative time uses
  floor division (`-5` is `-1h 59m`); both kept.
* egui: a single-line `TextEdit` has lost focus by the time you ask after Enter; `Ui::id` and `Id::new` are deprecated; the
  panel's Esc comes back only when no widget has the keyboard, so the timer's typing box handles Esc through the panel's
  `escape` flag.
* `UPDATE_SNAPSHOTS=1` does not rewrite a picture that is within the tolerance; delete the PNG when a layout moved a little.

**Next: Notes** (checkpoint 50 %): `modules/notes.py` (1 475 lines) is the biggest tool in the phase. Plan it as `lum-core`
or `lum-calc`-side data (`notes.json`, to-do items, tags, due dates, export, markdown), then `tools/notes` (the panel with
the 👁 preview, sticky notes that open several at once, edit mode with the anchor bar from `tools::edit` and the dim from
`widgets::DimOverlay`, drag to reorder, Undo for 12 s after deleting) and the Notes page and box. Due dates create
reminders, so leave a `Request` for that until Reminders lands. Markdown rendering: `pulldown-cmark` (CRATES.md).

### 2026-11-27, Phase 7 built to 100 % (overall 41.75 %; 43.75 % with every check in, 47 % is the phase's own end)

Branch `ccr-6cfe5063-2qz557`. It started at `main` (phases 1 and 2), so this session first merged
`claude/epic-sagan-5cj237`, which holds phases 3 to 6: **this branch now holds phases 3 to 7, and `main` has only 1
and 2. Merge it before starting phase 8.** Phase 3's Hello tray, phase 5's Looks right and phase 6's Dashboard checks
are still on the waiting list; nothing asked for them again.

**Done and green** (fmt, clippy on Linux and the Windows target, every test under Xvfb with snapshots, `--smoke`):
* `lum_ui::settings` (`SettingsUi`): the page drawn into whatever `ui.max_rect()` it is given (the overlay panel or a
  dashboard box), from `Schema`. Profile bar (switch, New profile, Rename, Delete, the settings path), sidebar with
  search (`/` focuses it), "Only matching settings" (stored as `ui.settings_search_only`), a count per section ("N found"),
  highlighted matches in labels, help texts, titles and the sidebar, pinned sections (`ui.settings_pinned`, star on hover),
  sections built lazily (normalised when first shown, the rest one per frame until all are built, then no repaints),
  rows of label and field with a hairline, the footer (Reset page, status, Undo changes, Save & Apply). Under 640 px wide
  the sidebar becomes a search box and a section list above the page; the profile bar scrolls sideways.
* A widget for every field type: hotkey recorder (`widgets::recorded_key` and `widgets::combo_of` moved into the kit, the
  dashboard item dialog and the theme editor use them; Record, click the caps, clear; keys pause through
  `Out.suspend_keys`; clash warnings from the other hotkey fields on the page, `Env.key_user` for dashboard items and
  theme keys, and the validator), text, folder and file (Browse… through the file dialog wrapper, Qt filters turned into
  extension lists), int, float, opacity slider, check box with its help beside it, colour (the phase 4 dialog, applied on
  Done), choice (as wide as its longest entry), and the custom widgets: navigation bar order (needs its own state, see
  below), Show on start, Tray menu, Backup (Export / Import through the file dialogs, a check and a question before it
  replaces anything, restore and restart), Quit everything and Restart, "Show a notification" (shows a card with the
  values on the page, saved or not: `Look::from_values`), Updates (the version only; checking and installing is phase 15).
  The Reminders list is a slot with a line of text until phase 8.
* A module's section shows its buttons while it runs and "Turn it on" while it is off (`Env.module`); a module that failed
  to start shows why.
* Save & Apply: checks hotkeys used twice (a message listing them), writes through `Settings::replace_silently`, and hands
  the app `Out.saved` with the sections that changed. `App::settings_saved` re-registers the hotkeys, makes the overlay
  config, cards and tray again, syncs run-at-login (not for a test copy), restyles, and calls the new
  `ModuleHost::apply_changed`, which restarts **only the modules whose section changed** (start and stop still follow
  `enabled`). Fields marked restart ask "Restart Luminescent now?". Profile switches, new, rename and delete work as in
  Python; unsaved changes are asked about first; a profile switch applies every section.
* The app: `launcher/settings.rs`, the "settings" page in `show_overlay`, palette entries `settings:<section>` and
  `ctl settings <section>` open on that section, `AppMsg::SettingsFile` and `AppMsg::Backup` (zip work runs on the
  tokio pool), `with_env` split into `EnvData` so the page can hold the settings mutably.
* Tests: `crates/lum-ui/tests/settings.rs` (every field of both schema dumps gets the widget `control_of` says, the Dashboard
  and Scripts fields with their help texts, save writes what Python would, undo and reset, search and only-matching, pins,
  recording and clash warnings, profiles, turn it on and module buttons, the notification and quit buttons, backup
  dialogs, the switcher list, small boxes, the page going away while recording, no repaints when settled; snapshots of
  every section in Dark and Light at 980 x 620, two tall ones with the buttons and lists, and the small box), model tests in
  `settings/model.rs`, `apply_changed` in lum-core, `--smoke` check "settings page".

**Left out on purpose or not done.**
* The hotkey field is not typed into (the Python box also takes text such as `code:123` and bare modifiers); click or Record
  only, as in the dashboard dialog and theme editor. Clash with the user's own Hyprland binds is not shown live (the
  hotkey thread owns that query; asking it from the UI thread would block); registering still refuses them with the
  Python wording.
* The section change does not fade (Python's 150 ms).
* The colour field applies on Done only (no live preview); no eyedropper request is handled from this dialog yet.
* Updates widget: version line and a disabled button (phase 15). Reminders editor: slot (phase 8). Keybind lists: phase 13.

**Surprising, worth knowing.**
* Python's `hk.normalize` writes "super" as "windows", so the first Save in Python rewrites the Snapper's default hotkeys.
  Rust does the same (parity), but decides what restarts by comparing with how the page showed the values at first, so
  that rewrite alone restarts nothing.
* The page draws into `ui.max_rect()`; the rect `sub` receives is the window in desktop coordinates (for dialogs).
* The dashboard store is borrowed mutably while its boxes draw, so the Settings page checks dashboard hotkeys against a
  map the app refreshes whenever it registers them (`App::dashboard_keys`).
* The nav-bar editor keeps pages that are switched off in their place, which the stored list cannot say, so it has its own
  state (`NavState`) that starts from the stored list.
* Sidebar entries and checkboxes need accessible names for kittest; `Checkbox::name` was added. Labels such as "Notes" and
  "Restart" occur many times on the page, so tests look up by role and label.
* This container needed `libasound2-dev pkg-config libxkbcommon-x11-0 mesa-vulkan-drivers xvfb` installed first.

### 2026-11-26, Phase 6 built to 100 %, the Dashboard check waits on you (overall 37.75 %; 43 % with all three checks)

Branch `claude/epic-sagan-5cj237`. It started at `main`, which has none of phases 3 to 5, so it was fast-forwarded onto
`origin/claude/keen-keller-1quy00` (phases 3, 4 and 5) first: **this branch holds phases 3 to 6, and `main` has only 1
and 2. Merge it (or `keen-keller` plus this) before starting phase 7.** Phase 3's Hello tray check and phase 5's Looks
right check are still on the waiting list; nothing asked for them again.

**Done and green** (fmt, clippy on Linux and the Windows target, every test under Xvfb with snapshots, `--smoke`):
* `lum_core::dashboard` (`DashboardStore`, D39): `dashboard.json` over raw JSON with typed views; every `_load` rule (layout 1
  and 2 moved over once, defaults filled, bad boards dropped, pins checked, the first start with the Tools tab and the
  File Launcher shortcuts); boards (add as empty / with Tools / copy, rename, move, delete, pins per screen); boxes (tab,
  page, picture); items (add, update, delete with group clean-up, move by drop / delta, sort, files dropped in);
  geometry saved through the background writer; `hotkey_users`. Tests: all five cases of
  `dashboard_migration_cases.json` (random ids compared as placeholders), the sample home saved back byte for byte,
  item moves, copied boards, pins, dropped files, snapping with halves to even.
* `lum_ui::dashboard` (`DashboardUi`): the page drawn once per screen from the overlay's `PageSlot` (now also carries the
  screen's name, its canvas, `to_desktop`, every screen and `chrome_bottom`). Tab boxes (accent bar, mono caps title,
  zero-padded count, chevron, fold that glides, right-edge resize), rows (badge or real icon off the UI thread, ROOT, green
  dot, hotkey hint, search highlight, tooltips as Python), page boxes (the app's page function draws them; ↗ and ✕;
  resizable from edge and corner), picture boxes (fit / fill / stretch, GIFs play, frame, corners, opacity, title bar), the
  toolbar (dashboards as pills or one menu when many, + Add, Tidy up and its menu, Undo for 12 s, Lock, search with the match
  count and Enter runs the first), selection band, Ctrl / Shift click, Ctrl+A, Delete, Esc, Ctrl+Z, tidy up in
  columns / grid / rows by position / name / size (`tidy.rs`, pure and tested), drag with snap (`round_ties_even`),
  drags of boxes and rows across screens (D41), files dropped on a box, every menu of the Python page with its labels,
  the item dialog (name, File… / Folder…, arguments, ask, working folder, admin, terminal, hotkey recorder with clash
  warning, group members) and every question (new tab, rename, heading, new dashboard, delete, remove).
* The app (`launcher/dashboard.rs`): items run (programs, files, folders, links, commands, terminal commands, actions, groups
  with `dashboard.group_delay_ms`, arguments asked in a dialog of their own), Stop, a process table checked every 1.5 s
  (D42), usage logging and `dashboard.item_run`, `dashboard.switched`, item hotkeys under owner `dashboard` for every
  board with the overlay closed, palette rows `item:<id>`, the tray's Dashboard submenu and "Edit the dashboard…", Open
  terminal here, Show in file manager, "Apps opened while the overlay is up appear on top of it" (Hyprland
  `float_on_top` / `unfloat`, `Desktop::float_foreign`), repair resets the page's state.
* Numbers (release, no GPU): dragging a box with 30 boxes and 300 items on screen takes **1.78 ms a frame** (budget 16 ms).
* Tests: `crates/lum-ui/tests/dashboard.rs` (snapshots Dark, Light, empty; drag and snap, lock, fold, double click, band
  select and Delete, tidy and undo, search and Enter, row drop between boxes, the row menu to the item dialog and a
  save, the 30 x 300 drag, and a two-screen harness: a pinned board on the second screen, a box dragged across it),
  `--smoke` check "dashboard".

**Left out on purpose or not done.**
* Animated WebP shows its first frame; GIFs play (decoded on a thread, at most 400 frames, shown by the clock, a repaint
  only at each frame's end while the box is drawn).
* A page box saves its state only once a page has state to give (`DashboardStore::set_page_state` is ready); only Themes is
  a real page so far, the rest are placeholders.
* The Tools tab is made from the registered actions, so a first start before any module exists has an empty one (Python
  lists every module's actions, running or not).
* "Add files…" takes one file (the dialog wrapper picks one); group members are reordered with ↑ ↓ buttons, not dragged;
  boxes do not fade in when they appear or a board is switched to; the Caelestia "Lock screen" button is phase 14.
* Glyphs: `⤢` has no font, the "full page" button is `↗`. SVG icons are not drawn (rows keep their badge).
* Not tried on a real desktop: dragging across real monitors (the hand-over uses Hyprland's cursor), files dropped from a
  file manager, Windows. See "Waiting on the user".

**Surprising, worth knowing.**
* The dashboard is drawn once per screen with the same state, so anything it does per frame (the pointer on the desktop,
  the record of what was drawn) is kept per frame, not per call (`begin_pass` swaps the records on a new frame number).
* Python's `round()` rounds halves to even and it matters: 228 / 8 is 28.5, so the first box goes at 224, and a box
  dropped at 140 snaps to 144.
* A drag asks for a repaint after every move, so kittest's `run` never settles during one: use `step()`. A double click needs
  `ctx.options_mut(|o| o.input_options.max_double_click_delay = 5.0)` in tests (a harness frame is a quarter of a second),
  `focus()` then `run()` before `type_text`, and rows and menu entries now have accessible names.
* `egui::WidgetType` is deprecated (`egui::Role`); the Edition 2024 `impl Iterator` rules need `+ use<'a>` on views that
  hand out iterators.

### 2026-11-26, Phase 5 built to 100 %, the Looks right check waits on you (overall 33.25 %; 37 % with both checks)

Branch `claude/keen-keller-1quy00` (phases 3, 4 and 5; main has none of them yet). The 100 % checkpoint is ticked
once your Hyprland and Windows 11 results are in (steps under "Waiting on the user"); then phase 5 is at 100 % and
overall at 34.75 % (37 % with phase 3's Hello tray check too).

**Done and green** (fmt, clippy on Linux and the Windows target, every test under Xvfb with snapshots, `--smoke`,
`cargo deny`, `--idle-check` in release under Xvfb: 0 frames painted after the overlay was opened and hidden).
* `lum_ui::toast`: Luminescent cards (position, width, the five accent styles with the glow at the top-left corner
  as in Python, how long they stay with the extra time for long text, most on screen, see-through, text size,
  icon, the error / warning accent from the title, hover keeps it, ✕ on hover, a click closes or opens a long one,
  right-click copies, the Notifications look of the theme). `AppNotifier` queues them behind the same `Notifier`
  (`general.notify_style`, `general.tray_messages`); `toast()` always goes to the desktop as well. The theme
  previews draw their card with the same `toast::paint_card`.
* `lum_ui::alert`: the warning in the middle of the screen with the mouse (levels, icons, Got it, Enter / Esc /
  Space, the count down, one per title, the Warnings look of the theme). `App::alert` is what automation and
  performance alerts will call.
* `lum_ui::dialog::DialogWindow`: a dialog over the screen with the mouse when nothing of ours is open. Quit
  everything (tray, `general.force_quit_hotkey` "quit all", the palette's "Quit Luminescent…") asks first.
  Restart and Restart in safe mode (tray, palette; "Safe mode: restart normally" in safe mode) shut down, let go of
  the lock and start again (`lum_platform::instance::relaunch`). Tray → Settings… opens the Settings page.
* Prewarm 3 s after start (D33); the whole overlay is thrown away and rebuilt if drawing it panics (D34).
* `ctl notify <title> | <text>` and `ctl alert <title> | <text>`, to try them and for scripts.
* Fixed on the way: without Hyprland no screens are listed, and the cards fell back to the 1x1 main window and
  panicked in `clamp` (min above max). Every window now falls back to `window::fallback_screen` (the main window's
  monitor size).
* Records: D33 to D38 in ARCHITECTURE.md, FEATURE_INVENTORY.md overlay lines, the Windows acrylic idea in
  NEW_FEATURES.md.

**Measured here** (release, Xvfb, llvmpipe, 1920x1080): first frame of the overlay 29 to 52 ms after asking; idle
0.01 % CPU, 0.3 wake-ups/s, 0 frames painted after it was hidden; 2 000 palette entries well under 5 ms. A real GPU
should do better; your numbers decide whether prewarm needs to keep windows alive (below).

**Left out on purpose.**
* Apps opened while the overlay is up floating above it (`ui.apps_over_overlay`, Python `_foreign_opened`): needs the
  Hyprland `openwindow` events for foreign windows; it belongs with the dashboard running items (phase 6).
* The theme crossfade on rebuild (Python lays a picture of the old look over the new one): egui restyles in one
  frame, so there is nothing to hide.
* Palette rows for dashboard items, notes, colours, pins, automations, sums and quick reminders come with their
  phases (`App::palette_entries`, `run_palette_entry`, `Palette::show`'s `extra`). Check for updates and Update now
  come with phase 15.
* Chip lines (timers, Hearing Guard, reminders, media, CPU and memory) come with their modules (`ChromeData`).
* If your open latency is over 50 ms on a real desktop: keep the overlay's windows alive and hidden between opens
  (X11 and Windows can hide a window; Wayland can not, see the phase 2 note), or open them at prewarm off screen.

### 2026-11-26, Phase 5 at 75 % (overall 33.25 %)

`lum_ui::palette` (nucleo-matcher over haystacks made once per open, the recent list in `palette.json` through a
background writer, rows like the Python delegate, ↑↓ PgUp PgDn, Tab, Enter, Esc, closes when it loses the keyboard;
results follow the typing in the same pass; 2 000 entries well under the 5 ms budget) and `lum_ui::cheatsheet`
(cards per settings section, OFF greyed, hold or toggle mode). `HotkeyManager::watch_release` reports when the
cheat sheet's keys are let go (every 50 ms on the hotkey thread, only while it is up; Hyprland that can not tell
switches it to toggle mode, as Python). The app's index: pages, module actions, themes, settings sections and the
`lum:` entries Python has, except updates (phase 15) and restart / quit (next checkpoint). Sums and quick reminders
come with phase 8 through `Palette::show`'s `extra`.

### 2026-11-26, Phase 5 at 50 % (overall 31.75 %)

`overlay/chrome.rs`: the chrome layer (`ui.chrome_items`, every kind, the default layout, ✎ edit mode with the bar,
+ Add, Reset, Done, drag on the dashboard's snap grid with Python's round-half-to-even, the right-click menu with
Freeze, Duplicate, Edit text… / Your name…, Size, Move to screen, Remove, Done editing; Esc leaves edit mode first).
The app gives it the time and date (`ChromeData`) and repaints once a minute while the overlay is up. Chip lines
(timers, Hearing Guard, reminders, media, CPU) are empty until those modules exist.

### 2026-11-26, Phase 5 at 25 % (overall 30.25 %; 31.75 % with phase 3's Hello tray check)

Branch `claude/keen-keller-1quy00`, which starts from phase 4's branch (it holds phases 3 and 4; main does not yet).
`lum_ui::overlay` is the real overlay now: `MainOverlay` (one window per screen, the cover titles, fade in and out,
the panel, `backdrop.rs`, the switcher with its sliding marker, ✕ and the hotkey hint, Ctrl+1…9, Esc, a click on
the dim around a panel page, typing on the Dashboard or Themes page asks for the palette, a page that panics is
reported for repair), `pages.rs` (the page lists, `nav_order`, placeholders). The Themes page draws in the panel;
`ThemesUi` keeps the editor and the colour dialog as windows. `ctl overlay <page>`, the "Jump to" hotkeys and
`general.settings_hotkey` open pages; the last page is remembered. `ctl status` has `overlay_open_ms`, and
`--idle-check` opens and hides the overlay before it measures (Xvfb, debug: first frame 53 ms, then 0 frames).
Snapshots `overlay_*`; the Themes and editor snapshots changed because the page is no longer in a window.

### 2026-11-26, Phase 4 at 100 % (overall 28.75 %, 31 % once phase 3's Hello tray check is confirmed)

Branch `claude/exciting-brown-fjwlud`. Phase 3's Hello tray check is still "unsure" from the user and stays under
"Waiting on the user"; nothing asks for it again.

**Done and green** (fmt, clippy on Linux and the Windows target, all tests under Xvfb, `--smoke`, `cargo deny`):
* The Themes window: `lum_ui::themes::ThemesUi` (a `FloatingPanel` holding `ThemesPage`, the shared `ColourDialog` with
  `picker.json` and `colours.json`, and the editor). The app draws it from `show_modules` and opens it with
  `ctl overlay themes` (the page switcher is phase 5). File dialogs go through `lum_platform::dialogs`, the answer
  comes back as `AppMsg::ThemeFile` into `ThemesUi::file_chosen`, notices go to the Notifier, and `Out.suspend_keys`
  suspends the hotkeys while the editor records a key. `themes::Env` carries what the window needs from the app
  (profile names, who owns a key, toast style, whether Hyprland and Caelestia are there).
* The editor (`themes/editor/`: `mod.rs` state, undo / redo, save / cancel, left and right columns; `pages.rs` General,
  Colours, When it is applied, a part's own look, desktop stubs; `preview.rs`; `tools.rs` the eight quick tools; `values.rs`
  reading and writing the raw theme). Undo / redo uses `lum_theme::history::History` (a 700 ms burst is one step; a quick
  tool is always one). Recently changed (lum scope only), favourites (`store.set_favourite`), Save keeps the recent list
  with the theme, Cancel and Esc and the ✕ ask first when something changed. The desktop pages (Caelestia colours and look,
  Glass, Window borders, Terminal) are stubs that say they come later; Caelestia ones are hidden until the module exists.
* Tests: `crates/lum-ui/tests/themes.rs` (snapshots of the page in Dark, Light and a gradient theme "Dusk"; the editor's
  General and Colours pages in the same three; a module page and a quick tool; the colour dialog solid in Light and
  gradient in Dark; behaviour: Save keeps a quick tool, Ctrl+Z takes it back, Cancel asks, a new theme is drawn by the very
  next pass). `themes::demo` (a store and window of their own) serves the tests and `--smoke`, which now walks every
  editor page, every quick tool and the colour dialog in three looks and checks `ctl overlay themes`.
* Records: D31 (rfd with xdg-portal only) and D32 (`Theme` is the raw JSON, saves through a background writer) were already
  in the decision log; nothing new to add. FEATURE_INVENTORY Themes lines ticked except the desktop ones.

**Fixed on the way.** The page asked for a repaint every frame (only when an action ran now; the kittest `run` caught it).
`＋` has no glyph in any bundled font and panics in egui's layout: use `+`. A long mono line in the colour dialog widened
the whole dialog and pushed Done off the edge (it wraps now). `FloatingPanel` is 85 % opaque by default, so panels that
sit over others (the editor, the quick tool, the colour dialog) set `opacity = 1.0`.

**Left out on purpose.**
* Font is a text box (egui has no list of the system's fonts); the theme's font family is stored but the app only has
  the bundled Geist until a later phase loads system fonts.
* The "From a picture" tool asks for a file with the system dialog; the Caelestia wallpaper shortcut is phase 14.
* The eyedropper button in the colour dialog waits for phase 9's screen picker (`ColourDialog::take_screen_request`).
* "Switching restyles within one frame" is tested as: the pass after `Tokens::install` already reads the new tokens (a
  headless pass), not as a timed measurement on a real desktop.
* Not tried on a real desktop: the editor and quick tool as separate windows (embedded rendering is what the tests see),
  key recording in the General page, the file dialogs. See "Waiting on the user".

### 2026-11-25, Phase 4 at 50 % (overall 24.75 %), stopped early because the session's usage ran out

Branch `claude/exciting-brown-fjwlud` (phase 3's branch `claude/hopeful-pascal-8kj34a` is merged into it). Phase 3's Hello tray
check: the user answered "unsure" for both Hyprland and Windows 11, so phase 3's 100 % stays unticked and the check stays
under "Waiting on the user".

**Done and green** (fmt, clippy on Linux and the Windows target, all tests, `--smoke`, `cargo deny`):
* `lum-theme`: `colour` (Rgb), `tones` (all of tones.py), `gradient`, `palette` (16 roles, presets, generate,
  colours_from_roles, per-module `Section` looks), `picker` (parse incl. colour names, HSV, contrast, partner, ideas,
  presets, recent picks in picker.json), `theme` (`Theme` wraps the raw JSON object so unknown keys survive), `store`
  (`ThemeStore` over themes.json: every `_load` migration, pack, apply and previous, folders, group order and folding,
  next / previous, from accent / colours, set_accent, reset, export / import `.lumtheme`, favourites, recent changes,
  theme hotkeys list; saves go through `lum_core::store::Writer`, a background writer, `flush()` at quit), `history`
  (undo / redo `History`, `Recent`, `note_change`).
* Tests: `tests/engine.rs` (every tones, generation, gradient, section fixture) and `tests/store.rs` (all themes
  migration cases, sample_home themes.json round trip byte for byte, `.lumtheme` Rust export equals Python's bytes, Python
  export imports like Python). New fixtures `themes_share_cases.json` and `fixtures/lumtheme/` (made by
  `themes_share_cases()` in tools/make_fixtures.py; the `.venv` builds here: `python3 -m venv .venv && .venv/bin/pip install
  PyQt6 Pillow cryptography numpy segno requests psutil pulsectl`, run with `QT_QPA_PLATFORM=offscreen`).
* App: `App.themes` (ThemeStore), `tokens()`, `restyle()` / `take_restyle()` (Shell::logic installs the new Tokens
  into egui before the pass, so a switch is one frame), tray icon follows the accent, `theme.changed` event, settings
  profile switch with the "Settings profile: X" notice, next / previous theme hotkeys (`ui.theme_cycle_hotkey`,
  `ui.theme_prev_hotkey`) and per-theme hotkeys under owner "themes", Refused notices, `ctl theme next|previous|back|<name>`,
  `status` shows the theme, smoke check "themes switch and restyle".
* `lum-ui`: `theme.rs` now builds from `lum_theme::Palette` (re-exports `Role` and `GradientKind`; Palette gained
  `font_family`, `background_image`, `image_opacity`; `Tokens::of_theme`, `Tokens::for_section(key)`); `picker.rs`
  (the colour dialog with Solid / Gradient, SV square, hue strip, old / new, hex, readability, chips, gradient bar, stop
  rows, ideas, presets, `swatch()`), `widgets/segmented.rs`, `themes/previews.rs` (overlay, panel, toast, alert and
  `paint_luminescent` mock-ups with a `Reg` of where colours are used). These compile and pass clippy but have no
  tests or snapshots yet and have never been drawn.
* `lum-platform::dialogs` (rfd 0.18 with only `xdg-portal`, no wayland / gtk): `open_file` and `save_file` on a thread,
  result by callback.

**Written but NOT compiled** (not declared in `themes/mod.rs`, so the build ignores them): `lum-ui/src/themes/page.rs`
(the Themes page: toolbar, groups with fold / drag to reorder / drop a card on a folder, cards, add tile, menus, dialogs,
file jobs) and `themes/pictures.rs` (background-thread picture textures; needs the `image` dependency already added to
lum-ui). page.rs needs a clean-up pass: remove the stray `unused`, `paint_hint`, empty `Outcome::Cancelled` branch and the
nonsense `Tokens::of(ctx).p.primary.to_hex()` check in `run` (just call `ctx.request_repaint()` after acts), then declare
both modules in `themes/mod.rs` and fix what the compiler says.

**Left for phase 4** (in order):
1. Finish and compile the Themes page; a `ThemesUi` owner in `themes/mod.rs` holding the page, a `FloatingPanel` window
   ("Themes"), the shared `ColourDialog` (files `picker.json`, `colours.json` in the data folder) and later the editor;
   it dispatches picker events to the page or editor by `PickerEvent.target`. The App shows it from `show_modules` and opens
   it with `ctl overlay themes` (the overlay has no page switcher until phase 5); file asks go to
   `lum_platform::dialogs`, answers come back as an `AppMsg` and into `page.file_chosen`; `PageOut.notify` goes to the Notifier.
2. Theme editor (75 % to 100 %): own `FloatingPanel` window (resizable, three columns: parts list, settings, live
   preview), General (name, font, key with clash check, radius, glow, background image + opacity, card icon), Colours
   (role rows with ◐ gradient button, star favourites, Recently changed card, quick tools Main colours / Harmony /
   From a picture / Surprise me / Adjust all / Follow the accent / Add variance / Light ⇄ dark with before / after, as
   `BulkDialog` in ui/colour_tools.py lines 853 to 1230), "When it is applied" (wallpaper, settings profile), PARTS
   (Notifications, Warnings on screen) and MODULES sections (accent, shades, backgrounds, text, own radius, Copy the look
   of…, Match all its colours to it, Reset this part), DESKTOP pages as stubs for phase 14, Undo / redo (Ctrl+Z, Ctrl+Shift+Z,
   Ctrl+Y) with `lum_theme::history::History` (700 ms burst = one step), Save / Cancel with "Unsaved changes" confirm, the
   recent list saved with `store.set_recent_changes` on Save. Port `ThemeDialog` in ui/themes_page.py lines 860 to 1776.
3. Snapshot tests in `crates/lum-ui/tests/snapshots.rs` style for the Themes page and the editor in Dark, Light and a custom
   gradient theme (see how the gallery does `Harness`); a picker test (gradient mode); a "switch restyles in one frame" check
   (install tokens, next headless pass already uses them).
4. Add the page, picker and editor to `--smoke` (headless, embedded viewports like `lum_ui::gallery::build_headless`).
5. Records: D31 (rfd with xdg-portal only, file dialogs on a thread) and D32 (`Theme` keeps the raw JSON object, store saves
   through a background writer, `themes.changed` / `themes.applied` are `ThemeEvent`s the app drains in `poll`) into the
   ARCHITECTURE.md decision log, FEATURE_INVENTORY.md lines for Themes, `ctl theme` in the docs, percentages, final handoff.
   `cargo deny` passed with rfd (only a duplicate thiserror warning).

**Surprising.** Python's `_load` keeps weird shapes alive (a theme without `builtin` becomes `builtin: true` through
`setdefault` from the Dark base; the file is only rewritten on first run, a migration or the pack), so the Rust port copies that.
Python's `clean_gradient` accepts string numbers and drops bad stops. `Ui::id()` is deprecated in egui 0.37 (use
`Id::unique(...)`). rfd's default `wayland` feature needs `wayland-sys` and pkg-config; turn default features off.

### 2026-11-24, Phase 3 built to 100 %, the Hello tray check waits on you (overall 20.75 %)

Everything in the phase is built, green and pushed (fmt, clippy on Linux and the Windows target, all tests,
`--smoke`, the Xvfb instance tests, `cargo deny`, `--idle-check` under Xvfb: 0 % CPU, 0.3 wake-ups/s, nothing
painted). The 100 % checkpoint is ticked only after your Hyprland and Windows 11 results (steps under "Waiting on
the user"); then the phase is at 100 % and overall at 23 %.

**Done since 75 %.** lum-platform: `terminal` (find, the command for nine Linux terminals and Windows Terminal
tabs; every `terminal_cases` command passes), `runner` (every launch rule of `core/runner.py` on both systems,
pkexec / sudo / UAC, working folder, keep open, Stop by process group or taskkill, `command_log.txt`, open a
terminal), `apps` (installed apps from `.desktop` files, real icons: freedesktop icon themes and MIME icons on
Linux, `SHGetFileInfoW` pixels on Windows; reveal in the file manager through `FileManager1` with fallbacks).
lum-ui: `overlay` (the empty backdrop on every screen: scrim at `ui.overlay_dim`, dot grid, top halo; the first
screen takes the keyboard; Esc or a click closes). The app: tray icon and menu from `general.tray_items` (Open,
Command palette as a stub, Keep awake, Reset stuck keys, Open log file, Quit everything), tooltip, tray click
toggles the overlay; the launcher's hotkeys (overlay, palette, keep awake) with the Python labels and the
"hotkey not registered" notification; keep awake; desktop notifications for module messages; `ctl overlay`
opens it; `ctl status` shows `hotkey_latency_p99_ms`; `--spike hotkeys` for the latency and stuck-key checks.

**Left out on purpose (written down so the next phases pick them up).**
* Tray → Restart and Settings, and "Quit all" (`general.force_quit_hotkey`, Ctrl+U by default) need the
  confirmation dialog and the settings page: phase 5 and 7. Quit everything in the tray quits at once for now.
* The launcher's own `.desktop` entry and icons, and autostart sync at start: phase 15 (D30), since the Python app
  writes the same files.
* Clipboard change watching: phase 8 (D30). Terminal colours on the command line: phase 14 (callers pass them).
* The Windows hook re-install watchdog from R4 is not built: the callback only forwards, so Windows has no reason
  to drop it. Add it if the Windows check ever shows hotkeys going dead.

**Surprising.**
* winit's `set_cursor_hittest` sets the Wayland input region without committing the surface, so click-through
  only takes effect with the next painted frame; the dim now repaints once after a change (D26).
* zbus 6 dropped its blocking API; ksni still uses zbus 5. Keep awake and reveal use zbus 5 inside a small tokio
  runtime on their own threads.
* rodio 0.23 renamed its types (`DeviceSinkBuilder::open_default_sink`, `Player`).
* ksni is Unlicense: one `cargo deny` exception, for that crate only. rodio needs `libasound2-dev` (CI installs it).
* A Unix path test ran on Windows CI (lum-hypr's code is built everywhere): it is now `cfg(unix)`.
* Building the Python `.venv` here for `make_fixtures.py` needs `libegl1 libgl1 libxkbcommon0 libfontconfig1
  libdbus-1-3` first; then the generator reproduces every committed fixture exactly.

### 2026-11-24, Phase 3 at 75 % (overall 20.75 %)

**Done.** lum-platform: `tray` (menu model, the sparkle drawn with tiny-skia from lum-ui's path with the 4 %
margin, tooltip cut at 127 characters; ksni on Linux, tray-icon on Windows, D30), `notify` (notify-rust),
`clipboard` (arboard with Wayland data-control: text, pictures, file lists, all three at once), `autostart`
(XDG entry with the Python quoting; the Run key with the old `UsefulScripts` clean-up), `keepawake` (logind
inhibitor over zbus 5; `SetThreadExecutionState` on its own thread), `sounds` (rodio; freedesktop chime and alarm,
Windows system sounds, custom files, stop), `system` (idle time: `GetLastInputInfo`, or the pointer standing still
through Hyprland as in Python; process names from /proc or Toolhelp). `cargo deny`: ksni is Unlicense, allowed
for that crate only. CI installs `libasound2-dev` for rodio.

**Left for 100 %.** Wire the tray, keep awake and notifications into the app (menu from `general.tray_items`,
tooltip, click toggles the overlay), the runner, terminals, desktop entries and icons, the ctl commands, the
Hello tray overlay and the user's check. Clipboard watching is phase 8 (D30).

### 2026-11-24, Phase 3 at 50 % (overall 18.5 %)

**Done.** `lum_platform::hotkeys`: `keys` (normalise, pretty with Linux and Windows names, keysym, to_hyprland,
validate; every case in `hotkey_cases.json` and the `keys.json` tables pass), `vk` (Windows key codes both ways,
punctuation from the keyboard layout on Windows), `HotkeyManager` (register, register_hold, unregister_all,
owner_of, listing, combos, set_suspended, reset_keys, send, release_modifiers, the latency counter, D29),
`hyprland` (binds, bare modifiers on release, four binds per modifier hold key, clash with your own binds,
`always` checks its modifiers, reinstall after a reload, binds lifted while suspended, the trusted 100 ms hold
check) and `windows` + `matcher` (the hook thread, the stuck-key rules, auto-repeat, hold interrupts, the check
only while a key is held, SendInput tagged so the hook skips it). lum-ui's hotkey caps use the real names. The app
owns the manager (dry until the desktop starts) and records hotkey use like the Python app.

**Not yet measured.** Hotkey latency p99 on real desktops (`HotkeyManager::latency_p99_ms`, logged at debug every
50 hotkeys) and the "kill focus mid-hold" check on Windows: both are in the Hello tray steps.

### 2026-11-24, Phase 3 at 25 % (overall 16.25 %)

**Done.** lum-hypr: `lua` (the bootstrap, binds, moves, glass, cover and root rules; byte-identical to the Python
text, checked by the new `fixtures/hypr_cases.json`), `marker` (all five), `socket::Hypr` (request, lua, repl
values, queries, clients, monitors with reserved space, cursor, key_down, send_shortcut, foreign binds, bind with
the "table lost in a reload" retry), `events` (event socket on tokio, bootstrap again on `configreloaded` before
the event is passed on, reconnect with back-off), `fifo` (mkfifo, read-write open so it never sees EOF), `sync`
(`WindowSync`: one worker thread, the settle checks, late wishes, float on top) and `fake` (a stand-in Hyprland,
feature `fake`). lum-platform: `window` (the `WindowPlacer` trait; Hyprland, Windows and no-op backends) and
`desktop::Desktop` (start, placer, events as `DesktopEvent`, shutdown). lum-ui: `window` (placer in the context,
`Screen`); the panel and the dim call the placer; dims are titled per monitor and placed by cover rules; a dim
repaints once after click-through changes (D26). The app starts the desktop before eframe and routes its events
through the mailbox. D27 (`LUMRS` table and FIFO), D28 (placing by title, cover rules).

**Left.** Checkpoints 50 to 100 %. The `.venv` for `make_fixtures.py` builds here once `libegl1 libgl1
libxkbcommon0 libfontconfig1 libdbus-1-3` are installed.

### 2026-11-24, Phase 2 gate recorded (phase 2 at 100 %, overall 14 %)

The user ran the spikes on Hyprland with a local session, which stopped at click-through: wgpu caught 22 clicks
while click-through, glow gave no valid result. The user chose to carry on. D26 keeps egui (iced shares winit,
so it would not fix this) and hands click-through to the phase 3 window placer. The other Hyprland checks and all
of Windows 11 move into the Hello tray verification. Details in SPIKE_RESULTS.md. Phases 1 and 2 are merged into
main with this note.

### 2026-11-24, Phase 2: green, Part B built, the gate waits on the spike results (overall 8.75 %)

Checkpoint 25 % is ticked. The 75 % and 100 % work (Part B) is built and ticked, but the phase stays at 25 % until
the user runs the spikes on Hyprland and Windows 11 and the 50 % gate (egui or iced, glow or wgpu) is recorded.
Part B was started while waiting, as the prompt allowed; if the gate went to iced it would be redone. Once the
results are in and egui passes, the phase is at 100 % and overall at 14 %.

**Done.**
* Green: fmt, clippy (Linux and the Windows cross-target), all tests, `--smoke`, `cargo deny` (egui's fallback
  fonts are OFL / Ubuntu Font licence: an exception for `epaint_default_fonts` only). CI green on both systems.
  `rust.yml` installs `libxkbcommon-x11-0 xvfb libegl1 libgl1-mesa-dri mesa-vulkan-drivers` on Ubuntu, runs
  `tests/instance.rs` again under Xvfb (so start, hand-over, `ctl quit` and Ctrl+C are tested inside eframe), and
  runs `--idle-check 20` without and with a window.
* Every spike runs to the end under Xvfb with glow and wgpu (numbers in SPIKE_RESULTS.md). Fixed on the way: each
  report printed twice, `overlay` and `note` never ended (a deadline nobody woke up for; a repaint asked for in
  `raw_input_hook` is dropped when the pass starts), `nofocus` panicked (below).
* `tests/instance.rs` checks a clean shutdown for `ctl quit` and for Ctrl+C, and with a display that it really
  ran inside eframe.
* lum-ui: `text` (tones, mono caps with letter spacing), `widgets/` (buttons in seven variants plus the round
  icon button, text input and area, combo, spin box, slider, opacity slider, check box, switch, colour button,
  hotkey field (look only), cards and surfaces, section headers, rules, tooltips, menu entries, list rows,
  virtualised lists, the 9-way anchor bar, the dim), `panel.rs` (FloatingPanel), `dialog.rs` (message, error,
  confirm, choose, ask text), `anim.rs` (the Animator), `paint.rs` (gradient meshes, cached glow, halo, dot grid,
  sparkle), `module.rs` (`UiModule`, `UiCx`), `gallery.rs`. Painted widgets report their role and name to
  accessibility (kittest checks it).
* `--spike gallery`; snapshots `crates/lum-ui/tests/snapshots/` (gallery and two dialogs, Dark and Light);
  `--smoke` builds the gallery headless in both themes with the panel and every dialog open.
* The app draws its modules: `App::show_modules` runs `UiModule::show` for each running module in the main
  window's pass; tokens (text size, hover, performance mode) and motion come from settings at start.

**Surprising, worth knowing.**
* **eframe paints a hidden main window from outside the event loop** (`new_events` → `check_redraw_requests`), so
  an immediate viewport first opened from that pass has no event loop to make its window with and egui panics
  ("the user callback was never called"). And a repaint of an immediate viewport is redirected to its parent. So
  the main window must stay "visible" to winit: it is now a transparent, click-through 1x1 window off screen
  (D18). On Hyprland the rule no longer sets opacity 0, so Hyprland keeps sending it frame callbacks (R20).
* **The 114 MB** was llvmpipe: 47 MB of `libLLVM` and 10 MB of `libgallium` mapped into the process. Release with
  glow: 99 MB RSS, 35 MB private; wgpu: 137 MB, 41 MB private; no window: 7 MB. `--idle-check` now names the
  adapter, prints private memory and does not fail memory on a software renderer (D24).
* **Tessellating 400 wires takes about 3 ms**; under llvmpipe the frame takes 40 ms, all of it rasterising on the
  CPU. The wires spike now prints tessellation alone, so the real desktops' numbers separate the two.
* **egui 0.37's default fonts lack ✕ ✓ ✦ and most symbols**, and egui only enables them with `default_fonts`
  (it came in through eframe before). lum-ui bundles a DejaVu subset as "Luminescent Symbols"
  (`luminescent-rs/assets/fonts`, made with fontTools from DejaVuSans.ttf: every symbol the Python UI uses plus
  the Arrows, Math, Technical, Enclosed, Box, Block, Shapes, Misc Symbols, Dingbats and Misc Arrows blocks) and
  turns on egui's monochrome emoji fonts (D20). Not covered by any free font: `＋ ⌕ ⌗ ⏯ ⏲ ⏻ ␟ ⓘ ⤢ ⧉ 🗂 🗜 🛟 🧮 🧹`.
* egui 0.37: `TextEdit::margin` is ignored once you give it a `frame`, put the margin on the frame; `ui.put`
  moves the cursor, `ui.place` does not; `WidgetType` is now `egui::Role` (accesskit); a pass's
  `textures_delta` must be applied or cleared (`lum_ui::headless_pass` does it); egui runs one extra frame after
  the last repaint request, so "quiet" means quiet on the pass after; a horizontal layout in a child of endless
  height works out NaN. `Id::unique` is deterministic (hashes its argument), despite the name.
* kittest needs every widget to have an accessible name: give inputs a hint or `.name(...)`.
* Under Xvfb there is no window manager or compositor: nothing ever has the keyboard (so `nofocus` "fails"),
  click-through and drops can not be tried, and a transparent dim draws black.
* There is no toggle switch in the Python app; `Switch` exists because the phase list asked for one.

**Left for phase 2.** The user's spike results (commands in SPIKE_RESULTS.md and under "Waiting on the user"); record them in
SPIKE_RESULTS.md, write the gate decision as D26, tick 50 %, set the phase to 100 % and overall to 14 %. If a hard
check fails on egui, say which and stop before switching. If Hyprland lags opening the dims or the panel, see R20.

### 2026-11-23, Phase 2 started (work in progress, no checkpoint ticked yet, overall 7 %)

The session ran out of room part way to the 25 % checkpoint. Everything below is committed and builds
(`cargo build -p luminescent`); fmt has run; **clippy, `cargo test --workspace`, the Windows cross-clippy and CI have
not been run on this work yet**. Do those first.

**Done (not yet verified by tests/CI).**
* Workspace deps: egui / eframe 0.37 (glow, wayland, x11, default_fonts), egui_kittest 0.37 (snapshot + wgpu).
  The binary has a `wgpu` cargo feature for the renderer comparison. `cargo deny check` not run yet.
* `lum-hypr::socket`: minimal Hyprland control socket client (request, `j/` queries, `eval` Lua, `lstr`), tested
  against a fake socket.
* `lum-platform`: `desktop` (monitors from Hyprland / EnumDisplayMonitors, window rules in a `LUMRS` Lua table so
  they never clash with the Python app's `LUMI`, hidden-root rule, cover rules per monitor, `describe_windows`,
  `has_display`, `places_windows_by_rule`), `process` (CPU via getrusage / GetProcessTimes, RSS, threads,
  context switches), and `ipc::serve` now takes a `Wake` callback so a ctl request wakes the UI.
* `lum-ui`: `fonts` (Geist / Geist Mono embedded from `assets/fonts`, one family per weight, egui fonts as symbol
  fallback) and `theme` (Dark / Light `Palette` from `core/theme.py`, `Gradient`, `mix` / `alpha`, `Tokens` with
  r / rs / rb, text scale clamped 0.8 to 1.6, tones, scrim, and `Tokens::style()` applied to egui's Style;
  `Tokens::of(ctx)` reads them back). Unit tests pass.
* Binary: `launcher.rs` no longer blocks on `select!` when there is a display. `shell.rs` runs eframe with a hidden
  1x1 transparent root; `App::logic` calls `App::poll()` (drains ctl + messages, usage flush via
  `request_repaint_after`), quitting sends `Close` to the root. `Waker` / `Mailbox` call `ctx.request_repaint()`
  from services. No display (or `--headless` / `LUMINESCENT_HEADLESS=1`), or a renderer that fails or panics,
  falls back to the old windowless loop (`run_headless`). Shutdown is idempotent.
* `--idle-check <secs>` (`idle.rs`): settles 3 s, samples the process, prints a block plus a table row, exits 1 when
  over budget (CPU >= 0.1 %, >= 1 wake-up/s, any painted frame, RSS over 100 MB).
* `--spike <name>` (`spike/`): overlay, clickthrough, nofocus, drop (windows.rs), idle, form, wires, note
  (perf.rs), `list`; `--renderer glow|wgpu`, `--secs N`. Each prints numbers and a `| ... |` row for
  SPIKE_RESULTS.md. None of them has been run yet, not even under Xvfb.

**Surprising.**
* eframe 0.37 has `App::logic` (runs on `request_repaint` even while hidden) and `App::ui(&mut Ui)`;
  viewport callbacks also get `&mut Ui`. `CentralPanel::show_inside` is deprecated (use `show(ui, ..)`).
  `Id::new` is deprecated (`Id::unique` / `IdSalt`). `DroppedFile` is a trait (`path()`, `bytes()`).
* eframe always calls `set_visible(true)` on the root after its first painted frame, so `with_visible(false)` does
  nothing; the shell sends `Visible(false)` on frame one (it runs after that show). winit can not hide windows on
  Wayland at all, so on Hyprland the root relies on the `LUMRS` rule (1x1, opacity 0, no focus). The overlay spike
  prints `describe_windows()` so the user can see whether anything of ours is on screen.
* Hiding a viewport on Wayland means destroying it, so the overlay spike times reopen (create + first frame); that
  number decides the phase 5 prewarm design.
* winit panics (not errors) when `libxkbcommon-x11.so` is missing; CI on ubuntu-22.04 needs `libxkbcommon-x11-0`
  (and `xvfb` + mesa for a windowed idle check, `mesa-vulkan-drivers` for kittest snapshots via wgpu). Add them to
  `.github/workflows/rust.yml` only.
* First Xvfb run (debug build, llvmpipe): `--idle-check 5` gave 0.01 % CPU, 0.4 wake-ups/s, 0 frames painted,
  but **114 MB RSS** (llvmpipe and a debug build inflate it). Measure a release build; if RSS stays high, compare
  wgpu and check what glow / Mesa allocate.

**Left for phase 2.** Run clippy / tests / Windows cross-clippy / deny, fix; update `instance.rs` if needed (CI has
no display, so it takes the windowless path); CI deps; give the user the spike commands and record results in
SPIKE_RESULTS.md; then Part B (widget kit, FloatingPanel, dialogs, menus, Animator, gradient and glow painters,
kittest snapshots, gallery, `--smoke` building every widget headless with a plain `egui::Context`).

### 2026-11-23, Phase 1 finished (100 %, overall 7 %)

**Done.**
* `luminescent-rs/` is a Cargo workspace with every crate from ARCHITECTURE.md (the later ones are empty), Rust
  1.97.0 pinned in `rust-toolchain.toml`, workspace lints (clippy warnings fail CI), `rustfmt.toml`,
  `clippy.toml`, `deny.toml`, and `luminescent-rs/CLAUDE.md` with the real commands.
* `.github/workflows/rust.yml`: fmt, clippy `-D warnings`, tests and `--smoke` on ubuntu-22.04 and
  windows-latest, plus `cargo deny`, only for changes under `luminescent-rs/`. `check.yml` is untouched.
* `lum-fixtures` (dev-dependency): reads fixtures, `{"int"}` / `{"float"}` numbers, hex, `{"error", "message"}`
  outcomes, placeholders, whitespace-free comparison, copying fixture folders into temp dirs.
* `lum-core`: paths, `pyjson` (Python's `json.dump` byte for byte), atomic `store`, rotating `logging` in the
  Python line format, `clock` (fake clock for tests), settings schema embedded per OS, the store with every
  `_migrate` rule and profiles, `events`, `actions`, `usage`, `backup` (export, check, restore, weekly keep 5),
  `guard` (`safely`, `Faults`, `StartGuard`, panic hook to crash.log), `module` (`Module`, `ModuleHost`).
* `lum-platform`: single-instance file lock, the ctl socket (Unix socket / named pipe), quit signals.
* `luminescent` binary: clap CLI (`--smoke`, `--bench-startup`, `--safe-mode`, `--strip-metadata` stub,
  `ctl ping|status|overlay|palette|settings|action <id>|quit`), a 2-thread tokio runtime for services, a second
  start that hands over and exits, clean shutdown (usage flushed, modules stopped, start guard cleared, socket
  removed).
* Tests: defaults on both systems, all 19 migration cases (known keys exact, unknown keys kept), the 8 profile
  steps file for file, backup members and refusals, a Python-made backup restored byte for byte, all 24 JSON
  files in `sample_home` saved back byte for byte, and the real binary driven end to end (smoke, second start,
  ctl, quit). 53 tests.
* Numbers (BASELINE.md): 17 ms start to ready (Python 276 ms), 0.00 % idle CPU, 0 wake-ups, 5 MB RSS (Python
  114 MB), 2.8 MB binary. `tools/measure_rust.sh` measures the same way as `measure_python.sh`.

**Left.** Nothing in phase 1. No module is ported yet: `modules()` in `crates/luminescent/src/launcher.rs` is the
list each later phase adds to.

**Surprising, worth knowing in later phases.**
* **Phase 0 fixes.** The repo's root `.gitignore` (`settings.json`, `data/`) had kept `sample_home/settings.json`
  and all of `sample_home/data/` out of git; `luminescent-rs/.gitignore` now re-includes them (the rule can not
  live in `fixtures/`, which the generator wipes). And `settings_defaults.json` held the Linux defaults twice,
  because `importlib.reload` hands back the same module object; the generator now reads defaults inside its loop.
  So the phase 0 note is wrong: Windows defaults differ in `automation.shell` (`cmd`) and `vault.storage_path`.
* **chrono is flagged unmaintained by RustSec**, so `cargo deny` failed; dates use `jiff` 1.0 now (D7). jiff 1.0
  renamed `Zoned` to `ZonedDateTime`; most examples online still show the 0.2 names. `zip` is at 9.x.
* **Write files with `lum_core::store::save_json(path, value, style)` and the style the Python module uses**:
  settings and profiles `Style::indented(2)`, usage `indented(1)`, many small files `Style::COMPACT`. The
  `sample_home` test shows which file uses which. Serde models must keep key order (`preserve_order` is on) and
  unknown fields.
* Python's `_migrate` raises part way through on a section that is not an object (`"ui": "not a dict"`) and keeps
  what it already changed; `settings/migrate.rs` does the same on purpose.
* Python restarts a module that tripped the fault limit on the very next settings save (its snapshot is set to
  off, so "on" counts as a change). Kept for parity; it may be worth asking the user whether that is wanted.
* Python counts every tool run twice in usage.json; Rust counts once (D14).
* The main thread runs a crossbeam `select!` loop over ctl requests, service messages and the usage flush timer.
  **Phase 2 must move that into eframe's update**: drain the same two channels each frame, and give services a
  way to call `ctx.request_repaint()` so a ctl request or a timer wakes the UI without polling.
* `clippy.toml` allows unwrap in `#[test]` functions only; integration test files under `tests/` start with
  `#![allow(clippy::unwrap_used)]` for their helpers.
* To catch Windows-only lint errors before CI: `rustup target add x86_64-pc-windows-gnu` and
  `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings` (an unused import
  behind `cfg(unix)` broke one CI run).
* Copying `sample_home` as a data folder starts in safe mode: its `starting.json` records a failed start. Delete
  that file first (the measuring script does).
* A second start waits up to 3 s for the lock before handing over, like Python's `tryLock(3000)`, so tests that
  start a second copy take a few seconds.

### 2026-11-23, Phase 0 finished (100 %, overall 2 %)

**Done.**
* `luminescent-rs/tools/make_fixtures.py` writes `luminescent-rs/fixtures/` (1.4 MB, 31 entries, every one listed
  in `fixtures/README.md` with what made it and what it pins down). Run it with the repo's `.venv`; it takes about
  4 s and two runs give no diff. It needs Qt's system libraries (`libegl1 libgl1 libxkbcommon0 libfontconfig1
  libdbus-1-3`, as in `check.yml`); `opencv-python` and `pulsectl` are not needed.
* Spec dumps: settings schema for Linux and Windows, defaults, automation nodes, events, pages, theme presets and
  the theme pack, key tables.
* Behaviour cases: calculator (sums in degrees and radians, every base and format, the panel's compute with ans,
  pins, conversions and dates), conversions, date sums, time parsing, reminders (next fire time for every schedule
  type, descriptions, quick reminders), hotkeys, tones, gradients and generated themes, automation compare and
  token expansion.
* Format cases: settings migrations and profiles step by step, themes.json, dashboard.json and automation.json
  migrations, a real vault with decoy plus a no-AAD-index vault and a pre-rewrite `.hash` vault, Atlas keys, frames
  and fingerprints plus a whole hello / records / apply conversation, shell histories, a Lua Hyprland config with
  every edit's exact result, terminal / kitty / fish / fastfetch / Windows Terminal output, backups, and
  `sample_home/` with every data file.
* `rust-rewrite-plan/BASELINE.md` with the headless numbers, plus `measure_python.sh` and `measure_python.ps1`.
* FEATURE_INVENTORY.md checked against the code, README and CHANGELOG: 11 rows and a "Widget kit" section added,
  counts corrected (269 stored settings, not about 265).
* `.gitattributes` keeps every file under `luminescent-rs/fixtures/` byte for byte (no line-ending changes on
  Windows), since vault blobs, histories and configs are compared exactly.

**Left.** Nothing in phase 0 itself. The real-machine numbers are a manual check (below); they are not needed to
start phase 1.

**Surprising, worth knowing in later phases.**
* The plan folder lived only on the branch `ccr-fc892c9d-4jloxi`, not on `main`; this phase's branch brings it
  over.
* The hidden Python app is not idle: 0.7 % of a core and about 1.2 wake-ups a second with nothing on screen. Find
  the timer before copying behaviour in phase 3 or 5.
* Start to ready headless is already 276 ms in Python (imports are lazy). The Rust budget of 250 ms is not a big
  win on its own; the gains are memory (114 MB now) and everything after start.
* Settings defaults are the same on Linux and Windows; only help texts and a few labels differ.
* Python's `_merge` drops unknown settings keys. `settings_migration_cases.json` records what Python does; the Rust
  test must compare the known keys and check separately that unknown ones survive.
* `ui/dashboard.py` crashes migrating a layout-1 file whose items list holds a non-object (a real but unlikely bug
  in the old code). The fixture leaves that case out; the Rust migration should just skip such items.
* `core/hyprbinds.py` only uses string values from Hyprland's Lua registry, so binds made in a numeric loop show
  "workspace …". The fixture pins that; improving it is a phase 16 idea, not parity.
* `tones.surprise()` depends on Python's random number generator. The fixture shows its shape; the Rust port only
  needs to match `harmony()`, which is pinned exactly.
* The Windows Terminal fragment only exists in the Windows branch of `core/terminal.py`; the generator reloads the
  module with `IS_WIN` patched to record it.
* All time-dependent fixtures use TZ=UTC and Monday 2026-11-23 14:30. Rust tests that read shell history times or
  Atlas repeat rules must run in UTC too (or convert).

## Waiting on the user

Manual checks on real desktops that a session asked for and is waiting on.

* **Phase 13, Keybinds and My keybinds (does not block Phase 14; edits go to a copy of your config, never the real one):**
  quit the Python app first. Build with `cd luminescent-rs && cargo build --release -p luminescent`, copy your config with
  `rm -rf /tmp/hyprcopy && mkdir -p /tmp/hyprcopy && cp -r ~/.config/hypr /tmp/hyprcopy/` and run
  `XDG_CONFIG_HOME=/tmp/hyprcopy LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent`. Open Keybinds with Ctrl+Alt+K. The
  list must show your Hyprland binds with what they do, Luminescent's hotkeys next to them and any clash in red; try the filters,
  the search and a header click. Edits write to `/tmp/hyprcopy/hypr`, but the reload Hyprland does afterwards reads your real
  config, which is unchanged, so after each edit look at the copy (`diff -r ~/.config/hypr /tmp/hyprcopy/hypr`) and at
  `/tmp/lumhome/data/hypr-backups` (one backup per edit) rather than at the list. Do: ✎ on a Hyprland bind (new keys), Remove…
  on another (commented out), Add to Hyprland config… (under "-- added with Luminescent"), Open in editor, and ✎ on a Luminescent
  hotkey (it changes at once). Then + New keybind: an app (Super+Alt+J, foot or kitty), a command (`notify-send hi`), a tool, a
  media shortcut (Play / pause with music playing, needs playerctl), Press keys, and one on a mouse side button with "Works while
  other keys are held" ticked (hold another key and press it). Try a combo Luminescent already uses (it says which). Then
  `LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent ctl quit`. **Windows 11**: the same without the Hyprland part
  (`$env:LUMINESCENT_HOME="$env:TEMP\lumhome"`): My keybinds with an app, a command, a tool and a media key, each pressed with
  another app focused. Say what was wrong or different from the Python app.

* **Fix track F3, every overlay window as a layer of the desktop (does not block Phase 12; F3 is done when this is in; it
  covers the F3.1 check below, so this one is enough; nothing is left on screen and nothing is written to `~/.config`):** build
  with `cd luminescent-rs && cargo build --release -p luminescent` and run `LUMINESCENT_HOME=/tmp/lumhome
  ./target/release/luminescent` on Hyprland with both monitors. In a second terminal, while each thing below is open, `hyprctl
  layers | grep -B1 -A5 luminescent` (it must be listed) and `hyprctl clients | grep -i luminescent` (only the hidden main window,
  nothing else). Open and try on each screen: the overlay; the doodle; a note panel (Alt+N); a toast (`LUMINESCENT_HOME=/tmp/lumhome
  ./target/release/luminescent ctl notify Hello "a toast"`); an alert (`... ctl alert Disk "an alert"`); a reminder pop-up (a
  reminder in a minute); the palette (`... ctl palette`), typing into it straight away without clicking, Esc closes it; the cheat
  sheet (Ctrl+Alt+/); the colour picker (Ctrl+Alt+C) and the ruler (Ctrl+Alt+R), moving the mouse to the other screen; the
  Dashboard's edit mode and its anchor bar; System Settings → Displays → Identify (the numbers, clicks go through them) and a change
  that asks "Keep these display settings?" (it shows above everything, Enter keeps). On each: SUPER + left drag and SUPER + right
  drag (nothing moves or resizes). Drag the note panel by its header and resize it by an edge (it follows the mouse exactly, on
  either screen, and is where you left it after a restart); try to drag a toast and an alert (nothing moves). Open a note panel,
  then the overlay, then the palette: which is on top? (the palette must be; say whether the panel is above or under the dim).
  Blur: Settings → Overlay & Interface → "Frosted (blurred) background" on, open the overlay (what is behind it blurs, toasts and
  panels stay sharp); `hyprctl layers` shows the backdrop as `luminescent-overlay-blur`; turn blur off (no blur on the next open).
  If blur never shows, paste the lines with `blur` from `/tmp/lumhome/data/launcher.log` and from `hyprctl
  layers`. Turn "Draw the overlay as a desktop layer" off: everything is a window again, as before.
  Then `LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent ctl quit` and `./target/release/luminescent --idle-check 20`.
  **Windows 11**: nothing changes; open the overlay, a note, a toast, the palette and the picker once and `--idle-check 20`.

* **Fix track F3.1, the overlay as layers of the desktop (does not block F3.2; F3 is not done without it; nothing is left on
  screen and nothing is written to `~/.config`):** build with `cd luminescent-rs && cargo build --release -p luminescent` and run
  `LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent` on Hyprland with both monitors. Open the overlay with its hotkey, then
  in a second terminal `hyprctl layers | grep -B2 -A6 luminescent` (one `luminescent-overlay` surface per screen) and `hyprctl
  clients | grep -i luminescent` (no overlay window). On the overlay: SUPER + left drag and SUPER + right drag (nothing moves or
  resizes), type into a note on the Dashboard and in the search box, Ctrl+C / Ctrl+V in a note, hold a letter key (it repeats), scroll
  a long list with the wheel, and see whether Caelestia's bar stays visible above the dimmed screen (it should with zone 0; say if
  you would rather the dim covered it). Doodle: draw on each screen, leave drawing mode, click a window under a doodle (it gets the
  click), SUPER + drag on the doodle (nothing moves), the text tool (type into it). The HUD (Performance → its hotkey or the palette's
  "Gaming HUD on / off"): it sits in its corner, a click on it goes through, and it shows over a full-screen game. Edit mode's dim
  (Dashboard → edit): SUPER + drag does nothing. Turn Settings → Overlay & Interface → "Draw the overlay as a desktop layer" off,
  close and open the overlay: windows again, as before. Then `LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent ctl quit`
  and `./target/release/luminescent --idle-check 20`, and once with the overlay opened and closed first. **Windows 11**: nothing
  changes; open the overlay, doodle and the HUD once to see they are as before.

* **Fix track F2, the doodle click fix and the layer-shell spike (does not block F3.1; F3 is not done without it; nothing
  here changes your desktop):** build with `cd luminescent-rs && cargo build --release -p
  luminescent`. **Hyprland, two monitors**: the spikes are gone since F3.2, so their part of this check is now the F3 check
  above (the same questions asked of the app). The quick fix: run `LUMINESCENT_HOME=/tmp/lumhome
  ./target/release/luminescent`, draw a doodle on each screen, leave drawing mode and click on a window below the doodle (it must
  get the click), then `LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent ctl quit` and `./target/release/luminescent
  --idle-check 20`. Say what you saw. **Windows 11**: only the quick fix; the same doodle check (`cargo build --release -p luminescent`, then
  `$env:LUMINESCENT_HOME="$env:TEMP\lumhome"; .\target\release\luminescent.exe`) and `--idle-check 20`.

* **Fix track F1, theme and dialog fixes (does not block F2):** build with `cd luminescent-rs && cargo build --release -p luminescent`
  and run `LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent`. Shades: Themes → edit a theme → Main colours, set
  Background to a strong blue (try #1b2a6b), then to a near-black (#0a0a0c) and a light theme with a pale green: the header, frame and
  card hover should be darker or lighter blues, not grey, and the muted text still readable. Turn "Keep my colour in the shades" off
  in Settings → Appearance to see the old greys. Enter: in the theme editor, the colour picker (click any colour swatch), a Dashboard
  item dialog, the Reminders editor and a Performance widget editor, press Enter: it saves and closes; in the theme editor press Esc
  with a change made: it still asks; in a Notes text box Enter is a new line. Turn off "Enter saves and closes" in Settings → General
  and check today's behaviour is back. GIFs: put a GIF box on the Dashboard (any GIF), then Settings → Appearance → GIF speed 0.5x,
  2x and Pause (the first frame shows, and `--idle-check` stays quiet); give one box its own speed in its options. Use a GIF as a
  theme background picture: it now plays. Windows 11: the same. Say what was wrong.

* **Phase 11, System Settings (does not block the fix track or the next phase; Apply and the options change real settings, each
  says how it goes back):** quit the Python app first. Build with `cd luminescent-rs && cargo build --release -p luminescent` and run
  `LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent`, then palette → "Display settings". **Hyprland**: the map shows your
  screens where they are; Identify shows a big number on each; drag one away and let go (it snaps back beside the other), Undo; pick
  a different refresh rate, Apply: "Keep these display settings?" counts down from 15, answer nothing and check it goes back by
  itself; do it again and press Keep them, then `hyprctl reload` and check it comes back after a moment (Keep my changes); Forget my
  display changes, then `hyprctl reload` brings your config's back. Copy as config and compare the lines with your monitors.lua.
  Windows & desktop: move Rounded corners, check `hyprctl getoption decoration:rounding`, Back to my Hyprland config puts it back.
  Brightness & night light: move a monitor's slider (DDC/CI needs `sudo modprobe i2c-dev` and access to `/dev/i2c-*`, which
  ddcutil's udev rule gives) and the laptop's; tick night light, try Evening and Candle, untick. Sound: switch the output and back.
  Workspaces: tick Use workspace sets, try Ctrl+Super+arrows, then untick (your own keys come back). This computer: Copy all. Also
  `cargo run --release -p luminescent -- --idle-check 20` (it changes nothing) and paste the result. **Windows 11**: the same with
  Apply (keep, and let it go back), Explorer & taskbar (Show file extensions), Power & sleep against `powercfg /query`, Sound (switch
  the output; the automation Volume node now works too), night light. Say what was wrong or different from the Python app.

* **Phase 11, Boost, Game mode, Alerts & rules, Startup apps (does not block the next checkpoint; these change real settings,
  each one is put back by the app or by hand as said):** build with `cd luminescent-rs && cargo build --release -p luminescent`
  (it builds `luminescent-helper` next to the app) and run with a throw-away home: `LUMINESCENT_HOME=/tmp/lumhome
  ./target/release/luminescent`. First, without root, check the helper refuses what is not on its list:
  `./target/release/luminescent-helper sysfs /etc/hostname x; echo $?` (prints `refused: ...` and 2). Then palette →
  "Performance: boost settings": every option your machine has should show with its current value (compare with
  `powerprofilesctl get`, `cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor`, `sysctl vm.swappiness`). Change Swappiness
  by one step: one password prompt, then "Swappiness: done." and `sysctl vm.swappiness` shows it; put it back the same way. Switch
  Blur off and on (no password, `hyprctl getoption decoration:blur:enabled` follows). Game mode page: tick only "Show the gaming
  HUD" and "Do not disturb", Start Game mode, check the HUD and that notifications stay quiet, Stop it (both go back). Alerts &
  rules: turn on "Watch in the background", add a rule "sleep" with Low, run `sleep 600` and check `ps -o ni -p $(pgrep -n sleep)`
  says 15. Startup apps: untick one you can spare, check `~/.config/autostart/<it>.desktop` has `Hidden=true`, tick it again.
  Processes: right-click a root process you can spare (or `sudo sleep 600`) → End task → End as administrator. **Windows 11**:
  the same pages; Boost's Power plan and Top processor speed (compare with `powercfg /query SCHEME_CURRENT
  54533251-82be-4824-96c1-47b60b740d00`), Transparency effects (Settings → Personalisation → Colours follows), Startup apps
  against Task Manager's Startup tab. Say what was wrong or different from the Python app.

* **Phase 11, the Performance window, HUD and System Monitor on a real desktop (does not block the next checkpoint):** quit the
  Python app first, build with `cd luminescent-rs && cargo build --release -p luminescent`, copy your data
  (`mkdir -p /tmp/lumhome/data && cp ~/.local/share/Luminescent/data/performance.json ~/.local/share/Luminescent/data/sysmon.json /tmp/lumhome/data/`;
  Windows: from `%LOCALAPPDATA%\Luminescent\data`) and run `LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent`. Palette:
  "Performance", then every side page; on Overview, + Add widget, Arrange, ⋯ → Edit… (change what it shows, the colour, the width),
  Layout ▾ → 2 columns; on Processes, sort by Memory, search for a program, open a group, right-click → Priority → Below normal on
  something of yours, CPU cores…, Copy command line, Open file location; End task on a throw-away program (`sleep 600` in a terminal).
  Then "Gaming HUD on / off" (it must sit in its corner over a game or a full-screen window and let clicks through), "System
  monitor". Check that icons show for your apps, that `top` shows Luminescent near 0 % when every window is closed, and say what looks
  or behaves wrong next to the Python version. Do not end system processes for this.

* **Phase 11, the sampler on real machines (does not block the next checkpoint):** nothing here changes the system. Linux
  (Hyprland, with your GPU): `cd luminescent-rs && cargo run --release -p lum-perf --example measure -- 400 20`; it starts `sleep`
  processes up to 400, samples once a second for 20 s and prints the CPU it used (budget 1 % of one core), how many GPUs it found and
  whether NVML was used. With an NVIDIA card, run `pgrep -c nvidia-smi` in another terminal while it runs (it must stay 0). Windows 11
  (PowerShell, in `luminescent-rs`): `cargo run --release -p lum-perf --example measure -- 400 20` (it uses `powershell Start-Sleep` as
  the extra processes, so it takes a while to start them). Then the automation side: with a copied data folder (see the phase 10 check)
  make a workspace with "CPU / GPU / temperature / battery" set to CPU temperature (and one to GPU load) above 0 for 0 s, wired to
  "Show a notification"; switch it on and see the status line show the number. Paste the measure output and say whether the
  temperature and GPU nodes show numbers.

* **Phase 10, automation on a real desktop (does not block phase 11):** quit the Python app first. Build with
  `cd luminescent-rs && cargo build --release -p luminescent`, copy your `data/automation.json` into a throw-away home
  (`mkdir -p /tmp/lumhome/data && cp ~/.local/share/Luminescent/data/automation.json /tmp/lumhome/data/`; Windows:
  `%LOCALAPPDATA%\Luminescent\data`), run `LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent` and open the Automation page
  (Ctrl+Shift+Space, then the page). Check: your workspaces and nodes are where they were; pan with right-drag, middle-drag and Space +
  drag; the wheel zooms around the mouse; wire two ports, drag a wire out of an input, drop one on open space (the picker shows only
  nodes that fit); type in fields, pick a file with …, record a Hotkey trigger's key and press it with the overlay closed; ▶ a Button
  and watch the pulses; Ctrl+Z / Ctrl+Y, Ctrl+C / Ctrl+V / Ctrl+D, Delete, F; the ▾ menu (new, rename, export a `.lumflow`, import it
  back); Variables; tray → ⚡ Automation (pause, a button, a workspace switch); the palette's ▶ rows. Try a Run command with a terminal,
  Type text into an editor, Ask me, Warning on screen, and Lock / sleep (ask first). Windows: the same. Say what behaves or looks
  wrong next to the Python version.

* **Phase 9, the screen tools on two monitors with different scales (blocks the 100 % checkpoint):** quit the Python app first (same
  hotkeys). Hyprland: two monitors with different scales (e.g. `hyprctl keyword monitor DP-2,preferred,auto,1.5`), `grim` installed
  as the fallback, `tesseract tesseract-data-eng` for Text Grab. Build and run with a copied data folder:
  `cd luminescent-rs && cargo build --release -p luminescent`, then
  `LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent`. On **each** monitor:
  **Colour picker** Ctrl+Alt+C: the frozen screen must cover the monitor exactly and be sharp (not blurred or offset); the loupe's
  pixels must match what is under the mouse at real pixels; arrows move 1 px, Shift+arrows 10; click copies; Esc and right-click
  cancel; move the mouse to the other monitor (no loupe left behind, keys follow). Then Settings → Themes → a colour → the
  eyedropper. Tray → Recent colours → Use as the theme's accent. **Ruler** Ctrl+Alt+R: drag 100 layout px on the scaled monitor
  (it should say 150 px there at 1.5), Shift, Ctrl+release, Enter. **Text grab** Ctrl+Alt+O over some text, with and without
  "Show the text in an editable box". **Doodle**: hold Alt (not Alt+Tab, not Alt+N) and draw on both monitors with every tool on the
  strip, right-drag to rub out, the wheel, Alt+F undo (last stroke wherever it was), Alt+X, Alt+G, Alt+C (paste the picture
  somewhere), Alt+Shift+Q, Esc while holding, the text tool (click, let go of Alt, type, Enter); check that after letting go of Alt
  the window you were in still has the keyboard and the mouse did not jump. **Snapper** with a tiled window: Super+Alt+Left three
  times, Up twice, Down, then palette "Snap window: back into the tiling layout"; on both monitors (the bar must stay clear).
  **Timing:** press the colour picker hotkey ten times (Esc between) and run
  `grep "frozen screens up" /tmp/lumhome/data/launcher.log` (budget 150 ms; paste the lines).
  **Windows 11**, two monitors at 100 % and 150 %: the same, with `$env:LUMINESCENT_HOME="$env:TEMP\lumhome"` and
  `.\target\release\luminescent.exe`, then `Select-String "frozen screens up" "$env:TEMP\lumhome\data\launcher.log"`. On Windows
  also: Alt held to draw must not open the menu bar of the app underneath when you let go; snapping a maximised window; "Snap
  window: put it back where it was"; and whether Alt+C's picture shows the drawing twice (darker highlighter) or once. Say what
  looked or behaved wrong next to the Python version.

* **Phase 8, the Daily-drivable alpha (blocks the 100 % checkpoint and the milestone):** quit the Python app first. Build with
  `cd luminescent-rs && cargo build --release -p luminescent`, copy your real data into a throw-away home
  (`mkdir /tmp/lumhome && cp ~/.local/share/Luminescent/settings.json /tmp/lumhome/ && cp -r ~/.local/share/Luminescent/data /tmp/lumhome/`;
  Windows: `%LOCALAPPDATA%\Luminescent`), run `LUMINESCENT_HOME=/tmp/lumhome ./target/release/luminescent`, and use it for a day.
  Specifically: **Clipboard:** press Ctrl+B in another app, click a text card (it should paste there) and Ctrl+click one (paste, Enter,
  pop-up back in the same folder); Paste here with text, a picture and a copied file; drag a card onto a folder and onto another
  card; right-click a card (Favourite, Rename, Show in the file manager, Delete goes to the Trash) and a folder (Colour…); search;
  rest the mouse on a picture. Open the Clipboard page in the overlay and as a dashboard box. **QR code:** set a hotkey in Settings →
  QR Code, copy a link, press it, scan it with a phone, Copy image, Save as… a PNG and an SVG. **Today, Usage, Calendar:** add them to
  the overlay's navigation bar in Settings → Overlay and look at each, also as dashboard boxes. Say what looks or behaves wrong
  next to the Python version.

* **Phase 8 so far (does not block the next tool):** on Hyprland and Windows 11 with a copied data folder, press the
  Calculator and new timer hotkeys, let a short timer finish (sound, blinking border, the panel must not take the keyboard),
  quit and start again with a timer running, and try timer edit mode's anchor bar. The user's day with the alpha comes at
  the end of the phase.
* **Phase 8, Notes and Reminders (does not block the next tool):** press the Notes hotkey (Alt+N), make a note and a to-do list,
  give a task a due date (right-click), stick a note on the screen and move it, try the edit mode hotkey (Alt+E: dim, anchor bar,
  side buttons), delete a note and press Undo, export one. In the palette type "remind me in 1m to test", wait for the pop-up
  (sound, Snooze, Done), and in Settings → Reminders add a reminder, press "Test this reminder now". Windows: do it again.

* **Phase 7 (blocks the 100 % checkpoint):** quit the Python app first. Build with
  `cd luminescent-rs && cargo build --release -p luminescent`, copy your real `settings.json` and `profiles.json` into a
  throw-away `LUMINESCENT_HOME` (`data/` for profiles) and run `./target/release/luminescent`. Open Settings (Ctrl+Alt+S) and
  check: every section opens and looks like the Python page; search "tray" (matches highlighted, counts in the sidebar,
  Only matching settings); press `/`; pin a section with the star; change a hotkey with Record (the other hotkeys must
  stop firing while it waits) and try one that is already used (warning, and Save refuses); Save & Apply and check the
  change shows at once (tray menu, dashboard snap, a hotkey); make, switch, rename and delete a profile; Export backup,
  then Import it (it should ask, then restart); Show a notification with an unsaved Notification style; make the
  overlay's panel small or put Settings in a dashboard box and check it still works. Say what looks or behaves wrong
  next to the Python version.

* **Phase 6 (blocks the 100 % checkpoint):** quit the Python app first (same hotkeys). Build with
  `cd luminescent-rs && cargo build --release -p luminescent`, copy your real `dashboard.json` into a throw-away
  `LUMINESCENT_HOME` (`data/dashboard.json`) and run `./target/release/luminescent`. Open the overlay and check on the
  Dashboard: your boxes are where they were, with real icons; drag a header (snaps to 8 px) and a right edge; click a header
  to fold; drag a box and a row onto your other monitor and back (the drop should land under the mouse); drop a file from
  the file manager on a box; Ctrl+click two headers and drag them together; drag on empty space to select, Ctrl+A,
  Delete; Tidy up and Ctrl+Z; right-click a row, then Edit… and set a hotkey; **close the overlay and press that hotkey**;
  double-click a program and a group; Lock; type in the search box; make a second dashboard and "This screen shows" on
  the other monitor; tray → Dashboard; open an app (Super+E) while the overlay is up (it should float above it) and close
  the overlay (it should tile again). Say what looked or behaved wrong next to the Python version.

* **Phase 5 (blocks the 100 % checkpoint and the Looks right milestone):** quit the Python app first (same
  hotkeys). Build with `cd luminescent-rs && cargo build --release -p luminescent`, then with a throw-away
  `LUMINESCENT_HOME` run `./target/release/luminescent`. Press Ctrl+Shift+Space ten times (open, close), then run
  `./target/release/luminescent ctl status` and paste `overlay_open_ms` and `hotkey_latency_p99_ms` (the budget is
  50 ms for both together). Then `ctl quit` and `./target/release/luminescent --idle-check 20` (it opens and hides the
  overlay first, then must paint 0 frames). Look at: the dim and dots on every screen, the switcher with its sliding
  marker, Ctrl+1…9, the Themes page in the panel, ✎ edit mode (drag the clock, right-click a chip), typing on Themes
  (opens the palette), Ctrl+Alt+Space (the palette), holding Ctrl+Alt+/ (the cheat sheet, gone when you let go),
  `luminescent ctl notify Hello | a card`, `luminescent ctl alert Hot | a warning`, tray → Quit everything (asks
  first). Say what looked or behaved wrong next to the mock-ups.

* **Phase 4 (optional, does not block phase 5):** with a throw-away `LUMINESCENT_HOME`, run the app and
  `luminescent ctl overlay themes`. Click a theme (the whole app and the tray sparkle should follow at once), drag a card
  onto a folder, right-click a card → Settings…, change a colour (the preview follows), open a colour and switch to
  Gradient, try a quick tool and Ctrl+Z, press Save, then Cancel after a change (it should ask). In General, click
  Record and press a key combination, and press Browse… for a picture. Say what looked or behaved wrong.

* **Phase 3 (the user said "unsure" for both systems on 2026-11-25; still blocks the 100 % checkpoint and the Hello tray milestone):** the Hello tray steps for Hyprland and
  Windows 11, as given in the session's final message (also below in short). Quit the Python app first: both use
  Ctrl+Shift+Space. Build with `cd luminescent-rs && cargo build --release -p luminescent`, run
  `./target/release/luminescent` with a throw-away `LUMINESCENT_HOME`, then check: the sparkle in the tray, its
  tooltip and menu; Ctrl+Shift+Space dims every monitor and Esc (or a click) closes it; a tray click toggles it;
  `luminescent ctl overlay` opens it; Keep awake shows up in `systemd-inhibit --list` (Hyprland) or
  `powercfg /requests` (Windows); after `hyprctl reload` the hotkey still works; then `--spike hotkeys` (latency
  and the F8 stuck-key check, which is the "kill focus mid-hold" test on Windows) and `--spike clickthrough
  --renderer glow` with the mouse moving (D26). Paste the output and say what you saw.

* **Phase 2 leftovers (fold into the phase 3 Hello tray check):** the open spike checks (Hyprland: overlay, no
  focus, drop, idle, form, wires, note and click-through again on glow; Windows 11: all of them) and one pass
  through `--spike gallery` on each. Commands in [SPIKE_RESULTS.md](SPIKE_RESULTS.md).

* **Phase 1 (optional, does not block phase 2):** run `luminescent-rs/tools/measure_rust.sh` on your Hyprland PC
  (it builds the release binary first) and paste the row into BASELINE.md next to the Python one. There is no
  PowerShell version yet; on Windows, `cargo run --release -p luminescent -- --bench-startup` gives the in-process
  start time.

* **Phase 0 (optional, does not block phase 1):** run the measuring scripts on your Hyprland PC and on Windows 11
  and paste the rows into the table in [BASELINE.md](BASELINE.md). The commands are in BASELINE.md under "On your
  machines". If the PowerShell one errors, paste the error instead; it could not be tested in the cloud session.
