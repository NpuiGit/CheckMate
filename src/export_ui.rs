//! Video export: settings window (source, size, frame rate, format, range, sound) with preview,
//! then ffmpeg encoding in the background (MP4 H.264, ProRes 422 HQ, ProRes 4444). Reading, rendering and
//! encoding run at the same time, on a few images only (`encode`). What is its own to the export of an edit
//! (Assemble workspace) is in `edit`.

mod edit;

pub use edit::{Drawings, Plan, PlanClip, PlanOptions, PlanShot};

use crate::annotations::Shape;
use crate::app::{App, Mode};
use crate::cache::ClipShared;
use crate::movie::MovieInfo;
use crate::readers::{self, Frame};
use crate::render::{draw_annotations, draw_frame_info, Depth, Snap, FULL};
use crate::scanner::{SeqKind, Sequence};
use crate::settings_ui::{row, status};
use crate::ui::theme::{self, Controls as _, Tip as _};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Sense, Stroke, Ui};
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex};

const PRESETS: [&str; 9] =
    ["ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "slower", "veryslow"];
const FORMATS: [&str; 3] = ["MP4 (H.264)", "ProRes 422 HQ", "ProRes 4444"];

/// Sound codecs offered per container: (label, ffmpeg codec, has bitrate).
/// The first entry ("copy") copies the source track without re-encoding.
fn audio_codecs(format: u8) -> Vec<(&'static str, &'static str, bool)> {
    let copy = (crate::i18n::tr("Identique à la source (sans recompression)"), "copy", false);
    if format == 0 {
        vec![copy, ("AAC", "aac", true), ("MP3", "libmp3lame", true)]
    } else {
        vec![copy, ("PCM 24 bits", "pcm_s24le", false), ("PCM 16 bits", "pcm_s16le", false), ("AAC", "aac", true)]
    }
}

/// Can the `codec` sound track be copied as is into the container (0 = MP4, otherwise MOV)?
fn copy_ok(format: u8, codec: &str) -> bool {
    let mp4 = ["aac", "mp3", "ac3", "eac3", "alac", "opus", "flac"];
    if format == 0 {
        mp4.contains(&codec)
    } else {
        codec.starts_with("pcm_") || ["aac", "mp3", "ac3", "eac3", "alac"].contains(&codec)
    }
}

/// Final render of a frame: view, annotations, frame number. `cap`: see `Snap::render_as`.
fn compose<T: Depth>(
    snap: &Snap,
    [fa, fb]: [Option<&Frame>; 2],
    (ow, oh): (u32, u32),
    cap: f32,
    shapes: &[Shape],
    labels: Option<&(String, String)>,
) -> Option<(u32, u32, Vec<T>)> {
    let (w, h, px) = snap.render_as(fa, fb, ow, oh, cap)?;
    Some((w, h, burn(snap, w, h, px, shapes, labels)))
}

/// Crop mask in the export: left out, burnt into the full frame, or the output cropped to its frame.
const CROP_IGNORE: u8 = 0;
const CROP_BURN: u8 = 1;
const CROP_TO_RATIO: u8 = 2;

/// Crop mask choice saved in the settings; before the crop-to-ratio choice, a box: ticked = burnt in.
fn crop_mode_setting(s: &crate::settings::Settings) -> u8 {
    match s.get_value("export/crop_mode").and_then(|v| v.as_i64()) {
        Some(m) => m.clamp(0, CROP_TO_RATIO as i64) as u8,
        None if s.get_bool("export/burn_crop", true) => CROP_BURN,
        None => CROP_IGNORE,
    }
}

/// Export progress (shared with the encoding thread).
pub struct Job {
    pub done: AtomicUsize,
    pub total: usize,
    pub cancel: AtomicBool,
    pub finished: AtomicBool,
    pub error: Mutex<Option<String>>,
    /// frames written black (missing or unreadable image) or frozen (movie shorter than announced), with the name of
    /// their shot when an edit is exported
    pub bad: Mutex<Vec<(String, Vec<i64>)>>,
    pub out: PathBuf,
}

impl Job {
    fn new(total: usize, out: PathBuf) -> Job {
        Job {
            done: AtomicUsize::new(0),
            total,
            cancel: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            error: Mutex::new(None),
            bad: Mutex::new(vec![]),
            out,
        }
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
    /// Frame `f` had an image but couldn't be read (`shot`: empty for a single media).
    fn lost(&self, shot: &str, f: i64) {
        let mut bad = self.bad.lock().unwrap();
        match bad.iter_mut().find(|b| b.0 == shot) {
            Some(b) if b.1.contains(&f) => {}
            Some(b) => b.1.push(f),
            None => bad.push((shot.into(), vec![f])),
        }
    }
    /// The frames that couldn't be read, as text: "1003-1005, 1010", or "sh_0010: 1003 · sh_0020: 1001-1050".
    fn bad_text(&self) -> String {
        let bad = self.bad.lock().unwrap();
        let one = |(shot, frames): &(String, Vec<i64>)| {
            let l = crate::scanner::ranges(frames);
            if shot.is_empty() {
                l
            } else {
                crate::tf!("{shot} : {l}", "{shot}: {l}")
            }
        };
        bad.iter().map(one).collect::<Vec<_>>().join(" · ")
    }
    /// ffmpeg writes here; becomes `out` once the export is done, so that a failed one leaves the former file alone.
    fn part(&self) -> PathBuf {
        let ext = self.out.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
        self.out.with_extension(format!("part.{ext}"))
    }
    /// Ends the export: the finished file takes its name, an unfinished one is deleted.
    fn conclude(&self, r: Result<(), String>) -> Result<(), String> {
        let part = self.part();
        if r.is_err() {
            let _ = std::fs::remove_file(&part);
            return r;
        }
        std::fs::rename(&part, &self.out).map_err(|e| {
            crate::tf!(
                "Impossible de remplacer {} ({e}) : il est peut-être ouvert dans un autre logiciel. La vidéo est gardée ici : {}",
                "Cannot replace {} ({e}): it may be open in another application. The movie is kept here: {}",
                self.out.display(),
                part.display()
            )
        })
    }
}

pub struct ExportWin {
    /// what is set for the edit; None: the media of Compare
    edit: Option<edit::EditWin>,
    /// 0 = A, 1 = B, 2 = A + B
    source: u8,
    cmp: Mode,
    /// 0 = original, 1 = half, 2 = custom
    size_mode: u8,
    cw: u32,
    ch: u32,
    lock: bool,
    fps: f64,
    fps_text: String,
    format: u8,
    crf: u32,
    preset: usize,
    yuv444: bool,
    burn_annot: bool,
    /// crop mask (when shown in the viewer): `CROP_IGNORE`, `CROP_BURN` or `CROP_TO_RATIO`
    crop_mode: u8,
    burn_frame: bool,
    /// apply the player's color correction (slots ticked in its window)
    apply_cc: bool,
    r_in: i64,
    r_out: i64,
    preview_f: i64,
    drag: u8,
    audio: bool,
    /// sound track chosen when A and B both have one (None = the player's)
    audio_from: Option<usize>,
    acodec: usize,
    abitrate: u32,
    /// folder of the default output file (looked up on disk: not at every interface frame)
    dir: PathBuf,
    out: String,
    preview: Option<egui::TextureHandle>,
    preview_key: String,
    /// images of the preview and what they were loaded for: kept, as a frame out of the cache is read from disk
    preview_src: Option<(String, [Option<Arc<Frame>>; 2])>,
    preview_at: std::time::Instant,
    job: Option<Arc<Job>>,
    msg: String,
}

fn default_dir(app: &App) -> PathBuf {
    let d = app.settings.get_str("export/dir", "");
    if !d.is_empty() && PathBuf::from(&d).is_dir() {
        return PathBuf::from(d);
    }
    let home = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")).unwrap_or_default();
    let desk = PathBuf::from(&home).join("Desktop");
    if desk.is_dir() {
        desk
    } else {
        PathBuf::from(home)
    }
}

impl ExportWin {
    pub fn open(app: &App) -> ExportWin {
        let b_on = app.b.is_some() && app.b_active();
        let source = if b_on && app.cmp.mode != Mode::A {
            if app.cmp.mode == Mode::B {
                1
            } else {
                2
            }
        } else {
            0
        };
        let cmp = if matches!(app.cmp.mode, Mode::Side | Mode::Wipe | Mode::Diff | Mode::Overlay) {
            app.cmp.mode
        } else {
            Mode::Wipe
        };
        let (r_in, r_out) = (app.lo(), app.hi());
        let mut w = ExportWin {
            edit: app.asm.on.then(|| edit::EditWin::open(app)),
            source,
            cmp,
            size_mode: app.settings.get_i64("export/size_mode", 0).clamp(0, 2) as u8,
            cw: 1920,
            ch: 1080,
            lock: true,
            fps: app.fps(),
            fps_text: app.play.fps_text.clone(),
            format: app.settings.get_i64("export/format", 0).clamp(0, 2) as u8,
            crf: app.settings.get_i64("export/crf", 18).clamp(0, 51) as u32,
            preset: app.settings.get_i64("export/preset", 5).clamp(0, 8) as usize,
            yuv444: false,
            burn_annot: app.settings.get_bool("export/burn_annot", true),
            crop_mode: crop_mode_setting(&app.settings),
            burn_frame: app.settings.get_bool("export/burn_frame", false),
            apply_cc: !app.cc_full().is_identity(),
            r_in,
            r_out,
            preview_f: app.pos().clamp(r_in, r_out),
            drag: 0,
            audio: true,
            audio_from: None,
            acodec: 0,
            abitrate: 192,
            dir: default_dir(app),
            out: String::new(),
            preview: None,
            preview_key: String::new(),
            preview_src: None,
            preview_at: std::time::Instant::now(),
            job: None,
            msg: String::new(),
        };
        let (nw, nh) = w.base_size(app);
        w.cw = nw;
        w.ch = nh;
        w.out = w.default_out(app).to_string_lossy().to_string();
        w
    }

    fn mode(&self) -> Mode {
        match self.source {
            0 => Mode::A,
            1 => Mode::B,
            _ => self.cmp,
        }
    }

    fn snap(&self, app: &App) -> Snap {
        let mut s = app.snap(self.mode());
        let g = app.cc_full();
        s.grade = [0, 1].map(|i| (self.apply_cc && app.cc_slot(i) && !g.is_identity()).then_some(g));
        if self.cropping(app) {
            s.window = s.crop.take().map(|c| c.0);
        } else if self.crop_mode() != CROP_BURN {
            s.crop = None;
        }
        s
    }

    /// Crop mask choice in effect: cropping to the ratio needs one medium (A or B alone); with A + B the
    /// saved choice falls back to the burnt-in mask and comes back when one slot is exported again.
    fn crop_mode(&self) -> u8 {
        if self.crop_mode == CROP_TO_RATIO && !matches!(self.mode(), Mode::A | Mode::B) {
            CROP_BURN
        } else {
            self.crop_mode
        }
    }

    /// Output cropped to the crop mask's frame: chosen, one medium exported, and the mask applies to it.
    fn cropping(&self, app: &App) -> bool {
        self.crop_mode() == CROP_TO_RATIO && self.crop_shown(app)
    }
    /// The crop mask applies to what is exported.
    fn crop_shown(&self, app: &App) -> bool {
        match self.edit {
            Some(_) => app.crop.on,
            None => app.crop_burn(self.mode()).is_some(),
        }
    }

    fn ext(&self) -> &'static str {
        if self.format == 0 {
            "mp4"
        } else {
            "mov"
        }
    }

    fn default_out(&self, app: &App) -> PathBuf {
        if self.edit.is_some() {
            return self.dir.join(format!("{}.{}", edit::default_name(app), self.ext()));
        }
        let name = app
            .a
            .as_ref()
            .map(|a| if a.version.name.is_empty() { a.seq.label() } else { a.version.name.clone() })
            .unwrap_or_else(|| "export".into());
        let tag = match self.source {
            0 => "A".to_string(),
            1 => "B".to_string(),
            _ => self.cmp.key().to_string(),
        };
        let name = std::path::Path::new(&name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(name);
        self.dir.join(format!("{name}_{tag}.{}", self.ext()))
    }

    /// "Original" size: the player's; for an edit, the most frequent one of its shots.
    fn base_size(&self, app: &App) -> (u32, u32) {
        match self.edit {
            Some(_) => edit::native_size(app, self.cropping(app)),
            None => self.snap(app).native_size(),
        }
    }

    /// Output size (even, required by encoders).
    fn out_size(&self, app: &App) -> (u32, u32) {
        let (nw, nh) = self.base_size(app);
        let (w, h) = match (&self.edit, self.size_mode) {
            (Some(e), _) => e.size(app, (nw, nh), self.cropping(app)).unwrap_or((self.cw, self.ch)),
            (None, 0) => (nw, nh),
            (None, 1) => (nw / 2, nh / 2),
            _ => (self.cw, self.ch),
        };
        (w.max(16).div_ceil(2) * 2, h.max(16).div_ceil(2) * 2)
    }

    /// Clip the sound is taken from: the source's, or the one chosen in the player for A + B.
    fn audio_clip(&self, app: &App) -> Option<usize> {
        // an edit is silent for now
        if self.edit.is_some() {
            return None;
        }
        let has = |w: usize| {
            (if w == 0 { app.a.as_ref() } else { app.b.as_ref() })
                .and_then(|c| c.shared.movie.as_ref())
                .map(|m| m.audio.is_some())
                .unwrap_or(false)
        };
        match self.source {
            0 => has(0).then_some(0),
            1 => has(1).then_some(1),
            _ => {
                let pref = self.audio_from.unwrap_or(if app.audio.src == 2 { 1 } else { 0 });
                if has(pref) {
                    Some(pref)
                } else if has(1 - pref) {
                    Some(1 - pref)
                } else {
                    None
                }
            }
        }
    }
}

/// Draws the export window.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut w) = app.export_win.take() else { return };
    // opened in the other workspace: starts again for this one, once its export is over and seen
    if w.edit.is_some() != app.asm.on && w.job.is_none() {
        w = ExportWin::open(app);
    }
    let title = crate::i18n::tr("Exporter une vidéo");
    let win = crate::ui::OsWindow::new("export_window", title, vec2(900.0, 580.0), vec2(820.0, 520.0)).icon("export");
    let open = win.show(ctx, |ui| body(app, &mut w, ui));
    let busy = w.job.as_ref().map(|j| !j.finished.load(Ordering::SeqCst)).unwrap_or(false);
    if open || busy {
        app.export_win = Some(w);
    }
}

/// Setting: its name, then its controls one under the other.
fn setting(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        theme::name(ui, name, 86.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            add(ui)
        });
    });
}

