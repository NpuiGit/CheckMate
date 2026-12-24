//! Scopes (DaVinci Resolve-style): RGB parade, waveform, vectorscope, histogram.
//! Computed from the displayed image (display values 0..1, after color conversion and correction), sampled
//! (512 columns × 720 rows at most, about one pixel in 22 on a 4K image). Recomputed only when the image or
//! the color changes. Computed on the GPU (`scopes_gpu.rs`, `scopes.wgsl`) when it has compute shaders, so
//! playback isn't slowed down; the CPU version below is the fallback and the reference of the GPU maths.
//! HDR / wide gamut displays: the scale follows the display signal (PQ graduated in nits, HLG with its reference
//! white), the vectorscope uses the display's Y'CbCr coefficients (BT.2020 for Rec.2020 / Rec.2100), and values
//! outside the display range, clipped in the plots, are counted and reported.

use crate::app::{App, Mode};
use crate::color::config;
use crate::ui::theme::{self, Tip as _};
use crate::ui::Part;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke};
use rayon::prelude::*;

/// Maximum sampling width (waveform columns); height: 720 rows at most.
const SAMPLE_W: u32 = 512;
/// Waveform height and vectorscope size (levels).
const LEVELS: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Parade,
    Waveform,
    Vector,
    Histogram,
}

impl Kind {
    const ALL: [Kind; 4] = [Kind::Parade, Kind::Waveform, Kind::Vector, Kind::Histogram];
    fn label(self) -> &'static str {
        match self {
            Kind::Parade => crate::i18n::tr("Parade"),
            Kind::Waveform => crate::i18n::tr("Waveform"),
            Kind::Vector => crate::i18n::tr("Vecteurscope"),
            Kind::Histogram => crate::i18n::tr("Histogramme"),
        }
    }
    fn code(self) -> i64 {
        Kind::ALL.iter().position(|k| *k == self).unwrap_or(0) as i64
    }
    fn from_code(c: i64) -> Kind {
        Kind::ALL[(c.clamp(0, 3)) as usize]
    }
}

/// Sampled display values of the displayed image.
pub(crate) struct Samples {
    w: usize,
    h: usize,
    px: Vec<[f32; 3]>,
    /// display with Rec.2020 primaries: BT.2020 Y'CbCr in the vectorscope
    wide: bool,
    /// fraction of samples with a component above 1 / below 0 (clipped in the plots)
    pub(crate) over: f32,
    pub(crate) under: f32,
}

const OUT_OF_RANGE_HELP: &str = "Part de l'image dont une composante sort de la plage de l'écran (HDR sans tone mapping, couleurs hors gamut) : ramenée à 0 ou au maximum dans les scopes.";

/// Signal encoded by the display: sets the level scale.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Signal {
    Sdr,
    Pq,
    Hlg,
}

/// Display signal and gamut, from the display's name (OCIO names: "Rec.2100-PQ - Display",
/// "ST2084-P3-D65 - Display", "Rec.2100-HLG - Display"…). `wide`: Rec.2020 primaries (BT.2020 Y'CbCr).
fn display_signal(name: &str) -> (Signal, bool) {
    let n = name.to_lowercase();
    let signal = if n.contains("pq") || n.contains("st2084") || n.contains("st-2084") || n.contains("2084") {
        Signal::Pq
    } else if n.contains("hlg") {
        Signal::Hlg
    } else {
        Signal::Sdr
    };
    (signal, n.contains("2100") || n.contains("2020"))
}

/// SMPTE ST 2084 (PQ) code value of a luminance in nits.
fn pq_code(nits: f32) -> f32 {
    let (m1, m2, c1, c2, c3) = (0.159_301_76, 78.843_75, 0.835_937_5, 18.851_563, 18.6875);
    let y = (nits / 10000.0).max(0.0).powf(m1);
    ((c1 + c2 * y) / (1.0 + c3 * y)).powf(m2)
}

