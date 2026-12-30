//! CheckMate state and logic (loading versions, color, playback, cache, session).
//!
//! `App` gathers the shared state (settings, cache, A / B clips, background task channel) and one state per
//! topic (`browser`, `play`, `cmp`, `view`…). Each topic has its file: the struct of its state and
//! the `App` methods that handle it.

use crate::annotations::{AnnotationStore, Shape};
use crate::cache::{CacheEvent, ClipShared, FrameCache, Request, Variant};
use crate::color::{self, config, ColorTransform, FileKind, Meta};
use crate::movie;
use crate::pipeline::{self, Role};
use crate::projects::Store;
use crate::readers::{self, Frame};
use crate::render::Snap;
use crate::scanner::{self, SeqKind, Sequence, Shot, Version, VersionScan};
use crate::settings::Settings;
use crate::timeline::Timeline;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

mod annot;
mod assemble;
mod assemble_export;
mod assemble_notes;
mod bookmarks;
mod browser;
mod capture;
pub mod clipboard;
pub mod color_tools;
mod colors;
mod compare;
mod crop_mask;
mod diagnostic;
mod drag_out;
mod hotkeys;
mod idle_cursor;
mod launch;
mod media;
mod media_bookmarks;
mod meta;
mod note_images;
mod outliner;
mod playback;
mod probe;
mod review;
mod review_preview;
mod scenes;
mod scrub;
mod session;
mod slot_bar;
mod sound;
mod view;

pub use crate::render::{Mode, MODES};
pub use annot::*;
pub use assemble::*;
pub use assemble_notes::*;
pub use bookmarks::*;
pub use browser::*;
pub use capture::*;
pub use colors::*;
pub use compare::*;
pub use crop_mask::*;
pub use drag_out::*;
pub use hotkeys::*;
pub use idle_cursor::*;
pub use launch::{launch_paths, launch_slot};
pub use media::*;
pub use media_bookmarks::*;
pub use meta::*;
pub use note_images::*;
pub use outliner::*;
pub use playback::*;
pub use probe::*;
pub use review::*;
pub use review_preview::*;
pub use scenes::Scenes;
pub use session::*;
pub use slot_bar::*;
pub use sound::*;
pub use view::*;

pub const APP_NAME: &str = "CheckMate";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const OVERLAY_STYLES: [&str; 6] =
    ["Matte coloré", "Matte coloré + contour", "Contour seul", "Découpe (plate × alpha)", "Alpha seul", "Fondu A/B"];

/// A readable source (image sequence or QuickTime) + its color setting.
pub struct ClipState {
    pub shared: Arc<ClipShared>,
    pub version: Version,
    pub seq: Arc<Sequence>,
    pub meta: Meta,
    pub kind: FileKind,
    pub layer: Option<String>,
    pub layers: Vec<String>,
    /// Cryptomatte layers (names, manifests of the first frame)
    pub crypto: Arc<Vec<crate::cryptomatte::Info>>,
    /// selection shown in the Cryptomatte view (set by `App::sync_crypto_looks`)
    pub crypto_look: Option<Arc<crate::cryptomatte::Look>>,
    pub colorspace: String,
    pub colorspace_auto: String,
    pub reason: String,
    pub view: String,
    pub transform: Arc<ColorTransform>,
    /// 8-bit cache: conversion applied on load (None = float cache)
    pub bake: Option<Arc<color::Baker>>,
    /// pixel aspect ratio read from metadata (1 if none)
    pub par_auto: f32,
    /// pixel aspect ratio forced by the user for this media
    pub par_over: Option<f32>,
    /// EXR whose channels are all half float: the float cache keeps the exact values
    /// (the color picker reads them directly, without re-reading the file)
    pub exr_half: bool,
}

