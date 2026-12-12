//! Timeline: cached frames (A green, B blue), missing (red / orange), notes (yellow bars over their frames,
//! stacked on lanes when they overlap), shot changes (notches on the cache bars, the playhead snaps to them),
//! in / out points, graduations.

use egui::{pos2, vec2, Color32, FontId, Rect, Sense, Stroke};
use std::collections::HashSet;

/// Contiguous ranges of frames (sorted), to draw few rectangles.
pub fn frame_runs(mut v: Vec<i64>) -> Vec<(i64, i64)> {
    v.sort_unstable();
    v.dedup();
    let mut out: Vec<(i64, i64)> = vec![];
    for f in v {
        match out.last_mut() {
            Some(r) if r.1 + 1 == f => r.1 = f,
            _ => out.push((f, f)),
        }
    }
    out
}

/// Color of a note's bar above the timeline (also marks the selected note card).
pub const NOTE_BAR: Color32 = Color32::from_rgb(255, 190, 0);

#[derive(Default)]
pub struct Timeline {
    pub first: i64,
    pub last: i64,
    pub frame: i64,
    /// cached frames of A and B (B realigned), as sorted ranges: rebuilt a few times a second,
    /// not on every interface frame (a long movie can have tens of thousands of cached frames)
    pub cached: Vec<(i64, i64)>,
    pub cached_b: Vec<(i64, i64)>,
    /// number of cached frames of A
    pub cached_count: usize,
    pub missing: HashSet<i64>,
    pub missing_b: HashSet<i64>,
    /// review notes of the version in A, one bar each
    pub notes: Vec<NoteMark>,
    /// id of the selected note
    pub selected: Option<String>,
    pub inp: Option<i64>,
    pub out: Option<i64>,
    /// shot changes from scene detection (first frame of each shot), sorted; empty when hidden
    pub cuts: Vec<i64>,
    /// the notches can be moved, deleted and added (scene detection shown)
    pub cuts_edit: bool,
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
    /// a shot-change notch dragged from frame `from` to `to`, `done` on release (time to save)
    CutMove { from: i64, to: i64, done: bool },
    /// double click on the track: a notch added at this frame
    CutAdd(i64),
    /// right click on a notch: deleted
    CutRemove(i64),
}

/// Notch being dragged (kept in egui's memory between frames): its current frame.
#[derive(Clone, Copy)]
struct CutDrag {
    at: i64,
}

