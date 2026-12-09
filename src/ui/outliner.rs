//! Cryptomatte outliner window: object / material names of the manifest, with a filter.

use super::*;

/// Floating window, like the scopes; follows A (B in B mode).
pub fn outliner_window(app: &mut App, ctx: &egui::Context) {
    if !app.outliner.open {
        return;
    }
    let mut open = true;
    let (layers, cur) = app.outliner_layers();
    let which = app.outliner_slot();
    egui::Window::new(win_title("Cryptomatte"))
        .id(egui::Id::unique("crypto_outliner"))
        .open(&mut open)
        .default_size(vec2(320.0, 460.0))
        .min_size(vec2(220.0, 160.0))
        .resizable(true)
        .show(ctx, |ui| {
            let grey = Color32::from_gray(160);
            let src = if which == 1 { "B" } else { "A" };
            let Some(cur) = cur else {
                ui.label(RichText::new(crate::tf!(
                    "Image {src} : pas de Cryptomatte",
                    "Image {src}: no Cryptomatte"
                ))
                .color(grey));
                return;
            };
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::tf!("Image {src}", "Image {src}")).color(grey));
                let mut pick = None;
                ui.add_enabled_ui(layers.len() > 1, |ui| {
                    egui::ComboBox::from_id_salt("outliner_layer").selected_text(&cur).show_ui(ui, |ui| {
                        for l in &layers {
                            if ui.selectable_label(*l == cur, l).clicked() {
                                pick = Some(l.clone());
                            }
                        }
                    });
                });
                if let Some(l) = pick {
                    app.outliner.layer = l;
                }
            });
            ui.add(
                egui::TextEdit::singleline(&mut app.outliner.filter)
                    .hint_text(crate::i18n::tr("Filtrer les noms…"))
                    .desired_width(f32::INFINITY),
            );
            let (rows, total) = app.outliner_rows(&cur);
            let count = if app.outliner.filter.trim().is_empty() {
                crate::tf!("{total} noms", "{total} names")
            } else {
                let n = rows.len();
                crate::tf!("{n} / {total} noms", "{n} / {total} names")
            };
            ui.label(RichText::new(count).color(grey));
            if total == 0 {
                ui.label(
                    RichText::new(crate::i18n::tr(
                        "Pas de manifeste dans le fichier : les noms ne sont pas connus (la vue et la pipette donnent les ID).",
                    ))
                    .color(grey),
                );
                return;
            }
            selection_bar(app, ui, &cur);
            ui.separator();
            let row_h = 20.0;
            let mut clicked: Option<(u32, crate::app::Pick)> = None;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, rows.len(), |ui, range| {
                for r in &rows[range] {
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let p = ui.painter();
                    if r.selected {
                        p.rect_filled(rect, 3.0, Color32::from_rgb(30, 90, 170));
                    } else if resp.hovered() {
                        p.rect_filled(rect, 3.0, Color32::from_gray(45));
                    }
                    // under the color picker
                    if r.picked.is_some() {
                        p.rect_stroke(rect, 3.0, Stroke::new(1.5, Color32::from_rgb(120, 190, 255)), egui::StrokeKind::Inside);
                    }
                    // the color of the ID in the false-color view
                    let c = crate::cryptomatte::id_color(r.id).map(|v| (v * 255.0 + 0.5) as u8);
                    let sw = Rect::from_center_size(pos2(rect.left() + 12.0, rect.center().y), vec2(12.0, 12.0));
                    p.rect_filled(sw, 2.0, Color32::from_rgb(c[0], c[1], c[2]));
                    let mut text = r.name.clone();
                    if let Some(cov) = r.picked {
                        text += &format!("   {:.0} %", cov * 100.0);
                    }
                    p.text(
                        pos2(rect.left() + 24.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        text,
                        FontId::proportional(13.0),
                        Color32::from_gray(225),
                    );
                    let resp = resp.on_hover_text(format!(
                        "{}\nID {:08x}\n{}",
                        r.name,
                        r.id.to_bits(),
                        crate::i18n::tr("Clic : sélectionner · Ctrl / Maj + clic : ajouter ou retirer")
                    ));
                    if resp.clicked() {
                        let m = ui.input(|i| i.modifiers);
                        let how = if m.shift || m.command { crate::app::Pick::Toggle } else { crate::app::Pick::Replace };
                        clicked = Some((r.id.to_bits(), how));
                    }
                }
            });
            if let Some((id, how)) = clicked {
                app.crypto_pick(&cur, Some(id), how);
            }
        });
    if !open {
        app.outliner.open = false;
    }
}

/// Selection: count, display mode, copy of the names, clear.
fn selection_bar(app: &mut App, ui: &mut egui::Ui, layer: &str) {
    use crate::cryptomatte::LookMode;
    let n = app.outliner.selected.get(layer).map(|s| s.len()).unwrap_or(0);
    ui.horizontal(|ui| {
        let grey = Color32::from_gray(160);
        ui.label(RichText::new(crate::tf!("Sélection : {n}", "Selection: {n}")).color(grey)).on_hover_text(
            crate::i18n::tr("Avec la pipette sur la vue Cryptomatte, clic : sélectionner l'objet · Ctrl / Maj + clic : ajouter ou retirer · clic sur le fond : tout désélectionner"),
        );
        let mut mode = None;
        for m in LookMode::ALL {
            let tip = match m {
                LookMode::Highlight => crate::i18n::tr("Sélection dans ses couleurs, le reste assombri"),
                LookMode::Isolate => crate::i18n::tr("Sélection seule, le reste en noir transparent"),
                LookMode::Matte => crate::i18n::tr(
                    "Matte blanc de la sélection, alpha = couverture : utilisable comme roto en superposition A / B",
                ),
            };
            if ui.selectable_label(app.outliner.mode == m, crate::i18n::tr(m.label())).on_hover_text(tip).clicked() {
                mode = Some(m);
            }
        }
        if let Some(m) = mode {
            app.set_crypto_mode(m);
        }
        ui.add_enabled_ui(n > 0, |ui| {
            if ui
                .small_button(crate::i18n::tr("Copier"))
                .on_hover_text(crate::i18n::tr("Copie les noms sélectionnés (séparés par des virgules, comme la matte list de Nuke)"))
                .clicked()
            {
                ui.ctx().copy_text(app.crypto_selection_text(layer));
            }
            if ui.small_button(crate::i18n::tr("Désélectionner")).on_hover_text(crate::i18n::tr("Vide la sélection")).clicked() {
                app.crypto_clear(layer);
            }
        });
    });
}
