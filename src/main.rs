#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! CheckMate: review of each department's output (fast playback, comparison, ACES color, annotations).

/// mimalloc instead of the system allocator: with a long movie cached, tens of thousands of images are allocated
/// and freed by the decoding threads while the interface allocates too; the Windows heap fragmented and serialized
/// them (playback stutters, freezes of seconds).
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod annotations;
mod app;
mod attachments;
mod audio;
mod cache;
mod color;
mod cryptomatte;
mod cursor;
#[cfg(feature = "online")]
mod dev_builds;
#[cfg(feature = "online")]
mod dev_builds_ui;
mod dragout;
mod export_ui;
mod file_assoc;
mod gpu;
mod i18n;
mod icons;
mod instance;
mod movie;
mod ocio;
mod pdf;
mod perf;
mod pipeline;
mod readers;
mod render;
mod scanner;
mod scenes;
mod scopes;
mod scopes_gpu;
mod settings;
mod settings_ui;
mod shell_menu;
mod timeline;
mod tone;
mod ui;
mod unpack;
#[cfg(feature = "online")]
mod updater;
#[cfg(feature = "online")]
mod updater_ui;

use eframe::egui_wgpu::{self, wgpu};
use std::sync::Arc;

/// Version shown in the title bar and About: "0.7.9", "0.7.9-dev PR 42 ab12cd3", or "0.7.9-offline" for a build
/// without network code (`--no-default-features`).
pub fn version_label() -> String {
    #[cfg(feature = "online")]
    return dev_builds_ui::version_label();
    #[cfg(not(feature = "online"))]
    format!("{}-offline", app::VERSION)
}

struct CheckMate {
    app: app::App,
    /// process start, until the first frame is drawn (logged startup time)
    started: Option<std::time::Instant>,
}

impl eframe::App for CheckMate {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        ui::draw(&mut self.app, ui);
        set_frame_latency(frame, self.app.play.playing || self.app.play.waiting);
        if let Some(t) = self.started.take() {
            log::info!("startup: first frame at {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        }
    }
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // after a system drag and drop, the button release doesn't reach egui
        if std::mem::take(&mut self.app.dragout.fake_release) {
            raw.events.push(egui::Event::PointerButton {
                pos: egui::Pos2::ZERO,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: Default::default(),
            });
            raw.events.push(egui::Event::PointerGone);
        }
    }
    fn on_exit(&mut self) {
        self.app.save_note();
        self.app.save_session();
        self.app.save_layout();
        self.app.settings.save();
        self.app.cache.shutdown();
    }
}

fn load_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/checkmate.png")).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(egui::IconData { rgba: img.into_raw(), width: w, height: h })
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let read = |cands: &[&str]| cands.iter().find_map(|p| std::fs::read(p).ok());
    let regular = read(&["C:\\Windows\\Fonts\\segoeui.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"]);
    let boldf = read(&["C:\\Windows\\Fonts\\segoeuib.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"]);
    let symbols = read(&["C:\\Windows\\Fonts\\seguisym.ttf"]);
    let mono = read(&["C:\\Windows\\Fonts\\consola.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"]);
    let prop = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    if let Some(b) = regular {
        fonts.font_data.insert("ui".into(), Arc::new(egui::FontData::from_owned(b)));
        fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().insert(0, "ui".into());
    }
    if let Some(b) = symbols {
        fonts.font_data.insert("sym".into(), Arc::new(egui::FontData::from_owned(b)));
        fonts.families.get_mut(&egui::FontFamily::Proportional).unwrap().push("sym".into());
    }
    if let Some(b) = mono {
        fonts.font_data.insert("mono".into(), Arc::new(egui::FontData::from_owned(b)));
        fonts.families.get_mut(&egui::FontFamily::Monospace).unwrap().insert(0, "mono".into());
    }
    let mut bold_list = vec![];
    if let Some(b) = boldf {
        fonts.font_data.insert("bold".into(), Arc::new(egui::FontData::from_owned(b)));
        bold_list.push("bold".to_string());
    }
    bold_list.extend(fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or(prop));
    fonts.families.insert(egui::FontFamily::Name("bold".into()), bold_list);
    ctx.set_fonts(fonts);
}

fn setup_style(ctx: &egui::Context) {
    // always dark, whatever the system theme (egui follows it by default: light Windows 10 → light interface)
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, egui::Visuals::dark());
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        s.spacing.button_padding = egui::vec2(6.0, 3.0);
        s.visuals.panel_fill = egui::Color32::from_rgb(32, 33, 38);
        s.visuals.window_fill = egui::Color32::from_rgb(36, 37, 43);
        s.visuals.extreme_bg_color = egui::Color32::from_rgb(22, 22, 26);
        s.visuals.selection.bg_fill = egui::Color32::from_rgb(30, 123, 242);
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(13.0));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
    });
}

