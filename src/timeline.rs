//! Timeline: cached frames (A green, B blue), missing (red / orange), notes (yellow bars over their frames,
//! stacked on lanes when they overlap), in / out points, graduations.

use egui::{pos2, vec2, Color32, FontId, Rect, Sense, Stroke};
use std::collections::HashSet;

/// Color of a note's bar above the timeline (also marks the selected note card).
pub const NOTE_BAR: Color32 = Color32::from_rgb(255, 190, 0);

#[derive(Default)]
pub struct Timeline {
    pub first: i64,
    pub last: i64,
    pub frame: i64,
    pub cached: HashSet<i64>,
    pub cached_b: HashSet<i64>,
    pub missing: HashSet<i64>,
    pub missing_b: HashSet<i64>,
    /// review notes of the version in A, one bar each
    pub notes: Vec<NoteMark>,
    /// id of the selected note
    pub selected: Option<String>,
    pub inp: Option<i64>,
    pub out: Option<i64>,
}

/// A note's bar: its frames, its lane (0 = top) and the text shown on hover.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteMark {
    pub id: String,
    pub frame_in: i64,
    pub frame_out: i64,
    pub lane: usize,
    pub tip: String,
}

/// What the user did on the timeline.
#[derive(Debug, PartialEq)]
pub enum Hit {
    /// clicked / dragged frame (scrubbing)
    Frame(i64),
    /// click on a note bar: its id and first frame
    Note(String, i64),
    /// a bar edge dragged: note id, new first and last frame, `done` on release (time to save)
    Range { id: String, frame_in: i64, frame_out: i64, done: bool },
}

/// Bar edge being dragged (kept in egui's memory between frames): note id, left edge, frame of the other edge.
#[derive(Clone)]
struct EdgeDrag {
    id: String,
    left: bool,
    other: i64,
}

/// Bars of the notes, each on the first lane free at its first frame (notes sorted by first frame).
pub fn note_marks(notes: &[crate::annotations::Note]) -> Vec<NoteMark> {
    let mut sorted: Vec<&crate::annotations::Note> = notes.iter().collect();
    sorted.sort_by_key(|n| (n.frame_in, n.frame_out));
    let mut lane_end: Vec<i64> = vec![];
    sorted
        .into_iter()
        .map(|n| {
            let lane = match lane_end.iter().position(|e| *e < n.frame_in) {
                Some(l) => l,
                None => {
                    lane_end.push(i64::MIN);
                    lane_end.len() - 1
                }
            };
            lane_end[lane] = n.frame_out;
            NoteMark { id: n.id.clone(), frame_in: n.frame_in, frame_out: n.frame_out, lane, tip: n.summary() }
        })
        .collect()
}

/// Height of a note lane and of a bar in it.
const LANE_H: f32 = 4.0;
pub const BAR_H: f32 = 2.0;
/// Lanes drawn at most (deeper overlaps share the last one).
const MAX_LANES: usize = 4;