impl ClipState {
    pub fn label(&self) -> String {
        let mut base = if self.version.name.is_empty() { self.seq.label() } else { self.version.name.clone() };
        if self.seq.kind == SeqKind::Images && self.version.sequences.len() > 1 {
            base += &format!(" [{}]", self.seq.ext_upper());
        }
        if let Some(l) = &self.layer {
            base += &format!(" · AOV {}", readers::layer_label(l));
        }
        base
    }
    pub fn first(&self) -> i64 {
        self.shared.first()
    }
    pub fn last(&self) -> i64 {
        self.shared.last()
    }
    pub fn request(&self, offset: i64) -> Request {
        Request { clip: self.shared.clone(), var: self.var(), offset }
    }
    /// Applied pixel aspect ratio (forced, otherwise metadata).
    pub fn par(&self) -> f32 {
        self.par_over.unwrap_or(self.par_auto)
    }
    /// Key under which the override is remembered: media path.
    pub fn media_key(&self) -> String {
        if self.seq.kind == SeqKind::Movie {
            self.seq.movie_path.to_string_lossy().to_string()
        } else {
            self.seq.directory.join(format!("{}{}", self.seq.prefix, self.seq.ext)).to_string_lossy().to_string()
        }
    }
    pub fn var(&self) -> Variant {
        // a Cryptomatte selection shows in its view or on another layer, never on the ContactSheet
        let crypto =
            self.crypto_look.clone().filter(|_| !self.layer.as_deref().is_some_and(crate::readers::is_contact));
        Variant { layer: self.layer.clone(), bake: self.bake.clone(), crypto }
    }
}

pub enum BgMsg {
    ShotScanned(String, Shot),
    VersionScanned(String, String, VersionScan),
    Probe((u64, Option<String>, i64), Option<Arc<(u32, u32, Vec<f32>, bool)>>),
    /// IDs of a Cryptomatte frame re-read for the color picker (None: unreadable)
    ProbeCrypto((u64, String, i64), Option<Arc<crate::cryptomatte::IdMap>>),
    Diag(Result<String, String>),
    /// decoded sound track of a clip (uid), None if unreadable
    Audio(u64, Option<Arc<crate::audio::Track>>),
    /// media shared by A and B (uid) written again since it was listed; slot loaded last
    MediaChanged(u64, usize),
    /// preparation of an open done in the background (scans, headers, ffprobe, single media)
    Prepared(
        u64,
        Vec<(String, String, VersionScan)>,
        Vec<(String, PrepResult)>,
        Vec<(PathBuf, Option<(Version, Arc<Sequence>)>)>,
    ),
    /// shot list of the sub-folder shown: scan number, shots, what was found on the disk
    ShotList(u64, Vec<Shot>, Listed),
    /// bookmarked shot: scan number, shot, its folder exists
    Kept(u64, Shot, bool),
    /// bookmarked media outside the sub-folders: its path, it is on the disk
    MediaChecked(String, bool),
    /// media to bookmark: project id, where they are, the ones that can't be read
    MediaFound(String, Vec<MediaMark>, Vec<PathBuf>),
    /// shots of the A and B of the last session, their versions read
    Session(Vec<Shot>),
    /// project id, its root answered
    Reachable(String, bool),
    /// media of a shot of the edit: its id, version path, format
    AsmMedia(u64, PathBuf, String, Result<Box<Found>, String>),
    /// media to add to the edit, where, how many were asked
    AsmAdd(Vec<Result<Found, String>>, Place, usize),
    /// full metadata of a file
    Meta(PathBuf, Arc<Vec<(String, String)>>),
}

pub struct Dialog {
    pub title: String,
    pub body: String,
}