/// Second name inside a setting (quality, preset…).
fn sub_name(ui: &mut Ui, t: &str) {
    theme::name(ui, t, 86.0);
}

/// Width left for a list with a "?" after it.
fn before_help(ui: &Ui) -> f32 {
    ui.available_width() - 32.0
}

fn body(app: &mut App, w: &mut ExportWin, ui: &mut Ui) {
    let busy = w.job.as_ref().map(|j| !j.finished.load(Ordering::SeqCst)).unwrap_or(false);
    // an export of the other workspace: only how far it is, or its result
    if w.edit.is_some() != app.asm.on {
        ui.horizontal(|ui| job_state(w, ui));
        if !busy {
            ui.add_space(10.0);
            if theme::icon_text(ui, "export", crate::i18n::tr("Nouvel export")).clicked() {
                *w = ExportWin::open(app);
            }
        }
        return;
    }
    if w.edit.is_some() {
        if app.asm.edit.is_empty() {
            ui.label(crate::i18n::tr("Ajoutez d'abord des shots au montage."));
            return;
        }
        edit::follow(app, w);
    } else if app.a.is_none() {
        ui.label(crate::i18n::tr("Chargez d'abord une version."));
        return;
    }
    let b_ok = app.b.is_some();
    if !b_ok && w.source != 0 {
        w.source = 0;
    }
    // the window is resizable: the preview takes all the room left by the settings
    const SIDE: f32 = 446.0;
    const GAP: f32 = 22.0;
    let area = ui.available_rect_before_wrap();
    let state = w.job.is_some() || !w.msg.is_empty();
    let foot = 28.0 + theme::H + if state { 34.0 } else { 0.0 };
    let main = Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - foot));
    let left = Rect::from_min_max(main.min, pos2(main.right() - SIDE - GAP, main.bottom()));
    let side = Rect::from_min_max(pos2(main.right() - SIDE, main.top()), main.max);
    ui.add_enabled_ui(!busy, |ui| {
        // ------------------------------------------------ preview + range
        ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let h = (left.height() - 28.0 - 18.0 - theme::H - 30.0).max(160.0);
            if w.edit.is_some() {
                edit::preview(app, w, ui, left.width(), h);
            } else {
                preview(app, w, ui, left.width(), h);
            }
            range_bar(app, w, ui, left.width());
        });
        // ------------------------------------------------ settings
        ui.scope_builder(egui::UiBuilder::new().max_rect(side), |ui| {
            egui::ScrollArea::vertical().id_salt("export_settings").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 11.0;
                settings(app, w, ui, b_ok);
            });
        });
    });
    let bottom = Rect::from_min_max(pos2(area.left(), main.bottom() + 28.0), area.max);
    let mut typing = false;
    ui.scope_builder(egui::UiBuilder::new().max_rect(bottom), |ui| {
        if state {
            ui.horizontal(|ui| job_state(w, ui));
        }
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal(|ui| {
                theme::dim(ui, crate::i18n::tr("Fichier"));
                crate::ui::right(ui, |ui| {
                    if theme::primary(ui, "export", crate::i18n::tr("Exporter")).clicked() {
                        start(app, w);
                    }
                    let pick = crate::icons::Button::new("folder-open", vec2(28.0, 28.0), 16.0).bg(theme::RAISE);
                    if pick.tip(crate::i18n::tr("Choisir le fichier de sortie")).show(ui).clicked() {
                        pick_out(app, w);
                    }
                    typing = ui.add(theme::field(&mut w.out, ui.available_width())).has_focus();
                });
            });
        });
    });
    // extension consistent with the format, once the name is typed
    if !typing && !w.out.is_empty() {
        w.out = with_video_ext(&w.out, w.ext());
    }
}

