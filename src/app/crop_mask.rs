//! Crop mask: darkens what lies outside a delivery aspect ratio (16:9, 9:16, 1:1, 4:5…) to preview a reframe.
//!
//! The frame is the largest rectangle of the chosen ratio inside the image, shrunk by its zoom (a tighter reframe:
//! ×2 keeps half the width and height), centered, then moved by an offset. Offsets and zoom are kept per shot and per
//! ratio, the offset as a fraction of the free travel (-1 = left / top edge, 1 = right / bottom edge), so they hold for every version and format of the shot (EXR, JPG, MP4…) whatever its
//! resolution. Display only: the mask is drawn over the viewer and burned into the off-screen renders that ask for it
//! (`Snap::crop`).

use super::*;
use egui::Key;
use regex::Regex;
use std::sync::OnceLock;

/// Preset ratios: label and width / height. The last entry of the menu is the custom ratio.
pub const CROP_RATIOS: [(&str, f32); 7] = [
    ("16:9", 16.0 / 9.0),
    ("9:16", 9.0 / 16.0),
    ("1:1", 1.0),
    ("4:5", 4.0 / 5.0),
    ("4:3", 4.0 / 3.0),
    ("2.39:1", 2.39),
    ("1.85:1", 1.85),
];
/// Index of the custom ratio (after the presets).
pub const CROP_CUSTOM: usize = CROP_RATIOS.len();

/// Crop mask state (toolbar button, right-click menu).
pub struct CropMask {
    pub on: bool,
    /// chosen ratio: index in `CROP_RATIOS`, or `CROP_CUSTOM`
    pub ratio: usize,
    /// custom ratio, width and height (e.g. 21 × 9)
    pub custom: [f32; 2],
    /// opacity of the area outside the frame, 0 (frame line only) to 1 (solid color)
    pub opacity: f32,
    /// mask color (black by default)
    pub color: [u8; 3],
    /// custom color of the menu (last swatch), kept apart from the presets
    pub custom_color: [u8; 3],
    /// placement of the current shot: ratio key -> [x, y, zoom], offset in -1..1, zoom in 1..`CROP_ZOOM_MAX`
    /// (loaded with the shot, see `crop_shot_key`)
    offsets: HashMap<String, [f32; 3]>,
    /// shot the offsets belong to
    shot: String,
    /// A's version path when `shot` was computed: the key is only rebuilt when A changes
    src: Option<PathBuf>,
}

impl CropMask {
    pub fn from_settings(s: &Settings) -> Self {
        let ratio = s.get_i64("crop/ratio", 0).clamp(0, CROP_CUSTOM as i64) as usize;
        let cw = s.get_f64("crop/custom_w", 21.0) as f32;
        let ch = s.get_f64("crop/custom_h", 9.0) as f32;
        CropMask {
            on: false,
            ratio,
            custom: [cw.clamp(0.01, 1000.0), ch.clamp(0.01, 1000.0)],
            opacity: s.get_f64("crop/opacity", 0.5).clamp(0.0, 1.0) as f32,
            color: crate::annotations::parse_color(&s.get_str("crop/color", "#000000")),
            custom_color: crate::annotations::parse_color(&s.get_str("crop/custom_color", "#ff8c00")),
            offsets: HashMap::new(),
            shot: String::new(),
            src: None,
        }
    }

    /// Width / height of the chosen ratio.
    pub fn aspect(&self) -> f32 {
        match CROP_RATIOS.get(self.ratio) {
            Some((_, r)) => *r,
            None => self.custom[0].max(0.01) / self.custom[1].max(0.01),
        }
    }

    /// Short label of the chosen ratio ("4:5", "21:9"…).
    pub fn label(&self) -> String {
        match CROP_RATIOS.get(self.ratio) {
            Some((l, _)) => l.to_string(),
            None => format!("{}:{}", num(self.custom[0]), num(self.custom[1])),
        }
    }

    /// Key the offset of the chosen ratio is stored under: its label (a custom ratio has its own per value).
    fn ratio_key(&self) -> String {
        self.label()
    }

    /// Placement of the chosen ratio for the current shot: offset x, y (0, 0 = centered) and zoom (1 = largest frame).
    pub fn place(&self) -> [f32; 3] {
        self.offsets.get(&self.ratio_key()).copied().unwrap_or([0.0, 0.0, 1.0])
    }

    /// Zoom of the frame for the current shot and ratio (1 = largest frame).
    pub fn zoom(&self) -> f32 {
        self.place()[2]
    }

