//! Depth debug view: Z / depth AOVs remapped to grey (near white, far black), with a focus plane picked
//! with the color picker (blue) and the zones in front of it (green) and behind it (red), soft-edged.

use super::*;

/// Most pixels read to find the automatic near / far of a frame (a regular grid over the image).
const RANGE_SAMPLES: u64 = 1 << 18;

/// Depth view (toolbar button), the same settings on A and B.
pub struct DepthView {
    pub on: bool,
    /// near / far taken from the image (finite values only) instead of `near` / `far`
    pub auto: bool,
    /// manual range, scene units
    pub near: f32,
    pub far: f32,
    /// focus distance picked with the color picker (scene units); None: no zones, grey only
    pub focus: Option<f32>,
    /// half depth of the focus zone, scene units (0: 5 % of the range, set at the first pick)
    pub band: f32,
    /// softness of the zone edges: 0 hard, 1 transition as wide as the focus zone
    pub soft: f32,
    /// automatic range of the frame last shown in each slot: (frame pointer, near, far)
    auto_range: [Option<(usize, f32, f32)>; 2],
}

impl DepthView {
    pub fn load(s: &crate::settings::Settings) -> Self {
        DepthView {
            on: false,
            auto: s.get_bool("depth/auto", true),
            near: s.get_f64("depth/near", 0.0) as f32,
            far: s.get_f64("depth/far", 100.0) as f32,
            focus: None,
            band: 0.0,
            soft: s.get_f64("depth/soft", 0.5).clamp(0.0, 1.0) as f32,
            auto_range: [None, None],
        }
    }

    pub fn save(&self, s: &mut crate::settings::Settings) {
        s.set("depth/auto", self.auto);
        s.set("depth/near", self.near as f64);
        s.set("depth/far", self.far as f64);
        s.set("depth/soft", self.soft as f64);
    }
}

/// Layer holding a depth: `Z`, `depth`, `zdepth`, `Z_…`, `…depth…` (last part of the name, any case).
pub fn is_depth_aov(layer: &str) -> bool {
    let n = layer.rsplit(['/', '.']).next().unwrap_or("").to_lowercase();
    n == "z" || n.starts_with("z_") || n.contains("depth")
}