/// Graduations of the level axis: (position 0..1, label, main line).
fn ticks(signal: Signal) -> Vec<(f32, String, bool)> {
    match signal {
        Signal::Pq => [0.0, 1.0, 10.0, 100.0, 203.0, 1000.0, 4000.0, 10000.0]
            .iter()
            .map(|&n| (pq_code(n), format!("{n}"), n == 100.0 || n == 1000.0))
            .collect(),
        _ => {
            let mut t: Vec<(f32, String, bool)> =
                (0..=8).map(|i| (i as f32 / 8.0, (if i == 8 { 1023 } else { i * 128 }).to_string(), i == 8)).collect();
            if signal == Signal::Hlg {
                // BT.2408 reference white: 75 % HLG = 203 nits
                t.push((0.75, "75 %".into(), true));
            }
            t
        }
    }
}

pub struct ScopesWin {
    /// number of panels: 1, 2 or 4
    layout: usize,
    kinds: [Kind; 4],
    key: String,
    samples: Option<Samples>,
    /// textures per type (recreated when the samples change)
    tex: [Option<egui::TextureHandle>; 4],
    tex_key: [String; 4],
    hist: Option<[Vec<f32>; 3]>,
    /// GPU scopes: columns of the analysed image's sample grid (None: no image, or CPU scopes)
    gpu_cols: Option<u32>,
    /// vectorscope with BT.2020 coefficients
    wide: bool,
    /// fractions of the samples above / below the display range (clipped in the plots)
    range: (f32, f32),
}

impl ScopesWin {
    pub fn open(app: &App) -> ScopesWin {
        let s = &app.settings;
        ScopesWin {
            layout: match s.get_i64("scopes/layout", 4) {
                1 => 1,
                2 => 2,
                _ => 4,
            },
            kinds: [0, 1, 2, 3].map(|i| Kind::from_code(s.get_i64(&format!("scopes/p{i}"), i as i64))),
            key: String::new(),
            samples: None,
            tex: [None, None, None, None],
            tex_key: Default::default(),
            hist: None,
            gpu_cols: None,
            wide: false,
            range: (0.0, 0.0),
        }
    }
}

/// Analyzed slot: the one seen (B in B mode, otherwise A).
fn source_slot(app: &App) -> usize {
    if app.cmp.mode == Mode::B && app.b.is_some() {
        1
    } else {
        0
    }
}

/// Sample grid of an image: columns, rows.
fn grid(fr: &crate::readers::Frame) -> [u32; 2] {
    // more points vertically than the width (dense traces like in Resolve), 720 rows at most
    [fr.w.clamp(1, SAMPLE_W), fr.h.clamp(1, 720)]
}

/// Image analysed and what changes its scopes (frame, color transform, correction, display gamut).
struct Source {
    key: String,
    frame: std::sync::Arc<crate::readers::Frame>,
    transform: std::sync::Arc<crate::color::ColorTransform>,
    grade: Option<crate::color::Grade>,
    wide: bool,
}

fn source(app: &App, which: usize) -> Option<Source> {
    let frame = app.view.shown[which].clone()?;
    let clip = if which == 0 { app.a.as_ref()? } else { app.b.as_ref()? };
    let transform = clip.transform.clone();
    let grade = app.grade_for(which);
    let (_, wide) = display_signal(&app.display);
    let key = format!(
        "{:p}|{:p}|{:?}|{which}|{wide}",
        std::sync::Arc::as_ptr(&frame),
        std::sync::Arc::as_ptr(&transform),
        grade
    );
    Some(Source { key, frame, transform, grade, wide })
}

/// Display values of the sample grid of `fr`, converted by `conv`; values out of the display range (HDR
/// overs, negative wide gamut values) are counted, then clipped.
pub(crate) fn cpu_samples(
    fr: &crate::readers::Frame,
    grid: [u32; 2],
    wide: bool,
    conv: impl Fn([f32; 3]) -> [f32; 3] + Sync,
) -> Samples {
    let [w, h] = grid;
    let px: Vec<[f32; 3]> = (0..h)
        .into_par_iter()
        .flat_map_iter(|y| {
            let sy = ((y as f32 + 0.5) * fr.h as f32 / h as f32) as u32;
            let conv = &conv;
            (0..w).map(move |x| {
                let sx = ((x as f32 + 0.5) * fr.w as f32 / w as f32) as u32;
                let p = fr.pixel(sx, sy);
                conv([p[0], p[1], p[2]])
            })
        })
        .collect();
    let n = px.len().max(1) as f32;
    let over = px.iter().filter(|p| p.iter().any(|v| *v > 1.0 + 1e-3)).count() as f32 / n;
    let under = px.iter().filter(|p| p.iter().any(|v| *v < -1e-3)).count() as f32 / n;
    let px = px.into_iter().map(|d| d.map(|v| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 })).collect();
    Samples { w: w as usize, h: h as usize, px, over, under, wide }
}

