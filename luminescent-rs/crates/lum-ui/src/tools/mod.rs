//! The everyday tools: each one a module with floating panels, an overlay page where there is one, and a box for
//! the dashboard. The logic they share with the command line and the tests lives in `lum-calc` and `lum-core`.

pub mod calculator;
pub mod clip;
pub mod colorpicker;
pub mod doodle;
pub mod draw;
pub mod edit;
pub mod frozen;
pub mod hint_bar;
pub mod notes;
pub mod overview;
pub mod qr;
pub mod reminders;
pub mod ring;
pub mod ruler;
pub mod screenshot;
pub mod snapper;
pub mod snippets;
pub mod textgrab;
pub mod timer;

use egui::{Context, Id};

use crate::dialog::{AskDialog, DialogWindow};

/// A dialog in a window of its own over the screen with the mouse, wherever the tool's panel is.
pub fn dialog_window(dialog: AskDialog) -> DialogWindow {
    let screens = crate::window::screens();
    let screen = crate::window::cursor_screen(&screens).or((!screens.is_empty()).then_some(0));
    DialogWindow::new(dialog, screen.map(|i| screens[i].clone()))
}

pub fn dialog_id(what: &str) -> Id {
    Id::unique(("lum-tool-dialog", what))
}

fn handed_id(tool: &'static str) -> Id {
    Id::unique(("lum-tool-picture", tool))
}

/// Gives `tool` a picture to work on (the screenshot tool, for its text or its codes). The tools do not know each
/// other, so they meet in the context's memory.
pub(crate) fn hand_over(ctx: &Context, tool: &'static str, picture: lum_screen::Frame) {
    ctx.data_mut(|d| d.insert_temp(handed_id(tool), std::sync::Arc::new(picture)));
    ctx.request_repaint();
}

pub(crate) fn handed(ctx: &Context, tool: &'static str) -> Option<std::sync::Arc<lum_screen::Frame>> {
    let id = handed_id(tool);
    ctx.data_mut(|d| {
        let got = d.get_temp(id);
        d.remove::<std::sync::Arc<lum_screen::Frame>>(id);
        got
    })
}

/// Wakes the UI for a repaint at `ms` from now (a debounced save, a fade).
pub fn repaint_in(ctx: &Context, ms: u64) {
    ctx.request_repaint_after(std::time::Duration::from_millis(ms));
}
