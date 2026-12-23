//! Right-hand toolbar (annotation, color picker, info…) and its menus.

use super::*;

// ====================================================================== annotation bar
/// Small triangle at a button's top right: a menu is available (long press / right-click).
pub(super) fn menu_mark(ui: &egui::Ui, r: Rect) {
    let (x, y) = (r.right() - 3.0, r.top() + 3.0);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![pos2(x - 6.0, y), pos2(x, y), pos2(x, y + 6.0)],
        Color32::from_gray(200),
        Stroke::NONE,
    ));
}

/// Long press (0.4 s) or right-click on a button: opens its menu.
/// Returns (normal click to handle, menu open).
pub(super) fn hold_menu(ui: &egui::Ui, resp: &egui::Response, id: &str) -> (bool, bool) {
    let (k_start, k_open, k_skip) =
        (egui::Id::unique((id, "start")), egui::Id::unique((id, "open")), egui::Id::unique((id, "skip")));
    let now = ui.input(|i| i.time);
    let mut open: bool = ui.data(|d| d.get_temp(k_open)).unwrap_or(false);
    let mut skip: bool = ui.data(|d| d.get_temp(k_skip)).unwrap_or(false);
    if resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
        let start: f64 = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(k_start, || now));
        if !open && now - start > 0.4 {
            open = true;
            skip = true;
        }
        ui.ctx().request_repaint();
    } else {
        ui.data_mut(|d| d.remove::<f64>(k_start));
    }
    if resp.secondary_clicked() {
        open = !open;
    }
    let mut clicked = resp.clicked();
    if clicked && skip {
        clicked = false;
    }
    if !resp.is_pointer_button_down_on() {
        skip = false;
    }
    if clicked {
        open = false;
    }
    ui.data_mut(|d| {
        d.insert_temp(k_open, open);
        d.insert_temp(k_skip, skip);
    });
    (clicked, open)
}

/// Menu next to a right-hand toolbar button (icon + label). Returns the chosen item.
pub(super) fn popup_menu(ui: &egui::Ui, id: &str, btn: Rect, items: &[(&str, &str)], cur: usize) -> Option<usize> {
    let k_open = egui::Id::unique((id, "open"));
    let mut pick = None;
    let resp = egui::Area::new(egui::Id::unique((id, "area")))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(pos2(btn.left() - 6.0, btn.top()))
        .constrain(true)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                let w = items
                    .iter()
                    .map(|(_, l)| {
                        ui.painter().layout_no_wrap(l.to_string(), FontId::proportional(14.0), Color32::WHITE).size().x
                    })
                    .fold(0.0, f32::max)
                    + 44.0;
                for (i, (icon, label)) in items.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(w.max(120.0), 28.0), Sense::click());
                    let bg = if i == cur {
                        Color32::from_rgb(30, 123, 242)
                    } else if resp.hovered() {
                        Color32::from_gray(60)
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(r, 4.0, bg);
                    icons::draw(
                        ui.painter(),
                        Rect::from_min_size(r.min + vec2(4.0, 4.0), vec2(20.0, 20.0)),
                        icon,
                        icons::FG,
                    );
                    ui.painter().text(
                        pos2(r.left() + 32.0, r.center().y),
                        Align2::LEFT_CENTER,
                        *label,
                        FontId::proportional(14.0),
                        Color32::WHITE,
                    );
                    if resp.clicked() {
                        pick = Some(i);
                    }
                }
            });
        })
        .response;
    let outside = ui.input(|i| i.pointer.any_pressed())
        && !resp.contains_pointer()
        && !btn.contains(ui.input(|i| i.pointer.interact_pos()).unwrap_or_default());
    if pick.is_some() || outside || ui.input(|i| i.key_pressed(Key::Escape)) {
        ui.data_mut(|d| d.insert_temp(k_open, false));
    }
    pick
}

/// Separator line between two toolbar groups.
pub(super) fn bar_sep(ui: &mut egui::Ui) {
    ui.add_space(6.0);
    let (r, _) = ui.allocate_exact_size(vec2(30.0, 2.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.5, Color32::from_gray(95)));
    ui.add_space(6.0);
}

