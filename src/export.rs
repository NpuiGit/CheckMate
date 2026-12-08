//! Export de la review : une image PNG par frame annotée (vue courante + annotations) et notes.txt.
//! Le rendu est refait sur le processeur avec exactement la même conversion couleur que l'affichage.

use crate::annotations::{parse_color, Shape};
use crate::app::{App, ClipState, Mode, APP_NAME};
use crate::color::{config, ColorTransform, Grade};
use crate::readers::{self, Frame};
use crate::scanner::{self, SeqKind};
use rayon::prelude::*;
use std::path::Path;
use std::sync::Arc;

/// Frame d'un clip : depuis le cache, sinon lue sur le disque (ou décodée dans le QuickTime).
fn load_frame(app: &App, c: &ClipState, f: i64) -> Option<Arc<Frame>> {
    if !c.shared.has(f) {
        return None;
    }
    if let Some(fr) = app.cache.get(&c.shared, &c.var(), f) {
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
            out =
                Some(Arc::new(Frame { w: info.width, h: info.height, pixels: px, alpha_varies: false, baked: false }));
            return false;
        }
        true
    });
    out
}

/// Image convertie pour l'écran : RGBA flottant 0..1 (alpha source conservé), redimensionnée à w×h,
/// placée dans `rect` [x, y, largeur, hauteur] (noir autour).
fn display_rgba(
    t: &Arc<ColorTransform>,
    grade: Option<&Grade>,
    fr: &Frame,
    w: u32,
    h: u32,
    rect: [f32; 4],
) -> Vec<[f32; 4]> {
    let cfg = config();
    let mut out = vec![[0f32, 0.0, 0.0, 1.0]; (w * h) as usize];
    out.par_chunks_mut(w as usize).enumerate().for_each(|(y, row)| {
        let v = (y as f32 + 0.5 - rect[1]) / rect[3];
        if !(0.0..1.0).contains(&v) {
            return;
        }
        let sy = ((v * fr.h as f32) as u32).min(fr.h - 1);
        for (x, o) in row.iter_mut().enumerate() {
            let u = (x as f32 + 0.5 - rect[0]) / rect[2];
            if !(0.0..1.0).contains(&u) {
                continue;
            }
            let sx = ((u * fr.w as f32) as u32).min(fr.w - 1);
            let p = fr.pixel(sx, sy);
            let d = if fr.baked { [p[0], p[1], p[2]] } else { cfg.apply_graded(t, [p[0], p[1], p[2]], grade) };
            *o = [d[0].clamp(0.0, 1.0), d[1].clamp(0.0, 1.0), d[2].clamp(0.0, 1.0), p[3].clamp(0.0, 1.0)];
        }
    });
    out
}

fn matte(p: &[f32; 4], mask: u32, varies: bool) -> f32 {
    if mask == 0 {
        return if varies { p[3] } else { p[0] };
    }
    (0..4).filter(|i| mask & (1 << i) != 0).map(|i| p[i]).fold(0.0, f32::max)
}

/// Instantané de la vue (modes, réglages couleur, place des slots) : permet de rendre hors du fil de l'interface.
#[derive(Clone)]
pub struct Snap {
    /// conversion couleur de A et de B (None = slot absent)
    pub tr: [Option<Arc<ColorTransform>>; 2],
    /// correction couleur de A et de B (None = aucune)
    pub grade: [Option<Grade>; 2],
    pub mode: Mode,
    /// taille d'affichage de référence (A désanamorphosée) et place de B dedans
    pub base: (f32, f32),
    pub slot_b: [f32; 4],
    pub mask: u32,
    pub from_b: bool,
    pub tint: egui::Color32,
    pub wipe_pos: Option<[f32; 2]>,
    pub wipe_angle: f32,
    pub opacity: f32,
    pub ov_style: usize,
    pub diff_gain: f32,
}