pub struct App {
    pub settings: Settings,
    /// projects: roots, sub-folders and their settings, bookmarks
    pub projects: Store,
    pub cache: FrameCache,
    pub store: AnnotationStore,
    pub tx: crossbeam_channel::Sender<BgMsg>,
    /// short temporary message at the bottom of the viewer
    pub toast: Option<(String, Instant)>,
    /// video export window
    pub export_win: Option<crate::export_ui::ExportWin>,
    /// scopes window (None = closed)
    pub scopes_win: Option<crate::scopes::ScopesWin>,
    /// headers / ffprobe already read, per sequence
    pub prep_cache: HashMap<String, PrepResult>,
    /// single media (dropped file or folder) prepared in the background
    pub media_cache: HashMap<PathBuf, Option<(Version, Arc<Sequence>)>>,
    /// opens waiting for their preparation (number, action, ready)
    pub deferred: std::collections::VecDeque<(u64, Deferred, bool)>,
    pub defer_gen: u64,
    pub rx: crossbeam_channel::Receiver<BgMsg>,
    pub ctx: egui::Context,
    pub a: Option<ClipState>,
    pub b: Option<ClipState>,
    /// 8-bit cache (less memory, color applied on load)
    pub cache_8bit: bool,
    pub display: String,
    pub timeline: Timeline,
    pub dialog: Option<Dialog>,
    pub cache_dialog: Option<String>,
    pub show_help: bool,
    pub last_title: String,
    pub restore_pending: bool,
    pub tl_refresh: Instant,
    pub missing: [Option<String>; 2],
    pub loading: bool,
    pub cache_mb_edit: u64,
    pub settings_win: Option<crate::settings_ui::SettingsWin>,
    /// updates from GitHub (check and download in the background)
    pub updater: crate::updater::Updater,
    /// PR dev builds (list, download, side-by-side launch)
    pub dev_builds: crate::dev_builds::DevBuilds,
    pub file_prompt: Option<String>,
    pub export_prompt: Option<String>,
    /// Browser: shots, expanded tree, selection, filters.
    pub browser: BrowserState,
    /// Dragging a version outside (Explorer).
    pub dragout: DragOutState,
    /// Playback: current frame, range, in / out, frame rate, loop.
    pub play: Playback,
    /// A / B comparison: mode, wipe, overlay, difference, B offset.
    pub cmp: Compare,
    /// Viewer: zoom, pan, channels, HUD, zebras, displayed images.
    pub view: ViewState,
    /// Color correction (CC button).
    pub cc: ColorCorrection,
    /// Color picker and loupe.
    pub probe: Probe,
    /// Crop mask by aspect ratio (preview of a reframe).
    pub crop: CropMask,
    /// Cryptomatte outliner window.
    pub outliner: Outliner,
    /// Annotation tools: chosen tool, color, width, shape in progress.
    pub annot: AnnotTools,
    /// Notes panel.
    pub notes: NotesState,
    /// Info and metadata windows.
    pub meta: MediaInfo,
    /// Sound: output, decoded tracks, source, volume.
    pub audio: AudioState,
    /// Layout: panels shown, widths, full screen, window geometry.
    pub layout: Layout,
    /// Keyboard shortcuts of the actions (declared by each topic, see `hotkeys.rs`).
    pub hotkeys: Hotkeys,
    /// Scene detection: shot-change notches of the movie.
    pub scenes: Scenes,
    /// Assemble workspace: the edit, its shots, its tools.
    pub asm: Assemble,
    /// command-line and Explorer launches to open (`launch.rs`)
    launch: launch::LaunchQueue,
}

fn version_from_path(path: &Path) -> Version {
    Version::new("", "", &scanner::file_name(path), path.to_path_buf())
}

/// Role of a version's department, in the settings of the sub-folder it is in.
fn role(v: &Version) -> Role {
    if v.dept.is_empty() {
        return Role::None;
    }
    pipeline::of(&v.path).role(&v.dept)
}