pub(super) fn annot_bar(app: &mut App, ui: &mut egui::Ui) {
    let s = vec2(34.0, 30.0);
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let tip = app.hotkeys.tip(crate::i18n::tr("Naviguer"), &HK_LEAVE);
        if icons::button(ui, "hand", s, app.annot.tool.is_none(), &tip).clicked() {
            app.annot.tool = None;
        }
        // tool button tip: label and shortcut, both from the tool's action
        let tool_tip = |t: &str| tool_hotkey(t).map(|a| app.hotkeys.tip(crate::i18n::tr(a.label), a)).unwrap_or_default();
        let free_tip = tool_tip("free");
        let erase_tip = tool_tip("erase");
        for (k, tip) in [("free", free_tip.as_str()), ("shape", ""), ("erase", erase_tip.as_str())] {
            if k == "shape" {
                // square / ellipse / arrow / text in a single button: long press (or right-click) to choose
                let sk = app.annot.shape_kind;
                let tips = ["rect", "ellipse", "arrow", "text"].map(|t| (t, tool_tip(t)));
                let items = tips.each_ref().map(|(t, tip)| (*t, tip.as_str()));
                let cur = items.iter().position(|it| it.0 == sk).unwrap_or(0);
                let all = items.map(|it| it.1).join(", ");
                let tip = crate::tf!("{} — maintenir le clic (ou clic droit) pour choisir {}", "{} — hold the click (or right-click) to choose {}", items[cur].1, all);
                let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("shape_menu", "open")))).unwrap_or(false);
                let r = icons::button(ui, sk, s, app.annot.tool == Some(sk), if busy { "" } else { &tip });
                menu_mark(ui, r.rect);
                let (clicked, open) = hold_menu(ui, &r, "shape_menu");
                if clicked {
                    app.annot.tool = Some(sk);
                }
                if open {
                    if let Some(i) = popup_menu(ui, "shape_menu", r.rect, &items, cur) {
                        app.annot.shape_kind = items[i].0;
                        app.annot.tool = Some(items[i].0);
                        app.settings.set("view/shape", items[i].0);
                    }
                }
                continue;
            }
            if icons::button(ui, k, s, app.annot.tool == Some(k), tip).clicked() {
                app.annot.tool = Some(k);
            }
        }
        ui.add_space(6.0);
        color_palette_button(app, ui);
        ui.add(egui::DragValue::new(&mut app.annot.pen_width).range(1.0..=30.0).speed(0.1).max_decimals(0)).on_hover_text(crate::i18n::tr("Épaisseur du trait"));
        bar_sep(ui);
        if icons::button(ui, "eye", s, app.annot.show, crate::i18n::tr("Afficher / masquer les annotations")).clicked() {
            app.annot.show = !app.annot.show;
        }
        let tip = app.hotkeys.tip(crate::i18n::tr(HK_UNDO.label), &HK_UNDO);
        if icons::button(ui, "undo", s, false, &tip).clicked() {
            app.undo_shape();
        }
        let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("trash_menu", "open")))).unwrap_or(false);
        let tip = crate::i18n::tr("Effacer les annotations de cette frame — maintenir le clic (ou clic droit) pour effacer toutes les annotations");
        let r = icons::button(ui, "trash", s, false, if busy { "" } else { tip });
        menu_mark(ui, r.rect);
        let (clicked, open) = hold_menu(ui, &r, "trash_menu");
        if clicked {
            app.clear_shapes();
        }
        if open {
            let items = [("trash", crate::i18n::tr("Effacer cette frame")), ("trash_all", crate::i18n::tr("Effacer toutes les annotations"))];
            if let Some(i) = popup_menu(ui, "trash_menu", r.rect, &items, usize::MAX) {
                if i == 0 {
                    app.clear_shapes();
                } else {
                    app.annot.confirm_clear_all = true;
                }
            }
        }
        if app.annot.confirm_clear_all {
            confirm_clear_all(app, ui.ctx(), r.rect);
        }
        ui.add_space(6.0);
        // previous / next on one row: two half-buttons within the others' width, the pair centered like them
        let (row, _) = ui.allocate_exact_size(s, Sense::hover());
        let hw = (s.x - 2.0) / 2.0;
        for (d, tip) in [(-1i64, crate::i18n::tr("Frame annotée précédente ([)")), (1, crate::i18n::tr("Frame annotée suivante (])"))] {
            let x0 = if d < 0 { row.left() } else { row.right() - hw };
            let half = Rect::from_min_size(pos2(x0, row.top()), vec2(hw, s.y));
            // button without icon, triangle drawn at the other icons' size (not shrunk to half width)
            let r = ui.put(half, |ui: &mut egui::Ui| icons::button(ui, "", half.size(), false, tip));
            let c = r.rect.center();
            let (w, h) = (-6.5 * d as f32, 9.5);
            let pts = vec![pos2(c.x - w / 2.0, c.y), pos2(c.x + w / 2.0, c.y - h / 2.0), pos2(c.x + w / 2.0, c.y + h / 2.0)];
            ui.painter().add(egui::Shape::convex_polygon(pts, icons::FG, Stroke::NONE));
            if r.clicked() {
                app.jump_annot(d);
            }
        }
        bar_sep(ui);
        color_tools::cc_button(app, ui, s);
        probe_button(app, ui, s);
        let tip = if app.view.zebra_style == 1 {
            crate::i18n::tr("Zébras : bandes animées là où l'image est écrêtée aux bornes de son colorspace d'entrée, blanches sur les hautes lumières, cyan sur les noirs — clic droit pour choisir zébras ou aplats de couleur")
        } else {
            crate::i18n::tr("Zébras : aplat fuchsia là où les hautes lumières sont écrêtées aux bornes du colorspace d'entrée, cyan sur les noirs écrêtés — clic droit pour choisir zébras ou aplats de couleur")
        };
        let r = icons::button(ui, "zebra", s, app.view.zebra_on, tip);
        if r.clicked() {
            app.view.zebra_on = !app.view.zebra_on;
        }
        menu_mark(ui, r.rect);
        r.context_menu(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Type de zébras")).color(Color32::from_gray(170)));
            let mut z = app.view.zebra_style;
            ui.radio_value(&mut z, 1, crate::i18n::tr("Zébras animés"));
            ui.radio_value(&mut z, 2, crate::i18n::tr("Aplats de couleur (fuchsia / cyan)"));
            if z != app.view.zebra_style {
                app.view.zebra_style = z;
                app.view.zebra_on = true;
                app.settings.set("view/zebra_style", z as i64);
            }
            ui.separator();
            ui.label(RichText::new(crate::i18n::tr("Zones marquées")).color(Color32::from_gray(170)));
            if ui.checkbox(&mut app.view.zebra_high, crate::i18n::tr("Hautes lumières écrêtées")).changed() {
                app.view.zebra_on = true;
                app.settings.set("view/zebra_high", app.view.zebra_high);
            }
            if ui.checkbox(&mut app.view.zebra_low, crate::i18n::tr("Noirs écrêtés")).changed() {
                app.view.zebra_on = true;
                app.settings.set("view/zebra_low", app.view.zebra_low);
            }
        });
        crop_mask_button(app, ui, s);
        let tip = if app.meta.kind == 0 { crate::i18n::tr("Infos générales sur le ou les médias — maintenir le clic pour choisir Infos générales ou Métadonnées") } else { crate::i18n::tr("Métadonnées du ou des médias — maintenir le clic pour choisir Infos générales ou Métadonnées") };
        let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("info_menu", "open")))).unwrap_or(false);
        let r = icons::button(ui, "info", s, app.meta.open, if busy { "" } else { tip });
        menu_mark(ui, r.rect);
        let (clicked, open) = hold_menu(ui, &r, "info_menu");
        if clicked {
            app.meta.open = !app.meta.open;
        }
        if open {
            let items = [("info", crate::i18n::tr("Infos générales")), ("meta", crate::i18n::tr("Métadonnées"))];
            if let Some(i) = popup_menu(ui, "info_menu", r.rect, &items, app.meta.kind as usize) {
                app.meta.kind = i as u8;
                app.meta.open = true;
                app.settings.set("view/info_kind", i as i64);
            }
        }
        if app.meta.open && !open {
            if app.meta.kind == 0 {
                info_overlay(app, ui.ctx(), r.rect);
            } else {
                meta_overlay(app, ui.ctx(), r.rect);
            }
        }
        let has_crypto = [app.a.as_ref(), app.b.as_ref()].iter().flatten().any(|c| !c.crypto.is_empty());
        let tip = if has_crypto {
            crate::i18n::tr("Cryptomatte : liste des objets et matériaux de l'image, avec filtre")
        } else {
            crate::i18n::tr("Cryptomatte : pas de calque Cryptomatte dans A ou B")
        };
        let open = app.outliner.open;
        if ui.add_enabled_ui(has_crypto || open, |ui| icons::button(ui, "outliner", s, open, tip)).inner.clicked() {
            app.toggle_outliner();
        }
        let tip = crate::i18n::tr("Timecode HH:MM:SS:FF à la place du n° de frame (celui du média s'il existe, sinon 00:00:00:00 au début du shot)");
        let r = icons::button(ui, "tc", s, app.view.show_tc, tip);
        if r.clicked() {
            app.view.show_tc = !app.view.show_tc;
            app.settings.set("view/tc", app.view.show_tc);
        }
        menu_mark(ui, r.rect);
        r.context_menu(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Départ du timecode")).color(Color32::from_gray(170)));
            let mut z = app.play.tc_zero;
            ui.radio_value(&mut z, false, crate::i18n::tr("Timecode du média (métadonnées)"));
            ui.radio_value(&mut z, true, crate::i18n::tr("Depuis 00:00:00:00 (début du shot)"));
            if z != app.play.tc_zero {
                app.play.tc_zero = z;
                app.view.show_tc = true;
                app.settings.set("view/tc_zero", z);
                app.settings.set("view/tc", true);
                ui.close();
            }
        });
        bar_sep(ui);
        // copy: viewport as displayed or image at 100 %; hold / right-click to choose
        let (k_view, k_full) = (app.hotkeys.text(&HK_COPY_VIEWPORT), app.hotkeys.text(&HK_COPY_FULL));
        let labels = [
            app.hotkeys.tip(crate::i18n::tr("Copier le viewport"), &HK_COPY_VIEWPORT),
            app.hotkeys.tip(crate::i18n::tr("Copier l'image à 100 %"), &HK_COPY_FULL),
        ];
        let items = [("copy", labels[0].as_str()), ("copy_full", labels[1].as_str())];
        let cur = app.view.copy_full as usize;
        let tip = if app.view.copy_full {
            crate::tf!("Copier l'image affichée à 100 %, entière, sans tenir compte du zoom (annotations, n° de frame, mode de comparaison) — {}. Maintenir le clic (ou clic droit) pour copier le viewport", "Copy the displayed image at 100 %, whole, whatever the zoom (annotations, frame number, comparison mode) — {}. Hold the click (or right-click) to copy the viewport", k_full)
        } else {
            crate::tf!("Copier le viewport tel qu'affiché, zoom compris — {}. Maintenir le clic (ou clic droit) pour copier l'image à 100 %", "Copy the viewport as displayed, zoom included — {}. Hold the click (or right-click) to copy the image at 100 %", k_view)
        };
        let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("copy_menu", "open")))).unwrap_or(false);
        let r = icons::button(ui, items[cur].0, s, false, if busy { "" } else { &tip });
        menu_mark(ui, r.rect);
        let (clicked, open) = hold_menu(ui, &r, "copy_menu");
        let mut run = clicked.then_some(app.view.copy_full);
        if open {
            if let Some(i) = popup_menu(ui, "copy_menu", r.rect, &items, cur) {
                app.view.copy_full = i == 1;
                app.settings.set("view/copy_full", app.view.copy_full);
                run = Some(app.view.copy_full);
            }
        }
        match run {
            Some(true) => app.copy_view(&ui.ctx().clone()),
            Some(false) => app.copy_viewport(&ui.ctx().clone()),
            None => {}
        }
        let open = app.export_win.is_some();
        let tip = crate::i18n::tr("Exporter une vidéo (MP4 / ProRes) : source, taille, cadence, plage, son…");
        if icons::button(ui, "export", s, open, tip).clicked() {
            if open {
                app.export_win = None;
            } else {
                app.export_win = Some(crate::export_ui::ExportWin::open(app));
            }
        }
    });
}