/// Smallest and largest finite values of the first channel, on a grid of at most `RANGE_SAMPLES` pixels
/// (infinite / NaN backgrounds left out). None: no finite value.
pub fn frame_range(f: &Frame) -> Option<(f32, f32)> {
    if f.w == 0 || f.h == 0 {
        return None;
    }
    let n = f.w as u64 * f.h as u64;
    let step = ((n as f64 / RANGE_SAMPLES as f64).sqrt().ceil() as u32).max(1) as usize;
    // half floats (the usual case): compared on their bits, mapped to an order-preserving integer
    if let crate::readers::Pixels::F16(v) = &f.pixels {
        let key = |b: u16| if b & 0x8000 != 0 { !b } else { b | 0x8000 };
        let unkey = |k: u16| half::f16::from_bits(if k & 0x8000 != 0 { k & 0x7fff } else { !k }).to_f32();
        let (mut lo, mut hi) = (u16::MAX, 0u16);
        for y in (0..f.h as usize).step_by(step) {
            let row = &v[y * f.w as usize * 4..(y + 1) * f.w as usize * 4];
            for px in row.chunks_exact(4).step_by(step) {
                // exponent all ones: infinite or NaN
                if px[0] & 0x7c00 != 0x7c00 {
                    let k = key(px[0]);
                    lo = lo.min(k);
                    hi = hi.max(k);
                }
            }
        }
        return (lo <= hi).then(|| (unkey(lo), unkey(hi)));
    }
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for y in (0..f.h).step_by(step) {
        for x in (0..f.w).step_by(step) {
            let v = f.pixel(x, y)[0];
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
    }
    (lo <= hi).then_some((lo, hi))
}

/// Grey and zones of a depth `d`, the same maths as `depth_view` in viewer.wgsl (for the tests and the
/// color picker): (grey 0..1, weights near / focus / far summing to 1, or None without focus).
pub fn shade(d: f32, near: f32, far: f32, focus: Option<f32>, band: f32, soft: f32) -> (f32, Option<[f32; 3]>) {
    let span = if (far - near).abs() < 1e-12 { 1e-12 } else { far - near };
    let grey = 1.0 - ((d - near) / span).clamp(0.0, 1.0);
    let zones = focus.map(|f| {
        let t = (d - f).abs();
        let e = band.max(0.0) * soft.clamp(0.0, 1.0);
        let in_focus = 1.0 - smoothstep(band - e, band + e, t);
        let out = 1.0 - in_focus;
        if d < f {
            [out, in_focus, 0.0]
        } else {
            [0.0, in_focus, out]
        }
    });
    (grey, zones)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    if b <= a {
        return if x < a { 0.0 } else { 1.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl App {
    /// The depth view applies to this slot: view on and the slot shows a depth AOV.
    pub fn depth_active(&self, which: usize) -> bool {
        self.depth.on && self.depth_layer(which)
    }

    /// The slot shows a depth AOV (whether the view is on or not).
    pub fn depth_layer(&self, which: usize) -> bool {
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
        c.and_then(|c| c.layer.as_deref()).is_some_and(is_depth_aov)
    }

    /// Turns the depth view on or off: the 8-bit cache is left for the depth layers (the view needs the
    /// file's values, not display ones).
    pub fn toggle_depth(&mut self) {
        self.depth.on = !self.depth.on;
        self.reapply_colors();
    }

    /// Recomputes the color settings of A and B (8-bit cache or not) and reloads what changed.
    fn reapply_colors(&mut self) {
        for which in 0..2 {
            let mut c = if which == 0 { self.a.take() } else { self.b.take() };
            if let Some(cl) = c.as_mut() {
                let before = cl.bake.is_some();
                self.apply_color(cl);
                if before != cl.bake.is_some() {
                    self.view.shown[which] = None;
                }
            }
            if which == 0 {
                self.a = c;
            } else {
                self.b = c;
            }
        }
        self.request();
    }

    /// Range shown in a slot: automatic (from its current frame) or manual.
    pub fn depth_range(&mut self, which: usize) -> (f32, f32) {
        if !self.depth.auto {
            return (self.depth.near, self.depth.far);
        }
        let Some(f) = self.view.shown[which].clone() else {
            return (self.depth.near, self.depth.far);
        };
        let ptr = Arc::as_ptr(&f) as usize;
        match self.depth.auto_range[which] {
            Some((p, lo, hi)) if p == ptr => (lo, hi),
            _ => {
                let (lo, hi) = frame_range(&f).unwrap_or((self.depth.near, self.depth.far));
                self.depth.auto_range[which] = Some((ptr, lo, hi));
                (lo, hi)
            }
        }
    }

    /// GPU settings of the depth view for a slot (None: off for this slot).
    pub fn depth_draw(&mut self, which: usize) -> Option<crate::gpu::DepthDraw> {
        if !self.depth_active(which) {
            return None;
        }
        let (near, far) = self.depth_range(which);
        Some(crate::gpu::DepthDraw { near, far, focus: self.depth.focus, band: self.depth.band, soft: self.depth.soft })
    }

    /// Depth under the color picker in a slot showing the depth view (None: elsewhere, or not finite).
    pub fn depth_at(&self, which: usize, x: f32, y: f32) -> Option<f32> {
        if !self.depth_active(which) || x < 0.0 || y < 0.0 {
            return None;
        }
        let f = self.view.shown[which].as_ref()?;
        if x >= f.w as f32 || y >= f.h as f32 {
            return None;
        }
        Some(f.pixel(x as u32, y as u32)[0]).filter(|v| v.is_finite())
    }

    /// Click in the viewer with the color picker: the depth under it becomes the focus distance (first
    /// pointed slot showing the depth view). The focus zone starts at ± 5 % of the range.
    pub fn depth_click(&mut self, pts: &[(f32, f32, usize)]) {
        for &(x, y, which) in pts {
            let Some(d) = self.depth_at(which, x, y) else { continue };
            self.depth.focus = Some(d);
            if self.depth.band <= 0.0 {
                let (near, far) = self.depth_range(which);
                self.depth.band = ((far - near).abs() * 0.05).max(1e-3);
            }
            return;
        }
    }

    /// Color picker line of a slot in the depth view: depth, and its distance to the focus.
    pub(super) fn depth_probe(&self, which: usize, x: f32, y: f32) -> Option<String> {
        if !self.depth_active(which) {
            return None;
        }
        let Some(d) = self.depth_at(which, x, y) else {
            return Some(crate::i18n::tr("profondeur : infinie (fond)").to_string());
        };
        Some(match self.depth.focus {
            Some(f) => {
                // the zone the view shows the pixel in (the larger weight)
                let w = shade(d, 0.0, 1.0, Some(f), self.depth.band, self.depth.soft).1.unwrap_or_default();
                let zone = if w[1] >= 0.5 {
                    crate::i18n::tr("net")
                } else if w[0] > 0.0 {
                    crate::i18n::tr("devant")
                } else {
                    crate::i18n::tr("derrière")
                };
                crate::tf!(
                    "profondeur {} · mise au point {} ({:+}, {zone})",
                    "depth {} · focus {} ({:+}, {zone})",
                    fmt_depth(d),
                    fmt_depth(f),
                    Num(d - f)
                )
            }
            None => crate::tf!("profondeur {}", "depth {}", fmt_depth(d)),
        })
    }
}

/// A depth with 4 significant digits (scene units vary from millimetres to kilometres).
pub fn fmt_depth(v: f32) -> String {
    let a = v.abs();
    if a == 0.0 {
        return "0".into();
    }
    let dec = (3 - a.log10().floor() as i32).clamp(0, 6) as usize;
    format!("{v:.dec$}")
}

/// Signed depth difference for `{:+}`.
struct Num(f32);

impl std::fmt::Display for Num {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if f.sign_plus() && self.0 >= 0.0 {
            write!(f, "+")?;
        }
        write!(f, "{}", fmt_depth(self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::readers::Pixels;
    use half::f16;

    #[test]
    fn depth_layers() {
        for l in ["Z", "depth", "ViewLayer.Depth", "part1/zDepth", "Z_cam", "beauty/Z"] {
            assert!(is_depth_aov(l), "{l}");
        }
        for l in ["", "diffuse", "N", "P", "zebra_matte", "CryptoObject00"] {
            assert!(!is_depth_aov(l), "{l}");
        }
    }

    fn frame(v: &[f32], w: u32) -> Frame {
        let px = v.iter().flat_map(|x| [f16::from_f32(*x).to_bits(), 0, 0, f16::ONE.to_bits()]).collect();
        Frame { w, h: v.len() as u32 / w, pixels: Pixels::F16(px), alpha_varies: false, baked: false }
    }

    /// The automatic range leaves the infinite background out.
    #[test]
    fn auto_range_ignores_infinity() {
        let f = frame(&[f32::INFINITY, 2.5, 40.0, 1e10, f32::NAN, 7.0], 3);
        assert_eq!(frame_range(&f), Some((2.5, 40.0)));
        assert_eq!(frame_range(&frame(&[f32::INFINITY; 4], 2)), None);
        // negative and zero depths keep their order (half floats compared on their bits)
        assert_eq!(frame_range(&frame(&[-3.0, 0.0, -0.5, 2.0, f32::NEG_INFINITY, 0.25], 3)), Some((-3.0, 2.0)));
        // other pixel formats: through `Frame::pixel`
        let u8f = Frame {
            w: 2,
            h: 1,
            pixels: Pixels::U8(vec![51, 0, 0, 255, 204, 0, 0, 255]),
            alpha_varies: false,
            baked: false,
        };
        assert_eq!(frame_range(&u8f), Some((0.2, 0.8)));
    }

    #[test]
    fn grey_is_white_near_black_far() {
        assert_eq!(shade(10.0, 10.0, 20.0, None, 0.0, 0.0), (1.0, None));
        assert_eq!(shade(20.0, 10.0, 20.0, None, 0.0, 0.0).0, 0.0);
        assert_eq!(shade(15.0, 10.0, 20.0, None, 0.0, 0.0).0, 0.5);
        assert_eq!(shade(f32::INFINITY, 10.0, 20.0, None, 0.0, 0.0).0, 0.0);
    }

    /// Blue in the focus zone, green in front, red behind; the edges blend over `soft`.
    #[test]
    fn zones_around_the_focus() {
        let z = |d: f32, soft: f32| shade(d, 0.0, 100.0, Some(50.0), 5.0, soft).1.unwrap();
        assert_eq!(z(50.0, 0.0), [0.0, 1.0, 0.0]);
        assert_eq!(z(40.0, 0.0), [1.0, 0.0, 0.0]);
        assert_eq!(z(60.0, 0.0), [0.0, 0.0, 1.0]);
        // soft edge: halfway at the zone's border, fully in focus well inside it
        let e = z(55.0, 1.0);
        assert!((e[1] - 0.5).abs() < 1e-6 && (e[2] - 0.5).abs() < 1e-6, "{e:?}");
        assert_eq!(z(50.0, 1.0), [0.0, 1.0, 0.0]);
        assert_eq!(z(39.0, 1.0), [1.0, 0.0, 0.0]);
    }

    #[test]
    fn depth_text() {
        assert_eq!(fmt_depth(12.34567), "12.35");
        assert_eq!(fmt_depth(0.012345), "0.01235");
        assert_eq!(fmt_depth(12345.6), "12346");
        assert_eq!(format!("{:+}", Num(2.5)), "+2.500");
        assert_eq!(format!("{:+}", Num(-2.5)), "-2.500");
    }
}
