//! Keyboard shortcuts.

use super::*;

// ====================================================================== shortcuts
pub(super) fn shortcuts(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let pressed = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
    if pressed(Key::Comma, Modifiers::COMMAND) && app.settings_win.is_none() {
        app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 2));
    }
    if ctx.egui_wants_keyboard_input() || app.annot.text_prompt.is_some() || app.settings_win.is_some() {
        return;
    }
    let none = Modifiers::NONE;
    if pressed(Key::F, Modifiers::COMMAND) {
        let on = !app.layout.viewer_full;
        set_viewer_full(app, &ctx, on);
    }
    if pressed(Key::Space, none) {
        app.toggle_play();
    }
    if pressed(Key::ArrowRight, Modifiers::SHIFT) {
        app.step(10);
    }
    if pressed(Key::ArrowLeft, Modifiers::SHIFT) {
        app.step(-10);
    }
    if pressed(Key::ArrowRight, none) {
        app.step(1);
    }
    if pressed(Key::ArrowLeft, none) {
        app.step(-1);
    }
    if pressed(Key::Home, none) {
        app.stop();
        let lo = app.lo();
        app.set_frame(lo);
    }
    if pressed(Key::End, none) {
        app.stop();
        let hi = app.hi();
        app.set_frame(hi);
    }
    if pressed(Key::X, Modifiers::ALT) {
        app.play.inp = None;
        app.play.out = None;
        app.request();
    }
    if pressed(Key::Z, Modifiers::COMMAND) {
        app.undo_shape();
    }
    // Ctrl+C: copy the viewport as displayed (zoom kept); Ctrl+Shift+C: the image at 100 %.
    // egui passes Ctrl+C as a "Copy" event, not as a key. Ignored when a text field has focus (return above):
    // the selected text is copied normally.
    let shift = ctx.input(|i| i.modifiers.shift);
    let full = pressed(Key::C, Modifiers::COMMAND | Modifiers::SHIFT);
    let copy = ctx.input_mut(|i| {
        let n = i.events.len();
        i.events.retain(|e| !matches!(e, egui::Event::Copy));
        i.events.len() != n
    }) || pressed(Key::C, Modifiers::COMMAND);
    if app.a.is_some() {
        if full || (copy && shift) {
            app.copy_view(&ctx);
        } else if copy {
            app.copy_viewport(&ctx);
        }
    }
    for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].into_iter().enumerate() {
        if pressed(k, Modifiers::COMMAND) {
            app.set_mode(MODES[i].0);
        }
    }
    if pressed(Key::I, none) {
        app.play.inp = Some(app.play.frame);
        if app.play.out.map(|o| o < app.play.frame).unwrap_or(false) {
            app.play.out = None;
        }
        app.request();
    }
    if pressed(Key::O, none) {
        app.play.out = Some(app.play.frame);
        if app.play.inp.map(|i| i > app.play.frame).unwrap_or(false) {
            app.play.inp = None;
        }
        app.request();
    }
    if pressed(Key::P, none) {
        app.probe.on = !app.probe.on;
        app.probe.text.clear();
    }
    if pressed(Key::F, none) {
        app.view.need_fit = true;
    }
    if pressed(Key::Num1, none) {
        zoom_center(app, 1.0);
    }
    if pressed(Key::Num2, none) {
        zoom_center(app, 2.0);
    }
    if pressed(Key::H, none) {
        // all -> frame number only -> nothing -> all
        if app.view.hud && app.view.hud_info {
            app.view.hud_info = false;
        } else if app.view.hud {
            app.view.hud = false;
        } else {
            app.view.hud = true;
            app.view.hud_info = true;
        }
    }
    if pressed(Key::Escape, none) {
        // Esc: first leave the annotation tool, then full screen
        if app.annot.tool.is_none() && app.annot.draft.is_none() {
            set_viewer_full(app, &ctx, false);
        }
        app.annot.tool = None;
        app.annot.draft = None;
    }
    if pressed(Key::A, none) {
        // A: toggles image (RGB) <-> alpha only
        // A: RGB -> A -> checkerboard -> RGB
        app.view.chan = match app.view.chan {
            8 => 16,
            16 => 0,
            _ => 8,
        };
    }
    for (k, t) in [(Key::E, "ellipse"), (Key::R, "rect"), (Key::W, "arrow"), (Key::D, "free"), (Key::T, "text")] {
        if pressed(k, none) {
            app.annot.tool = Some(t);
            if t == "rect" || t == "ellipse" || t == "arrow" || t == "text" {
                app.annot.shape_kind = t;
            }
        }
    }
    if pressed(Key::OpenBracket, none) {
        app.jump_annot(-1);
    }
    if pressed(Key::CloseBracket, none) {
        app.jump_annot(1);
    }
    if pressed(Key::ArrowUp, none) {
        app.cycle_b(1);
    }
    if pressed(Key::ArrowDown, none) {
        app.cycle_b(-1);
    }
}

pub(super) fn zoom_center(app: &mut App, z: f32) {
    // zoom around the view's center: the center of the displayed image stays in the center
    let k = z / app.view.zoom.max(1e-6);
    app.view.pan *= k;
    app.view.zoom = z;
    app.view.fit_auto = false;
}
