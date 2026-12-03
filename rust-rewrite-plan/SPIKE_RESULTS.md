# Spike results: can egui + eframe carry Luminescent?

The phase 2 gate (ARCHITECTURE.md, D1). Each check is `luminescent --spike <name>`; it prints what to do, measures
what it can by itself, and ends with a `| ... |` row for the tables below. The decision goes into the decision
log in ARCHITECTURE.md once both real desktops have reported.

## How to run them

Release build with both renderers, a throw-away data folder, output saved to a file you can paste back. The
commands are also in PROGRESS.md under "Waiting on the user".

Hyprland (from the repo folder):

```bash
cd luminescent-rs && cargo build --release -p luminescent --features wgpu
```

```bash
export LUMINESCENT_HOME=$(mktemp -d) && for r in glow wgpu; do for s in overlay clickthrough nofocus drop idle form wires note; do ./target/release/luminescent --spike $s --renderer $r 2>&1 | tee -a ~/spike-results.txt; done; done
```

```bash
for r in glow wgpu; do ./target/release/luminescent --renderer $r --idle-check 60 2>&1 | tee -a ~/spike-results.txt; done
```

Windows 11 (PowerShell, from the repo folder):

```powershell
cd luminescent-rs; cargo build --release -p luminescent --features wgpu
```

```powershell
$env:LUMINESCENT_HOME = Join-Path $env:TEMP "lumspike"; foreach ($r in "glow","wgpu") { foreach ($s in "overlay","clickthrough","nofocus","drop","idle","form","wires","note") { .\target\release\luminescent.exe --spike $s --renderer $r 2>&1 | Tee-Object -Append "$env:USERPROFILE\spike-results.txt" } }
```

```powershell
foreach ($r in "glow","wgpu") { .\target\release\luminescent.exe --renderer $r --idle-check 60 2>&1 | Tee-Object -Append "$env:USERPROFILE\spike-results.txt" }
```

What each one asks of you:

| Spike | What to do | Ends |
|---|---|---|
| overlay | look: every screen dim, nothing else of ours visible (no frame, no taskbar button, no 1x1 dot); press Space a few times to time reopening | Esc or 60 s |
| clickthrough | click on the dim in both states; in CLICK-THROUGH your clicks should reach the window behind | 24 s |
| nofocus | click into a text editor and keep typing; the first panel must not take your typing, the second one should | 14 s |
| drop | drag files from Dolphin / Explorer onto the window | Esc or 60 s |
| idle | keep the mouse off the window | 33 s |
| form | let it scroll itself for 8 s, then scroll it yourself and judge the feel | Esc or 30 s |
| wires | watch | 10 s |
| note | let it type for 8 s, then type, select and paste yourself | Esc or 30 s |

Please add a word on what you saw for overlay, clickthrough, nofocus and drop: those can not be measured from
inside the app.

## Hard checks (from D1)

| # | Check | Pass means | Hyprland | Windows 11 |
|---|---|---|---|---|
| 1 | Transparent, frameless, on-top dim on every monitor | every screen dims, nothing extra shows | | |
| 2 | Click-through toggling | clicks reach the window behind while click-through, none caught | | |
| 3 | No focus stealing | typing stays in the other program; the second panel can take it | | |
| 4 | File drops from the file manager | the dropped paths are listed | | |
| 5 | Idle cost | 0 % CPU, under 1 wake-up a second, 0 frames painted | | |
| 6 | 300-field form | smooth scrolling, frames at the refresh rate | | |
| 7 | 400 wires + 100 pulses | 60 fps or the refresh rate | | |
| 8 | 50 000 character note | no visible lag typing (well under 16 ms a key) | | |

## Cloud session (Xvfb, no GPU), 2026-11-24

No real desktop: Xvfb at 1280x800, no window manager, Mesa llvmpipe (software) for both renderers, Intel Xeon,
4 threads. These show the spikes run to the end without crashing and give the CPU side of each check; the
window checks (1 to 4) need a real compositor, and frame rates here are the software renderer's, not the GPU's.

| Spike | Renderer | Result |
|---|---|---|
| 1 overlay | glow / wgpu | first frame of the dim 75 ms / 83 ms after asking (llvmpipe) |
| 2 click-through | glow / wgpu | runs; no window manager, so nothing to click |
| 3 no focus | glow / wgpu | runs; Xvfb has no window manager, so no window ever gets the keyboard |
| 4 file drop | glow / wgpu | runs; nothing can drag files into Xvfb |
| 5 idle, window open | glow | 0.00 % CPU, 0.1 wake-ups/s, 0 frames, 113 MB RSS (35 MB private) |
| 5 idle, window open | wgpu | 0.00 % CPU, 0.1 wake-ups/s, 0 frames, 142 MB RSS (41 MB private) |
| 6 form, 300 fields | glow | 155 fps, p95 7.8 ms between frames, ui code p95 1.5 ms, whole frame p95 3.2 ms |
| 6 form, 300 fields | wgpu | 122 fps, p95 11.2 ms, ui code p95 1.7 ms, whole frame p95 5.4 ms |
| 7 wires + pulses | glow | 18 fps; ui code 0.14 ms, tessellation alone 3.5 ms, the rest is llvmpipe rasterising |
| 7 wires + pulses | wgpu | 20 fps; ui code 0.13 ms, tessellation alone 2.9 ms |
| 8 note, 50 000 chars | glow / wgpu | 0.46 / 0.48 ms per key median, 0.87 / 1.23 ms worst |

