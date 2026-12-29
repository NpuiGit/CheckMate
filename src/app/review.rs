//! Off-screen rendering of the player view: clipboard copy and review export.
//! The rendering itself is in `crate::render`; here, the current view is described and the images fetched.

use super::*;
use crate::render::{draw_annotations, draw_frame_info, font_pub};

impl App {
    /// Frame of a clip: in the cache, otherwise to read from disk (or to decode from the QuickTime).
    pub(super) fn frame_source(&self, c: &ClipState, f: i64) -> FrameSource {
        if !c.shared.has(f) {
            return FrameSource::Nothing;
        }
        if let Some(fr) = self.cache.get(&c.shared, &c.var(), f) {
            return FrameSource::Here(fr);
        }
        if c.seq.kind == SeqKind::Images {
            let Some(p) = c.seq.frames.get(&f) else { return FrameSource::Nothing };
            return FrameSource::Image { path: p.clone(), layer: c.layer.clone() };
        }
        let Some(info) = c.shared.movie.clone() else { return FrameSource::Nothing };
        FrameSource::Movie { path: c.seq.movie_path.clone(), info: Box::new(info), index: (f - 1).max(0) as usize }
    }

    /// Current player view, in the requested mode (A, B or a comparison mode).
    pub fn snap(&self, mode: Mode) -> Snap {
        let use_b = mode != Mode::A && self.b.is_some();
        let use_a = mode != Mode::B || self.a.is_some();
        Snap {
            tr: [
                self.a.as_ref().filter(|_| use_a).map(|c| c.transform.clone()),
                self.b.as_ref().filter(|_| use_b).map(|c| c.transform.clone()),
            ],
            grade: [self.grade_for(0), self.grade_for(1)],
            mode,
            // Assemble: the image of the shot itself, not placed in the frame of the edit
            base: self.disp_size(0).filter(|_| self.asm.on).unwrap_or_else(|| self.base_size()),
            slot_b: self.slot_rect(1),
            mask: (0..4).filter(|i| self.cmp.matte_channels[*i]).fold(0u32, |m, i| m | (1 << i)),
            from_b: self.matte_from_b(),
            tint: [self.cmp.tint.r(), self.cmp.tint.g(), self.cmp.tint.b()],
            wipe_pos: self.cmp.wipe_pos,
            wipe_angle: self.cmp.wipe_angle,
            opacity: self.cmp.opacity,
            ov_style: self.cmp.ov_style,
            diff_gain: self.cmp.diff_gain,
            crop: self.crop_burn(mode),
            window: None,
        }
    }

    /// A and B images for the player's frame `f`.
    fn sources_at(&self, f: i64) -> [FrameSource; 2] {
        let of = |c: Option<&ClipState>, off: i64| {
            c.map_or(FrameSource::Nothing, |c| self.frame_source(c, c.shared.map(f + off)))
        };
        [of(self.a.as_ref(), 0), of(self.b.as_ref(), self.b_offset())]
    }

    /// Same, read now (cache, otherwise disk).
    pub fn frames_at(&self, f: i64) -> (Option<Arc<Frame>>, Option<Arc<Frame>>) {
        let [a, b] = self.sources_at(f);
        (a.read(), b.read())
    }

