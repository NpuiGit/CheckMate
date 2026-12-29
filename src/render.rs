//! CPU rendering of the view (review export, copy, video export), with exactly the same
//! color conversion as the display, and annotations and frame number drawn on the output image.
//! Doesn't depend on the interface: the view to render is described by a `Snap`.

use crate::annotations::{parse_color, Shape};
use crate::color::{Baker, ColorTransform, Grade};
use crate::readers::{Frame, Pixels};
use crate::tone::Tone;
use rayon::prelude::*;
use std::sync::Arc;

/// Component of a rendered image: 8 bits (copy, review, H.264) or 16 bits (ProRes).
pub trait Depth: bytemuck::Pod + Send + Sync {
    const WHITE: Self;
    /// from 0..1 (clamped, NaN = 0)
    fn quant(v: f32) -> Self;
    fn from8(v: u8) -> Self;
    fn to8(self) -> u8;
    /// back to 0..255
    fn value(self) -> f32;
}
impl Depth for u8 {
    const WHITE: u8 = u8::MAX;
    #[inline]
    fn quant(v: f32) -> u8 {
        (v * 255.0 + 0.5) as u8
    }
    fn from8(v: u8) -> u8 {
        v
    }
    fn to8(self) -> u8 {
        self
    }
    fn value(self) -> f32 {
        self as f32
    }
}
impl Depth for u16 {
    const WHITE: u16 = u16::MAX;
    #[inline]
    fn quant(v: f32) -> u16 {
        (v * 65535.0 + 0.5) as u16
    }
    fn from8(v: u8) -> u16 {
        v as u16 * 257
    }
    fn to8(self) -> u8 {
        ((self as u32 * 255 + 32767) / 65535) as u8
    }
    fn value(self) -> f32 {
        self as f32 / 257.0
    }
}

/// Column or row of the source shown by none of its pixels (black around the image).
const NONE: u32 = u32::MAX;

/// Source pixel (nearest) under each of the `g` steps that split `n` output pixels, for `size` source pixels
/// placed at `start`, `len` wide, on the output.
fn source_map(g: u32, n: u32, start: f32, len: f32, size: u32) -> Vec<u32> {
    let (k, start, len) = (n as f64 / g as f64, start as f64, len as f64);
    (0..g)
        .map(|i| {
            let u = ((i as f64 + 0.5) * k - start) / len;
            if (0.0..1.0).contains(&u) {
                ((u * size as f64) as u32).min(size - 1)
            } else {
                NONE
            }
        })
        .collect()
}

/// One axis of the output: `n` pixels, each the average of the steps it covers on a grid of `g` >= `n` steps.
struct Axis {
    g: u32,
    n: u32,
}

impl Axis {
    /// `density`: source pixels per output pixel; `cap`: most steps per output pixel.
    fn new(n: u32, density: f32, cap: f32) -> Axis {
        let d = density.min(cap);
        // enlarged or same size: one source pixel per output pixel
        Axis { g: if d > 1.001 { (n as f32 * d).round() as u32 } else { n }, n }
    }
    /// Steps covered by output pixel `i` and the weight of each (their sum is 1).
    fn steps(&self, i: u32) -> impl Iterator<Item = (u32, f32)> {
        let r = self.g as f64 / self.n as f64;
        let (a, b) = (i as f64 * r, (i + 1) as f64 * r);
        (a as u32..(b.ceil() as u32).min(self.g)).filter_map(move |s| {
            let w = (b.min(s as f64 + 1.0) - a.max(s as f64)) / r;
            (w > 1e-6).then_some((s, w as f32))
        })
    }
}

/// Image of a slot, ready to be converted for the display row by row.
struct Layer<'a> {
    fr: &'a Frame,
    baker: Arc<Baker>,
    /// the correction's sliders, when they do something
    sliders: Option<&'a Grade>,
    tone: Option<&'a Tone>,
    /// 8-bit source: value of each code after the input curve
    codes: Vec<f32>,
    /// source column / row under each step of the grid
    cols: Vec<u32>,
    rows: Vec<u32>,
}

