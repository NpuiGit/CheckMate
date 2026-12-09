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
}

/// Notes panel.
pub struct NotesState {
    pub text: String,
    pub dirty: Option<Instant>,
}

impl App {
    // ============================================================ notes / annotations
    pub fn load_notes_ui(&mut self, path: &Path) {
        let n = self.store.notes(path);
        self.notes.text = n.note.clone();
        self.notes.dirty = None;
        self.timeline.annotated = n.frames.keys().copied().collect();
    }

    pub fn notes_path(&self) -> Option<PathBuf> {
        self.a.as_ref().map(|a| a.version.path.clone())
    }

    pub fn add_shape(&mut self, s: Shape) {
        let Some(p) = self.notes_path() else { return };
        let f = self.play.frame;
        let n = self.store.notes(&p);
        n.add(f, s);
        self.timeline.annotated = n.frames.keys().copied().collect();
    }
    pub fn undo_shape(&mut self) {
        let Some(p) = self.notes_path() else { return };
        let f = self.play.frame;
        let n = self.store.notes(&p);
        n.undo(f);
        self.timeline.annotated = n.frames.keys().copied().collect();
    }
    pub fn clear_shapes(&mut self) {
        let Some(p) = self.notes_path() else { return };
        let f = self.play.frame;
        let n = self.store.notes(&p);
        n.clear(f);
        self.timeline.annotated = n.frames.keys().copied().collect();
    }
    /// Deletes the annotations of every frame of the version (note and status stay).
    pub fn clear_all_shapes(&mut self) {
        let Some(p) = self.notes_path() else { return };
        let n = self.store.notes(&p);
        if !n.frames.is_empty() {
            n.frames.clear();
            n.save();
        }
        self.timeline.annotated = n.frames.keys().copied().collect();
    }
    pub fn jump_annot(&mut self, d: i64) {
        let Some(p) = self.notes_path() else { return };
        let fr: Vec<i64> = self.store.notes(&p).frames.keys().copied().collect();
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
        self.set_frame(t);
    }
    pub fn save_note(&mut self) {
        if let Some(p) = self.notes_path() {
            let t = self.notes.text.clone();
            let n = self.store.notes(&p);
            if n.note != t {
                n.note = t;
                n.save();
            }
        }
        self.notes.dirty = None;
    }
}

impl App {
    /// Selects an annotation tool (`free`, `rect`, `ellipse`, `arrow`, `text`); a shape also becomes the
    /// shape of the shape button.
    pub fn select_tool(&mut self, t: &'static str) {
        self.annot.tool = Some(t);
        if t != "free" {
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
pub const HK_UNDO: Action =
    Action::new("annot.undo", Group::Annotations, "Annuler la dernière annotation", &[ctrl(Key::Z)], |app, _| {
        app.undo_shape()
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
        _ => None,
    }
}

pub(super) const ACTIONS: &[Action] = &[
    HK_TOOL_FREE,
    HK_TOOL_RECT,
    HK_TOOL_ELLIPSE,
    HK_TOOL_ARROW,
    HK_TOOL_TEXT,
    HK_UNDO,
    HK_PREV_ANNOTATED,
    HK_NEXT_ANNOTATED,
];
