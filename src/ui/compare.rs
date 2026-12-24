//! Parameter row under the A / B header: settings of the comparison mode in the middle, alignment of B on the
//! right. Shown only when both slots hold a media, so that a single plate keeps the height.

use super::theme::{Controls as _, Tip as _};
use super::*;

pub(super) const PARAMS_H: f32 = 38.0;

/// Channels shown on A and B: value of `view.chan`, short name, name in the list, color.
fn channels() -> [(u8, &'static str, &'static str, Color32); 6] {
    let (rgb, g) = (crate::i18n::tr("RVB"), crate::i18n::tr("V"));
    let (tr, damier) = (crate::i18n::tr, "Damier pour visualiser A");
    [
        (0, rgb, rgb, theme::TX),
        (1, "R", "R", theme::RED),
        (2, g, g, theme::A),
        (4, "B", "B", theme::B),
        (8, "A", "A", theme::TX),
        (16, tr("Damier"), tr(damier), theme::TX),
    ]
}

/// Channels list and full screen, right of the menu bar.
pub(super) fn display_controls(app: &mut App, ui: &mut egui::Ui) {
    let tip = app.hotkeys.tip(crate::i18n::tr("Viewer en plein écran"), &HK_FULL_VIEWER);
    if icons::Button::new("full", [24.0, 24.0], 18.0).tip(&tip).show(ui).clicked() {
        let ctx = ui.ctx().clone();
        app.set_viewer_full(&ctx, true);
    }
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 24.0;
        ui.spacing_mut().button_padding = vec2(9.0, 2.0);
        ui.visuals_mut().widgets.inactive.weak_bg_fill = theme::PANEL;
        let chans = channels();
        let cur = chans.iter().find(|c| c.0 == app.view.chan).copied().unwrap_or(chans[0]);
        theme::combo("view_chan")
            .width(76.0)
            .height(400.0)
            .selected_text(RichText::new(cur.1).color(cur.3))
            .show_ui(ui, |ui| {
                for (v, _, long, col) in chans {
                    if ui.selectable_label(app.view.chan == v, RichText::new(long).color(col)).clicked() {
                        app.view.chan = v;
                    }
                }
            })
            .response
            .tip(crate::i18n::tr("Canaux affichés sur A et B. Un seul canal : en niveaux de gris.\nDamier : l'image RVB sur un damier pour voir la transparence (alpha).\nTouche A : RVB → A → damier."));
    });
}

/// Draws `add` in a row centered on `c`, kept inside `x` when it has the room, from its width on the previous frame.
fn centered(ui: &mut egui::Ui, id: &str, c: Pos2, x: egui::Rangef, add: impl FnOnce(&mut egui::Ui)) {
    let key = ui.scope_id().with(id);
    let w: Option<f32> = ui.data(|d| d.get_temp(key));
    let half = w.unwrap_or(0.0) / 2.0;
    let left = (c.x - half).min(x.max - 2.0 * half).max(x.min).round();
    let r = Rect::from_min_max(pos2(left, c.y - PARAMS_H / 2.0), pos2(left + 2000.0, c.y + PARAMS_H / 2.0));
    let mut b = egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Center));
    if w.is_none() {
        b = b.invisible();
    }
    let resp = ui.scope_builder(b, |ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        add(ui);
    });
    let now = resp.response.rect.width();
    if w.is_none_or(|w| (w - now).abs() > 0.5) {
        ui.data_mut(|d| d.insert_temp(key, now));
        ui.ctx().request_repaint();
    }
}

/// Letters in a dark strip, each one lit or not in its color. Returns the clicked one.
fn letters(ui: &mut egui::Ui, items: &[(&str, Color32, bool)], tip: impl Fn(usize) -> String) -> Option<usize> {
    let (w, h) = (24.0, theme::H - 4.0);
    let (r, _) = ui.allocate_exact_size(vec2(items.len() as f32 * (w + 1.0) + 3.0, theme::H), Sense::hover());
    ui.painter().rect_filled(r, theme::R, theme::FIELD);
    let mut pick = None;
    for (i, (l, col, on)) in items.iter().enumerate() {
        let c = Rect::from_min_size(r.min + vec2(2.0 + i as f32 * (w + 1.0), 2.0), vec2(w, h));
        let resp = ui.interact(c, ui.scope_id().with(("letters", items.len(), i)), Sense::click());
        let bg = match (on, resp.hovered()) {
            (true, _) => *col,
            (_, true) => theme::HOVER,
            _ => Color32::TRANSPARENT,
        };
        ui.painter().rect_filled(c, theme::R - 1.0, bg);
        let fg = if *on { Color32::from_gray(0x10) } else { *col };
        if matches!(*l, "A" | "B") {
            icons::draw_letter(ui.painter(), c, l, 14.0, fg);
        } else {
            ui.painter().text(c.center(), Align2::CENTER_CENTER, *l, bold(18.0), fg);
        }
        if resp.tip(tip(i)).clicked() {
            pick = Some(i);
        }
    }
    pick
}

