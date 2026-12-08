//! Rendu de la vue du lecteur hors de l'écran : copie dans le presse-papiers et export de la review.
//! Le rendu lui-même est dans `crate::render` ; ici, on décrit la vue actuelle et on va chercher les images.

use super::*;
use crate::render::{draw_annotations, draw_frame_info, draw_shapes, font_pub};

impl App {
    /// Frame d'un clip : depuis le cache, sinon lue sur le disque (ou décodée dans le QuickTime).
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

    /// Vue actuelle du lecteur, dans le mode demandé (A, B ou un mode de comparaison).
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

    /// Images de A et de B pour la frame `f` du lecteur (cache, sinon disque).
    pub fn frames_at(&self, f: i64) -> (Option<Arc<Frame>>, Option<Arc<Frame>>) {
        let fa = self.a.as_ref().and_then(|a| self.load_frame(a, a.shared.map(f)));
        let fb = self.b.as_ref().and_then(|b| self.load_frame(b, b.shared.map(f + self.b_offset())));
        (fa, fb)
    }

    /// Rendu de la frame `f` dans le mode de comparaison actuel, à la taille d'origine.
    fn render_frame(&self, f: i64) -> Option<(u32, u32, Vec<u8>)> {
        let snap = self.snap(self.cmp.mode);
        let (fa, fb) = self.frames_at(f);
        let (w, h) = snap.native_size();
        snap.render(fa.as_deref(), fb.as_deref(), w, h)
    }

    /// Copie la vue affichée (mode de comparaison, annotations, n° de frame) dans le presse-papiers.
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
                draw_annotations(&mut pix, &shapes, snap.shape_map(w, h), fnt);
            }
        }
        if let Some(fo) = fnt {
            let (big, small) = self.frame_labels(f);
            draw_frame_info(&mut pix, fo, &big, &small);
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], pix.data());
        ctx.copy_image(img);
        self.toast =
            Some((crate::tf!("Image copiée ({w} × {h})", "Image copied ({w} × {h})"), std::time::Instant::now()));
    }

    /// Export de la review : une image PNG par frame annotée (vue courante + annotations) et notes.txt.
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
            draw_shapes(&mut pix, shapes, (w as f32 / 1600.0).max(1.0), font);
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
