//! Color: input space, view, display, AOV, 8-bit cache and color correction.

use super::*;

/// Color correction (CC button).
pub struct ColorCorrection {
    /// tools applied (ON / OFF switch of each window): Correction, Levels, Curves; settings are kept when off
    pub on: [bool; 3],
    pub grade: crate::color::Grade,
    /// corrected slots: A, B
    pub slots: [bool; 2],
    /// windows of the CC button's menu, Levels and Curves
    pub tools: super::color_tools::ColorTools,
}

impl App {
    pub(super) fn setup_color(&mut self, c: &mut ClipState) {
        self.restore_par(c);
        let cfg = config();
        // file matched by the OCIO file rules: the QuickTime, or the sequence's first frame
        let path = if c.kind == FileKind::Movie {
            Some(c.seq.movie_path.clone())
        } else {
            c.seq.frames.values().next().cloned()
        };
        let (mut cs, mut why) = cfg.detect(&c.meta, c.kind, path.as_deref());
        // department's default Input (pipeline profile), if the metadata says nothing
        let dept_input =
            pipeline::of(&c.version.path).dept(&c.version.dept).map(|d| d.input.clone()).unwrap_or_default();
        if !dept_input.is_empty() && (why.starts_with("défaut") || why.contains("default (no metadata)")) {
            if let Some(x) = cfg.resolve(&dept_input) {
                cs = x;
                why = if cfg.cs(&cs).map(|i| i.raw).unwrap_or(false) {
                    crate::tf!(
                        "département {} : matte = données ({dept_input})",
                        "department {}: matte = data ({dept_input})",
                        c.version.dept
                    )
                } else {
                    crate::tf!("département {} : entrée par défaut", "department {}: default input", c.version.dept)
                };
            }
        }
        c.colorspace_auto = cs.clone();
        c.reason = why;
        c.view = self.default_view(&cs);
        c.colorspace = cs;
        self.apply_color(c);
    }

    /// Toggles float / 8-bit cache: clips are reloaded with the new variant.
    pub fn set_cache_8bit(&mut self, on: bool) {
        if self.cache_8bit == on {
            return;
        }
        log::info!("cache 8 bits : {on}");
        self.cache_8bit = on;
        self.settings.set("cache/8bit", on);
        if let Some(mut a) = self.a.take() {
            self.apply_color(&mut a);
            self.a = Some(a);
        }
        if let Some(mut b) = self.b.take() {
            self.apply_color(&mut b);
            self.b = Some(b);
        }
        self.asm_each_clip(|app, c| app.apply_color(c));
        self.request();
    }

    pub fn apply_color(&self, c: &mut ClipState) {
        let cfg = config();
        if !cfg.views(&self.display).contains(&c.view) {
            c.view = self.default_view(&c.colorspace);
        }
        c.transform = cfg.transform(&c.colorspace, &self.display, &c.view);
        // 8-bit cache: only float images (EXR, float TIFF) are converted on load
        c.bake = if self.cache_8bit && matches!(c.kind, FileKind::Exr | FileKind::Hdr) {
            Some(color::Baker::get(&c.transform))
        } else {
            None
        };
    }

    // ============================================================ color
    pub fn change_aov(&mut self, which: usize, layer: Option<String>) {
        let display_views = config().views(&self.display);
        let raw = config().resolve("Raw");
        let mut c = if which == 0 { self.a.take() } else { self.b.take() };
        if let Some(cl) = c.as_mut() {
            cl.layer = layer.clone();
            let data = layer.as_deref().map(color::is_data_aov).unwrap_or(false);
            let cs = if data && raw.is_some() {
                raw.clone().unwrap()
            } else if !cl.colorspace_auto.is_empty() {
                cl.colorspace_auto.clone()
            } else {
                cl.colorspace.clone()
            };
            if cs != cl.colorspace {
                cl.view = self.default_view(&cs);
            }
            cl.colorspace = cs;
            if !display_views.contains(&cl.view) {
                cl.view = self.default_view(&cl.colorspace);
            }
            self.apply_color(cl);
        }
        if which == 0 {
            self.a = c
        } else {
            self.b = c
        }
        self.view.shown[which] = None;
        self.after_color();
    }

    pub fn change_colorspace(&mut self, which: usize, cs: String) {
        let view = self.default_view(&cs);
        let mut c = if which == 0 { self.a.take() } else { self.b.take() };
        if let Some(cl) = c.as_mut() {
            cl.colorspace = cs;
            cl.view = view;
            self.apply_color(cl);
        }
        if which == 0 {
            self.a = c
        } else {
            self.b = c
        }
    }

    pub fn change_view(&mut self, which: usize, view: String) {
        let mut c = if which == 0 { self.a.take() } else { self.b.take() };
        if let Some(cl) = c.as_mut() {
            if !config().is_display_referred(&cl.colorspace) {
                self.settings.set("view", view.clone());
            }
            cl.view = view;
            self.apply_color(cl);
        }
        if which == 0 {
            self.a = c
        } else {
            self.b = c
        }
    }

    pub fn change_display(&mut self, d: String) {
        self.display = d.clone();
        self.settings.set("display", d);
        let views = config().views(&self.display);
        for which in 0..2 {
            let mut c = if which == 0 { self.a.take() } else { self.b.take() };
            if let Some(cl) = c.as_mut() {
                if !views.contains(&cl.view) {
                    cl.view = self.default_view(&cl.colorspace);
                }
                self.apply_color(cl);
            }
            if which == 0 {
                self.a = c
            } else {
                self.b = c
            }
        }
        self.asm_each_clip(|app, c| app.apply_color(c));
    }

    pub(super) fn after_color(&mut self) {
        if let Some(a) = &self.a {
            self.cache.load_priority(&a.shared, &a.var(), self.play.frame);
        }
        if let Some(b) = &self.b {
            if self.cmp.mode != Mode::A {
                self.cache.load_priority(&b.shared, &b.var(), self.play.frame + self.b_offset());
            }
        }
        self.request();
    }

    // ============================================================ color correction
    /// Slot color correction (None = off, slot unticked or neutral values).
    pub fn grade_for(&self, which: usize) -> Option<crate::color::Grade> {
        let g = self.cc_full();
        (self.cc_slot(which) && !g.is_identity()).then_some(g)
    }

    /// The correction applies to this slot: ticked in "Appliquer à", or A when there is no B (the row is hidden).
    pub fn cc_slot(&self, which: usize) -> bool {
        if self.b.is_none() {
            which == 0
        } else {
            self.cc.slots[which.min(1)]
        }
    }

    /// Correction sliders, levels and curves of the tools that are on.
    pub fn cc_full(&self) -> crate::color::Grade {
        let on = self.cc.on;
        let mut tone = self.cc.tools.tone();
        tone.levels_on &= on[1];
        tone.curves_on &= on[2];
        let sliders = if on[0] { self.cc.grade } else { crate::color::Grade::default() };
        crate::color::Grade { tone, ..sliders }
    }

    pub fn save_cc(&mut self) {
        let g = self.cc.grade;
        for (k, v) in [
            ("cc/saturation", g.saturation),
            ("cc/contrast", g.contrast),
            ("cc/gamma", g.gamma),
            ("cc/gain", g.gain),
            ("cc/offset", g.offset),
            ("cc/tint", g.tint),
        ] {
            self.settings.set(k, v as f64);
        }
        self.settings.set("cc/a", self.cc.slots[0]);
        self.settings.set("cc/b", self.cc.slots[1]);
    }
}
