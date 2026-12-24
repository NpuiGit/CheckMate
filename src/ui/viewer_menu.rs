//! Right-click menu of the viewer: zoom, then bookmark, folder and path of the media under the mouse.

use super::*;
use crate::app::{Action, HK_FIT, HK_ZOOM_100, HK_ZOOM_200};

/// Slots under a point of the viewer (`vi`: its half, side by side; `ip`: display coordinates): both when A and B are
/// mixed.
pub(super) fn slots_at(app: &App, vi: usize, ip: [f32; 2], wipe_c: [f32; 2]) -> Vec<usize> {
    let has_b = app.view.shown[1].is_some();
    match app.cmp.mode {
        Mode::B => vec![1],
        Mode::Side => vec![vi],
        Mode::Wipe if has_b => {
            let (_, n) = wipe_dir(app);
            vec![if (ip[0] - wipe_c[0]) * n.x + (ip[1] - wipe_c[1]) * n.y > 0.0 { 0 } else { 1 }]
        }
        Mode::Overlay | Mode::Diff if has_b => vec![0, 1],
        _ => vec![0],
    }
}

/// `slots`: media under the mouse, when it was right-clicked on this frame. The menu keeps them while it is open.
pub(super) fn viewer_menu(app: &mut App, resp: &egui::Response, slots: Option<Vec<usize>>) {
    if let Some(s) = slots {
        app.view.menu_slots = s;
    }
    resp.context_menu(|ui| {
        ui.set_min_width(210.0);
        let z = app.view.zoom;
        let fit = app.view.fit_auto;
        for (a, on) in [
            (&HK_FIT, fit),
            (&HK_ZOOM_100, !fit && (z - 1.0).abs() < 1e-3),
            (&HK_ZOOM_200, !fit && (z - 2.0).abs() < 1e-3),
        ] {
            if zoom_entry(app, ui, a, on).clicked() {
                (a.run)(app, &ui.ctx().clone());
                ui.close();
            }
        }
        for which in app.view.menu_slots.clone() {
            let Some(v) = (if which == 0 { &app.a } else { &app.b }).as_ref().map(|c| c.version.clone()) else {
                continue;
            };
            ui.separator();
            let (letter, col) = if which == 0 { ("A", A_C) } else { ("B", B_C) };
            ui.add(egui::Label::new(RichText::new(format!("{letter} · {}", v.name)).small().color(col)).truncate());
            let on = app.mark_of(&v).is_some();
            let r = ui.add_enabled(app.projects.active().is_some(), egui::Button::new(bookmark_label(on)));
            if r.on_disabled_hover_text(crate::i18n::tr("Les bookmarks sont gardés dans un projet")).clicked() {
                app.toggle_slot_bookmark(which);
                ui.close();
            }
            if ui.button(crate::i18n::tr("Ouvrir le dossier")).clicked() {
                open_folder(&v.path);
                ui.close();
            }
            if ui.button(crate::i18n::tr("Copier le chemin")).clicked() {
                ui.ctx().copy_text(shown_path(folder_of(&v.path)));
                ui.close();
            }
        }
    });
}

/// Zoom entry: ticked when active, its shortcut at the right.
fn zoom_entry(app: &App, ui: &mut egui::Ui, a: &Action, on: bool) -> egui::Response {
    let mut key = RichText::new(app.hotkeys.text(a));
    if on {
        // the usual grey can't be read on the blue of the active entry
        key = key.color(Color32::from_gray(225));
    }
    ui.add(egui::Button::selectable(on, crate::i18n::tr(a.label)).shortcut_text(key))
}
