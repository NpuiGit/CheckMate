//! CPU rendering of the view (review export, copy, video export), with exactly the same
//! color conversion as the display, and annotations and frame number drawn on the output image.
//! Doesn't depend on the interface: the view to render is described by a `Snap`.

use crate::annotations::{parse_color, Shape};
use crate::color::{config, ColorTransform, Grade};
use crate::readers::Frame;
use rayon::prelude::*;
use std::sync::Arc;

/// Image converted for the display: float RGBA 0..1 (source alpha kept), resized to w×h,
/// placed in `rect` [x, y, width, height] (black around it).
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
            let d = if fr.baked {
                // 8-bit cache: already converted; levels and curves still apply (displayed values)
                grade.map(|g| g.tone.apply([p[0], p[1], p[2]])).unwrap_or([p[0], p[1], p[2]])
            } else {
                cfg.apply_graded(t, [p[0], p[1], p[2]], grade)
            };
            *o = [d[0].clamp(0.0, 1.0), d[1].clamp(0.0, 1.0), d[2].clamp(0.0, 1.0), p[3].clamp(0.0, 1.0)];
        }
    });
    out
}

/// Display mode: a single source or an A / B comparison.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    A,
    B,
    Side,
    Wipe,
    Diff,
    Overlay,
}
pub const MODES: [(Mode, &str, &str); 6] = [
    (Mode::A, "A", "A seul"),
    (Mode::B, "B", "B seul"),
    (Mode::Side, "side", "Côte à côte"),
    (Mode::Wipe, "wipe", "Split (ligne pivotable)"),
    (Mode::Diff, "diff", "Différence"),
    (Mode::Overlay, "overlay", "Superposition"),
];
impl Mode {
    pub fn key(self) -> &'static str {
        MODES.iter().find(|m| m.0 == self).map(|m| m.1).unwrap_or("A")
    }
    pub fn from_key(k: &str) -> Mode {
        MODES.iter().find(|m| m.1 == k).map(|m| m.0).unwrap_or(Mode::A)
    }
    pub fn label(self) -> &'static str {
        MODES.iter().find(|m| m.0 == self).map(|m| crate::i18n::tr(m.2)).unwrap_or("")
    }
}

fn matte(p: &[f32; 4], mask: u32, varies: bool) -> f32 {
    if mask == 0 {
        return if varies { p[3] } else { p[0] };
    }
    (0..4).filter(|i| mask & (1 << i) != 0).map(|i| p[i]).fold(0.0, f32::max)
}

/// Snapshot of the view (modes, color settings, slot placement): allows rendering off the interface thread.
#[derive(Clone, Debug)]
pub struct Snap {
    /// color conversion of A and B (None = slot absent)
    pub tr: [Option<Arc<ColorTransform>>; 2],
    /// color correction of A and B (None = none)
    pub grade: [Option<Grade>; 2],
    pub mode: Mode,
    /// reference display size (A desqueezed) and B's place within it
    pub base: (f32, f32),
    pub slot_b: [f32; 4],
    pub mask: u32,
    pub from_b: bool,
    /// matte color (r, g, b)
    pub tint: [u8; 3],
    pub wipe_pos: Option<[f32; 2]>,
    pub wipe_angle: f32,
    pub opacity: f32,
    pub ov_style: usize,
    pub diff_gain: f32,
    /// crop mask to burn in: frame [x, y, w, h] in the reference display space, opacity 0..1 and color
    /// (None = no mask; never side by side)
    pub crop: Option<([f32; 4], f32, [u8; 3])>,
    /// part of the reference display space the output shows [x, y, w, h] (export cropped to the crop mask's
    /// frame); None = the whole view. Never side by side.
    pub window: Option<[f32; 4]>,
}

impl Snap {
    /// "Original" output size: display space (doubled in width in side by side).
    pub fn native_size(&self) -> (u32, u32) {
        let (w, h) = (self.base.0.round().max(1.0) as u32, self.base.1.round().max(1.0) as u32);
        if let Some(r) = self.window() {
            (r[2].round().max(1.0) as u32, r[3].round().max(1.0) as u32)
        } else if self.mode == Mode::B {
            ((self.slot_b[2].round().max(1.0)) as u32, (self.slot_b[3].round().max(1.0)) as u32)
        } else if self.mode == Mode::Side {
            (w * 2, h)
        } else {
            (w, h)
        }
    }

