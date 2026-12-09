//! Color picker and loupe: pixel values re-read from the file.

use super::*;

/// Color picker and loupe.
pub struct Probe {
    pub on: bool,
    pub text: String,
    pub last: Vec<(f32, f32, usize)>,
    /// a file re-read for the color picker is in progress
    pub busy: bool,
    /// color picker loupe: pointer screen position, file pixel (x, y) and slot shown in the circle
    pub loupe: Option<(egui::Pos2, f32, f32, usize)>,
    pub loupe_tex: Option<egui::TextureHandle>,
    pub cache: HashMap<(u64, Option<String>, i64), Option<Arc<(u32, u32, Vec<f32>, bool)>>>,
}

impl App {
    // ============================================================ color picker
    /// Color picker on one or two slots (overlay / difference: A and B at the same place).
    pub fn update_probes(&mut self, pts: Vec<(f32, f32, usize)>) {
        self.probe.last = pts.clone();
        let blocks: Vec<String> =
            pts.iter().map(|(x, y, w)| self.probe_block(*x, *y, *w)).filter(|t| !t.is_empty()).collect();
        self.probe.text = blocks.join("\n");
    }

    /// Pixel values: coordinates line, source line, displayed line.
    pub(super) fn probe_block(&mut self, x: f32, y: f32, which: usize) -> String {
        let tag = if which == 0 { "A" } else { "B" };
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
        let Some(c) = c else { return String::new() };
        let Some(img) = self.view.shown[which].clone() else {
            return String::new();
        };
        let (xi, yi) = (x.floor() as i64, y.floor() as i64);
        if xi < 0 || yi < 0 || xi >= img.w as i64 || yi >= img.h as i64 {
            return crate::tf!("{tag}  x {xi}  y {yi}  (hors image)", "{tag}  x {xi}  y {yi}  (outside image)");
        }
        let px = img.pixel(xi as u32, yi as u32);
        // 8-bit cache: the image is already converted for the display
        let d = if img.baked { [px[0], px[1], px[2]] } else { config().apply(&c.transform, [px[0], px[1], px[2]]) };
        let disp = crate::tf!(
            "affiché {:3} {:3} {:3}",
            "displayed {:3} {:3} {:3}",
            (d[0].clamp(0.0, 1.0) * 255.0).round() as i32,
            (d[1].clamp(0.0, 1.0) * 255.0).round() as i32,
            (d[2].clamp(0.0, 1.0) * 255.0).round() as i32
        );
        let frame = self.play.frame + if which == 1 { self.b_offset() } else { 0 };
        let mut src = String::new();
        // exact values already in memory: 8-bit image, or all-half-float EXR (float cache)
        let exact = !img.baked
            && match &img.pixels {
                crate::readers::Pixels::U8(_) => true,
                crate::readers::Pixels::F16(_) | crate::readers::Pixels::Rgb16(_) => {
                    c.kind == FileKind::Exr && c.exr_half
                }
                crate::readers::Pixels::Yuv(_) => false,
            };
        if exact && c.seq.kind == SeqKind::Images {
            let fl = matches!(img.pixels, crate::readers::Pixels::F16(_) | crate::readers::Pixels::Rgb16(_));
            let g = if crate::i18n::en() { "G" } else { "V" };
            src = if fl {
                format!("R {:7.4}  {g} {:7.4}  B {:7.4}  A {:7.4}", px[0], px[1], px[2], px[3])
            } else {
                format!(
                    "R {:5}  {g} {:5}  B {:5}  A {:5}",
                    (px[0] * 255.0).round(),
                    (px[1] * 255.0).round(),
                    (px[2] * 255.0).round(),
                    (px[3] * 255.0).round()
                )
            };
        } else if c.seq.kind == SeqKind::Images && c.shared.has(frame) {
            let key = (c.shared.uid, c.layer.clone(), frame);
            match self.probe.cache.get(&key) {
                // a single file re-read at a time (during playback, otherwise one per image)
                None if self.probe.busy => src = "source …".into(),
                None => {
                    src = "source …".into();
                    self.probe.busy = true;
                    self.probe.cache.insert(key.clone(), None);
                    let path = c.seq.frames[&frame].clone();
                    let layer = c.layer.clone();
                    let tx = self.tx.clone();
                    let ctx = self.ctx.clone();
                    std::thread::spawn(move || {
                        let r = std::panic::catch_unwind(|| readers::read_source_f32(&path, layer.as_deref()))
                            .ok()
                            .and_then(|r| r.ok())
                            .map(|(w, h, v, fl)| Arc::new((w, h, v, fl)));
                        let _ = tx.send(BgMsg::Probe(key, r.or_else(|| Some(Arc::new((0, 0, vec![], false))))));
                        ctx.request_repaint();
                    });
                }
                Some(None) => src = "source …".into(),
                Some(Some(arr)) => {
                    let (w, h, data, is_float) = (&arr.0, &arr.1, &arr.2, arr.3);
                    if *w > 0 {
                        let sx = ((xi as f64 * *w as f64 / img.w as f64) as usize).min(*w as usize - 1);
                        let sy = ((yi as f64 * *h as f64 / img.h as f64) as usize).min(*h as usize - 1);
                        let i = (sy * *w as usize + sx) * 4;
                        let v = &data[i..i + 4];
                        src = if is_float {
                            format!(
                                "R {:7.4}  {g} {:7.4}  B {:7.4}  A {:7.4}",
                                v[0],
                                v[1],
                                v[2],
                                v[3],
                                g = if crate::i18n::en() { "G" } else { "V" }
                            )
                        } else {
                            format!(
                                "R {:5}  {g} {:5}  B {:5}  A {:5}",
                                (v[0] * 255.0).round(),
                                (v[1] * 255.0).round(),
                                (v[2] * 255.0).round(),
                                (v[3] * 255.0).round(),
                                g = if crate::i18n::en() { "G" } else { "V" }
                            )
                        };
                    }
                }
            }
        } else {
            src = format!(
                "R {:.4}  {g} {:.4}  B {:.4}  A {:.4}",
                px[0],
                px[1],
                px[2],
                px[3],
                g = if crate::i18n::en() { "G" } else { "V" }
            );
        }
        format!("{tag}  x {xi}  y {yi}\n{src}\n{disp}")
    }
}

impl App {
    pub fn toggle_probe(&mut self) {
        self.probe.on = !self.probe.on;
        self.probe.text.clear();
    }
}

// ====================================================================== hotkeys
pub const HK_PROBE: Action =
    Action::new("view.probe", Group::View, "Pipette (valeurs du pixel)", &[plain(egui::Key::P)], |app, _| {
        app.toggle_probe()
    });

pub(super) const ACTIONS: &[Action] = &[HK_PROBE];