impl Snap {
    /// Vue actuelle du lecteur, dans le mode demandé (A, B ou un mode de comparaison).
    pub fn from_app(app: &App, mode: Mode) -> Snap {
        let use_b = mode != Mode::A && app.b.is_some();
        let use_a = mode != Mode::B || app.a.is_some();
        Snap {
            tr: [
                app.a.as_ref().filter(|_| use_a).map(|c| c.transform.clone()),
                app.b.as_ref().filter(|_| use_b).map(|c| c.transform.clone()),
            ],
            grade: [app.grade_for(0), app.grade_for(1)],
            mode,
            base: app.base_size(),
            slot_b: app.slot_rect(1),
            mask: (0..4).filter(|i| app.cmp.matte_channels[*i]).fold(0u32, |m, i| m | (1 << i)),
            from_b: app.matte_from_b(),
            tint: app.cmp.tint,
            wipe_pos: app.cmp.wipe_pos,
            wipe_angle: app.cmp.wipe_angle,
            opacity: app.cmp.opacity,
            ov_style: app.cmp.ov_style,
            diff_gain: app.cmp.diff_gain,
        }
    }

    /// Taille de sortie « originale » : espace d'affichage (doublé en largeur en côte à côte).
    pub fn native_size(&self) -> (u32, u32) {
        let (w, h) = (self.base.0.round().max(1.0) as u32, self.base.1.round().max(1.0) as u32);
        if self.mode == Mode::B {
            ((self.slot_b[2].round().max(1.0)) as u32, (self.slot_b[3].round().max(1.0)) as u32)
        } else if self.mode == Mode::Side {
            (w * 2, h)
        } else {
            (w, h)
        }
    }

    /// Facteur image de référence -> sortie et décalage du panneau de chaque annotation (côte à côte : panneau A).
    pub fn shape_map(&self, out_w: u32, out_h: u32) -> (f32, f32, f32, f32) {
        let pw = if self.mode == Mode::Side { out_w as f32 / 2.0 } else { out_w as f32 };
        if self.mode == Mode::B {
            // B seule : l'image de référence est la place de B
            let k = pw / self.slot_b[2];
            return (
                k,
                out_h as f32 / self.slot_b[3],
                -self.slot_b[0] * k,
                -self.slot_b[1] * out_h as f32 / self.slot_b[3],
            );
        }
        (pw / self.base.0, out_h as f32 / self.base.1, 0.0, 0.0)
    }