/// Distance (px) under which the playhead snaps to a notch while scrubbing, and a notch is picked by the mouse.
const SNAP_PX: f32 = 6.0;
const PICK_PX: f32 = 4.0;
/// Notches: their color, and when pointed at or dragged.
const CUT_C: Color32 = Color32::from_rgb(200, 200, 205);
const CUT_HOT: Color32 = Color32::WHITE;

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
        let clip = |runs: &[(i64, i64)]| -> Vec<(i64, i64)> {
            runs.iter()
                .filter(|(a, b)| *b >= self.first && *a <= self.last)
                .map(|&(a, b)| (a.max(self.first), b.min(self.last)))
                .collect()
        };
        for (runs, y, col) in [
            (&self.cached, h - 12.0, Color32::from_rgb(60, 180, 90)),
            (&self.cached_b, h - 8.0, Color32::from_rgb(60, 130, 200)),
        ] {
            for (a, b) in clip(runs) {
                p.rect_filled(
                    Rect::from_min_size(pos2(x(a), top + y), vec2(((b - a + 1) as f32 * fw).max(1.0), 3.0)),
                    0.0,
                    col,
                );
            }
        }
        let runs = |set: &HashSet<i64>| -> Vec<(i64, i64)> {
            frame_runs(set.iter().copied().filter(|f| *f >= self.first && *f <= self.last).collect())
        };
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
        // shot changes: a thin notch across the cache bars, at the start of the shot's first frame
        let cut_drag_id = egui::Id::unique("timeline_cut_drag");
        let mut cut_drag: Option<CutDrag> = ui.data(|d| d.get_temp(cut_drag_id));
        let in_cut_zone = |pos: egui::Pos2| pos.y >= top + h - 20.0 && pos.y <= top + h;
        // notch under the pointer (nearest one)
        let cut_at = |pos: egui::Pos2| -> Option<i64> {
            if !self.cuts_edit || !in_cut_zone(pos) {
                return None;
            }
            self.cuts
                .iter()
                .copied()
                .filter(|c| *c >= self.first && *c <= self.last)
                .map(|c| (c, (x(c) - pos.x).abs()))
                .filter(|(_, d)| *d <= PICK_PX)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(c, _)| c)
        };
        let hot_cut = cut_drag.map(|d| d.at).or_else(|| resp.hover_pos().and_then(cut_at));
        for &c in &self.cuts {
            if c < self.first || c > self.last {
                continue;
            }
            let hot = hot_cut == Some(c);
            let (col, wd) = if hot { (CUT_HOT, 2.0) } else { (CUT_C, 1.0) };
            let cx = x(c);
            p.rect_filled(
                Rect::from_min_max(pos2(cx - wd / 2.0, top + h - 15.0), pos2(cx + wd / 2.0, top + h - 4.0)),
                0.0,
                col,
            );
            // small cap above the green bar
            p.add(egui::Shape::convex_polygon(
                vec![pos2(cx - 2.5, top + h - 17.0), pos2(cx + 2.5, top + h - 17.0), pos2(cx, top + h - 14.0)],
                col,
                Stroke::NONE,
            ));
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
        if drag.is_some() || cut_drag.is_some() || hover.and_then(edge_at).is_some() || hover.and_then(cut_at).is_some()
        {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if let (Some(c), None, None) = (hover.and_then(cut_at), &drag, &cut_drag) {
            resp.clone().on_hover_text_at_pointer(crate::tf!(
                "Changement de plan, frame {c}\nGlisser pour déplacer, clic droit pour supprimer",
                "Shot change, frame {c}\nDrag to move, right click to delete"
            ));
        }
        if let (Some(m), None) = (hovered, &drag) {
            resp.clone().on_hover_text_at_pointer(&m.tip);
        }
        // dragging a bar edge changes the note's range (the other edge stays)
        let frame_at = |px: f32| (self.first + ((px - x0) / w * n).floor() as i64).clamp(self.first, self.last);
        // frame whose start is nearest (notches sit between two frames)
        let edge_frame_at = |px: f32| (self.first + ((px - x0) / w * n).round() as i64).clamp(self.first, self.last);
        // a notch: right click deletes it, dragging moves it; double click on the track adds one
        if let Some(c) = resp.secondary_clicked().then(|| resp.interact_pointer_pos()).flatten().and_then(cut_at) {
            return Some(Hit::CutRemove(c));
        }
        if resp.drag_started() {
            cut_drag = ui.input(|i| i.pointer.press_origin()).and_then(cut_at).map(|at| CutDrag { at });
            match cut_drag {
                Some(d) => {
                    ui.data_mut(|m| m.insert_temp(cut_drag_id, d));
                }
                None => ui.data_mut(|m| m.remove::<CutDrag>(cut_drag_id)),
            }
        }
        if let Some(d) = cut_drag {
            let done = resp.drag_stopped() || !resp.is_pointer_button_down_on();
            let to = resp.interact_pointer_pos().or(hover).map(|pp| edge_frame_at(pp.x)).unwrap_or(d.at);
            if done {
                ui.data_mut(|m| m.remove::<CutDrag>(cut_drag_id));
            } else {
                ui.data_mut(|m| m.insert_temp(cut_drag_id, CutDrag { at: to }));
            }
            return Some(Hit::CutMove { from: d.at, to, done });
        }
        if self.cuts_edit && resp.double_clicked() {
            if let Some(pp) = resp.interact_pointer_pos().filter(|pp| hit_at(*pp).is_none()) {
                let f = edge_frame_at(pp.x);
                if !self.cuts.contains(&f) {
                    return Some(Hit::CutAdd(f));
                }
            }
        }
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
                // the playhead snaps to a nearby notch (Alt held: free)
                let free = ui.input(|i| i.modifiers.alt);
                let snap = (!free).then(|| snap_to(&self.cuts, pp.x, SNAP_PX, x)).flatten();
                return Some(Hit::Frame(snap.unwrap_or_else(|| frame_at(pp.x))));
            }
        }
        None
    }
}

/// Notch nearest to the pointer at `px`, if within `dist` pixels (`x` gives a frame's position).
fn snap_to(cuts: &[i64], px: f32, dist: f32, x: impl Fn(i64) -> f32) -> Option<i64> {
    cuts.iter()
        .map(|c| (*c, (x(*c) - px).abs()))
        .filter(|(_, d)| *d <= dist)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(c, _)| c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_runs_merge_contiguous() {
        assert_eq!(frame_runs(vec![5, 1, 2, 3, 9, 8, 3]), vec![(1, 3), (5, 5), (8, 9)]);
        assert!(frame_runs(vec![]).is_empty());
    }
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

    /// The playhead snaps to the nearest notch within reach, and stays free elsewhere.
    #[test]
    fn snaps_to_nearest_cut() {
        let x = |f: i64| f as f32 * 10.0;
        let cuts = [10, 12, 30];
        assert_eq!(snap_to(&cuts, 104.0, 6.0, x), Some(10));
        assert_eq!(snap_to(&cuts, 117.0, 6.0, x), Some(12));
        assert_eq!(snap_to(&cuts, 200.0, 6.0, x), None);
        assert_eq!(snap_to(&[], 100.0, 6.0, x), None);
    }
}
