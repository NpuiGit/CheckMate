//! Reference images of the notes: import (file, drop, clipboard) and display textures, decoded off the UI
//! thread.

use super::*;
use crossbeam_channel::{Receiver, Sender};

/// Longest side of the textures shown in the panel and the enlarged view.
const PREVIEW_SIDE: u32 = 1024;

enum Msg {
    Loaded(String, Option<egui::ColorImage>),
    Imported(String, Result<String, String>),
}

pub struct NoteImages {
    tex: HashMap<String, egui::TextureHandle>,
    loading: HashSet<String>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    /// image shown enlarged
    pub viewing: Option<String>,
    /// note cards on screen last frame (drop targets)
    pub card_rects: Vec<(String, egui::Rect)>,
}

impl Default for NoteImages {
    fn default() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        NoteImages { tex: HashMap::new(), loading: HashSet::new(), tx, rx, viewing: None, card_rects: vec![] }
    }
}

fn color_image(img: image::RgbaImage) -> egui::ColorImage {
    let size = [img.width() as usize, img.height() as usize];
    egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw())
}

impl App {
    /// Imports image files into a note (in the background).
    pub fn import_note_images(&mut self, id: &str, paths: Vec<PathBuf>) {
        for p in paths {
            let (tx, id) = (self.notes.images.tx.clone(), id.to_string());
            std::thread::spawn(move || {
                let _ = tx.send(Msg::Imported(id, crate::attachments::import_file(&p)));
            });
        }
    }
    /// Pastes the clipboard's image into a note (in the background).
    pub fn paste_note_image(&mut self, id: &str) {
        let (tx, id) = (self.notes.images.tx.clone(), id.to_string());
        std::thread::spawn(move || {
            let r = match crate::attachments::clipboard_image() {
                Some(img) => crate::attachments::import_rgba(img),
                None => Err(crate::i18n::tr("Pas d'image dans le presse-papiers.").to_string()),
            };
            let _ = tx.send(Msg::Imported(id, r));
        });
    }
    pub fn remove_note_image(&mut self, id: &str, name: &str) {
        let Some(p) = self.notes_path() else { return };
        self.store.notes(&p).remove_image(id, name);
        if self.notes.images.viewing.as_deref() == Some(name) {
            self.notes.images.viewing = None;
        }
    }
    /// Texture of an attachment, loaded in the background on first request.
    pub fn note_texture(&mut self, name: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.notes.images.tex.get(name) {
            return Some(t.clone());
        }
        if self.notes.images.loading.insert(name.to_string()) {
            let (tx, n, ctx) = (self.notes.images.tx.clone(), name.to_string(), self.ctx.clone());
            std::thread::spawn(move || {
                let img = crate::attachments::load(&n, PREVIEW_SIDE).map(color_image);
                let _ = tx.send(Msg::Loaded(n, img));
                ctx.request_repaint();
            });
        }
        None
    }
    /// Results of the background imports and loads (each frame).
    pub fn poll_note_images(&mut self) {
        while let Ok(m) = self.notes.images.rx.try_recv() {
            match m {
                Msg::Loaded(name, Some(img)) => {
                    let t = self.ctx.load_texture(format!("note_img_{name}"), img, egui::TextureOptions::LINEAR);
                    self.notes.images.tex.insert(name, t);
                }
                Msg::Loaded(_, None) => {}
                Msg::Imported(id, Ok(name)) => {
                    if let Some(p) = self.notes_path() {
                        self.store.notes(&p).add_image(&id, &name);
                    }
                }
                Msg::Imported(_, Err(e)) => self.warn(e),
            }
        }
    }
}
