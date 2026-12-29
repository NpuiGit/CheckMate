//! Notes of the Assemble workspace, in frames of the edit.
//!
//! A note on a single shot is a note of its version, seen in Compare too. A note over several shots (or over a hole)
//! belongs to the edit: it is in a file of its own, and its ends follow the images they stand on. A note goes from one
//! to the other when its range changes.

use super::*;
use crate::annotations::Note;

/// A note as the timeline and the panel show it.
#[derive(Clone, Debug, PartialEq)]
pub struct EditNote {
    /// shot whose version has the note; None: note of the edit
    pub shot: Option<u64>,
    pub id: String,
    /// frames of the edit
    pub from: i64,
    pub to: i64,
    /// row of its bar, 0 on top
    pub lane: usize,
    pub body: String,
}
impl EditNote {
    pub fn covers(&self, pos: i64) -> bool {
        self.from <= pos && pos <= self.to
    }
    pub fn tip(&self) -> String {
        let range = if self.to > self.from { format!("{}–{}", self.from, self.to) } else { self.from.to_string() };
        format!("{range} : {}", self.body)
    }
}

/// End of a bar under the mouse: the note is changed when it is released.
#[derive(Clone, Debug)]
pub struct NoteDrag {
    pub shot: Option<u64>,
    pub id: String,
    pub left: bool,
}

/// Annotations are in pixels of the picture they are drawn on: `o` offset and `k` scale of a shot in the edit.
type Space = ([f32; 2], [f32; 2]);
pub(crate) fn to_edit(s: &mut Shape, (o, k): Space) {
    s.pts.iter_mut().for_each(|p| *p = [p[0] * k[0] + o[0], p[1] * k[1] + o[1]]);
}
fn to_shot(s: &mut Shape, (o, k): Space) {
    s.pts.iter_mut().for_each(|p| *p = [(p[0] - o[0]) / k[0], (p[1] - o[1]) / k[1]]);
}

impl App {
    /// What stands for the path of a version in the notes of the edit.
    pub(super) fn asm_notes_key(&self) -> PathBuf {
        self.asm_file().unwrap_or_else(|| PathBuf::from("assemble"))
    }
    /// File of a note: its shot's version, or the edit.
    pub(super) fn asm_note_file(&self, shot: Option<u64>) -> Option<PathBuf> {
        match shot {
            Some(id) => self.asm.edit.get(id).map(|i| i.source.path.clone()),
            None => Some(self.asm_notes_key()),
        }
    }
    /// The note `id`, the one under the playhead first (a version may be twice in the edit).
    pub fn asm_note(&self, id: &str) -> Option<&EditNote> {
        let mut l = self.asm.notes.iter().filter(|n| n.id == id);
        let first = l.clone().find(|n| n.covers(self.asm.pos));
        first.or_else(|| l.next())
    }

    /// General note and list, for the edit of another project or a workspace just opened.
    pub(super) fn asm_open_notes(&mut self) {
        let key = self.asm_notes_key();
        self.load_notes_ui(&key);
    }

    /// Reads the notes of the shots not read yet, a few milliseconds at a time.
    pub(super) fn asm_read_notes(&mut self) {
        if self.asm.notes_read {
            return;
        }
        let t = Instant::now();
        let mut read = false;
        for i in &self.asm.edit.items {
            if self.asm.noted.contains(&i.source.path) {
                continue;
            }
            if t.elapsed().as_millis() >= 4 {
                self.ctx.request_repaint();
                return self.asm_list_notes();
            }
            self.store.notes(&i.source.path);
            self.asm.noted.insert(i.source.path.clone());
            read = true;
        }
        self.asm.notes_read = true;
        if read {
            self.asm_list_notes();
        }
    }

