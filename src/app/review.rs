//! Off-screen rendering of the player view: clipboard copy and review export.
//! The rendering itself is in `crate::render`; here, the current view is described and the images fetched.

use super::*;
use crate::render::{draw_annotations, draw_frame_info, font_pub};

impl App {
    /// Frame of a clip: from the cache, otherwise read from disk (or decoded from the QuickTime).
    fn load_frame(&self, c: &ClipState, f: i64) -> Option<Arc<Frame>> {
        if !c.shared.has(f) {
            return None;
        }
        if let Some(fr) = self.cache.get(&c.shared, &c.var(), f) {
            return Some(fr);
        }
        if c.seq.kind == SeqKind::Images {
            let p = c.seq.frames.get(&f)?;
            return readers::read_image(p, c.layer.as_deref(), true).ok().map(Arc::new);
        }
        let info = c.shared.movie.clone()?;
        let target = (f - 1).max(0) as usize;
        let mut out = None;
        let _ = crate::movie::decode(&c.seq.movie_path, &info, |i, px| {
            if i == target {
                out = Some(Arc::new(Frame {
                    w: info.width,
                    h: info.height,
                    pixels: px,
                    alpha_varies: false,
                    baked: false,
                }));
                return false;
            }
            true
        });
        out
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
            base: self.base_size(),
            slot_b: self.slot_rect(1),
            mask: (0..4).filter(|i| self.cmp.matte_channels[*i]).fold(0u32, |m, i| m | (1 << i)),
            from_b: self.matte_from_b(),
            tint: [self.cmp.tint.r(), self.cmp.tint.g(), self.cmp.tint.b()],
            wipe_pos: self.cmp.wipe_pos,
            wipe_angle: self.cmp.wipe_angle,
            opacity: self.cmp.opacity,
            ov_style: self.cmp.ov_style,
            diff_gain: self.cmp.diff_gain,
        }
    }

    /// A and B images for the player's frame `f` (cache, otherwise disk).
    pub fn frames_at(&self, f: i64) -> (Option<Arc<Frame>>, Option<Arc<Frame>>) {
        let fa = self.a.as_ref().and_then(|a| self.load_frame(a, a.shared.map(f)));
        let fb = self.b.as_ref().and_then(|b| self.load_frame(b, b.shared.map(f + self.b_offset())));
        (fa, fb)
    }

    /// Renders frame `f` in the current comparison mode, at the original size.
    fn render_frame(&self, f: i64) -> Option<(u32, u32, Vec<u8>)> {
        let snap = self.snap(self.cmp.mode);
        let (fa, fb) = self.frames_at(f);
        let (w, h) = snap.native_size();
        snap.render(fa.as_deref(), fb.as_deref(), w, h)
    }

    /// Copies the viewer as it is on screen (zoom, pan, overlays): asks egui for a screenshot of the window,
    /// cropped to the viewer when it arrives (`take_viewport_shot`).
    pub fn copy_viewport(&mut self, ctx: &egui::Context) {
        if self.a.is_none() || self.view.rect.is_negative() {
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
        self.put_in_clipboard(ctx, img, false);
    }

    /// Copies the displayed image at 100 % (whole image whatever the zoom; comparison mode, annotations,
    /// frame number) to the clipboard.
    pub fn copy_view(&mut self, ctx: &egui::Context) {
        let Some(_) = &self.a else { return };
        let f = self.play.frame;
        let snap = self.snap(if self.b.is_some() && self.b_active() { self.cmp.mode } else { Mode::A });
        let (fa, fb) = self.frames_at(f);
        let (w, h) = snap.native_size();
        let Some((w, h, rgba)) = snap.render(fa.as_deref(), fb.as_deref(), w, h) else {
            self.warn(crate::i18n::tr("Image indisponible pour cette frame."));
            return;
        };
        let Some(mut pix) = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h).unwrap()) else {
            return;
        };
        let fnt = font_pub();
        if self.annot.show {
            if let Some(path) = self.notes_path() {
                let shapes = self.store.notes(&path).shapes(f);
                draw_annotations(&mut pix, &shapes, &snap.shape_maps(w, h), None, fnt);
            }
        }
        if let Some(fo) = fnt {
            let (big, small) = self.frame_labels(f);
            draw_frame_info(&mut pix, fo, &big, &small);
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], pix.data());
        self.put_in_clipboard(ctx, img, true);
    }

    /// Puts an image in the clipboard as an 8-bit PNG within the limits of Settings > General (5 MB by
    /// default, so that it can be pasted into Discord & co; shrunk if needed) and says so.
    fn put_in_clipboard(&mut self, ctx: &egui::Context, img: egui::ColorImage, full: bool) {
        let [w0, h0] = img.resolution();
        let lim = super::clipboard::Limits::from_settings(&self.settings);
        let (img, shrunk) = super::clipboard::fit(img, lim);
        let why = match lim.max_bytes {
            Some(b) => crate::tf!("pour rester sous {} Mo", "to stay under {} MB", mb_text(b)),
            None => crate::i18n::tr("taille maximale des réglages").to_string(),
        };
        let [w, h] = img.resolution();
        ctx.copy_image(img);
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
        self.toast = Some((msg, std::time::Instant::now()));
    }

    /// Review export: a PDF (cover page, then one page per note: capture of its first frame with its drawings,
    /// frames, timecode, comment, reference images), plus the captures as image files if chosen in the settings.
    pub fn export_review(&mut self, dir: &Path) {
        let Some(a) = &self.a else {
            self.warn(crate::i18n::tr("Chargez d'abord une version."));
            return;
        };
        let v = a.version.clone();
        let path = v.path.clone();
        let opt = ReviewExport::from_settings(&self.settings);
        let out = dir.join(format!("review_{}", v.name));
        if let Err(e) = std::fs::create_dir_all(&out) {
            self.warn(crate::tf!("Impossible de créer\n{}\n{e}", "Cannot create\n{}\n{e}", out.display()));
            return;
        }
        let (notes, note) = {
            let n = self.store.notes(&path);
            (n.notes.clone(), n.note.clone())
        };
        let font = font_pub();
        let mut errors = vec![];
        let mut names = std::collections::HashSet::new();
        let mut pdf = crate::pdf::Pdf::new();
        let mut pages: Vec<crate::pdf::Page> = vec![];
        let date = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
        let ext = if opt.png { "png" } else { "jpg" };
        let mut saved = 0;
        for (i, nt) in notes.iter().enumerate() {
            let f = nt.frame_in;
            // capture: the frame as shown (current view), with the note's drawings
            let capture = self.render_frame(f).and_then(|(w, h, rgba)| {
                let mut pix = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h)?)?;
                // same place as in the viewer: B alone is reframed, side by side draws on both halves
                let maps = self.snap(self.cmp.mode).shape_maps(w, h);
                let panel_w = if self.cmp.mode == Mode::Side { w / 2 } else { w };
                draw_annotations(&mut pix, &nt.shapes, &maps, Some((panel_w as f32 / 1600.0).max(1.0)), font);
                let img = image::RgbaImage::from_raw(w, h, pix.data().to_vec())?;
                Some(image::DynamicImage::ImageRgba8(img).to_rgb8())
            });
            if capture.is_none() {
                errors.push(crate::tf!("{f} : image illisible", "{f}: unreadable image"));
            }
            if let (true, Some(rgb)) = (opt.images, &capture) {
                // one image per note, on its first frame; a second note on the same frame gets a suffix
                let mut name = format!("{}.{:04}.{ext}", v.name, f);
                let mut k = 2;
                while !names.insert(name.clone()) {
                    name = format!("{}.{:04}_{k}.{ext}", v.name, f);
                    k += 1;
                }
                match write_image(&out.join(name), rgb, opt) {
                    Ok(_) => saved += 1,
                    Err(e) => errors.push(format!("{f} : {e}")),
                }
            }
            let cap = capture.map(|rgb| pdf_image(&mut pdf, shrink_rgb(rgb, PDF_CAPTURE_SIDE), opt));
            let refs: Vec<crate::pdf::Img> = nt
                .images
                .iter()
                .filter_map(|n| crate::attachments::load(n, PDF_REF_SIDE))
                .map(|img| pdf_image(&mut pdf, flatten(img), ReviewExport { png: false, jpeg_quality: 85, ..opt }))
                .collect();
            let tc = self.timecode(f);
            pages.push(note_page(nt, &v.name, i + 1, notes.len(), &tc, cap, &refs, &date));
        }
        // cover page
        let a = self.a.as_ref().unwrap();
        let mut info = vec![
            (crate::i18n::tr("Chemin").to_string(), v.path.display().to_string()),
            ("Date".into(), date.clone()),
            (crate::i18n::tr("Séquence").to_string(), a.seq.summary()),
            (crate::i18n::tr("Notes").to_string(), notes.len().to_string()),
        ];
        let bad = a.shared.bad_frames();
        if !bad.is_empty() {
            info.push((crate::i18n::tr("Frames manquantes / vides").to_string(), scanner::ranges(&bad)));
        }
        if let Some(b) = &self.b {
            if self.cmp.mode != Mode::A {
                info.push((
                    crate::i18n::tr("Comparée à").to_string(),
                    format!("{} (mode {})", b.label(), self.cmp.mode.label()),
                ));
            }
        }
        pdf.add_page(cover_page(&v.name, &info, &note, &date));
        for p in pages {
            pdf.add_page(p);
        }
        let pdf_path = out.join(format!("{}_review.pdf", v.name));
        let mut msg = match std::fs::write(&pdf_path, pdf.finish()) {
            Ok(_) => crate::tf!("Review exportée :\n{}", "Review exported:\n{}", pdf_path.display()),
            Err(e) => crate::tf!("Impossible d'écrire\n{}\n{e}", "Cannot write\n{}\n{e}", pdf_path.display()),
        };
        if opt.images {
            msg += &crate::tf!("\n+ {saved} image(s)", "\n+ {saved} image(s)");
        }
        if !errors.is_empty() {
            msg += &crate::tf!("\n\nNon exportées :\n{}", "\n\nNot exported:\n{}", errors.join("\n"));
        }
        self.dialog = Some(Dialog { title: APP_NAME.into(), body: msg });
    }
}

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
fn pdf_image(pdf: &mut crate::pdf::Pdf, rgb: image::RgbImage, opt: ReviewExport) -> crate::pdf::Img {
    let (w, h) = rgb.dimensions();
    if opt.png {
        return pdf.add_rgb(w, h, rgb.as_raw());
    }
    let mut jpg = vec![];
    match image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, opt.jpeg_quality).encode_image(&rgb) {
        Ok(_) => pdf.add_jpeg(w, h, false, &jpg),
        Err(_) => pdf.add_rgb(w, h, rgb.as_raw()),
    }
}

