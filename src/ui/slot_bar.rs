//! Settings > A-B bar tab: which menus the A and B headers show, picked on a clickable copy of the header (the
//! real headers above change at once).

use super::theme::Tip as _;
use super::*;

/// Look of a toggle in the header copy.
#[derive(Clone, Copy, PartialEq)]
enum Chip {
    /// always shown (version menu)
    Locked,
    On,
    Off,
}

/// Label in front of the value and tooltip name of each optional menu.
fn menu_texts(m: SlotMenu) -> (Option<&'static str>, &'static str) {
    match m {
        SlotMenu::Seq => (None, crate::i18n::tr("Séquence (EXR, JPG…)")),
        SlotMenu::Aov => (Some("AOV"), crate::i18n::tr("AOV (calques de l'EXR)")),
        SlotMenu::Par => (Some("Pxl"), crate::i18n::tr("Pixel ratio (anamorphose)")),
        SlotMenu::Input => (Some(crate::i18n::tr("Entrée")), crate::i18n::tr("Colorspace d'entrée")),
        SlotMenu::View => (Some("View"), crate::i18n::tr("View OCIO")),
    }
}

/// Texts of A's header: version, then the menus in `SlotMenu::ALL` order. The media open in A, otherwise an
/// example.
fn header_texts(app: &App) -> (String, [String; 5]) {
    match app.a.as_ref() {
        Some(c) => (
            c.version.label(),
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

/// Settings tab: the menus of the header (click = show / hide), then Cryptomatte.
pub(crate) fn settings_tab(app: &mut App, ui: &mut egui::Ui) {
    let tr = crate::i18n::tr;
    crate::settings_ui::group(ui, true, tr("Menus affichés"), |ui| {
        crate::settings_ui::row(ui, |ui| {
            theme::hint(ui, tr("Cliquez sur un menu pour l'afficher ou le masquer, en A comme en B."));
            theme::help(ui, tr("Cliquez sur un menu pour l'afficher ou le masquer, en A comme en B. Un menu masqué reste en automatique : la valeur détectée s'applique (colorspace d'après les métadonnées, pixel ratio du fichier, View par défaut) et un réglage fait à la main est abandonné."));
        });
        editor(app, ui);
        let all = SlotMenu::ALL.iter().all(|m| app.slot_menu_shown(*m));
        ui.add_enabled_ui(!all, |ui| {
            if theme::icon_text(ui, "", tr("Tout afficher")).clicked() {
                app.show_all_slot_menus();
            }
        });
        theme::hint(ui, tr("Un menu masqué reste en automatique."));
    });
    crate::settings_ui::group(ui, false, "Cryptomatte", |ui| crate::settings_ui::cryptomatte_section(app, ui));
}

/// The version, then each optional menu as a toggle.
fn editor(app: &mut App, ui: &mut egui::Ui) {
    let (version, texts) = header_texts(app);
    let mut toggle = None;
    const GAP: f32 = 8.0;
    // one line, or several when the window is too narrow. The version is 0, the menus follow
    let widths: Vec<f32> = std::iter::once(chip_width(ui, None, &version))
        .chain(SlotMenu::ALL.iter().zip(&texts).map(|(m, t)| chip_width(ui, menu_texts(*m).0, t)))
        .collect();
    for row in rows(&widths, ui.available_width(), GAP) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for i in row {
                if i == 0 {
                    chip(ui, widths[0], Chip::Locked, None, &version, crate::i18n::tr("Version : toujours affichée"));
                    continue;
                }
                let m = SlotMenu::ALL[i - 1];
                let on = app.slot_menu_shown(m);
                let (label, name) = menu_texts(m);
                let click = if on { crate::i18n::tr("Clic : masquer") } else { crate::i18n::tr("Clic : afficher") };
                let state = if on { Chip::On } else { Chip::Off };
                if chip(ui, widths[i], state, label, &texts[i - 1], &format!("{name}\n{click}")).clicked() {
                    toggle = Some((m, !on));
                }
            }
        });
    }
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

/// Longest value written in a chip.
const TEXT_W: f32 = 260.0;

fn chip_text(ui: &egui::Ui, text: &str) -> Arc<egui::Galley> {
    let t = egui::WidgetText::from(text);
    t.into_galley(ui, Some(egui::TextWrapMode::Truncate), TEXT_W, egui::TextStyle::Body)
}

/// Width of a [`chip`]: margins, icon, texts.
fn chip_width(ui: &egui::Ui, label: Option<&str>, text: &str) -> f32 {
    let label = label.map_or(0.0, |l| chip_text(ui, l).size().x + 8.0);
    (22.0 + 15.0 + 8.0 + label + chip_text(ui, text).size().x).ceil()
}

/// Menu of the header, as a toggle: eye and raised when shown, crossed eye, outline and struck text when hidden,
/// padlock when it can't be hidden.
fn chip(ui: &mut egui::Ui, w: f32, state: Chip, label: Option<&str>, text: &str, tip: &str) -> egui::Response {
    let sense = if state == Chip::Locked { Sense::hover() } else { Sense::click() };
    let (r, resp) = ui.allocate_exact_size(vec2(w, 34.0), sense);
    let hot = resp.hovered() && state != Chip::Locked;
    let p = ui.painter();
    let faint = Color32::from_gray(0x8c);
    let (icon, icon_fg, label_fg, fg) = match state {
        Chip::Locked => ("lock-simple", theme::TX3, theme::TX2, theme::TX),
        Chip::On => ("eye", theme::TX, theme::TX2, theme::TX),
        Chip::Off => ("eye-slash", faint, faint, faint),
    };
    if state == Chip::Off {
        let edge = Stroke::new(1.0, Color32::from_gray(if hot { 0x6a } else { 0x47 }));
        p.rect_stroke(r, theme::R, edge, egui::StrokeKind::Inside);
    } else {
        p.rect_filled(r, theme::R, if hot { theme::HOVER } else { theme::RAISE });
    }
    let mut x = r.left() + 11.0;
    icons::draw_sized(p, Rect::from_min_size(pos2(x, r.top()), vec2(15.0, r.height())), icon, 15.0, icon_fg);
    x += 23.0;
    let mut write = |t: &str, col: Color32| {
        let g = chip_text(ui, t);
        let at = pos2(x, r.center().y - g.size().y / 2.0);
        x += g.size().x + 8.0;
        let area = Rect::from_min_size(at, g.size());
        p.galley_with_override_text_color(at, g, col);
        area
    };
    if let Some(l) = label {
        write(l, label_fg);
    }
    let area = write(text, fg);
    if state == Chip::Off {
        p.hline(area.x_range(), area.center().y + 1.0, Stroke::new(1.0, faint));
    }
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.tip(tip)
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
