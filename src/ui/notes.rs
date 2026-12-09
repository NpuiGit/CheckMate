//! Notes panel.

use super::*;

// ====================================================================== notes
pub(super) fn notes_panel(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::tr("Notes de review")).strong());
    let Some(path) = app.notes_path() else {
        ui.label("—");
        return;
    };
    let title = app.a.as_ref().map(|a| a.version.name.clone()).unwrap_or_default();
    ui.label(RichText::new(title).color(A_C));
    let r = ui.add(
        egui::TextEdit::multiline(&mut app.notes.text)
            .desired_rows(6)
            .desired_width(f32::INFINITY)
            .hint_text(crate::i18n::tr("Remarques générales sur cette version…")),
    );
    if r.changed() {
        app.notes.dirty = Some(std::time::Instant::now());
    }
    if r.lost_focus() {
        app.save_note();
    }
    ui.add_space(4.0);
    ui.label(crate::i18n::tr("Notes :"));
    let frames: Vec<(String, i64, String)> =
        app.store.notes(&path).notes.iter().map(|n| (n.id.clone(), n.frame_in, n.summary())).collect();
    let list_h = (ui.available_height() - 36.0).max(60.0);
    egui::ScrollArea::vertical().id_salt("annlist").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
        for (id, f, t) in frames {
            let sel = app.notes.selected.as_deref() == Some(id.as_str());
            let r = ui.selectable_label(sel, t);
            if sel && app.notes.reveal {
                r.scroll_to_me(None);
                app.notes.reveal = false;
            }
            if r.clicked() {
                app.go_to_note(&id, f);
            }
        }
    });
    if ui.button(crate::i18n::tr("Exporter la review (PNG + notes)…")).clicked() {
        pick_export(app);
    }
}
