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
            ui.separator();
            let row_h = 20.0;
            egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, row_h, rows.len(), |ui, range| {
                for r in &rows[range] {
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::hover());
                    let p = ui.painter();
                    if r.picked.is_some() {
                        p.rect_filled(rect, 3.0, Color32::from_rgb(30, 70, 130));
                    } else if resp.hovered() {
                        p.rect_filled(rect, 3.0, Color32::from_gray(45));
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
                    resp.on_hover_text(format!("{}\nID {:08x}", r.name, r.id.to_bits()));
                }
            });
        });
    if !open {
        app.outliner.open = false;
    }
}