/// Setting: vertical sync of the display (on by default), applied at launch.
pub const VSYNC_KEY: &str = "display/vsync";

/// Frames the GPU may queue before display. Playing: 2, so that a slower frame doesn't make one
/// skip (smooth playback first). Otherwise: 1, so that the interface (dragging, drawing, panning)
/// shows up one frame sooner. Vertical sync (Settings) stays as chosen: only the queue changes.
/// The surfaces are reconfigured only when the value changes (start and end of playback).
fn set_frame_latency(frame: &mut eframe::Frame, playing: bool) {
    if let Some(cur) = frame.wgpu_surface_config() {
        let latency = Some(if playing { 2 } else { 1 });
        if cur.desired_maximum_frame_latency != latency {
            frame.set_wgpu_surface_config(egui_wgpu::SurfaceConfig { desired_maximum_frame_latency: latency, ..cur });
        }
    }
}

fn main() -> eframe::Result<()> {
    let started = std::time::Instant::now();
    if std::env::args().nth(1).as_deref() == Some("--perf") {
        std::process::exit(perf::main(std::env::args().skip(2).collect()));
    }
    setup_logging();
    if std::env::args().nth(1).as_deref() == Some("--bench") {
        bench(std::env::args().nth(2).unwrap_or_default());
        return Ok(());
    }
    let launch = instance::Request {
        slot: app::launch_slot(std::env::args().skip(1)),
        paths: app::launch_paths(std::env::args().skip(1)),
    };
    // CheckMate already open: the paths go to its window
    let server = match instance::start(&launch) {
        instance::Start::Forwarded => return Ok(()),
        instance::Start::Primary(s) => s,
    };
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.device_descriptor = Arc::new(|adapter: &wgpu::Adapter| {
        let lim = adapter.limits();
        let base = if adapter.get_info().backend == wgpu::Backend::Gl {
            wgpu::Limits::downlevel_webgl2_defaults()
        } else {
            wgpu::Limits::default()
        };
        wgpu::DeviceDescriptor {
            label: Some("checkmate"),
            required_limits: wgpu::Limits { max_texture_dimension_2d: lim.max_texture_dimension_2d.min(16384), ..base },
            ..Default::default()
        }
    });
    let mut wgpu_options =
        egui_wgpu::WgpuConfiguration { wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup), ..Default::default() };
    if std::env::var("CHECKMATE_NOVSYNC").is_ok() {
        wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1600.0, 950.0])
        .with_min_inner_size([900.0, 560.0])
        .with_drag_and_drop(true)
        .with_title(format!("{} {}", app::APP_NAME, app::VERSION));
    // remembered layout: size, position, full screen
    {
        let mut st = settings::Settings::load();
        // language and color config chosen in the settings, loaded before the first frame
        i18n::init(&mut st);
        color::init(color::Source::from_settings(&st));
        // menu written by an older version: add "Open as A / B" (in the language just loaded)
        shell_menu::upgrade();
        let (w, h) = (st.get_f64("layout/win_w", 0.0) as f32, st.get_f64("layout/win_h", 0.0) as f32);
        if w >= 900.0 && h >= 560.0 {
            viewport = viewport.with_inner_size([w, h]);
            let (x, y) = (st.get_f64("layout/win_x", f64::NAN) as f32, st.get_f64("layout/win_y", f64::NAN) as f32);
            if x.is_finite() && y.is_finite() && x > -2000.0 && y > -200.0 {
                viewport = viewport.with_position([x, y]);
            }
        }
        if st.get_bool("layout/win_maximized", false) {
            viewport = viewport.with_maximized(true);
        }
        // Settings > General > Display: vertical sync off reacts faster (drawing) but may tear while playing
        if !st.get_bool(VSYNC_KEY, true) {
            wgpu_options.surface.present_mode = wgpu::PresentMode::AutoNoVsync;
        }
    }
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }
    let options =
        eframe::NativeOptions { viewport, renderer: eframe::Renderer::Wgpu, wgpu_options, ..Default::default() };
    eframe::run_native(
        app::APP_NAME,
        options,
        Box::new(move |cc| {
            setup_fonts(&cc.egui_ctx);
            setup_style(&cc.egui_ctx);
            cursor::install(cc);
            ui::install_os_windows(cc);
            if let Some(rs) = &cc.wgpu_render_state {
                gpu::GpuResources::install(rs);
            }
            let mut app = app::App::new(cc.egui_ctx.clone(), None, launch);
            app.set_instance(server);
            log::info!("startup: window and app ready at {:.0} ms", started.elapsed().as_secs_f64() * 1000.0);
            if app.cache.budget_mb() > 0 {
                cc.egui_ctx.request_repaint();
            }
            Ok(Box::new(CheckMate { app, started: Some(started) }))
        }),
    )
}

