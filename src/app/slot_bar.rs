//! A-B bar: which menus the A and B slot headers show (Settings > A-B bar), one setting for both slots.
//!
//! A hidden menu stays on automatic: hiding one drops the manual value it held (pixel ratio, input colorspace,
//! view), and while it's hidden nothing manual applies, so the image never sits on a value nobody can see.

use super::*;

/// Optional menu of a slot header (the version menu is always shown).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlotMenu {
    /// sequence choice (EXR / JPG…)
    Seq,
    /// EXR layer
    Aov,
    /// pixel aspect ratio
    Par,
    /// input colorspace
    Input,
    /// OCIO view
    View,
}

impl SlotMenu {
    /// In header order.
    pub const ALL: [SlotMenu; 5] = [SlotMenu::Seq, SlotMenu::Aov, SlotMenu::Par, SlotMenu::Input, SlotMenu::View];

    /// Settings key (`true` = shown, the default).
    pub fn key(self) -> &'static str {
        match self {
            SlotMenu::Seq => "slot_bar/seq",
            SlotMenu::Aov => "slot_bar/aov",
            SlotMenu::Par => "slot_bar/par",
            SlotMenu::Input => "slot_bar/input",
            SlotMenu::View => "slot_bar/view",
        }
    }
}

impl App {
    /// The header shows this menu (A and B).
    pub fn slot_menu_shown(&self, m: SlotMenu) -> bool {
        self.settings.get_bool(m.key(), true)
    }

    /// Shows or hides a menu in both headers. Hiding returns its value to automatic on A and B; showing the
    /// pixel ratio again brings back the ratios remembered per media.
    pub fn set_slot_menu(&mut self, m: SlotMenu, on: bool) {
        if self.slot_menu_shown(m) == on {
            return;
        }
        self.settings.set(m.key(), on);
        self.settings.save();
        match (m, on) {
            (SlotMenu::Par, _) => {
                for which in 0..2 {
                    let mut c = if which == 0 { self.a.take() } else { self.b.take() };
                    if let Some(cl) = c.as_mut() {
                        self.restore_par(cl);
                    }
                    if which == 0 {
                        self.a = c
                    } else {
                        self.b = c
                    }
                }
                self.view.need_fit = true;
            }
            (SlotMenu::Input, false) => {
                for which in 0..2 {
                    // the AOV change recomputes the automatic input (detected, or Raw for a data AOV)
                    if let Some(layer) =
                        (if which == 0 { self.a.as_ref() } else { self.b.as_ref() }).map(|c| c.layer.clone())
                    {
                        self.change_aov(which, layer);
                    }
                }
            }
            (SlotMenu::View, false) => {
                // the view picked by hand is remembered for the next media: forget it too
                self.settings.set("view", "");
                self.settings.save();
                for which in 0..2 {
                    let mut c = if which == 0 { self.a.take() } else { self.b.take() };
                    if let Some(cl) = c.as_mut() {
                        cl.view = self.default_view(&cl.colorspace);
                        self.apply_color(cl);
                    }
                    if which == 0 {
                        self.a = c
                    } else {
                        self.b = c
                    }
                }
                self.after_color();
            }
            _ => {}
        }
    }

