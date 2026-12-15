//! Cryptomatte outliner window: object / material names of the manifest as a collapsible hierarchy, filter,
//! selection.

use super::*;
use crate::app::{OutlinerSource, RowSel};

/// Floating window, like the scopes; follows A (B in B mode).
pub fn outliner_window(app: &mut App, ctx: &egui::Context) {
    if !app.outliner.open {
        return;
    }
    let (layers, cur) = app.outliner_layers();
    // A + B was a choice of the old menu: one image at a time now
    if app.outliner.source == Some(OutlinerSource::Both) {
        app.outliner.source = Some(OutlinerSource::A);
        app.sync_crypto_looks();
    }
    let source = app.outliner_source();
    let win = OsWindow::new("crypto_outliner", "Cryptomatte", vec2(420.0, 520.0), vec2(240.0, 180.0));
    let open = win.show(ctx, |ui| {
            let grey = Color32::from_gray(160);
            // F over this window: find the selection in the list (elsewhere: fit the image)
            if !ui.ctx().egui_wants_keyboard_input()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F))
            {
                app.outliner.find = true;
            }
            ui.horizontal(|ui| {
                // image listed, A or B, like the export source (one at a time); hidden with one image loaded
                if app.b.is_some() {
                    ui.label(RichText::new(crate::i18n::tr("Image")).color(grey));
                    let mut chosen = None;
                    for (s, ok) in app.outliner_sources() {
                        let (t, col) = match s {
                            OutlinerSource::A => ("A", A_C),
                            OutlinerSource::B => ("B", B_C),
                            OutlinerSource::Both => continue,
                        };
                        let tip = if ok {
                            crate::tf!("Lister les noms de l'image {t}", "List the names of image {t}")
                        } else {
                            crate::tf!("Image {t} : pas de Cryptomatte", "Image {t}: no Cryptomatte")
                        };
                        let r = ui.add_enabled_ui(ok, |ui| crate::ui::ab_button(ui, t, s == source, col, &tip)).inner;
                        if r.clicked() && s != source {
                            chosen = Some(s);
                        }
                    }
                    if let Some(s) = chosen {
                        app.outliner.source = Some(s);
                        app.sync_crypto_looks();
                    }
                    ui.add_space(10.0);
                }
                if let Some(cur) = &cur {
                    ui.label(RichText::new(crate::i18n::tr("Calque")).color(grey));
                    let mut pick = None;
                    ui.add_enabled_ui(layers.len() > 1, |ui| {
                        egui::ComboBox::from_id_salt("outliner_layer").selected_text(cur).show_ui(ui, |ui| {
                            for l in &layers {
                                if ui.selectable_label(l == cur, l).clicked() {
                                    pick = Some(l.clone());
                                }
                            }
                        });
                    });
                    if let Some(l) = pick {
                        app.outliner_set_layer(l);
                    }
                }
            });
            let Some(cur) = cur.clone() else {
                let src = if source == OutlinerSource::B { "B" } else { "A" };
                ui.label(RichText::new(crate::tf!(
                    "Image {src} : pas de Cryptomatte",
                    "Image {src}: no Cryptomatte"
                ))
                .color(grey));
                return;
            };
            ui.add(
                egui::TextEdit::singleline(&mut app.outliner.filter)
                    .hint_text(crate::i18n::tr("Filtrer les noms…"))
                    .desired_width(f32::INFINITY),
            );
            // F over the window: the selected objects unfolded, the list scrolled to the first one
            let find = std::mem::take(&mut app.outliner.find);
            if find {
                app.outliner_unfold_selected(&cur);
            }
            let (rows, total, n_match) = app.outliner_rows(&cur);
            ui.horizontal(|ui| {
                let count = if app.outliner.filter.trim().is_empty() {
                    crate::tf!("{total} noms", "{total} names")
                } else {
                    crate::tf!("{n_match} / {total} noms", "{n_match} / {total} names")
                };
                ui.label(RichText::new(count).color(grey));
                // selection count on the same line
                let n = app.outliner.selected.get(&cur).map(|s| s.len()).unwrap_or(0);
                ui.label(RichText::new("·").color(grey));
                ui.label(RichText::new(crate::tf!("Sélection : {n}", "Selection: {n}")).color(grey)).on_hover_text(
                    crate::i18n::tr("Avec la pipette, clic : sélectionner l'objet · Ctrl / Maj + clic : ajouter ou retirer · clic sur le fond : tout désélectionner · F (pointeur sur cette fenêtre) : retrouver la sélection dans la liste"),
                );
            });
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
            let mut pick: Option<(usize, bool, bool)> = None;
            let mut fold: Option<(String, bool)> = None;
            let mut hover: Option<String> = None;
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if find {
                let first = rows.iter().position(|r| r.id.is_some() && r.selected == RowSel::All);
                if let Some(i) = first.or_else(|| rows.iter().position(|r| r.selected != RowSel::None)) {
                    // centered in the list
                    let step = row_h + ui.spacing().item_spacing.y;
                    let y = i as f32 * step - (ui.available_height() - step) / 2.0;
                    area = area.vertical_scroll_offset(y.max(0.0));
                }
            }
            area.show_rows(ui, row_h, rows.len(), |ui, range| {
                for (i, r) in rows.iter().enumerate().skip(range.start).take(range.len()) {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let p = ui.painter();
                    let bg = match r.selected {
                        RowSel::All => Some(Color32::from_rgb(30, 90, 170)),
                        RowSel::Part => Some(Color32::from_rgb(32, 52, 82)),
                        RowSel::None if resp.hovered() => Some(Color32::from_gray(45)),
                        RowSel::None => None,
                    };
                    if let Some(bg) = bg {
                        p.rect_filled(rect, 3.0, bg);
                    }
                    // under the color picker
                    if r.picked.is_some() {
                        p.rect_stroke(rect, 3.0, Stroke::new(1.5, Color32::from_rgb(120, 190, 255)), egui::StrokeKind::Inside);
                    }
                    let x0 = rect.left() + 4.0 + r.depth as f32 * 14.0;
                    // fold arrow
                    let arrow = Rect::from_min_size(pos2(x0, rect.top()), vec2(14.0, row_h));
                    if r.group {
                        let c = arrow.center();
                        let pts = if r.folded {
                            vec![pos2(c.x - 3.0, c.y - 4.5), pos2(c.x + 3.5, c.y), pos2(c.x - 3.0, c.y + 4.5)]
                        } else {
                            vec![pos2(c.x - 4.5, c.y - 3.0), pos2(c.x + 4.5, c.y - 3.0), pos2(c.x, c.y + 3.5)]
                        };
                        p.add(egui::Shape::convex_polygon(pts, Color32::from_gray(170), Stroke::NONE));
                    }
                    let mut x = arrow.right() + 2.0;
                    // the color of the ID in the false-color view
                    if let Some(id) = r.id {
                        let c = crate::cryptomatte::id_color(id).map(|v| (v * 255.0 + 0.5) as u8);
                        let sw = Rect::from_center_size(pos2(x + 6.0, rect.center().y), vec2(12.0, 12.0));
                        p.rect_filled(sw, 2.0, Color32::from_rgb(c[0], c[1], c[2]));
                        x += 16.0;
                    }
                    let mut text = r.label.clone();
                    if r.group {
                        text += &format!("  ({})", r.count);
                    }
                    if let Some(cov) = r.picked {
                        text += &format!("   {:.0} %", cov * 100.0);
                    }
                    let color = if r.id.is_some() { Color32::from_gray(225) } else { Color32::from_gray(185) };
                    p.text(pos2(x, rect.center().y), Align2::LEFT_CENTER, text, FontId::proportional(13.0), color);
                    let mut tip = r.name.clone();
                    if let Some(id) = r.id {
                        tip += &format!("\nID {:08x}", id.to_bits());
                    }
                    tip += "\n";
                    tip += if r.group {
                        crate::i18n::tr("Clic : sélectionner le groupe · Ctrl + clic : ajouter ou retirer · Maj + clic : sélectionner jusqu'ici · flèche ou double-clic : replier · Maj + clic sur la flèche : avec tous les sous-groupes")
                    } else {
                        crate::i18n::tr("Clic : sélectionner · Ctrl + clic : ajouter ou retirer · Maj + clic : sélectionner jusqu'ici")
                    };
                    if resp.hovered() {
                        hover = Some(r.path.clone());
                    }
                    let resp = resp.on_hover_text(tip);
                    let on_arrow = resp.interact_pointer_pos().is_some_and(|q| arrow.contains(q));
                    if r.group && (resp.double_clicked() || (resp.clicked() && on_arrow)) {
                        // Shift: the sub-groups too
                        fold = Some((r.path.clone(), ui.input(|i| i.modifiers.shift)));
                    } else if resp.clicked() {
                        let m = ui.input(|i| i.modifiers);
                        pick = Some((i, m.shift, m.command));
                    }
                }
            });
            // the viewer highlights the hovered row (drawn there next frame)
            if hover != app.outliner.hover {
                app.outliner.hover = hover;
                ui.ctx().request_repaint();
            }
            if let Some((path, all)) = fold {
                app.outliner_fold(&cur, &path, all);
            } else if let Some((i, shift, ctrl)) = pick {
                app.outliner_click(&cur, &rows, i, shift, ctrl);
            }
        });
    if !open {
        app.outliner.open = false;
    }
}

