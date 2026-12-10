//! Review PDF preview: the pages of the PDF as they will be exported, shown in a window before the export.

use super::*;

pub struct ReviewPreview {
    pub review: BuiltReview,
    /// images of the pages, by `Img::id`, uploaded when first shown
    pub textures: HashMap<usize, egui::TextureHandle>,
}

impl App {
    /// Builds the review PDF of the version in A and opens its preview.
    pub fn preview_review(&mut self) {
        if self.a.is_none() {
            self.warn(crate::i18n::tr("Chargez d'abord une version."));
            return;
        }
        self.save_note();
        if let Some(review) = self.build_review(None, true) {
            self.notes.preview = Some(ReviewPreview { review, textures: HashMap::new() });
        }
    }
}