    /// Rend la vue à la taille w×h (RGBA 8 bits opaque). `fa` / `fb` : images de A et de B pour cette frame.
    pub fn render(
        &self,
        fa: Option<&Frame>,
        fb: Option<&Frame>,
        out_w: u32,
        out_h: u32,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let fa = fa.filter(|_| self.tr[0].is_some());
        let fb = fb.filter(|_| self.tr[1].is_some());
        if fa.is_none() && fb.is_none() {
            return None;
        }
        let side = self.mode == Mode::Side;
        let (w, h) = (if side { (out_w / 2).max(1) } else { out_w.max(1) }, out_h.max(1));
        let n = (w * h) as usize;
        let (bw, bh) = self.base;
        let scale_rect =
            |r: [f32; 4]| [r[0] * w as f32 / bw, r[1] * h as f32 / bh, r[2] * w as f32 / bw, r[3] * h as f32 / bh];
        let full = [0.0, 0.0, w as f32, h as f32];
        let rb = if self.mode == Mode::B || fa.is_none() { full } else { scale_rect(self.slot_b) };
        let pa = fa.map(|fr| display_rgba(self.tr[0].as_ref().unwrap(), self.grade[0].as_ref(), fr, w, h, full));
        let pb = fb.map(|fr| display_rgba(self.tr[1].as_ref().unwrap(), self.grade[1].as_ref(), fr, w, h, rb));
        let black = [0f32, 0.0, 0.0, 1.0];
        let get = |v: &Option<Vec<[f32; 4]>>, i: usize| v.as_ref().map(|x| x[i]).unwrap_or(black);
        let mask = self.mask;
        let from_b = self.from_b;
        let varies = if from_b {
            fb.map(|f| f.alpha_varies).unwrap_or(false)
        } else {
            fa.map(|f| f.alpha_varies).unwrap_or(false)
        };
        let tint = [self.tint.r() as f32 / 255.0, self.tint.g() as f32 / 255.0, self.tint.b() as f32 / 255.0];
        let kx = w as f32 / bw;
        let wipe_c =
            self.wipe_pos.map(|p| [p[0] * kx, p[1] * h as f32 / bh]).unwrap_or([w as f32 / 2.0, h as f32 / 2.0]);
        let ang = self.wipe_angle.to_radians();
        let nrm = [-ang.sin(), ang.cos()];
        let mode = if pb.is_none() && self.mode != Mode::B {
            Mode::A
        } else if pa.is_none() && self.mode != Mode::Side {
            Mode::B
        } else {
            self.mode
        };
        let (opacity, ov_style, diff_gain) = (self.opacity, self.ov_style, self.diff_gain);
        let mut rgb = vec![0u8; n * 4];
        rgb.par_chunks_mut(4).enumerate().for_each(|(i, o)| {
            let x = (i as u32 % w) as f32 + 0.5;
            let y = (i as u32 / w) as f32 + 0.5;
            let c: [f32; 3] = match mode {
                Mode::A | Mode::Side => {
                    let p = get(&pa, i);
                    [p[0], p[1], p[2]]
                }
                Mode::B => {
                    let p = get(&pb, i);
                    [p[0], p[1], p[2]]
                }
                Mode::Wipe => {
                    let p = if (x - wipe_c[0]) * nrm[0] + (y - wipe_c[1]) * nrm[1] > 0.0 {
                        get(&pa, i)
                    } else {
                        get(&pb, i)
                    };
                    [p[0], p[1], p[2]]
                }
                Mode::Diff => {
                    let (p, q) = (get(&pa, i), get(&pb, i));
                    [0, 1, 2].map(|k| ((p[k] - q[k]).abs() * diff_gain).min(1.0))
                }
                Mode::Overlay => {
                    let (p, q) = (get(&pa, i), get(&pb, i));
                    if ov_style == 5 {
                        [0, 1, 2].map(|k| q[k] + (p[k] - q[k]) * opacity)
                    } else {
                        let (mc, plate) = if from_b { (q, p) } else { (p, q) };
                        let m = matte(&mc, mask, varies);
                        match ov_style {
                            4 => [m, m, m],
                            3 => {
                                let cell = ((x / 16.0).floor() as i64 + (y / 16.0).floor() as i64).rem_euclid(2);
                                let chk = if cell == 0 { 90.0 / 255.0 } else { 60.0 / 255.0 };
                                [0, 1, 2].map(|k| plate[k] * m + chk * (1.0 - m))
                            }
                            2 => [plate[0], plate[1], plate[2]],
                            _ => {
                                let al = opacity * m;
                                [0, 1, 2].map(|k| plate[k] * (1.0 - al) + tint[k] * al)
                            }
                        }
                    }
                }
            };
            for k in 0..3 {
                o[k] = (c[k] * 255.0).round() as u8;
            }
            o[3] = 255;
        });
        // contour du matte (styles « + contour » et « contour seul »)
        if mode == Mode::Overlay && (ov_style == 1 || ov_style == 2) {
            let src = if from_b { &pb } else { &pa };
            if let Some(src) = src {
                let hard: Vec<bool> = src.par_iter().map(|p| matte(p, mask, varies) > 0.5).collect();
                let col = if ov_style == 1 { [255u8, 255, 0] } else { [self.tint.r(), self.tint.g(), self.tint.b()] };
                let (wi, hi) = (w as i64, h as i64);
                let at = |x: i64, y: i64| x >= 0 && y >= 0 && x < wi && y < hi && hard[(y * wi + x) as usize];
                for y in 0..hi {
                    for x in 0..wi {
                        if at(x, y) && !(at(x + 1, y) && at(x - 1, y) && at(x, y + 1) && at(x, y - 1)) {
                            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                                let (xx, yy) = (x + dx, y + dy);
                                if xx < wi && yy < hi {
                                    let j = ((yy * wi + xx) * 4) as usize;
                                    rgb[j..j + 3].copy_from_slice(&col);
                                }
                            }
                        }
                    }
                }
            }
        }
        if !side {
            return Some((w, h, rgb));
        }
        // côte à côte : A à gauche, B à droite (même place que dans le viewer)
        let pb2: Vec<u8> = match &pb {
            Some(v) => v
                .iter()
                .flat_map(|p| {
                    [(p[0] * 255.0).round() as u8, (p[1] * 255.0).round() as u8, (p[2] * 255.0).round() as u8, 255]
                })
                .collect(),
            None => [0u8, 0, 0, 255].repeat(n),
        };
        let ow = w * 2;
        let mut out = vec![0u8; (ow * h * 4) as usize];
        for y in 0..h as usize {
            let row = &mut out[y * ow as usize * 4..(y + 1) * ow as usize * 4];
            row[..w as usize * 4].copy_from_slice(&rgb[y * w as usize * 4..(y + 1) * w as usize * 4]);
            row[w as usize * 4..].copy_from_slice(&pb2[y * w as usize * 4..(y + 1) * w as usize * 4]);
        }
        // fine séparation entre les deux images
        for y in 0..h as usize {
            for dx in [w as usize - 1, w as usize] {
                let j = (y * ow as usize + dx) * 4;
                out[j..j + 3].copy_from_slice(&[20, 20, 20]);
            }
        }
        Some((ow, h, out))
    }
}

