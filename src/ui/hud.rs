//! Viewer HUD: frame, warnings, name and size of the medias, zoom, playback speed.

use super::*;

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

/// One line of text on the picture: its runs (text, font, color) side by side.
struct Line {
    runs: Vec<(Arc<egui::Galley>, Color32)>,
    tag: Option<usize>,
}
const TAG_W: f32 = 23.0;

impl Line {
    fn size(&self) -> Vec2 {
        let w: f32 = self.runs.iter().map(|(g, _)| g.size().x).sum::<f32>() + 9.0 * (self.runs.len() as f32 - 1.0);
        let h = self.runs.iter().map(|(g, _)| g.size().y).fold(0.0, f32::max);
        vec2(w + if self.tag.is_some() { TAG_W } else { 0.0 }, h.max(if self.tag.is_some() { 18.0 } else { 0.0 }))
    }
    /// Runs on a common baseline, the first one being the largest.
    fn paint(self, p: &egui::Painter, at: Pos2) {
        let h = self.size().y;
        let mut x = at.x;
        if let Some(w) = self.tag {
            theme::paint_tag(p, Rect::from_center_size(pos2(x + 8.0, at.y + h / 2.0), vec2(16.0, 16.0)), w);
            x += TAG_W;
        }
        for (g, col) in self.runs {
            let small = g.size().y < h * 0.8;
            let y = if small { at.y + h - g.size().y - 4.0 } else { at.y + (h - g.size().y) / 2.0 };
            let w = g.size().x;
            p.galley(pos2(x, y), g, col);
            x += w + 9.0;
        }
    }
}