fn sample(app: &App, which: usize) -> Option<(String, Samples)> {
    let src = source(app, which)?;
    let (fr, t, grade) = (&src.frame, &src.transform, src.grade.as_ref());
    let cfg = config();
    let s = cpu_samples(fr, grid(fr), src.wide, |p| {
        if fr.baked {
            grade.map(|g| g.tone.apply(p)).unwrap_or(p)
        } else {
            cfg.apply_graded(t, p, grade)
        }
    });
    Some((src.key, s))
}

fn level(v: f32) -> usize {
    ((v * (LEVELS - 1) as f32).round() as usize).min(LEVELS - 1)
}

/// Intensity of a bin according to its point count (log scale).
fn density(count: u32, norm: f32) -> f32 {
    ((1.0 + count as f32).ln() / norm).min(1.0)
}

/// Vertical waveform levels (trace fineness).
const WF_LEVELS: usize = 512;

/// Resolve-style waveform: each image pixel is plotted in its column, at the height of its value
/// (0-1023). In overlaid RGB, each component plots in its color and the traces add up: where
/// R, G and B overlap, the trace is white. In parade, R, G and B are side by side, each on a third
/// of the width. A bin's brightness grows with the number of pixels landing in it, then saturates, so that
/// sparse areas stay readable (like the brightness setting of Resolve's scopes).
pub(crate) fn waveform_image(s: &Samples, parade: bool) -> egui::ColorImage {
    let w = s.w;
    let lv = WF_LEVELS;
    let lvl = |v: f32| ((v * (lv - 1) as f32).round() as usize).min(lv - 1);
    let mut raw = vec![[0f32; 3]; w * lv];
    for y in 0..s.h {
        for x in 0..w {
            let p = s.px[y * w + x];
            for (k, v) in p.iter().enumerate() {
                let col = if parade { (k * w + x) / 3 } else { x };
                raw[(lv - 1 - lvl(*v)) * w + col][k] += 1.0;
            }
        }
    }
    // slight vertical blur [1 2 1] / 4 (two passes): an 8-bit image only has 256 values, without blur the
    // traces would be striped with an empty row every other row
    for _ in 0..2 {
        let src = raw.clone();
        for row in 0..lv {
            let (up, dn) = (row.saturating_sub(1), (row + 1).min(lv - 1));
            for x in 0..w {
                for k in 0..3 {
                    raw[row * w + x][k] = (src[up * w + x][k] + 2.0 * src[row * w + x][k] + src[dn * w + x][k]) / 4.0;
                }
            }
        }
    }
    let counts = raw;
    // saturation when ~1.5 % of a column's pixels land in the same bin (×3 in parade: columns
    // grouped by three)
    let per_col = s.h as f32 * if parade { 3.0 } else { 1.0 };
    let k = 1.0 / (0.04 * per_col).max(1.0);
    let glow = |c: f32| (1.0 - (-c * k * 1.6).exp()).powf(0.8);
    // color of each component (additive)
    const TINT: [[f32; 3]; 3] = [[1.0, 0.18, 0.15], [0.15, 1.0, 0.2], [0.2, 0.35, 1.0]];
    let mut img = egui::ColorImage::filled([w, lv], Color32::TRANSPARENT);
    let px = img.pixels_mut();
    for (i, c) in counts.iter().enumerate() {
        if c[0] + c[1] + c[2] < 1e-3 {
            continue;
        }
        let mut rgb = [0f32; 3];
        if parade {
            let ch = (i % w) * 3 / w;
            let v = glow(c[ch]);
            // whitened core when the trace is dense, like in Resolve
            for j in 0..3 {
                rgb[j] = v * (TINT[ch][j] + (1.0 - TINT[ch][j]) * v * v * 0.6);
            }
        } else {
            for ch in 0..3 {
                let v = glow(c[ch]);
                for j in 0..3 {
                    rgb[j] += v * TINT[ch][j];
                }
            }
        }
        let rgb = rgb.map(|v| v.min(1.0));
        let a = rgb[0].max(rgb[1]).max(rgb[2]);
        px[i] = Color32::from_rgba_unmultiplied(
            (rgb[0] / a.max(1e-6) * 255.0) as u8,
            (rgb[1] / a.max(1e-6) * 255.0) as u8,
            (rgb[2] / a.max(1e-6) * 255.0) as u8,
            (a * 255.0) as u8,
        );
    }
    img
}