/// Output name with the extension of the format: replaces the one of the other format, else added at the end
/// (a dot can be part of the name: `shot.v002`).
fn with_video_ext(out: &str, ext: &str) -> String {
    let out = out.trim_end();
    let cur = std::path::Path::new(out).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match cur.as_str() {
        c if c == ext => out.to_string(),
        "mp4" | "mov" => format!("{}{ext}", &out[..out.len() - 3]),
        _ => format!("{}.{ext}", out.trim_end_matches('.')),
    }
}

/// Progress of the export, or its result.
fn job_state(w: &mut ExportWin, ui: &mut Ui) {
    if let Some(j) = w.job.clone() {
        let done = j.done.load(Ordering::SeqCst);
        if !j.finished.load(Ordering::SeqCst) {
            crate::ui::right(ui, |ui| {
                if theme::icon_text(ui, "", crate::i18n::tr("Annuler")).clicked() {
                    j.cancel.store(true, Ordering::SeqCst);
                }
                theme::dim(ui, crate::tf!("{done} / {} images", "{done} / {} frames", j.total));
                theme::progress(ui, ui.available_width(), done as f32 / j.total.max(1) as f32);
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        match j.error.lock().unwrap().clone() {
            Some(e) => status(ui, "warning", theme::RED, &e),
            None => {
                let name = j.out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                if theme::icon_text(ui, "folder-open", crate::i18n::tr("Ouvrir le dossier")).clicked() {
                    crate::ui::open_folder(&j.out);
                }
                let l = j.bad_text();
                if !l.is_empty() {
                    let t = crate::tf!(
                        "Export terminé, mais des images illisibles sont noires ou figées dans la vidéo : {l}",
                        "Export done, but unreadable frames are black or frozen in the movie: {l}"
                    );
                    status(ui, "warning", theme::WARN, &t);
                    return;
                }
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
                crate::icons::draw_sized(ui.painter(), r, "check-circle-fill", 16.0, theme::A);
                let text = crate::tf!("Export terminé : {name}", "Export done: {name}");
                ui.add(egui::Label::new(text).truncate()).tip(j.out.display().to_string());
            }
        }
    }
    if !w.msg.is_empty() {
        status(ui, "warning", theme::RED, &w.msg);
    }
}

fn settings(app: &mut App, w: &mut ExportWin, ui: &mut Ui, b_ok: bool) {
    let tr = crate::i18n::tr;
    // output name followed until the user changes it
    let auto_out = w.out == w.default_out(app).to_string_lossy();
    let of_edit = w.edit.is_some();
    // an edit has a single source
    if !of_edit {
        setting(ui, tr("Source"), |ui| source_setting(w, ui, b_ok));
    }
    if auto_out {
        let d = w.default_out(app).to_string_lossy().to_string();
        if d != w.out {
            w.out = d;
        }
    }
    // crop mask: ignored, burnt in, or the output cropped to its frame
    if w.crop_shown(app) {
        setting(ui, tr("Recadrage"), |ui| crop_setting(app, w, ui));
    }
    setting(ui, tr("Taille"), |ui| if of_edit { edit::size_setting(app, w, ui) } else { size_setting(app, w, ui) });
    setting(ui, tr("Cadence"), |ui| {
        // same input as the player: free field + menu of common frame rates
        let (_, arrow) = theme::unit(ui, 40.0, "fps", |ui| theme::unit_text(ui, &mut w.fps_text), true);
        if let Some(arrow) = arrow {
            egui::Popup::menu(&arrow).id(egui::Id::unique("exp_fps_presets")).show(|ui| {
                theme::menu(ui, 90.0);
                for v in ["23.976", "24", "25", "30", "50", "60"] {
                    if theme::item_check(ui, w.fps_text == v, v, "").clicked() {
                        w.fps_text = v.into();
                    }
                }
            });
        }
        if let Ok(v) = w.fps_text.trim().replace(',', ".").parse::<f64>() {
            if v > 0.0 && v <= 240.0 {
                w.fps = v;
            }
        }
    });
    setting(ui, tr("Format"), |ui| format_setting(w, ui));
    setting(ui, tr("Incruster"), |ui| {
        // only when the exported version (or the edit) has drawings
        let drawn = match of_edit {
            true => app.asm_has_shapes(),
            false => app.notes_path().is_some_and(|p| app.store.notes(&p).has_shapes()),
        };
        if drawn {
            row(ui, |ui| ui.check(&mut w.burn_annot, tr("Annotations")));
        }
        if let Some(e) = &mut w.edit {
            return e.burn_setting(ui);
        }
        row(ui, |ui| {
            ui.check(&mut w.burn_frame, tr("N° de frame / timecode"))
                .tip(tr("N° de frame / timecode (comme le viewer)"));
        });
    });
    // color correction: only when one is set in the player
    if !app.cc_full().is_identity() {
        setting(ui, tr("Couleur"), |ui| {
            row(ui, |ui| {
                ui.check(&mut w.apply_cc, tr("Appliquer la correction couleur"));
                theme::help(
                    ui,
                    tr("Réglages des fenêtres Correction, Niveaux et Courbes, sur les slots qui y sont allumés"),
                );
            });
            if of_edit {
                return;
            }
            let on: Vec<&str> = (0..2).filter(|i| app.cc.slots[*i]).map(theme::slot_name).collect();
            if on.is_empty() {
                theme::hint(ui, tr("Aucun slot allumé dans la fenêtre Correction"));
            } else {
                theme::hint(ui, crate::tf!("Sur {}", "On {}", on.join(" + ")));
            }
        });
    }
    // sound: only when the source has a track
    if w.audio_clip(app).is_some() {
        setting(ui, tr("Son"), |ui| sound_setting(app, w, ui));
    }
    if of_edit {
        edit::warnings(app, ui);
    }
}

/// A, B or both, and how they are compared.
fn source_setting(w: &mut ExportWin, ui: &mut Ui, b_ok: bool) {
    let tr = crate::i18n::tr;
    // two buttons like those of the slot row: A, B or both (at least one stays on)
    row(ui, |ui| {
        let (on_a, on_b) = (w.source != 1, w.source != 0);
        let tip = tr("Exporter A (avec B allumé : comparaison A + B)");
        if theme::slot_toggle(ui, 0, on_a, 28.0).tip(tip).clicked() {
            if !on_a {
                w.source = 2;
            } else if on_b {
                w.source = 1;
            }
        }
        ui.add_enabled_ui(b_ok, |ui| {
            let tip = tr("Exporter B (avec A allumé : comparaison A + B)");
            if theme::slot_toggle(ui, 1, on_b, 28.0).tip(tip).clicked() {
                if !on_b {
                    w.source = 2;
                } else if on_a {
                    w.source = 0;
                }
            }
        });
        if w.source == 2 {
            let list = theme::combo("exp_cmp").selected_text(w.cmp.label()).width(before_help(ui));
            list.show_ui(ui, |ui| {
                for m in [Mode::Wipe, Mode::Side, Mode::Diff, Mode::Overlay] {
                    ui.selectable_value(&mut w.cmp, m, m.label());
                }
            });
            theme::help(ui, tr("Avec les réglages du lecteur (position du split, style de superposition…)"));
        }
    });
}

/// Crop mask: ignored, burnt in, or the output cropped to its frame.
fn crop_setting(app: &App, w: &mut ExportWin, ui: &mut Ui) {
    let tr = crate::i18n::tr;
    let was = w.crop_mode;
    let ratio = app.crop.frame_label();
    let names = [
        tr("Ignorer").to_string(),
        tr("Incruster le masque").to_string(),
        crate::tf!("Recadrer au ratio ({})", "Crop to the ratio ({})", ratio),
    ];
    let tips = [
        tr("Image entière, sans le masque"),
        tr("Image entière, hors cadre assombri avec la couleur et l'opacité du masque"),
        tr("Le fichier ne contient que le cadre, avec le décalage et le zoom du viewer.\nLes tailles Moitié et Personnalisée suivent la nouvelle résolution."),
    ];
    // cropping to the ratio: one medium only (A or B alone), not A + B
    let single = matches!(w.mode(), Mode::A | Mode::B);
    let i = (w.crop_mode() as usize).min(2);
    row(ui, |ui| {
        theme::combo("exp_crop_mode").selected_text(names[i].clone()).width(before_help(ui)).show_ui(ui, |ui| {
            for (k, n) in names.iter().enumerate() {
                if k as u8 == CROP_TO_RATIO && !single {
                    ui.add_enabled(false, egui::Button::selectable(false, n.as_str()))
                        .tip_disabled(tr("Seulement en exportant A ou B seul"));
                } else {
                    ui.selectable_value(&mut w.crop_mode, k as u8, n.as_str()).tip(tips[k]);
                }
            }
        });
        theme::help(ui, tips[i]);
    });
    if w.crop_mode != was {
        (w.cw, w.ch) = w.base_size(app);
    }
}

fn size_setting(app: &App, w: &mut ExportWin, ui: &mut Ui) {
    let tr = crate::i18n::tr;
    let (nw, nh) = w.base_size(app);
    let names = [
        crate::tf!("Originale ({nw}×{nh})", "Original ({nw}×{nh})"),
        crate::tf!("Moitié ({}×{})", "Half ({}×{})", nw / 2, nh / 2),
        tr("Personnalisée").to_string(),
    ];
    let list = theme::combo("exp_size").selected_text(names[w.size_mode.min(2) as usize].clone());
    list.width(ui.available_width()).show_ui(ui, |ui| {
        for (i, n) in names.iter().enumerate() {
            ui.selectable_value(&mut w.size_mode, i as u8, n.as_str());
        }
    });
    if w.size_mode == 2 {
        custom_size(w, (nw, nh), ui);
    }
}

/// Width and height typed, in the proportions of `(nw, nh)` while they are locked.
fn custom_size(w: &mut ExportWin, (nw, nh): (u32, u32), ui: &mut Ui) {
    row(ui, |ui| {
        let ratio = nh as f64 / nw.max(1) as f64;
        if theme::num(ui, 64.0, egui::DragValue::new(&mut w.cw).range(16..=8192)).changed() && w.lock {
            w.ch = ((w.cw as f64 * ratio).round() as u32).max(16);
        }
        theme::dim(ui, "×");
        if theme::num(ui, 64.0, egui::DragValue::new(&mut w.ch).range(16..=8192)).changed() && w.lock {
            w.cw = ((w.ch as f64 / ratio).round() as u32).max(16);
        }
        ui.check(&mut w.lock, crate::i18n::tr("proportions"));
    });
}

fn format_setting(w: &mut ExportWin, ui: &mut Ui) {
    let tr = crate::i18n::tr;
    let list = theme::combo("exp_fmt").selected_text(FORMATS[w.format as usize]).width(ui.available_width());
    list.show_ui(ui, |ui| {
        for (i, f) in FORMATS.iter().enumerate() {
            if ui.selectable_value(&mut w.format, i as u8, *f).changed() {
                w.acodec = 0;
            }
        }
    });
    match w.format {
        0 => {
            row(ui, |ui| {
                sub_name(ui, tr("Qualité (CRF)"));
                theme::slider(ui, &mut w.crf, 0..=40, before_help(ui) - 54.0, None);
                theme::num(ui, 44.0, egui::DragValue::new(&mut w.crf).range(0..=40));
                theme::help(ui, tr("Plus petit = meilleure qualité, fichier plus gros. 18 : quasi sans perte visible ; 23 : défaut ; 28 : léger."));
            });
            row(ui, |ui| {
                sub_name(ui, tr("Préréglage"));
                theme::combo("exp_preset").selected_text(PRESETS[w.preset]).width(before_help(ui)).show_ui(ui, |ui| {
                    for (i, p) in PRESETS.iter().enumerate() {
                        ui.selectable_value(&mut w.preset, i, *p);
                    }
                });
                theme::help(ui, tr("Vitesse d'encodage : plus lent = fichier plus petit à qualité égale"));
            });
            row(ui, |ui| {
                sub_name(ui, tr("Chroma"));
                let names = [tr("4:2:0 (compatible partout)"), tr("4:4:4 (couleurs plus fines)")];
                let list = theme::combo("exp_chroma").selected_text(names[w.yuv444 as usize]).width(before_help(ui));
                list.show_ui(ui, |ui| {
                    ui.selectable_value(&mut w.yuv444, false, names[0]);
                    ui.selectable_value(&mut w.yuv444, true, names[1]);
                });
                theme::help(ui, tr("4:2:0 : couleur en demi-résolution, lu par tous les lecteurs.\n4:4:4 : couleur en pleine résolution, bords colorés plus nets, mais non lu par beaucoup de lecteurs (QuickTime, navigateurs, téléphones)."));
            });
        }
        1 => {
            theme::hint(ui, tr("ProRes 422 HQ, 10 bits, ~220 Mb/s en HD"));
        }
        _ => {
            theme::hint(ui, tr("ProRes 4444, 4:4:4 10 bits, ~330 Mb/s en HD"));
        }
    }
}

fn sound_setting(app: &App, w: &mut ExportWin, ui: &mut Ui) {
    let tr = crate::i18n::tr;
    let clip = |k: usize| if k == 0 { app.a.as_ref() } else { app.b.as_ref() };
    let movie = |k: usize| clip(k).and_then(|c| c.shared.movie.as_ref());
    let has = |k: usize| movie(k).is_some_and(|m| m.audio.is_some());
    let mut ac = w.audio_clip(app).unwrap_or(0);
    row(ui, |ui| {
        if w.source == 2 && has(0) && has(1) {
            ui.check(&mut w.audio, tr("Exporter le son"));
            if w.audio {
                ui.add_space(6.0);
                theme::dim(ui, tr("Bande son de"));
                for k in 0..2 {
                    if theme::slot_toggle(ui, k, ac == k, 22.0).clicked() {
                        w.audio_from = Some(k);
                    }
                }
            }
        } else {
            let slot = theme::slot_name(ac);
            ui.check(&mut w.audio, crate::tf!("Exporter le son (piste de {slot})", "Export sound (track of {slot})"));
        }
    });
    if !w.audio {
        return;
    }
    ac = w.audio_clip(app).unwrap_or(ac);
    let src_codec = movie(ac).and_then(|m| m.audio.as_ref()).map(|a| a.codec.clone()).unwrap_or_default();
    let codecs = audio_codecs(w.format);
    let can_copy = copy_ok(w.format, &src_codec);
    w.acodec = w.acodec.min(codecs.len() - 1);
    if w.acodec == 0 && !can_copy {
        w.acodec = 1;
    }
    row(ui, |ui| {
        let rate = codecs[w.acodec].2;
        let width = ui.available_width() - if rate { 110.0 } else { 0.0 };
        theme::combo("exp_acodec").selected_text(codecs[w.acodec].0).width(width).show_ui(ui, |ui| {
            for (i, c) in codecs.iter().enumerate() {
                let ok = i > 0 || can_copy;
                ui.add_enabled_ui(ok, |ui| ui.selectable_value(&mut w.acodec, i, c.0));
            }
        });
        if rate {
            theme::combo("exp_abr").selected_text(format!("{} kb/s", w.abitrate)).width(100.0).show_ui(ui, |ui| {
                for b in [128u32, 192, 256, 320] {
                    ui.selectable_value(&mut w.abitrate, b, format!("{b} kb/s"));
                }
            });
        }
    });
    if w.acodec == 0 {
        theme::hint(ui, crate::tf!("Piste {} recopiée telle quelle", "Track {} copied as is", src_codec));
    } else if !can_copy {
        let text = crate::tf!(
            "Le son source ({}) ne peut pas être recopié dans ce format : il est réencodé.",
            "The source sound ({}) cannot be copied into this format: it is re-encoded.",
            src_codec
        );
        theme::hint(ui, text);
    }
    if let Some(m) = movie(ac).filter(|m| (m.fps - w.fps).abs() > 0.01) {
        let text = crate::tf!(
            "cadence ≠ celle du film ({:.3} fps) : le son ne sera pas synchrone",
            "rate ≠ the movie's ({:.3} fps): the sound will drift",
            m.fps
        );
        status(ui, "warning", theme::WARN, &text);
    }
}

/// Preview of the chosen frame, rendered like the export (mode, annotations, label).
fn preview(app: &mut App, w: &mut ExportWin, ui: &mut egui::Ui, pw: f32, ph: f32) {
    let (ow, oh) = w.out_size(app);
    let (rect, _) = ui.allocate_exact_size(vec2(pw, ph), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, Color32::from_gray(0x0a));
    // everything the picture depends on: the media, then the view (mode, split line, overlay, colors…) and the window
    let slot = |c: Option<&crate::app::ClipState>| {
        let ptrs =
            |c: &crate::app::ClipState| (c.bake.as_ref().map(Arc::as_ptr), c.crypto_look.as_ref().map(Arc::as_ptr));
        c.map(|c| (c.shared.uid, c.layer.clone(), ptrs(c)))
    };
    let src = format!("{:?}|{:?}|{}|{}", slot(app.a.as_ref()), slot(app.b.as_ref()), app.b_offset(), w.preview_f);
    let snap = w.snap(app);
    let mut view = snap.clone();
    if view.mode != Mode::Wipe {
        (view.wipe_pos, view.wipe_angle) = (None, 0.0);
    }
    let zoom = (pw.max(ph * ow as f32 / oh.max(1) as f32) / 160.0) as u32;
    let key = format!("{src}|{view:?}|{}|{}|{ow}x{oh}|{zoom}", w.burn_annot, w.burn_frame);
    if key != w.preview_key && w.preview_at.elapsed().as_millis() > 90 {
        w.preview_key = key;
        w.preview_at = std::time::Instant::now();
        // small preview, same proportions as the output
        let fit = (pw / ow as f32).min(ph / oh as f32);
        let tw = ((ow as f32 * fit * 1.25) as u32).clamp(64, ow.max(64));
        let th = ((tw as f32 * oh as f32 / ow as f32).round() as u32).max(16);
        let [fa, fb] = match &w.preview_src {
            Some((k, frames)) if *k == src => frames.clone(),
            _ => <[_; 2]>::from(app.frames_at(w.preview_f)),
        };
        w.preview_src = (fa.is_some() && (fb.is_some() || app.b.is_none())).then(|| (src, [fa.clone(), fb.clone()]));
        let shapes = if w.burn_annot {
            app.notes_path().map(|p| app.store.notes(&p).shapes(w.preview_f)).unwrap_or_default()
        } else {
            vec![]
        };
        let labels = w.burn_frame.then(|| app.frame_labels(w.preview_f));
        // on the interface thread: a few samples per pixel are enough
        if let Some((iw, ih, img)) =
            compose::<u8>(&snap, [fa.as_deref(), fb.as_deref()], (tw, th), 2.0, &shapes, labels.as_ref())
        {
            let ci = egui::ColorImage::from_rgba_unmultiplied([iw as usize, ih as usize], &img);
            set_preview(w, ui, ci);
        } else {
            w.preview = None;
        }
    } else if key != w.preview_key {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    draw_preview(w, ui, rect);
}

fn set_preview(w: &mut ExportWin, ui: &Ui, ci: egui::ColorImage) {
    match &mut w.preview {
        Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
        None => w.preview = Some(ui.ctx().load_texture("export_preview", ci, egui::TextureOptions::LINEAR)),
    }
}

/// The preview in the middle of its place.
fn draw_preview(w: &ExportWin, ui: &Ui, rect: Rect) {
    if let Some(t) = &w.preview {
        let s = t.resolution_vec2();
        let k = (rect.width() / s.x).min(rect.height() / s.y);
        let r = Rect::from_center_size(rect.center(), s * k);
        ui.painter().image(t.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        // edge of the exported image: the background around it isn't part of it
        ui.painter().rect_stroke(
            r.expand(1.0),
            0.0,
            Stroke::new(1.0, Color32::from_gray(70)),
            egui::StrokeKind::Outside,
        );
    } else {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            crate::i18n::tr("Aperçu indisponible"),
            FontId::proportional(14.0),
            Color32::from_gray(140),
        );
    }
}

/// Annotations and label burned into a rendered image.
fn burn<T: Depth>(
    snap: &Snap,
    w: u32,
    h: u32,
    mut px: Vec<T>,
    shapes: &[Shape],
    labels: Option<&(String, String)>,
) -> Vec<T> {
    if shapes.is_empty() && labels.is_none() {
        return px;
    }
    let font = crate::render::font_pub();
    draw_over(w, h, &mut px, |pix| {
        if !shapes.is_empty() {
            draw_annotations(pix, shapes, &snap.shape_maps(w, h), None, font);
        }
        if let (Some((big, small)), Some(f)) = (labels, font) {
            draw_frame_info(pix, f, big, small);
        }
    });
    px
}

/// Draws over a rendered image, whatever its depth.
fn draw_over<T: Depth>(w: u32, h: u32, px: &mut [T], draw: impl FnOnce(&mut tiny_skia::Pixmap)) {
    // drawn in 8 bits
    let plain: Vec<u8> = px.par_iter().map(|v| v.to8()).collect();
    let Some(mut pix) = tiny_skia::Pixmap::from_vec(plain, tiny_skia::IntSize::from_wh(w, h).unwrap()) else {
        return;
    };
    draw(&mut pix);
    // only the pixels drawn on change: the others keep their precision
    px.par_iter_mut().zip(pix.data()).for_each(|(v, drawn)| {
        if v.to8() != *drawn {
            *v = T::from8(*drawn);
        }
    });
}

/// Mini-timeline: start and end handles to drag, click to pick the preview frame.
fn range_bar(app: &App, w: &mut ExportWin, ui: &mut egui::Ui, width: f32) {
    let (first, last) = app.pos_range();
    let last = last.max(first);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 28.0), Sense::click_and_drag());
    let p = ui.painter();
    // room for the handles at both ends
    let bar = rect.shrink2(vec2(4.0, 0.0));
    let n = (last - first).max(1) as f32;
    let x_of = |f: i64| bar.left() + (f - first) as f32 / n * bar.width();
    let f_of = |x: f32| (first as f32 + ((x - bar.left()) / bar.width()).clamp(0.0, 1.0) * n).round() as i64;
    p.rect_filled(rect, 0.0, theme::FIELD);
    let (xi, xo) = (x_of(w.r_in), x_of(w.r_out));
    p.rect_filled(Rect::from_min_max(pos2(xi, bar.top()), pos2(xo, bar.bottom())), 0.0, Color32::from_gray(0x6a));
    // cuts of the edit
    if w.edit.is_some() {
        for c in app.asm.edit.cuts(None).into_iter().filter(|c| *c > first && *c <= last) {
            p.vline(x_of(c), rect.bottom() - 7.0..=rect.bottom(), Stroke::new(1.0, theme::TX2));
        }
    }
    // handles, outside the range they hold
    for h in [Rect::from_x_y_ranges(xi - 4.0..=xi, bar.y_range()), Rect::from_x_y_ranges(xo..=xo + 4.0, bar.y_range())]
    {
        p.rect_filled(h, 0.0, theme::TX);
    }
    // preview frame
    let xp = x_of(w.preview_f);
    p.vline(xp, rect.top() - 3.0..=rect.bottom() + 3.0, Stroke::new(2.0, Color32::WHITE));
    if resp.drag_started() || resp.clicked() {
        if let Some(pos) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos()) {
            let (di, do_) = ((pos.x - x_of(w.r_in)).abs(), (pos.x - x_of(w.r_out)).abs());
            w.drag = if di < 9.0 && di <= do_ {
                1
            } else if do_ < 9.0 {
                2
            } else {
                3
            };
        }
    }
    if let Some(pos) = resp.interact_pointer_pos().filter(|_| resp.dragged() || resp.clicked()) {
        let f = f_of(pos.x);
        match w.drag {
            1 => {
                w.r_in = f.min(w.r_out);
                w.preview_f = w.r_in;
            }
            2 => {
                w.r_out = f.max(w.r_in);
                w.preview_f = w.r_out;
            }
            _ => w.preview_f = f,
        }
    }
    if resp.drag_stopped() {
        w.drag = 0;
    }
    let cnt = w.r_out - w.r_in + 1;
    let text = crate::tf!(
        "{} à {} · {cnt} images · {:.1} s",
        "{} to {} · {cnt} frames · {:.1} s",
        w.r_in,
        w.r_out,
        cnt as f64 / w.fps.max(1.0)
    );
    ui.horizontal(|ui| {
        theme::dim(ui, text);
        crate::ui::right(ui, |ui| theme::hint(ui, crate::tf!("aperçu : {}", "preview: {}", w.preview_f)));
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if theme::icon_text(ui, "arrow-line-left", crate::i18n::tr("Début ici")).clicked() {
            w.r_in = w.preview_f.min(w.r_out);
        }
        if theme::icon_text(ui, "arrow-line-right", crate::i18n::tr("Fin ici")).clicked() {
            w.r_out = w.preview_f.max(w.r_in);
        }
        let all = if w.edit.is_some() { "Tout le montage" } else { "Tout le média" };
        if theme::icon_text(ui, "", crate::i18n::tr(all)).clicked() {
            w.r_in = first;
            w.r_out = last;
        }
        if app.points() != (None, None) {
            let button = theme::icon_text(ui, "", "In / Out");
            if button.tip(crate::i18n::tr("In / Out du lecteur")).clicked() {
                w.r_in = app.lo();
                w.r_out = app.hi();
            }
        }
    });
}

fn pick_out(app: &mut App, w: &mut ExportWin) {
    #[cfg(windows)]
    {
        let cur = PathBuf::from(&w.out);
        let mut d =
            rfd::FileDialog::new().set_title(crate::i18n::tr("Fichier vidéo à créer")).add_filter(w.ext(), &[w.ext()]);
        if let Some(dir) = cur.parent().filter(|d| d.is_dir()) {
            d = d.set_directory(dir);
        }
        if let Some(n) = cur.file_name() {
            d = d.set_file_name(n.to_string_lossy());
        }
        if let Some(p) = d.save_file() {
            w.out = p.to_string_lossy().to_string();
        }
    }
    let _ = (app, w);
}

// ====================================================================== encoding

/// Reading a clip's images during export.
// a single instance per export: the variant size doesn't matter
#[allow(clippy::large_enum_variant)]
enum Feed {
    Images {
        seq: Arc<Sequence>,
        shared: Arc<ClipShared>,
        layer: Option<String>,
        off: i64,
    },
    Movie {
        shared: Arc<ClipShared>,
        off: i64,
        rx: Receiver<(usize, readers::Pixels)>,
        info: MovieInfo,
        last: Option<(usize, Arc<Frame>)>,
        ended: bool,
    },
}

impl Feed {
    fn new(c: &crate::app::ClipState, off: i64, first: i64, last: i64) -> Feed {
        if c.seq.kind != SeqKind::Movie {
            return Feed::Images { seq: c.seq.clone(), shared: c.shared.clone(), layer: c.layer.clone(), off };
        }
        let info = c.shared.movie.clone().unwrap_or_default();
        // the movie is decoded only once, in order, by a dedicated thread
        let lo = (c.shared.map(first + off) - 1).max(0) as usize;
        let hi = (c.shared.map(last + off) - 1).max(0) as usize;
        let (tx, rx) = sync_channel(12);
        let path = c.seq.movie_path.clone();
        let inf = info.clone();
        std::thread::spawn(move || {
            let _ = crate::movie::decode(&path, &inf, |i, px| {
                if i < lo {
                    return true;
                }
                if i > hi {
                    return false;
                }
                tx.send((i, px)).is_ok()
            });
        });
        Feed::Movie { shared: c.shared.clone(), off, rx, info, last: None, ended: false }
    }

    /// Starts reading frame `f` (frames requested in order): a movie is already being decoded, an image is read by `pool`.
    fn request(&mut self, f: i64, job: &Job, pool: &rayon::ThreadPool) -> Coming {
        if matches!(self, Feed::Movie { .. }) {
            let got = self.next(f);
            if self.lost(f, got.is_some()) {
                job.lost("", f);
            }
            return Coming::Here(got);
        }
        let expected = self.lost(f, false);
        let (tx, rx) = sync_channel(1);
        if let Feed::Images { seq, shared, layer, off } = self {
            if let Some(path) = seq.frames.get(&shared.map(f + *off)).cloned() {
                let layer = layer.clone();
                pool.spawn(move || {
                    let _ = tx.send(readers::read_image(&path, layer.as_deref(), false).ok().map(Arc::new));
                });
            }
        }
        Coming::Reading(rx, expected)
    }

    /// After reading frame `f` (`got`: an image came): should it have had one of its own? A frame outside the media
    /// (B shorter than A) is black on purpose.
    fn lost(&self, f: i64, got: bool) -> bool {
        match self {
            Feed::Images { seq, shared, off, .. } => !got && (seq.first()..=seq.last()).contains(&shared.map(f + *off)),
            Feed::Movie { shared, off, last, .. } => {
                let ff = shared.map(f + *off);
                (shared.first()..=shared.last()).contains(&ff) && last.as_ref().is_none_or(|l| (l.0 as i64) < ff - 1)
            }
        }
    }

    /// Image of a movie for the player's frame `f`.
    fn next(&mut self, f: i64) -> Option<Arc<Frame>> {
        match self {
            Feed::Images { .. } => None,
            Feed::Movie { shared, off, rx, info, last, ended } => {
                let ff = shared.map(f + *off);
                if ff < shared.first() || ff > shared.last() {
                    return None;
                }
                let want = (ff - 1) as usize;
                loop {
                    if let Some((i, fr)) = last {
                        if *i >= want {
                            return Some(fr.clone());
                        }
                    }
                    if *ended {
                        return last.as_ref().map(|l| l.1.clone());
                    }
                    match rx.recv() {
                        Ok((i, px)) => {
                            *last = Some((
                                i,
                                Arc::new(Frame {
                                    w: info.width,
                                    h: info.height,
                                    pixels: px,
                                    alpha_varies: false,
                                    baked: false,
                                }),
                            ))
                        }
                        Err(_) => *ended = true,
                    }
                }
            }
        }
    }
}

fn start(app: &mut App, w: &mut ExportWin) {
    w.msg.clear();
    if w.out.trim().is_empty() {
        w.msg = crate::i18n::tr("Choisissez le fichier de sortie.").into();
        return;
    }
    if w.edit.is_some() && app.asm.is_loading() {
        w.msg =
            crate::i18n::tr("Des médias du montage sont encore en cours de lecture. Réessayez dans un instant.").into();
        return;
    }
    w.out = with_video_ext(w.out.trim(), w.ext());
    let out = PathBuf::from(&w.out);
    if let Some(d) = out.parent() {
        if !d.as_os_str().is_empty() && !d.is_dir() {
            w.msg = crate::tf!("Dossier introuvable : {}", "Folder not found: {}", d.display());
            return;
        }
        app.settings.set("export/dir", d.to_string_lossy().to_string());
        w.dir = default_dir(app);
    }
    for (k, v) in [
        ("export/format", w.format as i64),
        ("export/crf", w.crf as i64),
        ("export/preset", w.preset as i64),
        ("export/size_mode", w.size_mode as i64),
    ] {
        app.settings.set(k, v);
    }
    app.settings.set("export/burn_annot", w.burn_annot);
    app.settings.set("export/crop_mode", w.crop_mode as i64);
    app.settings.set("export/burn_frame", w.burn_frame);
    app.settings.save();
    let (ow, oh) = w.out_size(app);
    let off_b = app.b_offset();
    let total = (w.r_in..=w.r_out).count();
    let source = if w.edit.is_some() { edit::source(app, w) } else { compared(app, w) };
    // ---- ffmpeg command line
    // ProRes keeps 10 bits: 8-bit images would show steps in dark gradients
    let deep = w.format != 0;
    let pix_fmt = if deep { "rgba64le" } else { "rgba" };
    let mut args: Vec<String> =
        ["-y", "-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", pix_fmt, "-s"]
            .map(String::from)
            .to_vec();
    args.push(format!("{ow}x{oh}"));
    args.extend(["-framerate".into(), rate_arg(w.fps), "-i".into(), "-".into()]);
    let dur = total as f64 / w.fps.max(1.0);
    let mut audio = false;
    if w.audio {
        if let Some(ac) = w.audio_clip(app) {
            let c = if ac == 0 { app.a.as_ref().unwrap() } else { app.b.as_ref().unwrap() };
            if let Some(m) = &c.shared.movie {
                let off = if ac == 0 { 0 } else { off_b };
                let start_s = ((c.shared.map(w.r_in + off) - 1).max(0) as f64) / m.fps.max(1.0);
                args.extend([
                    "-ss".into(),
                    format!("{start_s:.4}"),
                    "-i".into(),
                    c.seq.movie_path.to_string_lossy().to_string(),
                ]);
                audio = true;
            }
        }
    }
    args.extend(["-map".into(), "0:v:0".into()]);
    if audio {
        args.extend(["-map".into(), "1:a:0".into()]);
    }
    let matrix = "scale=out_color_matrix=bt709:out_range=tv";
    match w.format {
        0 => {
            let pf = if w.yuv444 { "yuv444p" } else { "yuv420p" };
            args.extend([
                "-vf".into(),
                format!("{matrix},format={pf}"),
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                PRESETS[w.preset].into(),
                "-crf".into(),
                w.crf.to_string(),
                "-movflags".into(),
                "+faststart".into(),
            ]);
        }
        1 => args.extend([
            "-vf".into(),
            format!("{matrix},format=yuv422p10le"),
            "-c:v".into(),
            "prores_ks".into(),
            "-profile:v".into(),
            "3".into(),
            "-vendor".into(),
            "apl0".into(),
        ]),
        _ => args.extend([
            "-vf".into(),
            format!("{matrix},format=yuv444p10le"),
            "-c:v".into(),
            "prores_ks".into(),
            "-profile:v".into(),
            "4".into(),
            "-vendor".into(),
            "apl0".into(),
        ]),
    }
    args.extend(
        ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"]
            .map(String::from),
    );
    if audio {
        let codecs = audio_codecs(w.format);
        let (_, codec, br) = codecs[w.acodec.min(codecs.len() - 1)];
        args.extend(["-c:a".into(), codec.into()]);
        if br {
            args.extend(["-b:a".into(), format!("{}k", w.abitrate)]);
        }
    }
    args.extend(["-t".into(), format!("{dur:.4}")]);
    let job = Arc::new(Job::new(total, out));
    args.push(job.part().to_string_lossy().to_string());
    log::info!("export vidéo : ffmpeg {}", args.join(" "));
    w.job = Some(job.clone());
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        let r = match (source, deep) {
            (Source::Compared(c), true) => c.export::<u16>(&job, (ow, oh), args),
            (Source::Compared(c), false) => c.export::<u8>(&job, (ow, oh), args),
            (Source::Edit(plan), true) => edit::export::<u16>(&plan, &job, (ow, oh), args),
            (Source::Edit(plan), false) => edit::export::<u8>(&plan, &job, (ow, oh), args),
        };
        if let Err(e) = job.conclude(r) {
            *job.error.lock().unwrap() = Some(e);
        }
        job.finished.store(true, Ordering::SeqCst);
        ctx.request_repaint();
    });
}