    /// Notes of the edit and of its shots, where they are on the timeline now.
    pub(super) fn asm_list_notes(&mut self) {
        // the bar under the mouse isn't in the files yet
        if !self.asm.on || self.asm.note_drag.is_some() {
            return;
        }
        let key = self.asm_notes_key();
        let (store, edit, last) = (&mut self.store, &self.asm.edit, self.asm.edit.last());
        let mut list: Vec<EditNote> = vec![];
        let mut add = |shot: Option<u64>, n: &Note, from: i64, to: i64| {
            list.push(EditNote { shot, id: n.id.clone(), from, to, lane: 0, body: n.body() })
        };
        for i in edit.items.iter().filter(|i| self.asm.noted.contains(&i.source.path)) {
            for n in &store.notes(&i.source.path).notes {
                if let Some((from, to)) = edit.seen(i, n.frame_in, n.frame_out) {
                    add(Some(i.id), n, from, to);
                }
            }
        }
        if !edit.is_empty() {
            let own = store.notes(&key);
            for n in &mut own.notes {
                // a shot taken out leaves the note where it was; put back (undo), the note is on it again
                let [a, b] = n.on.unwrap_or_default().map(|a| a.and_then(|a| edit.anchored(a)));
                let (a, b) = (a.map_or(n.frame_in, |r| r.0), b.map_or(n.frame_out, |r| r.1));
                (n.frame_in, n.frame_out) = (a.min(b), a.max(b));
                add(None, n, n.frame_in.min(last), n.frame_out.min(last));
            }
            own.sort();
        }
        list.sort_by_key(|n| (n.from, n.to));
        let mut ends: Vec<i64> = vec![];
        for n in &mut list {
            n.lane = ends.iter().position(|e| *e < n.from).unwrap_or(ends.len());
            if n.lane == ends.len() {
                ends.push(0);
            }
            ends[n.lane] = n.to;
        }
        self.asm.notes = list;
        if self.notes.selected.as_ref().is_some_and(|id| !self.asm.notes.iter().any(|n| &n.id == id)) {
            self.notes.selected = None;
        }
    }

    /// New range of a note, in frames of the edit. Over several shots it goes to the edit, back on one to its version.
    pub fn asm_set_note(&mut self, shot: Option<u64>, id: &str, a: i64, b: i64) {
        let Some(old) = self.asm.notes.iter().find(|n| n.shot == shot && n.id == id).cloned() else { return };
        let last = self.asm.edit.last();
        let (a, b) = (a.min(b).clamp(1, last), a.max(b).clamp(1, last));
        let Some(file) = self.asm_note_file(shot).filter(|_| (a, b) != (old.from, old.to)) else { return };
        // text typed and not saved yet
        self.save_note();
        self.stop();
        let edit = &self.asm.edit;
        let one = match (edit.at(a), edit.at(b)) {
            (Some(x), Some(y)) if x.id == y.id => Some(x.clone()),
            _ => None,
        };
        let on = Some([edit.anchor(a), edit.anchor(b)]);
        let notes = self.store.notes(&file);
        let Some(mut n) = notes.notes.iter().find(|n| n.id == id).cloned() else { return };
        match &one {
            // the end left where it was keeps its frame, even cut away
            Some(i) if shot == Some(i.id) => {
                let (mut first, mut end) = (n.frame_in, n.frame_out);
                if i.reversed() {
                    std::mem::swap(&mut first, &mut end);
                }
                let first = if a == old.from { first } else { i.source_at(a) };
                let end = if b == old.to { end } else { i.source_at(b) };
                notes.set_range(id, first.min(end), first.max(end));
                notes.save();
            }
            None if shot.is_none() => {
                notes.set_range(id, a, b);
                notes.notes.iter_mut().filter(|n| n.id == id).for_each(|n| n.on = on);
                notes.save();
            }
            _ => {
                let (from, to) = (self.asm_space(shot), self.asm_space(one.as_ref().map(|i| i.id)));
                for s in &mut n.shapes {
                    to_edit(s, from);
                    to_shot(s, to);
                }
                match &one {
                    Some(i) => {
                        let (x, y) = (i.source_at(a), i.source_at(b));
                        (n.frame_in, n.frame_out, n.on) = (x.min(y), x.max(y), None);
                    }
                    None => (n.frame_in, n.frame_out, n.on) = (a, b, on),
                }
                let Some(new) = self.asm_note_file(one.map(|i| i.id)) else { return };
                // written at its new place first: never lost
                self.store.notes(&new).restore(vec![n]);
                self.store.notes(&file).remove(id);
                self.annot.erase_undo.retain(|(p, _)| *p != file && *p != new);
            }
        }
        self.notes.selected = Some(id.to_string());
        self.asm_list_notes();
        let moved = if a != old.from { a } else { b };
        // a hole has no shot to show
        if self.asm.edit.at(moved).is_some() && moved != self.asm.pos {
            self.set_pos(moved);
        }
    }