/// Color picker and scopes in a single button: a click toggles the function shown, right-click or long press chooses it.
fn probe_button(app: &mut App, ui: &mut egui::Ui, s: Vec2) {
    let scopes = app.probe.button_scopes;
    let scopes_open = app.scopes_win.is_some();
    let (icon, on, tip) = if scopes {
        let tip = crate::i18n::tr("Scopes : parade RVB, waveform, vecteurscope, histogramme de l'image affichée — clic droit (ou maintenir le clic) pour choisir Pipette ou Scopes");
        ("scope", scopes_open, tip.to_string())
    } else {
        let tip = crate::i18n::tr("Pipette : valeurs du pixel sous la souris — clic droit (ou maintenir le clic) pour choisir Pipette ou Scopes");
        ("probe", app.probe.on, app.hotkeys.tip(tip, &HK_PROBE))
    };
    let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("probe_menu", "open")))).unwrap_or(false);
    let r = icons::button(ui, icon, s, on, if busy { "" } else { &tip });
    menu_mark(ui, r.rect);
    let (clicked, open) = hold_menu(ui, &r, "probe_menu");
    if clicked {
        if !scopes {
            app.toggle_probe();
        } else if scopes_open {
            app.scopes_win = None;
        } else {
            app.scopes_win = Some(crate::scopes::ScopesWin::open(app));
        }
    }
    if open {
        let items = [("probe", crate::i18n::tr("Pipette")), ("scope", crate::i18n::tr("Scopes"))];
        // choosing turns the function on; the other one is left as it is
        match popup_menu(ui, "probe_menu", r.rect, &items, scopes as usize) {
            Some(0) => {
                app.probe.button_scopes = false;
                if !app.probe.on {
                    app.toggle_probe();
                }
            }
            Some(_) => {
                app.probe.button_scopes = true;
                if app.scopes_win.is_none() {
                    app.scopes_win = Some(crate::scopes::ScopesWin::open(app));
                }
            }
            None => {}
        }
    }
}

