//! Color tools opened from the CC button's menu: Levels and Curves (Photoshop-style), next to the
//! color correction. They work on the displayed values (after the view, before the clamp to the screen),
//! so a data AOV (depth, position…) shown in Raw keeps its real range: a Z pass at 0–5000 is levelled
//! like a beauty at 0–1.

use super::*;

/// Channel edited in the Levels and Curves windows: composite RGB, then R, G, B.
pub const CHANNELS: usize = 4;

/// Levels of one channel, in displayed values.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LevelsCh {
    pub in_black: f32,
    /// midtones: 1 = linear, > 1 brightens (Photoshop convention)
    pub gamma: f32,
    pub in_white: f32,
    pub out_black: f32,
    pub out_white: f32,
}

impl Default for LevelsCh {
    fn default() -> Self {
        LevelsCh { in_black: 0.0, gamma: 1.0, in_white: 1.0, out_black: 0.0, out_white: 1.0 }
    }
}

impl LevelsCh {
    pub fn is_identity(&self) -> bool {
        *self == LevelsCh::default()
    }

    /// Position (0..1 between the black and white points) of the midtone slider: 0.5 at gamma 1.
    pub fn mid_t(&self) -> f32 {
        0.5f32.powf(self.gamma)
    }

    pub fn set_mid_t(&mut self, t: f32) {
        let t = t.clamp(0.01, 0.99);
        self.gamma = (t.ln() / 0.5f32.ln()).clamp(0.1, 9.99);
    }

    /// Order of `tone::LevelsGpu`: input black, input white, gamma, output black, output white.
    pub fn gpu(&self) -> crate::tone::LevelsGpu {
        [self.in_black, self.in_white, self.gamma, self.out_black, self.out_white]
    }

    fn from_gpu(v: &[f64]) -> Option<LevelsCh> {
        let f = |i: usize| v.get(i).map(|x| *x as f32).filter(|x| x.is_finite());
        Some(LevelsCh {
            in_black: f(0)?,
            in_white: f(1)?,
            gamma: f(2)?.clamp(0.1, 9.99),
            out_black: f(3)?,
            out_white: f(4)?,
        })
    }
}

/// Points of a curve, x and y in 0..1 of the histogram range, sorted on x, ends included.
pub type CurvePoints = Vec<[f32; 2]>;

pub fn identity_curve() -> CurvePoints {
    vec![[0.0, 0.0], [1.0, 1.0]]
}

pub fn curve_is_identity(c: &CurvePoints) -> bool {
    c.iter().all(|p| (p[0] - p[1]).abs() < 1e-6)
        && c.first().map(|p| p[0] <= 1e-6).unwrap_or(true)
        && c.last().map(|p| p[0] >= 1.0 - 1e-6).unwrap_or(true)
}

/// Smooth curve through the points (monotone cubic, Fritsch–Carlson): no overshoot between points.
pub fn curve_eval(c: &[[f32; 2]], x: f32) -> f32 {
    let n = c.len();
    if n == 0 {
        return x;
    }
    if x <= c[0][0] {
        return c[0][1];
    }
    if x >= c[n - 1][0] {
        return c[n - 1][1];
    }
    if n == 2 {
        let t = (x - c[0][0]) / (c[1][0] - c[0][0]).max(1e-9);
        return c[0][1] + t * (c[1][1] - c[0][1]);
    }
    let d: Vec<f32> = (0..n - 1).map(|i| (c[i + 1][1] - c[i][1]) / (c[i + 1][0] - c[i][0]).max(1e-9)).collect();
    let mut m = vec![0f32; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        m[i] = if d[i - 1] * d[i] <= 0.0 { 0.0 } else { (d[i - 1] + d[i]) / 2.0 };
    }
    for i in 0..n - 1 {
        if d[i] == 0.0 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
        } else {
            let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
            let s = a * a + b * b;
            if s > 9.0 {
                let k = 3.0 / s.sqrt();
                m[i] = k * a * d[i];
                m[i + 1] = k * b * d[i];
            }
        }
    }
    let i = c.windows(2).position(|w| x < w[1][0]).unwrap_or(n - 2);
    let h = (c[i + 1][0] - c[i][0]).max(1e-9);
    let t = (x - c[i][0]) / h;
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * c[i][1]
        + (t3 - 2.0 * t2 + t) * h * m[i]
        + (-2.0 * t3 + 3.0 * t2) * c[i + 1][1]
        + (t3 - t2) * h * m[i + 1]
}

/// Histogram of the displayed image (values after the view, color correction included).
pub struct ToolHist {
    pub key: String,
    /// bins of R, G, B and of the composite (mean of the three), normalized to 0..1
    pub bins: [Vec<f32>; 4],
    /// range of the bins, in displayed values: 0..1, widened when the image goes beyond (data AOVs)
    pub lo: f32,
    pub hi: f32,
    /// covered range per channel (R, G, B, composite), ends without the 0.1 % extremes: for Auto
    pub covered: [(f32, f32); 4],
}

