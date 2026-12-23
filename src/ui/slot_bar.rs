//! Settings > A-B bar tab: which menus the A and B headers show, picked on a clickable copy of the header (the
//! real headers above change at once).

use super::*;
use egui::Margin;

const ON: Color32 = Color32::from_rgb(95, 190, 120);
const OFF: Color32 = Color32::from_rgb(220, 95, 95);

/// Look of a toggle in the header copy.
#[derive(Clone, Copy, PartialEq)]
enum Chip {
    /// always shown (version menu)
    Locked,
    On,
    Off,
}

/// Header label (same text as in the real header) and tooltip name of each optional menu.
fn menu_texts(m: SlotMenu) -> (Option<&'static str>, &'static str) {
    match m {
        SlotMenu::Seq => (None, crate::i18n::tr("Séquence (EXR, JPG…)")),
        SlotMenu::Aov => (Some(crate::i18n::tr("AOV :")), crate::i18n::tr("AOV (calques de l'EXR)")),
        SlotMenu::Par => (Some(crate::i18n::tr("Pxl :")), crate::i18n::tr("Pixel ratio (anamorphose)")),
        SlotMenu::Input => (Some(crate::i18n::tr("Entrée :")), crate::i18n::tr("Colorspace d'entrée")),
        SlotMenu::View => (Some(crate::i18n::tr("View :")), crate::i18n::tr("View OCIO")),
    }
}

/// Texts of A's header: version, then the menus in `SlotMenu::ALL` order. The media open in A, otherwise an
/// example.
fn header_texts(app: &App) -> (String, [String; 5]) {
    match app.a.as_ref() {
        Some(c) => (
            if c.version.shot.is_empty() {
                c.version.name.clone()
            } else {
                format!("{} · {}", c.version.dept, c.version.short())
            },
            [
                c.seq.ext_upper(),
                crate::readers::layer_label(c.layer.as_deref().unwrap_or("")).to_string(),
                hud::fmt_par(c.par_over.unwrap_or(c.par_auto)),
                c.colorspace.clone(),
                c.view.clone(),
            ],
        ),
        None => (
            "animation · v012".into(),
            ["EXR".into(), "beauty".into(), "1".into(), "ACEScg".into(), "ACES 1.0 - SDR Video".into()],
        ),
    }
}

/// Settings tab: the header copy (click = show / hide), then Cryptomatte.
pub(crate) fn settings_tab(app: &mut App, ui: &mut egui::Ui) {
    egui::Grid::new("slot_bar_grid").num_columns(2).spacing([16.0, 22.0]).show(ui, |ui| {
        crate::settings_ui::grid_label(ui, crate::i18n::tr("Menus affichés"));
        ui.vertical(|ui| {
            ui.label(
                RichText::new(crate::i18n::tr(
                    "Cliquez sur un menu pour l'afficher ou le masquer, en A comme en B. Un menu masqué reste en automatique : la valeur détectée s'applique (colorspace d'après les métadonnées, pixel ratio du fichier, View par défaut) et un réglage fait à la main est abandonné.",
                ))
                .color(Color32::from_gray(185)),
            );
            ui.add_space(8.0);
            editor(app, ui);
            ui.add_space(10.0);
            let all = SlotMenu::ALL.iter().all(|m| app.slot_menu_shown(*m));
            if ui.add_enabled(!all, egui::Button::new(crate::i18n::tr("Tout afficher"))).clicked() {
                app.show_all_slot_menus();
            }
        });
        ui.end_row();
        crate::settings_ui::grid_label(ui, "Cryptomatte");
        crate::settings_ui::cryptomatte_section(app, ui);
        ui.end_row();
    });
}

/// Copy of the A header where each optional menu is a toggle.
fn editor(app: &mut App, ui: &mut egui::Ui) {
    let (version, texts) = header_texts(app);
    let mut toggle = None;
    egui::Frame::new()
        .fill(Color32::from_gray(30))
        .stroke(Stroke::new(1.0, Color32::from_gray(60)))
        .corner_radius(5)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            // one line, or several when the window is too narrow. The version is 0, the menus follow
            const GAP: f32 = 8.0;
            let widths: Vec<f32> = std::iter::once(chip_width(ui, Some("A"), &version))
                .chain(SlotMenu::ALL.iter().zip(&texts).map(|(m, t)| chip_width(ui, menu_texts(*m).0, t)))
                .collect();
            for row in rows(&widths, ui.available_width(), GAP) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for i in row {
                        if i == 0 {
                            chip(ui, "version", Chip::Locked, crate::i18n::tr("Version : toujours affichée"), |ui| {
                                ui.label(RichText::new("A").color(A_C).strong());
                                fake_menu(ui, &version);
                            });
                            continue;
                        }
                        let m = SlotMenu::ALL[i - 1];
                        let on = app.slot_menu_shown(m);
                        let (label, name) = menu_texts(m);
                        let tip = format!(
                            "{name}\n{}",
                            if on { crate::i18n::tr("Clic : masquer") } else { crate::i18n::tr("Clic : afficher") }
                        );
                        let state = if on { Chip::On } else { Chip::Off };
                        if chip(ui, m.key(), state, &tip, |ui| {
                            if let Some(l) = label {
                                ui.add(egui::Label::new(l).selectable(false));
                            }
                            fake_menu(ui, &texts[i - 1]);
                        })
                        .clicked()
                        {
                            toggle = Some((m, !on));
                        }
                    }
                });
            }
        });
    if let Some((m, on)) = toggle {
        app.set_slot_menu(m, on);
    }
}