/// Cb, Cr of a display value, in -0.5..0.5: Rec.709 coefficients, or BT.2020 ones (`wide`).
fn cbcr(p: [f32; 3], wide: bool) -> (f32, f32) {
    let (kr, kb) = if wide { (0.2627, 0.0593) } else { (0.2126, 0.0722) };
    let y = kr * p[0] + (1.0 - kr - kb) * p[1] + kb * p[2];
    ((p[2] - y) / (2.0 * (1.0 - kb)), (p[0] - y) / (2.0 * (1.0 - kr)))
}

pub(crate) fn vector_image(s: &Samples) -> egui::ColorImage {
    let n = LEVELS;
    let mut counts = vec![0u32; n * n];
    let mut col = vec![[0f32; 3]; n * n];
    for p in &s.px {
        let (cb, cr) = cbcr(*p, s.wide);
        let x = (((cb + 0.5) * (n - 1) as f32).round() as usize).min(n - 1);
        let y = (((0.5 - cr) * (n - 1) as f32).round() as usize).min(n - 1);
        counts[y * n + x] += 1;
        for k in 0..3 {
            col[y * n + x][k] += p[k];
        }
    }
    // each point spreads over 5×5 bins: visible even when the vectorscope is shown small
    let mut spread = vec![0u32; n * n];
    let mut scol = vec![[0f32; 3]; n * n];
    for y in 0..n {
        for x in 0..n {
            let c = counts[y * n + x];
            if c == 0 {
                continue;
            }
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                    if xx < 0 || yy < 0 || xx >= n as i32 || yy >= n as i32 {
                        continue;
                    }
                    let j = yy as usize * n + xx as usize;
                    spread[j] += c;
                    for k in 0..3 {
                        scol[j][k] += col[y * n + x][k];
                    }
                }
            }
        }
    }
    let (counts, col) = (spread, scol);
    let norm = (1.0 + s.px.len() as f32 / 400.0).ln().max(1.0);
    let mut img = egui::ColorImage::filled([n, n], Color32::TRANSPARENT);
    for i in 0..n * n {
        let c = counts[i];
        if c == 0 {
            continue;
        }
        let d = density(c, norm);
        // white tinted by the points' average color
        let m = col[i].map(|v| v / c as f32);
        let rgb = m.map(|v| (0.55 + 0.45 * v) * d);
        img.pixels_mut()[i] = Color32::from_rgba_unmultiplied(
            (rgb[0] * 255.0) as u8,
            (rgb[1] * 255.0) as u8,
            (rgb[2] * 255.0) as u8,
            (d.sqrt() * 255.0) as u8,
        );
    }
    img
}

fn histogram(s: &Samples) -> [Vec<f32>; 3] {
    let mut h = [vec![0f32; LEVELS], vec![0f32; LEVELS], vec![0f32; LEVELS]];
    for p in &s.px {
        for k in 0..3 {
            h[k][level(p[k])] += 1.0;
        }
    }
    for c in h.iter_mut() {
        // slight [1 2 1] smoothing: avoids the comb of resampled 8-bit images
        let src = c.clone();
        for i in 0..LEVELS {
            let a = src[i.saturating_sub(1)];
            let b = src[(i + 1).min(LEVELS - 1)];
            c[i] = (a + 2.0 * src[i] + b) / 4.0;
        }
        // normalized on the 99th percentile of bins (an isolated peak doesn't crush the rest)
        let mut v: Vec<f32> = c.clone();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let top = v[(LEVELS * 99) / 100].max(1.0);
        for x in c.iter_mut() {
            *x = (*x / top).min(1.0);
        }
    }
    h
}

