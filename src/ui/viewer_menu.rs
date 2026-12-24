//! Right-click menu of the viewer: zoom, then bookmark, folder and path of the media under the mouse.

use super::theme::Tip as _;
use super::*;
use crate::app::{HK_FIT, HK_ZOOM_100, HK_ZOOM_200};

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
        use crate::i18n::tr;
        theme::menu(ui, 238.0);
        let z = app.view.zoom;
        let fit = app.view.fit_auto;
        for (icon, a, on) in [
            ("corners-out", &HK_FIT, fit),
            ("magnifying-glass", &HK_ZOOM_100, !fit && (z - 1.0).abs() < 1e-3),
            ("magnifying-glass-plus", &HK_ZOOM_200, !fit && (z - 2.0).abs() < 1e-3),
        ] {
            if theme::item_on(ui, icon, tr(a.label), &app.hotkeys.text(a), on).clicked() {
                (a.run)(app, &ui.ctx().clone());
            }
        }
        for which in app.view.menu_slots.clone() {
            let Some(v) = (if which == 0 { &app.a } else { &app.b }).as_ref().map(|c| c.version.clone()) else {
                continue;
            };
            theme::menu_line(ui);
            theme::heading(ui, Some(which), &v.name);
            let on = app.mark_of(&v).is_some();
            let icon = if on { "star-fill" } else { "star" };
            let r =
                ui.add_enabled_ui(app.projects.active().is_some(), |ui| theme::item(ui, icon, bookmark_label(on), ""));
            if r.inner.tip_disabled(tr("Les bookmarks sont gardés dans un projet")).clicked() {
                app.toggle_slot_bookmark(which);
            }
            if theme::item(ui, "folder-open", tr("Ouvrir le dossier"), "").clicked() {
                open_folder(&v.path);
            }
            if theme::item(ui, "copy", tr("Copier le chemin"), "").clicked() {
                ui.ctx().copy_text(shown_path(folder_of(&v.path)));
            }
        }
    });
}