/// What an export renders, as it is when it starts.
enum Source {
    Compared(Box<Compared>),
    Edit(Box<Plan>),
}

/// The media of Compare: A, B or both.
struct Compared {
    snap: Snap,
    /// frames of the player, in order
    frames: Vec<i64>,
    feeds: [Option<Feed>; 2],
    shapes: HashMap<i64, Vec<Shape>>,
    labels: HashMap<i64, (String, String)>,
}

fn compared(app: &mut App, w: &ExportWin) -> Source {
    let frames: Vec<i64> = (w.r_in..=w.r_out).collect();
    let mode = w.mode();
    let use_a = mode != Mode::B;
    let use_b = mode != Mode::A && app.b.is_some();
    let off_b = app.b_offset();
    let feeds: [Option<Feed>; 2] = [
        app.a.as_ref().filter(|_| use_a).map(|c| Feed::new(c, 0, w.r_in, w.r_out)),
        app.b.as_ref().filter(|_| use_b).map(|c| Feed::new(c, off_b, w.r_in, w.r_out)),
    ];
    let shapes = if w.burn_annot {
        app.notes_path().map(|p| app.store.notes(&p).shapes_by_frame()).unwrap_or_default()
    } else {
        HashMap::new()
    };
    let labels =
        if w.burn_frame { frames.iter().map(|f| (*f, app.frame_labels(*f))).collect() } else { HashMap::new() };
    Source::Compared(Box::new(Compared { snap: w.snap(app), frames, feeds, shapes, labels }))
}

