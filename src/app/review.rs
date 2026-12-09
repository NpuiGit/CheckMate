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
                let shapes = self.store.notes(&path).shapes(f).to_vec();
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

    /// Review export: one PNG per annotated frame (current view + annotations) and notes.txt.
    pub fn export_review(&mut self, dir: &Path) {
        let Some(a) = &self.a else {
            self.warn(crate::i18n::tr("Chargez d'abord une version."));
            return;
        };
        let v = a.version.clone();
        let path = v.path.clone();
        let out = dir.join(format!("review_{}", v.name));
        if let Err(e) = std::fs::create_dir_all(&out) {
            self.warn(crate::tf!("Impossible de créer\n{}\n{e}", "Cannot create\n{}\n{e}", out.display()));
            return;
        }
        let (frames, note, status) = {
            let n = self.store.notes(&path);
            (n.frames.clone(), n.note.clone(), n.status.clone())
        };
        let font = font_pub();
        let mut saved = 0;
        let mut errors = vec![];
        for (f, shapes) in &frames {
            let Some((w, h, rgba)) = self.render_frame(*f) else {
                errors.push(crate::tf!("{f} : image illisible", "{f}: unreadable image"));
                continue;
            };
            let Some(mut pix) = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h).unwrap()) else {
                continue;
            };
            // same place as in the viewer: B alone is reframed, side by side draws on both halves
            let maps = self.snap(self.cmp.mode).shape_maps(w, h);
            let panel_w = if self.cmp.mode == Mode::Side { w / 2 } else { w };
            draw_annotations(&mut pix, shapes, &maps, Some((panel_w as f32 / 1600.0).max(1.0)), font);
            let p = out.join(format!("{}.{:04}.png", v.name, f));
            let img = image::RgbaImage::from_raw(w, h, pix.data().to_vec()).unwrap();
            match image::DynamicImage::ImageRgba8(img).to_rgb8().save(&p) {
                Ok(_) => saved += 1,
                Err(e) => errors.push(format!("{f} : {e}")),
            }
        }
        let a = self.a.as_ref().unwrap();
        let st = match status.as_str() {
            "ok" => "OK",
            "retake" => "Retake",
            "wait" => crate::i18n::tr("En attente"),
            _ => "—",
        };
        let mut lines = vec![
            format!("Review {}", v.name),
            crate::tf!("Chemin : {}", "Path: {}", v.path.display()),
            format!("Date : {}", chrono::Local::now().format("%Y-%m-%d %H:%M")),
            crate::tf!("Statut : {st}", "Status: {st}"),
            crate::tf!("Séquence : {}", "Sequence: {}", a.seq.summary()),
        ];
        let bad = a.shared.bad_frames();
        if !bad.is_empty() {
            lines.push(crate::tf!(
                "Frames manquantes / vides : {}",
                "Missing / empty frames: {}",
                scanner::ranges(&bad)
            ));
        }
        if let Some(b) = &self.b {
            if self.cmp.mode != Mode::A {
                lines.push(crate::tf!(
                    "Comparée à : {} (mode {})",
                    "Compared with: {} (mode {})",
                    b.label(),
                    self.cmp.mode.label()
                ));
            }
        }
        lines.extend([
            "".into(),
            crate::i18n::tr("Notes :").into(),
            if note.is_empty() { "—".into() } else { note },
            "".into(),
            crate::i18n::tr("Frames annotées :").into(),
        ]);
        for (f, shapes) in &frames {
            let txt: Vec<String> = shapes.iter().filter(|s| s.kind == "text").filter_map(|s| s.text.clone()).collect();
            lines.push(format!(
                "  {f} : {}",
                if txt.is_empty() { crate::tf!("{} forme(s)", "{} shape(s)", shapes.len()) } else { txt.join("; ") }
            ));
        }
        let _ = std::fs::write(out.join("notes.txt"), lines.join("\n") + "\n");
        let mut msg = crate::tf!(
            "{saved} image(s) + notes.txt exportées dans\n{}",
            "{saved} image(s) + notes.txt exported to\n{}",
            out.display()
        );
        if !errors.is_empty() {
            msg += &crate::tf!("\n\nNon exportées :\n{}", "\n\nNot exported:\n{}", errors.join("\n"));
        }
        self.dialog = Some(Dialog { title: APP_NAME.into(), body: msg });
    }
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
