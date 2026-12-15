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
    Hotkeys::dispatch(app, &ctx, Scope::Viewer);
}