pub const HIST_BINS: usize = 256;

/// Windows opened from the CC button's menu and their settings.
pub struct ColorTools {
    /// windows open: Correction, Levels, Curves
    pub open: [bool; 3],
    pub levels: [LevelsCh; CHANNELS],
    pub curves: [CurvePoints; CHANNELS],
    /// channel shown in the Levels and Curves windows
    pub levels_ch: usize,
    pub curves_ch: usize,
    /// selected curve point (index in the shown channel)
    pub curve_sel: Option<usize>,
    /// histogram before the levels (Levels window) and after them, over 0..1 (Curves window)
    pub hist: Option<ToolHist>,
    pub curves_hist: Option<ToolHist>,
    /// displayed values sampled from the image (key: image, slot, view, correction sliders)
    pub samples: Option<(String, Vec<[f32; 3]>)>,
    /// a handle or a curve point is being dragged (Curves histogram updated at the release)
    pub dragging: bool,
    /// last levels and curves turned into a `Tone` (rebuilt only when they change)
    cache: std::sync::Mutex<Option<CachedTone>>,
}

struct CachedTone {
    levels: [LevelsCh; CHANNELS],
    curves: [CurvePoints; CHANNELS],
    tone: crate::tone::Tone,
}

/// Tone index (R, G, B, composite) of a window channel (composite, R, G, B).
fn tone_index(ch: usize) -> usize {
    if ch == 0 {
        3
    } else {
        ch - 1
    }
}

impl Default for ColorTools {
    fn default() -> Self {
        ColorTools {
            open: [false; 3],
            levels: [LevelsCh::default(); CHANNELS],
            curves: std::array::from_fn(|_| identity_curve()),
            levels_ch: 0,
            curves_ch: 0,
            curve_sel: None,
            hist: None,
            curves_hist: None,
            samples: None,
            dragging: false,
            cache: std::sync::Mutex::new(None),
        }
    }
}

impl ColorTools {
    pub fn levels_identity(&self) -> bool {
        self.levels.iter().all(|l| l.is_identity())
    }

    pub fn curves_identity(&self) -> bool {
        self.curves.iter().all(curve_is_identity)
    }

    pub fn reset_levels(&mut self) {
        self.levels = [LevelsCh::default(); CHANNELS];
    }

    pub fn reset_curves(&mut self) {
        self.curves = std::array::from_fn(|_| identity_curve());
        self.curve_sel = None;
    }

    /// Levels and curves for the viewer, export, scopes and color picker.
    pub fn tone(&self) -> crate::tone::Tone {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = cache.as_ref() {
            if c.levels == self.levels && c.curves == self.curves {
                return c.tone;
            }
        }
        let mut t = crate::tone::Tone {
            levels_on: !self.levels_identity(),
            curves_on: !self.curves_identity(),
            ..Default::default()
        };
        for ch in 0..CHANNELS {
            t.levels[tone_index(ch)] = self.levels[ch].gpu();
        }
        if t.curves_on {
            let n = crate::tone::TONE_LUT - 1;
            for (i, row) in t.curve.iter_mut().enumerate() {
                let x = i as f32 / n as f32;
                for ch in 0..CHANNELS {
                    row[tone_index(ch)] = curve_eval(&self.curves[ch], x);
                }
            }
        }
        *cache = Some(CachedTone { levels: self.levels, curves: self.curves.clone(), tone: t });
        t
    }