impl Compared {
    fn export<T: Depth>(self, job: &Job, size: (u32, u32), args: Vec<String>) -> Result<(), String> {
        let Compared { snap, frames, mut feeds, shapes, labels } = self;
        let px = (snap.base.0 * snap.base.1) as usize;
        let slots = feeds.iter().flatten().count();
        encode(
            job,
            size,
            |threads| read_ahead(px, slots, threads),
            args,
            |i, pool| {
                feeds.each_mut().map(|feed| match feed {
                    Some(feed) => feed.request(frames[i], job, pool),
                    None => Coming::Here(None),
                })
            },
            |i, got: [Coming; 2], pool| {
                let f = frames[i];
                let [fa, fb] = got.map(|c| c.wait(job, f));
                let sh = shapes.get(&f).map(|v| v.as_slice()).unwrap_or(&[]);
                pool.install(|| {
                    compose::<T>(&snap, [fa.as_deref(), fb.as_deref()], size, FULL, sh, labels.get(&f)).map(|r| r.2)
                })
            },
        )
    }
}

/// Exports the media in A (or the edit) without the window, until the file is written (benchmarks, tests). The frames that
/// couldn't be read.
pub fn export_now(app: &mut App, format: u8, range: (i64, i64), out: &std::path::Path) -> Result<String, String> {
    let mut w = ExportWin::open(app);
    w.format = format;
    (w.r_in, w.r_out) = range;
    w.out = out.to_string_lossy().to_string();
    run(app, w)
}

