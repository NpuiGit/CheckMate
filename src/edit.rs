//! An edit: shots placed end to end on a timeline (Assemble workspace). Data only, no interface and no media.
//!
//! Edit frames count from 1. Each shot plays its source frames from cut in to cut out (moved by its slip) at its own
//! speed, from its `start`; a negative speed plays them from cut out to cut in. The shots don't have to touch: a hole is black, and where two shots overlap the one that
//! starts last is shown.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Version of the file format (`Edit` saved per project).
pub const FORMAT: u32 = 1;

/// Speeds accepted for a shot, in %, forward; the same with a minus sign play it in reverse.
pub const SPEEDS: std::ops::RangeInclusive<f64> = 10.0..=1000.0;
/// Speed brought back to what is accepted, in the same direction.
fn legal_speed(speed: f64) -> f64 {
    if speed.is_finite() {
        speed.abs().clamp(*SPEEDS.start(), *SPEEDS.end()).copysign(if speed < 0.0 { -1.0 } else { 1.0 })
    } else {
        100.0
    }
}
/// Scales accepted for a shot, in %.
pub const SCALES: std::ops::RangeInclusive<f32> = 1.0..=1000.0;

/// Where the version of a shot is, enough to open it again without the browser.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Source {
    pub shot: String,
    pub dept: String,
    pub name: String,
    /// folders between the department and the version
    pub group: String,
    pub branch: String,
    pub number: i64,
    pub path: PathBuf,
    /// media outside the naming (dropped file, free sub-folder)
    pub loose: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: u64,
    pub source: Source,
    /// format played: "EXR", "JPG", "MOV"…
    pub format: String,
    /// frames of the media
    pub first: i64,
    pub last: i64,
    /// source frames kept, before the slip
    pub cut_in: i64,
    pub cut_out: i64,
    /// the cut is known (typed, given by handles); otherwise it is the whole media
    pub cut_set: bool,
    /// source frames the shot is offset by, at the same place in the edit
    pub slip: i64,
    /// edit frame of its first image
    pub start: i64,
    /// %, negative in reverse
    pub speed: f64,
    /// offset of the picture in the output frame, in output pixels
    pub pos: [f32; 2],
    /// % of the size that fits the output frame
    pub scale: f32,
}

impl Default for Item {
    fn default() -> Self {
        Item {
            id: 0,
            source: Source::default(),
            format: String::new(),
            first: 1,
            last: 1,
            cut_in: 1,
            cut_out: 1,
            cut_set: false,
            slip: 0,
            start: 1,
            speed: 100.0,
            pos: [0.0, 0.0],
            scale: 100.0,
        }
    }
}

