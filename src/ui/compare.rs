//! Settings of the comparison, in small windows under the mode buttons of the header: alignment of B (common to
//! every mode) and settings of the current mode. Also the channels list and the full screen button of the tools.

use super::theme::{Controls as _, Tip as _};
use super::*;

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

/// Full screen button, in its own block above the annotation tools.
pub(super) fn full_button(app: &mut App, ui: &mut egui::Ui, s: Vec2) {
    let tip = app.hotkeys.tip(crate::i18n::tr("Viewer en plein écran"), &HK_FULL_VIEWER);
    if icons::button(ui, "full", s, false, &tip).clicked() {
        let ctx = ui.ctx().clone();
        app.set_viewer_full(&ctx, true);
    }
}

/// Channels shown on A and B, first of the analysis tools: the button carries the current choice, a click opens the list.
pub(super) fn channels_button(app: &mut App, ui: &mut egui::Ui, s: Vec2) {
    let chans = channels();
    let cur = chans.iter().find(|c| c.0 == app.view.chan).copied().unwrap_or(chans[0]);
    let r = icons::Button::new("", s, 0.0).menu(true).show(ui);
    let fg = if r.hovered() && cur.3 == theme::TX { Color32::WHITE } else { cur.3 };
    if cur.0 == 16 {
        // checkerboard: its name doesn't fit
        let c = Rect::from_center_size(r.rect.center(), vec2(16.0, 16.0));
        for i in (0..16).filter(|i| (i / 4 + i % 4) % 2 == 0) {
            let min = c.min + vec2((i % 4) as f32, (i / 4) as f32) * 4.0;
            ui.painter().rect_filled(Rect::from_min_size(min, vec2(4.0, 4.0)), 0.0, fg);
        }
    } else {
        let size = if cur.1.len() > 1 { 10.0 } else { 13.0 };
        ui.painter().text(r.rect.center(), Align2::CENTER_CENTER, cur.1, bold(size), fg);
    }
    let r = r.tip(crate::i18n::tr("Canaux affichés sur A et B. Un seul canal : en niveaux de gris.\nDamier : l'image RVB sur un damier pour voir la transparence (alpha).\nTouche A : RVB → A → damier."));
    egui::Popup::menu(&r).align(egui::RectAlign::LEFT_START).gap(8.0).show(|ui| {
        theme::menu(ui, 120.0);
        channel_items(app, ui);
    });
}

/// Rows of the channels list.
pub(super) fn channel_items(app: &mut App, ui: &mut egui::Ui) {
    for (v, _, long, _) in channels() {
        if theme::item_check(ui, app.view.chan == v, long, "").clicked() {
            app.view.chan = v;
        }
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

// ====================================================================== windows under the mode buttons
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Panel {
    /// Settings of the current mode.
    Mode,
    /// Alignment of B.
    Align,
}

fn panel_key() -> egui::Id {
    egui::Id::unique("compare_panel")
}
/// The window open under the mode buttons.
pub(super) fn panel(ui: &egui::Ui) -> Option<Panel> {
    ui.data(|d| d.get_temp(panel_key()))
}
pub(super) fn set_panel(ui: &egui::Ui, p: Option<Panel>) {
    ui.data_mut(|d| match p {
        Some(p) => {
            d.insert_temp(panel_key(), p);
        }
        None => d.remove::<Panel>(panel_key()),
    });
}
/// A click on the button of `p`: opens its window, or closes it.
pub(super) fn toggle_panel(ui: &egui::Ui, p: Panel) {
    set_panel(ui, (panel(ui) != Some(p)).then_some(p));
}

/// Modes with settings of their own.
pub(super) fn has_settings(m: Mode) -> bool {
    matches!(m, Mode::Wipe | Mode::Diff | Mode::Overlay)
}

/// Draws the open window `y` under its button `btn`; a click outside or Escape closes it.
pub(super) fn show_panel(app: &mut App, ui: &egui::Ui, btn: Rect, y: f32) {
    let Some(which) = panel(ui) else { return };
    // a list or the color picker opened from the window: the click that picks in it is not "outside"
    let nested = egui::Popup::is_any_open(ui.ctx());
    let resp = egui::Area::new(egui::Id::unique(("compare_panel", which == Panel::Mode)))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(pos2(btn.center().x, y))
        .constrain(true)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).inner_margin(10.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                match (which, app.cmp.mode) {
                    (Panel::Align, _) => align_settings(app, ui),
                    (_, Mode::Overlay) => overlay_settings(app, ui),
                    (_, Mode::Diff) => diff_settings(app, ui),
                    _ => wipe_settings(app, ui),
                }
            });
        })
        .response;
    let (pressed, at, esc) =
        ui.input(|i| (i.pointer.any_pressed(), i.pointer.interact_pos(), i.key_pressed(Key::Escape)));
    let outside = pressed && !resp.contains_pointer() && !at.is_some_and(|p| btn.contains(p));
    if !nested && (outside || esc) {
        set_panel(ui, None);
    }
}