/// Images de A et de B pour la frame `f` du lecteur (cache, sinon disque).
pub fn frames_at(app: &App, f: i64) -> (Option<Arc<Frame>>, Option<Arc<Frame>>) {
    let fa = app.a.as_ref().and_then(|a| load_frame(app, a, a.shared.map(f)));
    let fb = app.b.as_ref().and_then(|b| load_frame(app, b, b.shared.map(f + app.b_offset())));
    (fa, fb)
}

fn render(app: &App, f: i64) -> Option<(u32, u32, Vec<u8>)> {
    let snap = Snap::from_app(app, app.cmp.mode);
    let (fa, fb) = frames_at(app, f);
    let (w, h) = snap.native_size();
    snap.render(fa.as_deref(), fb.as_deref(), w, h)
}

/// Cartouche du n° de frame en haut à gauche (comme le viewer) : grand texte + compteur en dessous.
pub fn draw_frame_info(pix: &mut tiny_skia::Pixmap, font: &ab_glyph::FontVec, big: &str, small: &str) {
    let k = (pix.width() as f32 / 1600.0).max(0.6);
    let (x, y) = (10.0 * k, 10.0 * k);
    let (bs, ss) = (28.0 * k, 15.0 * k);
    let bw = text_width(font, big, bs) + 16.0 * k;
    let sw = text_width(font, small, ss) + 12.0 * k;
    fill_rect(pix, x, y, bw, bs * 1.35, [0, 0, 0, 170]);
    draw_text(pix, font, big, x + 8.0 * k, y + bs * 1.05, bs, [255, 255, 255]);
    let y2 = y + bs * 1.35 + 6.0 * k;
    fill_rect(pix, x, y2, sw, ss * 1.5, [0, 0, 0, 150]);
    draw_text(pix, font, small, x + 6.0 * k, y2 + ss * 1.15, ss, [255, 255, 255]);
}

fn text_width(font: &ab_glyph::FontVec, text: &str, size: f32) -> f32 {
    use ab_glyph::{Font, ScaleFont};
    let sf = font.as_scaled(size);
    text.chars().map(|c| sf.h_advance(sf.glyph_id(c))).sum()
}

fn fill_rect(pix: &mut tiny_skia::Pixmap, x: f32, y: f32, w: f32, h: f32, c: [u8; 4]) {
    if let Some(r) = tiny_skia::Rect::from_xywh(x, y, w, h) {
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(c[0], c[1], c[2], c[3]);
        pix.fill_rect(r, &paint, tiny_skia::Transform::identity(), None);
    }
}

/// Annotations d'une frame dessinées sur l'image de sortie (coordonnées de l'image de référence).
pub fn draw_annotations(
    pix: &mut tiny_skia::Pixmap,
    shapes: &[Shape],
    map: (f32, f32, f32, f32),
    font: Option<&ab_glyph::FontVec>,
) {
    let (kx, ky, ox, oy) = map;
    let moved: Vec<Shape> = shapes
        .iter()
        .map(|s| {
            let mut s = s.clone();
            s.pts = s.pts.iter().map(|p| [p[0] * kx + ox, p[1] * ky + oy]).collect();
            s
        })
        .collect();
    draw_shapes(pix, &moved, kx.max(0.25), font);
}