    /// Window shown by the output, when cropped (never side by side).
    fn window(&self) -> Option<[f32; 4]> {
        self.window.filter(|r| self.mode != Mode::Side && r[2] > 0.0 && r[3] > 0.0)
    }

    /// Part of the reference space the output covers: the crop window, B's place for B alone, else everything.
    fn region(&self, b_alone: bool) -> [f32; 4] {
        match self.window() {
            Some(r) => r,
            None if b_alone => self.slot_b,
            None => [0.0, 0.0, self.base.0, self.base.1],
        }
    }

    /// Reference image -> output factor and offset of the annotations, once per panel: side by side, A's
    /// half then B's half, each with the shapes drawn on it (`Shape::side`), like in the viewer.
    pub fn shape_maps(&self, out_w: u32, out_h: u32) -> Vec<(f32, f32, f32, f32)> {
        let m = self.shape_map(out_w, out_h);
        if self.mode == Mode::Side {
            vec![m, (m.0, m.1, m.2 + out_w as f32 / 2.0, m.3)]
        } else {
            vec![m]
        }
    }

    /// Reference image -> output factor and offset of the annotations (side by side: A panel).
    fn shape_map(&self, out_w: u32, out_h: u32) -> (f32, f32, f32, f32) {
        let pw = if self.mode == Mode::Side { out_w as f32 / 2.0 } else { out_w as f32 };
        // B alone: the reference image is B's place; cropped: the window
        let o = self.region(self.mode == Mode::B);
        let (kx, ky) = (pw / o[2].max(1e-3), out_h as f32 / o[3].max(1e-3));
        (kx, ky, -o[0] * kx, -o[1] * ky)
    }

    /// Renders the view at w×h (opaque 8-bit RGBA). `fa` / `fb`: A and B images for this frame.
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
        // reference space -> output pixels (B alone fills the output: its place in the reference)
        let b_alone = self.mode == Mode::B || fa.is_none();
        let o = if side { [0.0, 0.0, bw, bh] } else { self.region(b_alone) };
        let (kx, ky) = (w as f32 / o[2].max(1e-3), h as f32 / o[3].max(1e-3));
        let to_out = |r: [f32; 4]| [(r[0] - o[0]) * kx, (r[1] - o[1]) * ky, r[2] * kx, r[3] * ky];
        let full = to_out([0.0, 0.0, bw, bh]);
        let rb = if side && b_alone { [0.0, 0.0, w as f32, h as f32] } else { to_out(self.slot_b) };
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
        let tint = self.tint.map(|v| v as f32 / 255.0);
        let wipe_c = self
            .wipe_pos
            .map(|p| [(p[0] - o[0]) * kx, (p[1] - o[1]) * ky])
            .unwrap_or([(bw / 2.0 - o[0]) * kx, (bh / 2.0 - o[1]) * ky]);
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
        // matte outline ("+ outline" and "outline only" styles)
        if mode == Mode::Overlay && (ov_style == 1 || ov_style == 2) {
            let src = if from_b { &pb } else { &pa };
            if let Some(src) = src {
                let hard: Vec<bool> = src.par_iter().map(|p| matte(p, mask, varies) > 0.5).collect();
                let col = if ov_style == 1 { [255u8, 255, 0] } else { self.tint };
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
            if let Some((r, op, col)) = self.crop {
                burn_crop(&mut rgb, w, h, to_out(r), op, col);
            }
            return Some((w, h, rgb));
        }
        // side by side: A on the left, B on the right (same place as in the viewer)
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
        // thin separator between the two images
        for y in 0..h as usize {
            for dx in [w as usize - 1, w as usize] {
                let j = (y * ow as usize + dx) * 4;
                out[j..j + 3].copy_from_slice(&[20, 20, 20]);
            }
        }
        Some((ow, h, out))
    }
}