    /// Copies the viewer as it is on screen (zoom, pan, overlays): asks egui for a screenshot of the window,
    /// cropped to the viewer when it arrives (`take_viewport_shot`).
    pub fn copy_viewport(&mut self, ctx: &egui::Context) {
        if self.a.is_none() || self.view.rect.is_negative() {
            return;
        }
        self.view.shot_late = self.play.rushing || self.view.approx.iter().any(|f| f.is_some());
        if self.view.shot_late {
            return;
        }
        let cell = Arc::new(std::sync::Mutex::new(None));
        self.view.shot = Some((self.view.rect, cell.clone()));
        let repaint = ctx.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
            if let Ok(mut c) = cell.lock() {
                *c = Some(img);
            }
            repaint.request_repaint();
        })));
    }

    /// Receives the window screenshot asked by `copy_viewport` and puts the viewer area in the clipboard.
    pub fn take_viewport_shot(&mut self, ctx: &egui::Context) {
        let Some((r, cell)) = &self.view.shot else { return };
        let r = *r;
        let Some(img) = cell.lock().ok().and_then(|mut c| c.take()) else { return };
        self.view.shot = None;
        let ppp = ctx.pixels_per_point();
        let [iw, ih] = img.resolution();
        let full = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(iw as f32, ih as f32) / ppp);
        let r = r.intersect(full);
        if r.is_negative() {
            return;
        }
        let img = img.region(&r, Some(ppp));
        let [w, h] = img.resolution();
        if w == 0 || h == 0 {
            return;
        }
        self.copy_in_background(ctx, false, move || Some(img));
    }

    /// Copies the displayed image at 100 % (whole image whatever the zoom; comparison mode, annotations,
    /// frame number) to the clipboard. Rendered in the background: 4K takes a few tenths of a second.
    pub fn copy_view(&mut self, ctx: &egui::Context) {
        let Some(_) = &self.a else { return };
        let f = self.play.frame;
        let snap = self.snap(if self.b.is_some() && self.b_active() { self.cmp.mode } else { Mode::A });
        let images = self.sources_at(f);
        let shapes = if self.annot.show { self.shown_shapes() } else { vec![] };
        let (big, small) = self.frame_labels(f);
        self.copy_in_background(ctx, true, move || {
            let [fa, fb] = images.map(FrameSource::read);
            let (w, h) = snap.native_size();
            let (w, h, rgba) = snap.render(fa.as_deref(), fb.as_deref(), w, h)?;
            let mut pix = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h)?)?;
            let fnt = font_pub();
            draw_annotations(&mut pix, &shapes, &snap.shape_maps(w, h), None, fnt);
            if let Some(fo) = fnt {
                draw_frame_info(&mut pix, fo, &big, &small);
            }
            Some(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], pix.data()))
        });
    }

    /// Prepares an image for the clipboard in the background: an 8-bit PNG within the limits of Settings > Annotation
    /// (5 MB by default, so that it can be pasted into Discord & co; shrunk if needed). `image`: None if it can't be
    /// read. A copy still being prepared is given up.
    fn copy_in_background(
        &mut self,
        ctx: &egui::Context,
        full: bool,
        image: impl FnOnce() -> Option<egui::ColorImage> + Send + 'static,
    ) {
        let lim = super::clipboard::Limits::from_settings(&self.settings);
        self.toast = Some((crate::i18n::tr("Copie de l'image…").into(), Instant::now()));
        self.view.copying = Some(Task::spawn(ctx, 1, move |p| {
            let img = image()?;
            let [w0, h0] = img.resolution();
            if p.cancelled() {
                return None;
            }
            let (img, shrunk) = super::clipboard::fit(img, lim);
            let why = match lim.max_bytes {
                Some(b) => crate::tf!("pour rester sous {} Mo", "to stay under {} MB", mb_text(b)),
                None => crate::i18n::tr("taille maximale des réglages").to_string(),
            };
            let [w, h] = img.resolution();
            let msg = match (full, shrunk) {
                (false, false) => crate::tf!("Viewport copié ({w} × {h})", "Viewport copied ({w} × {h})"),
                (true, false) => crate::tf!("Image copiée ({w} × {h})", "Image copied ({w} × {h})"),
                (false, true) => crate::tf!(
                    "Viewport copié en {w} × {h} (réduit de {w0} × {h0} : {why})",
                    "Viewport copied at {w} × {h} (shrunk from {w0} × {h0}: {why})"
                ),
                (true, true) => crate::tf!(
                    "Image copiée en {w} × {h} (réduite de {w0} × {h0} : {why})",
                    "Image copied at {w} × {h} (shrunk from {w0} × {h0}: {why})"
                ),
            };
            Some((img, msg))
        }));
    }

    /// Puts the image in the clipboard once it is ready, and says so.
    pub fn poll_copy(&mut self, ctx: &egui::Context) {
        let Some(done) = self.view.copying.as_ref().and_then(|t| t.poll()) else { return };
        self.view.copying = None;
        match done.flatten() {
            Some((img, msg)) => {
                ctx.copy_image(img);
                self.toast = Some((msg, Instant::now()));
            }
            None => {
                self.toast = None;
                self.warn(crate::i18n::tr("Image indisponible pour cette frame."));
            }
        }
    }

    /// Review export: an A4 portrait PDF (summary page, then at least one page per note: capture of its first
    /// frame with its drawings, frames, timecode, comment, reference images), plus the captures as image files if
    /// chosen in the settings. Written in the background (`poll_review`).
    pub fn export_review(&mut self, dir: &Path) {
        if self.notes.exporting.is_some() {
            self.warn(crate::i18n::tr("Un export de la review est déjà en cours."));
            return;
        }
        let Some(name) = self.reviewed().map(|r| r.title) else {
            self.warn(crate::i18n::tr("Chargez d'abord une version."));
            return;
        };
        let name: String = name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
        let opt = ReviewExport::from_settings(&self.settings);
        let out = dir.join(format!("review_{name}"));
        if let Err(e) = std::fs::create_dir_all(&out) {
            self.warn(crate::tf!("Impossible de créer\n{}\n{e}", "Cannot create\n{}\n{e}", out.display()));
            return;
        }
        let Some(plan) = self.plan_review() else { return };
        let pdf_path = out.join(format!("{name}_review.pdf"));
        let ctx = self.ctx.clone();
        let task = Task::spawn(&ctx, plan.notes.len(), move |p| {
            // never cancelled: the task is kept until its end
            let r = plan.build(opt.images.then_some(out.as_path()), false, p).unwrap_or_default();
            let mut msg = match std::fs::write(&pdf_path, &r.pdf) {
                Ok(_) => crate::tf!("Review exportée :\n{}", "Review exported:\n{}", pdf_path.display()),
                Err(e) => crate::tf!("Impossible d'écrire\n{}\n{e}", "Cannot write\n{}\n{e}", pdf_path.display()),
            };
            if opt.images {
                msg += &crate::tf!("\n+ {} image(s)", "\n+ {} image(s)", r.saved);
            }
            if !r.errors.is_empty() {
                msg += &crate::tf!("\n\nNon exportées :\n{}", "\n\nNot exported:\n{}", r.errors.join("\n"));
            }
            msg
        });
        self.notes.exporting = Some(ReviewExporting { task, shown: String::new() });
    }

    /// Progress of the review export, then its result.
    fn poll_review_export(&mut self) {
        let Some(e) = &mut self.notes.exporting else { return };
        if let Some(end) = e.task.poll() {
            self.toast.take_if(|(t, _)| *t == e.shown);
            self.notes.exporting = None;
            let body = end.unwrap_or_else(|| crate::i18n::tr("L'export de la review a échoué.").into());
            self.dialog = Some(Dialog { title: APP_NAME.into(), body });
            return;
        }
        let (done, total) = (e.task.progress.done(), e.task.progress.total);
        let text = crate::tf!("Export de la review… {done} / {total}", "Exporting the review… {done} / {total}");
        // once per note: the other messages stay readable
        if e.shown != text {
            e.shown = text.clone();
            self.toast = Some((text, Instant::now()));
        }
    }

    /// Images and pages of the review prepared in the background.
    pub fn poll_review(&mut self) {
        self.poll_review_export();
        if let Some(p) = &mut self.notes.preview {
            p.poll();
        }
    }

    /// The application closes: a review being exported is written to its end.
    pub fn finish_review_export(&mut self) {
        if let Some(e) = self.notes.exporting.take() {
            e.task.wait();
        }
    }

    /// What the review is about: the version in A, or the whole edit.
    fn reviewed(&mut self) -> Option<Reviewed> {
        if self.asm.on {
            return self.asm_reviewed();
        }
        let a = self.a.as_ref()?;
        let v = &a.version;
        let mut info = vec![
            (crate::i18n::tr("Chemin"), v.path.display().to_string()),
            (crate::i18n::tr("Séquence"), source_line(a)),
        ];
        let bad = a.shared.bad_frames();
        if !bad.is_empty() {
            info.push((crate::i18n::tr("Frames manquantes / vides"), scanner::ranges(&bad)));
        }
        if let Some(b) = self.b.as_ref().filter(|_| self.cmp.mode != Mode::A) {
            info.push((crate::i18n::tr("Comparée à"), format!("{} (mode {})", b.label(), self.cmp.mode.label())));
        }
        let subtitle: Vec<&str> = [v.shot.as_str(), v.dept.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
        let (title, subtitle, path) = (v.name.clone(), subtitle.join("  ·  "), v.path.clone());
        let n = self.store.notes(&path);
        let (list, note) = (n.notes.clone(), n.note.clone());
        let entry = |note: crate::annotations::Note| ReviewNote {
            place: String::new(),
            tc: self.timecode(note.frame_in),
            image: Some(NoteImage { shot: None, placed: false, frame: note.frame_in, name: title.clone() }),
            note,
        };
        let notes = list.into_iter().map(entry).collect();
        Some(Reviewed { title, subtitle, info, note, notes })
    }

    /// First frame of a note as shown (current view), with its drawings.
    pub(super) fn note_capture(&self, f: i64, shapes: Vec<Shape>, crop: bool) -> Capture {
        let mut snap = self.snap(self.cmp.mode);
        if !crop {
            snap.crop = None;
        }
        Capture { snap, images: self.sources_at(f), shapes }
    }

    /// Everything the review PDF of the version in A, or of the edit, needs: the rest is done away from the interface.
    pub(super) fn plan_review(&mut self) -> Option<ReviewPlan> {
        let Reviewed { title, subtitle, info, note, notes } = self.reviewed()?;
        let opt = ReviewExport::from_settings(&self.settings);
        let mut capture = |i: &NoteImage, n: &crate::annotations::Note| match i.shot {
            Some(_) => self.asm_capture(i, &n.shapes, opt.crop_mask),
            None => Some(self.note_capture(i.frame, n.shapes.clone(), opt.crop_mask)),
        };
        let notes = notes
            .into_iter()
            .map(|n| {
                let c = n.image.as_ref().and_then(|i| capture(i, &n.note));
                (n, c)
            })
            .collect();
        Some(ReviewPlan { title, subtitle, info, note, notes, opt })
    }
}