impl Timeline {
    /// Draws the bar; returns the clicked / dragged frame, or the clicked note.
    pub fn ui(&self, ui: &mut egui::Ui) -> Option<Hit> {
        let lanes = self.notes.iter().map(|m| m.lane + 1).max().unwrap_or(1).min(MAX_LANES);
        // the bars use the 8 px above the track for one lane; more lanes make the timeline taller
        let extra = (lanes as f32 - 1.0) * LANE_H;
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0 + extra), Sense::click_and_drag());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, Color32::from_rgb(30, 30, 32));
        let n = (self.last - self.first + 1).max(1) as f32;
        let x0 = rect.left() + 10.0;
        let w = (rect.width() - 20.0).max(1.0);
        let fw = w / n;
        let x = |f: i64| x0 + (f - self.first) as f32 / n * w;
        let h = rect.height() - extra;
        let top = rect.top() + extra;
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
        // contiguous ranges to limit the number of rectangles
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
        // note bars, one frame wide at least (2 px when frames are thinner)
        let mut bars: Vec<(Rect, &NoteMark)> = vec![];
        for m in &self.notes {
            if m.frame_out < self.first || m.frame_in > self.last {
                continue;
            }
            let (a, b) = (m.frame_in.max(self.first), m.frame_out.min(self.last));
            let y = rect.top() + 2.0 + m.lane.min(MAX_LANES - 1) as f32 * LANE_H;
            let r = Rect::from_min_size(pos2(x(a), y), vec2(((b - a + 1) as f32 * fw).max(2.0), BAR_H));
            bars.push((r, m));
        }
        let hover = resp.hover_pos();
        // the hit zone is a little larger than the bar (thin bars stay easy to point at)
        let hit_at =
            |pos: egui::Pos2| bars.iter().rev().find(|(r, _)| r.expand2(vec2(2.0, 2.0)).contains(pos)).map(|(_, m)| *m);
        let hovered = hover.and_then(hit_at);
        // edge of a bar under the pointer (4 px around it); a narrow bar gives the side nearest the pointer
        let edge_at = |pos: egui::Pos2| -> Option<(&NoteMark, bool)> {
            bars.iter().rev().find_map(|(r, m)| {
                if !r.expand2(vec2(4.0, 2.0)).contains(pos) {
                    return None;
                }
                let (dl, dr) = ((pos.x - r.left()).abs(), (pos.x - r.right()).abs());
                if r.width() < 12.0 {
                    Some((*m, dl < dr))
                } else if dl <= 4.0 {
                    Some((*m, true))
                } else if dr <= 4.0 {
                    Some((*m, false))
                } else {
                    None
                }
            })
        };
        let drag_id = egui::Id::unique("timeline_note_edge");
        let mut drag: Option<EdgeDrag> = ui.data(|d| d.get_temp(drag_id));
        for (r, m) in &bars {
            let sel = self.selected.as_deref() == Some(m.id.as_str());
            let hot = hovered.is_some_and(|h| h.id == m.id);
            let col = if sel {
                Color32::from_rgb(255, 235, 140)
            } else if hot {
                Color32::from_rgb(255, 215, 60)
            } else {
                NOTE_BAR
            };
            p.rect_filled(*r, 1.0, col);
            if sel {
                p.rect_stroke(*r, 1.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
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
        if drag.is_some() || hover.and_then(edge_at).is_some() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if let (Some(m), None) = (hovered, &drag) {
            resp.clone().on_hover_text_at_pointer(&m.tip);
        }
        // dragging a bar edge changes the note's range (the other edge stays)
        let frame_at = |px: f32| (self.first + ((px - x0) / w * n).floor() as i64).clamp(self.first, self.last);
        if resp.drag_started() {
            drag = ui.input(|i| i.pointer.press_origin()).and_then(edge_at).map(|(m, left)| EdgeDrag {
                id: m.id.clone(),
                left,
                other: if left { m.frame_out } else { m.frame_in },
            });
            match &drag {
                Some(d) => {
                    ui.data_mut(|m| m.insert_temp(drag_id, d.clone()));
                }
                None => ui.data_mut(|m| m.remove::<EdgeDrag>(drag_id)),
            }
        }
        if let Some(d) = drag {
            let done = resp.drag_stopped() || !resp.is_pointer_button_down_on();
            if done {
                ui.data_mut(|m| m.remove::<EdgeDrag>(drag_id));
            }
            if let Some(pp) = resp.interact_pointer_pos().or(hover) {
                let f = frame_at(pp.x);
                let (a, b) = if d.left { (f.min(d.other), d.other) } else { (d.other, f.max(d.other)) };
                return Some(Hit::Range { id: d.id, frame_in: a, frame_out: b, done });
            }
            return None;
        }
        // a press on a bar selects its note on release (no scrubbing), unless the pointer drags away
        // (egui forgets the press origin on release: the click is tested at its own position)
        if resp.clicked() {
            if let Some(m) = resp.interact_pointer_pos().and_then(hit_at) {
                return Some(Hit::Note(m.id.clone(), m.frame_in));
            }
        }
        let on_bar = ui.input(|i| i.pointer.press_origin()).and_then(hit_at);
        if on_bar.is_some() && !resp.dragged() {
            return None;
        }
        if resp.clicked() || resp.dragged() || resp.is_pointer_button_down_on() {
            if let Some(pp) = resp.interact_pointer_pos() {
                return Some(Hit::Frame(frame_at(pp.x)));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::Note;

    fn note(a: i64, b: i64) -> Note {
        let mut n = Note::new(a);
        n.frame_out = b;
        n
    }

    /// Overlapping notes go on the next free lane; a lane is reused once the previous bar has ended.
    #[test]
    fn lanes() {
        let m = note_marks(&[note(10, 20), note(15, 15), note(21, 25), note(16, 30), note(40, 40)]);
        let lanes: Vec<(i64, usize)> = m.iter().map(|m| (m.frame_in, m.lane)).collect();
        assert_eq!(lanes, vec![(10, 0), (15, 1), (16, 1), (21, 0), (40, 0)]);
    }
}
