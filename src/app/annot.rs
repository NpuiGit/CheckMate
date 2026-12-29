//! Annotations and notes.

use super::*;

/// Annotation tools: chosen tool, color, width, shape in progress.
pub struct AnnotTools {
    pub tool: Option<&'static str>,
    pub color: egui::Color32,
    pub pen_width: f32,
    pub show: bool,
    /// shape of the square / ellipse button ("rect" by default)
    pub shape_kind: &'static str,
    pub text_prompt: Option<([f32; 2], String)>,
    pub draft: Option<Shape>,
    /// side by side: half (0 A, 1 B) where the shape in progress (or the text being typed) started
    pub draft_vp: usize,
    /// "delete all annotations" confirmation request (trash menu)
    pub confirm_clear_all: bool,
    /// eraser strokes to undo, newest last: the version and its touched notes as they were before
    pub erase_undo: Vec<(PathBuf, Vec<crate::annotations::Note>)>,
}

/// Notes panel.
pub struct NotesState {
    pub text: String,
    pub dirty: Option<Instant>,
    /// id of the selected note (timeline bar or panel line)
    pub selected: Option<String>,
    /// scroll the panel list to the selected note (selected from the timeline)
    pub reveal: bool,
    /// give the keyboard to the selected note's text (note just created)
    pub focus_text: bool,
    /// notes of the panel in the order shown
    pub order: Vec<String>,
    /// version whose general note is `text`
    pub text_of: Option<PathBuf>,
    /// version with a note typed and not saved yet (saved with the general note)
    pub notes_dirty: Option<PathBuf>,
    /// reference images: textures, imports, enlarged view
    pub images: NoteImages,
    /// review PDF shown before its export
    pub preview: Option<ReviewPreview>,
    /// review PDF being exported
    pub exporting: Option<ReviewExporting>,
    /// frame seen at the last selection check: notes are picked only when it changes
    pub last_frame: Option<i64>,
}

impl App {
    // ============================================================ notes / annotations
    pub fn load_notes_ui(&mut self, path: &Path) {
        let n = self.store.notes(path);
        self.notes.text = n.note.clone();
        self.notes.text_of = Some(path.to_path_buf());
        self.notes.dirty = None;
        self.notes.selected = None;
        self.refresh_note_marks();
    }

    /// Timeline bars from the notes of the version in A.
    pub fn refresh_note_marks(&mut self) {
        if self.asm.on {
            return self.asm_list_notes();
        }
        self.timeline.notes = match self.notes_path() {
            Some(p) => crate::timeline::note_marks(&self.store.notes(&p).notes),
            None => vec![],
        };
        if let Some(id) = &self.notes.selected {
            if !self.timeline.notes.iter().any(|m| &m.id == id) {
                self.notes.selected = None;
            }
        }
        self.timeline.selected = self.notes.selected.clone();
    }

    /// Selects a note and goes to its first frame (of the timeline).
    pub fn go_to_note(&mut self, id: &str, frame: i64) {
        self.stop();
        self.notes.selected = Some(id.to_string());
        self.timeline.selected = self.notes.selected.clone();
        self.set_pos(frame);
    }
    pub fn deselect_note(&mut self) {
        self.notes.selected = None;
        self.timeline.selected = None;
        self.notes.focus_text = false;
    }
    /// The selected note is dropped once the current frame leaves its range (scrub, playback, arrows).
    /// When the frame changes and the notes panel is shown, the note on the new frame is selected
    /// (the one starting latest when several overlap).
    pub fn sync_note_selection(&mut self) {
        let f = self.pos();
        if let Some(id) = &self.notes.selected {
            let inside = if self.asm.on {
                self.asm.note_drag.is_some() || self.asm.notes.iter().any(|n| &n.id == id && n.covers(f))
            } else {
                self.timeline.notes.iter().any(|m| &m.id == id && m.frame_in <= f && f <= m.frame_out)
            };
            if !inside {
                self.deselect_note();
            }
        }
        let moved = self.notes.last_frame.is_some_and(|l| l != f);
        self.notes.last_frame = Some(f);
        if !moved || self.notes.selected.is_some() || !self.layout.show_notes || self.layout.viewer_full {
            return;
        }
        let pick = if self.asm.on {
            self.asm.notes.iter().filter(|n| n.covers(f)).max_by_key(|n| n.from).map(|n| n.id.clone())
        } else {
            let on = self.timeline.notes.iter().filter(|m| m.frame_in <= f && f <= m.frame_out);
            on.max_by_key(|m| m.frame_in).map(|m| m.id.clone())
        };
        if let Some(id) = pick {
            self.select_note(&id, false);
        }
    }

