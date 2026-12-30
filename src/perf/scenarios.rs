//! The benchmarks. `TABLE` names each measure, its noise margin and what it covers; `GROUPS` share a setup
//! (fixtures, an App…) between the measures of a family.
//!
//! Margins: single-threaded CPU work is the most stable (15 %); interface frames are short (20 %); threads,
//! processes and the file system add noise (25 %). Smaller changes still show in the comparison table.

use super::fixtures::{Fixtures, FIRST_FRAME, H, MOVIE_FRAMES, SEQ_FRAMES, W};
use super::headless::Headless;
use super::{timed, Runner};
use crate::cache::{ClipShared, FrameCache, Request, Variant};
use crate::color::{config, Baker};
use crate::readers::{self, Pixels, Yuv};
use crate::{cryptomatte, scanner};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Scenario {
    pub name: &'static str,
    pub tolerance: f64,
    pub about: &'static str,
}

const fn s(name: &'static str, tolerance: f64, about: &'static str) -> Scenario {
    Scenario { name, tolerance, about }
}

pub const TABLE: &[Scenario] = &[
    s("startup/process", 0.25, "process start to first interface frame (no window, no GPU)"),
    s("startup/project", 0.25, "same, with a project root: until the shot list is read"),
    s("scan/shot-list", 0.20, "list the shots of the synthetic project (24 shots)"),
    s("scan/shots", 0.20, "scan every shot: departments and versions (216 versions)"),
    s("scan/version-2000", 0.20, "group a 2000-file folder into sequences"),
    s("scan/open-exr", 0.20, "media from a dropped EXR + its preparation (headers)"),
    s("decode/exr-zip", 0.15, "EXR HD half RGBA, ZIP, one core (cache reader)"),
    s("decode/exr-piz", 0.15, "EXR HD half RGBA, PIZ, one core"),
    s("decode/exr-dwaa", 0.15, "EXR HD half RGBA, DWAA, one core"),
    s("decode/exr-none", 0.20, "EXR HD half RGBA, uncompressed, one core"),
    s("decode/exr-zip-rgb", 0.15, "EXR HD half RGB (no alpha), ZIP, one core"),
    s("decode/exr-zip-f32", 0.15, "EXR HD float RGBA, ZIP, one core"),
    s("decode/exr-zip-aov", 0.15, "AOV 'diffuse' of a 13-channel EXR, ZIP, one core"),
    s("decode/exr-crypto", 0.15, "Cryptomatte view (false colors) of an HD EXR with 4 ranks, ZIP, one core"),
    s("decode/exr-crypto-select", 0.15, "same, 3 objects selected (highlight: the rest dimmed)"),
    s("decode/exr-zip-mt", 0.20, "EXR HD half RGBA, ZIP, all cores (displayed frame)"),
    s("decode/png8", 0.15, "PNG HD 8-bit RGB"),
    s("decode/png16", 0.15, "PNG HD 16-bit RGB"),
    s("decode/jpeg", 0.15, "JPEG HD"),
    s("decode/tiff16", 0.15, "TIFF HD 16-bit RGB"),
    s("color/bake-rgba", 0.15, "8-bit cache: ACES 2.0 SDR display conversion of an HD half RGBA frame"),
    s("color/bake-rgb", 0.15, "same, half RGB frame"),
    s("color/yuv-to-rgba", 0.15, "video frame HD YUV 4:2:0 to RGBA (copy, export)"),
    s("cache/fill", 0.25, "frame cache: 48 HD EXR ZIP frames from disk, all readers"),
    s("cache/fill-8bit", 0.25, "same, 8-bit cache (display conversion on load)"),
    s("cache/seek", 0.25, "frame cache: one uncached frame on demand (scrubbing)"),
    s("movie/fill", 0.25, "frame cache: a whole movie, HD MPEG-4, 500 images (needs ffmpeg)"),
    s("movie/jump", 0.25, "same movie just opened: jump to 90 % of it until its image is there"),
    s("movie/drag", 0.25, "same: timeline dragged, time between two images shown"),
    s("export/render", 0.20, "one HD EXR frame rendered for a ProRes export (ACES 2.0 SDR), all cores"),
    s("export/render-half", 0.20, "same, exported at half size"),
    s("export/movie", 0.25, "ProRes 422 HQ of 16 HD EXR frames: read, rendered, encoded (needs ffmpeg)"),
    s(
        "export/edit",
        0.25,
        "same length, an Assemble edit of 4 shots of those frames, one moved and scaled (needs ffmpeg)",
    ),
    s("export/review", 0.25, "review PDF of 8 notes on HD EXR frames: read, rendered, written"),
    s("ui/frame-empty", 0.20, "interface frame, nothing loaded"),
    s("ui/frame-browser", 0.20, "interface frame, project with 8 shots expanded"),
    s("ui/open-clip", 0.25, "open an EXR sequence until its first frame is ready"),
    s("ui/frame-clip", 0.20, "interface frame, EXR clip shown, paused"),
    s("ui/step", 0.20, "next frame (cached): the frame after the step"),
    s("ui/playback", 0.20, "interface frame while playing a cached clip"),
    s(
        "ui/assemble-step",
        0.20,
        "Assemble, edit of 40 shots: 7 frames forward, often across a cut, and the frame after",
    ),
    s("ui/assemble-playback", 0.20, "Assemble: interface frame while playing across the cuts of that edit"),
];

