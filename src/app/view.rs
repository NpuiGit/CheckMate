//! Viewer: zoom, channels, HUD, slot size and pixel aspect ratio.

use super::*;

/// Viewer: zoom, pan, channels, HUD, zebras, displayed images.
pub struct ViewState {
    pub zoom: f32,
    pub pan: egui::Vec2,
    pub need_fit: bool,
    pub fit_auto: bool,
    pub fit_vp: egui::Vec2,
    /// zoom that would fit the image in the current viewport (updated by the viewer each frame)
    pub fit_zoom: f32,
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
    pub shown: [Option<Arc<Frame>>; 2],
    /// viewer area on screen (points), for the viewport copy
    pub rect: egui::Rect,
    /// viewport copy asked: area to crop (points) and the window screenshot once it arrives
    pub shot: Option<(egui::Rect, Arc<std::sync::Mutex<Option<Arc<egui::ColorImage>>>>)>,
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
        self.disp_size(0).or_else(|| self.disp_size(1)).unwrap_or((1920.0, 1080.0))
    }
    /// Place of a slot in the display space [x, y, w, h]: A fills it; B too if it has the same
    /// proportions, otherwise B is centered without distortion.
    pub fn slot_rect(&self, which: usize) -> [f32; 4] {
        let (bw, bh) = self.base_size();
        let full = [0.0, 0.0, bw, bh];
        if which == 0 {
            return full;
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
    pub(super) fn restore_par(&self, c: &mut ClipState) {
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

/// Pan after a zoom from `z0` to `z1`, `pan` being the pan the zoom anchor gives. On a zoom out, the pan
/// shrinks toward the center in proportion to the way left to the fit zoom: far from it the zoom
/// still follows the mouse, it reaches the center at the fit zoom and stays centered below it.
pub fn recentered_pan(pan: egui::Vec2, z0: f32, z1: f32, fit: f32) -> egui::Vec2 {
    if z1 >= z0 {
        pan
    } else if z1 <= fit {
        egui::Vec2::ZERO
    } else {
        pan * ((z1 - fit) / (z0 - fit))
    }
}

impl App {
    /// Zoom `z` around the view's center: the center of the displayed image stays in the center.
    pub fn zoom_center(&mut self, z: f32) {
        let z0 = self.view.zoom.max(1e-6);
        self.view.pan *= z / z0;
        self.recenter_after_zoom(z0, z);
        self.view.zoom = z;
        self.view.fit_auto = false;
    }

    /// With the setting on, a zoom out from `z0` to `z1` moves the pan toward the center.
    pub fn recenter_after_zoom(&mut self, z0: f32, z1: f32) {
        if z1 < z0 && self.settings.get_bool(RECENTER_KEY, false) {
            self.view.pan = recentered_pan(self.view.pan, z0, z1, self.view.fit_zoom);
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
    use egui::vec2;

    #[test]
    fn zoom_out_reaches_the_center_at_the_fit_zoom() {
        let pan = vec2(300.0, -120.0);
        // zoom in: unchanged
        assert_eq!(recentered_pan(pan, 1.0, 2.0, 0.5), pan);
        // zoom out far from the fit zoom: barely moved
        let far = recentered_pan(pan, 8.0, 7.0, 0.5);
        assert!(far.x > 250.0 && far.x < 300.0);
        // halfway to the fit zoom: halfway to the center
        assert_eq!(recentered_pan(pan, 1.5, 1.0, 0.5), pan * 0.5);
        // at or below the fit zoom: centered
        assert_eq!(recentered_pan(pan, 1.0, 0.5, 0.5), egui::Vec2::ZERO);
        assert_eq!(recentered_pan(pan, 0.4, 0.3, 0.5), egui::Vec2::ZERO);
    }
}