impl<'a> Layer<'a> {
    /// `rect`: place [x, y, width, height] of the image on the output.
    fn new(
        t: &Arc<ColorTransform>,
        grade: Option<&'a Grade>,
        fr: &'a Frame,
        ax: &Axis,
        ay: &Axis,
        rect: [f32; 4],
    ) -> Self {
        let baker = Baker::get(t);
        let codes = if matches!(fr.pixels, Pixels::U8(_)) {
            (0..256).map(|v| v as f32 / 255.0).map(|v| if fr.baked { v } else { baker.input(v) }).collect()
        } else {
            vec![]
        };
        Layer {
            fr,
            baker,
            sliders: grade.filter(|g| !g.sliders_identity()),
            tone: grade.map(|g| &g.tone).filter(|t| !t.is_identity()),
            codes,
            cols: source_map(ax.g, ax.n, rect[0], rect[2], fr.w),
            rows: source_map(ay.g, ay.n, rect[1], rect[3], fr.h),
        }
    }

    /// Row `gy` of the grid converted for the display, 0..1 (black outside the image).
    fn color_row(&self, gy: usize, out: &mut [[f32; 3]]) {
        let y = self.rows[gy];
        if y == NONE {
            out.fill([0.0; 3]);
            return;
        }
        let row = (y * self.fr.w) as usize;
        match &self.fr.pixels {
            Pixels::F16(v) => {
                let v = &v[row * 4..];
                self.fill(out, |x| self.baker.linear([v[x * 4], v[x * 4 + 1], v[x * 4 + 2]]))
            }
            Pixels::Rgb16(v) => {
                let v = &v[row * 3..];
                self.fill(out, |x| self.baker.linear([v[x * 3], v[x * 3 + 1], v[x * 3 + 2]]))
            }
            Pixels::U8(v) => {
                let v = &v[row * 4..];
                self.fill(out, |x| [0, 1, 2].map(|k| self.codes[v[x * 4 + k] as usize]))
            }
            Pixels::Yuv(yuv) => {
                let v = yuv.row(self.fr.w, self.fr.h, y);
                self.fill(out, |x| v[x].map(|v| self.baker.input(v)))
            }
        }
    }

    /// `src`: value of a source column, after the input curve.
    #[inline]
    fn fill(&self, out: &mut [[f32; 3]], src: impl Fn(usize) -> [f32; 3]) {
        // a source pixel can be read several times in a row
        let mut last = (NONE, [0f32; 3]);
        for (o, &x) in out.iter_mut().zip(&self.cols) {
            if x != last.0 {
                last = (x, if x == NONE { [0.0; 3] } else { self.convert(src(x as usize)) });
            }
            *o = last.1;
        }
    }

    #[inline]
    fn convert(&self, v: [f32; 3]) -> [f32; 3] {
        // 8-bit cache: already converted; levels and curves still apply (displayed values)
        let d = if self.fr.baked { v } else { self.baker.display(self.sliders.map(|g| g.apply(v)).unwrap_or(v)) };
        let d = self.tone.map(|t| t.apply(d)).unwrap_or(d);
        // NaN = 0
        #[allow(clippy::manual_clamp)]
        d.map(|v| v.max(0.0).min(1.0))
    }