const GRID: Color32 = Color32::from_gray(0x38);
/// Outline and targets of the vectorscope.
const MARK: Color32 = Color32::from_gray(0x77);
const LABEL: Color32 = theme::TX3;

/// Level graduations (vertical axis) left of the plot: 0..1023, or nits on a PQ display.
fn draw_levels_axis(p: &egui::Painter, r: Rect, signal: Signal) {
    for (v, t, main) in ticks(signal) {
        let y = r.bottom() - v * r.height();
        p.hline(r.x_range(), y, Stroke::new(1.0, GRID.gamma_multiply(if main { 1.0 } else { 0.7 })));
        p.text(pos2(r.left() - 4.0, y), Align2::RIGHT_CENTER, t, FontId::proportional(11.0), LABEL);
    }
}

fn draw_vector_graticule(p: &egui::Painter, c: egui::Pos2, rad: f32, wide: bool) {
    p.circle_stroke(c, rad, Stroke::new(1.0, MARK));
    p.hline(c.x - rad..=c.x + rad, c.y, Stroke::new(1.0, GRID.gamma_multiply(0.6)));
    p.vline(c.x, c.y - rad..=c.y + rad, Stroke::new(1.0, GRID.gamma_multiply(0.6)));
    for i in 0..72 {
        let a = (i as f32 * 5.0).to_radians();
        let l = if i % 2 == 0 { 7.0 } else { 4.0 };
        let (s, co) = a.sin_cos();
        p.line_segment(
            [pos2(c.x + co * rad, c.y + s * rad), pos2(c.x + co * (rad - l), c.y + s * (rad - l))],
            Stroke::new(1.0, MARK),
        );
    }
    // 75 % targets: R, Mg, B, Cy, G, Yl
    for (name, rgb) in [
        ("R", [0.75, 0.0, 0.0]),
        ("Mg", [0.75, 0.0, 0.75]),
        ("B", [0.0, 0.0, 0.75]),
        ("Cy", [0.0, 0.75, 0.75]),
        ("G", [0.0, 0.75, 0.0]),
        ("Yl", [0.75, 0.75, 0.0]),
    ] {
        let (cb, cr) = cbcr(rgb, wide);
        let q = pos2(c.x + cb * 2.0 * rad, c.y - cr * 2.0 * rad);
        let b = 7.0;
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
            let o = pos2(q.x + sx * b, q.y + sy * b);
            p.line_segment([o, pos2(o.x - sx * 4.0, o.y)], Stroke::new(1.0, MARK));
            p.line_segment([o, pos2(o.x, o.y - sy * 4.0)], Stroke::new(1.0, MARK));
        }
        p.text(pos2(q.x + b + 2.0, q.y + b), Align2::LEFT_TOP, name, FontId::proportional(10.0), LABEL);
    }
    // skin tone line (≈ 123°)
    let a = 123f32.to_radians();
    p.line_segment([c, pos2(c.x + a.cos() * rad, c.y - a.sin() * rad)], Stroke::new(1.0, GRID.gamma_multiply(0.7)));
}

impl ScopesWin {
    fn texture(&mut self, ctx: &egui::Context, k: Kind) -> Option<egui::TextureHandle> {
        let i = k.code() as usize;
        let s = self.samples.as_ref()?;
        if self.tex_key[i] != self.key || self.tex[i].is_none() {
            let img = match k {
                Kind::Parade => waveform_image(s, true),
                Kind::Waveform => waveform_image(s, false),
                Kind::Vector => vector_image(s),
                Kind::Histogram => return None,
            };
            let opt = egui::TextureOptions::LINEAR;
            match &mut self.tex[i] {
                Some(t) => t.set(img, opt),
                None => self.tex[i] = Some(ctx.load_texture(format!("scope_{i}"), img, opt)),
            }
            self.tex_key[i] = self.key.clone();
        }
        self.tex[i].clone()
    }

