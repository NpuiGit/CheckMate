//! Barre de temps : frames en cache (A vert, B bleu), manquantes (rouge / orange), annotées (points jaunes),
//! points d'entrée / sortie, graduations.

use egui::{pos2, vec2, Color32, FontId, Rect, Sense, Stroke};
use std::collections::HashSet;

#[derive(Default)]
pub struct Timeline {
    pub first: i64,
    pub last: i64,
    pub frame: i64,
    pub cached: HashSet<i64>,
    pub cached_b: HashSet<i64>,
    pub missing: HashSet<i64>,
    pub missing_b: HashSet<i64>,
    pub annotated: HashSet<i64>,
    pub inp: Option<i64>,
    pub out: Option<i64>,
}

impl Timeline {
    /// Dessine la barre ; renvoie la frame cliquée / glissée.
    pub fn ui(&self, ui: &mut egui::Ui) -> Option<i64> {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click_and_drag());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, Color32::from_rgb(30, 30, 32));
        let n = (self.last - self.first + 1).max(1) as f32;
        let x0 = rect.left() + 10.0;
        let w = (rect.width() - 20.0).max(1.0);
        let fw = w / n;
        let x = |f: i64| x0 + (f - self.first) as f32 / n * w;
        let h = rect.height();
        let top = rect.top();
        p.rect_filled(Rect::from_min_size(pos2(x0, top + 8.0), vec2(w, h - 16.0)), 0.0, Color32::from_rgb(48, 48, 52));
        if self.inp.is_some() || self.out.is_some() {
            let a = x(self.inp.unwrap_or(self.first));
            let b = x(self.out.unwrap_or(self.last) + 1);
            p.rect_filled(
                Rect::from_min_max(pos2(a, top + 8.0), pos2(b, top + h - 8.0)),
                0.0,
                Color32::from_rgb(70, 70, 90),
            );
        }
        // plages contiguës pour limiter le nombre de rectangles
        let runs = |set: &HashSet<i64>| -> Vec<(i64, i64)> {
            let mut v: Vec<i64> = set.iter().copied().filter(|f| *f >= self.first && *f <= self.last).collect();
            v.sort_unstable();
            let mut out = vec![];
            let mut i = 0;
            while i < v.len() {
                let mut j = i;
                while j + 1 < v.len() && v[j + 1] == v[j] + 1 {
                    j += 1;
                }
                out.push((v[i], v[j]));
                i = j + 1;
            }
            out
        };
        for (set, y, col) in [
            (&self.cached, h - 12.0, Color32::from_rgb(60, 180, 90)),
            (&self.cached_b, h - 8.0, Color32::from_rgb(60, 130, 200)),
        ] {
            for (a, b) in runs(set) {
                p.rect_filled(
                    Rect::from_min_size(pos2(x(a), top + y), vec2(((b - a + 1) as f32 * fw).max(1.0), 3.0)),
                    0.0,
                    col,
                );
            }
        }
        for (set, col) in
            [(&self.missing, Color32::from_rgb(230, 50, 50)), (&self.missing_b, Color32::from_rgb(230, 120, 50))]
        {
            for (a, b) in runs(set) {
                p.rect_filled(
                    Rect::from_min_size(pos2(x(a), top + 8.0), vec2(((b - a + 1) as f32 * fw).max(2.0), h - 22.0)),
                    0.0,
                    col,
                );
            }
        }
        for f in &self.annotated {
            if *f >= self.first && *f <= self.last {
                p.circle_filled(pos2(x(*f) + fw / 2.0, top + 5.0), 3.0, Color32::from_rgb(255, 200, 0));
            }
        }
        // graduations
        let mut step = (60.0 / fw.max(1e-3)) as i64;
        step = step.max(1);
        for nice in [1, 2, 5, 10, 20, 25, 50, 100, 200, 500, 1000, 2000, 5000] {
            if nice >= step {
                step = nice;
                break;
            }
        }
        let mut f = (self.first.div_euclid(step)) * step;
        while f <= self.last {
            if f >= self.first {
                let xx = x(f);
                p.line_segment(
                    [pos2(xx, top + 8.0), pos2(xx, top + 14.0)],
                    Stroke::new(1.0, Color32::from_rgb(120, 120, 130)),
                );
                p.text(
                    pos2(xx + 2.0, top + 13.0),
                    egui::Align2::LEFT_TOP,
                    f.to_string(),
                    FontId::proportional(10.0),
                    Color32::from_rgb(120, 120, 130),
                );
            }
            f += step;
        }
        let xx = x(self.frame);
        p.rect_filled(
            Rect::from_min_size(pos2(xx, top + 4.0), vec2(fw.max(2.0), h - 8.0)),
            0.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 90),
        );
        p.line_segment([pos2(xx, top + 2.0), pos2(xx, top + h - 2.0)], Stroke::new(2.0, Color32::WHITE));
        if resp.clicked() || resp.dragged() || resp.is_pointer_button_down_on() {
            if let Some(pp) = resp.interact_pointer_pos() {
                let f = self.first + ((pp.x - x0) / w * n).floor() as i64;
                return Some(f.clamp(self.first, self.last));
            }
        }
        None
    }
}