const INK: [u8; 3] = [20, 20, 24];
const GREY: [u8; 3] = [110, 110, 120];
const ACCENT: [u8; 3] = [230, 160, 0];
const MARGIN: f32 = 36.0;

fn footer(p: &mut crate::pdf::Page, name: &str, date: &str, page: &str) {
    use crate::pdf::PAGE_H;
    p.text(MARGIN, PAGE_H - 24.0, 8.0, false, GREY, &format!("CheckMate · {name} · {date}"));
    let w = crate::pdf::text_width(page, 8.0);
    p.text(crate::pdf::PAGE_W - MARGIN - w, PAGE_H - 24.0, 8.0, false, GREY, page);
}

fn cover_page(name: &str, info: &[(String, String)], note: &str, date: &str) -> crate::pdf::Page {
    use crate::pdf::{Page, PAGE_H, PAGE_W};
    let mut p = Page::new();
    p.rect(0.0, 0.0, PAGE_W, 6.0, ACCENT);
    p.text(MARGIN, 48.0, 22.0, true, INK, &format!("Review · {name}"));
    let mut y = 96.0;
    for (k, val) in info {
        p.text(MARGIN, y, 10.0, true, GREY, k);
        y = p.paragraph(MARGIN + 150.0, y, PAGE_W - 2.0 * MARGIN - 150.0, 10.0, INK, val, PAGE_H - 60.0) + 4.0;
    }
    y += 14.0;
    p.text(MARGIN, y, 12.0, true, INK, crate::i18n::tr("Note générale"));
    let body = if note.trim().is_empty() { "—" } else { note.trim() };
    p.paragraph(MARGIN, y + 20.0, PAGE_W - 2.0 * MARGIN, 11.0, INK, body, PAGE_H - 50.0);
    footer(&mut p, name, date, "");
    p
}