/// Review PDF being written.
pub struct ReviewExporting {
    /// gives the message for the end
    task: Task<String>,
    /// last progress message
    shown: String,
}

/// A review about to be built.
pub(super) struct ReviewPlan {
    title: String,
    subtitle: String,
    info: Vec<(&'static str, String)>,
    note: String,
    /// each note, and the image to render for it
    pub notes: Vec<(ReviewNote, Option<Capture>)>,
    opt: ReviewExport,
}

impl ReviewPlan {
    /// The review PDF, in memory; None if cancelled. `files`: folder where the captures are also written as image
    /// files. `preview`: keep what the pages draw, with small copies of their images, to show them on screen.
    pub fn build(self, files: Option<&Path>, preview: bool, progress: &Progress) -> Option<BuiltReview> {
        let ReviewPlan { title, subtitle, info, note, notes: list, opt } = self;
        let mut built = BuiltReview::default();
        let mut names = std::collections::HashSet::new();
        let mut pdf = crate::pdf::Pdf::new();
        let mut shots: Vec<NoteShot> = vec![];
        let date = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        let ext = if opt.png { "png" } else { "jpg" };
        let keep = |img: crate::pdf::Img, rgb: &image::RgbImage, built: &mut BuiltReview| {
            if preview {
                built.images.entry(img.id()).or_insert_with(|| shrink_rgb(rgb.clone(), PREVIEW_SIDE));
            }
            img
        };
        let mut notes = Vec::with_capacity(list.len());
        for (ReviewNote { note: nt, place, tc, image }, capture) in list {
            if progress.cancelled() {
                return None;
            }
            // the image files keep the original size
            let max = files.is_none().then_some(PDF_CAPTURE_SIDE);
            let capture = capture.and_then(|c| c.render(max));
            // in a hole of the edit there is none to show
            let f = image.as_ref().map_or(nt.frame_in, |i| i.frame);
            if capture.is_none() && image.is_some() {
                built.errors.push(crate::tf!("{f} : image illisible", "{f}: unreadable image"));
            }
            if let (Some(out), Some(rgb), Some(i)) = (files, &capture, &image) {
                // one image per note, on its first frame; a second note on the same frame gets a suffix
                let mut name = format!("{}.{:04}.{ext}", i.name, f);
                let mut k = 2;
                while !names.insert(name.clone()) {
                    name = format!("{}.{:04}_{k}.{ext}", i.name, f);
                    k += 1;
                }
                match write_image(&out.join(name), rgb, opt) {
                    Ok(_) => built.saved += 1,
                    Err(e) => built.errors.push(format!("{f} : {e}")),
                }
            }
            let cap = capture.map(|rgb| {
                let rgb = shrink_rgb(rgb, PDF_CAPTURE_SIDE);
                let img = pdf_image(&mut pdf, &rgb, opt);
                keep(img, &rgb, &mut built)
            });
            let refs: Vec<crate::pdf::Img> = nt
                .images
                .iter()
                .filter_map(|n| crate::attachments::load(n, PDF_REF_SIDE))
                .map(|img| {
                    let rgb = flatten(img);
                    let img = pdf_image(&mut pdf, &rgb, ReviewExport { png: false, jpeg_quality: 85, ..opt });
                    keep(img, &rgb, &mut built)
                })
                .collect();
            shots.push(NoteShot { tc, place, cap, refs });
            notes.push(nt);
            progress.step();
        }
        // summary page: the date, two lines on what is reviewed, the number of notes, the rest
        let mut info: Vec<(String, String)> = info.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        info.insert(0, ("Date".into(), date.clone()));
        info.insert(3.min(info.len()), (crate::i18n::tr("Notes").to_string(), notes.len().to_string()));
        let theme = if opt.dark { &DARK } else { &LIGHT };
        let doc = Doc { title: &title, subtitle: &subtitle, date: &date, theme };
        // one flow: the notes follow the summary on its page
        let mut flow = Flow::new(&doc);
        summary(&mut flow, &info, &note, &notes, &shots);
        let anchors = note_pages(&mut flow, &notes, &shots);
        let pages = flow.pages;
        let total = pages.len();
        for (k, mut p) in pages.into_iter().enumerate() {
            footer(&mut p, &doc, &format!("{} / {total}", k + 1));
            if preview {
                built.pages.push(p.items.clone());
            }
            pdf.add_page(p);
        }
        built.pdf = pdf.finish(&anchors);
        built.anchors = anchors;
        Some(built)
    }
}

/// The sequence line of the summary: format and frames, then bit depth, resolution and input colour space
/// ("EXR  1001-1060  (60 files)  ·  16-bit float (half)  ·  1920 × 1080  ·  ACEScg").
fn source_line(c: &ClipState) -> String {
    let mut parts = vec![c.seq.summary()];
    if let Some(d) = source_depth(c) {
        parts.push(d);
    }
    let size = (*c.shared.size.lock()).or(c.shared.movie.as_ref().map(|m| (m.width, m.height)));
    if let Some((w, h)) = size {
        parts.push(format!("{w} × {h}"));
    }
    if !c.colorspace.is_empty() {
        parts.push(c.colorspace.clone());
    }
    parts.join("  ·  ")
}

/// Bit depth of the source files (not of the cache): from the EXR header (R G B A channels), the video's pixel
/// format, or the first image's header.
fn source_depth(c: &ClipState) -> Option<String> {
    use rusty_exr::SampleType;
    if let Some(m) = c.shared.movie.as_ref() {
        return (!m.pix_fmt.is_empty()).then(|| m.pix_fmt.clone());
    }
    let (_, path) = c.seq.frames.iter().find(|(f, _)| c.seq.sizes.get(f).copied().unwrap_or(1) > 0)?;
    if c.kind == FileKind::Exr {
        let h = crate::readers::exr_headers(path).ok()?;
        let chans: Vec<_> = h.iter().flat_map(|hd| hd.channels().iter().cloned()).collect();
        // the main image's channels; any channel if it has none (a single layer, e.g. a Cryptomatte part)
        let main: Vec<_> = chans.iter().filter(|c| matches!(c.name.as_str(), "R" | "G" | "B" | "A" | "Y")).collect();
        let pick = if main.is_empty() { chans.iter().collect() } else { main };
        let name = |t: SampleType| match t {
            SampleType::F16 => crate::tf!("16 bits flottant (half)", "16-bit float (half)"),
            SampleType::F32 => crate::tf!("32 bits flottant", "32-bit float"),
            SampleType::U32 => crate::tf!("32 bits entier", "32-bit integer"),
        };
        let first = pick.first()?.sample_type;
        return Some(if pick.iter().all(|c| c.sample_type == first) {
            name(first)
        } else {
            crate::tf!("profondeurs mixtes", "mixed bit depths")
        });
    }
    let dec = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    use image::ImageDecoder;
    let ct = dec.original_color_type();
    let bits = ct.bits_per_pixel() as u32 / ct.channel_count().max(1) as u32;
    Some(if matches!(ct, image::ExtendedColorType::Rgb32F | image::ExtendedColorType::Rgba32F) {
        crate::tf!("32 bits flottant", "32-bit float")
    } else {
        crate::tf!("{bits} bits", "{bits}-bit")
    })
}

/// What a review shows, before its images are read.
pub(super) struct Reviewed {
    pub title: String,
    pub subtitle: String,
    /// lines of the summary, but the date and the number of notes
    pub info: Vec<(&'static str, String)>,
    /// general note
    pub note: String,
    pub notes: Vec<ReviewNote>,
}
pub(super) struct ReviewNote {
    /// its frames as they are written
    pub note: crate::annotations::Note,
    /// shots it is on (edit)
    pub place: String,
    pub tc: String,
    /// None: nothing to show (hole of the edit)
    pub image: Option<NoteImage>,
}
pub(super) struct NoteImage {
    /// shot of the edit; None: slot A
    pub shot: Option<u64>,
    /// drawn in the frame of the edit, not on the picture of the shot
    pub placed: bool,
    /// source frame
    pub frame: i64,
    /// start of the name of its image file
    pub name: String,
}

/// A review PDF built in memory (see `ReviewPlan::build`).
#[derive(Default)]
pub struct BuiltReview {
    pub pdf: Vec<u8>,
    /// for the preview: what each page draws, and its images by `Img::id`
    pub pages: Vec<Vec<crate::pdf::Item>>,
    /// where each note starts (the summary's rows link there)
    pub anchors: Vec<crate::pdf::Anchor>,
    pub images: std::collections::HashMap<usize, image::RgbImage>,
    /// captures written as image files
    pub saved: usize,
    pub errors: Vec<String>,
}

/// Longest side of the images kept for the on-screen preview.
const PREVIEW_SIDE: u32 = 1400;

/// Longest side of the captures and of the reference images put in the PDF.
const PDF_CAPTURE_SIDE: u32 = 2048;
const PDF_REF_SIDE: u32 = 1024;

fn write_image(p: &Path, rgb: &image::RgbImage, opt: ReviewExport) -> Result<(), String> {
    if opt.png {
        return rgb.save_with_format(p, image::ImageFormat::Png).map_err(|e| e.to_string());
    }
    let f = std::fs::File::create(p).map_err(|e| e.to_string())?;
    let mut w = std::io::BufWriter::new(f);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, opt.jpeg_quality)
        .encode_image(rgb)
        .map_err(|e| e.to_string())
}

fn shrink_rgb(img: image::RgbImage, max: u32) -> image::RgbImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= max {
        return img;
    }
    let k = max as f32 / w.max(h) as f32;
    let (nw, nh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
    image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
}

/// RGBA on white (reference images with transparency).
fn flatten(img: image::RgbaImage) -> image::RgbImage {
    image::RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let p = img.get_pixel(x, y).0;
        let a = p[3] as u32;
        image::Rgb([0, 1, 2].map(|c| ((p[c] as u32 * a + 255 * (255 - a)) / 255) as u8))
    })
}