    pub fn notes_path(&self) -> Option<PathBuf> {
        self.a.as_ref().map(|a| a.version.path.clone())
    }

    pub fn add_shape(&mut self, s: Shape) {
        let Some((p, f)) = self.draw_target() else { return };
        let s = self.shape_for(s, &p);
        // a new drawing comes after the erasings: undo removes it first, the erasings stay
        self.annot.erase_undo.clear();
        let (id, created) = self.store.notes(&p).add(f, s);
        self.select_note(&id, created);
        self.refresh_note_marks();
    }
    /// Selects a note (panel + timeline); `type_text` gives the keyboard to its text field.
    pub fn select_note(&mut self, id: &str, type_text: bool) {
        self.notes.selected = Some(id.to_string());
        self.timeline.selected = self.notes.selected.clone();
        self.notes.reveal = true;
        self.notes.focus_text |= type_text;
    }
    /// New text-only note on the current frame, selected, its text field ready to type in.
    pub fn add_text_note(&mut self) {
        let Some((p, f)) = self.draw_target() else { return };
        let id = self.store.notes(&p).add_empty(f);
        self.select_note(&id, true);
        self.refresh_note_marks();
    }
    /// Version a note of the panel is saved with.
    pub fn note_file(&self, id: &str) -> Option<PathBuf> {
        match self.asm_note(id).filter(|_| self.asm.on) {
            Some(n) => self.asm_note_file(n.shot),
            None => self.notes_path(),
        }
    }
    /// Text typed in a note of the panel.
    pub fn set_note_text(&mut self, id: &str, text: &str) {
        let Some(p) = self.note_file(id) else { return };
        if self.notes.notes_dirty.as_ref().is_some_and(|q| *q != p) {
            self.save_note();
        }
        self.store.notes(&p).set_text(id, text);
        self.notes.notes_dirty = Some(p);
        self.notes.dirty = Some(Instant::now());
        self.refresh_note_marks();
    }
    /// A bar edge dragged in the timeline: new range, the image follows the moved edge; saved on release.
    pub fn set_note_range(&mut self, id: &str, frame_in: i64, frame_out: i64, done: bool) {
        let Some(p) = self.notes_path() else { return };
        let n = self.store.notes(&p);
        let old = n.notes.iter().find(|x| x.id == id).map(|x| (x.frame_in, x.frame_out));
        n.set_range(id, frame_in, frame_out);
        if done {
            n.save();
        }
        self.stop();
        self.notes.selected = Some(id.to_string());
        if let Some((a, b)) = old {
            let f = if frame_in != a {
                frame_in
            } else if frame_out != b {
                frame_out
            } else {
                self.play.frame
            };
            if f != self.play.frame {
                self.set_frame(f);
            }
        }
        self.refresh_note_marks();
    }
    pub fn delete_note(&mut self, id: &str) {
        let Some(p) = self.note_file(id) else { return };
        self.store.notes(&p).remove(id);
        self.refresh_note_marks();
    }
    /// Starts an eraser stroke (one undo step for the whole drag).
    pub fn erase_begin(&mut self) {
        if let Some(p) = self.notes_path() {
            self.annot.erase_undo.push((p, vec![]));
        }
    }
    /// Eraser at `ip` (image pixels), radius `r`: removes the touched drawings of the current frame.
    pub fn erase_at(&mut self, side: u8, ip: [f32; 2], r: f32) {
        for (p, f, ip, r) in self.erase_targets(ip, r) {
            let before = self.store.notes(&p).erase_at(f, side, ip, r);
            if !before.is_empty() {
                self.erased(p, before);
            }
        }
    }
    fn erased(&mut self, p: PathBuf, before: Vec<crate::annotations::Note>) {
        if !matches!(self.annot.erase_undo.last(), Some((q, _)) if *q == p) {
            self.annot.erase_undo.push((p.clone(), vec![]));
        }
        if let Some((_, b)) = self.annot.erase_undo.last_mut() {
            // keep each note's state from before the first erasing of this stroke
            for n in before {
                if !b.iter().any(|x| x.id == n.id) {
                    b.push(n);
                }
            }
        }
        self.refresh_note_marks();
    }
    /// Ends an eraser stroke; a stroke that erased nothing leaves no undo step.
    pub fn erase_end(&mut self) {
        if matches!(self.annot.erase_undo.last(), Some((_, b)) if b.is_empty()) {
            self.annot.erase_undo.pop();
        }
    }
    pub fn undo_shape(&mut self) {
        // the last eraser stroke first: its drawings come back
        let files: Vec<PathBuf> = self.erase_targets([0.0; 2], 0.0).into_iter().map(|t| t.0).collect();
        if let Some(i) = self.annot.erase_undo.iter().rposition(|(q, b)| files.contains(q) && !b.is_empty()) {
            let (p, notes) = self.annot.erase_undo.remove(i);
            self.store.notes(&p).restore(notes);
            self.refresh_note_marks();
            return;
        }
        let Some((p, f)) = self.draw_target() else { return };
        self.store.notes(&p).undo(f);
        self.refresh_note_marks();
    }
    pub fn clear_shapes(&mut self) {
        for (p, f, ..) in self.erase_targets([0.0; 2], 0.0) {
            self.store.notes(&p).clear(f);
        }
        self.refresh_note_marks();
    }
    /// Notes that [`App::clear_all_shapes`] deletes.
    pub fn notes_count(&mut self) -> usize {
        if self.asm.on {
            return self.asm_notes_once().len();
        }
        self.notes_path().map_or(0, |p| self.store.notes(&p).notes.len())
    }
    /// Deletes every note of the version, or in Assemble those of the edit (the general note stays).
    pub fn clear_all_shapes(&mut self) {
        if self.asm.on {
            return self.asm_clear_notes();
        }
        let Some(p) = self.notes_path() else { return };
        self.store.notes(&p).clear_all();
        self.refresh_note_marks();
    }
    pub fn jump_annot(&mut self, d: i64) {
        if self.asm.on {
            // every note of the edit, round and round
            let (l, pos) = (&self.asm.notes, self.asm.pos);
            let to = if d > 0 {
                l.iter().find(|n| n.from > pos).or(l.first())
            } else {
                l.iter().rev().find(|n| n.from < pos).or(l.last())
            };
            if let Some((id, from)) = to.map(|n| (n.id.clone(), n.from)) {
                self.go_to_note(&id, from);
                self.notes.reveal = true;
            }
            return;
        }
        let Some(p) = self.notes_path() else { return };
        let fr: Vec<i64> = self.store.notes(&p).note_starts();
        if fr.is_empty() {
            return;
        }
        let cand: Vec<i64> =
            fr.iter().copied().filter(|f| if d > 0 { *f > self.play.frame } else { *f < self.play.frame }).collect();
        let t = if d > 0 {
            cand.first().copied().unwrap_or(fr[0])
        } else {
            cand.last().copied().unwrap_or(*fr.last().unwrap())
        };
        let id = self.store.notes(&p).notes.iter().find(|n| n.frame_in == t).map(|n| n.id.clone());
        self.notes.selected = id;
        self.notes.reveal = true;
        self.timeline.selected = self.notes.selected.clone();
        self.set_frame(t);
    }
    pub fn save_note(&mut self) {
        let typed = self.notes.notes_dirty.take();
        if let Some(p) = self.notes.text_of.clone() {
            let t = self.notes.text.clone();
            let n = self.store.notes(&p);
            if n.note != t {
                n.note = t;
                n.save();
            }
        }
        if let Some(p) = typed {
            self.store.notes(&p).save();
        }
        self.notes.dirty = None;
    }
    /// Deletes the annotation files of `plan` (Settings > Annotation); returns how many could not be deleted.
    /// The eraser's undo is dropped (it would write deleted notes back); when the version in A loses its notes,
    /// the panel, its unsaved text, the timeline bars and the PDF preview are emptied too.
    pub fn clear_annotation_files(&mut self, plan: &crate::annotations::ClearPlan) -> usize {
        let failed = self.store.clear(plan);
        self.annot.erase_undo.clear();
        if self.asm.on {
            self.notes.notes_dirty = None;
            self.asm_open_notes();
        } else if plan.keep_file.is_none() {
            self.notes.preview = None;
            self.notes.notes_dirty = None;
            match self.notes_path() {
                Some(p) => self.load_notes_ui(&p),
                None => self.refresh_note_marks(),
            }
        }
        failed
    }
}