/// Covers what lies outside the crop frame `r` ([x, y, w, h] in output pixels) with `color` at `opacity`, with a thin
/// light line around the frame (visible even at 0 %). The inside is left untouched.
pub fn burn_crop(rgba: &mut [u8], w: u32, h: u32, r: [f32; 4], opacity: f32, color: [u8; 3]) {
    let (x0, y0, x1, y1) = (r[0], r[1], r[0] + r[2], r[1] + r[3]);
    let op = opacity.clamp(0.0, 1.0);
    let keep = 1.0 - op;
    // line width: 1 px in HD, 2 in 4K
    let lw = (w.max(h) as f32 / 1920.0).round().max(1.0);
    rgba.par_chunks_mut(4).enumerate().for_each(|(i, o)| {
        let x = (i as u32 % w) as f32 + 0.5;
        let y = (i as u32 / w) as f32 + 0.5;
        if x >= x0 && x < x1 && y >= y0 && y < y1 {
            return;
        }
        let near = x >= x0 - lw && x < x1 + lw && y >= y0 - lw && y < y1 + lw;
        for (c, m) in o.iter_mut().take(3).zip(color) {
            let v = *c as f32 * keep + m as f32 * op;
            // line: 60 % white over the darkened pixel
            *c = if near { (v * 0.4 + 255.0 * 0.6).round() as u8 } else { v.round() as u8 };
        }
    });
}

/// Frame number label at the top left (like the viewer): large text + counter below.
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

/// Annotations of a frame drawn on the output image (reference image coordinates).
/// `maps`: one (factor x, factor y, offset x, offset y) per panel (`Snap::shape_maps`); panel `i` gets the
/// shapes whose `side` is `i`. `k`: line width scale (None = the x factor).
pub fn draw_annotations(
    pix: &mut tiny_skia::Pixmap,
    shapes: &[Shape],
    maps: &[(f32, f32, f32, f32)],
    k: Option<f32>,
    font: Option<&ab_glyph::FontVec>,
) {
    for (i, &(kx, ky, ox, oy)) in maps.iter().enumerate() {
        let moved: Vec<Shape> = shapes
            .iter()
            .filter(|s| s.side as usize == i)
            .map(|s| {
                let mut s = s.clone();
                s.pts = s.pts.iter().map(|p| [p[0] * kx + ox, p[1] * ky + oy]).collect();
                s
            })
            .collect();
        draw_shapes(pix, &moved, k.unwrap_or(kx).max(0.25), font);
    }
}

/// Shared font (loaded only once).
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
    // black outline then text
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