fn note_page(
    nt: &crate::annotations::Note,
    name: &str,
    i: usize,
    n: usize,
    tc: &str,
    cap: Option<crate::pdf::Img>,
    refs: &[crate::pdf::Img],
    date: &str,
) -> crate::pdf::Page {
    use crate::pdf::{fit, Page, PAGE_H, PAGE_W};
    let mut p = Page::new();
    p.rect(0.0, 0.0, PAGE_W, 6.0, ACCENT);
    let range = if nt.frame_out > nt.frame_in {
        format!("{} – {}", nt.frame_in, nt.frame_out)
    } else {
        nt.frame_in.to_string()
    };
    p.text(MARGIN, 26.0, 16.0, true, INK, &format!("{range}   ·   {tc}"));
    let (cap_w, cap_h) = (520.0, 300.0);
    let top = 60.0;
    match cap {
        Some(img) => {
            let (w, h) = fit(img, cap_w, cap_h);
            p.image(img, MARGIN, top, w, h);
        }
        None => {
            p.rect(MARGIN, top, cap_w, cap_h, [235, 235, 238]);
            p.text(MARGIN + 12.0, top + 12.0, 10.0, false, GREY, crate::i18n::tr("Image indisponible"));
        }
    }
    // comment column
    let cx = MARGIN + cap_w + 20.0;
    let cw = PAGE_W - MARGIN - cx;
    p.text(cx, top, 10.0, true, GREY, crate::i18n::tr("Commentaire"));
    let text = if nt.text.trim().is_empty() { "—" } else { nt.text.trim() };
    let mut y = p.paragraph(cx, top + 16.0, cw, 11.0, INK, text, PAGE_H - 60.0);
    let who: Vec<&str> = [nt.author.as_str(), nt.modified.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
    if !who.is_empty() {
        y += 6.0;
        p.text(cx, y, 8.0, false, GREY, &who.join(" · "));
    }
    // reference images under the capture
    if !refs.is_empty() {
        let ry = top + cap_h + 26.0;
        p.text(MARGIN, ry - 14.0, 10.0, true, GREY, crate::i18n::tr("Images de référence"));
        let rh = PAGE_H - 44.0 - ry;
        let mut x = MARGIN;
        for img in refs {
            let (w, h) = fit(*img, rh * 2.0, rh);
            if x + w > PAGE_W - MARGIN {
                break;
            }
            p.image(*img, x, ry, w, h);
            x += w + 10.0;
        }
    }
    footer(&mut p, name, date, &format!("{i} / {n}"));
    p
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

/// Review export options (Settings > General).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReviewExport {
    /// images in PNG (lossless) instead of JPEG
    pub png: bool,
    pub jpeg_quality: u8,
    /// also write the captures as image files next to the PDF
    pub images: bool,
}

impl ReviewExport {
    pub fn from_settings(s: &crate::settings::Settings) -> Self {
        ReviewExport {
            png: s.get_str("review/image_format", "jpg") == "png",
            jpeg_quality: s.get_i64("review/jpeg_quality", 90).clamp(50, 100) as u8,
            images: s.get_bool("review/images", false),
        }
    }
    pub fn save(&self, s: &mut crate::settings::Settings) {
        s.set("review/image_format", if self.png { "png" } else { "jpg" });
        s.set("review/jpeg_quality", self.jpeg_quality as i64);
        s.set("review/images", self.images);
    }
}
