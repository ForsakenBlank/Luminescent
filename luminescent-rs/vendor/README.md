# Vendored crates

## eframe 0.37.0

A copy of [eframe](https://crates.io/crates/eframe) 0.37.0 as published (MIT or Apache-2.0, the licence texts are
from the egui repository at that tag), used through `[patch.crates-io]` in the workspace `Cargo.toml`. It has one
small change so the app can draw some immediate viewports itself: Luminescent's overlay windows become
wlr-layer-shell surfaces on Wayland (decision D83 in `rust-rewrite-plan/ARCHITECTURE.md`), and winit can not make
those. Every changed line is marked with a `// Luminescent:` comment.

What changed:

* `src/native/external.rs` (new): `ExternalViewports` (the app's host says which viewports it claims and draws
  them), `ExternalGl` (eframe's GL config, context and painter, lent for the drawing) and
  `set_external_viewports` to install the host.
* `src/native/glow_integration.rs`: the closure in `set_immediate_viewport_renderer` asks the host first. For a
  claimed viewport it lends the GL context (taking it out of the not-current slot if it is there), sets
  `current_viewport = None` so eframe makes the context current on its own window again before its next paint,
  and returns without opening a winit window.
* `src/native/mod.rs` and `src/lib.rs`: export the new module (glow only, not on the web).
* `src/native/external.rs` also keeps every mouse button press of eframe's windows as its Linux input code with
  whether SUPER was held (`take_raw_buttons`; `logo_held` says it for the keys), and `src/native/epi_integration.rs` feeds it from
  `on_window_event` before egui-winit sees the event. egui-winit folds the side buttons into two and drops the
  rest, which the keybind recorder needs.

Only the glow renderer has the hook. With `--features wgpu` (or `--renderer wgpu`) the host stays off and the
overlay uses normal windows, as before.

To move to a new eframe version: copy the new crate from `~/.cargo/registry/src/*/eframe-<version>/` over this
folder (leave out `.cargo-ok`, `.cargo_vcs_info.json`, `Cargo.lock` and `Cargo.toml.orig`), put back the licence
files and `external.rs`, redo the small edits above (search the old copy for `Luminescent:`), then run
the app on a Wayland desktop with "Draw the overlay as a desktop layer" on (open the overlay, a note, a toast; on a
headless Sway, `swaymsg -t get_tree` must list none of them) and the usual checks. If eframe ever gets a
way to draw a viewport without a winit window, drop this folder and the patch.
