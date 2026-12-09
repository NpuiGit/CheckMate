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
    /// Cryptomatte IDs re-read for the color picker: (clip, layer name, frame) → IDs (None: being read)
    pub crypto: HashMap<(u64, String, i64), Option<Arc<crate::cryptomatte::IdMap>>>,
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
        if let Some(name) = c.layer.as_deref().and_then(crate::cryptomatte::layer_name) {
            let ids = self.crypto_probe(which, name.to_string(), frame, xi as u32, yi as u32);
            return format!("{tag}  x {xi}  y {yi}\n{ids}\n{disp}");
        }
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
    /// Objects under pixel (x, y) of a Cryptomatte view: "name  coverage %" per ID, the IDs of the frame being
    /// re-read in the background (one file at a time, like the source values).
    fn crypto_probe(&mut self, which: usize, name: String, frame: i64, x: u32, y: u32) -> String {
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
        let Some(c) = c.filter(|c| c.seq.kind == SeqKind::Images && c.shared.has(frame)) else {
            return format!("{name} …");
        };
        let key = (c.shared.uid, name.clone(), frame);
        match self.probe.crypto.get(&key) {
            Some(Some(m)) if m.w == 0 => format!("{name} : {}", crate::i18n::tr("illisible")),
            Some(Some(m)) => {
                let ids = m.at(x, y);
                if ids.is_empty() {
                    return format!("{name} : {}", crate::i18n::tr("aucun objet"));
                }
                let parts: Vec<String> =
                    ids.iter().map(|(id, cov)| format!("{}  {:.0} %", m.name(*id), cov * 100.0)).collect();
                format!("{name} : {}", parts.join("  ·  "))
            }
            Some(None) => format!("{name} …"),
            None if self.probe.busy => format!("{name} …"),
            None => {
                self.probe.busy = true;
                self.probe.crypto.insert(key.clone(), None);
                let path = c.seq.frames[&frame].clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let r = std::panic::catch_unwind(|| crate::cryptomatte::read_id_map(&path, &key.1))
                        .ok()
                        .and_then(|r| r.ok())
                        .map(Arc::new);
                    let _ = tx.send(BgMsg::ProbeCrypto(key, r));
                    ctx.request_repaint();
                });
                format!("{name} …")
            }
        }
    }

    pub(super) fn crypto_probe_loaded(&mut self, k: (u64, String, i64), v: Option<Arc<crate::cryptomatte::IdMap>>) {
        self.probe.busy = false;
        // a 4K frame weighs about 75 MB: the last 2 at most
        self.probe.crypto.retain(|_, x| x.is_some());
        while self.probe.crypto.len() > 1 {
            let first = self.probe.crypto.keys().next().cloned().unwrap();
            self.probe.crypto.remove(&first);
        }
        // an unreadable frame is kept as an empty map: not re-read at each pointer move
        self.probe.crypto.insert(k, Some(v.unwrap_or_else(|| Arc::new(crate::cryptomatte::IdMap::empty()))));
        let pts = self.probe.last.clone();
        if !pts.is_empty() {
            self.update_probes(pts);
        }
    }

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