impl App {
    /// Selects an annotation tool (`free`, `rect`, `ellipse`, `arrow`, `text`); a shape also becomes the
    /// shape of the shape button.
    pub fn select_tool(&mut self, t: &'static str) {
        self.annot.tool = Some(t);
        if t != "free" && t != "erase" {
            self.annot.shape_kind = t;
        }
    }
}

// ====================================================================== hotkeys
use egui::Key;

pub const HK_TOOL_FREE: Action =
    Action::new("annot.free", Group::Annotations, "Main levée", &[plain(Key::D)], |app, _| app.select_tool("free"));
pub const HK_TOOL_RECT: Action =
    Action::new("annot.rect", Group::Annotations, "Rectangle", &[plain(Key::R)], |app, _| app.select_tool("rect"));
pub const HK_TOOL_ELLIPSE: Action =
    Action::new("annot.ellipse", Group::Annotations, "Ellipse", &[plain(Key::E)], |app, _| app.select_tool("ellipse"));
pub const HK_TOOL_ARROW: Action =
    Action::new("annot.arrow", Group::Annotations, "Flèche", &[plain(Key::W)], |app, _| app.select_tool("arrow"));
pub const HK_TOOL_TEXT: Action =
    Action::new("annot.text", Group::Annotations, "Texte", &[plain(Key::T)], |app, _| app.select_tool("text"));