/// Crop mask button: click shows / hides it, right-click chooses the ratio, the darkness and recenters the frame.
fn crop_mask_button(app: &mut App, ui: &mut egui::Ui, s: Vec2) {
    let label = app.crop.label();
    let tip = app.hotkeys.tip(
        &crate::tf!(
            "Masque de recadrage ({}) : aperçu du plan recadré à un autre format — clic droit pour choisir le ratio, la couleur et l'opacité. Maj + glisser dans l'image déplace le cadre, Maj + molette le zoome, Maj + double-clic le recentre",
            "Crop mask ({}): preview of the shot reframed to another format — right-click to choose the ratio, the colour and the opacity. Shift + drag in the image moves the frame, Shift + wheel zooms it, Shift + double-click recenters it",
            label
        ),
        &crate::app::HK_CROP,
    );
    let r = icons::button(ui, "crop_mask", s, app.crop.on, &tip);
    if r.clicked() {
        app.crop.on = !app.crop.on;
    }
    menu_mark(ui, r.rect);
    // stays open while choosing (swatches, color picker, sliders): closes on a click outside or Escape
    egui::Popup::context_menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        // 50 % wider than its content alone (user's request): room for the slider and the color
        ui.set_min_width(240.0);
        ui.spacing_mut().slider_width = 170.0;
        ui.label(RichText::new(crate::i18n::tr("Ratio")).color(Color32::from_gray(170)));
        let mut pick = None;
        for (i, (l, _)) in crate::app::CROP_RATIOS.iter().enumerate() {
            if ui.radio(app.crop.ratio == i, *l).clicked() {
                pick = Some(i);
            }
        }
        ui.horizontal(|ui| {
            if ui.radio(app.crop.ratio == crate::app::CROP_CUSTOM, crate::i18n::tr("Libre")).clicked() {
                pick = Some(crate::app::CROP_CUSTOM);
            }
            let [mut w, mut h] = app.crop.custom;
            let a = ui.add(egui::DragValue::new(&mut w).range(0.1..=100.0).speed(0.05).max_decimals(2));
            ui.label(":");
            let b = ui.add(egui::DragValue::new(&mut h).range(0.1..=100.0).speed(0.05).max_decimals(2));
            if a.changed() || b.changed() {
                app.crop_set_custom(w, h);
                pick = Some(crate::app::CROP_CUSTOM);
            }
        });
        if let Some(i) = pick {
            app.crop_set_ratio(i);
        }
        ui.separator();
        ui.label(RichText::new(crate::i18n::tr("Masque")).color(Color32::from_gray(170)));
        // color: preset swatches, then the custom color on the right; a click on it shows a picker under the row
        // (drawn in the menu: a separate popup would close it)
        let k_pick = egui::Id::unique("crop_color_picker_open");
        let mut picking: bool = ui.data(|d| d.get_temp(k_pick)).unwrap_or(false);
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Couleur"));
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            let swatch = |ui: &mut egui::Ui, c: [u8; 3], cur: bool| {
                let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                ui.painter().rect_filled(r, 3.0, Color32::from_rgb(c[0], c[1], c[2]));
                let edge = if cur {
                    Color32::WHITE
                } else if resp.hovered() {
                    Color32::from_gray(160)
                } else {
                    Color32::from_gray(80)
                };
                ui.painter().rect_stroke(
                    r,
                    3.0,
                    Stroke::new(if cur { 2.0 } else { 1.0 }, edge),
                    egui::StrokeKind::Outside,
                );
                (r, resp)
            };
            for c in CROP_SWATCHES {
                if swatch(ui, c, app.crop.color == c && !picking).1.clicked() {
                    app.crop_set_color(c);
                    app.crop.on = true;
                    picking = false;
                }
            }
            ui.add_space(6.0);
            // custom color: its own swatch with a small "+" corner
            let custom = app.crop.custom_color;
            let is_cur = picking || (app.crop.color == custom && !CROP_SWATCHES.contains(&custom));
            let (r, resp) = swatch(ui, custom, is_cur);
            let lum = custom[0] as u32 * 3 + custom[1] as u32 * 6 + custom[2] as u32;
            let ink = if lum > 1280 { Color32::BLACK } else { Color32::WHITE };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "+", FontId::proportional(13.0), ink);
            if resp.on_hover_text(crate::i18n::tr("Couleur personnalisée")).clicked() {
                picking = !picking;
                app.crop_set_color(custom);
                app.crop.on = true;
            }
        });
        if picking {
            let [r, g, b] = app.crop.custom_color;
            let mut c = Color32::from_rgb(r, g, b);
            if egui::widgets::color_picker::color_picker_color32(ui, &mut c, egui::widgets::color_picker::Alpha::Opaque)
            {
                app.crop_set_custom_color([c.r(), c.g(), c.b()]);
                app.crop.on = true;
            }
        }
        ui.data_mut(|d| d.insert_temp(k_pick, picking));
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Opacité"));
            let mut pct = (app.crop.opacity * 100.0).round();
            if ui.add(egui::Slider::new(&mut pct, 0.0..=100.0).suffix(" %").max_decimals(0)).changed() {
                app.crop_set_opacity(pct / 100.0);
                app.crop.on = true;
            }
        });
        ui.separator();
        ui.label(RichText::new(crate::i18n::tr("Cadre")).color(Color32::from_gray(170)));
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Zoom"));
            let mut z = (app.crop.zoom() * 100.0).round();
            let max = crate::app::CROP_ZOOM_MAX * 100.0;
            if ui.add(egui::Slider::new(&mut z, 100.0..=max).suffix(" %").max_decimals(0)).changed() {
                app.crop_set_zoom(z / 100.0);
                app.crop.on = true;
            }
        });
        if ui.button(crate::i18n::tr("Recentrer le cadre")).clicked() {
            app.crop_recenter();
        }
        ui.label(
            RichText::new(crate::i18n::tr(
                "Maj + glisser : déplacer le cadre\nMaj + molette : zoomer le cadre\nMaj + double-clic : recentrer",
            ))
            .color(Color32::from_gray(200))
            .size(13.0),
        );
        if app.cmp.mode == Mode::Side {
            ui.label(RichText::new(crate::i18n::tr("Pas de masque en côte à côte")).color(WARN_C).size(13.0));
        }
    });
}