fn text_w(ui: &egui::Ui, t: &str) -> f32 {
    ui.painter().layout_no_wrap(t.into(), FontId::proportional(13.0), theme::TX).size().x.ceil()
}

/// One setting: its name in a column `name_w` wide, then its control.
fn row(ui: &mut egui::Ui, name: &str, name_w: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_height(theme::H);
        let (r, _) = ui.allocate_exact_size(vec2(name_w, theme::H), Sense::hover());
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, FontId::proportional(13.0), theme::TX3);
        add(ui);
    });
}

/// "+12", "-3", "0".
pub(super) fn signed(n: i64) -> String {
    if n > 0 {
        format!("+{n}")
    } else {
        n.to_string()
    }
}

fn align_settings(app: &mut App, ui: &mut egui::Ui) {
    let (align, offset) = (crate::i18n::tr("Aligner les débuts"), crate::i18n::tr("Décalage"));
    const NUM: f32 = 66.0;
    // as wide as its texts, nothing more
    let w = (text_w(ui, align) + 23.0).max(text_w(ui, offset) + 14.0 + NUM);
    ui.set_width(w);
    let r = ui.check(&mut app.cmp.align_starts, align);
    if r.tip(crate::i18n::tr("Décoché : A et B sont alignés par numéro de frame.\nCoché : la première frame de B est calée sur la première de A.")).changed() {
        app.request();
    }
    row(ui, offset, w - NUM - 8.0, |ui| {
        let dv = egui::DragValue::new(&mut app.cmp.b_offset_user)
            .range(-100000..=100000)
            .custom_formatter(|n, _| signed(n as i64));
        if theme::num(ui, NUM, dv).tip(crate::i18n::tr("Décalage de B, en frames")).changed() {
            app.request();
        }
    });
}

fn wipe_settings(app: &mut App, ui: &mut egui::Ui) {
    let r = theme::icon_text(ui, "center", crate::i18n::tr("Recentrer la ligne"));
    if r.tip(crate::i18n::tr("Remet la ligne de split au centre, verticale")).clicked() {
        app.center_wipe();
    }
}

fn diff_settings(app: &mut App, ui: &mut egui::Ui) {
    const W: f32 = 160.0;
    ui.set_width(W);
    row(ui, crate::i18n::tr("Gain"), W - 88.0, |ui| {
        let dv = egui::DragValue::new(&mut app.cmp.diff_gain).range(1.0..=100.0).speed(0.1).fixed_decimals(1);
        theme::num(ui, 80.0, dv);
    });
    // most of the useful range is at the low end: the slider follows the square root
    let mut t = (app.cmp.diff_gain.max(1.0) - 1.0).sqrt();
    if theme::slider(ui, &mut t, 0.0..=(99f32).sqrt(), W, None).changed() {
        app.cmp.diff_gain = ((1.0 + t * t) * 10.0).round() / 10.0;
    }
}

/// Control column of the overlay settings: the two strips of letters and their gap.
const OV_W: f32 = 164.0;

