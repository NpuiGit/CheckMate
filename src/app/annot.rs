//! Annotations et notes.

use super::*;

/// Outils d'annotation : outil choisi, couleur, épaisseur, forme en cours.
pub struct AnnotTools {
    pub tool: Option<&'static str>,
    pub color: egui::Color32,
    pub pen_width: f32,
    pub show: bool,
    /// forme du bouton carré / ellipse ("rect" par défaut)
    pub shape_kind: &'static str,
    pub text_prompt: Option<([f32; 2], String)>,
    pub draft: Option<Shape>,
    /// demande de confirmation « effacer toutes les annotations » (menu de la corbeille)
    pub confirm_clear_all: bool,
}

/// Panneau des notes.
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
    /// Efface les annotations de toutes les frames de la version (la note et le statut restent).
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
