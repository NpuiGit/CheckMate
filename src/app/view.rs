//! Viewer: zoom, channels, HUD, slot size and pixel aspect ratio.

use super::*;

/// Viewer: zoom, pan, channels, HUD, zebras, displayed images.
pub struct ViewState {
    pub zoom: f32,
    pub pan: egui::Vec2,
    pub need_fit: bool,
    /// slots the right-click menu of the viewer is about
    pub menu_slots: Vec<usize>,
    pub fit_auto: bool,
    pub fit_vp: egui::Vec2,
    /// size of the first viewport and of the displayed image (updated by the viewer each frame)
    pub vp_size: egui::Vec2,
    pub content: egui::Vec2,
    pub size: egui::Vec2,
    /// channels shown in the viewer (R G B A bits, 0 = all), on A and B
    pub chan: u8,
    pub hud: bool,
    /// H: all / frame number only (plate info hidden) / nothing
    pub hud_info: bool,
    /// show a timecode instead of the frame number
    pub show_tc: bool,
    /// zebras on values above 1
    pub zebra_on: bool,
    /// 1 animated zebras, 2 solid fuchsia (right-click the button)
    pub zebra_style: u8,
    /// zebras on clipped highlights / clipped blacks (right-click menu)
    pub zebra_high: bool,
    pub zebra_low: bool,
    pub drag: Option<&'static str>,
    /// exact image shown in each slot
    pub shown: [Option<Arc<Frame>>; 2],
    /// movie being dragged: keyframe displayed instead of `shown`. Only to look at: the color picker, the scopes,
    /// copies and exports never use it
    pub approx: [Option<Arc<Frame>>; 2],
    /// viewer area on screen (points), for the viewport copy
    pub rect: egui::Rect,
    /// viewport copy asked: area to crop (points) and the window screenshot once it arrives
    pub shot: Option<(egui::Rect, Arc<std::sync::Mutex<Option<Arc<egui::ColorImage>>>>)>,
    /// viewport copy asked over an approximate image: done once the exact one is there
    pub shot_late: bool,
    /// image being prepared for the clipboard, with the message to show then
    pub copying: Option<Task<Option<(egui::ColorImage, String)>>>,
    /// copy button: false viewport as displayed (Ctrl+C), true image at 100 % (Ctrl+Shift+C)
    pub copy_full: bool,
}

impl App {
    // ============================================================ pixel aspect ratio
    /// Display size (square pixels) of a slot: width × PAR.
    pub fn disp_size(&self, which: usize) -> Option<(f32, f32)> {
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() }?;
        let (w, h) = if let Some(f) = &self.view.shown[which] {
            (f.w, f.h)
        } else if let Some(s) = *c.shared.size.lock() {
            s
        } else if let Some(m) = &c.shared.movie {
            (m.width, m.height)
        } else {
            return None;
        };
        Some((w as f32 * c.par(), h as f32))
    }
    /// Viewer reference size (A desqueezed).
    pub fn base_size(&self) -> (f32, f32) {
        if self.asm.on {
            return self.asm.base_size();
        }
        self.disp_size(0).or_else(|| self.disp_size(1)).unwrap_or((1920.0, 1080.0))
    }
    /// Place of a slot in the display space [x, y, w, h]: A fills it; B too if it has the same
    /// proportions, otherwise B is centered without distortion.
    pub fn slot_rect(&self, which: usize) -> [f32; 4] {
        let (bw, bh) = self.base_size();
        let full = [0.0, 0.0, bw, bh];
        if which == 0 {
            return if self.asm.on { self.asm_rect() } else { full };
        }
        let Some((w, h)) = self.disp_size(1) else { return full };
        let (ra, rb) = (bw / bh, w / h);
        if (rb / ra - 1.0).abs() < 0.01 {
            return full;
        }
        if rb > ra {
            let hh = bw / rb;
            [0.0, (bh - hh) / 2.0, bw, hh]
        } else {
            let ww = bh * rb;
            [(bw - ww) / 2.0, 0.0, ww, bh]
        }
    }
    /// Forces (or returns to automatic with None) a slot's pixel aspect ratio; remembered per media.
    pub fn set_par(&mut self, which: usize, v: Option<f32>) {
        let Some(c) = (if which == 0 { self.a.as_mut() } else { self.b.as_mut() }) else { return };
        c.par_over = v.filter(|p| p.is_finite() && *p > 0.05 && *p < 20.0);
        let key = c.media_key();
        let mut map = self.settings.get_value("par_overrides").and_then(|v| v.as_object().cloned()).unwrap_or_default();
        match c.par_over {
            Some(p) => {
                map.insert(key, serde_json::json!(p));
            }
            None => {
                map.remove(&key);
            }
        }
        self.settings.set("par_overrides", serde_json::Value::Object(map));
        self.settings.save();
        self.view.need_fit = true;
    }
    /// Pixel ratio remembered for the media; none while the Pxl menu is hidden (Settings > A-B bar).
    pub(super) fn restore_par(&self, c: &mut ClipState) {
        if !self.slot_menu_shown(SlotMenu::Par) {
            c.par_over = None;
            return;
        }
        let key = c.media_key();
        c.par_over = self
            .settings
            .get_value("par_overrides")
            .and_then(|v| v.get(&key).and_then(|x| x.as_f64()))
            .map(|x| x as f32);
    }
}