impl Item {
    /// A media not placed yet, whole: its cut is to be set.
    pub fn new(source: Source, format: &str, first: i64, last: i64) -> Self {
        let last = last.max(first);
        Item { source, format: format.into(), first, last, cut_in: first, cut_out: last, ..Default::default() }
    }
    /// First and last source frames shown.
    pub fn src_in(&self) -> i64 {
        self.cut_in + self.slip
    }
    pub fn src_out(&self) -> i64 {
        self.cut_out + self.slip
    }
    /// Played from its cut out to its cut in.
    pub fn reversed(&self) -> bool {
        self.speed < 0.0
    }
    /// Edit frames it lasts.
    pub fn len(&self) -> i64 {
        (((self.cut_out - self.cut_in + 1) as f64 * 100.0 / self.speed.abs()).round() as i64).max(1)
    }
    /// Edit frame just after its last image.
    pub fn end(&self) -> i64 {
        self.start + self.len()
    }
    /// Place of its picture, `w` × `h`, in an output frame of `base` [x, y, w, h]: as large as it fits, then moved and
    /// scaled.
    pub fn rect_in(&self, (bw, bh): (f32, f32), (w, h): (f32, f32)) -> [f32; 4] {
        // hardly another ratio (2048×858 beside 1920×804): fills it, as B over A
        let fills = ((w / h) / (bw / bh) - 1.0).abs() < 0.01;
        let k = (bw / w).min(bh / h);
        let (w, h) = if fills { (bw, bh) } else { (w * k, h * k) };
        let s = self.scale / 100.0;
        let (w, h) = (w * s, h * s);
        [(bw - w) / 2.0 + self.pos[0], (bh - h) / 2.0 + self.pos[1], w, h]
    }
    pub fn covers(&self, e: i64) -> bool {
        self.start <= e && e < self.end()
    }
    /// Source frame shown at the edit frame `e`.
    pub fn source_at(&self, e: i64) -> i64 {
        let d = ((e - self.start) as f64 * self.speed.abs() / 100.0 + 1e-6).floor() as i64;
        let f = if self.reversed() { self.src_out() - d } else { self.src_in() + d };
        f.clamp(self.src_in(), self.src_out())
    }
    /// First edit frame showing the source frame `f` (brought back into the cut).
    pub fn edit_at(&self, f: i64) -> i64 {
        let f = f.clamp(self.src_in(), self.src_out());
        let d = if self.reversed() { self.src_out() - f } else { f - self.src_in() };
        let d = d as f64 * 100.0 / self.speed.abs();
        self.start + ((d - 1e-6).ceil() as i64).clamp(0, self.len() - 1)
    }
    /// Edit frames showing the source frames `a..=b`; None: outside the cut.
    pub fn edit_range(&self, a: i64, b: i64) -> Option<(i64, i64)> {
        if b < self.src_in() || a > self.src_out() {
            return None;
        }
        let (a, b) = (a.max(self.src_in()), b.min(self.src_out()));
        let (first, last) = if self.reversed() { (b, a) } else { (a, b) };
        let from = self.edit_at(first);
        // up to the next source frame: a slow shot shows each one several times
        let to = match self.reversed() {
            false if last < self.src_out() => self.edit_at(last + 1) - 1,
            true if last > self.src_in() => self.edit_at(last - 1) - 1,
            _ => self.end() - 1,
        };
        Some((from, to.max(from)))
    }
    /// Source frames available before the cut in and after the cut out.
    pub fn handles(&self) -> (i64, i64) {
        ((self.src_in() - self.first).max(0), (self.last - self.src_out()).max(0))
    }
    /// The same on the timeline: source frames left of the block and right of it.
    pub fn sides(&self) -> (i64, i64) {
        let (before, after) = self.handles();
        if self.reversed() {
            (after, before)
        } else {
            (before, after)
        }
    }
    /// The media doesn't hold every image of the cut.
    pub fn uncovered(&self) -> bool {
        self.src_in() < self.first || self.src_out() > self.last
    }

    /// Timeline frames as source frames.
    fn to_source(&self, d: i64) -> i64 {
        (d as f64 * self.speed.abs() / 100.0).round() as i64
    }

    /// Another media takes its place (version, format). Numbers are common to all the versions of a shot, except in
    /// movies, counted from 1: the cut follows when the new media doesn't hold it.
    pub fn set_media(&mut self, first: i64, last: i64) {
        let last = last.max(first);
        if !self.cut_set {
            (self.cut_in, self.cut_out, self.slip) = (first, last, 0);
        } else if first > self.src_in() || last < self.src_out() {
            let (len, was, cut) = (last - first + 1, self.last - self.first + 1, self.cut_out - self.cut_in + 1);
            // a media of the cut alone fills it; otherwise only another numbering moves the cut: a shorter media leaves
            // it where it is and shows what is missing
            let d = if len == cut && len != was {
                first - self.src_in()
            } else if last < self.src_in() || first > self.src_out() {
                first - self.first
            } else {
                0
            };
            self.cut_in += d;
            self.cut_out += d;
        }
        (self.first, self.last) = (first, last);
    }

    /// Slip brought back to what the media holds.
    pub fn set_slip(&mut self, slip: i64) {
        let (lo, hi) = (self.first - self.cut_in, self.last - self.cut_out);
        self.slip = slip.clamp(lo.min(0), hi.max(0));
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub format: u32,
    pub items: Vec<Item>,
    next_id: u64,
    /// frame rate field and playhead, only written with the file
    pub fps: String,
    pub frame: i64,
}

impl Default for Edit {
    fn default() -> Self {
        Edit { format: FORMAT, items: vec![], next_id: 1, fps: String::new(), frame: 1 }
    }
}

/// Image of a shot: what is attached to it follows the shot when the edit changes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    pub shot: u64,
    /// source frame
    pub frame: i64,
}

