# Feature inventory (the parity checklist)

Everything Luminescent 1.9.21 does, grouped by area, with the phase that rebuilds it and the Python file that is
the spec. Tick a box when the Rust app does it as well as the Python app. Phase 0 checks this list against the
code and adds anything missing; phase 15 goes through it line by line before 2.0 ships.

Sizes for scale (counted in phase 0): about 55 000 lines of Python, 22 modules, 27 settings sections with 269
stored settings (273 fields counting the button-only ones), 65 automation node types, 30+ data files.

Phase 0 checked every line below against the code, README.md and CHANGELOG.md (1.5 to 1.9.21) and added the rows
marked *(added in phase 0)*. The behaviour behind many rows is pinned by a fixture in `luminescent-rs/fixtures/`
(see its README).

**Phase 15's audit (2026-12-10)** went through every row again. 190 rows are ticked. The 23 open rows are built and
tested here but can only be confirmed on a real desktop: they wait on the checks listed in PROGRESS.md (mostly phase 3's
Hello tray: global hotkeys, the tray, Hyprland placement, sounds, the Windows hook; and the two-monitor check), and
each says which. Fixed during the audit: Tray → Modules was missing, the tray's Recent colours did not follow its own
tray item, a turned-off module's page did not use Python's wording and Clipboard had no "Turn it on", and
Luminescent's own launcher entry and icons were never written. Written up as a gap on purpose: a build from source
opens the release page instead of running `git pull` (row "Update check once a day").

## Base app (phases 1, 3, 15)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [ ] | One process, one keyboard hook, everything a hotkey away *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 1, 3 | `Launcher.py` |
| [x] | Data folder rules: `~/.local/share/Luminescent`, `%LOCALAPPDATA%\Luminescent`, `LUMINESCENT_HOME` override | 1 | `core/__init__.py` |
| [x] | Atomic JSON writes; unreadable files kept as `.bad` | 1 | `core/__init__.py` |
| [x] | Rotating log in `data/launcher.log`, crash log | 1 | `Launcher.py` |
| [x] | Single instance | 1 | `Launcher.py` |
| [x] | Module registry; a module that fails to load or start does not stop the rest (toast lists failures) *(phase 15 audit: modules are built in, so none can fail to load; a module whose start fails is reported and the rest start)* | 1 | `modules/__init__.py`, `core/module.py` |
| [x] | A module with 6 errors in a minute is switched off for the session; Tray → Modules turns it back on *(phase 15 audit: Tray → Modules is built, with Enabled, the hotkeys and Settings… per module)* | 1 | `core/guard.py` |
| [x] | Safe mode after two starts that did not get going; "Restart in safe mode"; "Safe mode: restart normally" | 1 | `core/guard.py` |
| [x] | Restart always restarts, even when a part is broken | 1 | `Launcher.py` |
| [x] | Event bus (started, overlay opened / closed, theme changed, dashboard switched, item ran, timer finished, reminder fired, over the limit, clipboard changed, keep awake changed) | 1 | `core/events.py` |
| [x] | Usage stats (`usage.json`) and today's activity log (`activity.jsonl`) | 1 | `core/usage.py` |
| [x] | Export / import backup zip; weekly automatic backup keeping the last 5; vault never included | 1, 7 | `core/backup.py` |
| [x] | Old files are migrated on load: settings (nav bar, panel placement, animations, tray items, show on start), themes.json (first run from the old Appearance section, pre-redesign built-ins, theme pack), dashboard layouts 1 and 2, automation defaults *(added in phase 0)* | 1, 4, 6, 10 | `core/settings.py`, `core/themes.py`, `ui/dashboard.py`, `core/automation.py` |
| [x] | First start of a downloaded build copies settings and data from the source folder it was built from *(added in phase 0)* *(phase 15 audit: replaced, as DATA_AND_MIGRATION.md plans: a fresh data folder is offered "Bring your setup over?", which copies settings and data from a folder you pick (`lum_core::migrate::copy_from_source`) after backing up what is there; the first start of 2.0 also zips the whole 1.9 setup into `data/backups/before-2.0-<date>.zip`)* | 15 | `core/__init__.py` (`_first_frozen_run`) |
| [x] | `--smoke` self-test; `--strip-metadata <paths>` *(phase 13: settings read straight from settings.json, the copies and a notification, exit 1 when a file failed)* | 1, 13 | `Launcher.py` |
| [ ] | Tray icon: the sparkle in the accent colour; click opens the overlay; menu editable (Settings → General → Tray menu) *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3, 7 | `Launcher.py` |
| [x] | Tray tooltip shows running timers (ticks only while a timer runs) | 3, 8 | `Launcher.py` |
| [ ] | Run at login (autostart entry / Run key) *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/autostart*.py` |
| [ ] | Keep awake (tray, palette, hotkey) *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/keepawake.py` |
| [ ] | Reset stuck keys (tray; also automatic) *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/hotkeys*.py` |
| [ ] | Quit everything hotkey with confirm *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3, 7 | `Launcher.py` |
| [x] | Update check once a day; Tray → Update now (download + swap + restart, or `git pull` from source); "what is new" after restart *(phase 15 audit: `lum-update`; Settings → General → Updates lists every release with Update, Reinstall and Downgrade. Gap, on purpose: a build from source does not `git pull`, since a Rust checkout would need a rebuild as well; it opens the release page. The Windows update waits on a Windows run)* | 15 | `core/updates.py` |
| [ ] | Launcher entry and icon on Linux; Dolphin service menu; Explorer context menu *(phase 15 audit: built. The launcher entry and the hicolor icons are written at start when **List Luminescent in app launchers and docks** is on (tested in a temp folder; `lum_platform::launcher_entry`), the Dolphin menu since phase 13. Waiting on a real desktop: the entry showing in a launcher, and the Start menu shortcut and Explorer menu on Windows)* | 3, 13 | `core/desktop*.py` |
| [ ] | Sounds for timers and reminders: none, chime, alarm, a custom file (pw-play / paplay, else Qt; Windows system sounds and winsound) *(added in phase 0)* *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/sounds.py` |

