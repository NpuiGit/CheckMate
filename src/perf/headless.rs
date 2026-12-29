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
    /// tests run one at a time: the settings of the project shown are global (`pipeline::set_places`)
    #[cfg(test)]
    _one: parking_lot::MutexGuard<'static, ()>,
}

#[cfg(test)]
fn one_at_a_time() -> parking_lot::MutexGuard<'static, ()> {
    static L: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
    L.lock()
}

impl Headless {
    /// Same setup as `main`: fonts, style, then `App::new` (settings, color config, cache threads…).
    pub fn new(root: Option<String>) -> Self {
        #[cfg(test)]
        let _one = one_at_a_time();
        let ctx = egui::Context::default();
        crate::setup_fonts(&ctx);
        crate::ui::theme::setup(&ctx);
        let projects = crate::projects::Store::transient(root.as_deref());
        let app = App::new(ctx.clone(), Some(projects), Default::default());
        Headless {
            ctx,
            app,
            t0: Instant::now(),
            #[cfg(test)]
            _one,
        }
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

    fn review_ready(app: &App) -> bool {
        app.notes.preview.as_ref().is_some_and(|p| p.building.is_none())
    }

    /// Review and copy: prepared away from the interface, which is told of the end.
    #[test]
    fn review_and_copy_run_in_the_background() {
        let d = std::env::temp_dir().join(format!("checkmate_review_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("out")).unwrap();
        for f in 1..=3u8 {
            let img = image::RgbImage::from_pixel(2400, 1200, image::Rgb([f * 60, 100, 50]));
            img.save(d.join(format!("p.{f:04}.png"))).unwrap();
        }
        let mut h = Headless::new(None);
        h.app.open_file(d.join("p.0001.png"));
        assert!(h.until(Duration::from_secs(20), Headless::a_cached));
        for f in 1..=3 {
            h.app.set_frame(f);
            h.app.add_text_note();
        }
        // preview: the pages, with the captures at most as large as in the PDF
        h.app.preview_review();
        let p = h.app.notes.preview.as_ref().unwrap();
        assert!(p.building.is_some() && p.review.pages.is_empty());
        assert!(h.until(Duration::from_secs(20), review_ready));
        let r = &h.app.notes.preview.as_ref().unwrap().review;
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!((r.anchors.len(), r.images.len()), (3, 3));
        let mut reds: Vec<u8> = r.images.values().map(|i| i.get_pixel(20, 20).0[0]).collect();
        reds.sort_unstable();
        assert!(reds.iter().zip([60, 120, 180]).all(|(a, b)| a.abs_diff(b) <= 2), "{reds:?}");
        // built again (background changed): the former pages stay meanwhile; closed: given up
        h.app.preview_review();
        let p = h.app.notes.preview.take().unwrap();
        assert!(p.building.is_some() && !p.review.pages.is_empty());
        let progress = p.building.as_ref().unwrap().progress.clone();
        drop(p);
        assert!(progress.cancelled());
        // export: a file once finished, and the images at their original size
        h.app.settings.set("review/images", true);
        h.app.export_review(&d.join("out"));
        assert!(h.app.notes.exporting.is_some() && h.app.dialog.is_none());
        h.app.export_review(&d.join("out"));
        assert!(h.app.dialog.take().is_some(), "one at a time");
        assert!(h.until(Duration::from_secs(20), |a| a.notes.exporting.is_none()));
        assert!(h.app.dialog.take().is_some());
        let files: Vec<_> = std::fs::read_dir(d.join("out"))
            .unwrap()
            .flatten()
            .flat_map(|e| std::fs::read_dir(e.path()).unwrap())
            .collect();
        let pdf = files.iter().flatten().find(|e| e.path().extension().is_some_and(|x| x == "pdf")).unwrap();
        assert!(std::fs::read(pdf.path()).unwrap().starts_with(b"%PDF"));
        // the application closes during an export: it goes to its end
        std::fs::remove_file(pdf.path()).unwrap();
        h.app.export_review(&d.join("out"));
        h.app.finish_review_export();
        assert!(pdf.path().exists());
        // copy at 100 %
        let ctx = h.ctx.clone();
        h.app.copy_view(&ctx);
        assert!(h.app.view.copying.is_some());
        assert!(h.until(Duration::from_secs(20), |a| a.view.copying.is_none()));
        let toast = h.app.toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
        assert!(toast.contains("2400 × 1200"), "{toast}");
        let _ = std::fs::remove_dir_all(&d);
    }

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

    /// Shapes of the interface after a few frames.
    fn drawn(h: &mut Headless) -> Vec<egui::epaint::ClippedShape> {
        let mut shapes = vec![];
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
                time: Some(h.t0.elapsed().as_secs_f64()),
                ..Default::default()
            };
            let mut out = h.ctx.run_ui(input, |ui| crate::ui::draw(&mut h.app, ui));
            out.textures_delta.clear();
            shapes = out.shapes;
        }
        shapes
    }

    /// Two projects on the disk with the same shot names, and an asset.
    fn two_projects(tag: &str) -> (std::path::PathBuf, crate::projects::Store) {
        use crate::projects::{templates, Project, Store};
        let dir = std::env::temp_dir().join(format!("checkmate_browser_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let img = image::RgbImage::new(4, 2);
        let mut store = Store::transient(None);
        for p in ["one", "two"] {
            for (kind, shot) in [("shots", "sh_0010"), ("assets", "ball")] {
                for v in 1..=2 {
                    let name = format!("{shot}-compositing-work_v{v:03}");
                    let d = dir.join(p).join("WORK").join(kind).join(shot).join("images/compositing").join(&name);
                    std::fs::create_dir_all(&d).unwrap();
                    img.save(d.join(format!("{name}.1001.png"))).unwrap();
                }
            }
            store.add(Project::new(p, &dir.join(p).to_string_lossy(), templates::builtin().folders));
        }
        let first = store.list[0].id.clone();
        store.set_active(&first);
        (dir, store)
    }

    /// The settings (session…) are written in `dir`, not in the user's folder.
    fn with_store(dir: &std::path::Path, store: crate::projects::Store) -> Headless {
        let _one = one_at_a_time();
        let ctx = egui::Context::default();
        crate::setup_fonts(&ctx);
        crate::ui::theme::setup(&ctx);
        let mut app = App::new(ctx.clone(), Some(store), Default::default());
        app.settings = crate::settings::Settings::load_from(dir.join("settings.json"));
        Headless { ctx, app, t0: Instant::now(), _one }
    }

    const WAIT: Duration = Duration::from_secs(20);

    /// A and B stay loaded, with their version menus, when another project or sub-folder is shown; what is expanded
    /// comes back with each of them.
    #[test]
    fn switching_projects_keeps_a_and_the_tree() {
        let (dir, store) = two_projects("switch");
        let mut h = with_store(&dir, store);
        assert!(h.until(WAIT, |a| a.shot("sh_0010").is_some()));
        h.app.expand_shot("sh_0010");
        assert!(h.until(WAIT, |a| a.shot("sh_0010").is_some_and(|s| s.scanned)));
        let v = h.app.shot("sh_0010").unwrap().departments[0].versions[0].clone();
        h.app.defer(crate::app::Deferred::LoadA(v.clone(), None, true));
        assert!(h.until(WAIT, |a| a.a.is_some()));
        let two = h.app.projects.list[1].id.clone();
        h.app.show_project(&two);
        assert!(h.until(WAIT, |a| a.shot("sh_0010").is_some()));
        // same shot name, not the same shot
        assert!(h.app.browser.expanded.is_empty());
        assert_eq!(h.app.a.as_ref().unwrap().version.path, v.path);
        let items = h.app.version_items();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|(_, x)| x.path.starts_with(dir.join("one"))));
        h.app.show_folder("assets");
        assert!(h.until(WAIT, |a| a.shot("ball").is_some()));
        let one = h.app.projects.list[0].id.clone();
        h.app.show_project(&one);
        assert!(h.until(WAIT, |a| a.shot("sh_0010").is_some_and(|s| s.scanned)));
        assert!(h.app.browser.expanded.contains("sh_0010"));
        // each project remembers its sub-folder
        h.app.show_project(&two);
        assert!(h.until(WAIT, |a| a.shot("ball").is_some()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A comes back at the next launch, even from a project that isn't the one shown.
    #[test]
    fn session_comes_back_from_another_project() {
        let (dir, store) = two_projects("session");
        let shown = store.list[1].id.clone();
        let mut h = with_store(&dir, store);
        assert!(h.until(WAIT, |a| a.shot("sh_0010").is_some()));
        h.app.expand_shot("sh_0010");
        assert!(h.until(WAIT, |a| a.shot("sh_0010").is_some_and(|s| s.scanned)));
        let v = h.app.shot("sh_0010").unwrap().departments[0].versions[1].clone();
        h.app.defer(crate::app::Deferred::LoadA(v.clone(), None, true));
        assert!(h.until(WAIT, |a| a.a.is_some()));
        h.app.show_project(&shown);
        h.app.save_session();
        let store = std::mem::take(&mut h.app.projects);
        drop(h);
        let mut h = with_store(&dir, store);
        h.app.read_session();
        assert!(h.until(WAIT, |a| a.a.is_some()));
        assert_eq!(h.app.a.as_ref().unwrap().version.path, v.path);
        assert_eq!(h.app.projects.active().unwrap().id, shown);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The section only exists with bookmarks; a click goes to the element, even in another sub-folder.
    #[test]
    fn bookmarks_section_and_jump() {
        use crate::app::{Marked, Selection};
        let (dir, store) = two_projects("marks");
        let mut h = with_store(&dir, store);
        assert!(h.until(WAIT, |a| a.shot("sh_0010").is_some()));
        assert_eq!(text_top(&drawn(&mut h), "Bookmarks"), None);
        h.app.show_folder("assets");
        assert!(h.until(WAIT, |a| a.shot("ball").is_some()));
        // department: its latest version
        let b = h.app.bookmark_for("ball", "compositing", None);
        h.app.toggle_bookmark(b.clone());
        h.app.show_folder("shots");
        let ready = |a: &App| matches!(a.marked(&a.bookmarks()[0]), Marked::Version(v) if v.number == 2);
        assert!(h.until(WAIT, ready));
        assert!(text_top(&drawn(&mut h), "Bookmarks").is_some());
        h.app.open_bookmark(&b);
        assert!(h.until(WAIT, |a| matches!(&a.browser.selected, Some(Selection::Version(s, _)) if s == "ball")));
        assert!(h.app.browser.expanded.contains("ball"));
        // gone from the disk
        std::fs::remove_dir_all(dir.join("one/WORK/assets/ball")).unwrap();
        h.app.scan_root();
        assert!(h.until(WAIT, |a| matches!(a.marked(&a.bookmarks()[0]), Marked::Missing)));
        // removed: no trace of the section left
        h.app.toggle_bookmark(b);
        assert_eq!(text_top(&drawn(&mut h), "Bookmarks"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Three shots of ten frames, each in JPEG and PNG.
    fn three_shots(tag: &str, w: u32, h: u32) -> (std::path::PathBuf, crate::projects::Store) {
        use crate::projects::{templates, Project, Store};
        let dir = std::env::temp_dir().join(format!("checkmate_assemble_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let img = image::RgbImage::new(w, h);
        for shot in ["sh_0010", "sh_0020", "sh_0030"] {
            for (dept, v) in [("compositing", 1), ("compositing", 2), ("lighting", 7)] {
                let name = format!("{shot}-{dept}-work_v{v:03}");
                let d = dir.join("p/WORK/shots").join(shot).join("images").join(dept).join(&name);
                for ext in ["jpg", "png"] {
                    std::fs::create_dir_all(d.join(ext)).unwrap();
                    for f in 1001..=1010 {
                        img.save(d.join(ext).join(format!("{name}.{f}.{ext}"))).unwrap();
                    }
                }
            }
        }
        let mut store = Store::transient(None);
        store.add(Project::new("p", &dir.join("p").to_string_lossy(), templates::builtin().folders));
        let first = store.list[0].id.clone();
        store.set_active(&first);
        (dir, store)
    }

    fn assembled(tag: &str) -> (std::path::PathBuf, Headless) {
        assembled_at(tag, 16, 8)
    }
    fn assembled_at(tag: &str, w: u32, h: u32) -> (std::path::PathBuf, Headless) {
        let (dir, store) = three_shots(tag, w, h);
        let mut h = with_store(&dir, store);
        h.app.asm.dir = Some(dir.join("edits"));
        assert!(h.until(WAIT, |a| a.browser.shots.len() == 3));
        h.app.set_assemble(true);
        h.frame();
        let names: Vec<String> = h.app.browser.shots.iter().map(|s| s.name.clone()).collect();
        h.app.asm_add_shots(names, crate::app::Place::End);
        assert!(h.until(WAIT, |a| a.asm.edit.items.len() == 3 && a.a.is_some()));
        (dir, h)
    }

    /// Slot A follows the playhead of the edit; Compare comes back as it was.
    #[test]
    fn assemble_plays_shots_in_a_row() {
        let (dir, mut h) = assembled("row");
        let a = &h.app.asm.edit;
        assert!(a.items.iter().all(|i| i.format == "JPG" && i.source.dept == "compositing" && i.source.number == 2));
        assert_eq!(a.items.iter().map(|i| i.start).collect::<Vec<_>>(), [1, 11, 21]);
        h.app.set_pos(15);
        assert_eq!((h.app.play.frame, h.app.a.as_ref().unwrap().version.shot.as_str()), (1005, "sh_0020"));
        // cuts from handles: the shots still touch
        let ids: Vec<u64> = h.app.asm.edit.items.iter().map(|i| i.id).collect();
        h.app.asm_edit(|e| ids.iter().for_each(|id| e.set_handles(*id, 2)));
        assert_eq!(h.app.pos_range(), (1, 18));
        h.app.set_pos(7);
        assert_eq!(h.app.play.frame, 1003);
        // every image, across the cuts, without waiting
        assert!(h.until(WAIT, |a| a.asm.cached_count == 18), "{} images in memory", h.app.asm.cached_count);
        h.app.play.fps_text = "200".into();
        h.app.go_to_start();
        h.app.toggle_play();
        let seen = std::cell::RefCell::new(std::collections::BTreeSet::new());
        assert!(h.until(WAIT, |a| {
            seen.borrow_mut().extend(a.a.as_ref().map(|c| c.version.shot.clone()));
            seen.borrow().len() == 3 && a.asm.pos < 6
        }));
        h.app.stop();
        // other format, same cut
        h.app.asm_set_format(ids[1], "PNG".into());
        assert!(h.until(WAIT, |a| a.asm.edit.get(ids[1]).unwrap().format == "PNG"));
        assert_eq!(h.app.asm.edit.get(ids[1]).unwrap().len(), 6);
        // version opened from the browser: takes the place of the one of its shot
        let v = h.app.asm_clip(ids[2]).unwrap().version.clone();
        let old = std::path::PathBuf::from(v.path.to_string_lossy().replace("v002", "v001"));
        let old =
            crate::scanner::Version { name: v.name.replace("v002", "v001"), number: 1, path: old, scanned: false, ..v };
        h.app.defer(crate::app::Deferred::LoadA(old, None, true));
        assert!(h.until(WAIT, |a| a.asm.edit.get(ids[2]).unwrap().source.number == 1));
        assert_eq!(h.app.asm.edit.items.len(), 3);
        h.app.asm_undo();
        assert!(h.until(WAIT, |a| a.asm_clip(ids[2]).is_some_and(|c| c.version.number == 2)));
        // a hole is black, a drawing of it doesn't need an image
        h.app.asm_edit(|e| e.move_to(ids[2], 40));
        h.app.set_pos(30);
        assert!(h.app.a.is_none());
        h.frame();
        // back to Compare, then to the edit
        h.app.set_assemble(false);
        assert!(h.app.a.is_none());
        h.frame();
        h.app.asm_open_in_compare(ids[0], false);
        assert!(h.until(WAIT, |a| a.a.is_some()));
        h.app.set_frame(1006);
        h.app.set_assemble(true);
        assert_eq!(h.app.asm.pos, 30);
        h.frame();
        h.app.set_assemble(false);
        assert_eq!((h.app.play.frame, h.app.a.as_ref().unwrap().version.shot.as_str()), (1006, "sh_0010"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A shot in reverse: from its cut out to its cut in, all in memory, and played to the next one.
    #[test]
    fn assemble_plays_a_shot_in_reverse() {
        let (dir, mut h) = assembled("reverse");
        let id = h.app.asm.edit.items[1].id;
        h.app.asm_edit(|e| e.set_speed(id, -50.0));
        h.app.asm_edit(|e| e.move_to(3, 31));
        for (pos, frame) in [(10, 1010), (11, 1010), (12, 1010), (13, 1009), (30, 1001), (31, 1001)] {
            h.app.set_pos(pos);
            assert_eq!(h.app.play.frame, frame, "at {pos}");
        }
        assert!(h.until(WAIT, |a| a.asm.cached_count == 40), "{} images in memory", h.app.asm.cached_count);
        h.app.play.fps_text = "200".into();
        h.app.set_pos(9);
        h.app.toggle_play();
        assert!(h.until(WAIT, |a| a.asm.pos > 31));
        h.app.stop();
        h.app.asm_undo();
        h.app.asm_undo();
        assert_eq!(h.app.asm.edit.get(id).unwrap().speed, 100.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A movie in reverse, longer than the cache: decoded from its end, it plays to the next shot. Needs ffmpeg.
    #[test]
    fn assemble_plays_a_movie_in_reverse() {
        let (dir, mut h) = assembled("reverse_movie");
        let mov = dir.join("clip.mov");
        let ok = crate::movie::command_pub("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=640x360:rate=25:duration=8", "-y"])
            .arg(&mov)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return;
        }
        h.app.asm_add(vec![crate::app::Media::File(mov)], crate::app::Place::At { frame: 1, shift: true });
        assert!(h.until(WAIT, |a| a.asm.edit.items.len() == 4 && a.asm.adding == 0));
        let id = h.app.asm.edit.items[0].id;
        assert_eq!(h.app.asm.edit.items[0].len(), 200);
        h.app.asm_edit(|e| e.set_speed(id, -100.0));
        h.app.cache.clear();
        h.app.cache.set_budget_mb(80);
        h.app.go_to_start();
        assert_eq!(h.app.play.frame, 200);
        assert!(h.until(WAIT, |a| a.asm_ready(1) && a.asm_ready(10)), "the end of the movie isn't read first");
        assert!(!h.app.asm_ready(200), "the whole movie fits, the test proves nothing");
        h.app.play.fps_text = "100".into();
        h.app.toggle_play();
        assert!(h.until(WAIT, |a| a.asm.pos > 202), "stuck at {}", h.app.asm.pos);
        h.app.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The position and scale tool in the viewer: a corner of the frame scales the picture, its inside moves it.
    #[test]
    fn assemble_frame_moves_and_scales_the_picture() {
        let (dir, mut h) = assembled_at("frame", 160, 90);
        let id = h.app.asm.cur.unwrap();
        h.app.asm.tool = crate::app::Tool::Place;
        assert!(h.until(WAIT, |a| a.view.shown[0].is_some()));
        // white squares of the handles
        let handles = |shapes: &[egui::epaint::ClippedShape]| -> Vec<egui::Rect> {
            let square = |c: &egui::epaint::ClippedShape| match &c.shape {
                egui::Shape::Rect(r) if r.fill == egui::Color32::WHITE && r.rect.size() == egui::Vec2::splat(10.0) => {
                    Some(r.rect)
                }
                _ => None,
            };
            shapes.iter().filter_map(square).collect()
        };
        let shapes = drawn(&mut h);
        let c = handles(&shapes);
        assert_eq!(c.len(), 4);
        let center = c[0].center() + (c[2].center() - c[0].center()) / 2.0;
        let drag = |h: &mut Headless, from: egui::Pos2, to: egui::Pos2| {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let mid = from + (to - from) * 0.5;
            drawn_after(h, vec![egui::Event::PointerMoved(from), button(from, true)]);
            drawn_after(h, vec![egui::Event::PointerMoved(mid), egui::Event::PointerMoved(to)]);
            drawn_after(h, vec![button(to, false)])
        };
        let corner = c[2].center();
        let shapes = drag(&mut h, corner, center + (corner - center) * 0.5);
        let i = h.app.asm.edit.get(id).unwrap();
        assert_eq!((i.scale, i.pos), (50.0, [0.0, 0.0]));
        // the frame follows
        let half = handles(&shapes);
        assert!((half[2].center() - center).length() < (corner - center).length() * 0.55);
        let right = center + egui::vec2(h.app.view.zoom * 20.0, 0.0);
        drag(&mut h, center, right);
        let i = h.app.asm.edit.get(id).unwrap();
        assert_eq!((i.scale, i.pos), (50.0, [20.0, 0.0]));
        h.app.asm_undo();
        h.app.asm_undo();
        let i = h.app.asm.edit.get(id).unwrap();
        assert_eq!((i.scale, i.pos), (100.0, [0.0, 0.0]));
        // another tool: no frame
        h.app.asm.tool = crate::app::Tool::Select;
        assert!(handles(&drawn(&mut h)).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Longer than the cache: the images ahead of the playhead replace those behind it, playback goes to the end.
    #[test]
    fn assemble_plays_an_edit_longer_than_the_cache() {
        let (dir, mut h) = assembled_at("long", 1024, 512);
        assert!(h.until(WAIT, |a| a.asm.cached_count == 30));
        let mb = (h.app.cache.used_bytes() >> 20) as u64 * 2 / 3;
        h.app.cache.set_budget_mb(mb);
        h.app.cache.clear();
        h.app.go_to_start();
        h.app.play.fps_text = "50".into();
        h.app.toggle_play();
        assert!(h.until(WAIT, |a| a.asm.pos >= 28), "stuck at {}", h.app.asm.pos);
        assert!(h.app.cache.used_bytes() <= (mb as usize) << 20, "over the budget");
        h.app.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same version opened again keeps its images (they were read again and again), and another department takes
    /// the place of a shot. A hole of the edit isn't counted as images to read.
    #[test]
    fn assemble_replaces_the_media_of_a_shot() {
        let (dir, mut h) = assembled("replace");
        let ids: Vec<u64> = h.app.asm.edit.items.iter().map(|i| i.id).collect();
        h.app.asm_edit(|e| e.push(ids[1], 6));
        assert!(h.until(WAIT, |a| a.asm.cached_count == 30 && a.asm.shown_count == 30));
        let v = h.app.asm_clip(ids[1]).unwrap().version.clone();
        h.app.defer(crate::app::Deferred::LoadA(v, None, true));
        assert!(h.until(WAIT, |a| a.asm.adding == 0));
        // the count is only made a few times a second
        h.until(Duration::from_millis(400), |_| false);
        assert!(h.until(WAIT, |a| a.asm.cached_count == 30), "{} images in memory", h.app.asm.cached_count);
        h.app.asm_edit(|e| e.set_handles(ids[1], 2));
        h.app.asm_depts(ids[1]);
        assert!(h.until(WAIT, |a| a.browser.shots.iter().any(|s| s.name == "sh_0020" && s.scanned)));
        assert_eq!(h.app.asm_depts(ids[1]), ["compositing", "lighting"]);
        h.app.asm_set_dept(ids[1], "lighting".into());
        assert!(h.until(WAIT, |a| a.asm.edit.get(ids[1]).unwrap().source.dept == "lighting"));
        let i = h.app.asm.edit.get(ids[1]).unwrap();
        assert_eq!((i.source.number, i.format.as_str(), i.src_in(), i.src_out()), (7, "JPG", 1003, 1008));
        assert!(h.until(WAIT, |a| a.asm.cached_count == 26));
        // the versions listed are those of the new department
        let l = h.app.asm_dept_versions(ids[1]);
        assert!(!l.is_empty() && l.iter().all(|v| v.dept == "lighting"));
        assert_eq!(l[0].number, 7);
        // shown in the browser: unfolded down to its version, even from another sub-folder
        h.app.layout.show_browser = false;
        h.app.show_folder("assets");
        h.frame();
        h.app.asm_reveal(ids[1]);
        let key = l[0].key();
        let sel = |a: &App| matches!(&a.browser.selected, Some(crate::app::Selection::Version(s, k)) if s == "sh_0020" && *k == key);
        assert!(h.until(WAIT, sel));
        assert!(h.app.layout.show_browser && h.app.browser.expanded.contains("sh_0020"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file dropped from the explorer is that file: no list of the other media of its folder, and undo works.
    #[test]
    fn assemble_keeps_a_dropped_file() {
        let (dir, mut h) = assembled("dropped");
        let d = dir.join("drop");
        std::fs::create_dir_all(&d).unwrap();
        image::RgbImage::new(16, 8).save(d.join("still.jpg")).unwrap();
        for f in 1..=4 {
            image::RgbImage::new(16, 8).save(d.join(format!("seq.{f:04}.jpg"))).unwrap();
        }
        let mov = d.join("clip.mov");
        let ok = crate::movie::command_pub("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=64x32:rate=25:duration=0.4", "-y"])
            .arg(&mov)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return;
        }
        h.app.defer(crate::app::Deferred::OpenDropped(vec![mov.clone()]));
        assert!(h.until(WAIT, |a| a.asm.edit.items.len() == 4));
        let id = h.app.asm.edit.items[3].id;
        h.app.asm_edit(|e| e.set_cut(id, 3, 9, false));
        let it = h.app.asm.edit.items[3].clone();
        assert_eq!(h.app.asm_clip(id).unwrap().version.sequences.len(), 1);
        assert_eq!(h.app.asm_in_browser(id), None);
        // another media, shorter than the cut: the fields of the cut leave it as it is, so undo isn't undone
        h.app.set_pos(it.start);
        let steps = h.app.asm.undo_steps();
        let still = crate::app::Media::File(d.join("seq.0001.jpg"));
        h.app.asm_add(vec![still], crate::app::Place::Replace(id));
        assert!(h.until(WAIT, |a| a.asm.adding == 0));
        h.until(Duration::from_millis(300), |_| false);
        let now = h.app.asm.edit.items[3].clone();
        assert_eq!((now.format.as_str(), now.src_in(), now.src_out()), ("JPG", 3, 9));
        assert_eq!(h.app.asm.undo_steps(), steps + 1);
        h.app.asm_undo();
        h.until(Duration::from_millis(300), |_| false);
        assert_eq!(h.app.asm.edit.items[3], it);
        assert!(h.until(WAIT, |a| a.asm_clip(id).is_some_and(|c| c.seq.label() == "clip.mov")));
        assert_eq!(h.app.asm_clip(id).unwrap().version.sequences.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The one saved edit of a test project.
    fn edit_file(dir: &std::path::Path) -> std::path::PathBuf {
        let l = std::fs::read_dir(dir.join("edits")).unwrap().flatten().map(|e| e.path());
        l.into_iter().find(|p| p.extension().is_some_and(|e| e == "json")).unwrap()
    }

    #[test]
    fn assemble_edit_comes_back_at_the_next_launch() {
        let (dir, mut h) = assembled("saved");
        let id = h.app.asm.edit.items[1].id;
        h.app.asm_edit(|e| {
            e.set_cut(id, 1003, 1005, true);
            e.set_speed(id, 50.0);
        });
        h.app.set_pos(12);
        h.app.asm_save();
        let items = h.app.asm.edit.items.clone();
        let store = std::mem::take(&mut h.app.projects);
        drop(h);
        let mut h = with_store(&dir, store);
        h.app.asm.dir = Some(dir.join("edits"));
        h.app.set_assemble(true);
        assert_eq!(h.app.asm.edit.items, items);
        assert!(h.until(WAIT, |a| a.a.is_some()));
        assert_eq!((h.app.asm.pos, h.app.play.frame), (12, 1003));
        // a file that can't be read is left alone
        h.app.set_assemble(false);
        let store = std::mem::take(&mut h.app.projects);
        drop(h);
        let file = edit_file(&dir);
        std::fs::write(&file, "{ later").unwrap();
        let mut h = with_store(&dir, store);
        h.app.asm.dir = Some(dir.join("edits"));
        h.app.set_assemble(true);
        assert!(h.app.asm.edit.is_empty() && h.app.dialog.is_some());
        h.app.asm_edit(|e| {
            e.insert(items, 1, false);
        });
        h.app.asm_save();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ later");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same edit in two windows: looking at it never writes over the other's, changing it keeps the other's aside.
    #[test]
    fn assemble_edit_of_another_window_is_kept() {
        let (dir, mut h) = assembled("two_windows");
        h.app.asm_edit(|e| e.set_speed(1, 50.0));
        h.app.asm_save();
        let file = edit_file(&dir);
        let other = std::fs::read_to_string(&file).unwrap().replace("50.0", "75.0");
        std::fs::write(&file, &other).unwrap();
        // only the playhead moved here
        h.app.set_pos(h.app.asm.pos + 3);
        h.app.asm_save();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), other);
        assert!(h.app.dialog.is_none());
        h.app.asm_edit(|e| e.set_speed(1, 25.0));
        h.app.asm_save();
        assert!(std::fs::read_to_string(&file).unwrap().contains("25.0"));
        assert_eq!(std::fs::read_to_string(file.with_extension("other.json.bak")).unwrap(), other);
        assert!(h.app.dialog.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The timeline with the mouse: a block moved, trimmed, slipped; a shot of the browser dropped between two others.
    #[test]
    fn assemble_timeline_follows_the_mouse() {
        use crate::app::Tool;
        let (dir, mut h) = assembled("mouse");
        h.app.asm.two_tracks = true;
        h.app.asm.snap = false;
        h.app.asm.window = Some(h.app.asm.edit.items[0].id);
        drawn(&mut h);
        h.app.asm.window = None;
        let ids: Vec<u64> = h.app.asm.edit.items.iter().map(|i| i.id).collect();
        let shapes = drawn(&mut h);
        let at = |shapes: &[egui::epaint::ClippedShape], t: &str| -> Vec<egui::Pos2> {
            let text = |c: &egui::epaint::ClippedShape| match &c.shape {
                egui::Shape::Text(s) if s.galley.text() == t => Some(s.pos),
                _ => None,
            };
            shapes.iter().filter_map(text).collect()
        };
        // the names in the blocks (the first ones are in the browser)
        let block = |shapes: &[egui::epaint::ClippedShape], t: &str| {
            at(shapes, t).into_iter().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap() + egui::vec2(20.0, 8.0)
        };
        let (b2, b3) = (block(&shapes, "sh_0020"), block(&shapes, "sh_0030"));
        let ppf = (block(&shapes, "sh_0030").x - block(&shapes, "sh_0010").x) / 20.0;
        let drag = |h: &mut Headless, from: egui::Pos2, to: egui::Pos2| {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let mid = from + (to - from) * 0.5;
            drawn_after(h, vec![egui::Event::PointerMoved(from), button(from, true)]);
            drawn_after(h, vec![egui::Event::PointerMoved(mid), egui::Event::PointerMoved(to)]);
            drawn_after(h, vec![button(to, false)]);
        };
        drag(&mut h, b3, b3 + egui::vec2(ppf * 5.0, 0.0));
        assert_eq!(h.app.asm.edit.get(ids[2]).unwrap().start, 26);
        h.app.asm_undo();
        // with the one after it
        h.app.asm.tool = Tool::Push;
        drag(&mut h, b2, b2 + egui::vec2(ppf * 4.0, 0.0));
        assert_eq!(h.app.asm.edit.items.iter().map(|i| i.start).collect::<Vec<_>>(), [1, 15, 25]);
        h.app.asm_undo();
        h.app.asm.tool = Tool::Trim;
        drag(&mut h, b2, b2 + egui::vec2(ppf * 2.0, 0.0));
        let i = h.app.asm.edit.get(ids[1]).unwrap().clone();
        assert_eq!((i.cut_in, i.start, i.end()), (1003, 13, 21));
        // the view follows the length of the edit, unchanged here
        h.app.asm.tool = Tool::Slip;
        drag(&mut h, b2 + egui::vec2(ppf * 3.0, 0.0), b2 + egui::vec2(ppf * 4.0, 0.0));
        assert_eq!(h.app.asm.edit.get(ids[1]).unwrap().slip, -1);
        h.app.asm.tool = Tool::Select;
        // from the browser, on the left half of the second shot
        let row = at(&shapes, "sh_0010").into_iter().min_by(|a, b| a.x.total_cmp(&b.x)).unwrap() + egui::vec2(8.0, 6.0);
        let start = h.app.asm.edit.get(ids[1]).unwrap().start;
        drag(&mut h, row, b2 + egui::vec2(ppf * 2.5, 0.0));
        assert!(h.until(WAIT, |a| a.asm.edit.items.len() == 4));
        let new = h.app.asm.edit.items.iter().find(|i| !ids.contains(&i.id)).unwrap();
        assert_eq!((new.source.shot.as_str(), new.start), ("sh_0010", start));
        assert_eq!(h.app.asm.edit.get(ids[1]).unwrap().start, start + 10);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Notes of an edit: on one shot, in its version; over several, in the edit, and they follow the shots.
    /// The settings of a shot come out from under the top of its block and stop just over it.
    #[test]
    fn assemble_settings_come_out_of_the_block() {
        let (dir, mut h) = assembled("settings");
        drawn(&mut h);
        h.app.asm_open_settings(h.app.asm.edit.items[1].id);
        let id = egui::Id::unique(("os_window_inside", "assemble_shot"));
        let mut tops = vec![];
        for _ in 0..100 {
            let shapes = drawn(&mut h);
            let (Some(r), Some((at, _))) = (h.ctx.memory(|m| m.area_rect(id)), h.app.asm.window_at) else { continue };
            let title = |c: &&egui::epaint::ClippedShape| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text() == "Transform");
            if let Some(c) = shapes.iter().find(title) {
                assert!(r.bottom() <= at.y + 1.0 || c.clip_rect.bottom() <= at.y, "seen over the block");
            }
            tops.push(r.top());
            if r.bottom() <= at.y + 1.0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let (r, at) = (h.ctx.memory(|m| m.area_rect(id)).unwrap(), h.app.asm.window_at.unwrap().0);
        assert!((r.bottom() - at.y).abs() <= 1.0, "{r:?} over {at:?}");
        assert!(tops.len() > 2 && tops.windows(2).all(|w| w[1] <= w[0]), "always up: {tops:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn assemble_clears_every_note_of_the_edit() {
        let (dir, mut h) = assembled("clear_notes");
        h.app.store = crate::annotations::AnnotationStore::at(dir.join("notes"));
        let ids: Vec<u64> = h.app.asm.edit.items.iter().map(|i| i.id).collect();
        let file = h.app.asm.edit.get(ids[1]).unwrap().source.path.clone();
        h.app.asm_edit(|e| e.set_cut(ids[1], 1003, 1010, true));
        // a shot that isn't the one shown: a note cut away, and one on the timeline
        for (f, text) in [(1001, "cut away"), (1005, "seen")] {
            let id = h.app.store.notes(&file).add_empty(f);
            h.app.store.notes(&file).set_text(&id, text);
        }
        h.app.refresh_note_marks();
        // and one over two shots
        h.app.set_pos(3);
        h.app.add_text_note();
        let id = h.app.notes.selected.clone().unwrap();
        h.app.set_note_text(&id, "both");
        let on_second = h.app.asm.edit.get(ids[1]).unwrap().start + 1;
        h.app.asm_set_note(Some(ids[0]), &id, 3, on_second);
        assert_eq!(h.app.notes_count(), 2);
        h.app.clear_all_shapes();
        assert_eq!((h.app.notes_count(), h.app.asm.notes.len()), (0, 0));
        let left: Vec<&str> = h.app.store.notes(&file).notes.iter().map(|n| n.text.as_str()).collect();
        assert_eq!(left, ["cut away"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn assemble_notes_go_over_several_shots() {
        let (dir, mut h) = assembled("notes");
        h.app.store = crate::annotations::AnnotationStore::at(dir.join("notes"));
        let ids: Vec<u64> = h.app.asm.edit.items.iter().map(|i| i.id).collect();
        let file = |h: &Headless, k: usize| h.app.asm.edit.get(ids[k]).unwrap().source.path.clone();
        let list = |h: &Headless| -> Vec<(Option<u64>, i64, i64)> {
            h.app.asm.notes.iter().map(|n| (n.shot, n.from, n.to)).collect()
        };
        // a shot that isn't shown has notes of its own, one of them in its handles
        let (f1, f2) = (file(&h, 0), file(&h, 1));
        h.app.asm_edit(|e| e.set_cut(ids[1], 1003, 1010, true));
        for f in [1001, 1005] {
            let id = h.app.store.notes(&f2).add_empty(f);
            h.app.store.notes(&f2).set_text(&id, "other");
            h.app.store.notes(&f2).save();
        }
        h.app.refresh_note_marks();
        let start = h.app.asm.edit.get(ids[1]).unwrap().start;
        assert_eq!(list(&h), [(Some(ids[1]), start + 2, start + 2)]);
        // typed on the first shot: there in Compare
        h.app.set_pos(3);
        h.app.add_text_note();
        let id = h.app.notes.selected.clone().unwrap();
        h.app.set_note_text(&id, "raccord");
        assert_eq!(list(&h)[0], (Some(ids[0]), 3, 3));
        h.app.asm_set_note(Some(ids[0]), &id, 2, 5);
        let n = h.app.store.notes(&f1).notes[0].clone();
        assert_eq!((n.frame_in, n.frame_out, n.text.as_str()), (1002, 1005, "raccord"));
        // its bar pulled over the third shot
        drawn(&mut h);
        let shapes = drawn(&mut h);
        let bar = |shapes: &[egui::epaint::ClippedShape]| {
            let light = egui::Color32::from_rgb(0xff, 0xea, 0xb0);
            let rect = |c: &egui::epaint::ClippedShape| match &c.shape {
                egui::Shape::Rect(r) if r.fill == light => Some(r.rect),
                _ => None,
            };
            shapes.iter().find_map(rect).unwrap()
        };
        let r = bar(&shapes);
        let ppf = (r.width() + 1.0) / 4.0;
        let third = h.app.asm.edit.get(ids[2]).unwrap().start;
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let from = r.right_center();
        let to = egui::pos2(r.left() + ppf * ((third + 1 - 2) as f32 + 0.5), from.y);
        drawn_after(&mut h, vec![egui::Event::PointerMoved(from), button(from, true)]);
        drawn_after(&mut h, vec![egui::Event::PointerMoved(from + (to - from) * 0.5)]);
        drawn_after(&mut h, vec![egui::Event::PointerMoved(to)]);
        assert!(!h.app.store.notes(&f1).notes.is_empty(), "nothing moves before the release");
        drawn_after(&mut h, vec![button(to, false)]);
        assert_eq!(list(&h)[0], (None, 2, third + 1));
        assert!(h.app.store.notes(&f1).notes.is_empty());
        assert_eq!((h.app.asm.pos, h.app.notes.selected.as_ref()), (third + 1, Some(&id)));
        // shown on every shot it covers, with what is drawn on it
        let s = crate::annotations::Shape {
            kind: "rect".into(),
            pts: vec![[2.0, 2.0], [6.0, 6.0]],
            color: "#ff3b30".into(),
            width: 3.0,
            text: None,
            size: None,
            side: 0,
        };
        h.app.add_shape(s.clone());
        h.app.set_pos(start);
        assert_eq!(h.app.shown_shapes(), vec![s]);
        h.app.asm_edit(|e| e.get_mut(ids[1]).unwrap().scale = 50.0);
        assert_eq!(h.app.shown_shapes()[0].pts, [[-4.0, 0.0], [4.0, 8.0]], "at the same place of the frame");
        // the review: every note of the edit, each with the image of its shot, and slot A as it was
        let (pos, cur) = (h.app.asm.pos, h.app.asm.cur);
        h.app.preview_review();
        assert_eq!((h.app.asm.pos, h.app.asm.cur), (pos, cur), "at once, before the images are read");
        assert!(h.until(Duration::from_secs(20), review_ready));
        let r = &h.app.notes.preview.as_ref().unwrap().review;
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(r.anchors.len(), 2);
        let texts: Vec<&str> = r
            .pages
            .iter()
            .flatten()
            .filter_map(|i| match i {
                crate::pdf::Item::Text { s, .. } => Some(s.as_str()),
                _ => None,
            })
            .collect();
        for t in ["p", "Edit", "sh_0010 – sh_0030", "sh_0020"] {
            assert!(texts.contains(&t), "{t} in {texts:?}");
        }
        assert_eq!((h.app.asm.pos, h.app.asm.cur, h.app.asm.edit.items.len()), (pos, cur, 3));
        assert!(ids.iter().all(|id| h.app.asm_clip(*id).is_some()));
        h.app.notes.preview = None;
        // follows its shots, and undo brings it back
        h.app.asm_edit(|e| e.move_to(ids[2], third + 10));
        assert_eq!(list(&h)[0], (None, 2, third + 11));
        h.app.asm_remove(&ids[2..], false);
        h.app.asm_undo();
        h.app.asm_undo();
        assert_eq!(list(&h)[0], (None, 2, third + 1));
        // the text is kept, and the general note of the edit isn't the one of a version
        h.app.set_note_text(&id, "raccord lumière");
        h.app.notes.text = "edit".into();
        h.app.save_note();
        h.app.set_assemble(false);
        assert_eq!(h.app.notes.text, "");
        h.app.store = crate::annotations::AnnotationStore::at(dir.join("notes"));
        h.app.set_assemble(true);
        h.frame();
        assert_eq!(h.app.notes.text, "edit");
        assert_eq!(h.app.asm.notes[0].body, "raccord lumière");
        assert_eq!(h.app.store.notes(&f1).note, "");
        // back on one shot: a note of its version again
        h.app.asm_set_note(None, &id, start, start + 1);
        let n = h.app.store.notes(&f2).notes.iter().find(|n| n.id == id).cloned().unwrap();
        assert_eq!((n.frame_in, n.frame_out, n.on), (1003, 1004, None));
        assert_eq!(n.shapes[0].pts, [[-4.0, 0.0], [4.0, 8.0]]);
        // from note to note, over the whole edit
        h.app.set_pos(1);
        h.app.jump_annot(1);
        assert_eq!(h.app.asm.pos, start);
        h.app.jump_annot(1);
        assert_eq!(h.app.asm.pos, start + 2);
        h.app.delete_note(&id);
        assert_eq!(list(&h), [(Some(ids[1]), start + 2, start + 2)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// First and last frames of a note, typed or dragged in the panel: anywhere in the edit, past the other notes.
    #[test]
    fn assemble_note_frames_reach_the_whole_edit() {
        let (dir, mut h) = assembled("note_fields");
        h.app.store = crate::annotations::AnnotationStore::at(dir.join("notes"));
        h.app.layout.show_notes = true;
        for f in [4, 9, 15] {
            h.app.set_pos(f);
            h.app.add_text_note();
            let id = h.app.notes.selected.clone().unwrap();
            h.app.set_note_text(&id, &format!("n{f}"));
        }
        let id = h.app.notes.selected.clone().unwrap();
        h.app.asm_set_note(Some(h.app.asm.edit.items[1].id), &id, 15, 17);
        h.app.notes.focus_text = false;
        let field = |h: &mut Headless, t: &str| {
            drawn(h);
            let text = |c: &egui::epaint::ClippedShape| match &c.shape {
                egui::Shape::Text(s) if s.galley.text() == t && s.pos.x > c.clip_rect.left() => {
                    Some(s.pos + s.galley.size() / 2.0)
                }
                _ => None,
            };
            // the panel is on the right
            let l: Vec<egui::Pos2> = drawn(h).iter().filter_map(text).collect();
            l.into_iter().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap()
        };
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let range = |h: &Headless| h.app.asm_note(&id).map(|n| (n.shot.is_some(), n.from, n.to)).unwrap();
        let typed = |h: &mut Headless, was: &str, new: &str| {
            let at = field(h, was);
            drawn_after(h, vec![egui::Event::PointerMoved(at), button(at, true)]);
            drawn_after(h, vec![button(at, false)]);
            drawn(h);
            for c in new.chars() {
                drawn_after(h, vec![egui::Event::Text(c.to_string())]);
            }
            let key = |pressed| egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Default::default(),
            };
            drawn_after(h, vec![key(true), key(false)]);
            drawn(h);
        };
        typed(&mut h, "17", "26");
        assert_eq!(range(&h), (false, 15, 26));
        typed(&mut h, "15", "2");
        assert_eq!(range(&h), (false, 2, 26), "before the notes that were before it");
        typed(&mut h, "2", "15");
        assert_eq!(range(&h), (false, 15, 26));
        // dragged to the left, over the starts of the other notes, to the first frame
        let at = field(&mut h, "15");
        drawn_after(&mut h, vec![egui::Event::PointerMoved(at), button(at, true)]);
        for k in 1..=20 {
            drawn_after(&mut h, vec![egui::Event::PointerMoved(at - egui::vec2(5.0 * k as f32, 0.0))]);
        }
        drawn_after(&mut h, vec![button(at - egui::vec2(100.0, 0.0), false)]);
        assert_eq!(range(&h), (false, 1, 26));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Several shots selected: rectangle, range, all; then removed together.
    #[test]
    fn assemble_selects_several_shots() {
        let (dir, mut h) = assembled("select");
        h.app.asm.two_tracks = true;
        let ids: Vec<u64> = h.app.asm.edit.items.iter().map(|i| i.id).collect();
        // a hole after the first shot
        h.app.asm_edit(|e| e.push(2, 10));
        let shapes = drawn(&mut h);
        let name = |t: &str| {
            let text = |c: &egui::epaint::ClippedShape| match &c.shape {
                egui::Shape::Text(s) if s.galley.text() == t => Some(s.pos),
                _ => None,
            };
            shapes.iter().filter_map(text).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap() + egui::vec2(20.0, 8.0)
        };
        let (b1, b2, b3) = (name("sh_0010"), name("sh_0020"), name("sh_0030"));
        let ctrl = egui::Modifiers::COMMAND;
        let drag = |h: &mut Headless, from: egui::Pos2, to: egui::Pos2, modifiers: egui::Modifiers| {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            };
            let mid = from + (to - from) * 0.5;
            drawn_with(h, vec![egui::Event::PointerMoved(from), button(from, true)], modifiers);
            drawn_with(h, vec![egui::Event::PointerMoved(mid), egui::Event::PointerMoved(to)], modifiers);
            drawn_with(h, vec![button(to, false)], modifiers);
        };
        let selected = |h: &Headless| h.app.asm.selected.iter().copied().collect::<Vec<_>>();
        // from the empty part of the first track, left of the third shot, to the third and second ones
        let empty = egui::pos2(b2.x, b1.y);
        drag(&mut h, empty, b3, Default::default());
        assert_eq!(selected(&h), [ids[2]]);
        drag(&mut h, empty, egui::pos2(b3.x, b2.y), Default::default());
        assert_eq!(selected(&h), [ids[1], ids[2]]);
        assert!(h.app.asm.lasso.is_none());
        // on a block with Ctrl: adds, and moves nothing
        let was = h.app.asm.edit.clone();
        drag(&mut h, b1, b1 + egui::vec2(12.0, 0.0), ctrl);
        assert_eq!(selected(&h), ids);
        assert_eq!(h.app.asm.edit, was);
        // the shots selected move together
        drag(&mut h, empty, egui::pos2(b3.x, b2.y), Default::default());
        h.app.asm.snap = false;
        drag(&mut h, b2, b2 + egui::vec2(60.0, 0.0), Default::default());
        let d: Vec<i64> = h.app.asm.edit.items.iter().zip(&was.items).map(|(a, b)| a.start - b.start).collect();
        assert!(d[0] == 0 && d[1] > 0 && d[1] == d[2], "{d:?}");
        h.app.asm_undo();
        // click, then Shift + click
        drag(&mut h, b1, b1, Default::default());
        assert_eq!(selected(&h), [ids[0]]);
        drag(&mut h, b3, b3, egui::Modifiers::SHIFT);
        assert_eq!(selected(&h), ids);
        drag(&mut h, b2, b2, ctrl);
        assert_eq!(selected(&h), [ids[0], ids[2]]);
        (crate::app::HK_SELECT_ALL.run)(&mut h.app, &h.ctx.clone());
        assert_eq!(selected(&h), ids);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// One frame with these events, then the shapes of the following ones.
    fn drawn_after(h: &mut Headless, events: Vec<egui::Event>) -> Vec<egui::epaint::ClippedShape> {
        drawn_with(h, events, Default::default())
    }
    /// The same with keys held.
    fn drawn_with(
        h: &mut Headless,
        events: Vec<egui::Event>,
        modifiers: egui::Modifiers,
    ) -> Vec<egui::epaint::ClippedShape> {
        for e in events {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN)),
                time: Some(h.t0.elapsed().as_secs_f64()),
                events: vec![egui::Event::ModifiersChanged(modifiers), e],
                ..Default::default()
            };
            let mut out = h.ctx.run_ui(input, |ui| crate::ui::draw(&mut h.app, ui));
            out.textures_delta.clear();
        }
        drawn(h)
    }

    /// A media from outside the project: offered in the browser while it is in A, kept as a bookmark, grey once gone
    /// from the disk; the viewer's right-click menu does the same.
    #[test]
    fn dropped_media_and_viewer_menu() {
        use crate::i18n::tr;
        let (dir, store) = two_projects("dropped");
        let img = image::RgbImage::new(4, 2);
        let loose = dir.join("elsewhere");
        std::fs::create_dir_all(&loose).unwrap();
        for f in 1001..=1010 {
            img.save(loose.join(format!("plate.{f}.png"))).unwrap();
        }
        let mut h = with_store(&dir, store);
        assert!(h.until(WAIT, |a| a.shot("sh_0010").is_some()));
        h.app.open_file(loose.join("plate.1003.png"));
        assert!(h.until(WAIT, |a| a.a.is_some()));
        assert_eq!(h.app.dropped_media().len(), 1);
        assert!(text_top(&drawn(&mut h), tr("déposé")).is_some());
        // right click in the viewer
        let pos = egui::pos2(SCREEN.x * 0.6, SCREEN.y * 0.4);
        let click = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        };
        let shapes = drawn_after(&mut h, vec![egui::Event::PointerMoved(pos), click(true), click(false)]);
        let y = |t: &'static str| text_top(&shapes, tr(t)).unwrap_or_else(|| panic!("{t} not drawn"));
        assert!(y("Ouvrir le dossier") < y("Copier le chemin"));
        h.app.toggle_slot_bookmark(0);
        assert!(h.until(WAIT, |a| a.bookmarked_media().len() == 1));
        assert!(h.app.dropped_media().is_empty());
        let shapes = drawn(&mut h);
        assert!(text_top(&shapes, tr("externe")).is_some() && text_top(&shapes, tr("déposé")).is_none());
        // a version of the project dropped on the browser: a normal bookmark, A stays
        let ver = dir.join("one/WORK/shots/sh_0010/images/compositing/sh_0010-compositing-work_v001");
        h.app.bookmark_media(vec![ver]);
        assert!(h.until(WAIT, |a| a.bookmarks().len() == 1));
        assert!(h.app.a.as_ref().unwrap().version.path.starts_with(&loose));
        // gone from the disk
        std::fs::remove_dir_all(&loose).unwrap();
        h.app.scan_root();
        assert!(h.until(WAIT, |a| a.browser.media_there.values().any(|there| !there)));
        // removed
        h.app.toggle_slot_bookmark(0);
        assert!(h.app.bookmarked_media().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The built-in template has an OUT sub-folder; a project without that folder says so.
    #[test]
    fn missing_out_folder() {
        let (dir, store) = two_projects("no_out");
        let mut h = with_store(&dir, store);
        h.app.show_folder("OUT");
        assert!(h.until(WAIT, |a| a.browser.shots_msg.contains("« OUT »") || a.browser.shots_msg.contains("“OUT”")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// In and out points typed in the playback bar.
    #[test]
    fn in_out_fields() {
        let mut h = Headless::new(None);
        (h.app.play.first, h.app.play.last) = (1001, 1100);
        let range = |a: &App| (a.play.inp, a.play.out);
        h.app.edit_range(false, 1010);
        h.app.edit_range(true, 1050);
        assert_eq!(range(&h.app), (Some(1010), Some(1050)));
        // outside the media: its first or last frame, so no point
        h.app.edit_range(true, 5000);
        assert_eq!(range(&h.app), (Some(1010), None));
        h.app.edit_range(false, 0);
        assert_eq!(range(&h.app), (None, None));
        // an in point after the out point replaces it
        h.app.edit_range(true, 1020);
        h.app.edit_range(false, 1030);
        assert_eq!(range(&h.app), (Some(1030), None));
    }

    /// Free sub-folder: dates, then the real folders (chains on one row); filter by format, bookmarked folder, media
    /// in A with the other media of the date in its menu, and everything back in place at the next launch.
    #[test]
    fn free_sub_folder() {
        use crate::app::{Deferred, Marked, Selection};
        let (dir, store) = two_projects("free");
        let out = dir.join("one/OUT");
        let img = image::RgbImage::new(4, 2);
        for d in ["2026-12-05", "2026-12-07 - Send Client/shots/jpg/v001", "2026-12-07 - Send Client/stills"] {
            std::fs::create_dir_all(out.join(d)).unwrap();
        }
        for f in [1001, 1002] {
            img.save(out.join(format!("2026-12-07 - Send Client/shots/jpg/v001/comp.{f}.png"))).unwrap();
        }
        img.save(out.join("2026-12-07 - Send Client/stills/lamp.png")).unwrap();
        std::fs::write(out.join("2026-12-07 - Send Client/edit.mov"), "x").unwrap();
        let day = "2026-12-07 - Send Client";
        let mut h = with_store(&dir, store);
        h.app.show_folder("OUT");
        assert!(h.until(WAIT, |a| a.shot(day).is_some()));
        assert_eq!(h.app.browser.shots[0].name, day);
        // nothing is read before the date is expanded
        assert!(!h.app.shot(day).unwrap().scanned);
        h.app.expand_shot(day);
        assert!(h.until(WAIT, |a| a.shot(day).is_some_and(|s| s.scanned)));
        let shapes = drawn(&mut h);
        let y = |t: &str| text_top(&shapes, t);
        assert!(y("edit") < y("shots / jpg / v001") && y("shots / jpg / v001") < y("comp") && y("comp") < y("stills"));
        assert!(y("edit").is_some());
        // formats
        h.app.browser.dept_filter.remove("mov");
        h.app.browser.filter_active = true;
        let shapes = drawn(&mut h);
        assert!(text_top(&shapes, "edit").is_none() && text_top(&shapes, "comp").is_some());
        // a bookmarked folder goes back to its place, unfolded
        let b = h.app.bookmark_folder(day, "shots/jpg/v001");
        h.app.toggle_bookmark(b.clone());
        assert!(matches!(h.app.marked(&b), Marked::Shot));
        h.app.browser.collapsed_groups.insert((day.into(), String::new(), "stills".into()));
        h.app.open_bookmark(&b);
        assert!(matches!(&h.app.browser.selected, Some(Selection::Folder(_, g)) if g == "shots/jpg/v001"));
        // A, and the other media of the date
        let v = h.app.shot(day).unwrap().departments[0].versions[1].clone();
        assert_eq!((v.label().as_str(), v.short().as_str()), ("comp", "shots/jpg/v001/comp"));
        h.app.defer(Deferred::LoadA(v.clone(), None, true));
        assert!(h.until(WAIT, |a| a.a.is_some()));
        assert_eq!(h.app.version_items().len(), 3);
        h.app.save_session();
        h.app.store_view();
        let store = std::mem::take(&mut h.app.projects);
        drop(h);
        let mut h = with_store(&dir, store);
        h.app.read_session();
        assert!(h.until(WAIT, |a| a.a.is_some() && a.shot(day).is_some_and(|s| s.scanned)));
        assert_eq!(h.app.a.as_ref().unwrap().version.path, v.path);
        assert!(matches!(&h.app.browser.selected, Some(Selection::Version(s, _)) if s == day));
        assert!(h.app.browser.collapsed_groups.iter().any(|g| g.2 == "stills"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Without a project, the browser only offers to add one.
    #[test]
    fn browser_without_project() {
        let mut h = Headless::new(None);
        let shapes = drawn(&mut h);
        assert!(text_top(&shapes, crate::i18n::tr("Ajouter un projet")).is_some());
        assert!(text_top(&shapes, crate::i18n::tr("Filtrer les shots… (ex. 20 → 0020, 0120)")).is_none());
    }

    /// The browser's menus and filter rows stay at the top of the panel: laid out right to left without a fixed
    /// height, the first row took the whole panel height and pushed the shot tree out of view (0.7.2).
    #[test]
    fn browser_rows_stay_at_the_top() {
        let mut h = Headless::new(Some("/nowhere/film".into()));
        let mut widths = vec![];
        for _ in 0..6 {
            h.frame();
            widths.push(h.app.layout.browser_w);
        }
        assert!(widths.windows(2).all(|w| w[0] == w[1]), "browser width changed: {widths:?}");
        let shapes = drawn(&mut h);
        let menus = text_top(&shapes, "shots").expect("menus not drawn");
        let filter = text_top(&shapes, crate::i18n::tr("Filtrer les shots… (ex. 20 → 0020, 0120)"))
            .expect("filter field not drawn");
        assert!(menus < 150.0, "menu row drawn at y = {menus}");
        assert!(filter > menus && filter < menus + 80.0, "filter row drawn at y = {filter}, menus at {menus}");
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

    /// Folder of `n` small PNG frames (shot.1001.png…).
    fn png_sequence(name: &str, n: u32, grey: u8) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("checkmate_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in 1001..1001 + n {
            image::RgbaImage::from_pixel(64, 36, image::Rgba([grey, f as u8, 0, 255]))
                .save(dir.join(format!("shot.{f}.png")))
                .unwrap();
        }
        dir
    }

    /// Images of slot `which` in the cache.
    fn cached(a: &App, which: usize) -> usize {
        let c = if which == 0 { a.a.as_ref() } else { a.b.as_ref() };
        c.map(|c| a.cache.cached_list(&c.shared, &c.var()).len()).unwrap_or(0)
    }

    /// The same sequence in A and B is read and kept once, shifted or not, and stays when one slot is replaced.
    #[test]
    fn same_sequence_in_a_and_b_is_cached_once() {
        let (dir, other) = (png_sequence("same_ab", 20, 10), png_sequence("other_ab", 20, 200));
        let mut h = Headless::new(None);
        h.app.open_dropped(vec![dir.clone(), dir.clone()]);
        assert!(h.app.ab_shared(), "same media not shared");
        assert!(h.until(Duration::from_secs(20), |a| cached(a, 0) == 20), "not cached");
        h.until(Duration::from_millis(300), |_| false);
        assert!(h.app.ab_shared(), "unchanged files taken for new ones");
        let one = h.app.image_for(0, 1001).0.unwrap().bytes();
        assert_eq!(h.app.cache.used_bytes(), 20 * one);
        // B shifted: other images of the same set
        h.app.cmp.b_offset_user = 3;
        h.app.request();
        h.until(Duration::from_millis(300), |_| false);
        assert!(h.app.ab_shared());
        assert_eq!(h.app.cache.used_bytes(), 20 * one);
        h.app.cmp.b_offset_user = 0;
        // another media in A: B keeps its images
        h.app.open_dropped_a(other.clone());
        assert!(!h.app.ab_shared());
        assert_eq!(cached(&h.app, 1), 20, "B emptied with A");
        assert!(h.until(Duration::from_secs(20), |a| cached(a, 0) == 20), "new A not cached");
        assert_eq!(h.app.cache.used_bytes(), 40 * one);
        // A copied to B: the old B is freed, A stays
        h.app.copy_a_to_b();
        assert!(h.app.ab_shared());
        assert_eq!(cached(&h.app, 0), 20, "A emptied with B");
        assert_eq!(h.app.cache.used_bytes(), 20 * one);
        // B removed: A stays
        h.app.set_b(None, None);
        assert_eq!(cached(&h.app, 0), 20, "A emptied with B");
        for d in [dir, other] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// Files written again since A read them: B doesn't show A's old images.
    #[test]
    fn rewritten_files_are_read_again_for_b() {
        let dir = png_sequence("rewritten_ab", 5, 10);
        let mut h = Headless::new(None);
        h.app.open_dropped(vec![dir.clone()]);
        assert!(h.until(Duration::from_secs(20), |a| cached(a, 0) == 5), "not cached");
        std::thread::sleep(Duration::from_millis(50));
        png_sequence("rewritten_ab", 5, 200);
        h.app.copy_a_to_b();
        assert!(h.until(Duration::from_secs(10), |a| !a.ab_shared()), "change not seen");
        assert!(h.until(Duration::from_secs(10), |a| cached(a, 1) == 5), "B not read again");
        let px = |w: usize| match &h.app.image_for(w, 1001).0.unwrap().pixels {
            crate::readers::Pixels::U8(v) => v[0],
            _ => panic!("PNG not kept in 8 bits"),
        };
        assert_eq!((px(0), px(1)), (10, 200));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The same movie in A and B: one decode feeds both while they are close; too far apart for the cache, B gets
    /// its own. Needs ffmpeg.
    #[test]
    fn same_movie_in_a_and_b_is_decoded_once() {
        if crate::movie::tool("ffmpeg").is_none() {
            return;
        }
        let mov = std::env::temp_dir().join(format!("checkmate_same_ab_{}.mov", std::process::id()));
        let ok = crate::movie::command_pub("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=320x180:r=25", "-frames:v", "600"])
            .args(["-c:v", "mjpeg", "-pix_fmt", "yuvj420p"])
            .arg(&mov)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "test movie not written");
        let mut h = Headless::new(None);
        h.app.open_dropped(vec![mov.clone(), mov.clone()]);
        assert!(h.app.ab_shared(), "same movie not shared");
        assert!(h.until(Duration::from_secs(30), |a| cached(a, 0) == 600), "movie not cached");
        assert_eq!(h.app.cache.used_bytes(), 600 * h.app.image_for(0, 1).0.unwrap().bytes());
        // cache of about 170 images: a window over both playheads
        h.app.cache.set_budget_mb(16);
        h.app.cmp.b_offset_user = 50;
        h.app.set_frame(300);
        let both = |a: &App| a.image_for(0, 300).0.is_some() && a.image_for(1, 350).0.is_some();
        assert!(h.until(Duration::from_secs(20), both), "A and B not decoded");
        assert!(h.app.ab_shared());
        h.app.cmp.b_offset_user = -50;
        h.app.set_frame(200);
        let both = |a: &App| a.image_for(0, 200).0.is_some() && a.image_for(1, 150).0.is_some();
        assert!(h.until(Duration::from_secs(20), both), "A and B not decoded, B behind");
        assert!(h.app.ab_shared());
        // looped playback of both, shifted, across the end of the movie
        h.app.play.loop_mode = 1;
        h.app.set_frame(560);
        h.app.toggle_play();
        assert!(h.until(Duration::from_secs(20), |a| (20..500).contains(&a.play.frame)), "playback stuck");
        h.app.stop();
        // too far apart
        h.app.cmp.b_offset_user = 300;
        h.app.set_frame(100);
        assert!(!h.app.ab_shared(), "one window for two far places");
        let both = |a: &App| a.image_for(0, 100).0.is_some() && a.image_for(1, 400).0.is_some();
        assert!(h.until(Duration::from_secs(20), both), "A and B not decoded, far apart");
        let _ = std::fs::remove_file(mov);
    }

    /// Movie with one keyframe every 250 images, written by ffmpeg (None: no ffmpeg here).
    fn long_gop(name: &str, frames: u32) -> Option<std::path::PathBuf> {
        crate::movie::tool("ffmpeg")?;
        let mov = std::env::temp_dir().join(format!("checkmate_{name}_{}.mov", std::process::id()));
        let ok = crate::movie::command_pub("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=s=320x180:r=25"])
            .args(["-frames:v", &frames.to_string(), "-c:v", "mpeg4", "-g", "250", "-sc_threshold", "1000000000"])
            .args(["-q:v", "4", "-pix_fmt", "yuv420p"])
            .arg(&mov)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "test movie not written");
        Some(mov)
    }

    /// A movie cut short, or without any readable image, says so instead of just stopping. Needs ffmpeg.
    #[test]
    fn damaged_movies_say_so() {
        let Some(mov) = long_gop("damaged", 500) else { return };
        // index first, so that a cut file still opens
        let whole = mov.with_extension("start.mov");
        let ok = crate::movie::command_pub("ffmpeg")
            .args(["-v", "error", "-y", "-i"])
            .arg(&mov)
            .args(["-c", "copy", "-movflags", "+faststart"])
            .arg(&whole)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "test movie not written");
        let bytes = std::fs::read(&whole).unwrap();
        let done = |a: &App| a.a.as_ref().is_some_and(|c| c.shared.damaged.lock().is_some());

        let mut h = Headless::new(None);
        h.app.open_file(whole.clone());
        assert!(h.until(Duration::from_secs(30), |a| cached(a, 0) == 500), "movie not cached");
        assert!(!done(&h.app), "nothing wrong with this one");

        std::fs::write(&whole, &bytes[..bytes.len() / 2]).unwrap();
        h.app.open_file(whole.clone());
        assert!(h.until(Duration::from_secs(30), done), "cut movie: nothing said");
        assert!(h.app.image_for(0, 1).0.is_some(), "its first images are there");

        let data = bytes.windows(4).position(|w| w == b"mdat").unwrap() + 4;
        let mut empty = bytes.clone();
        empty[data..].fill(0);
        std::fs::write(&whole, &empty).unwrap();
        h.app.open_file(whole.clone());
        let said = |a: &App| a.image_for(0, 100).1.is_some();
        assert!(h.until(Duration::from_secs(30), said), "unreadable movie: nothing said");
        let _ = (std::fs::remove_file(mov), std::fs::remove_file(whole));
    }

    /// Two images with very distant numbers open as fast as any other sequence.
    #[test]
    fn distant_frame_numbers() {
        let d = std::env::temp_dir().join(format!("checkmate_distant_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for f in ["00000001", "60000000"] {
            image::RgbImage::new(32, 18).save(d.join(format!("p.{f}.png"))).unwrap();
        }
        let mut h = Headless::new(None);
        h.app.open_file(d.join("p.00000001.png"));
        assert!(h.until(Duration::from_secs(5), Headless::a_ready));
        assert_eq!(h.app.a.as_ref().unwrap().seq.missing_count(), 59_999_998);
        for _ in 0..3 {
            h.frame();
        }
        let best = (0..5).map(|_| h.frame()).min().unwrap();
        assert!(best < Duration::from_millis(100), "{best:?} per interface frame");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn pixels(f: &crate::readers::Frame) -> Vec<[f32; 4]> {
        (0..f.h).step_by(5).flat_map(|y| (0..f.w).step_by(5).map(move |x| f.pixel(x, y))).collect()
    }

    /// Images `wanted` (1-based) as decoded from the start of the movie.
    fn reference(mov: &std::path::Path, wanted: &[i64]) -> Vec<Vec<[f32; 4]>> {
        let info = crate::movie::probe(mov).unwrap();
        let mut out = std::collections::BTreeMap::new();
        let last = *wanted.iter().max().unwrap();
        crate::movie::decode(mov, &info, |i, px| {
            let f = i as i64 + 1;
            if wanted.contains(&f) {
                let (w, h) = (info.width, info.height);
                out.insert(f, pixels(&crate::readers::Frame { w, h, pixels: px, alpha_varies: false, baked: false }));
            }
            f < last
        })
        .unwrap();
        wanted.iter().map(|f| out[f].clone()).collect()
    }

    /// ffmpeg processes running on this movie (counted on Linux only, 0 elsewhere).
    fn decoders(mov: &std::path::Path) -> usize {
        let name = mov.file_name().unwrap().to_string_lossy().to_string();
        let cmd = |e: std::fs::DirEntry| std::fs::read(e.path().join("cmdline")).ok();
        let all = std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(cmd);
        all.filter(|c| String::from_utf8_lossy(c).contains(&name)).count()
    }

    /// Movie that fits in the cache: a jump is decoded at once, not after everything before it, and the whole movie
    /// still ends up cached.
    #[test]
    fn jump_in_a_movie_that_fits() {
        let Some(mov) = long_gop("jump_fits", 4000) else { return };
        let want = reference(&mov, &[3507, 1503]);
        let mut h = Headless::new(None);
        h.app.open_file(mov.clone());
        for (f, want) in [3507, 1503].into_iter().zip(want) {
            h.app.set_frame(f);
            assert!(h.until(Duration::from_secs(20), Headless::a_ready), "image {f} not decoded");
            assert!(cached(&h.app, 0) < 3000, "everything before image {f} was decoded first");
            assert!(pixels(&h.app.image_for(0, f).0.unwrap()) == want, "not image {f}");
            h.until(Duration::from_millis(300), |_| false);
        }
        assert!(h.until(Duration::from_secs(60), |a| cached(a, 0) == 4000), "movie not fully cached after jumps");
        assert_eq!(h.app.play.last, 4000);
        drop(h);
        let _ = std::fs::remove_file(mov);
    }

    /// Speed typed in %: the image follows it, sped up beyond the interface's refresh too, and another media comes
    /// back to 100 %, forward.
    #[test]
    fn playback_speed() {
        let dir = png_sequence("speed", 200, 10);
        let mut h = Headless::new(None);
        h.app.open_dropped(vec![dir.clone()]);
        assert!(h.until(Duration::from_secs(20), |a| cached(a, 0) == 200), "not cached");
        h.app.play.fps_text = "25".into();
        h.app.play.loop_mode = 1;
        // images played in 0.8 s, one interface frame every 20 ms at most
        let played = |h: &mut Headless, speed: f64| {
            h.app.set_frame(1001);
            h.app.set_speed(speed);
            h.app.toggle_play();
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(800) {
                h.frame();
                std::thread::sleep(Duration::from_millis(20));
            }
            h.app.stop();
            (h.app.play.frame - 1001) as f64 / (t.elapsed().as_secs_f64() * 25.0)
        };
        for speed in [33.0, 200.0, 800.0] {
            let got = played(&mut h, speed) * 100.0;
            assert!((got - speed).abs() < speed * 0.15 + 6.0, "{got:.0} % instead of {speed} %");
        }
        h.app.set_speed(5000.0);
        assert_eq!(h.app.play.speed, 1000.0);
        h.app.toggle_direction();
        assert!(h.app.play.reverse && !h.app.play.playing, "the direction alone changes");
        h.app.open_dropped_a(dir.clone());
        assert_eq!((h.app.play.speed, h.app.play.reverse), (100.0, false));
        assert_eq!(h.app.media_fps(), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The frame rate written in an EXR is the one used when it is loaded.
    #[test]
    fn exr_frame_rate() {
        use rusty_exr::{Attribute, AttributeValue, EncodeOptions, Image, Samples};
        let dir = std::env::temp_dir().join(format!("checkmate_exr_fps_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut img = Image::new(8, 8);
        for c in ["R", "G", "B"] {
            img = img.with_channel(c, Samples::F16(vec![0; 64]));
        }
        let value = AttributeValue::Rational(24000, 1001);
        img.header.attributes.push(Attribute { name: "framesPerSecond".into(), value });
        let bytes = rusty_exr::encode(&img, &EncodeOptions::default()).unwrap();
        for f in 1..=3 {
            std::fs::write(dir.join(format!("a.{f:04}.exr")), &bytes).unwrap();
        }
        let mut h = Headless::new(None);
        h.app.play.fps_text = "30".into();
        h.app.open_dropped(vec![dir.clone()]);
        assert!(h.until(Duration::from_secs(20), |a| a.a.is_some()), "not opened");
        assert_eq!(h.app.play.fps_text, "23.976");
        // A has none: B's; both have one: A's, and the difference is told
        let png = png_sequence("no_fps", 3, 10);
        h.app.play.fps_text = "30".into();
        h.app.open_dropped(vec![png.clone(), dir.clone()]);
        let both = |a: &App| a.b.is_some() && a.a.as_ref().is_some_and(|a| a.seq.ext == ".png");
        assert!(h.until(Duration::from_secs(20), both), "not opened");
        assert_eq!((h.app.play.fps_text.as_str(), h.app.fps_mismatch()), ("23.976", None));
        h.app.a.as_mut().unwrap().meta.fps = Some(25.0);
        assert_eq!(h.app.media_fps().as_deref(), Some("25"));
        assert_eq!(h.app.fps_mismatch(), Some((25.0, 23.976)));
        let _ = std::fs::remove_dir_all(png);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Reverse playback: loops from the in point to the out point, turns around while playing, and without a loop
    /// starts from the end when on the first frame.
    #[test]
    fn reverse_playback() {
        let dir = png_sequence("reverse", 60, 10);
        let mut h = Headless::new(None);
        h.app.open_dropped(vec![dir.clone()]);
        assert!(h.until(Duration::from_secs(20), |a| cached(a, 0) == 60), "not cached");
        h.app.play.loop_mode = 1;
        h.app.play.inp = Some(1010);
        h.app.play.out = Some(1040);
        h.app.set_frame(1013);
        h.app.toggle_direction();
        h.app.toggle_play();
        let wait = Duration::from_secs(5);
        assert!(h.until(wait, |a| a.play.frame == 1010), "in point not reached");
        assert!(h.until(wait, |a| (1030..=1035).contains(&a.play.frame)), "no loop to the out point");
        h.app.toggle_direction();
        let f = h.app.play.frame;
        assert!(h.app.play.playing, "stopped by the change of direction");
        assert!(h.until(wait, |a| a.play.frame == f + 1), "still backward");
        // past the out point: back into the range
        h.app.stop();
        h.app.toggle_direction();
        h.app.set_frame(1050);
        h.app.toggle_play();
        assert!(h.until(wait, |a| a.play.frame == 1039), "not back in the range");
        h.app.stop();
        h.app.clear_in_out();
        h.app.play.loop_mode = 0;
        h.app.set_frame(1001);
        h.app.toggle_play();
        assert!(h.until(wait, |a| a.play.frame == 1058), "not started from the end");
        h.app.set_frame(1003);
        assert!(h.until(wait, |a| !a.play.playing), "not stopped at the first frame");
        assert_eq!(h.app.play.frame, 1001);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Reverse playback of a movie longer than the cache: it goes on through images decoded on the way, the exact
    /// ones, and the images ahead of it are those before the playhead.
    #[test]
    fn reverse_playback_of_a_long_movie() {
        let Some(mov) = long_gop("reverse", 3000) else { return };
        let want = reference(&mov, &[1700, 1511]);
        let mut h = Headless::new(None);
        // about 200 images
        h.app.cache.set_budget_mb(20);
        h.app.open_file(mov.clone());
        assert!(h.until(Duration::from_secs(20), Headless::a_ready));
        h.app.set_frame(2000);
        assert!(h.until(Duration::from_secs(20), Headless::a_ready));
        h.app.toggle_direction();
        let behind = |a: &App| {
            let c = a.a.as_ref().unwrap();
            (1880..=2000).all(|f| a.cache.contains(&c.shared, &c.var(), f))
        };
        assert!(h.until(Duration::from_secs(20), behind), "images before the playhead not decoded");
        h.app.set_speed(200.0);
        h.app.toggle_play();
        for (f, want) in [1700, 1511].into_iter().zip(want) {
            assert!(h.until(Duration::from_secs(30), |a| a.play.frame <= f + 2), "stuck at {}", h.app.play.frame);
            assert!(h.until(Duration::from_secs(5), |a| a.image_for(0, f).0.is_some()));
            assert!(pixels(&h.app.image_for(0, f).0.unwrap()) == want, "not image {f}");
        }
        h.app.stop();
        assert!(decoders(&mov) <= 1);
        drop(h);
        let _ = std::fs::remove_file(mov);
    }

    /// Reverse playback of a movie that fits: from its last image, and it ends up cached whole.
    #[test]
    fn reverse_from_the_end_of_a_movie_that_fits() {
        let Some(mov) = long_gop("reverse_fits", 2000) else { return };
        let mut h = Headless::new(None);
        h.app.open_file(mov.clone());
        h.app.toggle_direction();
        h.app.play.loop_mode = 0;
        h.app.toggle_play();
        assert!(h.until(Duration::from_secs(20), |a| (1500..1990).contains(&a.play.frame)), "not played from the end");
        h.app.stop();
        assert!(h.until(Duration::from_secs(60), |a| cached(a, 0) == 2000), "movie not fully cached");
        assert_eq!(h.app.play.last, 2000);
        h.app.play.fps_text = "60".into();
        assert_eq!((h.app.media_fps().as_deref(), h.app.fps()), (Some("25"), 60.0));
        drop(h);
        let _ = std::fs::remove_file(mov);
    }

    /// Movie shorter than announced (cut without re-encoding): a jump past its real end finds that end.
    #[test]
    fn jump_past_the_real_end() {
        let Some(mov) = long_gop("jump_end", 1000) else { return };
        let cut = mov.with_extension("cut.mov");
        let ok = crate::movie::command_pub("ffmpeg")
            .args(["-v", "error", "-y", "-ss", "4"])
            .arg("-i")
            .arg(&mov)
            .args(["-c", "copy"])
            .arg(&cut)
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok);
        let mut h = Headless::new(None);
        h.app.open_file(cut.clone());
        let last = h.app.play.last;
        h.app.set_frame(last);
        assert!(h.until(Duration::from_secs(20), |a| cached(a, 0) as i64 == a.a.as_ref().unwrap().shared.last()));
        assert!(h.until(Duration::from_secs(5), Headless::a_ready), "no image at the end");
        assert!((890..=1000).contains(&h.app.a.as_ref().unwrap().shared.last()), "wrong end");
        drop(h);
        let _ = std::fs::remove_file(mov);
        let _ = std::fs::remove_file(cut);
    }

    /// Dragging along movies longer than the cache, A and B at two places: keyframes show on the way, one ffmpeg at
    /// a time, then the exact images once the playhead rests.
    #[test]
    fn dragging_shows_keyframes_then_the_exact_image() {
        let Some(mov) = long_gop("drag", 6000) else { return };
        let want = reference(&mov, &[4777, 4797]);
        let mut h = Headless::new(None);
        h.app.cache.set_budget_mb(24);
        h.app.open_dropped(vec![mov.clone(), mov.clone()]);
        assert!(h.app.b_active() && h.app.ab_shared());
        h.app.cmp.b_offset_user = 20;
        h.app.request();
        assert!(h.until(Duration::from_secs(20), Headless::a_ready));
        let mut seen: [Vec<*const crate::readers::Frame>; 2] = Default::default();
        let mut most = 0;
        let t = Instant::now();
        for f in (600..=4777).step_by(37).take_while(|_| t.elapsed() < Duration::from_secs(8)).chain([4777]) {
            h.app.set_frame(f);
            h.until(Duration::from_millis(16), |_| false);
            for (s, a) in seen.iter_mut().zip(&h.app.view.approx) {
                s.extend(a.as_ref().map(std::sync::Arc::as_ptr));
                s.dedup();
            }
            most = most.max(decoders(&mov));
        }
        assert!(seen.iter().all(|s| s.len() >= 3), "no image while dragging: {} and {}", seen[0].len(), seen[1].len());
        assert!(most <= 1, "{most} ffmpeg at a time");
        let both = |a: &App| a.image_for(0, 4777).0.is_some() && a.image_for(1, 4797).0.is_some();
        assert!(h.until(Duration::from_secs(10), both), "exact images not decoded");
        h.frame();
        assert!(h.app.view.approx.iter().all(|a| a.is_none()), "approximate image still shown");
        for (which, want) in want.iter().enumerate() {
            assert!(pixels(h.app.view.shown[which].as_ref().unwrap()) == *want, "not the exact image");
        }
        // jump during playback
        h.app.toggle_play();
        h.app.set_frame(2000);
        assert!(h.until(Duration::from_secs(10), |a| (2010..3000).contains(&a.play.frame)), "playback stuck");
        drop(h);
        let _ = std::fs::remove_file(mov);
    }
}