    /// Every menu shown again ("Tout afficher").
    pub fn show_all_slot_menus(&mut self) {
        for m in SlotMenu::ALL {
            self.set_slot_menu(m, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perf::headless::Headless;
    use std::time::Duration;

    /// Headless app on its own settings file, with a small EXR open in A.
    fn app_with_exr(name: &str) -> Headless {
        let dir = std::env::temp_dir().join(format!("checkmate-slot-bar-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut img = rusty_exr::Image::new(16, 8);
        for ch in ["R", "G", "B", "A"] {
            img = img.with_channel(ch, rusty_exr::Samples::F32(vec![0.5; 16 * 8]));
        }
        let bytes = rusty_exr::encode(&img, &rusty_exr::EncodeOptions::new(rusty_exr::Compression::Zip)).unwrap();
        let path = dir.join("plate.1001.exr");
        std::fs::write(&path, bytes).unwrap();
        let mut h = Headless::new(None);
        h.app.settings = Settings::load_from(dir.join("settings.json"));
        h.app.open_file(path);
        assert!(h.until(Duration::from_secs(20), |a| a.a.is_some()), "EXR not opened");
        h
    }

    /// Hiding a menu puts its value back on automatic; showing the pixel ratio brings back the remembered one.
    #[test]
    fn hiding_a_menu_returns_it_to_automatic() {
        let mut h = app_with_exr("auto");
        let app = &mut h.app;
        let other = |cur: &str, list: Vec<String>| list.into_iter().find(|x| x != cur);
        app.set_par(0, Some(2.0));
        let a = app.a.as_ref().unwrap();
        let (auto_cs, auto_view) = (a.colorspace_auto.clone(), a.view.clone());
        if let Some(cs) = other(&auto_cs, config().colorspace_names()) {
            app.change_colorspace(0, cs);
        }
        let cs = app.a.as_ref().unwrap().colorspace.clone();
        if let Some(v) = other(&app.a.as_ref().unwrap().view, config().views(&app.display)) {
            app.change_view(0, v);
        }

        app.set_slot_menu(SlotMenu::Par, false);
        assert_eq!(app.a.as_ref().unwrap().par_over, None);
        app.set_slot_menu(SlotMenu::Input, false);
        assert_eq!(app.a.as_ref().unwrap().colorspace, auto_cs);
        app.set_slot_menu(SlotMenu::View, false);
        let a = app.a.as_ref().unwrap();
        assert_eq!(a.view, app.default_view(&a.colorspace));
        assert_eq!(app.settings.get_str("view", ""), "");
        if cs == auto_cs {
            assert_eq!(a.view, auto_view);
        }

        // reloaded while hidden: the remembered ratio doesn't apply
        let mut a = app.a.take().unwrap();
        app.restore_par(&mut a);
        assert_eq!(a.par_over, None);
        app.a = Some(a);

        app.show_all_slot_menus();
        assert!(SlotMenu::ALL.iter().all(|m| app.slot_menu_shown(*m)));
        assert_eq!(app.a.as_ref().unwrap().par_over, Some(2.0));
    }

    /// Hidden menus aren't drawn in the header; the version menu stays.
    #[test]
    fn hidden_menus_leave_the_header() {
        let mut h = app_with_exr("header");
        let texts = |h: &mut Headless| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 950.0))),
                ..Default::default()
            };
            let mut out = h.ctx.run_ui(input, |ui| crate::ui::draw(&mut h.app, ui));
            out.textures_delta.clear();
            let mut all = vec![];
            fn walk(s: &egui::Shape, all: &mut Vec<String>) {
                match s {
                    egui::Shape::Text(t) => all.push(t.galley.text().to_string()),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, all)),
                    _ => {}
                }
            }
            out.shapes.iter().for_each(|c| walk(&c.shape, &mut all));
            all
        };
        // pixel ratio, input and view: a menu shows its value alone, without a label
        let a = h.app.a.as_ref().unwrap();
        let menus = ["Pxl ".to_string(), a.colorspace.clone(), a.view.chars().take(8).collect()];
        let shown = texts(&mut h);
        assert!(menus.iter().all(|l| shown.iter().any(|t| t.starts_with(l))), "menus missing: {shown:?}");
        for m in [SlotMenu::Par, SlotMenu::Input, SlotMenu::View] {
            h.app.set_slot_menu(m, false);
        }
        let shown = texts(&mut h);
        assert!(menus.iter().all(|l| !shown.iter().any(|t| t.starts_with(l))), "hidden menus drawn: {shown:?}");
        assert!(shown.iter().any(|t| t.starts_with("plate.")), "version menu gone: {shown:?}");
    }
}