## Hotkeys and windows (phase 3)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [ ] | Hyprland binds added at runtime through LUMI Lua, callbacks through a FIFO; nothing written to the user's config *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/hypr.py`, `core/hotkeys.py` |
| [ ] | Binds and window rules come back after a Hyprland config reload (also two reloads in a row) *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/hypr.py` |
| [ ] | Windows global hook; stuck-key sanitising; 100 ms watchdog for hold keys *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/hotkeys_win.py` |
| [ ] | Hold keys (press + release binds, non-consuming), with a watchdog asking whether the key is still down *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/hotkeys.py` |
| [ ] | Duplicate combos refused; clashes with your own Hyprland binds detected *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/hotkeys.py` |
| [ ] | Key names: aliases, keysyms, media keys, numpad, mouse buttons, raw key codes *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/hotkeys.py` |
| [ ] | Window placement on Hyprland through the socket (invisible title markers, rules for no-focus, no-activate, pin, blur, glass) *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/hypr.py` |
| [ ] | Windows open on the right monitor even when Hyprland holds a new window for most of a second *(phase 15 audit: built; waiting on the two-monitor check, PROGRESS.md)* | 3 | `core/hypr.py` |
| [ ] | Panels open in the middle of the screen with the mouse, or where you left them *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3, 5 | `core/settings.py` (`ui.panel_place`) |
| [ ] | Floating panels: frameless, on top, translucent, drag by header, edge resize, edit look *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 2 | `core/widgets.py` |
| [ ] | Clipboard that works from a hotkey: wl-copy / wl-paste on Wayland (no focus needed), Qt's clipboard as the fallback *(added in phase 0)* *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/clip.py` |
| [ ] | App icons from the desktop's icon theme (qt6ct, KDE or GNOME theme read by hand); show a file in the file manager *(added in phase 0)* *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3 | `core/desktop.py` |

## Widget kit (phase 2) *(section added in phase 0)*

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Every dialog and message box in Luminescent's look (vault password, keybind editor, item editor, calibration, variables, date picker) | 2 | `core/widgets.py` |
| [x] | Disabled buttons, fields and check boxes look disabled; long names end in "…" | 2 | `core/widgets.py`, `core/theme.py` |
| [x] | Sliders jump to where you click; the wheel scrolls the page and only changes a spin box, combo box or slider after it was clicked; spin box text has room from the border | 2 | `core/ux.py` |

