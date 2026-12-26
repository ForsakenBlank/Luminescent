# Luminescent (formerly UsefulScripts / AllinOne)

> [!WARNING]
> **This app is vibe coded.** It was built mostly by chatting with an AI coding assistant, not written line by
> line by an experienced developer. It works, but expect rough edges and bugs. Keep backups of your setup:
> **Settings → General → Backup → Export backup…** saves your settings, notes, timers, reminders, dashboard,
> automations and themes into one zip (Luminescent also makes a weekly one in `data/backups`). The Ghost Vault is
> never part of a backup, so keep your own copy of anything you put in there.

One background app for **Windows 11** and **Linux** (made for Hyprland, tested on CachyOS; see
[Which Linux?](#which-linux) for other distros and desktops) that keeps every little tool a hotkey away: a
GeForce-overlay style **hub** (Dashboard, Automation, Themes, Clipboard, Settings, and optional Notes, Timers,
Calculator, Today and Usage pages), plus
**Notes**, **Screen Doodle**, **Timers / Stopwatches**, **Calculator**, **Colour Picker**, **Screen Text Grab**,
**Prompt Log**, **Reminders**, **Hearing Guard**, **Ghost Vault**, the **Metadata Stripper**, a **Window Snapper**, a
**Screen Ruler**, **Media Controls**, a **QR Code** maker, a **System Monitor**, **Performance**, **System Settings** and **Atlas Sync**. Everything runs in one process with
one keyboard hook.

Since 2.0 Luminescent is a native program written in Rust (it was Python and Qt up to 1.9.21). It has the same
settings, files, hotkeys and look, starts in a few milliseconds and needs a fraction of 1.9's memory and disk space.

| | |
|---|---|
| ![The Dashboard with boxes in four looks and a clock](luminescent-rs/crates/lum-ui/tests/snapshots/dashboard_box_looks.png) | ![Performance: graphs of the processor, graphics card and memory](luminescent-rs/crates/lum-ui/tests/snapshots/perf_overview_dark.png) |
| ![Themes, with the looks above them](luminescent-rs/crates/lum-ui/tests/snapshots/themes_looks_dark.png) | ![An automation: nodes wired together](luminescent-rs/crates/lum-ui/tests/snapshots/automation_example_dark.png) |

## Download

The [Releases page](https://github.com/ForsakenBlank/Luminescent/releases/latest) has ready-made builds:

* **Windows**: the 2.0 releases so far are Linux only, so stay on
  [1.9.21](https://github.com/ForsakenBlank/Luminescent/releases/tag/v1.9.21) for now. The Windows download follows in a
  later 2.0.x.
* **Linux**: `Luminescent-linux.tar.gz`. Unpack it and run `Luminescent/Luminescent` (Hyprland needed for hotkeys;
  the build needs glibc 2.35 or newer, which every distro from 2022 on has).

A download starts completely fresh. Your settings, notes, timers, themes and the rest live in your own data
folder, not next to the program: `~/.local/share/Luminescent` on Linux, `%LOCALAPPDATA%\Luminescent` on Windows.

**Updating**: Luminescent tells you when a new version is out. Tray → **Update now** downloads it, swaps it in and
restarts (also in the command palette: "Update Luminescent now"). Your data folder is not touched, so everything is
still there, and a short "what is new" message shows after the restart. If the program folder is read-only, the
release page opens instead and you replace the folder by hand. **Settings → General → Updates** lists every release
and can also reinstall one or go back to an older one.

**Coming from 1.9.x**: update as always (tray → Update now). The first start of 2.0 zips your settings and whole data
folder (not the Ghost Vault) into `data/backups/before-2.0-<date>.zip` before it changes anything, and tells you if a
file could not be read. To go back, download 1.9.21 from the releases page; your data still works with it. If you
ran 1.9 from source, its setup is in that source folder: start 2.0 once, answer **Pick the folder…** to "Bring your
setup over?" and choose the folder.

## Build it from source

You need Rust (rustup picks the pinned toolchain from `luminescent-rs/rust-toolchain.toml` by itself). On Linux also
`pkg-config` and the ALSA headers (`libasound2-dev` / `alsa-lib`).

```
cd luminescent-rs
cargo build --release -p luminescent
target/release/luminescent
```

A program built from source keeps its data in the same folder as a download (`~/.local/share/Luminescent` on
Linux, `%LOCALAPPDATA%\Luminescent` on Windows). Tray → **Update now** opens the release page for a build from source;
to update the source, `git pull` and build again.

**Windows**: hotkeys are a global keyboard hook, so nothing needs administrator rights.

**Linux**: run it inside a Hyprland session. Hotkeys are Hyprland binds that Luminescent adds while it runs (nothing
is written to your config), and Hyprland places its windows, so it needs Hyprland; under another compositor the
windows work but there are no global hotkeys. Optional system packages: Tesseract for Text Grab and ffmpeg for video
metadata.

A few things are Linux-only: the Keybinds panel can edit Hyprland binds (on Windows it lists Luminescent's hotkeys),
the frosted overlay background, and apps opening above the overlay. "Super" in hotkeys is the Windows key.

A **sparkle** appears in the tray in your theme's accent colour. **Click it** (or press **Ctrl+Shift+Space**) to open
the overlay. Right-click it for the dashboard items, quick actions, modules, Settings, Restart and Quit.
Settings → General → **Run at login** starts it when you sign in (an autostart entry on Linux, the Run key on Windows).

## Which Linux?

Luminescent is made for **Hyprland** and tested on **CachyOS**. It is one native program, so it starts on any
distro (Arch, Fedora, Ubuntu, Debian, openSUSE…) and on any desktop (KDE, GNOME, Sway, X11…), but some parts lean on
Hyprland:

| Works everywhere | Needs Hyprland | Needs a wlroots compositor (Hyprland, Sway…) or X11 |
|---|---|---|
| The overlay, Dashboard, Automation, Themes, Clipboard, Settings, every panel opened from the tray or the command palette, Notes, Timers, Calculator, Reminders, Hearing Guard (PipeWire / PulseAudio), Media Controls (any MPRIS player), QR codes, System Monitor, Vault, Metadata | **Global hotkeys** (they are Hyprland binds), so also Doodle's hold-Alt, the Automation **Hotkey** node and hotkeys on dashboard items; windows placed exactly where they belong; the frosted background; apps opening above the overlay; the Keybinds editor | Colour Picker, Text Grab and Doodle's "copy the screen" (they read the screen through the wlr-screencopy protocol on Wayland); the Automation **Type text** node (`wtype`, or `ydotool` anywhere) |

So on another desktop you use it from the **tray icon** (click = overlay, right-click = everything else) instead
of hotkeys. The ready-made Linux download needs glibc 2.35 or newer. Only
CachyOS + Hyprland is tested, so other setups may have rough edges.

## New in 2.0.6

The whole list is in [CHANGELOG.md](CHANGELOG.md). The things to try first:

* **Screenshots** (`Ctrl+Alt+A`): an area, a window or a screen, drawn on where it is, then copied, saved, pinned, read as
  text or **recorded** as a video or GIF (with gpu-screen-recorder or wf-recorder on Linux).
* **Looks** (Themes page): everything that makes up how Luminescent, Hyprland and Caelestia look under one name, to switch,
  share as a `.lumlook` file and go back from.
* **Follow Caelestia**, a theme that takes the shell's colours whenever they change, and Caelestia's own options as a page.
* **A quick ring** round the mouse while a key or side button is held (Settings → Quick ring gives it a key).
* **Wallpapers**, **Reminders** and **Notifications** as pages; Settings → Navigation bar puts them on the bar.
* **The command palette** also finds installed programs, open windows and single settings.
* **Widgets** for the dashboard, one of which shows what a script of yours prints.
* **System Settings → Animations** (Hyprland), and a day and a night theme by the clock or the sun.

## The overlay

`Ctrl+Shift+Space` dims every screen and shows the hub. `Esc`, the ✕ or a click on the dimmed area around a panel
hides it; the app keeps running, so it reopens instantly. The Dashboard works like a desktop: clicking it never
closes the overlay. **Quit everything** lives in Settings → General.

**Edit the layout**: the ✎ next to the ✕ lets you drag the logo, the title, the clock, the date and the status chips
anywhere on any screen, so they never sit under your dashboard boxes. **＋ Add** puts more on (a second clock on your
other screen, the sparkle on its own...), and right-click one to **Freeze** it in place, **Duplicate** it, make it
bigger or smaller, move it to another screen or remove it. **Reset** brings back the usual corner; Esc or **Done**
leaves edit mode.

`Ctrl+1…9` switch pages. Start typing on the Dashboard or Themes page and the command palette opens with what you
typed. The top-left corner shows the time, running timers, the Hearing Guard level and the next reminder. Settings →
Overlay & Interface picks the pages in the navigation bar (Notes, Timers, Calculator, Today, Usage, Hearing
Guard, System Monitor and Media can be added),
the screen it opens on (the one with the mouse by default), the frosted background, the **Text size** (85% to 150%,
every panel, page and menu) and whether it opens on the page you were on last.

* **Dashboard**: movable "tab boxes" on every screen. `＋ Add` → **Tab of items**, name it (Scripts, Games, Work…),
  right-click its header →
  **Add item** and point the item at a script, program, file, folder, URL or command. Double-click an item to run it;
  right-click for Run / Edit / Rename / Change file / Set hotkey / Move / Delete. Drag a header to move a box (it snaps
  to a grid), click the header to fold it, drag its right edge to resize. **Tidy up** lines them up and they glide
  into place: in **columns** (every box keeps its width), a **grid** or **rows**, in their current order, by name or
  biggest first (the ▾ next to it, or Settings → Dashboard). With boxes selected only those are tidied, and
  **Undo** / `Ctrl+Z` puts them back.
  `.py` / `.sh` scripts open in your terminal (kitty here; kitty, alacritty and foot get the Luminescent colours)
  and stay open so you can read the output (Settings → Dashboard & Scripts). The **Tools** tab runs Luminescent's own actions. Item hotkeys work
  anywhere, overlay open or not. The tray menu lists every item too.
  Tip: add your auto clicker (or any program) as an item, give it a hotkey, and it is one key, one click in the tray
  or one search in the palette away.
  **Pages as boxes**: `＋ Add` (or right-click the open space → Add here) puts Themes, Clipboard, Settings, Notes,
  Timers, Calculator, Today, Usage, Hearing Guard, System Monitor or Media on the dashboard as a box you drag and **resize** (right edge, bottom edge,
  corner). Each dashboard remembers its boxes, where they are and what they show (the Settings section, the
  Clipboard folder, the open note…), also after a restart. ⤢ opens the full page, ✕ takes the box off.
  **Select like a desktop**: drag on the open space to draw a selection box, Ctrl/Shift+click headers to add to it;
  drag one selected box and the others come along, `Delete` removes them, `Ctrl+A` selects all, and the right-click
  menu folds, moves or removes the whole selection. **Several screens**: drag a box (or the whole selection) onto
  another screen and drop it there (or right-click → Move to screen); right-click menus and pop-ups open on the
  screen you clicked. **A different dashboard per screen**: right-click the open space on another screen → **This
  screen shows** → Always "Work" (or the dashboards menu → Show on screen); that screen keeps showing it whichever
  dashboard the toolbar switches to, and each dashboard remembers where its boxes are. **Snap**: boxes snap to an 8 px grid while you drag; right-click the open space →
  Snap to a grid (or Settings → Dashboard) changes it, and **Off** moves them pixel by pixel, perfectly smooth.
  A **new dashboard** can start empty, with the Tools tab, or as a copy; switching between them is instant (their
  boxes are kept, not rebuilt), and with many dashboards the toolbar folds them into one menu.
  More: drag items between boxes and drop files from Dolphin
  onto a box; real program and file icons; per item **run as administrator**, a working folder, **ask for
  arguments** and **run a command in a terminal window**; headings and separators; **groups** that run several
  items in order; a lock button and a search box; running items get a green dot and a **Stop**; folder items have
  **Open terminal here**.
* **Themes**: click a theme to apply it everywhere. Right-click → **Settings…** opens the theme editor: three
  columns you can resize by dragging the lines between them (the parts of the theme, that part's settings and a
  live preview) for every colour, font, corner radius, glow, a background image behind the overlay (with an opacity
  slider), the card icon, a **desktop wallpaper** (a picture, or a **Wallpaper Engine** project) and the **settings
  profile** it uses. Every module, the **notifications** and the **warnings on screen** can have a whole look of
  their own (an accent or any of the colours, and their own corner radius), not only an accent; "Copy the look of…"
  and "Match all its colours to it" make that quick.
  **Colours and gradients**: clicking a colour (here and everywhere else in Luminescent) opens the colour picker: a
  saturation / brightness square, a hue strip, the old colour next to the new one (click it to go back), a hex box
  that also takes rgb(…), hsl(…) and colour names, an eyedropper, how readable text is on it, and your recent
  picks and this theme's colours. Switch it to **Gradient** and any colour of a theme becomes a gradient: click the
  bar to add colours, drag them to move them (down off the bar to remove one), and pick Linear, Radial or Sweep,
  the angle or a preset. Backgrounds, cards, headers, buttons, sliders, borders and the page switcher draw them.
  Every colour of the gradient is also listed with its hex code and place, with **＋ Colour**, one-click
  directions and **Ideas** worked out from your colour; the ◐ next to any theme colour makes it a gradient at once.
  **The desktop with the theme** (theme editor → DESKTOP): Caelestia's colours and its whole **look** (how
  see-through its panels and sidebar are, fonts including the lock screen clock, sizes, the dashboard and power
  menu pictures or GIFs, the logo, the lock screen, the desktop clock), **Glass** (how see-through every app is,
  which of Luminescent's own windows are frosted glass and how see-through, and the blur strength for the whole
  desktop), **Window borders** (the colour, or a two-colour gradient, around the window you're using and the
  colour around the rest) and the **Terminal** (its colours, how see-through kitty is, the picture fastfetch shows and where, a
  start-up text, the info lines, and what to leave out when a terminal is narrow). Anything a theme leaves alone
  stays as it is, or goes back to what it was before another theme changed it.
  **Caelestia colours** are sorted by what they do (accents, backgrounds, text, outlines, good and bad, terminal,
  the colours other apps take), each with a plain name and where it shows. Search them (searching "green" finds
  every colour that looks green), fold groups, star favourites, hover one to see it light up in the preview or
  click the preview to find a colour.
  **Quick tools** (Caelestia, the theme's own colours and the terminal): **Main colours** makes every colour from a
  few, with real lighter and darker steps; **Harmony**, **From a picture** (your wallpaper or any picture),
  **Surprise me**, **Adjust all** (hue, brightness, contrast, colourfulness, warmth), **Follow the accent** (make
  every green take your accent's hue), **Add variance** and **Light ⇄ dark**. Each shows before and after and is
  one step to undo. **↶ / ↷** (Ctrl+Z, Ctrl+Shift+Z) undo and redo anything, and **Recently changed** lists each
  change, old → new, with a button to put just that one back.
  Group themes in colour-coded folders. Dark and Light are built in and can not be deleted.
  **Import… / Export to a file…** share a theme as a `.lumtheme` file; **From a colour…** makes a whole theme from one
  accent colour. **Next theme** and **Previous theme** hotkeys go round the active theme's folder, and any theme can
  have a key of its own (theme editor → General) that switches straight to it.
* **Clipboard**: your Snippets folder as cards; click to paste. `＋ Save clipboard here` stores whatever is on the
  clipboard (text, an image, copied files) into the folder you are in. Folders can be coloured (right-click).
  The search box looks through every folder. Drag a card onto another to reorder, onto a folder (or the breadcrumb)
  to move it; right-click → **Favourite** puts it in the row at the top. Rest the mouse on a card for a bigger preview.
* **Settings**: every option, grouped by module, with a search box that highlights what you typed and counts the
  matches per section. Tick **Only matching settings** under it to hide every setting that does not mention it. **Settings profiles** at the top: each profile
  has its own hotkeys, sizes, sounds… and a theme can switch to one. General, Overlay and Dashboard settings are shared.
  A hotkey that clashes is flagged while you record it. Hover a section and click its ☆ to **pin** it to the top of
  the list. A module's page has buttons that do what its hotkeys do (open the panel, pick a colour, new timer…), or
  **Turn it on** when the module is off. General has **Show on start** (which panels open by themselves), the
  **tray menu** editor, a weekly automatic backup (last 5 kept) and the **notifications**: where they appear, their
  width, accent style (a glow, a stripe, a line along the top, an outline or none), how long they stay, how many at
  once, background opacity, text size and the icon. **Show a notification** tries them out before you save. Long
  messages are never cut off: the card grows to fit. Hover a card for ✕, right-click it to copy the text.
* **Automation**: a huge workspace you move around in (right- or middle-drag, Space + drag; the wheel zooms) where
  you place nodes and wire them together, like Upload Labs. Drag from a port to another to wire them: **round
  ports** carry pulses ("this happened, now do that"), each carrying a bit of text; **diamond ports** carry values,
  and a field with a ◆ next to it takes its value from the wire instead of its box. Pulses run along the wires
  as glowing dots with a peek at what they carry. Right-click or double-click the space to add a node (or drop a
  wire on the open space to pick one that fits). It all runs in the background, overlay open or not.
  In any text field `{input}` is the text that came in, `{var:name}` a variable, and `{date}`, `{time}`, `{now}`,
  `{clipboard}`, `{newline}` what they say. Example: **Every… 5 s** → **Run command** (a terminal window or the
  background; one command per line, each after the last finishes) → **done** → **Show a notification**.
  * **Triggers**: Every N seconds, At a time of day (16:00, weekdays…), On a date (3 October 2028), Hotkey,
    Button (▶ on the node, the command palette or the tray), Luminescent events (started, overlay opened, theme
    changed, a timer finished, a reminder, Hearing Guard over the limit…), a program starts or stops, a file or
    folder changes, the clipboard changes, idle / back, CPU / GPU load, CPU / GPU temperature, memory or battery over or under a line, a window gets
    the focus, the internet goes away or comes back.
  * **Actions**: Run command, Open a program / file / URL, Close a program, any Luminescent tool, open or close a
    page, run a dashboard item, switch dashboard or theme, start a timer, a notification, a big message, **Ask me**
    (a box pops up, what you type goes on), play a sound, say it out loud, type text, press keys, copy to the
    clipboard, web requests (Discord webhooks, APIs), download a file, copy / move / delete files, write to a file,
    set a variable, switch a workspace on or off, **Set wallpaper** (a picture, GIF or video, or the next / a
    random one from a folder: wire a timer to it for a slideshow), **Volume** (set, up, down, mute), **Lock /
    sleep / shut down**, **Keep awake** on / off, **Open a note**, **Warning on screen** (a big warning in the
    middle of the screen, above everything, until you click Got it) and Show (see what a wire carries).
    Example: **CPU / GPU / temperature** (CPU temperature above 80 °C for 10 s) → **Warning on screen**.
  * **Logic**: Wait, If (contains, equals, regex, > <…), Gate, Count, Only once, Cooldown, Sequence, Take turns,
    Random chance, Repeat. **Values**: Text, Number, Variable, Join text, Maths, Date / time, Clipboard text, Read a
    file, Replace text, Change text (upper case, first line, length…), Random number. And a **Note** to write on.
  * **Workspaces** (bottom left): several, each with its own on/off switch; export one to a `.lumflow` file to
    share it. `Ctrl+Z` / `Ctrl+Y` undo and redo, `Ctrl+C` / `Ctrl+V` / `Ctrl+D` copy, paste and duplicate, `Delete`
    removes, `F` fits everything in view. **Variables** keeps values between restarts. Settings → Automation pauses
    everything (also from the tray or a hotkey) and has a safety stop for wire loops.
* **Notes / Timers / Calculator pages**: the same notes, timers and history as the floating panels, full size.
* **Today**: what you did today (dashboard runs, tools, how long timers ran), and earlier days with ‹ ›.
* **Usage**: your most used dashboard items, hotkeys and tools, and uses per day.

## Hotkeys (defaults, all changeable)

| What | Hotkey | |
|---|---|---|
| Overlay | `Ctrl+Shift+Space` | Dashboard · Themes · Clipboard · Settings (each can get its own jump hotkey) |
| Command palette | `Ctrl+Alt+Space` | Search every action, script, note, theme and settings page. Type a sum to calculate |
| Hotkey cheat sheet | `Ctrl+Alt+/` | Every hotkey, while held |
| Settings | `Ctrl+Alt+S` | Overlay straight on Settings |
| Screenshot | `Ctrl+Alt+A` | Drag an area, click a window or press Space for the screen. Draw, then Enter copies |
| Snippets | `Ctrl+B` | Paste grid. Ctrl+click = paste + Enter |
| Notes | `Alt+N` / `Alt+E` | Show/hide / edit mode. Search box, right-click → Pin |
| Doodle | hold `Alt` | Draw (left) / erase (right). Wheel = brush size, Shift-drag = straight line, tool strip at the top for line, rectangle, circle, arrow |
| Doodle | `Alt+X` / `Alt+F` / `Alt+G` / `Alt+C` | Clear / undo / blackboard / copy screen + drawing |
| Doodle | `Alt+Shift+Q`, `Esc` | Panic / stop drawing |
| Timer | `Alt+T` / `Alt+R` | New timer or stopwatch / edit mode. Stopwatches have a Lap button (lap hotkey optional) |
| Calculator | `Ctrl+Alt+=` | Pop-out calculator with history and named pins |
| Colour picker | `Ctrl+Alt+C` | Loupe; click copies HEX/RGB/HSL, arrows nudge 1 px |
| Text grab | `Ctrl+Alt+O` | Drag a box around text; it is copied (Tesseract OCR) |
| Keybinds | `Ctrl+Alt+K` | Every keybind on the system: your Hyprland binds and Luminescent's, clashes in red |
| Vault | `Ctrl+Alt+Q` | Encrypted vault |
| Metadata | `Ctrl+Shift+M` | Metadata viewer / stripper |
| Hearing Guard | `Ctrl+Alt+H` | dB meter, volume limiter, daily dose |
| Window snapper | `Super+Alt+←/→/↑/↓` | Half, then third, then two thirds (press again). Corners in Settings |
| Screen ruler | `Ctrl+Alt+R` | Drag to measure. Shift keeps it level, click copies W×H |
| Quick ring, recording, wallpapers, keep a window on top, scratchpad | (set in Settings) | Also in the command palette |
| Media, QR code, System monitor | (set in Settings) | Also in the command palette and the tray |
| Automation | (set in Settings) | Pause / resume every automation |
| Keep awake | (set in Settings → General) | The PC does not sleep while it is on. Also in the tray and the palette |
| Quit | (set in Settings → General) | Quit everything (asks first). It was `Ctrl+U` up to 2.0.5 and stays so where it was set |

Alt-only shortcuts belong to Doodle (Alt is its draw key); Ctrl+Alt combos never flash the drawing on.

## The tools

* **Notes**: Markdown (`**bold**`, `# heading`, `- list`; 👁 shows it formatted), a colour and tags per note
  (`#work` in the search), drag notes and to-do items into a new order, **due dates** on to-do items (right-click)
  that become reminders, **Export** to .md / .txt, and **Stick on the screen** to keep a note as its own small panel.
* **Doodle**: the tool strip also has a **highlighter**, a **text tool** (click, let go of Alt, type, Enter) and a
  fill toggle for rectangles and circles.
* **Timer**: the new-timer hotkey opens a panel with a box: type `5m`, `1h30`, `25m focus` or `at 17:30` (empty =
  stopwatch). ⏲ in a panel types a new time. Countdowns show a progress ring (or a bar).
* **Calculator**: `Enter` calculates; `↑/↓` history; `54 + 10%` = 59.4; `×` `÷` `^` `1,000` `mod` and functions
  (sqrt, sin, log, fact…) work; a sum starting with an operator continues from the last answer (`ans`).
  Right-click a result → **Pin with a name**; the name works in later sums (`rent/4`). Keypad toggle, copy, recalc.
  Conversions: `5 km to mi`, `20 c to f`, `2.5 gb in mb`, `3 st to kg`, `20 usd to eur` (rates fetched once a day).
  Dates: `today + 45 days`, `days until 25/12/2026`, `2026-12-25 - today`. DEC / HEX / BIN / OCT in the header;
  `0x1f`, `&`, `|`, `xor`, `<<` work. Pins go in folders with colours, the history is grouped by day, and
  `Ctrl+Enter` calculates, copies the result and closes (⧉ copies without closing).
* **Colour picker**: the Recent colours in the tray (and palette) can become the theme's accent or a new theme.
* **Colour picker**: freezes every screen (each monitor its own), shows an 11×11 zoom. The last 10 colours are in
  the tray menu and palette.
* **Screen text grab**: Windows uses its own text recognition. Linux uses Tesseract: `sudo pacman -S tesseract tesseract-data-eng` (plus `tesseract-data-<lang>`
  for other languages). Settings → Screen Text Grab can show the text in an edit box first (Ctrl+Enter copies).
* **Prompt Log**: your fish (or bash / zsh) history plus everything the dashboard launched; search, copy, run again in
  a terminal, delete lines or clear it. Each row shows when it ran; **Pin** keeps a command at the top and **Save to
  Dashboard** turns it into an item that runs it in a terminal.
* **Keybinds**: every Hyprland bind from your config with what it really does (`SUPER + G → Open BROWSER:
  zen-browser`, loop binds with their real keys and workspaces) next to Luminescent's hotkeys. Every row has ✎ to
  change its keys and ✕ to remove it; Hyprland binds are edited in your config (backup in `data/hypr-backups`, undone
  automatically if Hyprland reports an error) and Luminescent's own hotkeys change right there. **New keybind** binds
  keys or a **mouse button** (side, middle or extra buttons, e.g. a Logitech mouse's back and forward) to opening an
  app, running a command, any Luminescent tool, the volume or other keys.
* **Caelestia & Glass**: every file in `~/.config/caelestia` as a form (switches, numbers, colour swatches) or as
  text, saved with a backup; Caelestia's colours and wallpaper, and a Luminescent theme made from them; and glass
  windows per app: how see-through each app is focused and unfocused, blur on or off, and the blur strength.
  **Colours** lets you change and apply every colour of Caelestia's scheme (a backup is made first). Keep your
  colours for that Caelestia scheme (they come back whenever Caelestia uses or remakes it) or for a Luminescent
  theme (written into Caelestia whenever that theme is applied). Caelestia draws its colours flat, so gradients can
  not go into its scheme. **Every other app** sets how see-through all the apps without a row of their own are,
  and **Add the app I click next** adds a window by clicking it. **Lock the screen** (a button on the dashboard,
  the tray, the command palette or a hotkey) opens Caelestia's lock screen.
  **Caelestia extras** (theme editor → Caelestia look) add a picture in place of the lyrics on the dashboard's media
  page and a picture or GIF behind the lock screen. Caelestia has no setting for those, so Luminescent puts a copy
  of the shell in `~/.config/quickshell/caelestia` made of links to Caelestia's own files plus two patched ones
  (Caelestia's files are never changed; turning the extras off removes it).
* **Calendar** page: Atlas's events and tasks next to your reminders, with notifications on the PC.
* **Reminders** (Settings → Reminders): pop-ups, sounds, notifications, and **Switch theme**, so a 08:00 reminder can
  switch to Light and a 20:00 one to Dark. Also monthly and every-N-days schedules, and quick reminders from the
  command palette: `remind me in 20m to stretch`, `at 17:30 call mum`.
* **Hearing Guard**: estimated dB(A) at the ear, a dip limiter and the NIOSH daily dose. Calibrate once per device
  with a phone sound-meter app (Calibrate… in its panel). Headphone volume wheels are invisible to the PC, so for
  headphones with a volume of their own set **Headset's own volume** and the estimate (and calibrating) follows it.
  **Record mode** only keeps the readings: no warnings and nothing turned down. Volumes past 100 % are handled and
  the cap goes up to 150 %. **Today** has a dB scale, the limit line and the time, level and listening time on
  hover; **WEEK** shows the last seven days with the 100 % line, **APPS** every program playing with its own level
  and volume slider. Hearing Guard, System Monitor and Media can also be pages in the overlay and boxes on the
  dashboard.
* **Ghost Vault**: a search box for names anywhere in the vault, and thumbnails for pictures (decrypted in memory,
  never written to disk).
* **Metadata Stripper**: drop a whole folder to strip every image and video in it (to copies, or in place after a
  confirm). Settings → Metadata Stripper adds right-click → **Strip metadata** to Dolphin (Linux) or Explorer
  (Windows, under Show more options).
* **Window Snapper**: the active window to a half, third or corner of its screen (on Hyprland it floats while
  snapped). The undo hotkey puts it back into the tiling layout (Linux) or where it was (Windows).
* **Screen Ruler**, **Media Controls** (any MPRIS player), **QR Code** (the clipboard as a QR code;
  copy it as a picture or save PNG / SVG) and **System Monitor** (CPU, RAM, GPU, network with a minute of history).
* **System Settings**: the computer's own settings in one panel (tray, command palette, or add it to the overlay's
  navigation bar).
  * **Displays**: every monitor drawn where it is. Drag one to move it and it snaps against the others; pick its
    resolution, refresh rate, scale (Hyprland), rotation, main display (Windows, X11), variable refresh and
    mirroring (Hyprland), or switch it off. **Identify** puts a big number on each screen. After **Apply** it asks
    whether to keep the change and goes back by itself after 15 seconds, so a black screen fixes itself.
    **Copy as config** gives you the lines for monitors.lua (or the xrandr command) to keep them for good.
  * **Brightness** of every monitor that speaks DDC/CI (`ddcutil` on Linux, built in on Windows) and of laptop
    screens, and **night light** (hyprsunset, gammastep or wlsunset on Linux, the colour ramp on Windows).
  * **Mouse, touchpad and keyboard**: pointer speed, acceleration, natural scrolling, left-handed, scroll speed,
    focus follows mouse, hiding the cursor, cursor style and size, key repeat speed and delay, keyboard layout.
  * **Windows & desktop** (Hyprland): gaps, border thickness, rounded corners, opacity, dimming, blur, shadows,
    animations, layout and VRR. **Explorer & taskbar** (Windows): file extensions, hidden files, taskbar alignment,
    search box, seconds on the clock, End task, compact view.
  * **Appearance**: dark mode for apps (and Windows' taskbar), text size, animations, fonts. **Power**: power
    mode / plan, and on Windows when the screen turns off and the PC sleeps. **Sound**: the output and microphone
    in use and the volume. **This computer**: system, processor, graphics, memory, disk, uptime, with Copy all.

  On Linux it uses Hyprland's control socket, xrandr on X11 and gsettings on GNOME (and for GTK apps everywhere);
  on Windows the system's own settings, so nothing needs administrator rights and Windows keeps every change.
  Hyprland forgets changes made while it runs when its config reloads: with Settings → System Settings → **Keep my
  changes** on, Luminescent puts them back after a reload and when it starts. **Back to my Hyprland config** undoes
  them all.
* **Performance**: a window full of widgets for everything the computer is doing (tray, command palette, its own
  key, or add it to the overlay's navigation bar).
  * **Overview**: widgets for the processor (every core, clock, temperature), memory and swap, each GPU (load, VRAM,
    temperature, power, clocks, fan), VRAM with the apps using the most, the apps using the most CPU / RAM / GPU /
    VRAM, disks, network, every temperature sensor, the battery and the system. **+ Add widget**, then ⋯ (or
    double-click) on any widget to pick exactly what it shows, which GPU, how many apps and sorted by what, the graph
    style, colour, history (30 s to 15 min), graph size and width. Move, widen, duplicate or remove them; 1 to 4
    columns.
  * **Processes**: every app and script (a Python or Node script shows as `python · bot.py`) with its icon, CPU,
    memory, GPU, VRAM, disk, threads, priority and user, grouped by app, searchable and sortable. Right-click to end
    it, force quit, change its priority or the CPU cores it may use, give it a priority every time it starts, or add
    it to Game mode.
  * **Boost**: power mode / plan, CPU governor, energy preference, boost clocks, top speed, swappiness, file cache
    pressure, transparent huge pages, NVIDIA power limit and persistence, AMD performance level, Hyprland's
    animations, blur, shadows and direct scanout; freeing cached memory and emptying temporary files. On Linux the
    ones that need root ask for your password (pkexec).
  * **Game mode**: one switch (or key) for the fastest power mode, no desktop effects, do not disturb and the gaming
    HUD; lowers the priority of apps you pick and can close others. It can start by itself when a game runs, and puts
    everything back when it stops.
  * **Alerts & rules**: a notification when the CPU, memory, VRAM or a temperature stays too high, an app runs away,
    a drive fills up or the battery runs low; priority (and core) rules applied to an app every time it starts.
  * **Startup apps** (enable or disable what starts when you log in) and a **gaming HUD**: a small readout of CPU,
    GPU, VRAM, RAM, temperatures and more that stays on top of games, clicks go through it.

  GPUs: NVIDIA through `nvidia-smi` (each app's GPU and VRAM through `nvidia-smi pmon`), AMD and Intel from `/sys` and
  each app's DRM fdinfo, every GPU on Windows through Windows' own GPU counters. It only measures while it is on
  screen, or while alerts, rules or automatic Game mode need it.
* **Workspace sets** (System Settings → Workspaces, Hyprland): split workspaces into sets, e.g. 1-4 and 5-8.
  With several monitors each one has its own sets (the first monitor 1-8, the second 9-16), so the keys never
  throw you onto the other screen; switch that off to share one pool. Optionally Ctrl+Super+1…9 pick a workspace
  of the current set, and you can choose which monitor comes first.
  Ctrl+Super+Left / Right go through the set you're in and Ctrl+Super+Up / Down jump to the same spot in the next
  set. The screen always slides the way you pressed, also when it goes round from the last workspace to the first
  (or it stops there, or carries on into the next set), and named workspaces like "gaming" are part of the round. Optionally Ctrl+Super+Shift takes the window along
  and Super + scroll cycles too; every workspace can be kept, and Caelestia's bar shows the set you're in.
* **Atlas Sync**: swaps notes, timer time and themes with the [Atlas](https://github.com/ForsakenBlank/Atlas) app on
  your phone over Wi-Fi, and brings Atlas's calendar events and tasks to the PC. Press **Let Atlas connect** (tray, command palette or Settings), then type the address and code
  into Atlas → Sync. Atlas lists every change in both directions before anything is written. Notes go both ways and
  to-do lists travel as checklists. Timer time adds up: what your timers ran here and what Atlas timer trackers
  logged end up on both. Nothing goes through the internet and everything sent is locked with the code.
* **Wallpapers**: themes and the Set wallpaper node use Caelestia (when its shell draws your wallpaper), Noctalia,
  swww (which plays GIFs), hyprpaper or swaybg on
  Linux, mpvpaper for videos, and Windows' own setting on Windows. Settings → Overlay & Interface → **Wallpaper
  command** hands the file to your own tool instead (`mytool set {file}`).
* **Your own terminal**: Settings → Overlay & Interface → "Your own terminal follows the theme too" adds one
  include line to kitty.conf on Linux (it asks first and keeps a backup; a line with a typo is put right instead),
  or gives your Windows Terminal profiles the Luminescent colours on Windows. With Caelestia, fish loads Caelestia's
  terminal colours in every new shell, so Luminescent puts the theme's colours in that file too and sends them to
  the terminals that are open. The theme editor's Terminal page shows what decides your terminal's colours.
* **Start-up text**: a theme can have fish show its own text and info box when a terminal opens (theme editor →
  Terminal). Luminescent writes `~/.config/fish/conf.d/luminescent-greeting.fish` for it (and
  `~/.config/fastfetch/luminescent.jsonc` for its info box); your own fish_greeting is left alone and comes back as
  soon as the theme stops.

## Performance

Nothing runs, polls or repaints for what is not on screen: the overlay, palette and cheat sheet only draw while shown,
the tray tooltip only ticks while a timer runs, and anything that can wait on the disk, a socket, a program or the
network (OCR, wallpapers, updates, the desktop's files) runs on a thread of its own, so the window never stalls.
Expensive pictures (the dotted background, the glow, thumbnails) are painted once and kept, and long lists only draw
the rows you can see.
**Performance mode** (Settings → Overlay & Interface) drops the glow, every animation and background images.

## Animations

The overlay fades in and out, pages and Settings sections fade in, a marker slides along the page switcher,
dashboard boxes glide when you tidy, fold or move them, themes crossfade, notifications and panels fade, and the
Automation page zooms smoothly. **Settings → Animations** has a master switch, a speed (Fast, Normal, Relaxed) and
one switch per animation. Performance mode turns them all off.

Settings → Animations → **Style** picks how things move: **Caelestia** (a little overshoot, panels rise into
place), **Smooth** or **Snappy**. How Hyprland moves your windows is in System Settings → Animations. **Hover effects** light up the edge of cards and dashboard boxes under the mouse.

## When something breaks

* An error shows a small "Luminescent error" card and goes into `data/launcher.log`.
* A page that crashes is thrown away and built again on the spot instead of taking the app down, and so is the
  overlay itself if it keeps failing.
* A module that keeps failing (6 errors in a minute) is switched off until the next start, so the rest keeps
  working; Tray → Modules turns it back on.
* **Restart** always restarts, even when a part of Luminescent is broken.
* **Safe mode**: if Luminescent does not get going two starts in a row, the next start runs without modules, page
  boxes or automations, so you can still open Settings, read the log and fix things. Tray → **Safe mode: restart
  normally** leaves it. "Restart in safe mode" is also in the command palette.

## Backups

Settings → General → **Export backup…** zips settings, notes, timers, reminders, hearing history, dashboard, automations, themes,
profiles and calculator. **Import backup…** zips your current files to `data/backups/` first, then restarts.
The vault is never included.

## Release builds

```
cd luminescent-rs
cargo build --release --locked -p luminescent
tools/package.sh                 → dist/Luminescent-linux.tar.gz (Luminescent/Luminescent inside)
```

The release workflow (`.github/workflows/release.yml`) builds both downloads, runs `--smoke` on the packed program
and publishes the part of CHANGELOG.md for the version in `luminescent-rs/Cargo.toml`. It stops when that version is
out already, has nothing in the changelog, or the checks of `rust.yml` did not pass for the commit. The archives keep 1.9's names
and layout, so 1.9.x's own updater installs 2.0.

## Layout

```
luminescent-rs/    the app (a Cargo workspace)
  crates/luminescent       the program: start, tray, hotkeys, the app loop, --smoke and the other checks
  crates/lum-core          paths, storage, settings + profiles, events, actions, usage, backups, migration
  crates/lum-ui            every window, page and panel (egui), the widget kit
  crates/lum-theme         palette, gradients, tones, the theme store
  crates/lum-platform      hotkeys, windows, tray, notifications, clipboard, capture, launcher entry, autostart
  crates/lum-hypr          Hyprland: sockets, binds added at runtime, rules, your config's binds
  crates/lum-update        the updater
  crates/...               automation, calculator, vault, metadata, Atlas Sync, performance, audio, desktop files
  fixtures/                golden data from the 1.9 app that the tests compare against
rust-rewrite-plan/ how the rewrite was planned and checked
data/              your notes, timers, dashboard, themes… when you point LUMINESCENT_HOME here (never in git)
```

The Python files at the top (`Launcher.py`, `core/`, `ui/`, `modules/`) are the 1.9 app, kept as the reference the
Rust app was checked against.

Something not working? Tray → **Open log file**. If a hotkey fires when it should not (e.g. R acts like Alt+R) or
combos stop working, tray → **Reset stuck keys** (it also clears lost key releases by itself).

## Notes on the vault

* It does **not** run as Administrator (an elevated window hides keyboard events from the other tools). If the vault
  folder needs admin rights to write to, the vault says so; pick another folder in Settings → Ghost Vault.
* Real and decoy vaults are completely separate. "Forgot password?" on the unlock dialog uses the recovery key.
