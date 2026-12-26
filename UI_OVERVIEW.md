# Luminescent: UI overview

Luminescent is a tray app for Windows 11 and Linux (Hyprland) that keeps lots of small tools a hotkey away. Since
2.0 it is a native Rust program drawn with **egui** (eframe, glow renderer), no web views. This file lists every
screen and where its look lives in `luminescent-rs/crates/lum-ui/src`, so changes to the look stay consistent.

**Look:** modern and professional with a slight "hacker" edge (monospace accents, thin accent lines), inspired by
the GeForce Experience overlay: a translucent dimmed full screen. Fonts are Geist and Geist Mono plus a small
symbol font (`assets/fonts`, loaded by `fonts.rs`); the sparkle logo is painted in code.

## Hard constraints

- **Performance comes first.** Nothing runs, polls or repaints for what is not on screen. Animate with
  `anim::value` / `anim::value_from` (a kind from Settings → Animations) or `anim::small`: they repaint only while
  something moves, and they stop in **Performance mode**. Never ask for repaints on a timer to look for changes.
  Expensive pictures (the backdrop, the glow, thumbnails) are painted once and cached (`paint.rs`,
  `overlay/backdrop.rs`); long lists use `widgets::virtual_list`.
- **The UI thread never waits** on the disk, a socket, a program or the network. Work like that goes to a thread
  and comes back as a message.
- **Everything is themeable.** Colours, radii and sizes come from `Tokens::of(ctx)` every frame (`theme.rs`), never
  hard-coded. The built-in themes are Dark (dark grey with blue-purple `#7B6CF6`) and Light (white with yellow
  `#F2B705`), and users make their own in the theme editor. A theme can give a module its own colours; the app
  draws that module's windows with them.
- **Every behaviour change gets a Settings toggle**, with the same labels and help texts as the settings schema.
- egui centres rows inside the height it is given: a horizontal or right-to-left layout in an unbounded child
  works out NaN. Wrap such rows in `ui.horizontal` or give the child a finite height.
- Floating panels are frameless, always-on-top, translucent windows (`panel.rs`). Overlays never take the keyboard
  unless the user opened them. On Wayland desktops that allow it, the overlay, panels, notifications and pop-ups are
  layer surfaces (`lum-layer`), so window binds can not move them.

## Shared building blocks

- `widgets/`: buttons (`button.rs`, variants primary / ghost / danger), text inputs, spin boxes, sliders, combo
  boxes and check boxes (`choice.rs`: sliders jump to the click, the wheel only changes a control after it was
  clicked), the hotkey recorder (`hotkey.rs`), menus, segmented controls, reorderable lists, the anchor bar (nine
  snap positions) and the dim (`dim.rs`).
- `panel.rs`: the floating panel with its header (accent bar, title, header buttons, ✕), drag by header, edge
  resize and the edit look. Used by Notes, Timer, Calculator, Prompt Log, Hearing Guard, Metadata, Vault, Snippets
  and the rest.
- `widgets/sidebar.rs`: the side list of Settings, Performance, System Settings and the theme editor. `widgets/icons.rs`:
  the drawn icons, one per page and module; an emoji in a label is drawn as one of them.
- `anim.rs`: every movement, by kind; `backing.rs` keeps the clock and chips readable on any wallpaper.
- `dialog.rs`: questions, text prompts and message boxes in Luminescent's look (`AskDialog`, `DialogWindow`).
- `text.rs` (labels with a tone: primary, secondary, muted, accent, danger; elided with "…" when asked),
  `toast.rs` (notification cards), `alert.rs` (the on-screen warning).
- `gallery.rs` shows every widget: `cargo run -p luminescent -- --spike gallery`. New widgets go there, so the
  snapshots and `--smoke` cover them.

## Screens

### 1. Main overlay (`overlay/`), opened with Ctrl+Shift+Space or a tray click
Full screen, game-bar style: every screen is dimmed with a dot grid (optional theme background image and glow),
drawn as a few cached textures (`backdrop.rs`). The primary screen carries the logo, clock and status chips
top-left, the **page switcher** hanging from the top-centre edge (a 2 px accent line over pills, order set by the
user, with a sliding marker; `nav/`, twelve ready-made styles and every edge) and the hotkey hint, edit and ✕ buttons top-right (`chrome.rs`). The
Dashboard floats on the whole screen; the other pages sit in a centred panel below the switcher. Esc, ✕ or a click
on empty space hides it.