/// Mask color swatches: black, dark grey, mid grey, white, then a few saturated colors easy to tell from the image.
const CROP_SWATCHES: [[u8; 3]; 7] =
    [[0, 0, 0], [40, 40, 40], [128, 128, 128], [255, 255, 255], [255, 40, 60], [30, 123, 242], [0, 200, 90]];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perf::headless::Headless;
    use egui::PointerButton::{Primary, Secondary};

    /// One frame with only the color picker / scopes button: its rectangle.
    fn frame(h: &mut Headless, t: f64, events: Vec<egui::Event>) -> Rect {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let btn = Rect::from_min_size(pos2(600.0, 100.0), vec2(34.0, 30.0));
        let mut out = h.ctx.run_ui(input, |ui| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(btn), |ui| probe_button(&mut h.app, ui, btn.size()));
        });
        out.textures_delta.clear();
        btn
    }

    /// Press at `p`, release `hold` seconds later.
    fn press(h: &mut Headless, t: &mut f64, p: egui::Pos2, button: egui::PointerButton, hold: f64) {
        let ev = |pressed| egui::Event::PointerButton { pos: p, button, pressed, modifiers: Default::default() };
        *t += 1.0;
        frame(h, *t, vec![egui::Event::PointerMoved(p)]);
        frame(h, *t + 0.02, vec![ev(true)]);
        frame(h, *t + 0.02 + hold, vec![]);
        frame(h, *t + 0.04 + hold, vec![ev(false)]);
        frame(h, *t + 0.06 + hold, vec![]);
        *t += hold;
    }

    #[test]
    fn one_button_for_the_picker_and_the_scopes() {
        let mut h = Headless::new(None);
        let btn = frame(&mut h, 0.0, vec![]);
        let mut t = 0.0;
        let c = btn.center();
        // menu rows, left of the button
        let row = |i: f32| pos2(btn.left() - 40.0, btn.top() + 20.0 + i * 30.0);
        let state = |h: &Headless| (h.app.probe.button_scopes, h.app.probe.on, h.app.scopes_win.is_some());

        assert_eq!(state(&h), (false, false, false), "color picker at launch");
        press(&mut h, &mut t, c, Primary, 0.02);
        assert_eq!(state(&h), (false, true, false), "click: picker on");
        press(&mut h, &mut t, c, Secondary, 0.02);
        assert_eq!(state(&h), (false, true, false), "right-click only opens the menu");
        press(&mut h, &mut t, row(1.0), Primary, 0.02);
        assert_eq!(state(&h), (true, true, true), "Scopes chosen: window opened, picker left on");
        press(&mut h, &mut t, c, Primary, 0.02);
        assert_eq!(state(&h), (true, true, false), "click: scopes closed");
        press(&mut h, &mut t, c, Primary, 0.02);
        assert_eq!(state(&h), (true, true, true), "click: scopes opened");
        press(&mut h, &mut t, c, Primary, 0.6);
        assert_eq!(state(&h), (true, true, true), "long press only opens the menu");
        press(&mut h, &mut t, row(0.0), Primary, 0.02);
        assert_eq!(state(&h), (false, true, true), "Pipette chosen: still on, scopes left open");
    }

    /// The shortcut acts on the picker whatever the button shows, and brings its icon back when it turns it on.
    #[test]
    fn picker_shortcut_brings_the_picker_back() {
        let mut h = Headless::new(None);
        h.app.probe.button_scopes = true;
        (HK_PROBE.run)(&mut h.app, &h.ctx);
        assert!(h.app.probe.on && !h.app.probe.button_scopes);
        h.app.probe.button_scopes = true;
        (HK_PROBE.run)(&mut h.app, &h.ctx);
        assert!(!h.app.probe.on && h.app.probe.button_scopes, "turning it off leaves the button alone");
    }
}