/// Setting: zooming out brings the image back to the center (off by default).
pub const RECENTER_KEY: &str = "view/recenter_zoom_out";

/// Pan after a zoom out from `z0` to `z1`: `prev` is the pan before the zoom, `pan` the one the zoom anchor
/// gives; `vp` is the viewport size, `content` the image size (image pixels). Axis by axis, the offset of the
/// image's center is kept under a limit that eases from the largest gap-free offset (zoomed in twice past
/// the fit) down to 0, with a zero slope, when the image fits the viewport:
/// - inside that limit, the anchored zoom is followed far from it and damped as the offset gets close to it,
///   so the image starts drifting toward the center gently instead of stopping on an edge, and lands in the
///   center without a jolt when it fits;
/// - past it (an edge panned inside the viewport, or an image smaller than the viewport and off center),
///   the excess shrinks by at most what this zoom step moves the image's edges, so the image never slides
///   faster than it shrinks.
pub fn recentered_pan(
    prev: egui::Vec2,
    pan: egui::Vec2,
    z0: f32,
    z1: f32,
    vp: egui::Vec2,
    content: egui::Vec2,
) -> egui::Vec2 {
    if z1 >= z0 {
        return pan;
    }
    let axis = |p0: f32, p: f32, v: f32, c: f32| {
        let (l0, l1) = (recenter_limit(z0, v, c), recenter_limit(z1, v, c));
        // (a hair of slack: the damped offset approaches the limit, rounding can put it a bit past)
        if l0 > 0.0 && p0.abs() <= l0 * 1.0001 {
            if l1 <= 0.0 {
                return 0.0;
            }
            return damped_offset(p0 / l0, p / l1 - p0 / l0) * l1;
        }
        let excess = p.abs() - l1;
        if excess <= 0.0 {
            return p;
        }
        // how far this zoom step moves each edge of the image toward its center
        let step = (z0 - z1) * c / 2.0;
        p.signum() * (l1 + (excess - step).max(0.0))
    };
    egui::vec2(axis(prev.x, pan.x, vp.x, content.x), axis(prev.y, pan.y, vp.y, content.y))
}

/// Largest offset of the image's center allowed at zoom `z` (viewport `v`, image `c` pixels, one axis): the
/// gap-free offset from twice the fit zoom up, eased to 0 at the fit zoom with a zero slope (smoothstep), so
/// the slide toward the center slows down as it ends instead of stopping dead.
fn recenter_limit(z: f32, v: f32, c: f32) -> f32 {
    let fit = v / c.max(1.0);
    let free = ((c * z - v) / 2.0).max(0.0);
    let t = ((z - fit) / fit.max(1e-6)).clamp(0.0, 1.0);
    free * t * t * (3.0 - 2.0 * t)
}

/// Offset relative to the limit (`q`, 1 = on the limit) after the anchored zoom moved it by `dq`. A move
/// toward the center is kept; a move away from it is damped by how close it gets to the limit
/// (dq' = dq · (1 − |q|), solved over the step), so it never reaches the limit.
fn damped_offset(q: f32, dq: f32) -> f32 {
    // from the center, a move of `d` ends at 1 − e^(−|d|) on its side
    let from_center = |d: f32| d.signum() * (1.0 - (-d.abs()).exp());
    if q * dq < 0.0 {
        let q1 = q + dq;
        // toward the center; what goes past it is damped on the other side
        return if q1 * q >= 0.0 { q1 } else { from_center(q1) };
    }
    if q == 0.0 {
        return from_center(dq);
    }
    q.signum() * (1.0 - (1.0 - q.abs()) * (-dq.abs()).exp())
}

impl App {
    /// Zoom `z` around the view's center: the center of the displayed image stays in the center.
    pub fn zoom_center(&mut self, z: f32) {
        let z0 = self.view.zoom.max(1e-6);
        let prev = self.view.pan;
        self.view.pan *= z / z0;
        self.recenter_after_zoom(prev, z0, z);
        self.view.zoom = z;
        self.view.fit_auto = false;
    }

    /// With the setting on, a zoom out from `z0` to `z1` moves the pan toward the center; `prev` is the pan
    /// before the zoom.
    pub fn recenter_after_zoom(&mut self, prev: egui::Vec2, z0: f32, z1: f32) {
        if z1 < z0 && self.settings.get_bool(RECENTER_KEY, false) {
            let v = &self.view;
            self.view.pan = recentered_pan(prev, v.pan, z0, z1, v.vp_size, v.content);
        }
    }

    /// On-screen info: all -> frame number only -> nothing -> all.
    pub fn cycle_hud(&mut self) {
        if self.view.hud && self.view.hud_info {
            self.view.hud_info = false;
        } else if self.view.hud {
            self.view.hud = false;
        } else {
            self.view.hud = true;
            self.view.hud_info = true;
        }
    }

