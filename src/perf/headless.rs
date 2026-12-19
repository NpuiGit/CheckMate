//! The real `App` and interface (`ui::draw`) run without a window: an egui context fed with an empty input,
//! then tessellated, as eframe does each frame. Only the GPU side is missing (texture upload, wgpu rendering).

use crate::app::App;
use std::time::{Duration, Instant};

/// Logical window size (points), the default size of the CheckMate window.
const SCREEN: egui::Vec2 = egui::vec2(1600.0, 950.0);

pub struct Headless {
    pub ctx: egui::Context,
    pub app: App,
    t0: Instant,
}

impl Headless {
    /// Same setup as `main`: fonts, style, then `App::new` (settings, color config, cache threads…).
    pub fn new(root: Option<String>) -> Self {
        let ctx = egui::Context::default();
        crate::setup_fonts(&ctx);
        crate::setup_style(&ctx);
        let app = App::new(ctx.clone(), root, Default::default());
        Headless { ctx, app, t0: Instant::now() }
    }

    /// One interface frame (UI pass + tessellation): its duration.
    pub fn frame(&mut self) -> Duration {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
            time: Some(self.t0.elapsed().as_secs_f64()),
            ..Default::default()
        };
        let t = Instant::now();
        let mut out = self.ctx.run_ui(input, |ui| crate::ui::draw(&mut self.app, ui));
        out.textures_delta.clear(); // no GPU to upload to (unapplied deltas panic in debug builds)
        let prims = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        let d = t.elapsed();
        std::hint::black_box(prims);
        d
    }

    /// Runs frames (as the background tasks wake the interface) until `done`, at most `timeout`.
    pub fn until(&mut self, timeout: Duration, done: impl Fn(&App) -> bool) -> bool {
        let t = Instant::now();
        loop {
            self.frame();
            if done(&self.app) {
                return true;
            }
            if t.elapsed() > timeout {
                return false;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Current A frame is decoded and in the cache.
    pub fn a_ready(app: &App) -> bool {
        app.a.is_some() && app.image_for(0, app.play.frame).0.is_some()
    }

    /// Whole A clip is in the cache.
    pub fn a_cached(app: &App) -> bool {
        let Some(a) = &app.a else { return false };
        app.cache.cached_frames(&a.shared, &a.var()).len() >= a.seq.frames.len()
    }
}

impl Drop for Headless {
    fn drop(&mut self) {
        self.app.cache.shutdown();
    }
}

/// `--perf child [<root>]`: process measured by the startup scenarios. Starts like CheckMate (fonts, style, App),
/// draws the first frame, and with a root waits for the shot list; then exits.
pub fn child(args: &[String]) -> i32 {
    let root = args.first().cloned();
    let with_root = root.is_some();
    let mut h = Headless::new(root);
    h.frame();
    if with_root && !h.until(Duration::from_secs(60), |a| !a.browser.shots.is_empty()) {
        eprintln!("shot list not read");
        return 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A light system theme (Windows 10 default) must not light the interface up, nor make the browser panel
    /// grow at each frame.
    #[test]
    fn light_system_theme_stays_dark_and_browser_keeps_its_width() {
        let mut h = Headless::new(None);
        let mut widths = vec![];
        for i in 0..10 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
                time: Some(i as f64 * 0.1),
                system_theme: Some(egui::Theme::Light),
                ..Default::default()
            };
            let mut out = h.ctx.run_ui(input, |ui| crate::ui::draw(&mut h.app, ui));
            out.textures_delta.clear();
            widths.push(h.app.layout.browser_w);
        }
        assert_eq!(h.ctx.theme(), egui::Theme::Dark);
        assert!(h.ctx.global_style().visuals.dark_mode);
        assert!(widths.windows(2).all(|w| w[0] == w[1]), "browser width changed: {widths:?}");
    }

    /// Top of the first text drawn whose content starts with `start` (hint texts included).
    fn text_top(shapes: &[egui::epaint::ClippedShape], start: &str) -> Option<f32> {
        fn find(shape: &egui::Shape, start: &str) -> Option<f32> {
            match shape {
                egui::Shape::Text(t) if t.galley.text().starts_with(start) => Some(t.pos.y),
                egui::Shape::Vec(v) => v.iter().find_map(|s| find(s, start)),
                _ => None,
            }
        }
        shapes.iter().find_map(|c| find(&c.shape, start))
    }

    /// The browser's path and filter rows stay at the top of the panel: laid out right to left without a fixed
    /// height, the path row took the whole panel height and pushed the shot tree out of view (0.7.2).
    #[test]
    fn browser_rows_stay_at_the_top() {
        let mut h = Headless::new(None);
        let mut shapes = vec![];
        for i in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
                time: Some(i as f64 * 0.1),
                ..Default::default()
            };
            let mut out = h.ctx.run_ui(input, |ui| crate::ui::draw(&mut h.app, ui));
            out.textures_delta.clear();
            shapes = out.shapes;
        }
        let path = text_top(&shapes, r"\\serveur").expect("path field not drawn");
        let filter = text_top(&shapes, crate::i18n::tr("Filtrer les shots… (ex. 20 → 0020, 0120)"))
            .expect("filter field not drawn");
        assert!(path < 150.0, "path row drawn at y = {path}");
        assert!(filter > path && filter < path + 80.0, "filter row drawn at y = {filter}, path at {path}");
    }

    /// A jump during playback to a place not yet cached moves the movie decode there: the request was only sent
    /// when paused or every 12 frames shown, so playback waited forever on the old decode window.
    /// Long movie (e.g. 160x90, 100,000 frames) in CM_TEST_LONG_MOV.
    #[test]
    fn jump_while_playing_decodes_at_the_new_place() {
        let Ok(p) = std::env::var("CM_TEST_LONG_MOV") else { return };
        let mut h = Headless::new(None);
        h.app.cache.set_budget_mb(64);
        h.app.open_file(p.into());
        assert!(h.until(Duration::from_secs(30), Headless::a_ready), "first frame not decoded");
        h.app.toggle_play();
        assert!(h.until(Duration::from_secs(10), |a| a.play.frame > 30), "playback didn't start");
        let to = h.app.play.last / 2;
        h.app.set_frame(to);
        assert!(h.until(Duration::from_secs(10), |a| a.play.frame > to + 10), "playback stuck at {to}");
    }

    /// In and out points on a long movie: only that range is decoded, nothing past the out point.
    #[test]
    fn in_out_range_alone_is_decoded() {
        let Ok(p) = std::env::var("CM_TEST_LONG_MOV") else { return };
        let mut h = Headless::new(None);
        h.app.cache.set_budget_mb(16);
        h.app.open_file(p.into());
        assert!(h.until(Duration::from_secs(30), Headless::a_ready), "first frame not decoded");
        h.app.play.inp = Some(1000);
        h.app.play.out = Some(1400);
        h.app.set_frame(1000);
        let range = |a: &App| {
            let c = a.a.as_ref().unwrap();
            let got = a.cache.cached_frames(&c.shared, &c.var());
            (1000..=1400).all(|f| got.contains(&f))
        };
        assert!(h.until(Duration::from_secs(30), range), "in / out range not cached");
        h.until(Duration::from_millis(500), |_| false);
        let c = h.app.a.as_ref().unwrap();
        let past: Vec<i64> = h.app.cache.cached_list(&c.shared, &c.var()).into_iter().filter(|&f| f > 1400).collect();
        assert!(past.is_empty(), "decoded past the out point: {} images from {:?}", past.len(), past.first());
    }

    /// Looped playback of a range longer than the cache: the in point is decoded before the playhead reaches the
    /// out point, so the loop doesn't wait (it looked like playback stopped instead of looping).
    #[test]
    fn loop_start_is_decoded_before_the_out_point() {
        let Ok(p) = std::env::var("CM_TEST_LONG_MOV") else { return };
        let mut h = Headless::new(None);
        h.app.cache.set_budget_mb(16);
        h.app.open_file(p.into());
        assert!(h.until(Duration::from_secs(30), Headless::a_ready), "first frame not decoded");
        h.app.play.loop_mode = 1;
        h.app.play.inp = Some(1000);
        h.app.play.out = Some(3000);
        h.app.set_frame(2850);
        h.app.toggle_play();
        assert!(h.until(Duration::from_secs(20), |a| a.play.frame >= 2990), "playback didn't reach the out point");
        let c = h.app.a.as_ref().unwrap();
        assert!(h.app.cache.contains(&c.shared, &c.var(), 1000), "in point not decoded before the loop");
        assert!(h.until(Duration::from_secs(5), |a| (1010..2000).contains(&a.play.frame)), "playback didn't loop");
    }
}