impl App {
    /// `projects`: replaces the user's (benchmarks, tests).
    /// `launch`: paths of the command line (see `launch.rs`), opened instead of restoring the session.
    pub fn new(ctx: egui::Context, projects: Option<Store>, launch: crate::instance::Request) -> Self {
        let mut settings = Settings::load();
        crate::i18n::init(&mut settings);
        let cache_8bit = settings.get_bool("cache/8bit", false);
        let ram = crate::cache::total_ram_mb();
        let cache_mb = settings.get_i64("cache_mb", (ram / 2).max(2048) as i64) as u64;
        let cache = FrameCache::new(cache_mb);
        let c = ctx.clone();
        cache.set_waker(move || c.request_repaint());
        let (tx, rx) = crossbeam_channel::unbounded();
        let cfg = config();
        let mut display = settings.get_str("display", &cfg.default_display);
        if cfg.display(&display).is_none() {
            display = cfg.default_display.clone();
        }
        // benchmarks and tests: nothing of the user's
        let user = projects.is_none();
        let (projects, projects_msg) = projects.map(|p| (p, None)).unwrap_or_else(|| Store::load(&settings));
        let msgs: Vec<String> = settings.problem().filter(|_| user).into_iter().chain(projects_msg).collect();
        let startup_msg = (!msgs.is_empty()).then(|| msgs.join("\n\n"));
        let chans = settings.get_str("overlay/channels", "");
        // RGB at each launch (choice not remembered)
        let l_copy_full = settings.get_bool("view/copy_full", false);
        let l_crop = CropMask::from_settings(&settings);
        let l_zebra_style = settings.get_i64("view/zebra_style", 1).clamp(1, 2) as u8;
        let l_zebra_high = settings.get_bool("view/zebra_high", true);
        let l_zebra_low = settings.get_bool("view/zebra_low", true);
        let l_cc = crate::color::Grade {
            saturation: settings.get_f64("cc/saturation", 1.0) as f32,
            contrast: settings.get_f64("cc/contrast", 1.0) as f32,
            gamma: settings.get_f64("cc/gamma", 1.0) as f32,
            gain: settings.get_f64("cc/gain", 1.0) as f32,
            offset: settings.get_f64("cc/offset", 0.0) as f32,
            tint: settings.get_f64("cc/tint", 0.0) as f32,
            tone: Default::default(),
        };
        let l_cc_tools = color_tools::ColorTools::load(&settings);
        let l_cc_slots = [settings.get_bool("cc/a", true), settings.get_bool("cc/b", true)];
        let l_view_chan = 0u8;
        let l_show_browser = settings.get_bool("layout/browser", true);
        let l_show_notes = settings.get_bool("layout/notes", true);
        let l_browser_w = (settings.get_f64("layout/browser_w", 352.0) as f32).max(crate::ui::splitter::BROWSER_MIN);
        let l_notes_w = (settings.get_f64("layout/notes_w", 292.0) as f32).max(crate::ui::splitter::NOTES_MIN);
        let l_hud = settings.get_bool("layout/hud", true);
        let l_hud_info = settings.get_bool("layout/hud_info", true);
        let l_show_tc = settings.get_bool("view/tc", false);
        let l_tc_zero = settings.get_bool("view/tc_zero", false);
        let l_info_kind = settings.get_i64("view/info_kind", 0).clamp(0, 1) as u8;
        let l_shape_kind = match settings.get_str("view/shape", "rect").as_str() {
            "ellipse" => "ellipse",
            "arrow" => "arrow",
            "text" => "text",
            _ => "rect",
        };
        let l_loop_mode = settings.get_i64("play/loop_mode", 1).clamp(0, 2) as u8;
        let l_audio_on = settings.get_bool("audio/on", true);
        let l_wait_cache = settings.get_bool("play/wait_cache", true);
        let l_volume = settings.get_f64("audio/volume", 0.8) as f32;
        let l_fps_text = settings.get_str("fps", "25");
        let l_show_annot_bar = settings.get_bool("view/annot_bar", true);
        let asm = Assemble::new(&settings, user);
        let mut app = App {
            asm,
            settings,
            projects,
            cache,
            store: AnnotationStore::new(),
            tx,
            rx,
            ctx,
            a: None,
            b: None,
            cache_8bit,
            toast: None,
            export_win: None,
            scopes_win: None,
            prep_cache: HashMap::new(),
            media_cache: HashMap::new(),
            deferred: std::collections::VecDeque::new(),
            defer_gen: 0,
            display,
            timeline: Timeline::default(),
            dialog: startup_msg.map(|body| Dialog { title: APP_NAME.into(), body }),
            cache_dialog: None,
            show_help: false,
            last_title: String::new(),
            restore_pending: false,
            tl_refresh: Instant::now(),
            missing: [None, None],
            loading: false,
            cache_mb_edit: 0,
            settings_win: None,
            updater: Default::default(),
            dev_builds: Default::default(),
            file_prompt: None,
            export_prompt: None,
            browser: BrowserState {
                shots: vec![],
                kept: vec![],
                shots_msg: String::new(),
                expanded: HashSet::new(),
                collapsed_depts: HashSet::new(),
                collapsed_groups: HashSet::new(),
                expanded_ignored: HashSet::new(),
                scanning_shots: HashSet::new(),
                selected: None,
                scroll_to_selected: false,
                filter_text: String::new(),
                dept_filter: HashSet::new(),
                filter_active: false,
                scan_gen: 0,
                gone: HashSet::new(),
                media_there: HashMap::new(),
                listed: Listed::Read,
                listing: false,
                reveal: None,
                reachable: HashMap::new(),
                reach_checked: None,
            },
            dragout: DragOutState { current: None, choice: None, copy_errors: Default::default(), fake_release: false },
            play: Playback {
                frame: 1,
                first: 1,
                last: 1,
                inp: None,
                out: None,
                playing: false,
                clock: Instant::now(),
                shown: 0,
                fps_t0: Instant::now(),
                fps_count: 0,
                real_fps: 0.0,
                waiting: false,
                fps_text: l_fps_text,
                loop_mode: l_loop_mode,
                dir: 1,
                reverse: false,
                speed: 100.0,
                since_request: 0,
                wait_cache: l_wait_cache,
                tc_zero: l_tc_zero,
                scrub: Default::default(),
                moved: None,
                rushing: false,
            },
            cmp: Compare {
                b_enabled: false,
                mode: Mode::A,
                ov_style: 0,
                matte_channels: [chans.contains('0'), chans.contains('1'), chans.contains('2'), chans.contains('3')],
                matte_src: 0,
                restore: None,
                opacity: 0.5,
                tint: egui::Color32::from_rgb(255, 40, 60),
                diff_gain: 4.0,
                align_starts: false,
                b_offset_user: 0,
                wipe_pos: None,
                wipe_angle: 90.0,
            },
            view: ViewState {
                zoom: 1.0,
                pan: egui::Vec2::ZERO,
                need_fit: true,
                menu_slots: vec![],
                fit_auto: true,
                fit_vp: egui::Vec2::ZERO,
                vp_size: egui::Vec2::ZERO,
                content: egui::Vec2::ZERO,
                size: egui::vec2(1280.0, 720.0),
                chan: l_view_chan,
                hud: l_hud,
                hud_info: l_hud_info,
                show_tc: l_show_tc,
                zebra_on: false,
                zebra_style: l_zebra_style,
                zebra_high: l_zebra_high,
                zebra_low: l_zebra_low,
                drag: None,
                shown: [None, None],
                approx: [None, None],
                shot_late: false,
                copying: None,
                rect: egui::Rect::NOTHING,
                shot: None,
                copy_full: l_copy_full,
            },
            cc: ColorCorrection { on: [false; 3], grade: l_cc, slots: l_cc_slots, tools: l_cc_tools },
            outliner: Outliner::default(),
            crop: l_crop,
            probe: Probe {
                on: false,
                button_scopes: false,
                text: String::new(),
                last: vec![],
                busy: false,
                loupe: None,
                loupe_tex: None,
                cache: HashMap::new(),
                crypto: HashMap::new(),
            },
            annot: AnnotTools {
                tool: None,
                color: egui::Color32::from_rgb(255, 59, 48),
                pen_width: 3.0,
                show: true,
                shape_kind: l_shape_kind,
                text_prompt: None,
                draft: None,
                draft_vp: 0,
                confirm_clear_all: false,
                erase_undo: vec![],
            },
            notes: NotesState {
                text: String::new(),
                dirty: None,
                selected: None,
                reveal: false,
                focus_text: false,
                notes_dirty: None,
                text_of: None,
                order: vec![],
                images: NoteImages::default(),
                preview: None,
                exporting: None,
                last_frame: None,
            },
            meta: MediaInfo {
                open: false,
                kind: l_info_kind,
                cache: HashMap::new(),
                inflight: None,
                last: [None, None],
            },
            audio: AudioState {
                out: crate::audio::Audio::new(),
                tracks: HashMap::new(),
                jobs: HashMap::new(),
                src: 1,
                on: l_audio_on,
                volume: l_volume,
            },
            layout: Layout {
                show_browser: l_show_browser,
                show_notes: l_show_notes,
                show_annot_bar: l_show_annot_bar,
                viewer_full: false,
                browser_w: l_browser_w,
                notes_w: l_notes_w,
                win_geom: None,
                a_drop_rect: None,
                b_drop_rect: None,
                browser_rect: None,
                idle_cursor: Default::default(),
            },
            hotkeys: Hotkeys::default(),
            scenes: Scenes::default(),
            launch: Default::default(),
        };
        app.use_projects();
        crate::updater::forget_legacy_token();
        crate::updater_ui::check_at_startup(&app, &app.ctx);
        if app.projects.active().is_some() {
            app.scan_root();
        }
        if launch.paths.is_empty() {
            // on the workspace of the last launch; the session of Compare is then read when going back to it
            if user && app.settings.get_str(WORKSPACE_KEY, "") == "assemble" {
                app.set_assemble(true);
            } else if app.projects.active().is_some() {
                app.read_session();
            }
        }
        app.queue_launch(launch);
        app
    }