/// Exports with these settings, until the file is written.
fn run(app: &mut App, mut w: ExportWin) -> Result<String, String> {
    start(app, &mut w);
    let job = w.job.clone().ok_or(w.msg)?;
    while !job.finished.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let bad = job.bad_text();
    let error = job.error.lock().unwrap().clone();
    error.map_or(Ok(bad), Err)
}

/// Image of a slot, on its way.
enum Coming {
    Here(Option<Arc<Frame>>),
    /// being read (nothing comes if it can't be); `true`: the media should have it
    Reading(Receiver<Option<Arc<Frame>>>, bool),
}

impl Coming {
    fn wait(self, job: &Job, f: i64) -> Option<Arc<Frame>> {
        match self {
            Coming::Here(x) => x,
            Coming::Reading(rx, expected) => {
                let x = rx.recv().ok().flatten();
                if x.is_none() && expected {
                    job.lost("", f);
                }
                x
            }
        }
    }
}

/// Images read ahead of the rendering: enough to keep every core busy, within about 512 MB (`px`: pixels of an image).
fn read_ahead(px: usize, slots: usize, threads: usize) -> usize {
    (512_000_000 / (px * 8 * slots).max(1)).clamp(2, 16).min(threads + 2)
}

/// Reads, renders and sends the images to ffmpeg, three steps that run at the same time: each waits for the next one
/// when it is a few images ahead (`ahead`, from the number of threads). `read` starts reading the image `i` of the
/// movie, in order, and `render` waits for it and renders it (None: black).
fn encode<T: Depth, R: Send>(
    job: &Job,
    (ow, oh): (u32, u32),
    ahead: impl Fn(usize) -> usize,
    args: Vec<String>,
    mut read: impl FnMut(usize, &rayon::ThreadPool) -> R + Send,
    mut render: impl FnMut(usize, R, &rayon::ThreadPool) -> Option<Vec<T>>,
) -> Result<(), String> {
    use std::process::Stdio;
    // its own threads: the player keeps the shared ones
    let pool = rayon::ThreadPoolBuilder::new()
        .thread_name(|i| format!("export-{i}"))
        // a reader that panics: its image never comes
        .panic_handler(|_| ())
        .build()
        .map_err(|e| crate::tf!("Échec de l'encodage : {}", "Encoding failed: {}", e))?;
    let mut child = crate::movie::command_pub("ffmpeg")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| crate::tf!("ffmpeg introuvable : {e}", "ffmpeg not found: {e}"))?;
    let mut stdin = child.stdin.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let err_text = Arc::new(Mutex::new(String::new()));
    let et = err_text.clone();
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut stderr, &mut s);
        *et.lock().unwrap() = s;
    });
    let ahead = ahead(pool.current_num_threads());
    let broken = std::thread::scope(|s| {
        let (send, images) = sync_channel::<R>(ahead);
        let (done, rendered) = sync_channel::<Vec<T>>(2);
        let pool = &pool;
        s.spawn(move || {
            for i in 0..job.total {
                let got = read(i, pool);
                if job.cancelled() || send.send(got).is_err() {
                    break;
                }
            }
        });
        let writer = s.spawn(move || {
            for px in rendered {
                if job.cancelled() {
                    break;
                }
                if let Err(e) = stdin.write_all(bytemuck::cast_slice(&px)) {
                    return Some(e.to_string());
                }
                job.done.fetch_add(1, Ordering::SeqCst);
            }
            // closes ffmpeg's input: the movie is complete
            None
        });
        for (i, got) in images.into_iter().enumerate() {
            if job.cancelled() {
                break;
            }
            let img = render(i, got, pool);
            let px = match img {
                Some(px) if px.len() == (ow * oh * 4) as usize => px,
                _ => [T::zeroed(), T::zeroed(), T::zeroed(), T::WHITE].repeat((ow * oh) as usize),
            };
            if done.send(px).is_err() {
                break;
            }
        }
        drop(done);
        writer.join().unwrap_or(None)
    });
    if job.cancel.load(Ordering::SeqCst) {
        let _ = child.kill();
        let _ = child.wait();
        let _ = err_thread.join();
        return Err(crate::i18n::tr("Export annulé.").into());
    }
    let st = child.wait().map_err(|e| e.to_string())?;
    let _ = err_thread.join();
    if !st.success() || broken.is_some() {
        let e = err_text
            .lock()
            .unwrap()
            .trim()
            .lines()
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        return Err(crate::tf!(
            "Échec de l'encodage : {}",
            "Encoding failed: {}",
            if e.is_empty() { broken.unwrap_or_default() } else { e }
        ));
    }
    Ok(())
}