/// Copie la vue affichée (mode de comparaison, annotations, n° de frame) dans le presse-papiers.
pub fn copy_view(app: &mut App, ctx: &egui::Context) {
    let Some(_) = &app.a else { return };
    let f = app.play.frame;
    let snap = Snap::from_app(app, if app.b.is_some() && app.b_active() { app.cmp.mode } else { Mode::A });
    let (fa, fb) = frames_at(app, f);
    let (w, h) = snap.native_size();
    let Some((w, h, rgba)) = snap.render(fa.as_deref(), fb.as_deref(), w, h) else {
        app.warn(crate::i18n::tr("Image indisponible pour cette frame."));
        return;
    };
    let Some(mut pix) = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h).unwrap()) else { return };
    let fnt = font();
    if app.annot.show {
        if let Some(path) = app.notes_path() {
            let shapes = app.store.notes(&path).shapes(f).to_vec();
            draw_annotations(&mut pix, &shapes, snap.shape_map(w, h), fnt.as_ref());
        }
    }
    if let Some(fo) = &fnt {
        let (big, small) = app.frame_labels(f);
        draw_frame_info(&mut pix, fo, &big, &small);
    }
    let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], pix.data());
    ctx.copy_image(img);
    app.toast = Some((crate::tf!("Image copiée ({w} × {h})", "Image copied ({w} × {h})"), std::time::Instant::now()));
}

/// Police partagée (chargée une seule fois).
pub fn font_pub() -> Option<&'static ab_glyph::FontVec> {
    static F: std::sync::OnceLock<Option<ab_glyph::FontVec>> = std::sync::OnceLock::new();
    F.get_or_init(font).as_ref()
}

fn font() -> Option<ab_glyph::FontVec> {
    let cands = [
        "C:\\Windows\\Fonts\\segoeuib.ttf",
        "C:\\Windows\\Fonts\\arialbd.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
    ];
    for c in cands {
        if let Ok(b) = std::fs::read(c) {
            if let Ok(f) = ab_glyph::FontVec::try_from_vec(b) {
                return Some(f);
            }
        }
    }
    None
}

fn draw_text(
    pix: &mut tiny_skia::Pixmap,
    font: &ab_glyph::FontVec,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    col: [u8; 3],
) {
    use ab_glyph::{Font, ScaleFont};
    let sf = font.as_scaled(size);
    let (w, h) = (pix.width() as i32, pix.height() as i32);
    let data = pix.data_mut();
    let mut blend = |px: i32, py: i32, c: [u8; 3], a: f32| {
        if px < 0 || py < 0 || px >= w || py >= h || a <= 0.0 {
            return;
        }
        let i = ((py * w + px) * 4) as usize;
        for k in 0..3 {
            data[i + k] = (data[i + k] as f32 * (1.0 - a) + c[k] as f32 * a).round() as u8;
        }
    };
    let o = (size / 12.0).max(1.0).round() as i32;
    // contour noir puis texte
    for pass in 0..2 {
        let mut cx = x;
        let base = y - sf.descent();
        let mut prev = None;
        for ch in text.chars() {
            let id = sf.glyph_id(ch);
            if let Some(p) = prev {
                cx += sf.kern(p, id);
            }
            let g = id.with_scale_and_position(size, ab_glyph::point(cx, base));
            cx += sf.h_advance(id);
            prev = Some(id);
            if let Some(og) = font.outline_glyph(g) {
                let bb = og.px_bounds();
                og.draw(|gx, gy, cov| {
                    let px = bb.min.x as i32 + gx as i32;
                    let py = bb.min.y as i32 + gy as i32;
                    if pass == 0 {
                        for dy in -o..=o {
                            for dx in -o..=o {
                                blend(px + dx, py + dy, [0, 0, 0], cov * 0.78);
                            }
                        }
                    } else {
                        blend(px, py, col, cov);
                    }
                });
            }
        }
    }
}