/// `images`: where the picture(s) are; the texts get a dark box when one of them would lie over a picture.
pub(super) fn hud(app: &App, p: &egui::Painter, rect: Rect, images: &[Rect]) {
    if !app.view.hud {
        return;
    }
    let Some(a) = &app.a else { return };
    let f = app.play.frame;
    let run = |t: String, font: FontId, col: Color32| (p.layout_no_wrap(t, font, col), col);
    let cut = |t: String, font: FontId, col: Color32, w: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(t, font, col);
        job.wrap = egui::text::TextWrapping::truncate_at_width(w.max(60.0));
        (p.layout_job(job), col)
    };
    let small = FontId::proportional(13.0);
    // right: one line per slot shown
    let res = |which: usize| -> String {
        let c = if which == 0 { app.a.as_ref() } else { app.b.as_ref() };
        if let Some(fr) = &app.view.shown[which] {
            return format!("{}×{}", fr.w, fr.h);
        }
        c.and_then(|c| *c.shared.size.lock()).map(|(w, h)| format!("{w}×{h}")).unwrap_or_else(|| "…".into())
    };
    let mut right: Vec<Line> = vec![];
    if app.view.hud_info {
        for (w, c) in [(0, app.a.as_ref()), (1, app.b.as_ref().filter(|_| app.cmp.mode != Mode::A))] {
            let Some(c) = c else { continue };
            let t = format!("{} · {}{}", res(w), c.label(), par_suffix(Some(c)));
            right.push(Line {
                runs: vec![cut(t, small.clone(), theme::TX2, rect.width() * 0.45 - TAG_W)],
                tag: (!app.asm.on).then_some(w),
            });
        }
    }
    let right_w = right.iter().map(|l| l.size().x).fold(0.0, f32::max);
    // left: frame, position in the shot, state, missing frames
    let big = match (app.view.show_tc, app.asm.on) {
        (true, true) => crate::app::asm_timecode(app.asm.pos, app.fps()),
        (true, false) => app.timecode(f),
        _ => format!("{f}"),
    };
    let n = f - app.play.first + 1;
    let tot = app.play.last - app.play.first + 1;
    let mut sub = format!("{n} / {tot}");
    if app.asm.on {
        sub = crate::tf!("montage {} / {}", "edit {} / {}", app.asm.pos, app.asm.edit.last());
        if app.view.show_tc {
            sub = format!("frame {f} · {sub}");
        }
    }
    if app.b.is_some() && app.b_offset() != 0 {
        let fb = f + app.b_offset();
        sub += &format!(" · B : {}", app.b.as_ref().map(|b| b.shared.map(fb)).unwrap_or(fb));
    }
    if app.loading {
        sub += crate::i18n::tr(" · chargement…");
    }
    if app.play.playing && app.play.waiting {
        sub += crate::i18n::tr(" · attente du cache");
    }
    let mut runs = vec![run(big, bold(22.0), Color32::WHITE), run(sub, small.clone(), theme::TX2)];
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
        let nb: usize = other.iter().map(|s| s.bad_count()).sum();
        miss += &crate::tf!(
            "{}+{nb} dans {} autre{} séq.",
            "{}+{nb} in {} other{} seq.",
            if miss.is_empty() { crate::i18n::tr("Séquence lue complète · ") } else { " · " },
            other.len(),
            if other.len() > 1 { "s" } else { "" }
        );
    }
    for (tag, c) in [("", Some(a)), ("B : ", app.b.as_ref().filter(|_| app.cmp.mode != Mode::A))] {
        if let Some(d) = c.and_then(|c| c.shared.damaged.lock().clone()) {
            miss += &format!("{}⚠ {tag}{d}", if miss.is_empty() { "" } else { " · " });
        }
    }
    if !miss.is_empty() {
        let used: f32 = runs.iter().map(|(g, _)| g.size().x + 9.0).sum();
        runs.push(cut(miss, bold(13.0), WARN_C, rect.width() - used - right_w - 60.0));
    }
    let mut left = vec![Line { runs, tag: None }];
    if !a.version.range_warning.is_empty() && !a.version.validated {
        let w =
            crate::tf!("⚠ Plage ≠ version précédente : {}", "⚠ Range ≠ previous version: {}", a.version.range_warning);
        left.push(Line { runs: vec![cut(w, bold(13.0), WARN_C, rect.width() * 0.5)], tag: None });
    }
    let zoom = format!("{:.0} %", app.view.zoom * 100.0);
    let zoom = vec![Line { runs: vec![run(zoom, small.clone(), theme::TX2)], tag: None }];
    // measured playback speed
    let mut fps = vec![];
    if app.play.playing {
        let runs = vec![run(format!("{:.1} fps", app.play.real_fps), small, theme::TX2)];
        fps.push(Line { runs, tag: None });
    }

    let size = |ls: &[Line]| {
        let w = ls.iter().map(|l| l.size().x).fold(0.0, f32::max);
        vec2(w, ls.iter().map(|l| l.size().y).sum::<f32>() + 2.0 * (ls.len() as f32 - 1.0))
    };
    let (sl, sr, sz, sf) = (size(&left), size(&right), size(&zoom), size(&fps));
    let blocks = [
        (Rect::from_min_size(rect.min + vec2(12.0, 10.0), sl), left, false),
        (Rect::from_min_size(pos2(rect.right() - 12.0 - sr.x, rect.top() + 14.0), sr), right, true),
        (Rect::from_min_size(pos2(rect.left() + 12.0, rect.bottom() - 10.0 - sz.y), sz), zoom, false),
        (Rect::from_min_size(rect.max - vec2(12.0, 10.0) - sf, sf), fps, true),
    ];
    let over = blocks.iter().any(|(r, l, _)| !l.is_empty() && images.iter().any(|i| i.intersects(*r)));
    for (r, lines, to_right) in blocks {
        if lines.is_empty() {
            continue;
        }
        if over {
            p.rect_filled(r.expand2(vec2(8.0, 2.0)), theme::R, Color32::from_black_alpha(158));
        }
        let mut y = r.top();
        for l in lines {
            let s = l.size();
            l.paint(p, pos2(if to_right { r.right() - s.x } else { r.left() }, y));
            y += s.y + 2.0;
        }
    }
}