- **Dashboard** (`dashboard/`): boxes of items floating on the screen, a toolbar pill at the bottom centre, folding,
  dragging on a grid, resizing, right-click menus and the item editor (name, path, arguments, hotkey). Widgets are boxes
  too (`widget.rs`), and `script.rs` shows what a script prints.
- **Automation** (`automation/`): the node canvas with zoom, ports and wires, the node list and each node's fields.
- **Themes** (`themes/`): theme cards grouped under colour-coded folders, and the theme editor with its colour rows,
  quick tools, desktop pages (Caelestia, glass, borders, terminal, cursor and more) and a live preview. Above the cards
  are the looks (`themes/looks.rs`).
- **Clipboard** (`tools/snippets/`): a breadcrumb and buttons over a card grid (folders, pictures, videos, links,
  text, files). The same view is the Ctrl+B pop-up.
- **Settings** (`settings/`): the profile bar, a sidebar with search and sections, pages built from the settings
  schema, and a bottom bar (Reset page, status, Undo changes, Save & Apply). Settings → General → Updates lists the
  releases (`settings/updates.rs`).
- Extra pages: Notes, Timers, Reminders, Calculator, Today, Usage, Calendar (`tools/overview/`), Hearing Guard, System
  Monitor, Media, System Settings, Performance, Screenshots, Notifications (`notices.rs`) and Wallpapers
  (`wallpapers/`), each drawn by its module.

### 2. Pop-ups
- **Command palette** (`palette.rs`, Ctrl+Alt+Space): a search box and a list (label, monospace hint, accent bar on
  the selected row).
- **Hotkey cheat sheet** (`cheatsheet.rs`, hold Ctrl+Alt+/): a full-screen dim with a card per module.
- **Colour picker** (`tools/colorpicker/`, `picker.rs`): a frozen screen with a loupe, and the colour dialog (SV
  square, hue strip, old and new, hex / rgb / hsl / names, readability, recent and theme colours).
- **Text grab** (`tools/textgrab/`), **Screen ruler** (`tools/ruler/`): a dimmed frozen screen with a drag box.
- **Screenshots** (`tools/screenshot/`): the frozen screens with the area, the tools beside it, pins, and the chip of a
  recording (`film.rs`).
- **Quick ring** (`tools/ring/`): up to eight choices round the mouse, in three looks, and the window that fills it.
- **Reminder pop-up** (`tools/reminders/`): a corner card with Snooze and Dismiss.

### 3. Floating tool panels
- **Notes** (`tools/notes/`): the home list, plain-text and to-do editors, and edit mode.
- **Timer / Stopwatch** (`tools/timer/`), **Calculator** (`tools/calculator/`), **Prompt Log** (`promptlog.rs`),
  **Hearing Guard** (`audio/`), **Ghost Vault** (`vault/`, `password.rs`), **Metadata Stripper** (`metadata.rs`),
  **Atlas Sync** (`atlas.rs`), **Keybinds** (`keybinds/`), **Caelestia & Glass** (`caelestia/`), **System**
  windows (`system/`), **QR code** (`tools/qr/`).
- **Screen Doodle** (`tools/doodle/`): a transparent full-screen canvas while drawing, the tool strip at the top of
  the primary screen and a cursor at the real brush size.

### 4. Tray
The tray icon is the sparkle drawn in code (`lum_platform::tray::sparkle_icon`) in the theme's accent colour. The
menu (built in `crates/luminescent/src/launcher.rs`, items chosen in Settings → General → Tray menu) has Open, the
palette, the dashboard items, Automation, Modules (Enabled, hotkeys, Settings… per module), module actions, recent
colours, Keep awake, Reset stuck keys, Settings, the log, Restart and Quit, plus **Update now** when a new version is
out. The tooltip shows running timers.

## Seeing your changes

Run these from `luminescent-rs/` (see its CLAUDE.md for the rest):

- `cargo test -p lum-ui` compares pictures of the widgets, the overlay and the pages with
  `crates/lum-ui/tests/snapshots/` (Linux). After a deliberate change to the look:
  `UPDATE_SNAPSHOTS=1 cargo test -p lum-ui`, then look at the new pictures.
- `LUMINESCENT_HOME=$(mktemp -d) cargo run -p luminescent -- --smoke` builds every page, panel and pop-up once
  headless and exits with 0 on success. It never touches your real data, starts no program and reaches no network.
- `cargo run -p luminescent -- --spike list` lists the interactive UI checks (`--spike gallery` shows every widget).
- Behaviour changes need a Settings toggle. Offer new feature ideas as questions rather than building them unasked.
