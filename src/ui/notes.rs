//! Notes panel: general note of the version, then one card per review note (frame or range, timecode, text).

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
            .desired_rows(3)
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
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Notes :"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button(crate::i18n::tr("+ Note"))
                .on_hover_text(crate::i18n::tr("Nouvelle note sur cette frame, sans dessin"))
                .clicked()
            {
                app.add_text_note();
            }
        });
    });
    let notes: Vec<(String, i64, i64, String)> =
        app.store.notes(&path).notes.iter().map(|n| (n.id.clone(), n.frame_in, n.frame_out, n.text.clone())).collect();
    let list_h = (ui.available_height() - 36.0).max(60.0);
    let mut go: Option<(String, i64)> = None;
    let mut toggle: Option<(String, i64)> = None;
    let mut delete: Option<String> = None;
    let mut typed: Option<(String, String)> = None;
    egui::ScrollArea::vertical().id_salt("annlist").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
        for (id, a, b, mut text) in notes {
            let sel = app.notes.selected.as_deref() == Some(id.as_str());
            let frame = egui::Frame::group(ui.style())
                .inner_margin(6)
                .fill(if sel { Color32::from_rgb(52, 52, 40) } else { Color32::from_gray(32) })
                .stroke(Stroke::new(1.0, if sel { Color32::from_rgb(255, 190, 0) } else { Color32::from_gray(55) }));
            let card = frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    let range = if b > a { format!("{a}–{b}") } else { a.to_string() };
                    let head = format!("{range}  ·  {}", app.timecode(a));
                    let r = ui.add(egui::Label::new(RichText::new(head).strong()).sense(Sense::click()));
                    if r.on_hover_text(crate::i18n::tr("Aller à la note (re-clic : désélectionner)")).clicked() {
                        toggle = Some((id.clone(), a));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::button(ui, "trash", vec2(20.0, 18.0), false, crate::i18n::tr("Supprimer la note"))
                            .clicked()
                        {
                            delete = Some(id.clone());
                        }
                    });
                });
                let te = ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .desired_rows(2)
                        .desired_width(f32::INFINITY)
                        .hint_text(crate::i18n::tr("Commentaire…")),
                );
                if sel && app.notes.focus_text {
                    te.request_focus();
                    app.notes.focus_text = false;
                }
                if te.changed() {
                    typed = Some((id.clone(), text.clone()));
                }
                if te.gained_focus() && !sel {
                    go = Some((id.clone(), a));
                }
                if te.lost_focus() {
                    app.notes.dirty = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
                }
            });
            if sel && app.notes.reveal {
                card.response.scroll_to_me(None);
                app.notes.reveal = false;
            }
            ui.add_space(4.0);
        }
    });
    if let Some((id, t)) = typed {
        app.set_note_text(&id, &t);
    }
    if let Some((id, f)) = go {
        app.go_to_note(&id, f);
    }
    if let Some((id, f)) = toggle {
        app.toggle_note(&id, f);
    }
    if let Some(id) = delete {
        app.delete_note(&id);
    }
    if ui.button(crate::i18n::tr("Exporter la review (PNG + notes)…")).clicked() {
        pick_export(app);
    }
}