    /// Settings saved between launches: `cc/levels` (4 × 5 numbers), `cc/curves` (4 lists of [x, y]).
    pub fn load(settings: &crate::settings::Settings) -> ColorTools {
        let mut t = ColorTools::default();
        if let Some(v) = settings.get_value("cc/levels").and_then(|v| v.as_array()) {
            for (ch, l) in v.iter().take(CHANNELS).enumerate() {
                let nums: Vec<f64> =
                    l.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
                if let Some(l) = LevelsCh::from_gpu(&nums) {
                    t.levels[ch] = l;
                }
            }
        }
        if let Some(v) = settings.get_value("cc/curves").and_then(|v| v.as_array()) {
            for (ch, c) in v.iter().take(CHANNELS).enumerate() {
                let pts: CurvePoints = c
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| {
                                let p = p.as_array()?;
                                Some([p.first()?.as_f64()? as f32, p.get(1)?.as_f64()? as f32])
                            })
                            .filter(|p| p.iter().all(|x| (0.0..=1.0).contains(x)))
                            .collect()
                    })
                    .unwrap_or_default();
                // at least the two ends, in order
                if pts.len() >= 2 && pts.windows(2).all(|w| w[0][0] < w[1][0]) {
                    t.curves[ch] = pts;
                }
            }
        }
        t
    }

    pub fn save(&self, settings: &mut crate::settings::Settings) {
        let levels: Vec<serde_json::Value> = self.levels.iter().map(|l| serde_json::json!(l.gpu())).collect();
        let curves: Vec<serde_json::Value> = self.curves.iter().map(|c| serde_json::json!(c)).collect();
        settings.set("cc/levels", serde_json::Value::Array(levels));
        settings.set("cc/curves", serde_json::Value::Array(curves));
    }

    /// Auto: black and white points of the shown channel at the ends of the histogram's covered range, midtones back
    /// to the center between them.
    /// Computed once, on click, on the current frame.
    pub fn auto_levels(&mut self) {
        let Some(h) = &self.hist else { return };
        let ch = self.levels_ch;
        let (lo, hi) = if ch == 0 { h.covered[3] } else { h.covered[ch - 1] };
        if hi > lo {
            let l = &mut self.levels[ch];
            l.in_black = lo;
            l.in_white = hi;
            l.gamma = 1.0;
        }
    }
}

impl App {
    /// Slot whose histogram is shown: the one seen (B in B mode, otherwise A).
    fn tools_slot(&self) -> usize {
        if self.cmp.mode == Mode::B && self.b.is_some() {
            1
        } else {
            0
        }
    }

    /// Recomputes the tools' histograms when the displayed image changed (only while a window that shows them
    /// is open, and not during playback: the windows keep the last ones, the image itself is corrected on the GPU).
    /// The displayed values are sampled once per image; moving the levels only rebins the Curves histogram.
    pub fn update_tools_hist(&mut self) {
        if !self.cc.tools.open[1] && !self.cc.tools.open[2] {
            self.cc.tools.hist = None;
            self.cc.tools.curves_hist = None;
            self.cc.tools.samples = None;
            return;
        }
        if self.play.playing && self.cc.tools.hist.is_some() {
            return;
        }
        let which = self.tools_slot();
        let Some(c) = (if which == 0 { self.a.as_ref() } else { self.b.as_ref() }) else {
            self.cc.tools.hist = None;
            self.cc.tools.curves_hist = None;
            self.cc.tools.samples = None;
            return;
        };
        let Some(img) = self.view.shown[which].clone() else { return };
        let on = self.cc.on;
        let slot_on = self.cc_slot(which);
        // histogram of the Levels window: before the levels (correction sliders only)
        let sliders = (on[0] && slot_on).then_some(self.cc.grade).filter(|g| !g.is_identity());
        let key = format!(
            "{which}:{:p}:{:?}:{}:{}:{:?}",
            Arc::as_ptr(&img),
            sliders.map(|g| [g.saturation, g.contrast, g.gamma, g.gain, g.offset, g.tint]),
            c.colorspace,
            c.view,
            c.layer
        );
        if self.cc.tools.samples.as_ref().map(|s| s.0 != key).unwrap_or(true) {
            let cfg = config();
            // sample grid: enough for a 256-bin histogram, cheap on a 4K frame
            let (cols, rows) = (img.w.clamp(1, 320), img.h.clamp(1, 180));
            let mut vals: Vec<[f32; 3]> = Vec::with_capacity((cols * rows) as usize);
            for j in 0..rows {
                let y = ((j as f32 + 0.5) * img.h as f32 / rows as f32) as u32;
                for i in 0..cols {
                    let x = ((i as f32 + 0.5) * img.w as f32 / cols as f32) as u32;
                    let p = img.pixel(x, y);
                    let d = if img.baked {
                        [p[0], p[1], p[2]]
                    } else {
                        cfg.apply_graded(&c.transform, [p[0], p[1], p[2]], sliders.as_ref())
                    };
                    if d.iter().all(|v| v.is_finite()) {
                        vals.push(d);
                    }
                }
            }
            self.cc.tools.hist = Some(build_hist(key.clone(), &vals));
            self.cc.tools.samples = Some((key.clone(), vals));
            self.cc.tools.curves_hist = None;
        }
        // Curves window: after the levels, over 0..1 (the curves' range)
        let mut levels = self.cc.tools.tone().levels_only();
        levels.levels_on &= on[1] && slot_on;
        let ckey = format!("{key}:{levels:?}");
        let stale = self.cc.tools.curves_hist.as_ref().map(|h| h.key != ckey).unwrap_or(true);
        let have = self.cc.tools.curves_hist.is_some();
        if self.cc.tools.open[2] && stale && !(have && self.cc.tools.dragging) {
            if let Some((_, vals)) = self.cc.tools.samples.as_ref() {
                let after: Vec<[f32; 3]> =
                    if levels.levels_on { vals.iter().map(|v| levels.apply(*v)).collect() } else { vals.clone() };
                self.cc.tools.curves_hist = Some(build_hist_in(ckey, &after, Some((0.0, 1.0))));
            }
        }
    }
}