/// Image stored in the PDF: JPEG at the chosen quality, or lossless.
fn pdf_image(pdf: &mut crate::pdf::Pdf, rgb: &image::RgbImage, opt: ReviewExport) -> crate::pdf::Img {
    let (w, h) = rgb.dimensions();
    if opt.png {
        return pdf.add_rgb(w, h, rgb.as_raw());
    }
    let mut jpg = vec![];
    match image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, opt.jpeg_quality).encode_image(rgb) {
        Ok(_) => pdf.add_jpeg(w, h, false, &jpg),
        Err(_) => pdf.add_rgb(w, h, rgb.as_raw()),
    }
}

/// Page colours.
struct Theme {
    /// page background (None: the paper's white)
    bg: Option<[u8; 3]>,
    ink: [u8; 3],
    grey: [u8; 3],
    line: [u8; 3],
    /// stand-in for a missing capture
    empty: [u8; 3],
}

const LIGHT: Theme =
    Theme { bg: None, ink: [20, 20, 24], grey: [110, 110, 120], line: [220, 220, 226], empty: [235, 235, 238] };
/// Dark grey rather than black: easier on the eye, and the frames' blacks stay visible.
const DARK: Theme = Theme {
    bg: Some([38, 38, 42]),
    ink: [232, 232, 236],
    grey: [150, 150, 160],
    line: [70, 70, 78],
    empty: [56, 56, 62],
};