    /// Matte of row `gy`, 0..1: like in the viewer, the file's own values (a roto is data, not a color).
    fn matte_row(&self, gy: usize, mask: u32, varies: bool, out: &mut [f32]) {
        let y = self.rows[gy];
        for (o, &x) in out.iter_mut().zip(&self.cols) {
            #[allow(clippy::manual_clamp)]
            let raw = |x| self.fr.pixel(x, y).map(|v| v.max(0.0).min(1.0));
            *o = if x == NONE || y == NONE { 0.0 } else { matte(&raw(x), mask, varies) };
        }
    }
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
        self.render_as(fa, fb, out_w, out_h, FULL)
    }

    /// Same, in 8 or 16 bits per component. When the output is smaller than the images, each of its pixels averages
    /// the displayed pixels it covers (like the zoomed out viewer), `cap` × `cap` samples at most.
    pub fn render_as<T: Depth>(
        &self,
        fa: Option<&Frame>,
        fb: Option<&Frame>,
        out_w: u32,
        out_h: u32,
        cap: f32,
    ) -> Option<(u32, u32, Vec<T>)> {
        let fa = fa.filter(|_| self.tr[0].is_some());
        let fb = fb.filter(|_| self.tr[1].is_some());
        if fa.is_none() && fb.is_none() {
            return None;
        }
        let side = self.mode == Mode::Side;
        let (w, h) = (if side { (out_w / 2).max(1) } else { out_w.max(1) }, out_h.max(1));
        let (bw, bh) = self.base;
        // reference space -> output pixels (B alone fills the output: its place in the reference)
        let b_alone = self.mode == Mode::B || fa.is_none();
        let o = if side { [0.0, 0.0, bw, bh] } else { self.region(b_alone) };
        let (kx, ky) = (w as f32 / o[2].max(1e-3), h as f32 / o[3].max(1e-3));
        let to_out = |r: [f32; 4]| [(r[0] - o[0]) * kx, (r[1] - o[1]) * ky, r[2] * kx, r[3] * ky];
        let rects = [
            to_out([0.0, 0.0, bw, bh]),
            if side && b_alone { [0.0, 0.0, w as f32, h as f32] } else { to_out(self.slot_b) },
        ];
        // what each panel shows (side by side: A on the left, B on the right, same place as in the viewer)
        let panels = match self.mode {
            Mode::Side => vec![Mode::A, Mode::B],
            Mode::B => vec![Mode::B],
            _ if fb.is_none() => vec![Mode::A],
            _ if fa.is_none() => vec![Mode::B],
            m => vec![m],
        };
        // grid the images are sampled on: as fine as the finest of them when the output is smaller
        let used = [fa.filter(|_| panels != [Mode::B]), fb.filter(|_| panels != [Mode::A])];
        let density = |axis: usize| {
            let one = |i: usize| {
                let size = |f: &Frame| if axis == 0 { f.w } else { f.h } as f32;
                used[i].map(|f| size(f) / rects[i][2 + axis].max(1e-3)).unwrap_or(0.0)
            };
            one(0).max(one(1))
        };
        let (ax, ay) = (Axis::new(w, density(0), cap), Axis::new(h, density(1), cap));
        let layer = |i: usize| {
            let t = self.tr[i].as_ref()?;
            Some(Layer::new(t, self.grade[i].as_ref(), used[i]?, &ax, &ay, rects[i]))
        };
        let view = View {
            snap: self,
            layers: [layer(0), layer(1)],
            varies: if self.from_b { fb } else { fa }.map(|f| f.alpha_varies).unwrap_or(false),
            wipe_c: match self.wipe_pos {
                Some(p) => [(p[0] - o[0]) * kx, (p[1] - o[1]) * ky],
                None => [(bw / 2.0 - o[0]) * kx, (bh / 2.0 - o[1]) * ky],
            },
            // enlarged or same size: nothing to average
            spans: (ax.g != ax.n || ay.g != ay.n).then(|| (0..ax.n).map(|x| ax.steps(x).collect()).collect()),
            ax,
            ay,
        };
        let ow = w * panels.len() as u32;
        let mut out = vec![T::zeroed(); (ow * h * 4) as usize];
        let row = ow as usize * 4;
        const ROWS: usize = 8;
        out.par_chunks_mut(row * ROWS).enumerate().for_each(|(i, rows)| {
            for (p, mode) in panels.iter().enumerate() {
                view.rows(*mode, (i * ROWS) as u32, rows, row, p * w as usize * 4);
            }
        });
        // matte outline ("+ outline" and "outline only" styles)
        if panels == [Mode::Overlay] && (self.ov_style == 1 || self.ov_style == 2) {
            draw_outline(&mut out, w, h, if self.ov_style == 1 { [255, 255, 0] } else { self.tint });
        }
        if side {
            // thin separator between the two images
            for y in 0..h as usize {
                for dx in [w as usize - 1, w as usize] {
                    let j = (y * ow as usize + dx) * 4;
                    out[j..j + 3].fill(T::from8(20));
                }
            }
        } else if let Some((r, op, col)) = self.crop {
            burn_crop(&mut out, w, h, to_out(r), op, col);
        }
        Some((ow, h, out))
    }
}

/// Most samples per side averaged in an output pixel: every pixel of the source down to an eighth of its size.
pub const FULL: f32 = 8.0;

/// A view being rendered.
struct View<'a> {
    snap: &'a Snap,
    layers: [Option<Layer<'a>>; 2],
    /// the alpha of the image that carries the matte varies
    varies: bool,
    /// wipe center, in output pixels
    wipe_c: [f32; 2],
    ax: Axis,
    ay: Axis,
    /// output smaller than the images: grid steps averaged in each output column, with their weights
    spans: Option<Vec<Vec<(u32, f32)>>>,
}

