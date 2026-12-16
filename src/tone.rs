//! Levels and curves (Niveaux / Courbes windows): applied to the displayed values, after the view
//! conversion and before the clamp to the screen, like in Photoshop. A data AOV shown in Raw keeps its real
//! range, so a depth pass at 0–5000 is levelled like a beauty at 0–1. Same math as `tone()` in viewer.wgsl.
//!
//! Order: levels of R, G, B, then composite levels; then curves of R, G, B, then the composite curve.
//! Infinite / NaN values (AOV backgrounds) are left as they are.

/// Samples of the curves table over 0..1 (linear interpolation between them, on the CPU and the GPU).
pub const TONE_LUT: usize = 128;

/// Levels of one channel: input black, input white, midtone gamma, output black, output white.
pub type LevelsGpu = [f32; 5];

pub const LEVELS_IDENTITY: LevelsGpu = [0.0, 1.0, 1.0, 0.0, 1.0];

#[derive(Clone, Copy, PartialEq)]
pub struct Tone {
    /// levels of R, G, B and of the composite
    pub levels: [LevelsGpu; 4],
    pub levels_on: bool,
    /// curves sampled over 0..1: per sample R, G, B, composite
    pub curve: [[f32; 4]; TONE_LUT],
    pub curves_on: bool,
}

impl Default for Tone {
    fn default() -> Self {
        Tone {
            levels: [LEVELS_IDENTITY; 4],
            levels_on: false,
            curve: std::array::from_fn(|i| [i as f32 / (TONE_LUT - 1) as f32; 4]),
            curves_on: false,
        }
    }
}

/// Short: the curves table is summed (keys of the scopes and histograms are built from it each frame).
impl std::fmt::Debug for Tone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.is_identity() {
            return write!(f, "Tone(identity)");
        }
        let sum: f64 = self
            .curve
            .iter()
            .enumerate()
            .map(|(i, c)| (i + 1) as f64 * (c[0] + 2.0 * c[1] + 3.0 * c[2] + 4.0 * c[3]) as f64)
            .sum();
        write!(f, "Tone({}:{:?} {}:{sum})", self.levels_on, self.levels, self.curves_on)
    }
}

/// Levels of one value.
/// Neutral levels leave the value as it is (no clamp to 0..1: a depth value levelled on the composite only
/// must not be clipped by the channel's untouched levels first).
pub fn level(x: f32, l: &LevelsGpu) -> f32 {
    if *l == LEVELS_IDENTITY {
        return x;
    }
    let [b, w, g, ob, ow] = *l;
    let t = ((x - b) / (w - b).max(1e-12)).clamp(0.0, 1.0);
    let t = t.powf(1.0 / g.max(0.01));
    ob + t * (ow - ob)
}

impl Tone {
    pub fn is_identity(&self) -> bool {
        !self.levels_on && !self.curves_on
    }

    /// Curve `k` (0 R, 1 G, 2 B, 3 composite) at `x`. Outside 0..1 the curve continues parallel to the
    /// diagonal from its end (values above 1 of a HDR or data image aren't flattened).
    pub fn curve_at(&self, x: f32, k: usize) -> f32 {
        let n = TONE_LUT - 1;
        if x <= 0.0 {
            return x + self.curve[0][k];
        }
        if x >= 1.0 {
            return x - 1.0 + self.curve[n][k];
        }
        let u = x * n as f32;
        let i = (u as usize).min(n - 1);
        let f = u - i as f32;
        self.curve[i][k] + (self.curve[i + 1][k] - self.curve[i][k]) * f
    }

    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        if self.is_identity() || rgb.iter().any(|x| !x.is_finite()) {
            return rgb;
        }
        let mut v = rgb;
        if self.levels_on {
            for (k, x) in v.iter_mut().enumerate() {
                *x = level(level(*x, &self.levels[k]), &self.levels[3]);
            }
        }
        if self.curves_on {
            for (k, x) in v.iter_mut().enumerate() {
                *x = self.curve_at(self.curve_at(*x, k), 3);
            }
        }
        v
    }

    /// Only the levels (histogram of the Curves window: values after the levels).
    pub fn levels_only(&self) -> Tone {
        Tone { curves_on: false, ..*self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_infinite_values() {
        let t = Tone::default();
        assert_eq!(t.apply([0.2, 3.0, -1.0]), [0.2, 3.0, -1.0]);
        let t = Tone { levels_on: true, levels: [[0.0, 2.0, 1.0, 0.0, 1.0]; 4], ..Tone::default() };
        let v = t.apply([f32::INFINITY, 0.5, 0.5]);
        assert!(v[0].is_infinite());
    }

    #[test]
    fn depth_levels_to_0_1() {
        let mut t = Tone { levels_on: true, ..Tone::default() };
        t.levels[3] = [100.0, 4800.0, 1.0, 0.0, 1.0];
        let v = t.apply([100.0, 2450.0, 4800.0]);
        assert!(v[0].abs() < 1e-6 && (v[1] - 0.5).abs() < 1e-5 && (v[2] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn curve_table_and_extension() {
        let mut t = Tone { curves_on: true, ..Tone::default() };
        for (i, c) in t.curve.iter_mut().enumerate() {
            c[3] = (i as f32 / (TONE_LUT - 1) as f32).powf(0.5);
        }
        assert!((t.curve_at(0.25, 3) - 0.5).abs() < 0.01);
        assert!((t.curve_at(2.0, 3) - 2.0).abs() < 1e-6);
        assert!((t.curve_at(0.25, 0) - 0.25).abs() < 1e-6);
    }
}
