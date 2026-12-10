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
    let has_notes = !app.store.notes(&path).notes.is_empty();
    // the PDF button goes right of the "Notes" line, or on its own line under it when the panel is too narrow
    let pdf_label = crate::i18n::tr("Visualiser et exporter PDF");
    let text_w = |ui: &egui::Ui, t: &str| {
        ui.painter().layout_no_wrap(t.into(), egui::TextStyle::Button.resolve(ui.style()), Color32::WHITE).size().x
    };
    let pad = 2.0 * ui.spacing().button_padding.x + ui.spacing().item_spacing.x;
    let one_line = !has_notes
        || text_w(ui, crate::i18n::tr("Notes :"))
            + text_w(ui, crate::i18n::tr("+ Note"))
            + text_w(ui, pdf_label)
            + 3.0 * pad
            + 8.0
            <= ui.available_width();
    let mut preview = false;
    let pdf_button = |ui: &mut egui::Ui| {
        ui.small_button(pdf_label).on_hover_text(crate::i18n::tr("Voir le PDF de la review, puis l'exporter")).clicked()
    };
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Notes :"));
        if ui
            .small_button(crate::i18n::tr("+ Note"))
            .on_hover_text(crate::i18n::tr("Nouvelle note sur cette frame, sans dessin"))
            .clicked()
        {
            app.add_text_note();
        }
        // above the list: always visible, however long the list; the export happens from the preview
        if has_notes && one_line {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| preview = pdf_button(ui));
        }
    });
    if has_notes && !one_line {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| preview = pdf_button(ui));
    }
    if preview {
        app.preview_review();
    }
    let notes: Vec<(String, i64, i64, String, Vec<String>)> = app
        .store
        .notes(&path)
        .notes
        .iter()
        .map(|n| (n.id.clone(), n.frame_in, n.frame_out, n.text.clone(), n.images.clone()))
        .collect();
    app.notes.images.card_rects.clear();
    let mut view: Option<String> = None;
    let mut unlink: Option<(String, String)> = None;
    let mut paste: Option<String> = None;
    let mut pick: Option<String> = None;
    let list_h = ui.available_height().max(60.0);
    let mut go: Option<(String, i64)> = None;
    let mut toggle: Option<(String, i64)> = None;
    let mut delete: Option<String> = None;
    let mut typed: Option<(String, String)> = None;
    let mut range: Option<(String, i64, i64)> = None;
    let bounds = app.a.as_ref().map(|c| (c.first(), c.last())).unwrap_or((i64::MIN, i64::MAX));
    egui::ScrollArea::vertical().id_salt("annlist").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
        for (id, a, b, mut text, images) in notes {
            let sel = app.notes.selected.as_deref() == Some(id.as_str());
            let frame = egui::Frame::group(ui.style())
                .inner_margin(6)
                .fill(if sel { Color32::from_rgb(52, 52, 40) } else { Color32::from_gray(32) })
                .stroke(Stroke::new(1.0, if sel { Color32::from_rgb(255, 190, 0) } else { Color32::from_gray(55) }));
            let card = frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    // first and last frames: typed (click) or dragged
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let (mut na, mut nb) = (a, b);
                    let r_in = ui
                        .add(egui::DragValue::new(&mut na).speed(0.2).range(bounds.0..=bounds.1))
                        .on_hover_text(crate::i18n::tr("Première frame de la note (clic : taper)"));
                    ui.label("–");
                    ui.add(egui::DragValue::new(&mut nb).speed(0.2).range(bounds.0..=bounds.1))
                        .on_hover_text(crate::i18n::tr("Dernière frame de la note (clic : taper)"));
                    if (na, nb) != (a, b) {
                        // the edited end pushes the other one
                        if na > nb {
                            if r_in.changed() {
                                nb = na;
                            } else {
                                na = nb;
                            }
                        }
                        range = Some((id.clone(), na, nb));
                    }
                    let r = ui.add(egui::Label::new(RichText::new(app.timecode(a)).strong()).sense(Sense::click()));
                    if r.on_hover_text(crate::i18n::tr("Aller à la note")).clicked() {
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
                // reference images: thumbnails (click: enlarge, right-click: remove), add buttons
                ui.horizontal_wrapped(|ui| {
                    for name in &images {
                        let r = match app.note_texture(name) {
                            Some(t) => {
                                let s = t.resolution_vec2();
                                let size = vec2(s.x * THUMB_H / s.y.max(1.0), THUMB_H);
                                ui.add(egui::Image::new((t.id(), size)).sense(Sense::click()))
                            }
                            None => ui.add(egui::Spinner::new().size(THUMB_H * 0.6)),
                        };
                        let r = r.on_hover_text(crate::i18n::tr("Clic : agrandir — clic droit : retirer l'image"));
                        if r.clicked() {
                            view = Some(name.clone());
                        }
                        if r.secondary_clicked() {
                            unlink = Some((id.clone(), name.clone()));
                        }
                    }
                    // add buttons on the selected note only (the others stay compact)
                    if !sel {
                        return;
                    }
                    if cfg!(windows)
                        && ui
                            .small_button(crate::i18n::tr("Image…"))
                            .on_hover_text(crate::i18n::tr(
                                "Joindre une image de référence (ou la glisser-déposer sur la note)",
                            ))
                            .clicked()
                    {
                        pick = Some(id.clone());
                    }
                    if ui
                        .small_button(crate::i18n::tr("Coller"))
                        .on_hover_text(crate::i18n::tr("Joindre l'image du presse-papiers"))
                        .clicked()
                    {
                        paste = Some(id.clone());
                    }
                });
            });
            app.notes.images.card_rects.push((id.clone(), card.response.rect));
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
    if let Some((id, a, b)) = range {
        app.set_note_range(&id, a, b, true);
    }
    if let Some((id, f)) = go {
        app.go_to_note(&id, f);
    }
    if let Some((id, f)) = toggle {
        app.go_to_note(&id, f);
    }
    if let Some(id) = delete {
        app.delete_note(&id);
    }
    if let Some(n) = view {
        app.notes.images.viewing = Some(n);
    }
    if let Some((id, n)) = unlink {
        app.remove_note_image(&id, &n);
    }
    if let Some(id) = paste {
        app.paste_note_image(&id);
    }
    if let Some(id) = pick {
        pick_note_images(app, &id);
    }
    image_window(app, ui.ctx());
    review_preview_window(app, ui.ctx());
}

/// Height of the reference image thumbnails in a note card.
const THUMB_H: f32 = 48.0;

/// File picker for reference images (Windows).
fn pick_note_images(app: &mut App, id: &str) {
    #[cfg(windows)]
    {
        if let Some(files) = rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Images de référence"))
            .add_filter("Images", &["jpg", "jpeg", "png", "tif", "tiff", "bmp", "webp"])
            .pick_files()
        {
            app.import_note_images(id, files);
        }
    }
    #[cfg(not(windows))]
    let _ = (app, id);
}

/// Reference image shown enlarged.
fn image_window(app: &mut App, ctx: &egui::Context) {
    let Some(name) = app.notes.images.viewing.clone() else { return };
    let tex = app.note_texture(&name);
    let mut open = true;
    egui::Window::new(crate::i18n::tr("Image de référence"))
        .id(egui::Id::unique("note_image_view"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(vec2(820.0, 520.0))
        .show(ctx, |ui| match tex {
            Some(t) => {
                ui.add(egui::Image::new(&t).shrink_to_fit());
            }
            None => {
                ui.spinner();
            }
        });
    if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.notes.images.viewing = None;
    }
}