/// Rows of the grid being computed.
#[derive(Default)]
struct Scratch {
    a: Vec<[f32; 3]>,
    b: Vec<[f32; 3]>,
    matte: Vec<f32>,
    row: Vec<[f32; 4]>,
}

impl View<'_> {
    /// Renders output rows from `y0` on into `out` (rows of `stride` components, written from `at`).
    fn rows<T: Depth>(&self, mode: Mode, y0: u32, out: &mut [T], stride: usize, at: usize) {
        let w = self.ax.n as usize;
        let mut tmp = Scratch::default();
        let n = out.len() / stride;
        let mut put = |y: usize, row: &[[f32; 4]]| {
            let o = &mut out[y * stride + at..][..w * 4];
            for (o, c) in o.as_chunks_mut::<4>().0.iter_mut().zip(row) {
                *o = c.map(T::quant);
            }
        };
        let Some(spans) = &self.spans else {
            for y in 0..n {
                self.shade(mode, y0 + y as u32, &mut tmp);
                put(y, &tmp.row);
            }
            return;
        };
        // average of the covered pixels, horizontally then vertically
        // last grid row, already reduced in width: two output rows can share it
        let (mut have, mut thin) = (NONE, vec![[0f32; 4]; w]);
        for y in 0..n {
            let mut acc = vec![[0f32; 4]; w];
            for (gy, wy) in self.ay.steps(y0 + y as u32) {
                if gy != have {
                    self.shade(mode, gy, &mut tmp);
                    for (t, span) in thin.iter_mut().zip(spans) {
                        *t = [0.0; 4];
                        for (gx, wx) in span {
                            let c = &tmp.row[*gx as usize];
                            for k in 0..4 {
                                t[k] += c[k] * wx;
                            }
                        }
                    }
                    have = gy;
                }
                for (a, t) in acc.iter_mut().zip(&thin) {
                    for k in 0..4 {
                        a[k] += t[k] * wy;
                    }
                }
            }
            put(y, &acc);
        }
    }

    /// Row `gy` of the grid into `tmp.row`: displayed color 0..1, then the matte (styles with an outline) or 1.
    fn shade(&self, mode: Mode, gy: u32, tmp: &mut Scratch) {
        let s = self.snap;
        let n = self.ax.g as usize;
        let color = |i: usize, out: &mut Vec<[f32; 3]>| {
            out.resize(n, [0.0; 3]);
            match &self.layers[i] {
                Some(l) => l.color_row(gy as usize, out),
                None => out.fill([0.0; 3]),
            }
        };
        let Scratch { a, b, matte, row } = tmp;
        row.clear();
        // center of a step, in output pixels
        let (kx, y) = (self.ax.n as f32 / self.ax.g as f32, (gy as f32 + 0.5) * self.ay.n as f32 / self.ay.g as f32);
        let x_of = |i: usize| (i as f32 + 0.5) * kx;
        let opaque = |c: [f32; 3]| [c[0], c[1], c[2], 1.0];
        match mode {
            Mode::A | Mode::Side => {
                color(0, a);
                row.extend(a.iter().map(|c| opaque(*c)));
            }
            Mode::B => {
                color(1, b);
                row.extend(b.iter().map(|c| opaque(*c)));
            }
            Mode::Wipe => {
                color(0, a);
                color(1, b);
                let ang = s.wipe_angle.to_radians();
                let nrm = [-ang.sin(), ang.cos()];
                let dy = (y - self.wipe_c[1]) * nrm[1];
                row.extend(
                    a.iter().zip(b.iter()).enumerate().map(|(i, (a, b))| {
                        opaque(if (x_of(i) - self.wipe_c[0]) * nrm[0] + dy > 0.0 { *a } else { *b })
                    }),
                );
            }
            Mode::Diff => {
                color(0, a);
                color(1, b);
                let diff = |p: &[f32; 3], q: &[f32; 3], k: usize| ((p[k] - q[k]).abs() * s.diff_gain).min(1.0);
                row.extend(a.iter().zip(b.iter()).map(|(p, q)| opaque([0, 1, 2].map(|k| diff(p, q, k)))));
            }
            Mode::Overlay if s.ov_style == 5 => {
                color(0, a);
                color(1, b);
                let mix = |p: &[f32; 3], q: &[f32; 3], k: usize| q[k] + (p[k] - q[k]) * s.opacity;
                row.extend(a.iter().zip(b.iter()).map(|(p, q)| opaque([0, 1, 2].map(|k| mix(p, q, k)))));
            }
            Mode::Overlay => {
                matte.resize(n, 0.0);
                match &self.layers[s.from_b as usize] {
                    Some(l) => l.matte_row(gy as usize, s.mask, self.varies, matte),
                    None => matte.fill(0.0),
                }
                if s.ov_style == 4 {
                    row.extend(matte.iter().map(|m| [*m, *m, *m, 1.0]));
                    return;
                }
                color(!s.from_b as usize, a);
                let tint = s.tint.map(|v| v as f32 / 255.0);
                row.extend(a.iter().zip(matte.iter()).enumerate().map(|(i, (p, m))| match s.ov_style {
                    3 => {
                        let cell = ((x_of(i) / 16.0).floor() as i64 + (y / 16.0).floor() as i64).rem_euclid(2);
                        let chk = if cell == 0 { 90.0 / 255.0 } else { 60.0 / 255.0 };
                        opaque(p.map(|v| v * m + chk * (1.0 - m)))
                    }
                    2 => [p[0], p[1], p[2], *m],
                    st => {
                        let al = s.opacity * m;
                        let c = |k: usize| p[k] * (1.0 - al) + tint[k] * al;
                        [c(0), c(1), c(2), if st == 1 { *m } else { 1.0 }]
                    }
                }));
            }
        }
    }
}