pub fn draw_shapes(pix: &mut tiny_skia::Pixmap, shapes: &[Shape], k: f32, font: Option<&ab_glyph::FontVec>) {
    use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Stroke, Transform};
    for s in shapes {
        let c = parse_color(&s.color);
        let mut paint = Paint::default();
        paint.set_color_rgba8(c[0], c[1], c[2], 255);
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
                    draw_text(pix, f, s.text.as_deref().unwrap_or(""), pts[0][0], pts[0][1], size, c);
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

#[cfg(test)]
mod annot_tests {
    use super::*;

    fn rect(side: u8) -> Shape {
        Shape {
            kind: "rect".into(),
            pts: vec![[10.0, 10.0], [40.0, 40.0]],
            color: "#ff0000".into(),
            width: 4.0,
            text: None,
            size: None,
            side,
        }
    }
    /// Red pixels in the left / right half of a 200×60 image.
    fn halves(shapes: &[Shape], maps: &[(f32, f32, f32, f32)]) -> (bool, bool) {
        let mut pix = tiny_skia::Pixmap::new(200, 60).unwrap();
        draw_annotations(&mut pix, shapes, maps, None, None);
        let red = |x0: u32, x1: u32| (0..60).any(|y| (x0..x1).any(|x| pix.pixel(x, y).unwrap().red() > 100));
        (red(0, 100), red(100, 200))
    }

    /// Side by side: a shape drawn on a half is burnt on that half only, never mirrored.
    #[test]
    fn side_by_side_shapes_stay_on_their_half() {
        let side = [(1.0, 1.0, 0.0, 0.0), (1.0, 1.0, 100.0, 0.0)];
        assert_eq!(halves(&[rect(0)], &side), (true, false));
        assert_eq!(halves(&[rect(1)], &side), (false, true));
        assert_eq!(halves(&[rect(0), rect(1)], &side), (true, true));
        // one panel (A, B, split…): only the A shapes
        assert_eq!(halves(&[rect(1)], &side[..1]), (false, false));
    }
}

#[cfg(test)]
mod crop_tests {
    use super::*;
    use crate::readers::Pixels;

    /// 8-bit (already converted) frame whose red is the column and green the row.
    fn ramp(w: u32, h: u32) -> Frame {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                v.extend([x as u8, y as u8, 0, 255]);
            }
        }
        Frame { w, h, pixels: Pixels::U8(v), alpha_varies: false, baked: true }
    }

    fn snap(mode: Mode, window: Option<[f32; 4]>) -> Snap {
        let t = config().transform("ACEScg", "sRGB - Display", "Un-tone-mapped");
        Snap {
            tr: [Some(t.clone()), Some(t)],
            grade: [None, None],
            mode,
            base: (200.0, 100.0),
            slot_b: [0.0, 0.0, 200.0, 100.0],
            mask: 0,
            from_b: false,
            tint: [0, 0, 0],
            wipe_pos: None,
            wipe_angle: 0.0,
            opacity: 1.0,
            ov_style: 0,
            diff_gain: 1.0,
            crop: None,
            window,
        }
    }

    #[test]
    fn window_renders_only_the_frame_at_its_native_size() {
        let fr = ramp(200, 100);
        // 1:2 frame at x 120..170, y 0..100
        let s = snap(Mode::A, Some([120.0, 0.0, 50.0, 100.0]));
        assert_eq!(s.native_size(), (50, 100));
        let (w, h, px) = s.render(Some(&fr), None, 50, 100).unwrap();
        assert_eq!((w, h), (50, 100));
        let at = |x: u32, y: u32| [px[((y * w + x) * 4) as usize], px[((y * w + x) * 4 + 1) as usize]];
        assert_eq!(at(0, 0), [120, 0], "top-left = frame corner");
        assert_eq!(at(49, 99), [169, 99]);
        // B alone and the split see the same window
        let (_, _, pb) = snap(Mode::B, Some([120.0, 0.0, 50.0, 100.0])).render(None, Some(&fr), 50, 100).unwrap();
        assert_eq!(pb[0], 120);
        // annotations follow: reference (120, 0) lands on the output's corner
        let m = s.shape_map(50, 100);
        assert!((120.0 * m.0 + m.2).abs() < 1e-3 && (m.1 - 1.0).abs() < 1e-3);
        // side by side ignores the window
        assert_eq!(snap(Mode::Side, Some([120.0, 0.0, 50.0, 100.0])).native_size(), (400, 100));
        assert_eq!(snap(Mode::A, None).native_size(), (200, 100));
    }

    #[test]
    fn crop_darkens_outside_only() {
        let (w, h) = (100u32, 50u32);
        let mut px = [200u8, 200, 200, 255].repeat((w * h) as usize);
        // 1:1 frame, centered: x 25..75
        burn_crop(&mut px, w, h, [25.0, 0.0, 50.0, 50.0], 0.5, [0, 0, 0]);
        let at = |x: u32, y: u32| px[((y * w + x) * 4) as usize];
        assert_eq!(at(50, 25), 200, "inside untouched");
        assert_eq!(at(26, 10), 200, "inside edge untouched");
        assert_eq!(at(5, 25), 100, "outside darkened by half");
        assert!(at(24, 25) > 100, "line just outside the frame");
        // opacity 1: black outside
        let mut px = [200u8, 200, 200, 255].repeat((w * h) as usize);
        burn_crop(&mut px, w, h, [25.0, 0.0, 50.0, 50.0], 1.0, [0, 0, 0]);
        assert_eq!(px[((25 * w + 90) * 4) as usize], 0);
        assert_eq!(px[((25 * w + 90) * 4 + 3) as usize], 255, "alpha kept");
        // colored mask: blend toward the color
        let mut px = [200u8, 200, 200, 255].repeat((w * h) as usize);
        burn_crop(&mut px, w, h, [25.0, 0.0, 50.0, 50.0], 0.5, [0, 0, 255]);
        let j = ((25 * w + 5) * 4) as usize;
        assert_eq!(&px[j..j + 3], &[100, 100, 228]);
    }
}