    // ============================================================ drag of an end of a bar
    pub fn asm_note_drag_start(&mut self, n: &EditNote, left: bool) {
        self.stop();
        self.notes.selected = Some(n.id.clone());
        self.notes.reveal = true;
        self.asm.note_drag = Some(NoteDrag { shot: n.shot, id: n.id.clone(), left });
    }
    pub fn asm_note_drag_to(&mut self, f: i64) {
        let Some(d) = self.asm.note_drag.clone() else { return };
        let last = self.asm.edit.last();
        let Some(n) = self.asm.notes.iter_mut().find(|n| n.shot == d.shot && n.id == d.id) else { return };
        // one end doesn't pass the other
        let (end, f) =
            if d.left { (&mut n.from, f.clamp(1, n.to)) } else { (&mut n.to, f.clamp(n.from, last.max(n.from))) };
        let before = std::mem::replace(end, f);
        // the image follows the end; a hole has none
        if f != before && f != self.asm.pos && self.asm.edit.at(f).is_some() {
            self.set_pos(f);
        }
    }
    pub fn asm_note_drag_end(&mut self) {
        let Some(d) = self.asm.note_drag.take() else { return };
        let new = self.asm.notes.iter().find(|n| n.shot == d.shot && n.id == d.id).map(|n| (n.from, n.to));
        self.asm_list_notes();
        if let Some((a, b)) = new {
            self.asm_set_note(d.shot, &d.id, a, b);
        }
    }

    // ============================================================ review
    /// Shots a note is on: the first and the last one.
    pub fn asm_note_place(&self, n: &EditNote) -> String {
        let at = |f| self.asm.edit.at(f).map(|i| shot_name(&i.source).to_string());
        match (at(n.from), at(n.to)) {
            (Some(a), Some(b)) if a != b => format!("{a} – {b}"),
            (Some(a), _) | (None, Some(a)) => a,
            (None, None) => crate::i18n::tr("Montage").to_string(),
        }
    }
    /// Notes in the order of the edit; one of a version that is there twice is listed once.
    pub fn asm_notes_once(&self) -> Vec<EditNote> {
        let mut seen = HashSet::new();
        self.asm.notes.iter().filter(|n| seen.insert(&n.id)).cloned().collect()
    }
    /// Lists every note at once, also those of a shot not read yet.
    pub(super) fn asm_list_all_notes(&mut self) {
        for i in &self.asm.edit.items {
            self.asm.noted.insert(i.source.path.clone());
        }
        self.asm_list_notes();
    }
    /// Deletes the notes listed in the panel. A version keeps those on frames cut away, which aren't shown.
    pub(super) fn asm_clear_notes(&mut self) {
        self.asm_list_all_notes();
        for n in self.asm_notes_once() {
            if let Some(file) = self.asm_note_file(n.shot) {
                self.store.notes(&file).remove(&n.id);
                self.annot.erase_undo.retain(|(p, _)| *p != file);
            }
        }
        self.asm_list_notes();
    }
    /// Review of the whole edit.
    pub(super) fn asm_reviewed(&mut self) -> Option<Reviewed> {
        if self.asm.edit.is_empty() {
            return None;
        }
        self.asm_list_all_notes();
        let fps = self.fps();
        let mut notes = vec![];
        for n in self.asm_notes_once() {
            let Some(file) = self.asm_note_file(n.shot) else { continue };
            let Some(mut note) = self.store.notes(&file).notes.iter().find(|x| x.id == n.id).cloned() else { continue };
            (note.frame_in, note.frame_out) = (n.from, n.to);
            let image = self.asm.edit.at(n.from).map(|i| NoteImage {
                shot: Some(i.id),
                placed: n.shot.is_none(),
                frame: i.source_at(n.from),
                name: i.source.name.clone(),
            });
            let (place, tc) = (self.asm_note_place(&n), asm_timecode(n.from, fps));
            notes.push(ReviewNote { note, place, tc, image });
        }
        let edit = &self.asm.edit;
        let last = edit.last();
        let info = vec![
            (crate::i18n::tr("Shots"), edit.items.len().to_string()),
            (
                crate::i18n::tr("Durée"),
                crate::tf!(
                    "{last} frames  ·  {}  ·  {fps} i/s",
                    "{last} frames  ·  {}  ·  {fps} fps",
                    asm_timecode(last + 1, fps)
                ),
            ),
        ];
        let montage = crate::i18n::tr("Montage").to_string();
        let project = self.projects.active().map(|p| p.name.clone()).filter(|n| !n.is_empty());
        let (title, subtitle) = match project {
            Some(p) => (p, montage),
            None => (montage, String::new()),
        };
        let key = self.asm_notes_key();
        Some(Reviewed { title, subtitle, info, note: self.store.notes(&key).note.clone(), notes })
    }
    /// First image of a note of the edit: slot A is lent to its shot meanwhile.
    pub(super) fn asm_capture(&mut self, i: &NoteImage, shapes: &[Shape], crop: bool) -> Option<Capture> {
        let id = i.shot?;
        let back = (self.asm.cur, self.view.shown.clone());
        if back.0 != Some(id) {
            let clip = self.asm.clips.remove(&id)?;
            if let (Some(old), Some(a)) = (back.0, self.a.take()) {
                self.asm.clips.insert(old, a);
            }
            (self.a, self.asm.cur) = (Some(clip), Some(id));
            // the size is the one of this shot
            self.view.shown = [None, None];
        }
        let mut shapes = shapes.to_vec();
        if i.placed {
            let space = self.note_space();
            shapes.iter_mut().for_each(|s| to_shot(s, space));
        }
        let capture = self.note_capture(i.frame, shapes, crop);
        if back.0 != Some(id) {
            if let Some(a) = self.a.take() {
                self.asm.clips.insert(id, a);
            }
            self.a = back.0.and_then(|c| self.asm.clips.remove(&c));
            (self.asm.cur, self.view.shown) = back;
        }
        Some(capture)
    }