const ACCENT: [u8; 3] = [230, 160, 0];
const MARGIN: f32 = 40.0;
/// Text stops above the footer.
const BOTTOM: f32 = crate::pdf::PAGE_H - 52.0;
const COL_W: f32 = crate::pdf::PAGE_W - 2.0 * MARGIN;

/// What a note's page shows besides the note itself.
struct NoteShot {
    tc: String,
    /// shots of the edit
    place: String,
    cap: Option<crate::pdf::Img>,
    refs: Vec<crate::pdf::Img>,
}

/// The version, as named in the browser.
struct Doc<'a> {
    title: &'a str,
    /// shot · department (empty for a media opened on its own)
    subtitle: &'a str,
    date: &'a str,
    theme: &'a Theme,
}

/// Pages filled from top to bottom: a new page starts when the next block doesn't fit.
struct Flow<'a> {
    doc: &'a Doc<'a>,
    pages: Vec<crate::pdf::Page>,
    y: f32,
}

/// Top of the content on a page (under the accent bar; the version is named in the footer).
const TOP: f32 = 34.0;

impl<'a> Flow<'a> {
    fn new(doc: &'a Doc<'a>) -> Self {
        let mut f = Flow { doc, pages: vec![], y: 0.0 };
        f.new_page();
        f
    }
    fn new_page(&mut self) {
        use crate::pdf::{Page, PAGE_W};
        let mut p = Page::new();
        if let Some(bg) = self.doc.theme.bg {
            p.rect(0.0, 0.0, PAGE_W, crate::pdf::PAGE_H, bg);
        }
        p.rect(0.0, 0.0, PAGE_W, 6.0, ACCENT);
        self.pages.push(p);
        self.y = TOP;
    }
    fn page(&mut self) -> &mut crate::pdf::Page {
        self.pages.last_mut().unwrap()
    }
    /// Starts a new page if `h` points don't fit on this one.
    fn need(&mut self, h: f32) {
        if self.y + h > BOTTOM && self.y > TOP {
            self.new_page();
        }
    }
    fn paragraph(&mut self, x: f32, w: f32, size: f32, rgb: [u8; 3], s: &str) {
        let lh = size * 1.35;
        for line in crate::pdf::wrap(s, w, size) {
            self.need(lh);
            let y = self.y;
            self.page().text(x, y, size, false, rgb, &line);
            self.y += lh;
        }
    }
    fn label(&mut self, s: &str) {
        self.need(40.0);
        let (y, grey) = (self.y, self.doc.theme.grey);
        self.page().text(MARGIN, y, 10.0, true, grey, s);
        self.y += 14.0;
    }
}