    pub fn warn(&mut self, msg: impl Into<String>) {
        self.dialog = Some(Dialog { title: APP_NAME.into(), body: msg.into() });
    }

    pub fn poll_background(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                BgMsg::ShotScanned(n, s) => self.on_shot_scanned(n, s),
                BgMsg::VersionScanned(shot, key, r) => {
                    self.apply_version_scan(&shot, &key, r);
                    self.after_version_scanned(&shot, &key);
                }
                BgMsg::ProbeCrypto(k, v) => self.crypto_probe_loaded(k, v),
                BgMsg::Probe(k, v) => {
                    self.probe.busy = false;
                    // only images already re-read stay (each can weigh 133 MB in 4K): 2 at most
                    self.probe.cache.retain(|_, x| x.is_some());
                    while self.probe.cache.len() > 1 {
                        let first = self.probe.cache.keys().next().cloned().unwrap();
                        self.probe.cache.remove(&first);
                    }
                    self.probe.cache.insert(k, v);
                    let pts = self.probe.last.clone();
                    if !pts.is_empty() {
                        self.update_probes(pts);
                    }
                }
                BgMsg::Audio(uid, t) => self.audio_decoded(uid, t),
                BgMsg::MediaChanged(uid, which) => self.on_media_changed(uid, which),
                BgMsg::ShotList(gen, shots, listed) => self.on_shot_list(gen, shots, listed),
                BgMsg::Kept(gen, s, exists) => self.on_kept(gen, s, exists),
                BgMsg::MediaChecked(path, there) => self.on_media_checked(path, there),
                BgMsg::MediaFound(id, marks, bad) => self.on_media_found(&id, marks, bad),
                BgMsg::AsmMedia(id, path, format, r) => self.asm_media(id, path, format, r),
                BgMsg::AsmAdd(l, place, n) => self.asm_added(l, place, n),
                BgMsg::Session(shots) => self.restore_session(shots),
                BgMsg::Reachable(id, ok) => {
                    self.browser.reachable.insert(id, ok);
                }
                BgMsg::Meta(p, m) => {
                    self.meta.inflight = None;
                    if self.meta.cache.len() > 200 {
                        self.meta.cache.clear();
                    }
                    self.meta.cache.insert(p, m);
                }
                BgMsg::Prepared(gen, scans, preps, medias) => {
                    for (shot, key, scan) in scans {
                        self.apply_version_scan(&shot, &key, scan);
                        self.after_version_scanned(&shot, &key);
                    }
                    if self.prep_cache.len() > 300 {
                        self.prep_cache.clear();
                    }
                    for (k, p) in preps {
                        self.prep_cache.insert(k, p);
                    }
                    for (p, m) in medias {
                        self.media_cache.insert(p, m);
                    }
                    for d in self.deferred.iter_mut() {
                        if d.0 == gen {
                            d.2 = true;
                        }
                    }
                    self.run_deferred();
                }
                BgMsg::Diag(r) => match r {
                    Ok(t) => {
                        self.dialog = Some(Dialog {
                            title: crate::tf!("{APP_NAME} — diagnostic de vitesse", "{APP_NAME} — speed diagnostic"),
                            body: t,
                        })
                    }
                    Err(e) => self.warn(crate::tf!("Diagnostic impossible :\n{e}", "Diagnostic failed:\n{e}")),
                },
            }
        }
        while let Ok(ev) = self.cache.events.try_recv() {
            match ev {
                CacheEvent::Ready(_, _) => {}
                CacheEvent::Recovered(uid, f) => {
                    let off = self.b_offset();
                    if self.a.as_ref().map(|c| c.shared.uid) == Some(uid) {
                        self.timeline.missing.remove(&f);
                    }
                    if self.b.as_ref().map(|c| c.shared.uid) == Some(uid) {
                        self.timeline.missing_b.remove(&(f - off));
                    }
                }
                CacheEvent::Failed(uid, f) => {
                    let off = self.b_offset();
                    if self.a.as_ref().map(|c| c.shared.uid) == Some(uid) {
                        self.timeline.missing.insert(f);
                    }
                    if self.b.as_ref().map(|c| c.shared.uid) == Some(uid) {
                        self.timeline.missing_b.insert(f - off);
                    }
                }
            }
        }
    }
}