`--idle-check 10` (the real app, hidden main window), release:

| Renderer | CPU | Wake-ups/s | RSS | Private | Threads | Painted | Result |
|---|---|---|---|---|---|---|---|
| none (no display) | 0.00 % | 0.3 | 7 MB | 1 MB | 3 | 0 | OK |
| glow on llvmpipe | 0.00 % | 0.3 | 99 MB | 35 MB | 12 | 0 | OK |
| wgpu on llvmpipe (Vulkan) | 0.00 % | 0.3 | 137 MB | 41 MB | 24 | 0 | OK (memory over, software renderer) |

**Where the 114 MB came from.** The phase 2 handoff saw 114 MB RSS in a debug build. In a release build with
glow it is 99 MB, of which 47 MB is `libLLVM` and 10 MB `libgallium` (Mesa's llvmpipe compiles shaders with LLVM
on the CPU) and 8 MB our own binary's pages, all shared file pages. The app's own memory is 35 MB, about 19 MB
of it heap (fonts, the glyph atlas, egui's state). A real GPU driver does not load LLVM, so the real desktops
will show the number that counts. `--idle-check` now prints the private part on Linux and does not fail the
memory budget when the renderer is a software one.

## Hyprland, 2026-11-24

Run by the user with a local Claude Code session, which checked the click-through spike in depth and stopped there
when it failed. Only check 2 was recorded; the others were not reported.

| Spike | Renderer | Result |
|---|---|---|
| 2 click-through | glow | caught 0 normal / 0 through: **no valid result**. Dolphin had focus most of the run, so the clicks probably landed on the other screen |
| 2 click-through | wgpu | caught 7 normal / **22 through**: **failed**. Too many to be the state switching a moment late |

What the local session found:

* A Wayland protocol trace shows both renderers sending `wl_surface.set_input_region` with an empty region when
  click-through starts, and with none when it ends. So the app asks correctly.
* A scripted pointer move did not reliably change focus, so the hover tests it tried prove nothing either way and
  were dropped.
* winit 0.30's `set_cursor_hittest` sets the region and does not commit the surface (read in this session). An
  input region is double-buffered Wayland state: it only applies on the next `wl_surface.commit`, which here is
  the next painted frame. The Python app sets the empty region before its window is first shown (the dim, the
  HUD) or through Qt, which commits. This does not explain 22 caught clicks with a frame every 250 ms, but it is
  the one difference between the two apps found so far.
* The `no_focus` rule is not the fix: `modules/doodle.py` notes that on Hyprland it also stops the mouse reaching
  the window.

Not reported yet: overlay, no focus, file drop, idle, form, wires, note, `--idle-check`.

## Windows 11

_Not run yet. The remaining checks are folded into the Hello tray verification at the end of phase 3 (D26)._

## Layer-shell overlay (fix track F2), headless Sway, 2026-12-03

Two spikes, both Linux only, both ending with a `| ... |` row:

* `--spike layer`: a standalone host (smithay-client-toolkit, its own egui context, egui_glow over EGL, no eframe):
  a dim layer surface on every screen with a small toolbar, a note to type into, a file drop target, click-through
  switched every 4 s, then hidden and shown again five times, then 8 s of idle measuring.
* `--spike layer-shared`: the design D83 picked. The same surfaces made on winit's own Wayland connection and drawn
  inside eframe's pass through the vendored hook (`eframe::external`), one note shared by both screens.

`LUM_SPIKE_LAYER` (`top` or `overlay`), `LUM_SPIKE_ZONE` (`-1` or `0`) and `LUM_SPIKE_KEYBOARD` (`on_demand` or
`exclusive`) try the variants. `LUM_SPIKE_DRIVE=1` makes the spike click by itself through a wlr virtual pointer
(each click lands in the same instant as the switch, the hardest case), which is how this container ran them.

Measured here: Sway 1.9 headless with two outputs (1280x800 at scale 1, 1024x768 at scale 1.5), llvmpipe, release
build, typing sent with `wtype`.

| Spike | Variant | Click-through | First show | Show again | Idle CPU / wake-ups / frames | RSS (private) | Typing |
|---|---|---|---|---|---|---|---|
| layer | top, zone -1, on_demand | exact, 0 leaked | 44 ms | 28 ms median, 40 ms worst | 0.00 % / 0.1 / 0 | 146 MB (53 MB) | reached the note |
| layer | overlay, zone -1, on_demand | exact, 0 leaked | 60 ms | 26 ms median, 34 ms worst | 0.00 % / 0.1 / 0 | 146 MB | reached the note |
| layer | top, zone 0, on_demand | exact, 0 leaked | 44 ms | 26 ms median, 33 ms worst | 0.00 % / 0.1 / 0 | 146 MB | reached the note |
| layer | top, zone -1, exclusive | exact, 0 leaked | 56 ms | 24 ms median, 32 ms worst | 0.00 % / 0.1 / 0 | 142 MB | reached the note |
| layer-shared | top, zone -1, on_demand | exact, 0 leaked | | | 0.00 % / 0.1 / 0 | 142 MB (45 MB) | 12 characters, either screen |

What the spikes found:

* **Click-through is exact.** The input region is set and the surface committed in the same call, so a click sent
  in the same instant as the switch already goes the new way. Today's windows need a repaint for that (winit does
  not commit), which the quick fix now asks for (`lum_ui::window::click_through`).