/// Histogram of displayed values: range 0..1 widened to the values' range, 0.1 % clipped at each end.
pub fn build_hist(key: String, vals: &[[f32; 3]]) -> ToolHist {
    build_hist_in(key, vals, None)
}

/// Histogram over a fixed range (`range`), or over 0..1 widened to the values.
pub fn build_hist_in(key: String, vals: &[[f32; 3]], range: Option<(f32, f32)>) -> ToolHist {
    let comp = |p: &[f32; 3]| (p[0] + p[1] + p[2]) / 3.0;
    let mut per: [Vec<f32>; 4] = Default::default();
    for p in vals {
        for k in 0..3 {
            per[k].push(p[k]);
        }
        per[3].push(comp(p));
    }
    let mut covered = [(0.0f32, 1.0f32); 4];
    for (k, v) in per.iter_mut().enumerate() {
        // fixed range (Curves window): the covered range isn't used, no sort
        if v.is_empty() || range.is_some() {
            continue;
        }
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = v.len();
        let cut = n / 1000;
        covered[k] = (v[cut], v[n - 1 - cut]);
    }
    let (lo, hi) = range.unwrap_or_else(|| {
        (covered.iter().map(|c| c.0).fold(0.0f32, f32::min), covered.iter().map(|c| c.1).fold(1.0f32, f32::max))
    });
    let span = (hi - lo).max(1e-9);
    let mut bins: [Vec<f32>; 4] = std::array::from_fn(|_| vec![0f32; HIST_BINS]);
    for (k, v) in per.iter().enumerate() {
        for x in v {
            let i = (((x - lo) / span) * (HIST_BINS - 1) as f32).round();
            if (0.0..HIST_BINS as f32).contains(&i) {
                bins[k][i as usize] += 1.0;
            }
        }
        // normalized on the 99th percentile of bins: an isolated peak doesn't crush the rest
        let mut s = bins[k].clone();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let top = s[(HIST_BINS * 99) / 100].max(1.0);
        for b in bins[k].iter_mut() {
            *b = (*b / top).min(1.0);
        }
    }
    ToolHist { key, bins, lo, hi, covered }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_identity_and_mid() {
        let l = LevelsCh::default();
        assert!((crate::tone::level(0.3, &l.gpu()) - 0.3).abs() < 1e-6);
        assert!((l.mid_t() - 0.5).abs() < 1e-6);
        let mut l = LevelsCh { in_black: 0.0, in_white: 5000.0, ..Default::default() };
        assert!((crate::tone::level(2500.0, &l.gpu()) - 0.5).abs() < 1e-6);
        l.set_mid_t(0.25);
        assert!((l.gamma - 2.0).abs() < 1e-4);
    }

    /// Auto sets the whole input of the shown channel: the midtones go back to the center of its new range.
    #[test]
    fn auto_levels_centers_the_midtones() {
        let mut t = ColorTools::default();
        t.levels[0].set_mid_t(0.2);
        t.levels[2].set_mid_t(0.3);
        let other = t.levels[2];
        t.hist = Some(ToolHist { covered: [(0.1, 0.9); 4], ..build_hist(String::new(), &[[0.5; 3]]) });
        t.auto_levels();
        let l = t.levels[0];
        assert_eq!((l.in_black, l.in_white, l.gamma, l.mid_t()), (0.1, 0.9, 1.0, 0.5));
        assert_eq!(t.levels[2], other);
    }

    #[test]
    fn curve_through_points_without_overshoot() {
        let c = vec![[0.0, 0.0], [0.25, 0.15], [0.75, 0.9], [1.0, 1.0]];
        for p in &c {
            assert!((curve_eval(&c, p[0]) - p[1]).abs() < 1e-5);
        }
        let mut last = 0.0;
        for i in 0..=100 {
            let y = curve_eval(&c, i as f32 / 100.0);
            assert!(y >= last - 1e-6 && (0.0..=1.0).contains(&y));
            last = y;
        }
        assert!(curve_is_identity(&identity_curve()));
    }

    #[test]
    fn hist_range_follows_depth_values() {
        let vals: Vec<[f32; 3]> = (0..10_000).map(|i| [i as f32 * 0.5; 3]).collect();
        let h = build_hist(String::new(), &vals);
        assert_eq!(h.lo, 0.0);
        assert!(h.hi > 4900.0 && h.hi <= 5000.0);
        assert!(h.covered[3].1 > 4900.0);
    }
}