// ====================================================================== comparison
/// `center`: middle of the viewer, where the settings of the mode go.
pub(super) fn params_row(app: &mut App, ui: &mut egui::Ui, rect: Rect, center: f32) {
    ui.painter().rect_filled(rect, theme::PANEL_R, theme::PANEL);
    let id = match app.cmp.mode {
        Mode::Overlay => "overlay",
        Mode::Diff => "diff",
        Mode::Wipe => "wipe",
        _ => "",
    };
    let (align, offset) = (crate::i18n::tr("Aligner les débuts"), crate::i18n::tr("Décalage B"));
    // narrow window: the alignment keeps its box and its number, their names go to the tooltips
    let middle: f32 = ui.data(|d| d.get_temp(ui.scope_id().with(id))).unwrap_or(0.0);
    let names = |t: &str| ui.painter().layout_no_wrap(t.into(), FontId::proportional(13.0), theme::TX).size().x;
    let compact = middle + names(align) + names(offset) + 160.0 > rect.width();
    // alignment of B, on the right
    let right = rect.shrink2(vec2(12.0, 0.0));
    let b = egui::UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center));
    let side = ui.scope_builder(b, |ui| {
        let w = if app.cmp.b_offset_user.abs() > 99 { 62.0 } else { 48.0 };
        let dv = egui::DragValue::new(&mut app.cmp.b_offset_user).range(-100000..=100000);
        if theme::num(ui, w, dv).tip(if compact { offset } else { "" }).changed() {
            app.request();
        }
        if !compact {
            theme::hint(ui, offset);
            ui.add_space(8.0);
        }
        let r = ui.check(&mut app.cmp.align_starts, if compact { "" } else { align });
        let tip = crate::i18n::tr("Décoché : A et B sont alignés par numéro de frame.\nCoché : la première frame de B est calée sur la première de A.");
        if r.tip(if compact { format!("{align}\n{tip}") } else { tip.to_string() }).changed() {
            app.request();
        }
    });
    let mid = pos2(center, rect.center().y);
    let x = egui::Rangef::new(rect.left() + 12.0, side.response.rect.left() - 14.0);
    match app.cmp.mode {
        Mode::Overlay => centered(ui, id, mid, x, |ui| overlay_params(app, ui)),
        Mode::Diff => centered(ui, id, mid, x, |ui| {
            theme::hint(ui, crate::i18n::tr("Gain"));
            // most of the useful range is at the low end: the slider follows the square root
            let mut t = (app.cmp.diff_gain.max(1.0) - 1.0).sqrt();
            if theme::slider(ui, &mut t, 0.0..=(99f32).sqrt(), 120.0, None).changed() {
                app.cmp.diff_gain = ((1.0 + t * t) * 10.0).round() / 10.0;
            }
            let dv = egui::DragValue::new(&mut app.cmp.diff_gain).range(1.0..=100.0).speed(0.1).fixed_decimals(1);
            theme::num(ui, 50.0, dv);
        }),
        Mode::Wipe => centered(ui, id, mid, x, |ui| {
            let r = theme::icon_text(ui, "center", crate::i18n::tr("Recentrer la ligne"));
            if r.tip(crate::i18n::tr("Remet la ligne de split au centre, verticale")).clicked() {
                app.center_wipe();
            }
        }),
        _ => {}
    }
}

fn overlay_params(app: &mut App, ui: &mut egui::Ui) {
    let mut st = app.cmp.ov_style;
    theme::combo("ovstyle")
        .selected_text(crate::i18n::tr(OVERLAY_STYLES[st]))
        .width(132.0)
        .show_ui(ui, |ui| {
            for (i, s) in OVERLAY_STYLES.iter().enumerate() {
                ui.selectable_value(&mut st, i, crate::i18n::tr(s));
            }
        })
        .response
        .tip(crate::i18n::tr("Rendu de la superposition (roto sur plate…)"));
    app.cmp.ov_style = st;
    if st != 5 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            theme::hint(ui, "Matte");
            // slot carrying the matte (auto: roto, or matte AOV on one side only)
            let from_b = app.matte_from_b();
            let slots = [("A", A_C, !from_b), ("B", B_C, from_b)];
            let picked = letters(ui, &slots, |i| {
                let l = slots[i].0;
                crate::tf!(
                    "Prendre le matte dans le slot {l} (masque, roto, AOV) et le poser sur l'autre image.\nAuto : roto, ou AOV de masque chargée d'un seul côté.",
                    "Take the matte from slot {l} (mask, roto, AOV) and lay it over the other image.\nAuto: roto, or a mask AOV loaded on one side only."
                )
            });
            if let Some(i) = picked {
                let w = i as u8 + 1;
                app.cmp.matte_src = if app.cmp.matte_src == w { 0 } else { w };
            }
            let on = app.cmp.matte_channels;
            let g = if crate::i18n::en() { "G" } else { "V" };
            let chans = [("R", theme::RED, on[0]), (g, theme::A, on[1]), ("B", theme::B, on[2]), ("A", theme::TX, on[3])];
            let picked = letters(ui, &chans, |i| {
                let l = chans[i].0;
                crate::tf!("Utiliser le canal {l} du matte.\nAucun coché : alpha s'il varie, sinon rouge.", "Use the matte's {l} channel.\nNone checked: alpha if it varies, otherwise red.")
            });
            if let Some(i) = picked {
                app.cmp.matte_channels[i] = !on[i];
                let s: String = (0..4).filter(|i| app.cmp.matte_channels[*i]).map(|i| i.to_string()).collect();
                app.settings.set("overlay/channels", s);
            }
        });
    }
    if st == 0 || st == 1 || st == 5 {
        theme::slider(ui, &mut app.cmp.opacity, 0.0..=1.0, 84.0, None)
            .tip(crate::i18n::tr("Opacité de la superposition"));
    }
    if st <= 2 {
        ui.scope(|ui| {
            ui.spacing_mut().interact_size = vec2(28.0, 16.0);
            ui.color_edit_button_srgba(&mut app.cmp.tint).tip(crate::i18n::tr("Couleur du matte"));
        });
    }
}
