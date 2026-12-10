//! Keyboard shortcuts: dispatch of the actions declared to the hotkey manager (`app/hotkeys.rs`).

use super::*;
use crate::app::{Hotkeys, Scope};

// ====================================================================== shortcuts
pub(super) fn shortcuts(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    Hotkeys::dispatch(app, &ctx, Scope::Always);
    if ctx.egui_wants_keyboard_input() || app.annot.text_prompt.is_some() || app.settings_win.is_some() {
        return;
    }
    // F with the pointer over the Cryptomatte outliner: find the selection there (elsewhere: fit the image)
    let over_outliner =
        app.outliner.open && app.outliner.rect.zip(ctx.pointer_hover_pos()).is_some_and(|(r, p)| r.contains(p));
    if over_outliner && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F)) {
        app.outliner.find = true;
    }
    Hotkeys::dispatch(app, &ctx, Scope::Viewer);
}