fn footer(p: &mut crate::pdf::Page, doc: &Doc, page: &str) {
    use crate::pdf::{text_width, PAGE_H, PAGE_W};
    p.text(MARGIN, PAGE_H - 30.0, 8.0, false, doc.theme.grey, &format!("{} · {}", doc.title, doc.date));
    p.text(PAGE_W - MARGIN - text_width(page, 8.0), PAGE_H - 30.0, 8.0, false, doc.theme.grey, page);
}

/// `s` cut to `w` points, with an ellipsis.
fn clip_text(s: &str, w: f32, size: f32) -> String {
    use crate::pdf::text_width;
    if text_width(s, size) <= w {
        return s.to_string();
    }
    let mut out: String = s.to_string();
    while !out.is_empty() && text_width(&format!("{out}…"), size) > w {
        out.pop();
    }
    format!("{}…", out.trim_end())
}

fn range_text(nt: &crate::annotations::Note) -> String {
    if nt.frame_out > nt.frame_in {
        format!("{} – {}", nt.frame_in, nt.frame_out)
    } else {
        nt.frame_in.to_string()
    }
}

/// Start of the document: the version, its information, the general note and the list of notes (each row links
/// to its note; anchor `i` = note `i`).
fn summary(
    f: &mut Flow,
    info: &[(String, String)],
    note: &str,
    notes: &[crate::annotations::Note],
    shots: &[NoteShot],
) {
    let doc = f.doc;
    f.page().text(MARGIN, 30.0, 20.0, true, doc.theme.ink, &clip_text(doc.title, COL_W, 20.0));
    f.y = 54.0;
    if !doc.subtitle.is_empty() {
        let y = f.y;
        f.page().text(MARGIN, y, 11.0, false, doc.theme.grey, doc.subtitle);
        f.y += 16.0;
    }
    f.y += 6.0;
    for (k, val) in info {
        f.need(14.0);
        let y = f.y;
        f.page().text(MARGIN, y, 9.0, true, doc.theme.grey, k);
        f.paragraph(MARGIN + 110.0, COL_W - 110.0, 9.0, doc.theme.ink, val);
        f.y += 3.0;
    }
    if !note.trim().is_empty() {
        f.y += 10.0;
        f.label(crate::i18n::tr("Note générale"));
        f.paragraph(MARGIN, COL_W, 11.0, doc.theme.ink, note.trim());
    }
    if notes.is_empty() {
        return;
    }
    f.y += 18.0;
    // one row per note: number, capture, frames, timecode, start of the comment; a line between rows
    let (thumb_w, thumb_h, row_h) = (80.0, 45.0, 53.0);
    let c_range = MARGIN + 24.0 + thumb_w + 12.0;
    let c_text = c_range + 110.0;
    for (i, (nt, shot)) in notes.iter().zip(shots).enumerate() {
        f.need(row_h);
        let y = f.y;
        let first = nt.text.lines().map(str::trim).find(|l| !l.is_empty());
        let p = f.page();
        if i > 0 {
            p.rect(MARGIN, y - 4.0, COL_W, 0.5, doc.theme.line);
        }
        p.link(MARGIN, y - 4.0, COL_W, row_h, i);
        p.text(MARGIN, y + 2.0, 10.0, true, doc.theme.ink, &(i + 1).to_string());
        if let Some(img) = shot.cap {
            let (w, h) = crate::pdf::fit(img, thumb_w, thumb_h);
            p.image(img, MARGIN + 24.0, y, w, h);
        }
        p.text(c_range, y + 2.0, 10.0, false, doc.theme.ink, &range_text(nt));
        p.text(c_range, y + 16.0, 9.0, false, doc.theme.grey, &shot.tc);
        if !shot.place.is_empty() {
            p.text(c_range, y + 29.0, 8.0, false, doc.theme.grey, &clip_text(&shot.place, c_text - c_range - 8.0, 8.0));
        }
        let tw = MARGIN + COL_W - c_text;
        // a note without text shows nothing there
        if first.is_some() {
            // two lines of the comment at most
            let lines = crate::pdf::wrap(nt.text.trim(), tw, 9.5);
            for (k, l) in lines.iter().take(2).enumerate() {
                let l = if k == 1 && lines.len() > 2 { clip_text(&format!("{l} …"), tw, 9.5) } else { l.clone() };
                p.text(c_text, y + 2.0 + k as f32 * 13.0, 9.5, false, doc.theme.ink, &l);
            }
        }
        f.y += row_h;
    }
}

