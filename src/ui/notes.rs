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
            .desired_rows(2)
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
    // the PDF button goes right of the "+ Note" line, side by side
    let pdf_label = crate::i18n::tr("Visualiser/Exporter PDF");
    let mut preview = false;
    let pdf_button = |ui: &mut egui::Ui| {
        ui.small_button(pdf_label).on_hover_text(crate::i18n::tr("Voir le PDF de la review, puis l'exporter")).clicked()
    };
    ui.horizontal(|ui| {
        if ui
            .small_button(crate::i18n::tr("+ Note"))
            .on_hover_text(crate::i18n::tr("Nouvelle note sur cette frame, sans dessin"))
            .clicked()
        {
            app.add_text_note();
        }
        // above the list: always visible, however long the list; the export happens from the preview
        if has_notes {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| preview = pdf_button(ui));
        }
    });
    if preview {
        app.preview_review();
    }
    ui.add_space(6.0);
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
    let mut pick: Option<String> = None;
    let list_h = ui.available_height().max(60.0);
    let mut go: Option<(String, i64)> = None;
    let mut delete: Option<String> = None;
    let mut typed: Option<(String, String)> = None;
    let mut range: Option<(String, i64, i64)> = None;
    let bounds = app.a.as_ref().map(|c| (c.first(), c.last())).unwrap_or((i64::MIN, i64::MAX));
    egui::ScrollArea::vertical().id_salt("annlist").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
        for (id, a, b, mut text, images) in notes {
            let sel = app.notes.selected.as_deref() == Some(id.as_str());
            // flat card: one uniform background, no outline; the selected one is tinted, with an amber bar
            // on the left (the color of the notes' bars on the timeline)
            let frame = egui::Frame::NONE
                .inner_margin(egui::Margin { left: 9, right: 6, top: 5, bottom: 6 })
                .fill(if sel { CARD_SEL } else { CARD });
            let card = frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                let head = ui.horizontal(|ui| {
                    // first and last frames: typed (click) or dragged
                    // compact: the fields, the timecode and the two icons fit a narrow panel
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.spacing_mut().interact_size.x = 16.0;
                    ui.spacing_mut().button_padding = vec2(3.0, 1.0);
                    let (mut na, mut nb) = (a, b);
                    let r_in = ui
                        .add(egui::DragValue::new(&mut na).speed(0.2).range(bounds.0..=bounds.1))
                        .on_hover_text(crate::i18n::tr("Première frame de la note (clic : taper)"));
                    ui.label("–");
                    let r_out = ui
                        .add(egui::DragValue::new(&mut nb).speed(0.2).range(bounds.0..=bounds.1))
                        .on_hover_text(crate::i18n::tr("Dernière frame de la note (clic : taper)"));
                    // typing or dragging a frame field of another note selects it
                    if !sel && [&r_in, &r_out].iter().any(|r| r.gained_focus() || r.drag_started()) {
                        go = Some((id.clone(), a));
                    }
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icons::flat_button(ui, "close_box", vec2(22.0, 22.0), crate::i18n::tr("Supprimer la note"))
                            .clicked()
                        {
                            delete = Some(id.clone());
                        }
                        // file picker (Windows); files can also be dropped on the card
                        if cfg!(windows)
                            && icons::flat_button(
                                ui,
                                "add_image",
                                vec2(22.0, 22.0),
                                crate::i18n::tr("Joindre une image de référence (ou la glisser-déposer sur la note)"),
                            )
                            .clicked()
                        {
                            pick = Some(id.clone());
                        }
                    });
                });
                // a click anywhere on the card's title line (fields and icons included) selects the note
                if !sel && ui.rect_contains_pointer(head.response.rect) && ui.input(|i| i.pointer.primary_clicked()) {
                    go = Some((id.clone(), a));
                }
                // the comment is part of the card: no field of its own, same background
                let te = ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .frame(egui::Frame::NONE)
                        .background_color(Color32::TRANSPARENT)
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
                // reference images: thumbnails (click: enlarge, right-click: remove)
                if !images.is_empty() {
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
                    });
                }
            });
            if sel {
                let r = card.response.rect;
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(r.min, egui::pos2(r.min.x + crate::timeline::BAR_H, r.max.y)),
                    0.0,
                    crate::timeline::NOTE_BAR,
                );
            }
            app.notes.images.card_rects.push((id.clone(), card.response.rect));
            if sel && app.notes.reveal {
                card.response.scroll_to_me(None);
                app.notes.reveal = false;
            }
            // same gap as the panel margin on the sides (8 px)
            ui.add_space(8.0 - ui.spacing().item_spacing.y);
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
    if let Some(id) = delete {
        app.delete_note(&id);
    }
    if let Some(n) = view {
        app.notes.images.viewing = Some(n);
    }
    if let Some((id, n)) = unlink {
        app.remove_note_image(&id, &n);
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
/// Note card background, and the selected card's (tinted toward the amber of the timeline bars).
const CARD: Color32 = Color32::from_rgb(42, 43, 49);
const CARD_SEL: Color32 = Color32::from_rgb(52, 49, 38);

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