/// Frame rate for ffmpeg: exact NTSC fractions (23.976 -> 24000/1001…).
fn rate_arg(fps: f64) -> String {
    for n in [24.0, 30.0, 60.0] {
        let ntsc = n * 1000.0 / 1001.0;
        if (fps - ntsc).abs() < 0.005 {
            return format!("{}/1001", (n * 1000.0) as u32);
        }
    }
    format!("{fps}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perf::headless::Headless;
    use std::time::Duration;

    /// Four small images 1001 to 1004 in a new folder, opened in A.
    fn opened(tag: &str) -> (Headless, PathBuf) {
        let d = std::env::temp_dir().join(format!("checkmate_export_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for f in 1001..=1004 {
            image::RgbImage::from_pixel(64, 36, image::Rgb([200, 100, 50])).save(d.join(format!("p.{f}.png"))).unwrap();
        }
        let mut h = Headless::new(None);
        h.app.open_file(d.join("p.1001.png"));
        assert!(h.until(Duration::from_secs(20), Headless::a_ready));
        (h, d)
    }

    /// A failed export leaves the file of a former one alone, and nothing else in the folder.
    #[test]
    fn failed_export_keeps_the_former_file() {
        let d = std::env::temp_dir().join(format!("checkmate_export_keep_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let job = Job::new(1, d.join("final.v002.mp4"));
        assert_eq!(job.part(), d.join("final.v002.part.mp4"));
        std::fs::write(&job.out, "former").unwrap();
        std::fs::write(job.part(), "half").unwrap();
        assert!(job.conclude(Err("no".into())).is_err());
        assert!(!job.part().exists());
        assert_eq!(std::fs::read_to_string(&job.out).unwrap(), "former");
        std::fs::write(job.part(), "whole").unwrap();
        assert!(job.conclude(Ok(())).is_ok());
        assert!(!job.part().exists());
        assert_eq!(std::fs::read_to_string(&job.out).unwrap(), "whole");
        // the former file can't be replaced (here, a folder): the finished one stays under its temporary name
        std::fs::remove_file(&job.out).unwrap();
        std::fs::create_dir(&job.out).unwrap();
        std::fs::write(job.part(), "whole").unwrap();
        assert!(job.conclude(Ok(())).unwrap_err().contains(".part.mp4"));
        assert!(job.part().exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A frame that can't be read is black in the movie, and said so. Needs ffmpeg.
    #[test]
    fn unreadable_frames_are_reported() {
        if crate::movie::tool("ffmpeg").is_none() {
            return;
        }
        let (mut h, d) = opened("bad");
        let out = d.join("out.mp4");
        assert_eq!(export_now(&mut h.app, 0, (1001, 1004), &out), Ok(String::new()));
        assert!(out.exists());
        std::fs::remove_file(d.join("p.1003.png")).unwrap();
        assert_eq!(export_now(&mut h.app, 0, (1001, 1004), &out), Ok("1003".to_string()));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ProRes from an EXR: more levels than 8 bits hold, in order, and annotations only change what they cover.
    #[test]
    fn prores_keeps_the_precision_of_an_exr() {
        if crate::movie::tool("ffmpeg").is_none() {
            return;
        }
        use rusty_exr::{encode, Compression, EncodeOptions, Image, Samples};
        let d = std::env::temp_dir().join(format!("checkmate_export_deep_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (w, h) = (1024u32, 64u32);
        for f in 1..=20u32 {
            // a dark ramp, each frame a little brighter
            let at = |x: u32| half::f16::from_f32(0.002 * f as f32 + 0.05 * x as f32 / w as f32).to_bits();
            let ramp: Vec<u16> = (0..h).flat_map(|_| (0..w).map(at)).collect();
            let img =
                ["R", "G", "B"].iter().fold(Image::new(w, h), |i, c| i.with_channel(*c, Samples::F16(ramp.clone())));
            let bytes = encode(&img, &EncodeOptions::new(Compression::Zip)).unwrap();
            std::fs::write(d.join(format!("r.{f:04}.exr")), bytes).unwrap();
        }
        let mut hl = Headless::new(None);
        hl.app.open_file(d.join("r.0001.exr"));
        assert!(hl.until(Duration::from_secs(20), Headless::a_ready));
        let out = d.join("out.mov");
        assert_eq!(export_now(&mut hl.app, 1, (1, 20), &out), Ok(String::new()));
        let luma = std::process::Command::new(crate::movie::tool("ffmpeg").unwrap())
            .args(["-v", "error", "-i"])
            .arg(&out)
            .args(["-f", "rawvideo", "-pix_fmt", "gray16le", "-"])
            .output()
            .unwrap()
            .stdout;
        let frame = (w * h * 2) as usize;
        assert_eq!(luma.len(), frame * 20);
        let row = |f: usize| -> Vec<u16> {
            let at = f * frame + (h / 2 * w * 2) as usize;
            luma[at..at + w as usize * 2].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]]) >> 6).collect()
        };
        let levels = row(0).into_iter().collect::<std::collections::BTreeSet<_>>().len();
        // 8 bits: about 60 levels in this range
        assert!(levels > 120, "{levels} levels");
        // the images follow each other in order
        let means: Vec<f64> = (0..20).map(|f| row(f).iter().map(|v| *v as f64).sum::<f64>() / w as f64).collect();
        assert!(means.windows(2).all(|m| m[1] > m[0]), "{means:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Drawings on a 16-bit image: only the pixels they cover change.
    #[test]
    fn annotations_leave_the_other_pixels_alone() {
        let (w, h) = (64u32, 32u32);
        let px: Vec<u16> = (0..w * h * 4).map(|i| if i % 4 == 3 { u16::MAX } else { (i * 5) as u16 }).collect();
        let shape = Shape {
            kind: "rect".into(),
            pts: vec![[8.0, 8.0], [24.0, 24.0]],
            color: "#ff0000".into(),
            width: 2.0,
            text: None,
            size: None,
            side: 0,
        };
        let (hl, d) = opened("burn");
        let mut snap = hl.app.snap(Mode::A);
        snap.base = (w as f32, h as f32);
        let out = burn(&snap, w, h, px.clone(), &[shape], None);
        let at = |v: &[u16], x: u32, y: u32| v[((y * w + x) * 4) as usize..][..4].to_vec();
        assert_eq!(at(&out, 8, 16)[0], u16::MAX, "on the line");
        for (x, y) in [(0, 0), (16, 16), (40, 5), (63, 31)] {
            assert_eq!(at(&out, x, y), at(&px, x, y));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn images_read_ahead_fit_in_memory() {
        assert_eq!(read_ahead(1920 * 1080, 1, 4), 6);
        assert_eq!(read_ahead(1920 * 1080, 1, 32), 16);
        assert_eq!(read_ahead(3840 * 2160, 1, 32), 7);
        assert_eq!(read_ahead(3840 * 2160, 2, 32), 3);
        assert_eq!(read_ahead(16384 * 8192, 2, 32), 2);
        assert_eq!(read_ahead(0, 1, 1), 3);
    }

    #[test]
    fn output_extension_follows_the_format() {
        assert_eq!(with_video_ext("/r/a.mp4", "mp4"), "/r/a.mp4");
        assert_eq!(with_video_ext("/r/a.MP4", "mp4"), "/r/a.MP4");
        assert_eq!(with_video_ext("/r/a.mp4", "mov"), "/r/a.mov");
        assert_eq!(with_video_ext("/r/a", "mp4"), "/r/a.mp4");
        assert_eq!(with_video_ext("/r/a.", "mp4"), "/r/a.mp4");
        assert_eq!(with_video_ext("/r/shot.v002", "mp4"), "/r/shot.v002.mp4");
    }
}