pub const HK_TOOL_ERASE: Action =
    Action::new("annot.erase", Group::Annotations, "Gomme", &[plain(Key::X)], |app, _| app.select_tool("erase"));
pub const HK_UNDO: Action =
    Action::new("annot.undo", Group::Annotations, "Annuler la dernière annotation", &[ctrl(Key::Z)], |app, _| {
        // Assemble: the edit, unless an annotation tool is in hand
        if app.asm.on && app.annot.tool.is_none() {
            app.asm_undo()
        } else {
            app.undo_shape()
        }
    });
pub const HK_PREV_ANNOTATED: Action = Action::new(
    "annot.prev_frame",
    Group::Annotations,
    "Frame annotée précédente",
    &[plain(Key::OpenBracket)],
    |app, _| app.jump_annot(-1),
);
pub const HK_NEXT_ANNOTATED: Action = Action::new(
    "annot.next_frame",
    Group::Annotations,
    "Frame annotée suivante",
    &[plain(Key::CloseBracket)],
    |app, _| app.jump_annot(1),
);

/// Shortcut of an annotation tool, by its name.
pub fn tool_hotkey(t: &str) -> Option<&'static Action> {
    match t {
        "free" => Some(&HK_TOOL_FREE),
        "rect" => Some(&HK_TOOL_RECT),
        "ellipse" => Some(&HK_TOOL_ELLIPSE),
        "arrow" => Some(&HK_TOOL_ARROW),
        "text" => Some(&HK_TOOL_TEXT),
        "erase" => Some(&HK_TOOL_ERASE),
        _ => None,
    }
}

pub(super) const ACTIONS: &[Action] = &[
    HK_TOOL_FREE,
    HK_TOOL_RECT,
    HK_TOOL_ELLIPSE,
    HK_TOOL_ARROW,
    HK_TOOL_TEXT,
    HK_TOOL_ERASE,
    HK_UNDO,
    HK_PREV_ANNOTATED,
    HK_NEXT_ANNOTATED,
];