/// Items of these widths split into lines of at most `max` (at least one item per line).
fn rows(widths: &[f32], max: f32, gap: f32) -> Vec<std::ops::Range<usize>> {
    let mut out = vec![];
    let (mut start, mut x) = (0, 0.0);
    for (i, w) in widths.iter().enumerate() {
        if i > start && x + w > max {
            out.push(start..i);
            (start, x) = (i, 0.0);
        }
        x += w + gap;
    }
    out.push(start..widths.len());
    out
}

/// Width of a `chip` with a label and a `fake_menu`: margins, mark, texts, arrow.
fn chip_width(ui: &egui::Ui, label: Option<&str>, text: &str) -> f32 {
    let w = |t: &str| {
        let font = egui::TextStyle::Body.resolve(ui.style());
        ui.painter().layout_no_wrap(t.to_string(), font, Color32::WHITE).size().x
    };
    let label = label.map_or(0.0, |l| w(l) + 5.0);
    (14.0 + 12.0 + 5.0 + label + w(text).min(MENU_W) + 5.0 + 8.0 + 12.0 + 4.0).ceil()
}

/// Longest text of a `fake_menu`.
const MENU_W: f32 = 170.0;

/// Drawing of a closed menu (text and arrow), not clickable.
fn fake_menu(ui: &mut egui::Ui, text: &str) {
    let w = ui.visuals().widgets.inactive;
    egui::Frame::new()
        .fill(w.weak_bg_fill)
        .stroke(w.bg_stroke)
        .corner_radius(3)
        .inner_margin(Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.set_max_width(MENU_W);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.add(egui::Label::new(text).selectable(false).truncate());
                let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                let c = w.fg_stroke.color;
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![r.left_top() + vec2(0.0, 1.5), r.right_top() + vec2(0.0, 1.5), r.center_bottom()],
                    c,
                    Stroke::NONE,
                ));
            });
        });
}

/// Toggle around a header element: framed and ticked when shown, dashed and faded with a cross when hidden,
/// grey with a padlock when it can't be hidden. Clicking anywhere on it toggles it.
fn chip(ui: &mut egui::Ui, id: &str, state: Chip, tip: &str, add: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let fill = match state {
        Chip::On => Color32::from_rgb(38, 54, 42),
        Chip::Locked => Color32::from_gray(40),
        Chip::Off => Color32::TRANSPARENT,
    };
    let inner = egui::Frame::new()
        .fill(fill)
        .corner_radius(5)
        .inner_margin(Margin { left: 6, right: 8, top: 5, bottom: 5 })
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                mark(ui.painter(), r, state);
                if state == Chip::Off {
                    ui.multiply_opacity(0.45);
                }
                add(ui);
            });
        });
    let rect = inner.response.rect;
    let p = ui.painter();
    match state {
        Chip::On => {
            p.rect_stroke(rect, 5.0, Stroke::new(1.5, ON), egui::StrokeKind::Inside);
        }
        Chip::Locked => {
            p.rect_stroke(rect, 5.0, Stroke::new(1.0, Color32::from_gray(80)), egui::StrokeKind::Inside);
        }
        Chip::Off => {
            let r = rect.shrink(0.5);
            let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            p.extend(egui::Shape::dashed_line(&pts, Stroke::new(1.0, Color32::from_gray(115)), 4.0, 3.0));
        }
    }
    let sense = if state == Chip::Locked { Sense::hover() } else { Sense::click() };
    let resp = ui.interact(rect, ui.scope_id().with(("slot_bar_chip", id)), sense).on_hover_text(tip);
    if resp.hovered() && state != Chip::Locked {
        ui.painter().rect_filled(rect, 5.0, Color32::from_white_alpha(10));
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Tick (shown), cross (hidden) or padlock (always shown), drawn in `r`.
fn mark(p: &egui::Painter, r: Rect, state: Chip) {
    let c = r.center();
    match state {
        Chip::On => {
            let pts = vec![c + vec2(-4.5, 0.0), c + vec2(-1.5, 3.5), c + vec2(4.5, -3.5)];
            p.add(egui::Shape::line(pts, Stroke::new(2.0, ON)));
        }
        Chip::Off => {
            let s = Stroke::new(2.0, OFF);
            p.line_segment([c + vec2(-3.5, -3.5), c + vec2(3.5, 3.5)], s);
            p.line_segment([c + vec2(-3.5, 3.5), c + vec2(3.5, -3.5)], s);
        }
        Chip::Locked => {
            let col = Color32::from_gray(170);
            p.circle_stroke(c + vec2(0.0, -1.5), 3.0, Stroke::new(1.5, col));
            p.rect_filled(Rect::from_center_size(c + vec2(0.0, 2.5), vec2(9.0, 6.5)), 1.5, col);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::rows;

    #[test]
    fn chips_go_to_the_next_line() {
        let w = [100.0, 50.0, 50.0, 80.0];
        assert_eq!(rows(&w, 400.0, 8.0), vec![0..4; 1]);
        assert_eq!(rows(&w, 220.0, 8.0), [0..3, 3..4]);
        assert_eq!(rows(&w, 60.0, 8.0), [0..1, 1..2, 2..3, 3..4]);
    }
}