pub fn find(name: &str) -> &'static Scenario {
    TABLE.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("perf scenario {name} missing from TABLE"))
}

type Group = (&'static str, fn(&mut Runner, &Fixtures));

/// Families, in run order; each runs only if one of its measures passes the filter.
pub const GROUPS: &[Group] = &[
    ("decode/", decode),
    ("color/", color),
    ("scan/", scan),
    ("cache/", cache),
    ("movie/", movie),
    ("export/", export),
    ("ui/", ui),
    ("startup/", startup),
];

const SHORT: Duration = Duration::from_millis(1500);
const LONG: Duration = Duration::from_secs(4);

fn ms_to_per_s(n: f64) -> impl Fn(f64) -> Vec<(&'static str, f64)> {
    move |ms| vec![("per_s", if ms > 0.0 { n * 1000.0 / ms } else { 0.0 })]
}

fn none(_: f64) -> Vec<(&'static str, f64)> {
    vec![]
}

fn megapixels_per_s(ms: f64) -> Vec<(&'static str, f64)> {
    vec![("mpix_per_s", if ms > 0.0 { (W * H) as f64 / 1e6 * 1000.0 / ms } else { 0.0 })]
}

// ------------------------------------------------------------------ decoding

fn decode(r: &mut Runner, fx: &Fixtures) {
    let files = fx.files();
    for (variant, bytes) in &files.exr {
        let layer = (*variant == "zip-aov").then_some("diffuse");
        let name = format!("decode/exr-{variant}");
        let check = readers::decode_image(bytes, Path::new("f.exr"), layer, false).expect("decode");
        assert_eq!((check.w, check.h), (W, H));
        r.measure(
            find(&name),
            SHORT,
            || timed(|| drop(readers::decode_image(bytes, Path::new("f.exr"), layer, false))),
            megapixels_per_s,
        );
        if *variant == "zip" {
            r.measure(
                find("decode/exr-zip-mt"),
                SHORT,
                || timed(|| drop(readers::decode_image(bytes, Path::new("f.exr"), None, true))),
                megapixels_per_s,
            );
        }
    }
    let crypto = Some("#Crypto:CryptoObject");
    let check = readers::decode_image(&files.crypto, Path::new("f.exr"), crypto, false).expect("decode");
    assert!(check.baked && (check.w, check.h) == (W, H));
    r.measure(
        find("decode/exr-crypto"),
        SHORT,
        || timed(|| drop(readers::decode_image(&files.crypto, Path::new("f.exr"), crypto, false))),
        megapixels_per_s,
    );
    let ids = [3u32, 40, 77].map(|k| 0x3F80_0000 | (k.wrapping_mul(0x9E37_79B1) >> 9));
    let look = cryptomatte::Look::new(cryptomatte::LookMode::Highlight, "CryptoObject", ids);
    cryptomatte::decode(&files.crypto, "CryptoObject", Some(&look), false).expect("decode");
    r.measure(
        find("decode/exr-crypto-select"),
        SHORT,
        || timed(|| drop(cryptomatte::decode(&files.crypto, "CryptoObject", Some(&look), false))),
        megapixels_per_s,
    );
    for (variant, ext, bytes) in &files.ldr {
        let path = format!("f.{ext}");
        readers::decode_image(bytes, Path::new(&path), None, false).expect("decode");
        r.measure(
            find(&format!("decode/{variant}")),
            SHORT,
            || timed(|| drop(readers::decode_image(bytes, Path::new(&path), None, false))),
            megapixels_per_s,
        );
    }
}

// ------------------------------------------------------------------ color

fn aces_baker() -> Arc<Baker> {
    let t = config().transform("ACEScg", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)");
    Baker::get(&t)
}

fn color(r: &mut Runner, fx: &Fixtures) {
    let files = fx.files();
    let decoded = |v: &str| {
        let bytes = &files.exr.iter().find(|(n, _)| *n == v).expect("fixture").1;
        readers::decode_image(bytes, Path::new("f.exr"), None, false).expect("decode")
    };
    let b = aces_baker();
    if let Pixels::F16(px) = decoded("zip").pixels {
        r.measure(find("color/bake-rgba"), SHORT, || timed(|| drop(b.bake(&px, false))), megapixels_per_s);
    }
    if let Pixels::Rgb16(px) = decoded("zip-rgb").pixels {
        r.measure(find("color/bake-rgb"), SHORT, || timed(|| drop(b.bake_rgb(&px, false))), megapixels_per_s);
    }
    let (cw, ch) = (W / 2, H / 2);
    let plane = |w: u32, h: u32, k: u32| -> Vec<u8> {
        (0..h).flat_map(|y| (0..w).map(move |x| ((x * 3 + y * 5 + k * 40) % 220 + 16) as u8)).collect()
    };
    let yuv = Yuv::new(&plane(W, H, 0), &plane(cw, ch, 1), &plane(cw, ch, 2), W, H, cw, ch, 0.2126, 0.0722, false);
    r.measure(find("color/yuv-to-rgba"), SHORT, || timed(|| drop(yuv.to_rgba(W, H))), megapixels_per_s);
}

// ------------------------------------------------------------------ scanning

fn scan(r: &mut Runner, fx: &Fixtures) {
    let pipe = crate::pipeline::Pipeline::default();
    let dir = pipe.shots_dir(fx.project());
    r.measure(find("scan/shot-list"), SHORT, || timed(|| drop(scanner::scan_shot_list(&dir, &pipe))), none);
    let shots = scanner::scan_shot_list(&dir, &pipe);
    assert_eq!(shots.len(), super::fixtures::SHOTS);
    r.measure(
        find("scan/shots"),
        LONG,
        || {
            let mut list = shots.clone();
            timed(|| list.iter_mut().for_each(scanner::scan_shot))
        },
        none,
    );
    let long = fx.long_seq();
    r.measure(find("scan/version-2000"), SHORT, || timed(|| drop(scanner::scan_version_path(long, 2))), none);
    let first = fx.sequence();
    r.measure(
        find("scan/open-exr"),
        SHORT,
        || {
            timed(|| {
                let (_, seq) = crate::app::media_from_path(first, "").expect("media");
                drop(crate::app::prepare_seq(&seq));
            })
        },
        none,
    );
}

// ------------------------------------------------------------------ frame cache

/// Cache whose waker signals a channel: the wait for frames ends as soon as they are inserted.
fn cache_with_signal() -> (FrameCache, crossbeam_channel::Receiver<()>) {
    let cache = FrameCache::new(4096);
    let (tx, rx) = crossbeam_channel::unbounded();
    cache.set_waker(move || {
        let _ = tx.send(());
    });
    (cache, rx)
}

fn wait(rx: &crossbeam_channel::Receiver<()>, done: impl Fn() -> bool) {
    let t = Instant::now();
    while !done() {
        let _ = rx.recv_timeout(Duration::from_millis(50));
        assert!(t.elapsed() < Duration::from_secs(120), "perf: cache never filled");
    }
}

fn cache(r: &mut Runner, fx: &Fixtures) {
    let first = fx.sequence();
    let (_, seq) = crate::app::media_from_path(first, "").expect("media");
    assert_eq!(seq.frames.len() as i64, SEQ_FRAMES);
    let (lo, hi) = (FIRST_FRAME, FIRST_FRAME + SEQ_FRAMES - 1);
    for (name, var) in [
        ("cache/fill", Variant::default()),
        ("cache/fill-8bit", Variant { layer: None, bake: Some(aces_baker()), crypto: None }),
    ] {
        r.measure(
            find(name),
            LONG,
            || {
                let (cache, rx) = cache_with_signal();
                let clip = ClipShared::new(seq.clone(), None);
                let req = Request { clip: clip.clone(), var: var.clone(), offset: 0 };
                let d = timed(|| {
                    cache.request(&[req], lo, (lo, hi), false, true);
                    wait(&rx, || cache.cached_frames(&clip, &var).len() as i64 >= SEQ_FRAMES);
                });
                cache.shutdown();
                d
            },
            ms_to_per_s(SEQ_FRAMES as f64),
        );
    }
    r.measure(
        find("cache/seek"),
        SHORT,
        || {
            let (cache, rx) = cache_with_signal();
            let clip = ClipShared::new(seq.clone(), None);
            let var = Variant::default();
            let f = lo + SEQ_FRAMES / 2;
            let d = timed(|| {
                cache.load_priority(&clip, &var, f);
                wait(&rx, || cache.contains(&clip, &var, f));
            });
            cache.shutdown();
            d
        },
        none,
    );
}

// ------------------------------------------------------------------ movies

/// The app on a movie, as dropped in the window. Skipped without ffmpeg.
fn movie(r: &mut Runner, fx: &Fixtures) {
    let Some(mov) = fx.movie() else {
        eprintln!("perf: no ffmpeg, movie/ skipped");
        return;
    };
    let ready = |h: &mut Headless| assert!(h.until(Duration::from_secs(60), Headless::a_ready), "perf: no image");
    let open = |mb: u64| {
        let mut h = Headless::new(None);
        h.app.cache.set_budget_mb(mb);
        h.app.open_file(mov.to_path_buf());
        h
    };
    if r.wants("movie/fill") {
        r.measure(
            find("movie/fill"),
            LONG,
            || {
                let mut h = open(4096);
                let all = |a: &crate::app::App| {
                    a.a.as_ref().is_some_and(|c| a.cache.cached_list(&c.shared, &c.var()).len() >= MOVIE_FRAMES)
                };
                timed(|| assert!(h.until(Duration::from_secs(120), all), "perf: movie not cached"))
            },
            ms_to_per_s(MOVIE_FRAMES as f64),
        );
    }
    if r.wants("movie/jump") {
        r.measure(
            find("movie/jump"),
            LONG,
            || {
                let mut h = open(4096);
                ready(&mut h);
                timed(|| {
                    h.app.set_frame(MOVIE_FRAMES as i64 * 9 / 10);
                    ready(&mut h);
                })
            },
            none,
        );
    }
    if r.wants("movie/drag") {
        // a cache too small for the movie: nothing the drag crosses is ready
        r.measure(
            find("movie/drag"),
            LONG,
            || {
                let mut h = open(64);
                ready(&mut h);
                let (mut shown, mut last) = (0u32, None);
                let t = Instant::now();
                for i in 0..90 {
                    h.app.set_frame(60 + i * 4);
                    let next = t + Duration::from_millis(16) * (i as u32 + 1);
                    h.until(next.saturating_duration_since(Instant::now()), |_| false);
                    let img =
                        h.app.view.approx[0].as_ref().or(h.app.view.shown[0].as_ref()).map(std::sync::Arc::as_ptr);
                    shown += (img != last) as u32;
                    last = img;
                }
                t.elapsed() / shown.max(1)
            },
            none,
        );
    }
}

// ------------------------------------------------------------------ video export

fn export(r: &mut Runner, fx: &Fixtures) {
    let mut h = Headless::new(None);
    h.app.open_file(fx.sequence().to_path_buf());
    assert!(h.until(Duration::from_secs(60), Headless::a_cached), "perf: sequence not cached");
    let snap = h.app.snap(crate::render::Mode::A);
    let (frame, _) = h.app.frames_at(FIRST_FRAME);
    for (name, w, hh) in [("export/render", W, H), ("export/render-half", W / 2, H / 2)] {
        r.measure(
            find(name),
            SHORT,
            || {
                timed(|| {
                    drop(snap.render_as::<u16>(frame.as_deref(), None, w, hh, crate::render::FULL).expect("render"))
                })
            },
            megapixels_per_s,
        );
    }
    if r.wants("export/review") {
        const NOTES: i64 = 8;
        for f in 0..NOTES {
            h.app.set_frame(FIRST_FRAME + f);
            h.app.add_text_note();
        }
        let dir = fx.sequence().parent().expect("folder").with_file_name("review");
        std::fs::create_dir_all(&dir).expect("perf: review folder");
        r.measure(
            find("export/review"),
            LONG,
            || {
                timed(|| {
                    h.app.export_review(&dir);
                    h.app.finish_review_export();
                })
            },
            ms_to_per_s(NOTES as f64),
        );
        let written = std::fs::read_dir(&dir).into_iter().flatten().flatten().count();
        assert!(written > 0, "perf: no review written");
    }
    if !["export/movie", "export/edit"].iter().any(|n| r.wants(n)) {
        return;
    }
    if crate::movie::tool("ffmpeg").is_none() {
        eprintln!("perf: no ffmpeg, export/movie and export/edit skipped");
        return;
    }
    const FRAMES: i64 = 16;
    let out = fx.sequence().parent().expect("folder").with_extension("mov");
    if r.wants("export/movie") {
        r.measure(
            find("export/movie"),
            LONG,
            || {
                timed(|| {
                    let range = (FIRST_FRAME, FIRST_FRAME + FRAMES - 1);
                    crate::export_ui::export_now(&mut h.app, 1, range, &out).expect("perf: export");
                })
            },
            ms_to_per_s(FRAMES as f64),
        );
    }
    if r.wants("export/edit") {
        h.app.set_assemble(true);
        let shots = vec![crate::app::Media::File(fx.sequence().to_path_buf()); 4];
        h.app.asm_add(shots, crate::app::Place::End);
        let ready = |a: &crate::app::App| a.asm.edit.items.len() == 4 && !a.asm.is_loading();
        assert!(h.until(Duration::from_secs(60), ready), "perf: edit not opened");
        let ids: Vec<u64> = h.app.asm.edit.items.iter().map(|i| i.id).collect();
        h.app.asm_edit(|e| {
            ids.iter().for_each(|id| e.set_handles(*id, (SEQ_FRAMES - 4) / 2));
            (e.items[1].scale, e.items[1].pos) = (80.0, [100.0, 0.0]);
        });
        let range = h.app.pos_range();
        assert_eq!(range, (1, FRAMES), "perf: length of the edit");
        r.measure(
            find("export/edit"),
            LONG,
            || timed(|| drop(crate::export_ui::export_now(&mut h.app, 1, range, &out).expect("perf: export"))),
            ms_to_per_s(FRAMES as f64),
        );
    }
    let _ = std::fs::remove_file(&out);
}

// ------------------------------------------------------------------ interface

fn steady(r: &mut Runner, name: &str, h: &mut Headless) {
    for _ in 0..5 {
        h.frame();
    }
    r.measure(find(name), SHORT, || h.frame(), none);
}

fn ui(r: &mut Runner, fx: &Fixtures) {
    if r.wants("ui/frame-empty") {
        steady(r, "ui/frame-empty", &mut Headless::new(None));
    }
    if r.wants("ui/frame-browser") {
        let mut h = Headless::new(Some(fx.project().to_string_lossy().into()));
        assert!(h.until(Duration::from_secs(60), |a| !a.browser.shots.is_empty()), "perf: no shot list");
        let names: Vec<String> = h.app.browser.shots.iter().take(8).map(|s| s.name.clone()).collect();
        for n in &names {
            h.app.expand_shot(n);
        }
        let all = |a: &crate::app::App| names.iter().all(|n| a.shot(n).is_some_and(|s| s.scanned));
        assert!(h.until(Duration::from_secs(60), all), "perf: shots not scanned");
        steady(r, "ui/frame-browser", &mut h);
    }
    let first = fx.sequence().to_path_buf();
    if r.wants("ui/open-clip") {
        r.measure(
            find("ui/open-clip"),
            LONG,
            || {
                let mut h = Headless::new(None);
                h.frame();
                let t = Instant::now();
                h.app.open_file(first.clone());
                assert!(h.until(Duration::from_secs(60), Headless::a_ready), "perf: clip not opened");
                t.elapsed()
            },
            none,
        );
    }
    if ["ui/assemble-step", "ui/assemble-playback"].iter().any(|n| r.wants(n)) {
        let mut h = Headless::new(None);
        h.app.set_assemble(true);
        let shots = vec![crate::app::Media::File(first.clone()); 40];
        h.app.asm_add(shots, crate::app::Place::End);
        // cuts of 4 frames: each step crosses one, and the whole edit fits in the cache
        assert!(h.until(Duration::from_secs(120), |a| a.a.is_some()), "perf: edit not opened");
        let ids: Vec<u64> = h.app.asm.edit.items.iter().map(|i| i.id).collect();
        h.app.asm_edit(|e| ids.iter().for_each(|id| e.set_handles(*id, (SEQ_FRAMES - 4) / 2)));
        assert!(h.until(Duration::from_secs(120), |a| a.asm.cached_count >= 160), "perf: edit not cached");
        if r.wants("ui/assemble-step") {
            r.measure(
                find("ui/assemble-step"),
                SHORT,
                || {
                    timed(|| {
                        h.app.step(7);
                        h.frame();
                    })
                },
                none,
            );
        }
        if r.wants("ui/assemble-playback") {
            h.app.toggle_play();
            steady(r, "ui/assemble-playback", &mut h);
            h.app.stop();
        }
    }
    if ["ui/frame-clip", "ui/step", "ui/playback"].iter().any(|n| r.wants(n)) {
        let mut h = Headless::new(None);
        h.app.open_file(first);
        assert!(h.until(Duration::from_secs(120), Headless::a_cached), "perf: clip not cached");
        if r.wants("ui/frame-clip") {
            steady(r, "ui/frame-clip", &mut h);
        }
        if r.wants("ui/step") {
            r.measure(
                find("ui/step"),
                SHORT,
                || {
                    h.app.step(1);
                    h.frame()
                },
                none,
            );
        }
        if r.wants("ui/playback") {
            h.app.toggle_play();
            steady(r, "ui/playback", &mut h);
            h.app.stop();
        }
    }
}

// ------------------------------------------------------------------ startup

fn startup(r: &mut Runner, fx: &Fixtures) {
    let exe = std::env::current_exe().expect("current exe");
    let run = |root: Option<&Path>| {
        let mut cmd = std::process::Command::new(&exe);
        cmd.args(["--perf", "child"]);
        if let Some(p) = root {
            cmd.arg(p);
        }
        let t = Instant::now();
        let st = cmd.status().expect("perf child");
        assert!(st.success(), "perf child failed");
        t.elapsed()
    };
    if r.wants("startup/process") {
        r.measure(find("startup/process"), LONG, || run(None), none);
    }
    if r.wants("startup/project") {
        let root = fx.project();
        r.measure(find("startup/project"), LONG, || run(Some(root)), none);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_consistent() {
        for (i, s) in TABLE.iter().enumerate() {
            assert!(TABLE[..i].iter().all(|o| o.name != s.name), "duplicate {}", s.name);
            assert!(GROUPS.iter().any(|(g, _)| s.name.starts_with(g)), "{} has no group", s.name);
            assert!(s.tolerance > 0.0 && s.tolerance < 1.0);
        }
    }
}
