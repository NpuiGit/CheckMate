//! Review PDF preview: the pages of the PDF as they will be exported, shown in a window before the export.

use super::*;

pub struct ReviewPreview {
    pub review: BuiltReview,
    /// images of the pages, by `Img::id`, uploaded when first shown
    pub textures: HashMap<usize, egui::TextureHandle>,
    /// 1 = pages as wide as the window
    pub zoom: f32,
    /// a note to scroll to (clicked in the summary)
    pub jump: Option<usize>,
}

impl App {
    /// Builds the review PDF of the version in A, or of the edit, and opens its preview.
    pub fn preview_review(&mut self) {
        if !self.has_media() {
            self.warn(crate::i18n::tr("Chargez d'abord une version."));
            return;
        }
        self.save_note();
        // a rebuild (background changed) keeps the zoom
        let zoom = self.notes.preview.as_ref().map_or(1.0, |p| p.zoom);
        if let Some(review) = self.build_review(None, true) {
            self.notes.preview = Some(ReviewPreview { review, textures: HashMap::new(), zoom, jump: None });
        }
    }
}
