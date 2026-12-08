//! Raccourcis clavier.

use super::*;

// ====================================================================== raccourcis
pub(super) fn shortcuts(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let pressed = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
    if pressed(Key::Comma, Modifiers::COMMAND) && app.settings_win.is_none() {
        app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 2));
    }
    if ctx.egui_wants_keyboard_input() || app.text_prompt.is_some() || app.settings_win.is_some() {
        return;
    }
    let none = Modifiers::NONE;
    if pressed(Key::F, Modifiers::COMMAND) {
        let on = !app.viewer_full;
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
        app.inp = None;
        app.out = None;
        app.request();
    }
    if pressed(Key::Z, Modifiers::COMMAND) {
        app.undo_shape();
    }
    // Ctrl+C : copier l'image affichée (egui transmet Ctrl+C comme événement « Copy », pas comme touche).
    // Ignoré quand un champ texte a le focus (retour plus haut) : le texte sélectionné est copié normalement.
    let copy = ctx.input_mut(|i| {
        let n = i.events.len();
        i.events.retain(|e| !matches!(e, egui::Event::Copy));
        i.events.len() != n
    }) || pressed(Key::C, Modifiers::COMMAND);
    if copy && app.a.is_some() {
        crate::export::copy_view(app, &ctx);
    }
    for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].into_iter().enumerate() {
        if pressed(k, Modifiers::COMMAND) {
            app.set_mode(MODES[i].0);
        }
    }
    if pressed(Key::I, none) {
        app.inp = Some(app.frame);
        if app.out.map(|o| o < app.frame).unwrap_or(false) {
            app.out = None;
        }
        app.request();
    }
    if pressed(Key::O, none) {
        app.out = Some(app.frame);
        if app.inp.map(|i| i > app.frame).unwrap_or(false) {
            app.inp = None;
        }
        app.request();
    }
    if pressed(Key::P, none) {
        app.probe_on = !app.probe_on;
        app.probe_text.clear();
    }
    if pressed(Key::F, none) {
        app.need_fit = true;
    }
    if pressed(Key::Num1, none) {
        zoom_center(app, 1.0);
    }
    if pressed(Key::Num2, none) {
        zoom_center(app, 2.0);
    }
    if pressed(Key::H, none) {
        // tout -> n° de frame seul -> rien -> tout
        if app.hud && app.hud_info {
            app.hud_info = false;
        } else if app.hud {
            app.hud = false;
        } else {
            app.hud = true;
            app.hud_info = true;
        }
    }
    if pressed(Key::Escape, none) {
        // Échap : d'abord quitter l'outil d'annotation, puis le plein écran
        if app.tool.is_none() && app.draft.is_none() {
            set_viewer_full(app, &ctx, false);
        }
        app.tool = None;
        app.draft = None;
    }
    if pressed(Key::A, none) {
        // A : bascule image (RVB) <-> alpha seul
        // A : RVB -> A -> damier -> RVB
        app.view_chan = match app.view_chan {
            8 => 16,
            16 => 0,
            _ => 8,
        };
    }
    for (k, t) in [(Key::E, "ellipse"), (Key::R, "rect"), (Key::W, "arrow"), (Key::D, "free"), (Key::T, "text")] {
        if pressed(k, none) {
            app.tool = Some(t);
            if t == "rect" || t == "ellipse" || t == "arrow" {
                app.shape_kind = t;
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
    // zoom autour du centre de la vue : le centre de l'image affichée reste au centre
    let k = z / app.zoom.max(1e-6);
    app.pan *= k;
    app.zoom = z;
    app.fit_auto = false;
}