* **Layer surfaces are not windows.** `swaymsg -t get_tree` lists none of them, so window binds (`movewindow`,
  `resizewindow`), tiling and window rules have nothing to act on. Hyprland must still confirm SUPER + drag.
* **Fractional scaling is sharp**: `wp_fractional_scale_v1` gives 1.5, the buffer is drawn at one and a half times the size and
  `wp_viewport` maps it to 1024x768 (pictures checked with `grim`).
* **Hiding means destroying.** Attaching no buffer to hide a layer surface races wlroots' configure ("A configure
  is sent to an uninitialized wlr_layer_surface_v1") and ends the connection. Destroying the layer surface and
  making it again costs 24 to 28 ms median, under the 50 ms budget.
* **Sharing winit's connection needs care.** winit only reads the socket for its own queue and never wakes egui
  for ours, so a thread joins in the reading. Waking egui on `read`'s count repainted for ever: libwayland counts
  `wl_display.delete_id`, and EGL makes one with every swap. wayland-client's queue waker (`poll_dispatch_pending`)
  fires only for events of ours.
* **Memory** is llvmpipe's: about 90 MB of the RSS is the software renderer's libraries, as in the earlier Xvfb runs.
  The private part (45 to 53 MB) is the number to compare, and it is under the overlay-open budget of 150 MB RSS.
* **Not measurable here**: file drops (no file manager to drag from), blur through a Hyprland layer rule,
  Caelestia's bar above or below, SUPER + drag on Hyprland, the exclusive-keyboard pointer problem of Hyprland
  discussion 14136. Those are the user's checks below.
* **`wayapp` was not tried**: it opens its own Wayland connection and loop, draws with wgpu only, brings a second
  smithay-client-toolkit (0.21) and declares its licence only as a file. It could not share module state with the
  rest of the app (D19) any better than the standalone spike.

### The user's check (Hyprland, two monitors)

Nothing here changes the desktop: the spikes' surfaces go when they end, and nothing is written to `~/.config`.

```bash
cd luminescent-rs && cargo build --release -p luminescent
```

```bash
export LUMINESCENT_HOME=$(mktemp -d); for s in layer layer-shared; do ./target/release/luminescent --spike $s --secs 90 2>&1 | tee -a ~/layer-spike.txt; done
```

While each runs: keep the mouse still for the idle part it names, then SUPER + left drag and SUPER + right drag on
the dim and on the note (nothing may move or resize), click outside the toolbar while click-through is on (it must
reach the window below), click into the note and type, drop a file from the file manager onto the note (`layer`),
and look at where Caelestia's bar is: above the dim or under it. In a second terminal, while one runs:

```bash
hyprctl layers | grep -B2 -A6 luminescent
```

Then the variants, one at a time, watching the bar and the keyboard:

```bash
for v in LUM_SPIKE_LAYER=overlay LUM_SPIKE_ZONE=0 LUM_SPIKE_KEYBOARD=exclusive; do env $v ./target/release/luminescent --spike layer --secs 60 2>&1 | tee -a ~/layer-spike.txt; done
```

For blur, add a layer rule for the namespace `luminescent-overlay` with blur on to your Hyprland config in the
form it uses (for example `layerrule = blur, luminescent-overlay`; take it out again after), run `--spike layer`
and check the dim blurs what is behind it. Paste `~/layer-spike.txt` back.

Windows 11 is not affected (no SUPER + drag, `WS_EX_TRANSPARENT` applies at once) and keeps its windows; the quick
fix is the only change there. Check that a doodle does not block clicks once drawing ends (below, in PROGRESS.md).