    /// Channels shown: RGB -> A -> checkerboard -> RGB.
    pub fn cycle_alpha_view(&mut self) {
        self.view.chan = match self.view.chan {
            8 => 16,
            16 => 0,
            _ => 8,
        };
    }
}

// ====================================================================== hotkeys
use egui::Key;

pub const HK_FIT: Action =
    Action::new("view.fit", Group::View, "Adapter à la fenêtre", &[plain(Key::F)], |app, _| app.view.need_fit = true);
pub const HK_ZOOM_100: Action =
    Action::new("view.zoom_100", Group::View, "Zoom 100 %", &[plain(Key::Num1)], |app, _| app.zoom_center(1.0));
pub const HK_ZOOM_200: Action =
    Action::new("view.zoom_200", Group::View, "Zoom 200 %", &[plain(Key::Num2)], |app, _| app.zoom_center(2.0));
pub const HK_HUD: Action = Action::new(
    "view.hud",
    Group::View,
    "Infos à l'écran : tout → n° de frame → rien",
    &[plain(Key::H)],
    |app, _| app.cycle_hud(),
);
pub const HK_ALPHA: Action =
    Action::new("view.alpha", Group::View, "Alterner RVB → A → damier", &[plain(Key::A)], |app, _| {
        app.cycle_alpha_view()
    });

pub(super) const ACTIONS: &[Action] = &[HK_FIT, HK_ZOOM_100, HK_ZOOM_200, HK_HUD, HK_ALPHA];

#[cfg(test)]
mod tests {
    use super::recentered_pan;
    use egui::{vec2, Vec2};

    const VP: Vec2 = Vec2::new(1000.0, 500.0);
    const IMG: Vec2 = Vec2::new(2000.0, 1000.0);

    /// Wheel zoom out by 5 % steps from `z` under the cursor `a` (offset from the viewport's center),
    /// starting at `pan`: per step, the zoom, the pan and how far the point under the cursor drifted.
    fn zoom_out(mut pan: Vec2, mut z: f32, a: Vec2) -> Vec<(f32, Vec2, Vec2)> {
        let mut out = Vec::new();
        while z > 0.2 {
            let z1 = z * 0.95;
            let anchored = a + (pan - a) * (z1 / z);
            let p = recentered_pan(pan, anchored, z, z1, VP, IMG);
            out.push((z1, p, p - anchored));
            pan = p;
            z = z1;
        }
        out
    }

    #[test]
    fn zoom_in_is_unchanged() {
        let pan = vec2(300.0, -120.0);
        assert_eq!(recentered_pan(pan, pan, 1.0, 2.0, VP, IMG), pan);
    }

    #[test]
    fn far_from_the_fit_the_zoom_stays_anchored() {
        // zoom 4, fit 0.5: a 5 % step under the cursor barely drifts
        let (prev, a) = (vec2(100.0, 0.0), vec2(300.0, 0.0));
        let anchored = a + (prev - a) * 0.95;
        let p = recentered_pan(prev, anchored, 4.0, 3.8, VP, IMG);
        assert!((p - anchored).length() < 1.0, "{p:?} vs {anchored:?}");
    }

    #[test]
    fn no_gap_and_centered_when_it_fits() {
        for a in [vec2(450.0, 200.0), vec2(-480.0, 10.0), vec2(0.0, -240.0)] {
            let steps = zoom_out(Vec2::ZERO, 2.0, a);
            for &(z, p, _) in steps.iter().filter(|s| s.0 > 0.5) {
                let free = (IMG * z - VP) / 2.0;
                assert!(p.x.abs() <= free.x + 1e-3 && p.y.abs() <= free.y + 1e-3, "gap at zoom {z}: {p:?}");
            }
            // fit at zoom 0.5 on both axes: the first step past it lands in the center
            let fitted = steps.iter().find(|s| s.0 <= 0.5).unwrap();
            assert_eq!(fitted.1, Vec2::ZERO, "{a:?}");
        }
    }

    #[test]
    fn the_drift_toward_the_center_has_no_jolt() {
        // the point under the cursor starts and stops drifting gradually: from one 5 % step to the next,
        // its drift changes by a few pixels, never by a jump (the hard edge stop gave about 30 px)
        let steps = zoom_out(Vec2::ZERO, 2.0, vec2(450.0, 200.0));
        for w in steps.windows(2) {
            let jolt = (w[1].2 - w[0].2).length();
            assert!(jolt < 8.0, "zoom {}: drift {:?} -> {:?}", w[1].0, w[0].2, w[1].2);
        }
    }

    #[test]
    fn a_gap_shrinks_no_faster_than_the_image() {
        // image smaller than the viewport and off center: a 10 % step moves its edges by 90 px at most
        let p = recentered_pan(vec2(300.0, 0.0), vec2(300.0 * 0.9, 0.0), 0.4, 0.36, VP, IMG);
        assert!((p.x - (270.0 - 40.0)).abs() < 1e-3, "{p:?}");
    }

    #[test]
    fn zooming_out_ends_centered() {
        let steps = zoom_out(vec2(700.0, -300.0), 2.0, Vec2::ZERO);
        assert_eq!(steps.last().unwrap().1, Vec2::ZERO);
    }
}