/// Part of the edit showing one shot (or none: a hole), edit frames `from..=to`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub id: Option<u64>,
    pub from: i64,
    pub to: i64,
}

impl Edit {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    /// Last edit frame.
    pub fn last(&self) -> i64 {
        self.items.iter().map(|i| i.end() - 1).max().unwrap_or(1)
    }
    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }
    /// Shot shown at an edit frame: the last to start.
    pub fn at(&self, e: i64) -> Option<&Item> {
        self.items.iter().filter(|i| i.covers(e)).max_by_key(|i| (i.start, i.id))
    }
    /// Image shown at an edit frame; None in a hole.
    pub fn anchor(&self, e: i64) -> Option<Anchor> {
        self.at(e).map(|i| Anchor { shot: i.id, frame: i.source_at(e) })
    }
    /// First and last edit frames of an image; None once its shot is out of the edit. Cut away, the nearest one left.
    pub fn anchored(&self, a: Anchor) -> Option<(i64, i64)> {
        let i = self.get(a.shot)?;
        let f = a.frame.clamp(i.src_in(), i.src_out());
        i.edit_range(f, f)
    }
    /// Edit frames where the frames `a..=b` of a shot are seen, without what the next shots hide.
    pub fn seen(&self, it: &Item, a: i64, b: i64) -> Option<(i64, i64)> {
        let (mut from, mut to) = it.edit_range(a, b)?;
        for k in self.items.iter().filter(|k| (k.start, k.id) > (it.start, it.id)) {
            if k.covers(from) {
                from = k.end();
            } else if k.start > from && k.start <= to {
                to = k.start - 1;
            }
        }
        (from <= to).then_some((from, to))
    }
    /// Shot before (`d` < 0) or after the one shown at `e`.
    pub fn neighbour(&self, e: i64, d: i64) -> Option<&Item> {
        if d > 0 {
            self.items.iter().find(|i| i.start > e)
        } else {
            let cur = self.at(e).map_or(e, |i| i.start);
            self.items.iter().rev().find(|i| i.start < cur)
        }
    }
    /// What `lo..=hi` shows, shot by shot and hole by hole.
    pub fn parts(&self, lo: i64, hi: i64) -> Vec<Part> {
        let mut edges: Vec<i64> = self.items.iter().flat_map(|i| [i.start, i.end()]).collect();
        edges.push(lo);
        edges.retain(|e| (lo..=hi).contains(e));
        edges.sort_unstable();
        edges.dedup();
        let mut parts: Vec<Part> = vec![];
        for (k, &from) in edges.iter().enumerate() {
            let to = edges.get(k + 1).map_or(hi, |n| n - 1);
            let id = self.at(from).map(|i| i.id);
            match parts.last_mut() {
                Some(p) if p.id == id => p.to = to,
                _ => parts.push(Part { id, from, to }),
            }
        }
        parts
    }
    /// Starts and ends of the shots, except `but`'s: where dragged things snap.
    pub fn cuts(&self, but: Option<u64>) -> Vec<i64> {
        let mut v = vec![1];
        v.extend(self.items.iter().filter(|i| Some(i.id) != but).flat_map(|i| [i.start, i.end()]));
        v.sort_unstable();
        v.dedup();
        v
    }

    /// In the order of the edit: the timeline alternates the tracks from it.
    fn sort(&mut self) {
        self.items.sort_by_key(|i| (i.start, i.id));
    }
    /// Moves the shots starting at `from` or later, but `but`, by `d` frames.
    fn shift(&mut self, from: i64, d: i64, but: u64) {
        for i in self.items.iter_mut().filter(|i| i.id != but && i.start >= from) {
            i.start = (i.start + d).max(1);
        }
    }

    /// Places shots one after the other from `at`; with `shift`, what starts there or later makes room. Their ids.
    pub fn insert(&mut self, new: Vec<Item>, at: i64, shift: bool) -> Vec<u64> {
        let mut at = at.max(1);
        let len: i64 = new.iter().map(|i| i.len()).sum();
        if shift {
            self.shift(at, len, 0);
        }
        let mut ids = vec![];
        for mut i in new {
            (i.id, i.start) = (self.next_id, at);
            self.next_id += 1;
            at = i.end();
            ids.push(i.id);
            self.items.push(i);
        }
        self.sort();
        ids
    }
    /// Edit frame where a shot is added at the end.
    pub fn append_at(&self) -> i64 {
        if self.is_empty() {
            1
        } else {
            self.last() + 1
        }
    }
    /// Takes shots out; with `close`, what follows comes back over each hole.
    pub fn remove(&mut self, ids: &[u64], close: bool) {
        for id in ids {
            let Some(k) = self.items.iter().position(|i| i.id == *id) else { continue };
            let i = self.items.remove(k);
            if close {
                self.shift(i.end(), -i.len(), 0);
            }
        }
        self.sort();
    }
    /// Length of the hole after a shot, when something follows it.
    pub fn hole_after(&self, id: u64) -> Option<i64> {
        let end = self.get(id)?.end();
        if self.items.iter().any(|i| i.covers(end)) {
            return None;
        }
        self.items.iter().map(|i| i.start).filter(|s| *s > end).min().map(|s| s - end)
    }
    /// Hole at the frame `e`, before the last shot: its first frame and the one after it.
    pub fn hole_at(&self, e: i64) -> Option<(i64, i64)> {
        if e < 1 || self.at(e).is_some() {
            return None;
        }
        let end = self.items.iter().map(|i| i.start).filter(|s| *s > e).min()?;
        Some((self.items.iter().map(|i| i.end()).filter(|n| *n <= e).max().unwrap_or(1), end))
    }
    /// Takes out the hole at the frame `e`: everything after it comes back over it.
    pub fn close_hole_at(&mut self, e: i64) {
        if let Some((a, b)) = self.hole_at(e) {
            self.shift(b, a - b, 0);
        }
    }
    pub fn close_hole(&mut self, id: u64) {
        if let (Some(d), Some(end)) = (self.hole_after(id), self.get(id).map(|i| i.end())) {
            self.shift(end, -d, id);
        }
    }

    /// Moves a shot and all those after it by `d` frames, back to the end of what precedes at most.
    pub fn push(&mut self, id: u64, d: i64) {
        let Some(from) = self.get(id).map(|i| i.start) else { return };
        let before = self.items.iter().filter(|i| i.start < from).map(|i| i.end()).max().unwrap_or(1);
        self.shift(from, d.max((before - from).min(0)), 0);
    }
    pub fn move_to(&mut self, id: u64, start: i64) {
        if let Some(i) = self.get_mut(id) {
            i.start = start.max(1);
        }
        self.sort();
    }
    /// Moves the first image by `d` edit frames: the cut in, or the cut out of a shot in reverse. The end of the shot stays in place, unless what follows shifts (`ripple`):
    /// its start stays then.
    pub fn trim_in(&mut self, id: u64, d: i64, ripple: bool) {
        let Some(i) = self.get_mut(id) else { return };
        let (len, end) = (i.len(), i.end());
        let s = i.to_source(d).clamp(-i.sides().0, i.cut_out - i.cut_in);
        if i.reversed() {
            i.cut_out -= s;
        } else {
            i.cut_in += s;
        }
        i.cut_set = true;
        let d = i.len() - len;
        if ripple {
            self.shift(end, d, id);
        } else {
            i.start = (end - i.len()).max(1);
        }
        self.sort();
    }
    /// Moves the last image by `d` edit frames: the cut out, or the cut in of a shot in reverse.
    pub fn trim_out(&mut self, id: u64, d: i64, ripple: bool) {
        let Some(i) = self.get_mut(id) else { return };
        let (len, end) = (i.len(), i.end());
        let s = i.to_source(d).clamp(i.cut_in - i.cut_out, i.sides().1);
        if i.reversed() {
            i.cut_in -= s;
        } else {
            i.cut_out += s;
        }
        i.cut_set = true;
        let d = i.len() - len;
        if ripple {
            self.shift(end, d, id);
        }
    }
    /// Moves the cut between two shots that touch: one gives the frames the other takes.
    pub fn roll(&mut self, left: u64, right: u64, d: i64) {
        let (Some(l), Some(r)) = (self.get(left), self.get(right)) else { return };
        // as far as both can go
        let room = |n: i64, i: &Item| (n as f64 * 100.0 / i.speed.abs()).floor() as i64;
        let lo = (1 - l.len()).max(-room(r.sides().0, r));
        let hi = room(l.sides().1, l).min(r.len() - 1);
        let d = d.clamp(lo.min(0), hi.max(0));
        self.trim_out(left, d, false);
        self.trim_in(right, d, false);
    }
    /// Cut typed as source frames; what follows shifts with `ripple`, and always for a cut set for the first time.
    pub fn set_cut(&mut self, id: u64, cut_in: i64, cut_out: i64, ripple: bool) {
        let Some(i) = self.get_mut(id) else { return };
        let (len, end) = (i.len(), i.end());
        let ripple = ripple || !i.cut_set;
        let a = cut_in.clamp(i.first, i.last);
        let b = cut_out.clamp(i.first, i.last);
        (i.cut_in, i.cut_out) = (a.min(b), a.max(b));
        (i.slip, i.cut_set) = (0, true);
        let d = i.len() - len;
        if ripple {
            self.shift(end, d, id);
        }
    }
    /// Cut `n` frames inside the media at both ends.
    pub fn set_handles(&mut self, id: u64, n: i64) {
        let Some(i) = self.get(id) else { return };
        // a media shorter than its handles keeps one image
        let n = n.clamp(0, (i.last - i.first) / 2);
        self.set_cut(id, i.first + n, i.last - n, true);
    }
    /// The same for every shot, whatever its cut; shots that touch still do.
    pub fn set_all_handles(&mut self, n: i64) {
        let ids: Vec<u64> = self.items.iter().map(|i| i.id).collect();
        ids.into_iter().for_each(|id| self.set_handles(id, n));
    }
    /// The whole media again, its cut to be set.
    pub fn clear_cut(&mut self, id: u64) {
        let Some(i) = self.get(id) else { return };
        self.set_cut(id, i.first, i.last, true);
        if let Some(i) = self.get_mut(id) {
            i.cut_set = false;
        }
    }
    /// The shot keeps its start and changes length; the others don't move.
    pub fn set_speed(&mut self, id: u64, speed: f64) {
        if let Some(i) = self.get_mut(id).filter(|_| speed.is_finite()) {
            i.speed = legal_speed(speed);
        }
    }

    /// Saved file; a format of a later CheckMate is refused rather than damaged.
    pub fn from_json(s: &str) -> Result<Edit, String> {
        let mut e: Edit = serde_json::from_str(s).map_err(|e| e.to_string())?;
        if e.format > FORMAT {
            return Err(format!("format {}", e.format));
        }
        for i in e.items.iter_mut() {
            i.last = i.last.max(i.first);
            i.cut_out = i.cut_out.max(i.cut_in);
            i.start = i.start.max(1);
            i.speed = legal_speed(i.speed);
            i.scale = if i.scale.is_finite() { i.scale.clamp(*SCALES.start(), *SCALES.end()) } else { 100.0 };
        }
        e.next_id = e.items.iter().map(|i| i.id + 1).max().unwrap_or(1).max(e.next_id);
        e.sort();
        Ok(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shot(name: &str) -> Item {
        Item::new(Source { shot: name.into(), ..Default::default() }, "JPG", 1001, 1100)
    }
    /// Three shots of 100 images with 8 frame handles, end to end.
    fn three() -> Edit {
        let mut e = Edit::default();
        let ids = e.insert(vec![shot("a"), shot("b"), shot("c")], 1, true);
        for id in ids {
            e.set_handles(id, 8);
        }
        e
    }
    fn starts(e: &Edit) -> Vec<(String, i64, i64)> {
        e.items.iter().map(|i| (i.source.shot.clone(), i.start, i.end())).collect()
    }
    fn at(e: &Edit, f: i64) -> (String, i64) {
        e.at(f).map(|i| (i.source.shot.clone(), i.source_at(f))).unwrap_or_default()
    }

    #[test]
    fn source_frames_have_their_place_in_the_edit() {
        let mut i = Item { start: 11, cut_in: 5, cut_out: 14, first: 1, last: 20, ..Default::default() };
        assert_eq!(
            (i.edit_range(5, 5), i.edit_range(1, 7), i.edit_range(14, 20)),
            (Some((11, 11)), Some((11, 13)), Some((20, 20)))
        );
        assert_eq!((i.edit_range(1, 4), i.edit_range(15, 15)), (None, None));
        i.speed = -100.0;
        assert_eq!((i.edit_range(5, 6), i.edit_range(14, 14)), (Some((19, 20)), Some((11, 11))));
        i.speed = 50.0;
        assert_eq!((i.edit_range(5, 5), i.edit_range(6, 14)), (Some((11, 12)), Some((13, 30))));
        i.speed = 200.0;
        assert_eq!((i.edit_range(5, 6), i.edit_range(7, 14)), (Some((11, 11)), Some((12, 15))));
    }

    #[test]
    fn what_the_next_shot_hides_has_no_place() {
        let mut e = Edit::default();
        let shot = || Item::new(Source::default(), "JPG", 1, 10);
        let ids = e.insert(vec![shot(), shot()], 1, false);
        e.move_to(ids[1], 8);
        let i = e.get(ids[0]).unwrap().clone();
        assert_eq!((e.seen(&i, 5, 10), e.seen(&i, 8, 10)), (Some((5, 7)), None));
        // an image keeps its place in its shot; gone with it
        let a = e.anchor(9).unwrap();
        assert_eq!((a, e.anchored(a)), (Anchor { shot: ids[1], frame: 2 }, Some((9, 9))));
        e.move_to(ids[1], 21);
        assert_eq!((e.anchored(a), e.anchor(15)), (Some((22, 22)), None));
        e.remove(&ids[1..], false);
        assert_eq!(e.anchored(a), None);
    }

    #[test]
    fn handles_are_left_out_and_the_shots_touch() {
        let e = three();
        assert_eq!(starts(&e), [("a".into(), 1, 85), ("b".into(), 85, 169), ("c".into(), 169, 253)]);
        assert_eq!((at(&e, 1), at(&e, 84), at(&e, 85)), (("a".into(), 1009), ("a".into(), 1092), ("b".into(), 1009)));
        assert_eq!((e.last(), e.items[0].handles()), (252, (8, 8)));
    }

    #[test]
    fn handles_apply_to_every_shot_again() {
        let mut e = three();
        // a cut typed, a slip, a hole before the last shot
        e.set_cut(2, 1020, 1059, true);
        e.get_mut(1).unwrap().set_slip(3);
        e.push(3, 5);
        for n in [3, 12, 0] {
            e.set_all_handles(n);
            assert!(e.items.iter().all(|i| i.cut_set && i.handles() == (n, n)), "{n}");
            let len = 100 - 2 * n;
            let starts: Vec<i64> = e.items.iter().map(|i| i.start).collect();
            assert_eq!(starts, [1, 1 + len, 1 + 2 * len + 5], "{n}");
        }
    }

    #[test]
    fn a_shot_without_a_cut_plays_whole() {
        let mut e = Edit::default();
        e.insert(vec![shot("a")], 1, true);
        assert!(!e.items[0].cut_set);
        assert_eq!((e.items[0].src_in(), e.items[0].src_out(), e.last()), (1001, 1100, 100));
    }

    #[test]
    fn speed_changes_the_length_and_nothing_else_moves() {
        let mut e = three();
        e.set_speed(1, 50.0);
        assert_eq!(starts(&e), [("a".into(), 1, 169), ("b".into(), 85, 169), ("c".into(), 169, 253)]);
        // the next shot wins over the end of the slowed one
        assert_eq!((at(&e, 3), at(&e, 84), at(&e, 85)), (("a".into(), 1010), ("a".into(), 1050), ("b".into(), 1009)));
        e.set_speed(1, 200.0);
        assert_eq!(e.items[0].len(), 42);
        assert!(e.at(43).is_none(), "a hole after the shot");
        assert_eq!((at(&e, 2).1, at(&e, 42).1), (1011, 1091));
        assert_eq!(e.hole_after(1), Some(42));
        e.close_hole(1);
        assert_eq!(e.items[1].start, 43);
        assert_eq!(e.hole_after(1), None);
    }

    #[test]
    fn source_and_edit_frames_match_at_any_speed() {
        for speed in [10.0, 33.0, 50.0, 100.0, 150.0, 240.0, -10.0, -33.0, -100.0, -150.0, -240.0] {
            let mut e = three();
            e.set_speed(1, speed);
            let i = &e.items[0];
            for f in i.start..i.end() {
                assert!((i.src_in()..=i.src_out()).contains(&i.source_at(f)));
                // the first edit frame of an image shows it
                assert_eq!(i.source_at(i.edit_at(i.source_at(f))), i.source_at(f), "{speed} % at {f}");
            }
        }
    }

    #[test]
    fn a_negative_speed_plays_the_shot_in_reverse() {
        let mut e = three();
        e.set_speed(2, -100.0);
        assert_eq!(starts(&e), starts(&three()));
        assert_eq!((at(&e, 85).1, at(&e, 86).1, at(&e, 168).1), (1092, 1091, 1009));
        // its edges change the image they show: the cut out on the left, the cut in on the right
        e.get_mut(2).unwrap().cut_in += 2;
        e.get_mut(2).unwrap().start = 87;
        assert_eq!((e.items[1].handles(), e.items[1].sides()), ((10, 8), (8, 10)));
        e.trim_in(2, 5, false);
        assert_eq!((e.items[1].start, e.items[1].end(), at(&e, 92).1, at(&e, 168).1), (92, 169, 1087, 1011));
        e.trim_out(2, -4, false);
        assert_eq!((e.items[1].end(), at(&e, 164).1), (165, 1015));
        e.trim_out(2, 50, false);
        assert_eq!(e.items[1].src_in(), 1001);
        // the cut before it: no more than the frames left after its cut out
        let mut e = three();
        e.set_speed(2, -100.0);
        e.roll(1, 2, -50);
        assert_eq!((e.items[1].start, at(&e, 77).1, at(&e, 168).1, e.last()), (77, 1100, 1009, 252));
        // the smallest speed in either direction
        for (typed, kept) in [(-50.0, -50.0), (-3.0, -10.0), (0.0, 10.0), (3.0, 10.0), (-5000.0, -1000.0)] {
            e.set_speed(2, typed);
            assert_eq!(e.items[1].speed, kept);
        }
    }

    #[test]
    fn slip_changes_the_images_only_and_stops_at_the_media() {
        let mut e = three();
        e.get_mut(2).unwrap().set_slip(3);
        assert_eq!((e.items[1].start, e.items[1].len(), at(&e, 85).1), (85, 84, 1012));
        assert_eq!(e.items[1].handles(), (11, 5));
        e.get_mut(2).unwrap().set_slip(50);
        assert_eq!(e.items[1].slip, 8);
        e.get_mut(2).unwrap().set_slip(-50);
        assert_eq!(e.items[1].slip, -8);
    }

    #[test]
    fn trim_with_and_without_shifting() {
        let mut e = three();
        e.trim_out(1, -10, false);
        assert_eq!(starts(&e), [("a".into(), 1, 75), ("b".into(), 85, 169), ("c".into(), 169, 253)]);
        let mut e = three();
        e.trim_out(1, -10, true);
        assert_eq!(starts(&e), [("a".into(), 1, 75), ("b".into(), 75, 159), ("c".into(), 159, 243)]);
        let mut e = three();
        e.trim_in(2, 10, false);
        assert_eq!((e.items[1].start, e.items[1].src_in(), e.items[2].start), (95, 1019, 169));
        let mut e = three();
        e.trim_in(2, 10, true);
        assert_eq!((e.items[1].start, e.items[1].src_in(), e.items[2].start), (85, 1019, 159));
        // no further than the media, never empty
        let mut e = three();
        e.trim_out(1, 50, false);
        assert_eq!(e.items[0].src_out(), 1100);
        e.trim_out(1, -500, false);
        assert_eq!(e.items[0].len(), 1);
    }

    #[test]
    fn roll_moves_the_cut_and_keeps_the_length() {
        let mut e = three();
        e.roll(1, 2, 5);
        assert_eq!(starts(&e), [("a".into(), 1, 90), ("b".into(), 90, 169), ("c".into(), 169, 253)]);
        e.roll(1, 2, -50);
        // no more than the 8 frame handle of the second shot, 5 of them just given
        assert_eq!((e.items[1].start, e.items[1].src_in(), e.last()), (77, 1001, 252));
    }

    #[test]
    fn insert_between_two_shots() {
        let mut e = three();
        let ids = e.insert(vec![shot("x")], 85, true);
        assert_eq!(starts(&e)[1..3], [("x".into(), 85, 185), ("b".into(), 185, 269)]);
        e.remove(&ids, true);
        assert_eq!(starts(&e), starts(&three()));
        // dropped without shifting: over the others
        e.insert(vec![shot("x")], 85, false);
        assert_eq!((at(&e, 85).0, e.last()), ("x".into(), 252));
    }

    #[test]
    fn parts_cover_the_range_once() {
        let mut e = three();
        e.set_speed(1, 200.0);
        let p = e.parts(1, e.last());
        assert_eq!(p[..2], [Part { id: Some(1), from: 1, to: 42 }, Part { id: None, from: 43, to: 84 }]);
        assert_eq!(p.iter().map(|p| p.to - p.from + 1).sum::<i64>(), e.last());
        assert_eq!(e.parts(50, 100)[0], Part { id: None, from: 50, to: 84 });
    }

    #[test]
    fn holes_close_and_shots_move_with_what_follows() {
        let mut e = three();
        let (ids, was) = (e.items.iter().map(|i| i.id).collect::<Vec<_>>(), starts(&e));
        let second = e.get(ids[1]).unwrap().start;
        e.push(ids[1], 7);
        let moved: Vec<i64> = e.items.iter().zip(&was).map(|(i, w)| i.start - w.1).collect();
        assert_eq!(moved, [0, 7, 7]);
        assert_eq!(e.hole_at(second + 3), Some((second, second + 7)));
        assert_eq!((e.hole_at(second - 1), e.hole_at(e.last() + 5)), (None, None));
        e.close_hole_at(second + 3);
        assert_eq!(starts(&e), was);
        // no further back than the end of the shot before
        e.push(ids[1], -5);
        assert_eq!(starts(&e), was);
        // a hole before the first shot
        e.push(ids[0], 4);
        e.close_hole_at(2);
        assert_eq!(starts(&e), was);
    }

    #[test]
    fn neighbours() {
        let e = three();
        assert_eq!(e.neighbour(90, 1).map(|i| i.start), Some(169));
        assert_eq!(e.neighbour(90, -1).map(|i| i.start), Some(1));
        assert!(e.neighbour(5, -1).is_none() && e.neighbour(200, 1).is_none());
    }

    #[test]
    fn the_cut_follows_a_movie_counted_from_one() {
        let mut e = three();
        let i = e.get_mut(1).unwrap();
        i.set_media(1, 100);
        assert_eq!((i.src_in(), i.src_out(), i.handles()), (9, 92, (8, 8)));
        i.set_media(1001, 1100);
        assert_eq!((i.src_in(), i.src_out()), (1009, 1092));
        // a movie of the cut alone
        i.set_media(1, 84);
        assert_eq!((i.src_in(), i.src_out(), i.handles()), (1, 84, (0, 0)));
        // same numbers, but the end is missing: said, not hidden
        let i = e.get_mut(2).unwrap();
        i.set_media(1001, 1050);
        assert!(i.uncovered());
        assert_eq!((i.src_in(), i.len()), (1009, 84));
    }

    #[test]
    fn saved_and_read_back() {
        let mut e = three();
        e.set_speed(2, 50.0);
        e.set_speed(3, -50.0);
        let s = serde_json::to_string(&e).unwrap();
        assert_eq!(Edit::from_json(&s).unwrap(), e);
        assert!(Edit::from_json(&s.replace("\"format\":1", "\"format\":2")).is_err());
        assert!(Edit::from_json("nothing").is_err());
        assert!(Edit::from_json("{}").unwrap().is_empty());
    }
}