## Overlay and navigation (phase 5)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Full-screen overlay on every monitor: dim, dot grid, optional background image, glow; painted once per screen *(each layer a texture made once, D33)* | 5 | `ui/overlay.py` |
| [x] | Page switcher hanging from the top centre with sliding marker; order and extra pages set in Settings | 5 | `ui/overlay.py` |
| [x] | Pages: Dashboard, Automation, Themes, Clipboard, Settings; extra: Notes, Timers, Calculator, Today, Usage, Calendar, Hearing Guard, System Monitor, Media, System Settings, Performance *(phase 5: all in the switcher, Themes built, the rest placeholders until their phases)* *(phase 15 audit: every page is built)* | 5 | `core/settings.py` |
| [x] | Esc / ✕ / click on the dimmed area hides; the Dashboard never closes it on click | 5, 6 | `ui/overlay.py` |
| [x] | `Ctrl+1…9` switch pages; a jump hotkey per page | 5 | `ui/overlay.py` |
| [x] | Opens on the screen with the mouse (or primary); optionally on the last page | 5 | `ui/overlay.py` |
| [x] | Frosted background (Hyprland blur / Windows acrylic) *(Hyprland blur; Windows has no acrylic in Python either, see D38)* | 5 | `ui/overlay.py` |
| [x] | Text size 85 % to 150 % everywhere | 2, 5 | `core/theme.py` |
| [x] | Performance mode drops glow, animations, background images | 2, 5 | `core/anim.py` |
| [x] | The overlay's windows as layers of the desktop on Wayland with wlr-layer-shell: SUPER + drag can not move them, exact click-through, blur by a runtime layer rule (setting Draw the overlay as a desktop layer) *(fix track F3, new in Rust; F3.1: backdrop, doodle, dims, HUD; F3.2: every other overlay window; the user's two-monitor check is open)* | F3 | `lum-layer`, D83, D84, D85 |
| [x] | Type on the Dashboard or Themes page to open the palette with what you typed | 5 | `ui/overlay.py` |
| [x] | Chrome layer: logo, sparkle, title, clock, time, date, status chips, running timers; edit mode to drag, add, freeze, duplicate, resize, move to screen, remove, reset | 5 | `ui/chrome.py` |
| [x] | Status chips: running timers, Hearing Guard level, next reminder *(phase 5: the chips are drawn from `ChromeData`; running timers are in since phase 8, the next reminder since phase 8, the Hearing Guard level since phase 12)* | 5 | `ui/chrome.py` |
| [x] | Pages built lazily; prewarm after start; repair (rebuild) when a page breaks | 5 | `ui/overlay.py` |
| [x] | Command palette: actions, scripts, notes, themes, settings sections, colours, pins, reminders; sums; quick reminders; recent entries *(phase 5: pages, actions, themes, settings, Luminescent entries, recent; sums and quick reminders phase 8, notes 8, colours 9, pins 8; phase 6: dashboard items are in; phase 10: automation buttons and pause)* *(phase 15 audit: all of these are in)* | 5 | `ui/palette.py` |
| [x] | Hotkey cheat sheet while held | 5 | `ui/cheatsheet.py` |
| [x] | Luminescent notification cards: position, width, accent style, duration, max on screen, opacity, text size, icon, hover keeps, ✕, right-click copies, grows to fit *(right-click copies at once and says so on the card: a menu can not leave a card's small window, D37)* | 5 | `ui/toast.py` |
| [x] | Desktop notifications option; reminders and dose warnings always go to the desktop too | 5 | `ui/toast.py` |
| [x] | Warning on screen (centre, above everything, until Got it) | 5 | `ui/alert.py` |

## Animations (phases 2, 5)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Overlay fade, page fade, sliding marker, box glide, theme crossfade, notification and panel fades, automation zoom | 2, 5 | `core/anim.py` |
| [x] | Master switch, speed (Fast, Normal, Relaxed), a switch per animation | 2, 7 | `core/anim.py` |
| [x] | Styles: Caelestia (overshoot, rise), Smooth, Snappy | 2 | `core/anim.py` |
| [x] | Hover effects light up card and box edges | 2 | `core/theme.py` |

## Dashboard (phase 6)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Tab boxes of items on every screen; header with accent bar, mono caps title, count, fold | 6 | `ui/dashboard.py` |
| [x] | Items: script, program, file, folder, URL, command, Luminescent action; badge and real icon *(phase 6: SVG icons are not drawn, those rows keep their badge)* | 6 | `ui/dashboard.py` |
| [x] | Item options: arguments, hotkey, working folder, run as administrator, ask for arguments, run in a terminal window | 6 | `ui/dashboard.py` |
| [x] | Groups run several items in order; headings and separators | 6 | `ui/dashboard.py` |
| [x] | Running items show a green dot and Stop | 6 | `ui/dashboard.py` |
| [x] | Folder items: Open terminal here | 6 | `ui/dashboard.py` |
| [x] | Drag a header to move (snap grid, default 8 px, Off = pixel moves), click to fold, drag right edge to resize | 6 | `ui/dashboard.py` |
| [x] | Tidy up: columns / grid / rows, by position / name / size, only the selection, glide, Undo / Ctrl+Z | 6 | `ui/dashboard.py` |
| [x] | Page boxes (any page as a resizable box that remembers its state) *(phase 6: built; only Themes is a real page so far, and a page box saves its state once a page has some to give)* | 6 | `ui/dashboard.py` |
| [x] | Picture boxes (picture or GIF; frame, fill, corners, opacity, title bar) *(phase 6: a GIF plays while its box is on screen; animated WebP shows its first frame)* | 6 | `ui/dashboard.py` |
| [x] | Selection rectangle, Ctrl / Shift click, multi-drag, Delete, Ctrl+A, menus for the selection | 6 | `ui/dashboard.py` |
| [x] | Several dashboards; new = empty / with Tools / copy; instant switching; toolbar folds into a menu | 6 | `ui/dashboard.py` |
| [x] | A different dashboard per screen ("This screen shows") | 6 | `ui/dashboard.py` |
| [x] | Drag items between boxes, files in from the file manager, boxes onto another screen | 6 | `ui/dashboard.py` |
| [x] | Lock button, search box that highlights | 6 | `ui/dashboard.py` |
| [x] | Item hotkeys work anywhere; every item in the tray menu and the palette | 6 | `ui/dashboard.py` |
| [x] | Tools tab of Luminescent's own actions *(phase 6: made from the actions that are registered, so it fills up as modules arrive)* | 6 | `ui/dashboard.py` |
| [ ] | Scripts open in your terminal (kitty, alacritty, foot get the theme colours) and stay open *(phase 15 audit: built; waiting on the Hello tray check, PROGRESS.md)* | 3, 6 | `core/runner.py`, `core/terminal.py` |

## Themes (phases 4, 14)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Click a theme to apply it everywhere, live | 4 | `ui/themes_page.py` |
| [x] | Built-in Dark and Light (can not be deleted) plus the built-in pack | 4 | `core/themes.py` |
| [x] | Folders with colours, collapse, drag themes into folders | 4 | `ui/themes_page.py` |
| [x] | Theme editor: three resizable columns, every colour role, font, radius, glow, background image + opacity, card icon, wallpaper, settings profile | 4 | `ui/themes_page.py` |
| [x] | Looks per module, for notifications and for on-screen warnings; Copy the look of…; Match all its colours to it | 4 | `ui/themes_page.py` |
| [x] | Colour picker dialog: SV square, hue strip, old / new, hex / rgb / hsl / names, eyedropper (the screen pick comes with phase 9), readability, recent and theme colours | 4, 9 | `core/colourpick.py` |
| [x] | Gradients for any colour: stops, Linear / Radial / Sweep, angle, presets, Ideas, ◐ shortcut | 4 | `core/colourpick.py` |
| [x] | Quick tools: Main colours, Harmony, From a picture, Surprise me, Adjust all, Follow the accent, Add variance, Light ⇄ dark, with before / after | 4 | `ui/colour_tools.py`, `core/tones.py` |
| [x] | Shades keep the colour: headers, frames, card hover and muted text keep the hue and most of the chroma, text stays at 4.5 : 1 (setting Keep my colour in the shades; the old path stays for the fixtures) *(fix track F1, new in Rust)* | F1 | `core/tones.py`, `core/palette.py` |
| [x] | Undo / redo of any theme change; Recently changed with put-back | 4 | `ui/colour_tools.py` |
| [x] | Import / export `.lumtheme`; From a colour… | 4 | `core/themes.py` |
| [x] | Next / previous theme hotkeys (round the folder); a key per theme; Back to the theme before | 4 | `core/themes.py` |
| [x] | A theme switches its settings profile | 4, 7 | `core/themes.py` |
| [x] | Desktop wallpaper per theme (picture, GIF, video, Wallpaper Engine project); red line when the file is gone *(phase 14: applied by `lum-desktop`; a wallpaper set through Caelestia lets its new scheme come first)* | 4, 14 | `core/wallpaper.py` |
| [x] | Caelestia colours per theme, grouped and named, searchable, favourites, hover / click preview *(phase 14: with the quick tools on Caelestia's colours, Match to this theme and Caelestia's own colours back)* | 14 | `ui/colour_tools.py` |
| [x] | Caelestia look per theme (transparency, fonts, sizes, pictures, logo, lock screen, desktop clock) | 14 | `modules/caelestia_look.py` |
| [x] | Caelestia extras: picture instead of lyrics, picture or GIF behind the lock screen *(phase 14: switched on and off from the editor's Caelestia look page, which asks first)* | 14 | `modules/caelestia_look.py` |
| [x] | Glass per theme: app transparency, which Luminescent windows are glass, blur strength *(phase 14: Luminescent's own panels, notes, notifications, dialogs and warnings follow it, off in performance mode)* | 14 | `ui/theme_extras.py` |
| [x] | Window borders per theme (active colour or gradient, inactive colour) | 14 | `ui/theme_extras.py` |
| [x] | Terminal per theme: colours, kitty opacity, fastfetch picture and position, start-up text, info lines, narrow rules *(phase 14: with the quick tools on the terminal's colours)* | 14 | `core/terminal.py` |
| [x] | Module windows in the look the theme gives that module (`module_colours`), changing with the theme | 4, 14 | `core/theme.py` |
| [x] | Mouse cursor per theme: a cursor theme, its size and a coloured copy; the desktop's own comes back (setting Themes may change the mouse cursor) *(phase 14, new in Rust)* | 14 | `lum-desktop/src/cursor.rs` |
| [x] | cava's bar colours per theme, with gradient steps and the background; only `[color]` changes, backed up first (setting Themes may colour cava) *(phase 14, new in Rust)* | 14 | `lum-desktop/src/cava.rs` |
| [x] | cmatrix in a colour per theme, lent to kitty while it runs (setting Themes may colour cmatrix) *(phase 14, new in Rust)* | 14 | `lum-desktop/src/terminal/cmatrix.rs` |
| [x] | A glow around Caelestia's panels in the theme's colour (needs the extras; setting Themes may give Caelestia's panels a glow) *(phase 14, new in Rust)* | 14 | `lum-desktop/src/caelestia/patches.rs` |
| [x] | GIF speed for the wallpaper and the Caelestia extras' pictures, per theme or from Settings (setting GIF speed for the wallpaper and Caelestia too) *(phase 14, new in Rust)* | 14 | `lum-desktop/src/gif_speed.rs` |

## Settings (phase 7)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Every option grouped by module, generated from the schema | 7 | `settings_ui.py` |
| [x] | Search that highlights and counts matches per section; "Only matching settings" | 7 | `settings_ui.py` |
| [x] | Settings profiles (own hotkeys, sizes, sounds); General, Overlay, Animations, Dashboard and Automation shared | 1, 7 | `core/settings.py` |
| [x] | Hotkey recorder with live clash warning | 7 | `settings_ui.py` |
| [x] | Pin sections with ☆ | 7 | `settings_ui.py` |
| [x] | Module pages have buttons for its actions, or Turn it on | 7 | `settings_ui.py` |
| [x] | Show on start, tray menu editor, notifications settings and "Show a notification" test | 7 | `settings_ui.py` |
| [x] | Reset page, Undo changes, Save & Apply; sections built lazily | 7 | `settings_ui.py` |
| [x] | Enter saves and closes in the theme editor, the colour picker and every edit dialog; Ctrl+Enter in a multi-line box; Esc unchanged (setting Enter saves and closes) *(fix track F1, new in Rust)* | F1 | `lum-ui/src/dialog.rs` |
| [x] | GIF speed for every GIF the app plays (0.25x to 4x, Pause), a per-box override, backgrounds now play (setting GIF speed) *(fix track F1, new in Rust)* | F1 | `lum-ui/src/gif.rs` |

## Clipboard / Snippets (phase 8)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Snippets folder as cards (folders, images, videos, links, text, files); click to paste into the app you were using *(phase 8: videos need `ffmpeg`; the grid is drawn into the pop-up, the page and a box)* | 8 | `modules/snippets.py` |
| [x] | Ctrl+B pop-up grid; Ctrl+click pastes + Enter and reopens | 8 | `modules/snippets.py` |
| [x] | ＋ Save clipboard here (text, image, files) *(the button says "Paste here", as the Python grid does)* | 8 | `modules/snippets.py` |
| [x] | Search across folders; folder colours; favourites row; drag to reorder or into folders; hover preview *(a card can not be dragged out to another app, egui has no outgoing drag)* | 8 | `modules/snippets.py` |
| [x] | Thumbnails on a background thread (images, video frames, link previews) *(pictures and videos; link previews were never shown by the Python grid either)* | 8 | `modules/snippets.py` |
| [x] | Placeholders in text snippets (`{date}`, `{time}`, `{datetime}`, `{weekday}`, `{clipboard}`) | 8 | `modules/snippets.py` |

## Notes (phase 8)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Notes and to-do lists in a floating panel; show / hide and edit mode hotkeys | 8 | `modules/notes.py` |
| [x] | Markdown with 👁 preview | 8 | `modules/notes.py` |
| [x] | Colours and tags; search by name, content and `#tag` | 8 | `modules/notes.py` |
| [x] | Drag notes and to-do items to reorder | 8 | `modules/notes.py` |
| [x] | Due dates on to-do items become reminders | 8 | `modules/notes.py` |
| [x] | Export .md / .txt | 8 | `modules/notes.py` |
| [x] | Stick on the screen (several sticky notes) | 8 | `modules/notes.py` |
| [x] | Pin notes; the first pinned note opens on show (setting) | 8 | `modules/notes.py` |
| [x] | Undo for 12 s after deleting (asks first from a sticky with the panel closed) | 8 | `modules/notes.py` |
| [x] | Notes page and dashboard box | 8 | `modules/notes.py` |

## Timers (phase 8)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | As many timer / stopwatch panels as you like; monotonic timing | 8 | `modules/timer.py` |
| [x] | Type `5m`, `1h30`, `25m focus`, `at 17:30`, empty = stopwatch; ⏲ types a new time | 8 | `core/timeparse.py` |
| [x] | Restored still running after a restart or reboot; a timer that ran out shows DONE | 8 | `modules/timer.py` |
| [x] | Progress ring or bar; DONE flash and sound | 8 | `modules/timer.py` |
| [x] | Stopwatch laps; lap hotkey laps the one started last | 8 | `modules/timer.py` |
| [x] | Timers page and box; time logged to Today | 8 | `modules/timer.py` |

## Calculator (phase 8)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Safe evaluator with limits; `×`, `÷`, `^`, `%` rules, `1,000`, `mod`, functions, constants, degrees / radians | 8 | `modules/calculator.py` |
| [x] | `ans` and sums starting with an operator; ↑ / ↓ history | 8 | `modules/calculator.py` |
| [x] | Pins with names usable in sums; pin folders and colours | 8 | `modules/calculator.py` |
| [x] | History grouped by day; keypad toggle; copy; Ctrl+Enter calculates, copies, closes | 8 | `modules/calculator.py` |
| [x] | Conversions (`5 km to mi`, `20 c to f`, `2.5 gb in mb`, `3 st to kg`), currency (daily rates) | 8 | `core/convert.py` |
| [x] | Dates (`today + 45 days`, `days until 25/12/2026`, `2026-12-25 - today`) | 8 | `core/convert.py` |
| [x] | DEC / HEX / BIN / OCT display; `0x1f`, `&`, `|`, `xor`, `<<`, `>>` | 8 | `modules/calculator.py` |
| [x] | Calculator page and box; sums in the palette | 8 | `modules/calculator.py` |

## Reminders (phase 8)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Once, daily, weekly, monthly (31st = last day), every N days, interval (optionally between hours), at startup | 8 | `modules/reminders.py` |
| [x] | Reminder pop-up: Snooze 5 min to 1 h, Done, ✕, running-out line, rises into place | 8 | `modules/reminders.py` |
| [x] | Sounds, desktop notification, Switch theme action | 8 | `modules/reminders.py` |
| [x] | Quick reminders from the palette (`remind me in 20m to stretch`, `at 17:30 call mum`) | 5, 8 | `ui/palette.py` |
| [x] | Reminders editor in Settings (the slot is there, phase 7); runtime state kept apart from settings | 7, 8 | `modules/reminders.py` |

## Other everyday pages (phase 8)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | QR code from the clipboard; editable; copy picture; save PNG / SVG | 8 | `modules/qr.py` |
| [x] | Today: what you did today, earlier days with ‹ › | 8 | `ui/today.py` |
| [x] | Usage: most used items, hotkeys and tools; uses per day | 8 | `ui/stats.py` |
| [x] | Calendar page: Atlas events and tasks (from the stored sync) next to reminders *(phase 8; the Sync with Atlas button opens its Settings until phase 13)* | 8 | `ui/calendar_page.py` |
| [x] | Calendar: Atlas sync from the page, and notifications on the PC for events about to start and tasks due | 13 | `modules/atlas_sync.py` |

## Screen tools (phase 9)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Doodle: hold Alt to draw (left) / erase (right); solo delay; other hotkeys cancel it; "Start drawing with" a chosen tool or the last one | 9 | `modules/doodle.py` |
| [x] | Doodle tools: pen, highlighter, line, rectangle, circle, arrow, text, fill; Shift = straight line; wheel = size | 9 | `modules/doodle.py` |
| [x] | Doodle: clear, undo (shared across screens), blackboard, copy screen + drawing, panic, Esc | 9 | `modules/doodle.py` |
| [x] | Colour picker: frozen screens, 11 × 11 loupe, formats, arrow nudge, recent 10, to theme accent or new theme | 9 | `modules/colorpicker.py` |
| [x] | Text grab: drag a box, OCR (Windows OCR / Tesseract), optional edit box | 9 | `modules/textgrab.py` |
| [x] | Screen ruler: drag to measure, Shift level, click copies W × H, Ctrl+click distance, arrows nudge | 9 | `modules/ruler.py` |
| [x] | Window snapper: halves, thirds, two thirds, corners, cycling; undo back to tiling / previous spot | 9 | `modules/snapper.py` |

## Automation (phase 10)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Endless workspace: pan (right / middle drag, Space + drag), smooth wheel zoom | 10 | `ui/automation.py` |
| [x] | Round flow ports, diamond value ports, ◆ pins on fields | 10 | `ui/automation.py` |
| [x] | Pulses run along wires as glowing dots with a peek at what they carry | 10 | `ui/automation.py` |
| [x] | Add nodes by right-click, double-click, or dropping a wire on open space (filtered) | 10 | `ui/automation.py` |
| [x] | 13 triggers, 30 actions, 10 logic nodes, 11 values, the note (65 types) *(phase 10: all run; Set wallpaper says "not available yet" until phase 14's wallpaper backends, and Volume on Windows until the sound settings; phase 11 gave the thresholds the sampler, so CPU temperature, GPU load and GPU temperature work)* | 10 | `core/automation.py` |
| [x] | Tokens: `{input}`, `{var:name}`, `{date}`, `{time}`, `{now}`, `{clipboard}`, `{newline}` *(phase 10 at 25 %: in lum-automation, every expansion fixture passes)* | 10 | `core/automation.py` |
| [x] | Runs in the background, overlay open or not *(phase 10: the launcher starts it with `automation.json`, Settings → Automation and the event bus; asleep while nothing is due)* | 10 | `core/automation.py` |
| [x] | Workspaces with on / off switches; export / import `.lumflow` | 10 | `core/automation.py` |
| [x] | Undo / redo, copy / paste / duplicate, Delete, F to fit | 10 | `ui/automation.py` |
| [x] | Variables kept between restarts, and the Variables panel | 10 | `core/automation.py` |
| [x] | Pause everything (Settings, tray, hotkey); safety stop for wire loops | 10 | `core/automation.py` |
| [x] | Buttons in the palette and the tray | 10 | `core/automation.py` |
| [ ] | System readings and controls the nodes use: volume, lock / sleep / screen off, temperatures, GPU load, the focused window, internet check (slow parts on a worker thread) *(added in phase 0)* *(phase 15 audit: built in phase 10; lock, sleep, screen off and the volume wait on a real desktop, with the Hello tray check)* | 10 | `core/system.py` |

## Prompt Log and Keybinds (phase 13)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | History from fish, bash, zsh, PowerShell and Luminescent's own launches, with times | 13 | `modules/promptlog.py` |
| [x] | Search, hide repeats, copy, run again in a terminal, delete lines, clear | 13 | `modules/promptlog.py` |
| [x] | Pin commands; Save to Dashboard | 13 | `modules/promptlog.py` |
| [x] | Every Hyprland bind with what it really does, next to Luminescent's hotkeys; clashes in red | 13 | `core/hyprbinds.py` |
| [x] | Edit keys and action, remove, add; backups; undo on config error | 13 | `core/hyprbinds.py` |
| [x] | My keybinds: keys or mouse buttons (up to Extra button 12, raw key codes), open app / command / tool / media / keys, "works while other keys are held" | 13 | `modules/keybinds.py` |

## Ghost Vault and Metadata (phase 13)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Encrypted vault with real and decoy passwords, recovery key, Forgot password? *(phase 13: lum-vault opens the Python-made fixture vaults and Python opens Rust-made ones, `tools/check_vault_python.py`; pre-rewrite vaults move over in place; D89)* | 13 | `modules/vault_store.py` |
| [x] | File grid, breadcrumb, drop zone, progress, search names, thumbnails in memory only *(phase 13: every job on the "vault" thread; untried on a real desktop: file drops onto a layer-surface panel)* | 13 | `modules/vault.py` |
| [x] | Never runs elevated; clear message when the folder is not writable *(phase 13: an elevated Luminescent refuses to open it)* | 13 | `modules/vault.py` |
| [x] | Metadata viewer / stripper for images and videos; folders to copies or in place after a confirm *(phase 13: lum-metadata; the table matches Pillow's row for row and the copies match Python's, `tools/check_metadata_python.py`; GIFs and unturned WebPs keep their frames and lose only the metadata blocks; D90)* | 13 | `modules/metadata.py` |
| [x] | Right-click "Strip metadata" in Dolphin / Explorer *(phase 13: `lum_platform::shell_menu`; written or removed when the Metadata Stripper's settings are saved, never at start, as Run at login; untried in Dolphin and Explorer)* | 13 | `modules/metadata.py` |

## Hearing Guard and Media (phase 12)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Estimated dB(A) at the ear; calibration per device; headset's own volume *(phase 12: IIR A-weighting within 0.5 dB of IEC 61672; Windows untried on a real desktop)* | 12 | `modules/hearing.py` |
| [x] | Limit mode (dip and recover), hard cap up to 150 %, record mode *(phase 12: dips come back on quit and after a crash, `hearing_dips.json`, D86)* | 12 | `modules/hearing.py` |
| [x] | NIOSH daily dose; DAY / WEEK / APPS views; per-app levels and volume sliders *(phase 12: `hearing.json` byte for byte with Python)* | 12 | `modules/hearing.py` |
| [x] | Panel, page, dashboard box, status chip, over-the-limit event | 12 | `modules/hearing.py` |
| [x] | Media controls for any MPRIS player / Windows media session: title, artist, cover, progress, switch player *(phase 12: no playerctl needed, D87; the overlay's "Now playing" line too)* | 12 | `modules/media.py` |
| [x] | Optional play / next / previous hotkeys; page and box *(phase 12: `media.json` keeps where the panel is)* | 12 | `modules/media.py` |

## System (phase 11)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | System Monitor panel: CPU, RAM, GPU, network with a minute of history *(phase 11: panel, page and box, from the shared sampler; `sysmon.json` keeps where it is)* | 11 | `modules/sysmon.py` |
| [x] | Performance Overview widgets, all editable, 1 to 4 columns *(phase 11: all ten types, the editor, add / move / widen / duplicate / remove, Layout, `performance.json`)* | 11 | `ui/performance_ui.py` |
| [x] | Processes: icons, CPU, memory, GPU, VRAM, disk, threads, priority, user; grouped, searchable, sortable; end, force quit, priority, cores, rules, game mode *(phase 11: the page and every menu entry; End as administrator, and raising a priority or changing another user's app's cores, go through `luminescent-helper` under pkexec on Linux)* | 11 | `ui/performance_ui.py` |
| [x] | Boost: power mode, governor, EPP, boost, top speed, swappiness, cache pressure, THP, NVIDIA power, AMD level, Hyprland effects, free memory, clean temp (Windows equivalents) *(phase 11 at 75 %: `lum_perf::tweaks`; power modes over D-Bus (power-profiles-daemon), every root write through the helper's allow-list, NVML for the NVIDIA limits (`nvidia-smi` only without NVML), powercfg / registry / `SystemParametersInfo` on Windows; not tried on a real desktop yet)* | 11 | `core/perftweaks.py` |
| [x] | Game mode (switch or key, auto when a game runs, puts everything back) *(phase 11 at 75 %: `game_saved` in Python's shape, put back at start after a crash and at once when the module stops; lower and close lists, do not disturb, the HUD)* | 11 | `modules/performance.py` |
| [x] | Alerts & rules; Startup apps; gaming HUD *(phase 11 at 75 %: the alerts with Python's texts as cards, rules once per new process, the autostart folders and the Run keys with StartupApproved)* | 11 | `modules/performance.py` |
| [ ] | GPUs: NVIDIA, AMD and Intel on Linux; any GPU on Windows; per-app GPU and VRAM *(phase 11 at 25 %: `lum-perf` reads them (NVML, DRM sysfs and fdinfo, PDH) with CPU, memory, disks, network, sensors, battery and every process; the pages that show them come at 50 %; Windows and NVIDIA wait for a real machine)* *(phase 15 audit: built; Windows and NVIDIA still wait for a real machine)* | 11 | `core/perfstats.py` |
| [x] | System Settings: displays (drag, resolution, refresh, scale, rotation, main, VRR, mirror, off, Identify, 15 s revert, Copy as config) *(phase 11: Hyprland, xrandr and Windows; the revert counts on the module's clock and goes back with nobody answering)* | 11 | `core/syscontrol.py` |
| [x] | Brightness (DDC/CI, laptop backlight) and night light *(phase 11: DDC/CI by hand on /dev/i2c-N and dxva2, the backlight through logind, WMI on Windows; hyprsunset / gammastep / wlsunset, the gamma ramp on Windows)* | 11 | `core/syscontrol.py` |
| [x] | Mouse, touchpad, keyboard; windows & desktop (Hyprland); Explorer & taskbar (Windows); appearance; power; sound; This computer | 11 | `core/syscontrol.py` |
| [x] | Power & sleep: login screen, screen off and sleep times (Caelestia idle, hypridle, GNOME), lock on sleep, stay awake while playing or plugged in; Windows hibernate and password after sleep *(added in phase 0)* | 11 | `core/syscontrol.py` |
| [x] | Keep my changes after a Hyprland reload; Back to my Hyprland config *(phase 11: put back after start and on `configreloaded`)* | 11 | `modules/syscontrol.py` |
| [x] | Workspace sets: per-monitor sets, slide the way you pressed, named workspaces in the round, wrap modes, Ctrl+Super+1…9, move keys, scroll, persistent, Caelestia bar, first monitor | 11 | `core/workspaces.py` |
| [x] | Workspace sets, 1.9.x details: at the end of a set go round / carry on / stop; switching looks like slide the way you pressed / fade / none / Hyprland's own; Up and Down slide vertically; turning sets on leaves windows on their screen (renumbered); monitors plugged in or out re-work the sets; old settings carried over *(added in phase 0)* | 11 | `core/workspaces.py` |

## Sync and desktop (phases 13, 14)

| Done | Feature | Phase | Spec |
|---|---|---|---|
| [x] | Atlas Sync over Wi-Fi: notes both ways, timer time adds up, themes, calendar events and tasks, skipped dates; encrypted with the code | 13 | `core/atlas_sync.py` |
| [x] | Caelestia & Glass module: shell config as forms or text with backups, scheme colours, glass per app, Add the app I click next, Lock the screen | 14 | `modules/caelestia.py` |
| [x] | Caelestia re-themes its apps (terminals, btop, GTK / Qt apps, Discord, Spotify) when a theme gives it colours; saved scheme colours come back when Caelestia rewrites its scheme *(added in phase 0)* | 14 | `modules/caelestia.py` |
| [x] | Wallpaper backends: Caelestia, Noctalia, swww, hyprpaper, swaybg, mpvpaper, linux-wallpaperengine, Windows; custom command | 14 | `core/wallpaper*.py` |
| [x] | Your own terminal follows the theme (kitty include line, Windows Terminal profiles, Caelestia fish sequences) | 14 | `core/terminal.py` |
| [x] | Start-up text in fish and the fastfetch info box per theme | 14 | `core/terminal.py` |