fn draw_shapes(pix: &mut tiny_skia::Pixmap, shapes: &[Shape], k: f32, font: Option<&ab_glyph::FontVec>) {
    use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Stroke, Transform};
    for s in shapes {
        let c = parse_color(&s.color);
        let mut paint = Paint::default();
        paint.set_color_rgba8(c.r(), c.g(), c.b(), 255);
        paint.anti_alias = true;
        let w = s.width * k;
        let stroke = Stroke { width: w, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        let pts = &s.pts;
        let mut pb = PathBuilder::new();
        match s.kind.as_str() {
            "ellipse" | "rect" if pts.len() >= 2 => {
                let (a, b) = (pts[0], pts[pts.len() - 1]);
                let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
                let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
                if let Some(r) = tiny_skia::Rect::from_ltrb(x0, y0, x1.max(x0 + 0.1), y1.max(y0 + 0.1)) {
                    if s.kind == "rect" {
                        pb.push_rect(r);
                    } else {
                        pb.push_oval(r);
                    }
                }
            }
            "arrow" if pts.len() >= 2 => {
                let (a, b) = (pts[0], pts[pts.len() - 1]);
                pb.move_to(a[0], a[1]);
                pb.line_to(b[0], b[1]);
                let ang = (b[1] - a[1]).atan2(b[0] - a[0]);
                let l = (12.0 * k).max(w * 4.0);
                let mut hb = PathBuilder::new();
                hb.move_to(b[0], b[1]);
                hb.line_to(b[0] - l * (ang - 0.45).cos(), b[1] - l * (ang - 0.45).sin());
                hb.line_to(b[0] - l * (ang + 0.45).cos(), b[1] - l * (ang + 0.45).sin());
                hb.close();
                if let Some(hp) = hb.finish() {
                    pix.fill_path(&hp, &paint, FillRule::Winding, Transform::identity(), None);
                }
            }
            "free" if pts.len() >= 2 => {
                pb.move_to(pts[0][0], pts[0][1]);
                for q in &pts[1..] {
                    pb.line_to(q[0], q[1]);
                }
            }
            "text" if !pts.is_empty() => {
                if let Some(f) = font {
                    let size = (s.size.unwrap_or(22.0) * k).max(6.0);
                    draw_text(
                        pix,
                        f,
                        s.text.as_deref().unwrap_or(""),
                        pts[0][0],
                        pts[0][1],
                        size,
                        [c.r(), c.g(), c.b()],
                    );
                }
                continue;
            }
            _ => continue,
        }
        if let Some(path) = pb.finish() {
            pix.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
        }
    }
}

pub fn export_review(app: &mut App, dir: &Path) {
    let Some(a) = &app.a else {
        app.warn(crate::i18n::tr("Chargez d'abord une version."));
        return;
    };
    let v = a.version.clone();
    let path = v.path.clone();
    let out = dir.join(format!("review_{}", v.name));
    if let Err(e) = std::fs::create_dir_all(&out) {
        app.warn(crate::tf!("Impossible de créer\n{}\n{e}", "Cannot create\n{}\n{e}", out.display()));
        return;
    }
    let (frames, note, status) = {
        let n = app.store.notes(&path);
        (n.frames.clone(), n.note.clone(), n.status.clone())
    };
    let font = font();
    let mut saved = 0;
    let mut errors = vec![];
    for (f, shapes) in &frames {
        let Some((w, h, rgba)) = render(app, *f) else {
            errors.push(crate::tf!("{f} : image illisible", "{f}: unreadable image"));
            continue;
        };
        let Some(mut pix) = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h).unwrap()) else {
            continue;
        };
        draw_shapes(&mut pix, shapes, (w as f32 / 1600.0).max(1.0), font.as_ref());
        let p = out.join(format!("{}.{:04}.png", v.name, f));
        let img = image::RgbaImage::from_raw(w, h, pix.data().to_vec()).unwrap();
        match image::DynamicImage::ImageRgba8(img).to_rgb8().save(&p) {
            Ok(_) => saved += 1,
            Err(e) => errors.push(format!("{f} : {e}")),
        }
    }
    let a = app.a.as_ref().unwrap();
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
        lines.push(crate::tf!("Frames manquantes / vides : {}", "Missing / empty frames: {}", scanner::ranges(&bad)));
    }
    if let Some(b) = &app.b {
        if app.cmp.mode != Mode::A {
            lines.push(crate::tf!(
                "Comparée à : {} (mode {})",
                "Compared with: {} (mode {})",
                b.label(),
                app.cmp.mode.label()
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
    app.dialog = Some(crate::app::Dialog { title: APP_NAME.into(), body: msg });
}
