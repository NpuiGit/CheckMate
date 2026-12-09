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
    let frames: Vec<(i64, String)> =
        app.store.notes(&path).notes.iter().map(|n| (n.frame_in, note_summary(n))).collect();
    let list_h = (ui.available_height() - 36.0).max(60.0);
    egui::ScrollArea::vertical().id_salt("annlist").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
        for (f, t) in frames {
            if ui.selectable_label(f == app.play.frame, t).clicked() {
                app.stop();
                app.set_frame(f);
            }
        }
    });
    if ui.button(crate::i18n::tr("Exporter la review (PNG + notes)…")).clicked() {
        pick_export(app);
    }
}

/// One line per note: "1029 : text" (or "1029–1036 : …"), the drawn texts or the shape count when it has no text.
pub(crate) fn note_summary(n: &crate::annotations::Note) -> String {
    let range =
        if n.frame_out > n.frame_in { format!("{}–{}", n.frame_in, n.frame_out) } else { n.frame_in.to_string() };
    let body = if !n.text.trim().is_empty() {
        n.text.trim().replace('\n', " ")
    } else {
        let texts: Vec<String> = n.shapes.iter().filter(|s| s.kind == "text").filter_map(|s| s.text.clone()).collect();
        if texts.is_empty() {
            crate::tf!("{} forme(s)", "{} shape(s)", n.shapes.len())
        } else {
            texts.join("; ")
        }
    };
    format!("{range} : {body}")
}