fn overlay_settings(app: &mut App, ui: &mut egui::Ui) {
    use crate::i18n::tr;
    let names = [tr("Rendu"), "Matte", tr("Opacité"), tr("Couleur")];
    let nw = names.iter().map(|n| text_w(ui, n)).fold(0.0, f32::max) + 14.0;
    let mut st = app.cmp.ov_style;
    row(ui, names[0], nw, |ui| {
        theme::combo("ovstyle")
            .selected_text(tr(OVERLAY_STYLES[st]))
            .width(OV_W)
            .truncate()
            .show_ui(ui, |ui| {
                for (i, s) in OVERLAY_STYLES.iter().enumerate() {
                    ui.selectable_value(&mut st, i, tr(s));
                }
            })
            .response
            .tip(tr("Rendu de la superposition (roto sur plate…)"));
    });
    app.cmp.ov_style = st;
    if st != 5 {
        row(ui, names[1], nw, |ui| {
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
            let chans =
                [("R", theme::RED, on[0]), (g, theme::A, on[1]), ("B", theme::B, on[2]), ("A", theme::TX, on[3])];
            let picked = letters(ui, &chans, |i| {
                let l = chans[i].0;
                crate::tf!(
                    "Utiliser le canal {l} du matte.\nAucun coché : alpha s'il varie, sinon rouge.",
                    "Use the matte's {l} channel.\nNone checked: alpha if it varies, otherwise red."
                )
            });
            if let Some(i) = picked {
                app.cmp.matte_channels[i] = !on[i];
                let s: String = (0..4).filter(|i| app.cmp.matte_channels[*i]).map(|i| i.to_string()).collect();
                app.settings.set("overlay/channels", s);
            }
        });
    }
    if st == 0 || st == 1 || st == 5 {
        row(ui, names[2], nw, |ui| {
            theme::slider(ui, &mut app.cmp.opacity, 0.0..=1.0, OV_W, None).tip(tr("Opacité de la superposition"));
        });
    }
    if st <= 2 {
        row(ui, names[3], nw, |ui| {
            ui.spacing_mut().interact_size = vec2(OV_W, 18.0);
            ui.color_edit_button_srgba(&mut app.cmp.tint).tip(tr("Couleur du matte"));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perf::headless::Headless;

    /// One frame with the header strip's alignment window, its button at the returned place.
    fn frame(h: &mut Headless, t: f64, events: Vec<egui::Event>) -> (Rect, Option<Panel>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let btn = Rect::from_min_size(pos2(400.0, 20.0), vec2(40.0, 24.0));
        let mut open = None;
        let mut out = h.ctx.run_ui(input, |ui| {
            if ui.interact(btn, egui::Id::unique("test_btn"), Sense::click()).clicked() {
                toggle_panel(ui, Panel::Align);
            }
            show_panel(&mut h.app, ui, btn, 52.0);
            open = panel(ui);
        });
        out.textures_delta.clear();
        (btn, open)
    }

    fn click(h: &mut Headless, t: &mut f64, p: Pos2) -> Option<Panel> {
        let ev = |pressed| egui::Event::PointerButton {
            pos: p,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        *t += 1.0;
        frame(h, *t, vec![egui::Event::PointerMoved(p)]);
        frame(h, *t + 0.02, vec![ev(true)]);
        frame(h, *t + 0.04, vec![ev(false)]);
        frame(h, *t + 0.06, vec![]).1
    }

    #[test]
    fn alignment_window_stays_open_while_setting() {
        let mut h = Headless::new(None);
        let (btn, open) = frame(&mut h, 0.0, vec![]);
        assert_eq!(open, None);
        assert!(!h.app.cmp.align_starts, "unchecked by default");
        let mut t = 0.0;
        assert_eq!(click(&mut h, &mut t, btn.center()), Some(Panel::Align));
        // the box, first row of the window
        assert_eq!(click(&mut h, &mut t, pos2(btn.center().x, 52.0 + 22.0)), Some(Panel::Align));
        assert!(h.app.cmp.align_starts, "box checked, window still open");
        assert_eq!(click(&mut h, &mut t, pos2(100.0, 500.0)), None, "click outside");
        assert_eq!(click(&mut h, &mut t, btn.center()), Some(Panel::Align));
        assert_eq!(click(&mut h, &mut t, btn.center()), None, "second click on the button");
    }

    #[test]
    fn offsets_carry_their_sign() {
        assert_eq!([signed(12), signed(-3), signed(0)], ["+12", "-3", "0"]);
    }
}