    // ============================================================ drawings
    /// Place of a shot in the frame of the edit (nothing to change for the edit itself).
    fn asm_space(&self, shot: Option<u64>) -> Space {
        let size = |c: &ClipState| (*c.shared.size.lock()).map(|(w, h)| (w as f32 * c.par(), h as f32));
        match shot {
            Some(id) if self.asm.cur == Some(id) => self.note_space(),
            Some(id) => {
                self.asm_clip(id).and_then(size).map_or(([0.0; 2], [1.0; 2]), |s| self.asm_space_of(Some(id), s))
            }
            None => ([0.0; 2], [1.0; 2]),
        }
    }
    /// Drawings shown now, in the space of slot A: its version's, and in Assemble those of the edit.
    pub fn shown_shapes(&mut self) -> Vec<Shape> {
        let f = self.play.frame;
        let mut l = self.notes_path().map(|p| self.store.notes(&p).shapes(f)).unwrap_or_default();
        if self.asm.on && self.asm.notes.iter().any(|n| n.shot.is_none() && n.covers(self.asm.pos)) {
            let (key, space) = (self.asm_notes_key(), self.note_space());
            for mut s in self.store.notes(&key).shapes(self.asm.pos) {
                to_shot(&mut s, space);
                l.push(s);
            }
        }
        l
    }
    /// Where a drawing goes: the note of the edit when it is the one selected, or when no shot is shown.
    pub(super) fn draw_target(&self) -> Option<(PathBuf, i64)> {
        let own = |n: &EditNote| n.shot.is_none() && n.covers(self.asm.pos);
        let id = self.notes.selected.as_deref();
        if self.asm.on && (self.a.is_none() || id.and_then(|id| self.asm_note(id)).is_some_and(own)) {
            return (!self.asm.edit.is_empty()).then(|| (self.asm_notes_key(), self.asm.pos));
        }
        self.notes_path().map(|p| (p, self.play.frame))
    }
    /// A drawing made over slot A, for the file `file`.
    pub(super) fn shape_for(&self, mut s: Shape, file: &Path) -> Shape {
        if self.asm.on && self.asm_notes_key() == file {
            to_edit(&mut s, self.note_space());
        }
        s
    }
    /// Files the eraser works on, with the frame, and the place of the mouse and its radius in each.
    pub(super) fn erase_targets(&self, ip: [f32; 2], r: f32) -> Vec<(PathBuf, i64, [f32; 2], f32)> {
        let mut l: Vec<_> = self.notes_path().map(|p| (p, self.play.frame, ip, r)).into_iter().collect();
        if self.asm.on {
            let (o, k) = self.note_space();
            let p = [ip[0] * k[0] + o[0], ip[1] * k[1] + o[1]];
            l.push((self.asm_notes_key(), self.asm.pos, p, r * k[0]));
        }
        l
    }
}