    /// Label shown in the frame: the ratio, and its zoom when tighter than the largest frame ("4:5 ×1.5").
    pub fn frame_label(&self) -> String {
        match self.zoom_label() {
            Some(z) => format!("{} {z}", self.label()),
            None => self.label(),
        }
    }

    /// Zoom part of the frame label ("×1.5"), None at the largest frame.
    pub fn zoom_label(&self) -> Option<String> {
        let z = self.zoom();
        (z > 1.001).then(|| format!("×{}", num((z * 100.0).round() / 100.0)))
    }
}

/// Number without useless decimals: 21 -> "21", 2.39 -> "2.39".
fn num(v: f32) -> String {
    let s = format!("{:.3}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Largest zoom of the frame (it then keeps a quarter of the width and height).
pub const CROP_ZOOM_MAX: f32 = 4.0;

/// Frame of ratio `aspect` inside an image of `size` (display space), shrunk by `place[2]` (zoom, 1 = largest
/// frame) and moved by `place[0..2]` (fraction of the free travel on each axis): [x, y, w, h].
pub fn crop_rect(size: (f32, f32), aspect: f32, place: [f32; 3]) -> [f32; 4] {
    let (w, h) = (size.0.max(1e-3), size.1.max(1e-3));
    let aspect = aspect.max(1e-3);
    // largest frame: full height when narrower than the image, full width otherwise
    let (cw, ch) = if aspect < w / h { (h * aspect, h) } else { (w, w / aspect) };
    let z = place[2].clamp(1.0, CROP_ZOOM_MAX);
    let (cw, ch) = (cw / z, ch / z);
    let (fx, fy) = ((w - cw) / 2.0, (h - ch) / 2.0);
    [fx * (1.0 + place[0].clamp(-1.0, 1.0)), fy * (1.0 + place[1].clamp(-1.0, 1.0)), cw, ch]
}

/// Shot the crop offsets are kept for: the shot of the pipeline tree, otherwise the file name without its version,
/// frame number and extension ("sh010_comp_v003.####.exr" and "sh010_comp_v007.mov" give "sh010_comp").
pub fn crop_shot_key(c: &ClipState) -> String {
    if !c.version.shot.is_empty() && !c.version.loose {
        return format!("shot:{}", c.version.shot.to_lowercase());
    }
    let stem = if c.seq.kind == SeqKind::Movie {
        c.seq.movie_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
    } else {
        c.seq.prefix.clone()
    };
    format!("file:{}", file_stem_key(&stem))
}

/// Name without trailing separators and version ("_v003", "-V12", ".v2", or "_v" whose number was read as the
/// frame number of a lone image).
fn file_stem_key(stem: &str) -> String {
    static VER: OnceLock<Regex> = OnceLock::new();
    let rx = VER.get_or_init(|| Regex::new(r"(?i)[_.\- ]v\d*$").unwrap());
    let trim = |s: &str| s.trim_end_matches(['.', '_', '-', ' ']).to_string();
    let mut s = trim(stem);
    if let Some(m) = rx.find(&s) {
        s = trim(&s[..m.start()]);
    }
    if s.is_empty() { trim(stem) } else { s }.to_lowercase()
}

impl App {
    /// Loads the offsets of A's shot when A changes (cheap check, every frame of the viewer).
    pub fn crop_sync_shot(&mut self) {
        let path = self.a.as_ref().map(|a| &a.version.path);
        if path == self.crop.src.as_ref() {
            return;
        }
        self.crop.src = path.cloned();
        let key = self.a.as_ref().map(crop_shot_key).unwrap_or_default();
        if key == self.crop.shot {
            return;
        }
        self.crop.offsets = self.crop_offsets(&key);
        self.crop.shot = key;
    }

    /// Placements saved for a shot (`crop_shot_key`), by ratio.
    fn crop_offsets(&self, key: &str) -> HashMap<String, [f32; 3]> {
        self.settings
            .get_value("crop/offsets")
            .and_then(|v| v.get(key))
            .and_then(|v| v.as_object())
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| {
                        let a = v.as_array()?;
                        // [x, y] before the frame zoom: zoom 1
                        let z = a.get(2).and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                        Some((k.clone(), [a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32, z]))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    /// Placement of the chosen ratio for the shot of a clip (`CropMask::place`).
    pub(super) fn crop_place_of(&self, c: &ClipState) -> [f32; 3] {
        let key = crop_shot_key(c);
        if key == self.crop.shot {
            return self.crop.place();
        }
        self.crop_offsets(&key).get(&self.crop.ratio_key()).copied().unwrap_or([0.0, 0.0, 1.0])
    }

    /// Frame of the mask in display space (A desqueezed) when it is shown in the current mode; None otherwise
    /// (mask off, nothing loaded, side by side where A and B are not at the same place).
    pub fn crop_frame(&self) -> Option<[f32; 4]> {
        self.crop_burn(self.cmp.mode).map(|(r, _, _)| r)
    }

    /// Mask to burn into an off-screen render in `mode` (`Snap::crop`): frame, opacity and color.
    pub fn crop_burn(&self, mode: Mode) -> Option<([f32; 4], f32, [u8; 3])> {
        if !self.crop.on || self.a.is_none() || mode == Mode::Side {
            return None;
        }
        Some((crop_rect(self.base_size(), self.crop.aspect(), self.crop.place()), self.crop.opacity, self.crop.color))
    }

    /// Moves the frame by `delta` display-space units (on the axes where it has room).
    pub fn crop_move(&mut self, delta: [f32; 2]) {
        let (w, h) = self.base_size();
        let mut o = self.crop.place();
        let [_, _, cw, ch] = crop_rect((w, h), self.crop.aspect(), [0.0, 0.0, o[2]]);
        let (fx, fy) = ((w - cw) / 2.0, (h - ch) / 2.0);
        if fx > 1e-3 {
            o[0] = (o[0] + delta[0] / fx).clamp(-1.0, 1.0);
        }
        if fy > 1e-3 {
            o[1] = (o[1] + delta[1] / fy).clamp(-1.0, 1.0);
        }
        self.crop_set_offset(o);
    }

    /// Sets the frame zoom (1 = largest frame) keeping the frame's center where it is.
    pub fn crop_set_zoom(&mut self, z: f32) {
        let (w, h) = self.base_size();
        let p = self.crop.place();
        let z = z.clamp(1.0, CROP_ZOOM_MAX);
        let r = crop_rect((w, h), self.crop.aspect(), p);
        let (cx, cy) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let [_, _, cw, ch] = crop_rect((w, h), self.crop.aspect(), [0.0, 0.0, z]);
        let (fx, fy) = ((w - cw) / 2.0, (h - ch) / 2.0);
        let off =
            |c: f32, half: f32, free: f32| if free > 1e-3 { ((c - half) / free - 1.0).clamp(-1.0, 1.0) } else { 0.0 };
        let o = [off(cx, cw / 2.0, fx), off(cy, ch / 2.0, fy), z];
        self.crop_set_offset(o);
    }

    /// Back to the center and the largest frame for the chosen ratio.
    pub fn crop_recenter(&mut self) {
        self.crop_set_offset([0.0, 0.0, 1.0]);
    }

    fn crop_set_offset(&mut self, o: [f32; 3]) {
        let rk = self.crop.ratio_key();
        if o == [0.0, 0.0, 1.0] {
            self.crop.offsets.remove(&rk);
        } else {
            self.crop.offsets.insert(rk, o);
        }
        if self.crop.shot.is_empty() {
            return;
        }
        let mut all = self.settings.get_value("crop/offsets").and_then(|v| v.as_object().cloned()).unwrap_or_default();
        if self.crop.offsets.is_empty() {
            all.remove(&self.crop.shot);
        } else {
            let m: serde_json::Map<String, serde_json::Value> =
                self.crop.offsets.iter().map(|(k, v)| (k.clone(), serde_json::json!([v[0], v[1], v[2]]))).collect();
            all.insert(self.crop.shot.clone(), serde_json::Value::Object(m));
        }
        self.settings.set("crop/offsets", serde_json::Value::Object(all));
    }

    /// Chooses a ratio (index in `CROP_RATIOS`, or `CROP_CUSTOM`) and shows the mask.
    pub fn crop_set_ratio(&mut self, i: usize) {
        self.crop.ratio = i.min(CROP_CUSTOM);
        self.crop.on = true;
        self.settings.set("crop/ratio", self.crop.ratio as i64);
    }

    pub fn crop_set_custom(&mut self, w: f32, h: f32) {
        self.crop.custom = [w.clamp(0.01, 1000.0), h.clamp(0.01, 1000.0)];
        self.settings.set("crop/custom_w", self.crop.custom[0] as f64);
        self.settings.set("crop/custom_h", self.crop.custom[1] as f64);
    }

    pub fn crop_set_color(&mut self, c: [u8; 3]) {
        self.crop.color = c;
        self.settings.set("crop/color", crate::annotations::color_hex(c));
    }

    /// Custom color picked in the menu: becomes the mask color too.
    pub fn crop_set_custom_color(&mut self, c: [u8; 3]) {
        self.crop.custom_color = c;
        self.settings.set("crop/custom_color", crate::annotations::color_hex(c));
        self.crop_set_color(c);
    }

    pub fn crop_set_opacity(&mut self, v: f32) {
        self.crop.opacity = v.clamp(0.0, 1.0);
        self.settings.set("crop/opacity", self.crop.opacity as f64);
    }
}

pub const HK_CROP: Action = Action::new(
    "view.crop_mask",
    Group::View,
    "Afficher / masquer le masque de recadrage",
    &[plain(Key::M)],
    // side by side, A and B aren't at the same place: no mask
    |app, _| app.crop.on ^= app.cmp.mode != Mode::Side,
);

pub(super) const ACTIONS: &[Action] = &[HK_CROP];

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
    }

    #[test]
    fn frame_fits_and_moves_on_its_free_axis() {
        // 9:16 in a 16:9 HD image: full height, centered, then to the left and right edges
        assert!(close(crop_rect((1920.0, 1080.0), 9.0 / 16.0, [0.0, 0.0, 1.0]), [656.25, 0.0, 607.5, 1080.0]));
        assert!(close(crop_rect((1920.0, 1080.0), 9.0 / 16.0, [-1.0, 0.7, 1.0]), [0.0, 0.0, 607.5, 1080.0]));
        assert!(close(crop_rect((1920.0, 1080.0), 9.0 / 16.0, [1.0, 0.0, 1.0]), [1312.5, 0.0, 607.5, 1080.0]));
        // 2.39 in the same image: full width, moves vertically only
        let r = crop_rect((1920.0, 1080.0), 2.39, [0.5, 1.0, 1.0]);
        assert!((r[0]).abs() < 1e-3 && (r[2] - 1920.0).abs() < 1e-3);
        assert!((r[1] + r[3] - 1080.0).abs() < 1e-3);
        // same ratio as the image: the whole image
        assert!(close(crop_rect((1920.0, 1080.0), 16.0 / 9.0, [0.3, 0.3, 1.0]), [0.0, 0.0, 1920.0, 1080.0]));
        // out-of-range offsets stay on the image
        assert!(close(crop_rect((1000.0, 1000.0), 0.5, [5.0, 0.0, 1.0]), [500.0, 0.0, 500.0, 1000.0]));
    }

    #[test]
    fn zoomed_frame_is_smaller_and_moves_on_both_axes() {
        // 1:1 ×2 in HD: 540 square, centered, then to the top-left corner
        assert!(close(crop_rect((1920.0, 1080.0), 1.0, [0.0, 0.0, 2.0]), [690.0, 270.0, 540.0, 540.0]));
        assert!(close(crop_rect((1920.0, 1080.0), 1.0, [-1.0, -1.0, 2.0]), [0.0, 0.0, 540.0, 540.0]));
        // zoom kept within 1..max
        assert!(close(crop_rect((1000.0, 1000.0), 1.0, [0.0, 0.0, 0.2]), [0.0, 0.0, 1000.0, 1000.0]));
        assert!(close(crop_rect((1000.0, 1000.0), 1.0, [0.0, 0.0, 99.0]), [375.0, 375.0, 250.0, 250.0]));
    }

    #[test]
    fn offset_is_shared_across_resolutions() {
        // the same fraction gives the same place, relative to the image, in 4K and in HD
        let hd = crop_rect((1920.0, 1080.0), 1.0, [0.4, 0.0, 1.0]);
        let uhd = crop_rect((3840.0, 2160.0), 1.0, [0.4, 0.0, 1.0]);
        assert!(close(uhd, hd.map(|v| v * 2.0)));
    }

    #[test]
    fn shot_key_from_file_names() {
        assert_eq!(file_stem_key("sh010_comp_v003."), "sh010_comp");
        assert_eq!(file_stem_key("SH010_comp-V12"), "sh010_comp");
        assert_eq!(file_stem_key("sh010_comp_v007"), "sh010_comp");
        assert_eq!(file_stem_key("teaser_final"), "teaser_final");
        assert_eq!(file_stem_key("render."), "render");
        // "sh010_comp_v003.png" alone reads as frame 3 of "sh010_comp_v"
        assert_eq!(file_stem_key("sh010_comp_v"), "sh010_comp");
        // a name that is only a version keeps it
        assert_eq!(file_stem_key("v001"), "v001");
    }

    #[test]
    fn labels() {
        assert_eq!(num(21.0), "21");
        assert_eq!(num(2.39), "2.39");
    }
}
