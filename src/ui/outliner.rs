//! Cryptomatte outliner window: object / material names of the manifest as a collapsible hierarchy, filter,
//! selection.

use super::theme::Tip as _;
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
    let win = OsWindow::new("crypto_outliner", "Cryptomatte", vec2(300.0, 492.0), vec2(270.0, 260.0)).icon("shapes");
    let open = win.show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            // F over this window: find the selection in the list (elsewhere: fit the image)
            if !ui.ctx().egui_wants_keyboard_input()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F))
            {
                app.outliner.find = true;
            }
            ui.horizontal(|ui| {
                // image listed, A or B, like the export source (one at a time); hidden with one image loaded
                if app.b.is_some() {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let mut chosen = None;
                    for (s, ok) in app.outliner_sources() {
                        let which = match s {
                            OutlinerSource::A => 0,
                            OutlinerSource::B => 1,
                            OutlinerSource::Both => continue,
                        };
                        let t = theme::slot_name(which);
                        let tip = if ok {
                            crate::tf!("Lister les noms de l'image {t}", "List the names of image {t}")
                        } else {
                            crate::tf!("Image {t} : pas de Cryptomatte", "Image {t}: no Cryptomatte")
                        };
                        let r = ui.add_enabled_ui(ok, |ui| theme::slot_toggle(ui, which, s == source, 28.0)).inner;
                        if r.tip(&tip).tip_disabled(&tip).clicked() && s != source {
                            chosen = Some(s);
                        }
                    }
                    if let Some(s) = chosen {
                        app.outliner.source = Some(s);
                        app.sync_crypto_looks();
                    }
                    ui.add_space(4.0);
                }
                if let Some(cur) = &cur {
                    let mut pick = None;
                    let w = ui.available_width();
                    theme::combo("outliner_layer").selected_text(cur).width(w).truncate().show_ui(ui, |ui| {
                        for l in &layers {
                            if ui.selectable_label(l == cur, l).clicked() {
                                pick = Some(l.clone());
                            }
                        }
                    });
                    if let Some(l) = pick {
                        app.outliner_set_layer(l);
                    }
                }
            });
            let Some(cur) = cur.clone() else {
                let src = if source == OutlinerSource::B { "B" } else { "A" };
                theme::hint(ui, crate::tf!("Image {src} : pas de Cryptomatte", "Image {src}: no Cryptomatte"));
                return;
            };
            let w = ui.available_width();
            theme::search(ui, &mut app.outliner.filter, crate::i18n::tr("Filtrer les noms…"), w);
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
                // selection count on the same line
                let n = app.outliner.selected.get(&cur).map(|s| s.len()).unwrap_or(0);
                ui.spacing_mut().item_spacing.x = 4.0;
                theme::dim(ui, crate::tf!("{count} · Sélection : {n}", "{count} · Selection: {n}"));
                theme::help(ui, crate::i18n::tr("Avec la pipette, clic : sélectionner l'objet · Ctrl / Maj + clic : ajouter ou retirer · clic sur le fond : tout désélectionner · F (pointeur sur cette fenêtre) : retrouver la sélection dans la liste"));
            });
            if total == 0 {
                theme::hint(
                    ui,
                    crate::i18n::tr("Pas de manifeste dans le fichier : les noms ne sont pas connus (la vue et la pipette donnent les ID)."),
                );
                return;
            }
            mode_bar(app, ui);
            let row_h = 24.0;
            let foot_h = 28.0 - 8.0 + theme::H;
            let mut pick: Option<(usize, bool, bool)> = None;
            let mut fold: Option<(String, bool)> = None;
            let mut hover: Option<String> = None;
            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]).max_height((ui.available_height() - foot_h).max(60.0));
            if find {
                let first = rows.iter().position(|r| r.id.is_some() && r.selected == RowSel::All);
                if let Some(i) = first.or_else(|| rows.iter().position(|r| r.selected != RowSel::None)) {
                    // centered in the list
                    let step = row_h;
                    let y = i as f32 * step - (ui.available_height() - foot_h - step) / 2.0;
                    area = area.vertical_scroll_offset(y.max(0.0));
                }
            }
            ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            area.show_rows(ui, row_h, rows.len(), |ui, range| {
                for (i, r) in rows.iter().enumerate().skip(range.start).take(range.len()) {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let p = ui.painter();
                    let bg = match r.selected {
                        RowSel::All => Some(theme::SEL),
                        RowSel::Part => Some(Color32::from_gray(0x29)),
                        RowSel::None if resp.hovered() => Some(theme::RAISE),
                        RowSel::None => None,
                    };
                    if let Some(bg) = bg {
                        p.rect_filled(rect, theme::R, bg);
                    }
                    // under the color picker
                    if r.picked.is_some() {
                        p.rect_stroke(rect, theme::R, Stroke::new(1.0, theme::TX2), egui::StrokeKind::Inside);
                    }
                    let x0 = rect.left() + 8.0 + r.depth as f32 * 16.0;
                    // fold arrow
                    let arrow = Rect::from_min_size(pos2(x0, rect.top()), vec2(10.0, row_h));
                    if r.group {
                        let icon = if r.folded { "caret-right" } else { "caret-down" };
                        icons::draw_sized(p, arrow, icon, 10.0, theme::TX3);
                    }
                    // objects: their color takes the place of the arrow
                    let x = arrow.right() + 8.0;
                    // the color of the ID in the false-color view
                    if let Some(id) = r.id {
                        let c = crate::cryptomatte::id_color(id).map(|v| (v * 255.0 + 0.5) as u8);
                        let sw = Rect::from_center_size(arrow.center(), vec2(10.0, 10.0));
                        p.rect_filled(sw, 2.0, Color32::from_rgb(c[0], c[1], c[2]));
                    }
                    let mut text = r.label.clone();
                    if r.group {
                        text += &format!("  ({})", r.count);
                    }
                    if let Some(cov) = r.picked {
                        text += &format!("   {:.0} %", cov * 100.0);
                    }
                    let color = if r.id.is_some() { theme::TX } else { theme::TX2 };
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
                    let resp = resp.tip(tip);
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
            });
            selection_actions(app, ui, &cur);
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

/// Display of the selection.
fn mode_bar(app: &mut App, ui: &mut egui::Ui) {
    use crate::cryptomatte::LookMode;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let names = LookMode::ALL.map(|m| crate::i18n::tr(m.label()));
        let cur = LookMode::ALL.iter().position(|m| *m == app.outliner.mode).unwrap_or(0);
        if let Some(i) = theme::segments(ui, ui.available_width() - 26.0, &names, cur) {
            app.set_crypto_mode(LookMode::ALL[i]);
        }
        theme::help(ui, crate::i18n::tr("Surligner : sélection dans ses couleurs, le reste assombri. Isoler : sélection seule, le reste en noir transparent. Matte : matte blanc de la sélection, alpha = couverture, utilisable comme roto en superposition A / B."));
    });
}

/// Copy of the names and clear, at the bottom of the window.
fn selection_actions(app: &mut App, ui: &mut egui::Ui, layer: &str) {
    let n = app.outliner.selected.get(layer).map(|s| s.len()).unwrap_or(0);
    let tr = crate::i18n::tr;
    footer(ui, |ui| {
        ui.add_enabled_ui(n > 0, |ui| {
            let copy = theme::icon_text(ui, "copy", tr("Copier les noms"));
            let tip = tr("Copie les noms sélectionnés (séparés par des virgules, comme la matte list de Nuke)");
            if copy.tip(tip).clicked() {
                ui.ctx().copy_text(app.crypto_selection_text(layer));
            }
            right(ui, |ui| {
                let clear = theme::icon_text(ui, "", tr("Désélectionner"));
                if clear.tip(tr("Vide la sélection")).clicked() {
                    app.crypto_clear(layer);
                }
            });
        });
    });
}
