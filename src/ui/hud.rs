//! Viewer HUD and PAR menu.

use super::*;

pub(super) fn hud_box(
    p: &egui::Painter,
    pos: Pos2,
    text: &str,
    font: FontId,
    col: Color32,
    bg: Color32,
    h: f32,
    align_right: bool,
) -> f32 {
    let g = p.layout_no_wrap(text.to_string(), font, col);
    let w = g.size().x + 14.0;
    let x = if align_right { pos.x - w } else { pos.x };
    p.rect_filled(Rect::from_min_size(pos2(x, pos.y), vec2(w, h)), 0.0, bg);
    p.galley(pos2(x + 7.0, pos.y + (h - g.size().y) / 2.0), g, col);
    w
}

/// "· PAR 2" in the HUD when pixels aren't square.
pub(super) fn par_suffix(c: Option<&crate::app::ClipState>) -> String {
    match c.map(|c| c.par()) {
        Some(p) if (p - 1.0).abs() > 1e-3 => format!(" · Pxl {}", fmt_par(p)),
        _ => String::new(),
    }
}
pub(super) fn fmt_par(p: f32) -> String {
    let s = format!("{:.3}", p);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
/// Common anamorphic values offered in the PAR menu.
pub(super) const PAR_PRESETS: [f32; 6] = [1.0, 1.25, 1.33, 1.5, 1.8, 2.0];

pub(super) fn par_menu(app: &mut App, ui: &mut egui::Ui, which: usize) {
    let (auto, over) = {
        let c = if which == 0 { app.a.as_ref().unwrap() } else { app.b.as_ref().unwrap() };
        (c.par_auto, c.par_over)
    };
    let cur = over.unwrap_or(auto);
    let mut text = RichText::new(fmt_par(cur));
    if over.is_some() {
        text = text.color(Color32::from_rgb(255, 170, 60));
    }
    ui.label(crate::i18n::tr("Pxl :"));
    let mut pick: Option<Option<f32>> = None;
    let id = egui::Id::unique(("par_custom", which));
    egui::ComboBox::from_id_salt(("par", which))
        .selected_text(text)
        .width(44.0)
        .height(400.0)
        .show_ui(ui, |ui| {
            ui.label(RichText::new("pixel ratio").small().weak());
            if ui.selectable_label(over.is_none(), crate::tf!("Auto ({})", "Auto ({})", fmt_par(auto))).clicked() {
                pick = Some(None);
            }
            ui.separator();
            for p in PAR_PRESETS {
                if ui.selectable_label(over.map(|o| (o - p).abs() < 1e-3).unwrap_or(false), fmt_par(p)).clicked() {
                    pick = Some(Some(p));
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Autre :"));
                let mut v: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(cur);
                let r = ui.add(egui::DragValue::new(&mut v).range(0.1..=10.0).speed(0.01).fixed_decimals(3));
                ui.data_mut(|d| d.insert_temp(id, v));
                if (r.lost_focus() || r.drag_stopped() || ui.button("OK").clicked()) && (v - cur).abs() > 1e-4 {
                    pick = Some(Some(v));
                }
            });
        })
        .response
        .on_hover_text(crate::tf!(
        "Pixel aspect ratio (anamorphique : 2, 1.8…)\nMétadonnées : {}{}\nLe choix forcé est mémorisé pour ce média.",
        "Pixel aspect ratio (anamorphic: 2, 1.8…)\nMetadata: {}{}\nA forced value is remembered for this media.",
        fmt_par(auto),
        if over.is_some() { if crate::i18n::en() { "  ·  forced" } else { "  ·  forcé" } } else { "" }
    ));
    if let Some(p) = pick {
        ui.data_mut(|d| d.remove::<f32>(id));
        app.set_par(which, p);
    }
}

pub(super) fn hud(app: &App, p: &egui::Painter, rect: Rect) {
    if !app.view.hud {
        return;
    }
    let Some(a) = &app.a else { return };
    let f = app.play.frame;
    let bg = Color32::from_black_alpha(150);
    let x0 = rect.left() + 8.0;
    let y0 = rect.top() + 8.0;
    let big = if app.view.show_tc { app.timecode(f) } else { format!("{f}") };
    let bw = hud_box(p, pos2(x0, y0), &big, bold(22.0), Color32::WHITE, bg, 30.0, false);
    let fw = bw.max(120.0);
    // project shot of this part of the edit (scene detection), right of the frame number / timecode
    let mut xm = x0 + fw + 6.0;
    if let Some(s) = app.scenes_shot_label(f) {
        xm = x0 + bw + 6.0;
        xm += hud_box(p, pos2(xm, y0), &s, bold(15.0), Color32::from_rgb(235, 235, 240), bg, 30.0, false) + 6.0;
    }
    // missing frames
    let bad: Vec<i64> =
        a.shared.bad_frames().into_iter().filter(|b| *b >= app.play.first && *b <= app.play.last).collect();
    let mut miss = String::new();
    if !bad.is_empty() {
        let pl = if bad.len() > 1 { "s" } else { "" };
        miss = crate::tf!(
            "{} manquante{pl} / illisible{pl} : {}",
            "{} missing / unreadable: {}",
            bad.len(),
            scanner::ranges(&bad)
        );
    }
    let other: Vec<_> = a
        .version
        .sequences
        .iter()
        .filter(|s| s.kind == SeqKind::Images && !Arc::ptr_eq(s, &a.seq) && s.has_bad())
        .collect();
    if !other.is_empty() {
        let nb: usize = other.iter().map(|s| s.bad_frames().len()).sum();
        miss += &crate::tf!(
            "{}+{nb} dans {} autre{} séq.",
            "{}+{nb} in {} other{} seq.",
            if miss.is_empty() { crate::i18n::tr("Séquence lue complète   ·   ") } else { "   ·   " },
            other.len(),
            if other.len() > 1 { "s" } else { "" }
        );
    }
    // right-hand lines
    let res = |which: usize| -> String {
        let c = if which == 0 { app.a.as_ref() } else { app.b.as_ref() };
        if let Some(fr) = &app.view.shown[which] {
            return format!("{}×{}{}", fr.w, fr.h, par_suffix(c));
        }
        c.and_then(|c| *c.shared.size.lock())
            .map(|(w, h)| format!("{w}×{h}{}", par_suffix(c)))
            .unwrap_or_else(|| "…".into())
    };
    let mut right = vec![];
    if app.view.hud_info {
        right.push(format!("A : {}   ·   {}", res(0), a.label()));
    }
    if let Some(b) = app.b.as_ref().filter(|_| app.view.hud_info) {
        if app.cmp.mode != Mode::A {
            right.push(format!("B : {}   ·   {}", res(1), b.label()));
        }
    }
    let small = FontId::proportional(12.0);
    let right_w = right
        .iter()
        .map(|s| p.layout_no_wrap(s.clone(), small.clone(), Color32::WHITE).size().x + 24.0)
        .fold(0.0, f32::max)
        .min(rect.width() * 0.45);
    if !miss.is_empty() {
        let maxw = (rect.right() - xm - right_w - 20.0).max(100.0);
        let mut job = egui::text::LayoutJob::simple_singleline(miss, bold(15.0), WARN_C);
        job.wrap = egui::text::TextWrapping::truncate_at_width(maxw);
        let g = p.layout_job(job);
        p.rect_filled(Rect::from_min_size(pos2(xm, y0), vec2(g.size().x + 14.0, 30.0)), 0.0, bg);
        p.galley(pos2(xm + 7.0, y0 + (30.0 - g.size().y) / 2.0), g, WARN_C);
    }
    let n = f - app.play.first + 1;
    let tot = app.play.last - app.play.first + 1;
    let mut sub = format!("{n} / {tot}");
    if app.b.is_some() && app.b_offset() != 0 {
        sub += &format!(
            "   ·   B : {}",
            app.b.as_ref().map(|b| b.shared.map(f + app.b_offset())).unwrap_or(f + app.b_offset())
        );
    }
    if app.loading {
        sub += crate::i18n::tr("   ·   chargement…");
    }
    if app.play.playing && app.play.waiting {
        sub += crate::i18n::tr("   ·   attente du cache");
    }
    let mut y = y0 + 36.0;
    hud_box(p, pos2(x0, y), &sub, small.clone(), Color32::WHITE, Color32::from_black_alpha(140), 18.0, false);
    y += 20.0;
    if !a.version.range_warning.is_empty() && !a.version.validated {
        hud_box(
            p,
            pos2(x0, y),
            &crate::tf!("⚠ Plage ≠ version précédente : {}", "⚠ Range ≠ previous version: {}", a.version.range_warning),
            bold(13.0),
            WARN_C,
            bg,
            20.0,
            false,
        );
    }
    for (i, s) in right.iter().enumerate() {
        let mut job = egui::text::LayoutJob::simple_singleline(s.clone(), small.clone(), Color32::WHITE);
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() * 0.45 - 24.0).max(150.0));
        let g = p.layout_job(job);
        let w = g.size().x + 12.0;
        let r = Rect::from_min_size(pos2(rect.right() - w - 8.0, y0 + i as f32 * 20.0), vec2(w, 18.0));
        p.rect_filled(r, 0.0, Color32::from_black_alpha(140));
        p.galley(pos2(r.left() + 6.0, r.top() + (18.0 - g.size().y) / 2.0), g, Color32::WHITE);
    }
    let yb = rect.bottom() - 26.0;
    hud_box(
        p,
        pos2(x0, yb),
        &format!("{:.0} %", app.view.zoom * 100.0),
        small,
        Color32::WHITE,
        Color32::from_black_alpha(140),
        18.0,
        false,
    );
}