/// 2 px outline of the matte, on its inner edge. The alpha of `out` carries the matte, and is opaque afterwards.
fn draw_outline<T: Depth>(out: &mut [T], w: u32, h: u32, color: [u8; 3]) {
    let hard: Vec<bool> = out
        .par_chunks_exact_mut(4)
        .map(|o| {
            let m = o[3].value();
            o[3] = T::WHITE;
            m > 127.5
        })
        .collect();
    let (wi, hi) = (w as i64, h as i64);
    let col = color.map(T::from8);
    let at = |x: i64, y: i64| x >= 0 && y >= 0 && x < wi && y < hi && hard[(y * wi + x) as usize];
    for y in 0..hi {
        for x in 0..wi {
            if at(x, y) && !(at(x + 1, y) && at(x - 1, y) && at(x, y + 1) && at(x, y - 1)) {
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (xx, yy) = (x + dx, y + dy);
                    if xx < wi && yy < hi {
                        let j = ((yy * wi + xx) * 4) as usize;
                        out[j..j + 3].copy_from_slice(&col);
                    }
                }
            }
        }
    }
}

/// Covers what lies outside the crop frame `r` ([x, y, w, h] in output pixels) with `color` at `opacity`, with a thin
/// light line around the frame (visible even at 0 %). The inside is left untouched.
pub fn burn_crop<T: Depth>(rgba: &mut [T], w: u32, h: u32, r: [f32; 4], opacity: f32, color: [u8; 3]) {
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
            let v = c.value() * keep + m as f32 * op;
            // line: 60 % white over the darkened pixel
            *c = T::quant(if near { v * 0.4 + 255.0 * 0.6 } else { v } / 255.0);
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

/// Text burnt into the export of an edit: the shot at the top left, the timecode and the frame of the shot at the top
/// right (under the shot when the image is too narrow for both).
pub fn draw_edit_info(
    pix: &mut tiny_skia::Pixmap,
    font: &ab_glyph::FontVec,
    shot: Option<&str>,
    timecode: Option<&(String, String)>,
) {
    let w = pix.width() as f32;
    let k = (w / 1600.0).max(0.6);
    let (m, pad) = (10.0 * k, 8.0 * k);
    // (text, x, y, size): its background, then the text
    let mut label = |t: &str, right: bool, y: f32, size: f32| {
        // never wider than the image
        let size = size * ((w - 2.0 * (m + pad)) / text_width(font, t, size).max(1.0)).min(1.0);
        let bw = text_width(font, t, size) + 2.0 * pad;
        let x = if right { w - m - bw } else { m };
        fill_rect(pix, x, y, bw, size * 1.35, [0, 0, 0, 170]);
        draw_text(pix, font, t, x + pad, y + size * 0.85, size, [255, 255, 255]);
    };
    const SHOT: f32 = 22.0;
    const TC: f32 = 28.0;
    if let Some(t) = shot {
        label(t, false, m, SHOT * k);
    }
    if let Some((tc, frame)) = timecode {
        let width = |t: &str, size: f32| text_width(font, t, size) + 2.0 * pad;
        let both = shot.map_or(0.0, |t| width(t, SHOT * k)) + width(tc, TC * k).max(width(frame, SHOT * k));
        let below = shot.is_some() && both + 3.0 * m > w;
        let y = if below { m + SHOT * k * 1.35 + 6.0 * k } else { m };
        label(tc, !below, y, TC * k);
        if !frame.is_empty() {
            label(frame, !below, y + TC * k * 1.35 + 6.0 * k, SHOT * k);
        }
    }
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
        let t = crate::color::config().transform("ACEScg", "sRGB - Display", "Un-tone-mapped");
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

#[cfg(test)]
mod depth_tests {
    use super::*;

    const ACES: &str = "ACES 2.0 - SDR 100 nits (Rec.709)";

    fn snap(view: &str, mode: Mode, w: u32, h: u32) -> Snap {
        let t = crate::color::config().transform("ACEScg", "sRGB - Display", view);
        Snap {
            tr: [Some(t.clone()), Some(t)],
            grade: [None, None],
            mode,
            base: (w as f32, h as f32),
            slot_b: [0.0, 0.0, w as f32, h as f32],
            mask: 0,
            from_b: false,
            tint: [255, 0, 0],
            wipe_pos: None,
            wipe_angle: 0.0,
            opacity: 0.5,
            ov_style: 0,
            diff_gain: 1.0,
            crop: None,
            window: None,
        }
    }
    /// 8-bit frame already converted for the display, from the gray of each pixel.
    fn gray(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> Frame {
        let px = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| [f(x, y), f(x, y), f(x, y), 255]);
        Frame { w, h, pixels: Pixels::U8(px.collect()), alpha_varies: false, baked: true }
    }
    /// Half-float frame, gray ramp 0..`max` from left to right; the alpha is a ramp from 0 to 1.
    fn ramp(w: u32, h: u32, max: f32) -> Frame {
        let px = (0..h).flat_map(|_| 0..w).flat_map(|x| {
            let v = x as f32 / (w - 1) as f32;
            [v * max, v * max, v * max, v].map(|v| half::f16::from_f32(v).to_bits())
        });
        Frame { w, h, pixels: Pixels::F16(px.collect()), alpha_varies: true, baked: false }
    }

    /// A smaller output averages the pixels it covers, whatever the ratio.
    #[test]
    fn reduction_averages_the_covered_pixels() {
        let (w, h) = (240u32, 120u32);
        let fr = gray(w, h, |x, y| if (x + y) % 2 == 0 { 255 } else { 0 });
        let s = snap("Raw", Mode::A, w, h);
        for (ow, oh) in [(120, 60), (160, 80), (101, 53), (30, 15), (240, 60)] {
            let (_, _, px) = s.render(Some(&fr), None, ow, oh).unwrap();
            let l: Vec<f64> = px.chunks(4).map(|p| p[0] as f64).collect();
            let mean = l.iter().sum::<f64>() / l.len() as f64;
            assert!((mean - 127.5).abs() < 1.5, "{ow}x{oh}: mean {mean}");
        }
        // exact ratio: every pixel
        let (_, _, px) = s.render(Some(&fr), None, 120, 60).unwrap();
        assert!(px.chunks(4).all(|p| p == [128, 128, 128, 255]));
        // an even image stays even, and is not darkened at its edges
        let even = gray(w, h, |_, _| 200);
        for (ow, oh) in [(120, 60), (101, 53), (7, 5), (480, 240)] {
            let (_, _, px) = s.render(Some(&even), None, ow, oh).unwrap();
            assert!(px.chunks(4).all(|p| p == [200, 200, 200, 255]), "{ow}x{oh}");
        }
        // B finer than A: averaged too
        let small = gray(w / 2, h / 2, |_, _| 0);
        let (_, _, px) = snap("Raw", Mode::B, w / 2, h / 2).render(Some(&small), Some(&fr), 120, 60).unwrap();
        assert!(px.chunks(4).all(|p| p[0] == 128));
    }

    /// 16 bits: the same picture, with the steps an 8-bit one loses.
    #[test]
    fn sixteen_bits_keep_the_dark_gradients() {
        let (w, h) = (2048u32, 2u32);
        let fr = ramp(w, h, 0.05);
        for view in [ACES, "Un-tone-mapped"] {
            let s = snap(view, Mode::A, w, h);
            let (_, _, a) = s.render(Some(&fr), None, w, h).unwrap();
            let (_, _, b) = s.render_as::<u16>(Some(&fr), None, w, h, FULL).unwrap();
            assert!(a.iter().zip(&b).all(|(a, b)| *a as i32 - b.to8() as i32 == 0));
            let levels = |v: Vec<u16>| v.into_iter().collect::<std::collections::BTreeSet<_>>().len();
            let deep = levels(b.chunks(4).map(|p| p[0] >> 6).collect());
            let flat = levels(a.chunks(4).map(|p| p[0] as u16).collect());
            assert!(deep > flat * 3, "{view}: {deep} levels of 10 bits, {flat} of 8");
            // no step back in the gradient
            let row: Vec<u16> = b[..w as usize * 4].chunks(4).map(|p| p[1]).collect();
            assert!(row.windows(2).all(|p| p[1] + 2 >= p[0]), "{view}");
        }
        for v in 0..=255u8 {
            assert_eq!(u16::from8(v).to8(), v);
        }
    }

    /// The tables give the colors of the reference math, closely enough for 12 bits.
    #[test]
    fn tables_match_the_reference_math() {
        let c = crate::color::config();
        let grade = Grade { gain: 1.4, contrast: 1.1, saturation: 1.2, ..Default::default() };
        let mut seed = 7u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 40) as f32 / (1u64 << 24) as f32
        };
        for (cs, view) in
            [("ACEScg", ACES), ("ACEScg", "Un-tone-mapped"), ("ARRI LogC3 (EI800)", ACES), ("ACEScg", "Raw")]
        {
            let t = c.transform(cs, "sRGB - Display", view);
            let b = Baker::get(&t);
            for i in 0..20_000 {
                let p = [0; 3].map(|_| half::f16::from_f32((rnd() * 18.0 - 12.0).exp2() - 0.002));
                let v = p.map(|x| x.to_f32());
                let g = (i % 2 == 0).then_some(&grade);
                let want = c.apply_graded(&t, v, g);
                let lin = b.linear(p.map(|x| x.to_bits()));
                let got = b.display(g.map(|g| g.apply(lin)).unwrap_or(lin));
                for k in 0..3 {
                    let e = (want[k].clamp(0.0, 1.0) - got[k].clamp(0.0, 1.0)).abs();
                    assert!(e < 1.0 / 4096.0, "{cs}, {view}, {v:?}: {want:?} != {got:?}");
                }
                assert!((b.input(v[0]) - lin[0]).abs() < 1e-6);
            }
            // out of range or not numbers: no panic
            for x in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 0.0, -0.0, f32::MAX, f32::MIN] {
                b.display([x; 3]);
            }
        }
    }

    /// The matte of an overlay is the file's alpha, untouched by the color conversion; side by side keeps its halves.
    #[test]
    fn overlay_uses_the_raw_matte() {
        let (w, h) = (256u32, 4u32);
        let matte = ramp(w, h, 1.0);
        let mut s = snap(ACES, Mode::Overlay, w, h);
        s.ov_style = 4;
        s.mask = 1;
        let plate = gray(w, h, |_, _| 100);
        let (_, _, px) = s.render(Some(&matte), Some(&plate), w, h).unwrap();
        for (x, p) in px[..w as usize * 4].chunks(4).enumerate() {
            assert!((p[0] as i32 - x as i32).abs() <= 1, "column {x}: {p:?}");
        }
        // outline: at half the matte
        (s.ov_style, s.tint) = (2, [0, 255, 0]);
        let (_, _, px) = s.render(Some(&matte), Some(&plate), w, h).unwrap();
        let green: Vec<usize> = px[w as usize * 4..w as usize * 8]
            .chunks(4)
            .enumerate()
            .filter(|(_, p)| p[..3] == [0, 255, 0])
            .map(|(x, _)| x)
            .collect();
        assert!(green.iter().any(|x| (127..=130).contains(x)), "{green:?}");
        assert!(px.chunks(4).all(|p| p[3] == 255));
        let side = snap("Raw", Mode::Side, w, h);
        let (ow, _, px) = side.render(Some(&gray(w, h, |_, _| 50)), Some(&plate), w * 2, h).unwrap();
        assert_eq!((ow, px[4 * 10], px[4 * (w as usize + 10)]), (w * 2, 50, 100));
    }
}