/// The notes one after the other, two on a page in general: a note starts on a new page only when its title and
/// capture don't fit in the rest of the page. Per note: frames and timecode, the capture with its drawings on the
/// left, the comment on its right (then under it if long), the reference images under them.
/// Returns where each note starts.
fn note_pages(f: &mut Flow, notes: &[crate::annotations::Note], shots: &[NoteShot]) -> Vec<crate::pdf::Anchor> {
    use crate::pdf::{fit, text_width};
    let t = f.doc.theme;
    let mut anchors = Vec::with_capacity(notes.len());
    let n = notes.len();
    let (cap_w, cap_max_h) = (300.0, 200.0);
    let (bx, bw) = (MARGIN + cap_w + 14.0, COL_W - cap_w - 14.0);
    for (i, (nt, shot)) in notes.iter().zip(shots).enumerate() {
        let cap_size = match shot.cap {
            Some(img) => fit(img, cap_w, cap_max_h),
            None => (cap_w, cap_w * 9.0 / 16.0),
        };
        // a line between two notes on the same page
        if f.y > TOP {
            f.y += 10.0;
            f.need(24.0 + cap_size.1);
            if f.y > TOP {
                let y = f.y;
                f.page().rect(MARGIN, y, COL_W, 0.5, t.line);
                f.y += 12.0;
            }
        }
        let note_top = f.y;
        anchors.push(crate::pdf::Anchor { page: f.pages.len() - 1, y: note_top });
        // the note's number first, then its frames and timecode
        let tag = crate::tf!("Note {} / {n}", "Note {} / {n}", i + 1);
        let p = f.page();
        let mut head = format!("{tag}   ·   {}   ·   {}", range_text(nt), shot.tc);
        if !shot.place.is_empty() {
            head += &format!("   ·   {}", shot.place);
        }
        // bold letters are a little wider than measured
        p.text(MARGIN, note_top, 13.0, true, t.ink, &clip_text(&head, COL_W / 1.08, 13.0));
        let top = note_top + 22.0;
        match shot.cap {
            Some(img) => p.image(img, MARGIN, top, cap_size.0, cap_size.1),
            None => {
                p.rect(MARGIN, top, cap_size.0, cap_size.1, t.empty);
                p.text(MARGIN + 10.0, top + 10.0, 9.0, false, t.grey, crate::i18n::tr("Image indisponible"));
            }
        }
        let cap_bottom = top + cap_size.1;
        // right of the capture: "Comment · author · date", then the text
        let text = nt.text.trim();
        let who: Vec<&str> = [nt.author.as_str(), nt.modified.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
        let who = who.join(" · ");
        let mut x = bx;
        if !text.is_empty() {
            let l = crate::i18n::tr("Commentaire");
            p.text(x, top, 9.0, true, t.grey, l);
            x += text_width(l, 9.0) * 1.08 + 6.0;
        }
        if !who.is_empty() {
            p.text(x, top + 1.0, 7.5, false, t.grey, &who);
        }
        f.y = top + 15.0;
        flow_text(f, text, 9.5, t.ink, cap_bottom, bx, bw);
        f.y = f.y.max(cap_bottom);
        if !shot.refs.is_empty() {
            f.y += 10.0;
            // shrunk to fit: in the note's half page if possible, else in the rest of the page, else on the next one
            let title = 13.0;
            let half = (BOTTOM - TOP) / 2.0;
            let in_half = (note_top + half - f.y - title).max(0.0);
            let mut grid = ref_grid(&shot.refs, in_half.min(BOTTOM - f.y - title), 2);
            if grid.cell_h < MIN_REF_H {
                grid = ref_grid(&shot.refs, BOTTOM - f.y - title, 2);
            }
            if grid.cell_h < MIN_REF_H {
                f.new_page();
                grid = ref_grid(&shot.refs, BOTTOM - f.y - title, shot.refs.len());
            }
            let y = f.y;
            f.page().text(MARGIN, y, 9.0, true, t.grey, crate::i18n::tr("Images de référence"));
            f.y += title;
            // packed from the left: a narrow image leaves no hole
            for (r, row) in shot.refs.chunks(grid.cols).enumerate() {
                let y = f.y + r as f32 * (grid.cell_h + REF_GAP);
                let mut x = MARGIN;
                for img in row {
                    let (w, h) = fit(*img, grid.cell_w, grid.cell_h);
                    f.page().image(*img, x, y, w, h);
                    x += w + REF_GAP;
                }
            }
            f.y += grid.rows as f32 * (grid.cell_h + REF_GAP) - REF_GAP;
        }
    }
    anchors
}

/// Text in the column `bx`, `bw` while above `beside_until` (next to the capture), then across the page; new pages
/// as needed.
fn flow_text(f: &mut Flow, text: &str, size: f32, rgb: [u8; 3], beside_until: f32, bx: f32, bw: f32) {
    let lh = size * 1.3;
    for para in text.lines() {
        let words: Vec<&str> = para.split_whitespace().collect();
        if words.is_empty() {
            f.y += lh * 0.5;
            continue;
        }
        let mut i = 0;
        while i < words.len() {
            let beside = f.y + lh <= beside_until;
            if !beside && f.y < beside_until {
                // under the capture, not over its bottom
                f.y = beside_until + 6.0;
            }
            let (x, w) = if beside { (bx, bw) } else { (MARGIN, COL_W) };
            let mut line = words[i].to_string();
            i += 1;
            while i < words.len() {
                let next = format!("{line} {}", words[i]);
                if crate::pdf::text_width(&next, size) > w {
                    break;
                }
                line = next;
                i += 1;
            }
            if !beside {
                f.need(lh);
            }
            let y = f.y;
            f.page().text(x, y, size, false, rgb, &line);
            f.y += lh;
        }
    }
}

const REF_GAP: f32 = 10.0;
/// Largest and smallest height of a reference image on a note page.
const MAX_REF_H: f32 = 180.0;
const MIN_REF_H: f32 = 60.0;

struct RefGrid {
    rows: usize,
    cols: usize,
    cell_w: f32,
    cell_h: f32,
}

/// Grid of at most `max_rows` rows that shows the reference images largest in a `COL_W` x `avail_h` space.
fn ref_grid(refs: &[crate::pdf::Img], avail_h: f32, max_rows: usize) -> RefGrid {
    let n = refs.len().max(1);
    let mut best: Option<(f32, RefGrid)> = None;
    for rows in 1..=max_rows.clamp(1, n) {
        let cols = n.div_ceil(rows);
        let rows = n.div_ceil(cols);
        let cell_w = (COL_W - REF_GAP * (cols - 1) as f32) / cols as f32;
        let cell_h = ((avail_h - REF_GAP * (rows - 1) as f32) / rows as f32).min(MAX_REF_H);
        if cell_h <= 0.0 {
            continue;
        }
        // shown surface of the smallest image: no image is sacrificed to make the others larger
        let score = refs
            .iter()
            .map(|img| {
                let (w, h) = crate::pdf::fit(*img, cell_w, cell_h);
                w * h
            })
            .fold(f32::MAX, f32::min);
        if best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, RefGrid { rows, cols, cell_w, cell_h }));
        }
    }
    best.map(|b| b.1).unwrap_or(RefGrid { rows: 1, cols: n, cell_w: COL_W / n as f32, cell_h: 0.0 })
}

