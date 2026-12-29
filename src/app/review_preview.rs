//! Review PDF preview: the pages of the PDF as they will be exported, shown in a window before the export.

use super::*;

pub struct ReviewPreview {
    /// no page until they are built for the first time
    pub review: BuiltReview,
    /// pages being built
    pub building: Option<Task<Option<BuiltReview>>>,
    /// images of the pages, by `Img::id`, uploaded when first shown
    pub textures: HashMap<usize, egui::TextureHandle>,
    /// 1 = pages as wide as the window
    pub zoom: f32,
    /// a note to scroll to (clicked in the summary)
    pub jump: Option<usize>,
}

impl App {
    /// Opens the preview of the review PDF of the version in A, or of the edit, and builds its pages in the background.
    pub fn preview_review(&mut self) {
        if !self.has_media() {
            self.warn(crate::i18n::tr("Chargez d'abord une version."));
            return;
        }
        self.save_note();
        let Some(plan) = self.plan_review() else { return };
        let ctx = self.ctx.clone();
        let task = Task::spawn(&ctx, plan.notes.len(), move |p| plan.build(None, true, p));
        // a rebuild (background changed) keeps the zoom, and the former pages meanwhile
        let pv = self.notes.preview.get_or_insert_with(|| ReviewPreview {
            review: BuiltReview::default(),
            building: None,
            textures: HashMap::new(),
            zoom: 1.0,
            jump: None,
        });
        pv.building = Some(task);
    }
}

impl ReviewPreview {
    /// Shows the pages once they are built.
    pub fn poll(&mut self) {
        let Some(end) = self.building.as_ref().and_then(|t| t.poll()) else { return };
        self.building = None;
        match end.flatten() {
            Some(r) => {
                self.review = r;
                self.textures.clear();
            }
            None => self.review.errors = vec![crate::i18n::tr("L'aperçu de la review a échoué.").into()],
        }
    }
}