/// Selection: display mode on the left; copy of the names and clear on the right (another kind of action).
fn selection_bar(app: &mut App, ui: &mut egui::Ui, layer: &str) {
    use crate::cryptomatte::LookMode;
    let n = app.outliner.selected.get(layer).map(|s| s.len()).unwrap_or(0);
    let wide = ui.horizontal(|ui| {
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
        // actions on the selection, apart on the right; on their own row when the window is too narrow
        let room = ui.available_width() > 200.0;
        if room {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                selection_actions(app, ui, layer, n);
                ui.separator();
            });
        }
        room
    });
    if !wide.inner {
        let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            selection_actions(app, ui, layer, n)
        });
    }
}

/// Copy of the names and clear, right to left (Deselect, then Copy).
fn selection_actions(app: &mut App, ui: &mut egui::Ui, layer: &str, n: usize) {
    ui.add_enabled_ui(n > 0, |ui| {
        if ui
            .small_button(crate::i18n::tr("Désélectionner"))
            .on_hover_text(crate::i18n::tr("Vide la sélection"))
            .clicked()
        {
            app.crypto_clear(layer);
        }
        if ui
            .small_button(crate::i18n::tr("Copier"))
            .on_hover_text(crate::i18n::tr(
                "Copie les noms sélectionnés (séparés par des virgules, comme la matte list de Nuke)",
            ))
            .clicked()
        {
            ui.ctx().copy_text(app.crypto_selection_text(layer));
        }
    });
}