/// "5", "2.5" (MB, at most one decimal).
fn mb_text(bytes: usize) -> String {
    let mb = bytes as f64 / 1e6;
    if (mb - mb.round()).abs() < 0.05 {
        format!("{}", mb.round())
    } else {
        format!("{mb:.1}")
    }
}

// ====================================================================== hotkeys
use egui::Key;

pub const HK_COPY_VIEWPORT: Action = Action::new(
    "review.copy_viewport",
    Group::General,
    "Copier le viewport tel qu'affiché (zoom compris)",
    &[ctrl(Key::C)],
    |app, ctx| {
        if app.a.is_some() {
            app.copy_viewport(ctx)
        }
    },
);
pub const HK_COPY_FULL: Action = Action::new(
    "review.copy_full",
    Group::General,
    "Copier l'image affichée à 100 % (sans le zoom)",
    &[ctrl_shift(Key::C)],
    |app, ctx| {
        if app.a.is_some() {
            app.copy_view(ctx)
        }
    },
);

pub(super) const ACTIONS: &[Action] = &[HK_COPY_VIEWPORT, HK_COPY_FULL];

/// Review export options (Settings > Annotation).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReviewExport {
    /// images in PNG (lossless) instead of JPEG
    pub png: bool,
    pub jpeg_quality: u8,
    /// also write the captures as image files next to the PDF
    pub images: bool,
    /// dark pages (dark grey, light text) instead of white ones
    pub dark: bool,
    /// captures with the crop mask, when it is shown
    pub crop_mask: bool,
}

impl ReviewExport {
    pub fn from_settings(s: &crate::settings::Settings) -> Self {
        ReviewExport {
            png: s.get_str("review/image_format", "jpg") == "png",
            jpeg_quality: s.get_i64("review/jpeg_quality", 90).clamp(50, 100) as u8,
            images: s.get_bool("review/images", false),
            dark: s.get_str("review/background", "light") == "dark",
            crop_mask: s.get_bool("review/crop_mask", true),
        }
    }
    pub fn save(&self, s: &mut crate::settings::Settings) {
        s.set("review/image_format", if self.png { "png" } else { "jpg" });
        s.set("review/jpeg_quality", self.jpeg_quality as i64);
        s.set("review/images", self.images);
        s.set("review/background", if self.dark { "dark" } else { "light" });
        s.set("review/crop_mask", self.crop_mask);
    }
}