    fn panel(
        &mut self,
        ui: &mut egui::Ui,
        idx: usize,
        size: egui::Vec2,
        settings: &mut crate::settings::Settings,
        signal: Signal,
    ) {
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, theme::R, Color32::from_gray(0x0c));
        // title: scope type menu
        let title = Rect::from_min_size(rect.min, vec2(rect.width(), 30.0));
        let mut k = self.kinds[idx];
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(title.shrink2(vec2(3.0, 3.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        child.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        child.spacing_mut().interact_size.y = 24.0;
        child.spacing_mut().button_padding = vec2(9.0, 2.0);
        theme::combo(("scope_kind", idx)).selected_text(k.label()).width(124.0).show_ui(&mut child, |ui| {
            for kk in Kind::ALL {
                ui.selectable_value(&mut k, kk, kk.label());
            }
        });
        if k != self.kinds[idx] {
            self.kinds[idx] = k;
            settings.set(&format!("scopes/p{idx}"), k.code());
        }
        let area = Rect::from_min_max(
            pos2(rect.left() + 44.0, title.bottom() + 6.0),
            pos2(rect.right() - 10.0, rect.bottom() - 14.0),
        );
        if area.width() < 20.0 || area.height() < 20.0 {
            return;
        }
        if self.samples.is_none() && self.gpu_cols.is_none() {
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Aucune image"),
                FontId::proportional(13.0),
                theme::TX3,
            );
            return;
        }
        match k {
            Kind::Parade | Kind::Waveform => {
                draw_levels_axis(&p, area, signal);
                if let (Some(g), Some(cols)) = (crate::scopes_gpu::textures(), self.gpu_cols) {
                    let id = if k == Kind::Parade { g.parade } else { g.waveform };
                    let u = cols as f32 / crate::scopes_gpu::WF_W as f32;
                    p.image(id, area, Rect::from_min_max(pos2(0.0, 0.0), pos2(u, 1.0)), Color32::WHITE);
                } else if let Some(t) = self.texture(ui.ctx(), k) {
                    p.image(t.id(), area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                if k == Kind::Parade {
                    for i in 1..3 {
                        let x = area.left() + area.width() * i as f32 / 3.0;
                        p.vline(x, area.y_range(), Stroke::new(1.0, Color32::from_gray(60)));
                    }
                }
            }
            Kind::Vector => {
                let rad = area.width().min(area.height()) / 2.0 - 4.0;
                let c = area.center();
                let r = Rect::from_center_size(c, vec2(rad * 2.0, rad * 2.0));
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                if let (Some(g), Some(_)) = (crate::scopes_gpu::textures(), self.gpu_cols) {
                    p.image(g.vector, r, uv, Color32::WHITE);
                } else if let Some(t) = self.texture(ui.ctx(), k) {
                    p.image(t.id(), r, uv, Color32::WHITE);
                }
                draw_vector_graticule(&p, c, rad, self.wide);
            }
            Kind::Histogram => {
                for (v, t, main) in ticks(signal) {
                    let x = area.left() + area.width() * v;
                    p.vline(x, area.y_range(), Stroke::new(1.0, GRID.gamma_multiply(if main { 1.0 } else { 0.7 })));
                    p.text(pos2(x, area.top() - 2.0), Align2::CENTER_BOTTOM, t, FontId::proportional(10.0), LABEL);
                }
                if let (Some(g), Some(_)) = (crate::scopes_gpu::textures(), self.gpu_cols) {
                    p.image(g.histogram, area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    return;
                }
                let Some(h) = self.hist.as_ref() else { return };
                let band = area.height() / 3.0;
                for (k, col) in [
                    Color32::from_rgb(0xb9, 0x56, 0x4f),
                    Color32::from_rgb(0x5a, 0x9b, 0x66),
                    Color32::from_rgb(0x55, 0x78, 0xc4),
                ]
                .iter()
                .enumerate()
                {
                    let base = area.top() + band * (k + 1) as f32 - 2.0;
                    let hh = band - 6.0;
                    let n = h[k].len();
                    let mut pts = vec![pos2(area.left(), base)];
                    for (i, v) in h[k].iter().enumerate() {
                        pts.push(pos2(area.left() + area.width() * i as f32 / (n - 1) as f32, base - v * hh));
                    }
                    pts.push(pos2(area.right(), base));
                    // filled column by column (non-convex shape)
                    let dx = area.width() / (n - 1) as f32;
                    for (i, v) in h[k].iter().enumerate() {
                        let x = area.left() + dx * i as f32;
                        p.rect_filled(
                            Rect::from_min_max(pos2(x - dx / 2.0, base - v * hh), pos2(x + dx / 2.0, base)),
                            0.0,
                            *col,
                        );
                    }
                    p.line(pts, Stroke::new(1.2, *col));
                }
            }
        }
    }
}

/// Title bar: what is analysed, and the number of scopes. Drawn from the right.
fn head(app: &mut App, w: &mut ScopesWin, ui: &mut egui::Ui, which: usize, signal: Signal) {
    ui.spacing_mut().item_spacing.x = 2.0;
    ui.add_space(6.0);
    for n in [4usize, 2, 1] {
        let (r, resp) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
        let (bg, fg) = match (w.layout == n, resp.hovered()) {
            (true, _) => (theme::ON, theme::ON_FG),
            (_, true) => (theme::HOVER, Color32::WHITE),
            _ => (Color32::TRANSPARENT, theme::TX2),
        };
        ui.painter().rect_filled(r, theme::R, bg);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, n.to_string(), FontId::proportional(13.0), fg);
        if resp.tip(crate::tf!("{n} scope(s)", "{n} scope(s)")).clicked() {
            w.layout = n;
            app.settings.set("scopes/layout", n as i64);
        }
    }
    ui.add_space(12.0);
    let src = theme::slot_name(which);
    let (text, tip) = match signal {
        Signal::Pq => (
            crate::tf!("{src}, valeurs affichées, nits", "{src}, displayed values, nits"),
            crate::tf!(
                "Image analysée : {src} (valeurs affichées, PQ, échelle en nits)",
                "Analysed image: {src} (displayed values, PQ, scale in nits)"
            ),
        ),
        Signal::Hlg => (
            crate::tf!("{src}, valeurs affichées 0-1023, HLG", "{src}, displayed values 0-1023, HLG"),
            crate::tf!(
                "Image analysée : {src} (valeurs affichées, HLG, 0-1023)",
                "Analysed image: {src} (displayed values, HLG, 0-1023)"
            ),
        ),
        Signal::Sdr => (
            crate::tf!("{src}, valeurs affichées 0-1023", "{src}, displayed values 0-1023"),
            crate::tf!(
                "Image analysée : {src} (valeurs affichées, 0-1023)",
                "Analysed image: {src} (displayed values, 0-1023)"
            ),
        ),
    };
    ui.add(egui::Label::new(egui::RichText::new(text).weak()).selectable(false)).tip(tip);
    // values outside the display range, clipped in the scopes
    let (o, u) = (w.range.0 * 100.0, w.range.1 * 100.0);
    if o > 0.0 || u > 0.0 {
        ui.add_space(10.0);
        let text = crate::tf!("hors écran {:.1} %", "off display {:.1} %", o + u);
        let tip = crate::tf!(
            "hors de l'écran : {o:.1} % au-dessus, {u:.1} % en dessous",
            "outside the display: {o:.1} % above, {u:.1} % below"
        );
        let label = egui::Label::new(egui::RichText::new(text).color(theme::WARN)).selectable(false).truncate();
        ui.add(label).tip(format!("{tip}\n{}", crate::i18n::tr(OUT_OF_RANGE_HELP)));
    }
}

/// Scopes window (toolbar button).
pub fn window(app: &mut App, ctx: &egui::Context) {
    let Some(mut w) = app.scopes_win.take() else { return };
    // samples of the displayed image, recomputed if it changed
    let which = source_slot(app);
    // GPU: analysis recorded by a paint callback, drawn from the textures it fills
    let mut gpu_cb = None;
    if crate::scopes_gpu::textures().is_some() {
        w.samples = None;
        w.hist = None;
        w.gpu_cols = None;
        w.range = (0.0, 0.0);
        if let Some(src) = source(app, which) {
            let g = grid(&src.frame);
            w.gpu_cols = Some(g[0]);
            w.wide = src.wide;
            // counts of the values out of the display range: read back a frame or two later
            match crate::scopes_gpu::out_of_range() {
                Some((key, over, under)) => {
                    w.range = (over, under);
                    if key != src.key {
                        ctx.request_repaint();
                    }
                }
                None => ctx.request_repaint(),
            }
            // 8-bit cache: image already converted, like in the viewer
            let color = if src.frame.baked {
                std::sync::Arc::new(crate::color::ColorTransform::passthrough())
            } else {
                src.transform
            };
            let slot = crate::gpu::SlotDraw {
                frame: Some(src.frame),
                missing: false,
                color,
                rect: [0.0; 4],
                grade: src.grade,
            };
            gpu_cb = Some(crate::scopes_gpu::ScopesCallback { which, slot, grid: g, wide: src.wide, key: src.key });
        }
    } else {
        w.gpu_cols = None;
        match sample(app, which) {
            Some((key, s)) if key != w.key => {
                w.hist = Some(histogram(&s));
                w.wide = s.wide;
                w.range = (s.over, s.under);
                w.samples = Some(s);
                w.key = key;
            }
            Some(_) => {}
            None => {
                w.samples = None;
                w.hist = None;
                w.range = (0.0, 0.0);
                w.key.clear();
            }
        }
    }
    let (signal, _) = display_signal(&app.display);
    let win = crate::ui::OsWindow::new("scopes_win", crate::i18n::tr("Scopes"), vec2(674.0, 516.0), vec2(420.0, 240.0))
        .icon("waveform");
    let open = win.show_parts(ctx, |ui, part| {
        if part == Part::Head {
            head(app, &mut w, ui, which, signal);
            return;
        }
        if let Some(cb) = gpu_cb.take() {
            ui.painter().add(eframe::egui_wgpu::Callback::new_paint_callback(ui.max_rect(), cb));
        }
        let avail = ui.available_size();
        let gap = 8.0;
        let (cols, rows) = match w.layout {
            1 => (1, 1),
            2 => (2, 1),
            _ => (2, 2),
        };
        let cell =
            vec2((avail.x - gap * (cols - 1) as f32) / cols as f32, (avail.y - gap * (rows - 1) as f32) / rows as f32);
        let mut idx = 0;
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for _ in 0..rows {
            ui.horizontal(|ui| {
                for _ in 0..cols {
                    w.panel(ui, idx, cell, &mut app.settings, signal);
                    idx += 1;
                }
            });
        }
    });
    if open {
        app.scopes_win = Some(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdr_displays() {
        assert_eq!(display_signal("Rec.2100-PQ - Display"), (Signal::Pq, true));
        assert_eq!(display_signal("ST2084-P3-D65 - Display"), (Signal::Pq, false));
        assert_eq!(display_signal("Rec.2100-HLG - Display"), (Signal::Hlg, true));
        assert_eq!(display_signal("sRGB - Display"), (Signal::Sdr, false));
        // PQ: 100 nits ≈ 51 %, 1000 nits ≈ 75 %, 10000 nits = 100 %
        assert!((pq_code(100.0) - 0.508).abs() < 0.002);
        assert!((pq_code(1000.0) - 0.752).abs() < 0.002);
        assert!((pq_code(10000.0) - 1.0).abs() < 1e-4);
        // vectorscope: white at the center, BT.2020 red on the Cr axis edge
        for wide in [false, true] {
            let (cb, cr) = cbcr([1.0, 1.0, 1.0], wide);
            assert!(cb.abs() < 1e-6 && cr.abs() < 1e-6);
            let (_, cr) = cbcr([1.0, 0.0, 0.0], wide);
            assert!((cr - 0.5).abs() < 1e-6, "{cr}");
        }
    }
}
