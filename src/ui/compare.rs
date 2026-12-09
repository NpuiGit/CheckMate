//! Comparison bar (A / B modes, wipe, overlay, difference).

use super::*;

// ====================================================================== comparison
pub(super) fn compare_row(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        let has_b = app.b.is_some();
        // channels shown (on A and B): RGB / R / G / B / A / checkerboard menu (values of P.view_chan)
        let chans: [(u8, &str, &str); 6] = [
            (0, crate::i18n::tr("RVB"), crate::i18n::tr("RVB")),
            (1, "R", "R"),
            (2, crate::i18n::tr("V"), crate::i18n::tr("V")),
            (4, "B", "B"),
            (8, "A", "A"),
            (16, crate::i18n::tr("Damier"), crate::i18n::tr("Damier pour visualiser A")),
        ];
        let cur = chans.iter().find(|c| c.0 == app.view.chan).copied().unwrap_or(chans[0]);
        let col = |v: u8| match v {
            1 => Color32::from_rgb(255, 90, 90),
            2 => Color32::from_rgb(90, 220, 90),
            4 => Color32::from_rgb(100, 150, 255),
            _ => Color32::from_gray(230),
        };
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = 24.0;
            egui::ComboBox::from_id_salt("view_chan")
                .width(74.0)
                .height(400.0)
                .selected_text(RichText::new(cur.1).strong().color(col(cur.0)))
                .show_ui(ui, |ui| {
                    for (v, _, long) in chans {
                        if ui.selectable_label(app.view.chan == v, RichText::new(long).strong().color(col(v))).clicked() {
                            app.view.chan = v;
                        }
                    }
                })
                .response
                .on_hover_text(crate::i18n::tr("Canaux affichés sur A et B. Un seul canal : en niveaux de gris.\nDamier : l'image RVB sur un damier pour voir la transparence (alpha).\nTouche A : RVB → A → damier."));
        });
        ui.add_space(22.0);
        for (i, (m, key, label)) in MODES.iter().enumerate() {
            let kind = match key {
                &"A" => "A",
                &"B" => "B",
                k => k,
            };
            let enabled = *m == Mode::A || has_b;
            let r = ui.add_enabled_ui(enabled, |ui| icons::button(ui, kind, vec2(40.0, 24.0), app.cmp.mode == *m, &app.hotkeys.tip(crate::i18n::tr(label), &HK_MODES[i]))).inner;
            if r.clicked() {
                app.set_mode(*m);
            }
        }
        ui.add_space(10.0);
        match app.cmp.mode {
            Mode::Overlay => {
                let mut st = app.cmp.ov_style;
                egui::ComboBox::from_id_salt("ovstyle").selected_text(crate::i18n::tr(OVERLAY_STYLES[st])).width(180.0).show_ui(ui, |ui| {
                    for (i, s) in OVERLAY_STYLES.iter().enumerate() {
                        ui.selectable_value(&mut st, i, crate::i18n::tr(s));
                    }
                })
                .response
                .on_hover_text(crate::i18n::tr("Rendu de la superposition (roto sur plate…)"));
                app.cmp.ov_style = st;
                if st != 5 {
                    ui.label(crate::i18n::tr("Matte :"));
                    // slot carrying the matte (auto: roto, or matte AOV on one side only)
                    let from_b = app.matte_from_b();
                    for (w, l, c) in [(1u8, "A", A_C), (2u8, "B", B_C)] {
                        let on = (w == 2) == from_b;
                        let r = ui.add(egui::Button::selectable(on, RichText::new(l).color(if on { Color32::WHITE } else { c }).strong()).min_size(vec2(22.0, 20.0)));
                        if r.on_hover_text(crate::tf!(
                            "Prendre le matte dans le slot {l} (masque, roto, AOV) et le poser sur l'autre image.\nAuto : roto, ou AOV de masque chargée d'un seul côté.",
                            "Take the matte from slot {l} (mask, roto, AOV) and lay it over the other image.\nAuto: roto, or a mask AOV loaded on one side only."
                        )).clicked() {
                            app.cmp.matte_src = if app.cmp.matte_src == w { 0 } else { w };
                        }
                    }
                    ui.add_space(6.0);
                    let mut changed = false;
                    for (i, (l, c)) in [("R", Color32::from_rgb(255, 90, 90)), (if crate::i18n::en() { "G" } else { "V" }, Color32::from_rgb(90, 220, 90)), ("B", Color32::from_rgb(100, 150, 255)), ("A", Color32::from_gray(230))].into_iter().enumerate() {
                        let on = app.cmp.matte_channels[i];
                        let r = ui.add(egui::Button::selectable(on, RichText::new(l).color(if on { Color32::WHITE } else { c }).strong()).min_size(vec2(22.0, 20.0)));
                        if r.on_hover_text(crate::tf!("Utiliser le canal {l} du matte.\nAucun coché : alpha s'il varie, sinon rouge.", "Use the matte's {l} channel.\nNone checked: alpha if it varies, otherwise red.")).clicked() {
                            app.cmp.matte_channels[i] = !on;
                            changed = true;
                        }
                    }
                    if changed {
                        let s: String = (0..4).filter(|i| app.cmp.matte_channels[*i]).map(|i| i.to_string()).collect();
                        app.settings.set("overlay/channels", s);
                    }
                }
                if st == 0 || st == 1 || st == 5 {
                    ui.add(egui::Slider::new(&mut app.cmp.opacity, 0.0..=1.0).show_value(false)).on_hover_text(crate::i18n::tr("Opacité de la superposition"));
                }
                if st <= 2 {
                    ui.color_edit_button_srgba(&mut app.cmp.tint).on_hover_text(crate::i18n::tr("Couleur du matte"));
                }
            }
            Mode::Diff => {
                ui.label(crate::i18n::tr("Gain :"));
                ui.add(egui::DragValue::new(&mut app.cmp.diff_gain).range(1.0..=100.0).speed(0.1));
            }
            Mode::Wipe
                if icons::button(ui, "center", vec2(28.0, 24.0), false, crate::i18n::tr("Remet la ligne de split au centre, verticale"))
                    .clicked() =>
            {
                app.center_wipe();
            }
            _ => {}
        }
        if has_b {
            ui.add_space(10.0);
            if ui.checkbox(&mut app.cmp.align_starts, crate::i18n::tr("Aligner les débuts")).on_hover_text(crate::i18n::tr("Décoché : A et B sont alignés par numéro de frame.\nCoché : la première frame de B est calée sur la première de A.")).changed() {
                app.request();
            }
            ui.label(crate::i18n::tr("Décalage B :"));
            if ui.add(egui::DragValue::new(&mut app.cmp.b_offset_user).range(-100000..=100000)).changed() {
                app.request();
            }
        }
        // full screen, aligned right of the bar
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let tip = app.hotkeys.tip(crate::i18n::tr("Viewer en plein écran"), &HK_FULL_VIEWER);
            if icons::button(ui, "full", vec2(32.0, 24.0), false, &tip).clicked() {
                let ctx = ui.ctx().clone();
                app.set_viewer_full(&ctx, true);
            }
        });
    });
    ui.add_space(2.0);
}