/// Headless speed benchmark: `checkmate --bench <image folder>`.
fn bench(dir: String) {
    use rayon::prelude::*;
    let mut files: Vec<std::path::PathBuf> =
        std::fs::read_dir(&dir).map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
    files.sort();
    let n = files.len();
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let t = std::time::Instant::now();
    let f0 = readers::read_image(&files[0], None, false).unwrap();
    println!("1 image ({}x{}) sur un fil : {:.0} ms", f0.w, f0.h, t.elapsed().as_secs_f64() * 1000.0);
    let t = std::time::Instant::now();
    let _ = readers::read_image(&files[0], None, true).unwrap();
    println!("1 image multi-fils : {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    let workers = std::env::var("CM_WORKERS").ok().and_then(|v| v.parse().ok()).unwrap_or(cores.clamp(2, 16));
    let inner = std::env::var("CM_INNER").is_ok();
    let pool = rayon::ThreadPoolBuilder::new().num_threads(workers).build().unwrap();
    let t = std::time::Instant::now();
    let bytes: usize = pool.install(|| {
        files.par_iter().map(|p| readers::read_image(p, None, inner).map(|f| f.bytes()).unwrap_or(0)).sum()
    });
    let dt = t.elapsed().as_secs_f64();
    println!(
        "{n} images, {workers} lecteurs : {:.1} img/s ({:.0} Mo/s décodés)",
        n as f64 / dt,
        bytes as f64 / dt / 1048576.0
    );
}

/// Log: %APPDATA%\\CheckMate\\checkmate.log (warnings and errors, wgpu included)
/// and crash.log + on-screen message if the application crashes.
fn setup_logging() {
    let dir = annotations::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let log_path = dir.join("checkmate.log");
    // keep the log short: reset beyond 2 MB
    if std::fs::metadata(&log_path).map(|m| m.len() > 2 << 20).unwrap_or(false) {
        let _ = std::fs::remove_file(&log_path);
    }
    if std::env::var("CHECKMATE_LOG").is_ok() {
        env_logger::init();
    } else if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&log_path) {
        let _ = env_logger::Builder::new()
            .filter_level(log::LevelFilter::Warn)
            .filter_module("checkmate", log::LevelFilter::Info)
            .filter_module("naga", log::LevelFilter::Error)
            .filter_module("wgpu_hal", log::LevelFilter::Error)
            .format(|buf, rec| {
                use std::io::Write;
                writeln!(
                    buf,
                    "{} [{}] {}: {}",
                    chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                    rec.level(),
                    rec.target(),
                    rec.args()
                )
            })
            .target(env_logger::Target::Pipe(Box::new(f)))
            .try_init();
    }
    log::warn!("démarrage CheckMate {}", app::VERSION);
    let crash = dir.join("crash.log");
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let loc = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let bt = std::backtrace::Backtrace::force_capture();
        let text = format!(
            "{} CheckMate {} — plantage (fil {thread})\n{msg}\n{loc}\n{bt}\n\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            app::VERSION
        );
        log::error!("PLANTAGE fil {thread} : {msg} ({loc})");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&crash) {
            use std::io::Write;
            let _ = f.write_all(text.as_bytes());
        }
        eprintln!("{text}");
        if thread == "main" {
            show_crash_box(&crate::tf!(
                "CheckMate a rencontré une erreur et va se fermer.\n\n{msg}\n{loc}\n\nDétail enregistré dans :\n{}",
                "CheckMate hit an error and will close.\n\n{msg}\n{loc}\n\nDetails saved in:\n{}",
                crash.display()
            ));
        }
    }));
}

#[cfg(windows)]
fn show_crash_box(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let t: Vec<u16> = "CheckMate".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        MessageBoxW(std::ptr::null_mut(), w.as_ptr(), t.as_ptr(), MB_OK | MB_ICONERROR);
    }
}
#[cfg(not(windows))]
fn show_crash_box(_text: &str) {}
