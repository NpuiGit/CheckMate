//! Video export: settings window (source, size, frame rate, format, range, sound) with preview,
//! then ffmpeg encoding in the background (MP4 H.264, ProRes 422 HQ, ProRes 4444).

use crate::annotations::Shape;
use crate::app::{App, Mode};
use crate::cache::ClipShared;
use crate::movie::MovieInfo;
use crate::readers::{self, Frame};
use crate::render::{draw_annotations, draw_frame_info, Snap};
use crate::scanner::{SeqKind, Sequence};
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke};
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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

/// Black rows at the top and bottom of an RGBA image (`skip` columns ignored: side-by-side separator).
fn black_rows(w: u32, h: u32, px: &[u8], skip: Option<(u32, u32)>) -> (u32, u32) {
    let black = |y: u32| {
        (0..w).filter(|x| skip.map(|(a, b)| *x < a || *x > b).unwrap_or(true)).all(|x| {
            let j = ((y * w + x) * 4) as usize;
            px[j] <= 6 && px[j + 1] <= 6 && px[j + 2] <= 6
        })
    };
    let top = (0..h).take_while(|y| black(*y)).count() as u32;
    if top >= h {
        return (0, 0);
    }
    let bot = (0..h).rev().take_while(|y| black(*y)).count() as u32;
    (top, bot)
}

/// Final render of a frame: view, annotations, black bar crop, then frame number
/// (the label is placed after the crop to stay visible).
#[allow(clippy::too_many_arguments)]
fn compose(
    snap: &Snap,
    fa: Option<&Frame>,
    fb: Option<&Frame>,
    ow: u32,
    oh: u32,
    crop: Option<(f32, f32)>,
    shapes: &[Shape],
    labels: Option<&(String, String)>,
) -> Option<(u32, u32, Vec<u8>)> {
    let Some((t, b)) = crop else {
        let (w, h, px) = snap.render(fa, fb, ow, oh)?;
        return Some((w, h, burn(snap, w, h, px, shapes, labels)));
    };
    let keep = (1.0 - t - b).max(0.05);
    let full_h = ((oh as f32 / keep).round() as u32).max(oh);
    let (w, h, px) = snap.render(fa, fb, ow, full_h)?;
    let px = burn(snap, w, h, px, shapes, None);
    let top = ((h as f32 * t).round() as u32).min(h.saturating_sub(oh));
    let rows = oh.min(h - top);
    let px = px[(top * w * 4) as usize..((top + rows) * w * 4) as usize].to_vec();
    Some((w, rows, burn(snap, w, rows, px, &[], labels)))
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
    pub out: PathBuf,
}

pub struct ExportWin {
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
    /// remove black bars at top and bottom (height reduced)
    crop_bars: bool,
    /// detected bars (fraction of the height at top, at bottom) and the settings they were detected for
    bars: Option<(f32, f32)>,
    bars_key: String,
    acodec: usize,
    abitrate: u32,
    out: String,
    preview: Option<egui::TextureHandle>,
    preview_key: String,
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
            preview_f: app.play.frame.clamp(r_in, r_out),
            drag: 0,
            audio: true,
            audio_from: None,
            crop_bars: false,
            bars: None,
            bars_key: String::new(),
            acodec: 0,
            abitrate: 192,
            out: String::new(),
            preview: None,
            preview_key: String::new(),
            preview_at: std::time::Instant::now(),
            job: None,
            msg: String::new(),
        };
        let (nw, nh) = w.snap(app).native_size();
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
        self.crop_mode() == CROP_TO_RATIO && app.crop_burn(self.mode()).is_some()
    }

    fn ext(&self) -> &'static str {
        if self.format == 0 {
            "mp4"
        } else {
            "mov"
        }
    }

    fn default_out(&self, app: &App) -> PathBuf {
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
        default_dir(app).join(format!("{name}_{tag}.{}", self.ext()))
    }

    /// Active crop: (top fraction, bottom fraction).
    fn crop(&self) -> Option<(f32, f32)> {
        self.bars.filter(|b| self.crop_bars && self.crop_mode() != CROP_TO_RATIO && b.0 + b.1 > 0.0)
    }

    /// "Original" size: the player's, minus black bars if the box is ticked.
    fn base_size(&self, app: &App) -> (u32, u32) {
        let (nw, nh) = self.snap(app).native_size();
        match self.crop() {
            Some((t, b)) => (nw, (((nh as f32 * (1.0 - t - b)).round() as u32).max(16) / 2) * 2),
            None => (nw, nh),
        }
    }

    /// Looks for black bars (start, middle and end of the range, rendered small).
    fn detect_bars(&mut self, app: &App) {
        let key = format!("{}|{:?}|{}|{}", self.source, self.cmp, self.r_in, self.r_out);
        if key == self.bars_key {
            return;
        }
        self.bars_key = key;
        let snap = self.snap(app);
        let (nw, nh) = snap.native_size();
        let tw = nw.clamp(16, 1024);
        let th = ((nh as f32 * tw as f32 / nw.max(1) as f32).round() as u32).max(16);
        let skip = (snap.mode == Mode::Side).then(|| (tw / 2).saturating_sub(3)).map(|a| (a, a + 6));
        let (mut top, mut bot) = (u32::MAX, u32::MAX);
        for f in [self.r_in, (self.r_in + self.r_out) / 2, self.r_out] {
            let (fa, fb) = app.frames_at(f);
            if let Some((w, h, px)) = snap.render(fa.as_deref(), fb.as_deref(), tw, th) {
                let (t, b) = black_rows(w, h, &px, skip);
                top = top.min(t);
                bot = bot.min(b);
            }
        }
        self.bars = (top != u32::MAX).then(|| {
            // one row of margin so as not to bite into the image
            let t = top.saturating_sub(1) as f32 / th as f32;
            let b = bot.saturating_sub(1) as f32 / th as f32;
            (t, b)
        });
    }

    /// Output size (even, required by encoders).
    fn out_size(&self, app: &App) -> (u32, u32) {
        let (nw, nh) = self.base_size(app);
        let (w, h) = match self.size_mode {
            0 => (nw, nh),
            1 => (nw / 2, nh / 2),
            _ => (self.cw, self.ch),
        };
        (w.max(16).div_ceil(2) * 2, h.max(16).div_ceil(2) * 2)
    }

    /// Clip the sound is taken from: the source's, or the one chosen in the player for A + B.
    fn audio_clip(&self, app: &App) -> Option<usize> {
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
    let win = crate::ui::OsWindow::new(
        "export_window",
        crate::i18n::tr("Export vidéo"),
        vec2(960.0, 640.0),
        vec2(900.0, 560.0),
    );
    let open = win.show(ctx, |ui| body(app, &mut w, ui));
    let busy = w.job.as_ref().map(|j| !j.finished.load(Ordering::SeqCst)).unwrap_or(false);
    if open || busy {
        app.export_win = Some(w);
    }
}

fn label(ui: &mut egui::Ui, t: &str) {
    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.add_space(3.0);
        ui.add(egui::Label::new(t).extend());
    });
}

fn hint(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).color(Color32::from_gray(175)));
}

fn body(app: &mut App, w: &mut ExportWin, ui: &mut egui::Ui) {
    if app.a.is_none() {
        ui.label(crate::i18n::tr("Chargez d'abord une version."));
        return;
    }
    let busy = w.job.as_ref().map(|j| !j.finished.load(Ordering::SeqCst)).unwrap_or(false);
    let b_ok = app.b.is_some();
    if !b_ok && w.source != 0 {
        w.source = 0;
    }
    // the window is resizable: the preview takes all the room left by the settings
    let side = 440.0;
    let left = (ui.available_width() - side - 40.0).max(440.0);
    let ph = (ui.available_height() - 40.0 - 56.0 - 128.0).max(220.0);
    ui.add_enabled_ui(!busy, |ui| {
        ui.horizontal_top(|ui| {
            // ------------------------------------------------ preview + range
            ui.vertical(|ui| {
                ui.set_width(left);
                preview(app, w, ui, left, ph);
                ui.add_space(4.0);
                range_bar(app, w, ui, left);
            });
            ui.add_space(14.0);
            // ------------------------------------------------ settings
            ui.vertical(|ui| {
                ui.set_max_width(side);
                settings(app, w, ui, b_ok);
            });
        });
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Fichier :"));
            ui.add(egui::TextEdit::singleline(&mut w.out).desired_width(ui.available_width() - 60.0));
            if ui.button("…").on_hover_text(crate::i18n::tr("Choisir le fichier de sortie")).clicked() {
                pick_out(app, w);
            }
        });
    });
    // extension consistent with the format
    let ext = w.ext();
    let p = PathBuf::from(&w.out);
    if !w.out.is_empty() && p.extension().map(|e| e.to_string_lossy().to_lowercase()) != Some(ext.to_string()) {
        w.out = p.with_extension(ext).to_string_lossy().to_string();
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        if let Some(j) = w.job.clone() {
            let done = j.done.load(Ordering::SeqCst);
            let finished = j.finished.load(Ordering::SeqCst);
            if !finished {
                ui.add(
                    egui::ProgressBar::new(done as f32 / j.total.max(1) as f32)
                        .desired_width((ui.available_width() - 260.0).max(200.0))
                        .text(crate::tf!("{done} / {} images", "{done} / {} frames", j.total)),
                );
                if ui.button(crate::i18n::tr("Annuler")).clicked() {
                    j.cancel.store(true, Ordering::SeqCst);
                }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            match j.error.lock().unwrap().clone() {
                Some(e) => {
                    ui.colored_label(Color32::from_rgb(235, 90, 80), e);
                }
                None => {
                    let name = j.out.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    if ui.button(crate::i18n::tr("Ouvrir le dossier")).clicked() {
                        crate::ui::open_folder(&j.out);
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(crate::tf!("✔ Export terminé : {name}", "✔ Export done: {name}"))
                                .color(Color32::from_rgb(80, 200, 120)),
                        )
                        .truncate(),
                    )
                    .on_hover_text(j.out.display().to_string());
                }
            }
            ui.add_space(12.0);
        }
        if !w.msg.is_empty() {
            ui.colored_label(Color32::from_rgb(235, 90, 80), w.msg.clone());
        }
    });
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if ui
            .add_enabled(
                !busy,
                egui::Button::new(RichText::new(crate::i18n::tr("Exporter")).strong()).min_size(vec2(110.0, 28.0)),
            )
            .clicked()
        {
            start(app, w);
        }
    });
}

fn settings(app: &mut App, w: &mut ExportWin, ui: &mut egui::Ui, b_ok: bool) {
    egui::Grid::new("export_grid").num_columns(2).spacing([14.0, 14.0]).show(ui, |ui| {
        // source
        label(ui, crate::i18n::tr("Source"));
        // output name followed until the user changes it
        let auto_out = w.out == w.default_out(app).to_string_lossy();
        ui.vertical(|ui| {
            // two buttons like those of the slot row: A, B or both (at least one stays on)
            ui.horizontal(|ui| {
                let (on_a, on_b) = (w.source != 1, w.source != 0);
                if crate::ui::ab_button(ui, "A", on_a, crate::ui::A_C, crate::i18n::tr("Exporter A (avec B allumé : comparaison A + B)")).clicked() {
                    if !on_a {
                        w.source = 2;
                    } else if on_b {
                        w.source = 1;
                    }
                }
                ui.add_enabled_ui(b_ok, |ui| {
                    if crate::ui::ab_button(ui, "B", on_b, crate::ui::B_C, crate::i18n::tr("Exporter B (avec A allumé : comparaison A + B)")).clicked() {
                        if !on_b {
                            w.source = 2;
                        } else if on_a {
                            w.source = 0;
                        }
                    }
                });
            });
            if w.source == 2 {
                egui::ComboBox::from_id_salt("exp_cmp").selected_text(w.cmp.label()).width(220.0).show_ui(ui, |ui| {
                    for m in [Mode::Wipe, Mode::Side, Mode::Diff, Mode::Overlay] {
                        ui.selectable_value(&mut w.cmp, m, m.label());
                    }
                });
                hint(ui, crate::i18n::tr("Avec les réglages du lecteur (position du split, style de superposition…)"));
            }
        });
        if auto_out {
            let d = w.default_out(app).to_string_lossy().to_string();
            if d != w.out {
                w.out = d;
            }
        }
        ui.end_row();
        // crop mask: ignored, burnt in, or the output cropped to its frame
        if app.crop_burn(w.mode()).is_some() {
            label(ui, crate::i18n::tr("Masque de recadrage"));
            ui.vertical(|ui| {
                let was = w.crop_mode;
                let ratio = app.crop.frame_label();
                let names = [
                    crate::i18n::tr("Ignorer").to_string(),
                    crate::i18n::tr("Incruster le masque").to_string(),
                    crate::tf!("Recadrer au ratio ({})", "Crop to the ratio ({})", ratio),
                ];
                let tips = [
                    crate::i18n::tr("Image entière, sans le masque"),
                    crate::i18n::tr("Image entière, hors cadre assombri avec la couleur et l'opacité du masque"),
                    crate::i18n::tr("Le fichier ne contient que le cadre, avec le décalage et le zoom du viewer.\nLes tailles Moitié et Personnalisée suivent la nouvelle résolution."),
                ];
                // cropping to the ratio: one medium only (A or B alone), not A + B
                let single = matches!(w.mode(), Mode::A | Mode::B);
                let i = (w.crop_mode() as usize).min(2);
                egui::ComboBox::from_id_salt("exp_crop_mode").selected_text(names[i].clone()).width(220.0).show_ui(ui, |ui| {
                    for (k, n) in names.iter().enumerate() {
                        if k as u8 == CROP_TO_RATIO && !single {
                            ui.add_enabled(false, egui::Button::selectable(false, n.as_str()))
                                .on_disabled_hover_text(crate::i18n::tr("Seulement en exportant A ou B seul"));
                        } else {
                            ui.selectable_value(&mut w.crop_mode, k as u8, n.as_str()).on_hover_text(tips[k]);
                        }
                    }
                }).response.on_hover_text(tips[i]);
                if w.crop_mode != was {
                    let (bw, bh) = w.base_size(app);
                    w.cw = bw;
                    w.ch = bh;
                }
            });
            ui.end_row();
        }
        // size
        if w.crop_bars && !w.cropping(app) {
            w.detect_bars(app);
        }
        let (nw, nh) = w.base_size(app);
        label(ui, crate::i18n::tr("Taille"));
        ui.vertical(|ui| {
            let names = [crate::tf!("Originale ({nw}×{nh})", "Original ({nw}×{nh})"), crate::tf!("Moitié ({}×{})", "Half ({}×{})", nw / 2, nh / 2), crate::i18n::tr("Personnalisée").to_string()];
            egui::ComboBox::from_id_salt("exp_size").selected_text(names[w.size_mode.min(2) as usize].clone()).width(220.0).show_ui(ui, |ui| {
                for (i, n) in names.iter().enumerate() {
                    ui.selectable_value(&mut w.size_mode, i as u8, n.as_str());
                }
            });
            if w.size_mode == 2 {
                ui.horizontal(|ui| {
                    let ratio = nh as f64 / nw.max(1) as f64;
                    if ui.add(egui::DragValue::new(&mut w.cw).range(16..=8192)).changed() && w.lock {
                        w.ch = ((w.cw as f64 * ratio).round() as u32).max(16);
                    }
                    ui.label("×");
                    if ui.add(egui::DragValue::new(&mut w.ch).range(16..=8192)).changed() && w.lock {
                        w.cw = ((w.ch as f64 / ratio).round() as u32).max(16);
                    }
                    ui.checkbox(&mut w.lock, crate::i18n::tr("proportions"));
                });
            }
            let was = w.crop_bars;
            let cropping = w.cropping(app);
            ui.add_enabled(!cropping, egui::Checkbox::new(&mut w.crop_bars, crate::i18n::tr("Supprimer les bandes noires en haut et en bas")))
                .on_disabled_hover_text(crate::i18n::tr("Sans effet quand la sortie est recadrée au ratio du masque"))
                .on_hover_text(crate::i18n::tr("Réduit la hauteur de l'image exportée aux lignes qui contiennent de l'image.\nLes tailles Moitié et Personnalisée suivent la nouvelle résolution."));
            if w.crop_bars != was {
                w.detect_bars(app);
                let (bw, bh) = w.base_size(app);
                w.cw = bw;
                w.ch = bh;
            }
            if w.crop_bars && !cropping {
                let full = w.snap(app).native_size().1;
                match w.crop() {
                    Some((t, b)) => hint(ui, &crate::tf!(
                        "Recadré : {} px en haut, {} px en bas ({}×{} → {}×{})",
                        "Cropped: {} px top, {} px bottom ({}×{} → {}×{})",
                        (t * full as f32).round(), (b * full as f32).round(), nw, full, nw, nh
                    )),
                    None => hint(ui, crate::i18n::tr("Aucune bande noire dans l'image : le noir autour de l'aperçu n'est pas exporté.")),
                }
            }
        });
        ui.end_row();
        // frame rate
        label(ui, crate::i18n::tr("Cadence"));
        ui.horizontal(|ui| {
            // same input as the player: free field + menu of common frame rates
            ui.add(egui::TextEdit::singleline(&mut w.fps_text).desired_width(50.0));
            egui::ComboBox::from_id_salt("exp_fps_presets").selected_text("").width(14.0).show_ui(ui, |ui| {
                for v in ["23.976", "24", "25", "30", "50", "60"] {
                    if ui.selectable_label(w.fps_text == v, v).clicked() {
                        w.fps_text = v.into();
                    }
                }
            });
            ui.label("fps");
            if let Ok(v) = w.fps_text.trim().replace(',', ".").parse::<f64>() {
                if v > 0.0 && v <= 240.0 {
                    w.fps = v;
                }
            }
        });
        ui.end_row();
        // format
        label(ui, crate::i18n::tr("Format"));
        ui.vertical(|ui| {
            egui::ComboBox::from_id_salt("exp_fmt").selected_text(FORMATS[w.format as usize]).width(220.0).show_ui(ui, |ui| {
                for (i, f) in FORMATS.iter().enumerate() {
                    if ui.selectable_value(&mut w.format, i as u8, *f).changed() {
                        w.acodec = 0;
                    }
                }
            });
            match w.format {
                0 => {
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Qualité (CRF)"));
                        ui.add(egui::Slider::new(&mut w.crf, 0..=40)).on_hover_text(crate::i18n::tr("Plus petit = meilleure qualité, fichier plus gros. 18 : quasi sans perte visible ; 23 : défaut ; 28 : léger."));
                    });
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Préréglage"));
                        egui::ComboBox::from_id_salt("exp_preset").selected_text(PRESETS[w.preset]).width(110.0).show_ui(ui, |ui| {
                            for (i, p) in PRESETS.iter().enumerate() {
                                ui.selectable_value(&mut w.preset, i, *p);
                            }
                        });
                    })
                    .response
                    .on_hover_text(crate::i18n::tr("Vitesse d'encodage : plus lent = fichier plus petit à qualité égale"));
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Chroma"));
                        let names = [crate::i18n::tr("4:2:0 (compatible partout)"), crate::i18n::tr("4:4:4 (couleurs plus fines)")];
                        egui::ComboBox::from_id_salt("exp_chroma").selected_text(names[w.yuv444 as usize]).width(180.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut w.yuv444, false, names[0]);
                            ui.selectable_value(&mut w.yuv444, true, names[1]);
                        });
                    })
                    .response
                    .on_hover_text(crate::i18n::tr("4:2:0 : couleur en demi-résolution, lu par tous les lecteurs.\n4:4:4 : couleur en pleine résolution, bords colorés plus nets, mais non lu par beaucoup de lecteurs (QuickTime, navigateurs, téléphones)."));
                }
                1 => hint(ui, crate::i18n::tr("ProRes 422 HQ, 10 bits, ~220 Mb/s en HD")),
                _ => hint(ui, crate::i18n::tr("ProRes 4444, 4:4:4 12 bits, ~330 Mb/s en HD")),
            }
        });
        ui.end_row();
        // burn-ins
        label(ui, crate::i18n::tr("Incrustations"));
        ui.vertical(|ui| {
            // only when the exported version has drawings
            if app.notes_path().is_some_and(|p| app.store.notes(&p).has_shapes()) {
                ui.checkbox(&mut w.burn_annot, crate::i18n::tr("Annotations"));
            }
            ui.checkbox(&mut w.burn_frame, crate::i18n::tr("N° de frame / timecode (comme le viewer)"));
        });
        ui.end_row();
        // color correction: only when one is set in the player
        if !app.cc_full().is_identity() {
            label(ui, crate::i18n::tr("Couleur"));
            ui.vertical(|ui| {
                ui.checkbox(&mut w.apply_cc, crate::i18n::tr("Appliquer la correction couleur"))
                    .on_hover_text(crate::i18n::tr("Réglages des fenêtres Correction couleur, Niveaux et Courbes, sur les slots qui y sont cochés"));
                let on: Vec<&str> = [(0usize, "A"), (1, "B")].into_iter().filter(|(i, _)| app.cc.slots[*i]).map(|(_, t)| t).collect();
                if on.is_empty() {
                    hint(ui, crate::i18n::tr("Aucun slot coché dans la fenêtre Correction couleur"));
                } else {
                    hint(ui, &crate::tf!("Sur {}", "On {}", on.join(" + ")));
                }
            });
            ui.end_row();
        }
        // sound: only when the source has a track
        let ac = w.audio_clip(app);
        if ac.is_none() {
            return;
        }
        label(ui, crate::i18n::tr("Son"));
        ui.vertical(|ui| {
            let has = |k: usize| (if k == 0 { app.a.as_ref() } else { app.b.as_ref() }).and_then(|c| c.shared.movie.as_ref()).map(|m| m.audio.is_some()).unwrap_or(false);
            let both = w.source == 2 && has(0) && has(1);
            if both {
                ui.checkbox(&mut w.audio, crate::i18n::tr("Exporter le son"));
                if w.audio {
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Bande son de :"));
                        let mut k = ac.unwrap_or(0);
                        let a = ui.radio_value(&mut k, 0, "A").changed();
                        let b = ui.radio_value(&mut k, 1, "B").changed();
                        if a || b {
                            w.audio_from = Some(k);
                        }
                    });
                }
            } else {
                ui.checkbox(&mut w.audio, crate::tf!("Exporter le son (piste de {})", "Export sound (track of {})", if ac == Some(0) { "A" } else { "B" }));
            }
            let ac = w.audio_clip(app);
            let src_codec = (if ac == Some(0) { app.a.as_ref() } else { app.b.as_ref() }).and_then(|c| c.shared.movie.as_ref()).and_then(|m| m.audio.as_ref()).map(|a| a.codec.clone()).unwrap_or_default();
            if w.audio {
                let codecs = audio_codecs(w.format);
                let can_copy = copy_ok(w.format, &src_codec);
                w.acodec = w.acodec.min(codecs.len() - 1);
                if w.acodec == 0 && !can_copy {
                    w.acodec = 1;
                }
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("exp_acodec").selected_text(codecs[w.acodec].0).width(250.0).show_ui(ui, |ui| {
                        for (i, c) in codecs.iter().enumerate() {
                            let ok = i > 0 || can_copy;
                            ui.add_enabled_ui(ok, |ui| ui.selectable_value(&mut w.acodec, i, c.0));
                        }
                    });
                    if codecs[w.acodec].2 {
                        egui::ComboBox::from_id_salt("exp_abr").selected_text(format!("{} kb/s", w.abitrate)).width(90.0).show_ui(ui, |ui| {
                            for b in [128u32, 192, 256, 320] {
                                ui.selectable_value(&mut w.abitrate, b, format!("{b} kb/s"));
                            }
                        });
                    }
                });
                if w.acodec == 0 {
                    hint(ui, &crate::tf!("Piste {} recopiée telle quelle", "Track {} copied as is", src_codec));
                } else if !can_copy {
                    hint(ui, &crate::tf!(
                        "Le son source ({}) ne peut pas être recopié dans ce format : il est réencodé.",
                        "The source sound ({}) cannot be copied into this format: it is re-encoded.",
                        src_codec
                    ));
                }
                let c = if ac == Some(0) { app.a.as_ref() } else { app.b.as_ref() };
                if let Some(m) = c.and_then(|c| c.shared.movie.as_ref()) {
                    if (m.fps - w.fps).abs() > 0.01 {
                        ui.colored_label(Color32::from_rgb(230, 180, 80), crate::tf!("⚠ cadence ≠ celle du film ({:.3} fps) : le son ne sera pas synchrone", "⚠ rate ≠ the movie's ({:.3} fps): the sound will drift", m.fps));
                    }
                }
            }
        });
        ui.end_row();
    });
}

/// Preview of the chosen frame, rendered like the export (mode, annotations, label).
fn preview(app: &mut App, w: &mut ExportWin, ui: &mut egui::Ui, pw: f32, ph: f32) {
    let (ow, oh) = w.out_size(app);
    let (rect, _) = ui.allocate_exact_size(vec2(pw, ph), Sense::hover());
    ui.painter().rect_filled(rect, 4.0, Color32::from_gray(12));
    let key = format!(
        "{:?}|{:?}|{:?}|{}|{:?}|{}|{}|{}|{}x{}|{:?}|{}",
        w.snap(app).grade,
        w.snap(app).crop,
        w.snap(app).window,
        w.source,
        w.cmp,
        w.preview_f,
        w.burn_annot,
        w.burn_frame,
        ow,
        oh,
        w.crop(),
        (pw.max(ph * ow as f32 / oh.max(1) as f32) / 160.0) as u32
    );
    if key != w.preview_key && w.preview_at.elapsed().as_millis() > 90 {
        w.preview_key = key;
        w.preview_at = std::time::Instant::now();
        // small preview, same proportions as the output
        let fit = (pw / ow as f32).min(ph / oh as f32);
        let tw = ((ow as f32 * fit * 1.25) as u32).clamp(64, ow.max(64));
        let th = ((tw as f32 * oh as f32 / ow as f32).round() as u32).max(16);
        let snap = w.snap(app);
        let (fa, fb) = app.frames_at(w.preview_f);
        let shapes = if w.burn_annot {
            app.notes_path().map(|p| app.store.notes(&p).shapes(w.preview_f)).unwrap_or_default()
        } else {
            vec![]
        };
        let labels = w.burn_frame.then(|| app.frame_labels(w.preview_f));
        if let Some((iw, ih, img)) =
            compose(&snap, fa.as_deref(), fb.as_deref(), tw, th, w.crop(), &shapes, labels.as_ref())
        {
            let ci = egui::ColorImage::from_rgba_unmultiplied([iw as usize, ih as usize], &img);
            match &mut w.preview {
                Some(t) => t.set(ci, egui::TextureOptions::LINEAR),
                None => w.preview = Some(ui.ctx().load_texture("export_preview", ci, egui::TextureOptions::LINEAR)),
            }
        } else {
            w.preview = None;
        }
    } else if key != w.preview_key {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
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
fn burn(snap: &Snap, w: u32, h: u32, rgba: Vec<u8>, shapes: &[Shape], labels: Option<&(String, String)>) -> Vec<u8> {
    if shapes.is_empty() && labels.is_none() {
        return rgba;
    }
    let Some(mut pix) = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h).unwrap()) else {
        return vec![];
    };
    let font = crate::render::font_pub();
    if !shapes.is_empty() {
        draw_annotations(&mut pix, shapes, &snap.shape_maps(w, h), None, font);
    }
    if let (Some((big, small)), Some(f)) = (labels, font) {
        draw_frame_info(&mut pix, f, big, small);
    }
    pix.take()
}

/// Mini-timeline: start and end handles to drag, click to pick the preview frame.
fn range_bar(app: &App, w: &mut ExportWin, ui: &mut egui::Ui, width: f32) {
    let (first, last) = (app.play.first, app.play.last.max(app.play.first));
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click_and_drag());
    let p = ui.painter_at(rect.expand(2.0));
    let bar =
        Rect::from_min_max(pos2(rect.left() + 8.0, rect.top() + 12.0), pos2(rect.right() - 8.0, rect.bottom() - 6.0));
    let n = (last - first).max(1) as f32;
    let x_of = |f: i64| bar.left() + (f - first) as f32 / n * bar.width();
    let f_of = |x: f32| (first as f32 + ((x - bar.left()) / bar.width()).clamp(0.0, 1.0) * n).round() as i64;
    p.rect_filled(bar, 3.0, Color32::from_gray(45));
    let sel = Rect::from_min_max(pos2(x_of(w.r_in), bar.top()), pos2(x_of(w.r_out), bar.bottom()));
    p.rect_filled(sel, 3.0, Color32::from_rgb(30, 90, 170));
    // graduations
    let step =
        [1i64, 5, 10, 25, 50, 100, 250, 500, 1000].into_iter().find(|s| (last - first) / s <= 12).unwrap_or(1000);
    let mut t = (first + step - 1) / step * step;
    while t <= last {
        let x = x_of(t);
        p.line_segment([pos2(x, bar.top() - 4.0), pos2(x, bar.top())], Stroke::new(1.0, Color32::from_gray(110)));
        p.text(
            pos2(x + 2.0, bar.top() - 3.0),
            Align2::LEFT_BOTTOM,
            t.to_string(),
            FontId::proportional(9.0),
            Color32::from_gray(140),
        );
        t += step;
    }
    // handles
    for (f, tag) in [(w.r_in, "["), (w.r_out, "]")] {
        let x = x_of(f);
        let h = Rect::from_center_size(pos2(x, bar.center().y), vec2(8.0, bar.height() + 8.0));
        p.rect_filled(h, 2.0, Color32::from_rgb(255, 200, 0));
        p.text(h.center(), Align2::CENTER_CENTER, tag, FontId::proportional(11.0), Color32::BLACK);
    }
    // preview frame
    let xp = x_of(w.preview_f);
    p.line_segment([pos2(xp, bar.top() - 2.0), pos2(xp, bar.bottom() + 2.0)], Stroke::new(2.0, Color32::WHITE));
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
    ui.label(crate::tf!(
        "Début {}   ·   Fin {}   ·   {cnt} images ({:.2} s)   ·   aperçu : {}",
        "In {}   ·   Out {}   ·   {cnt} frames ({:.2} s)   ·   preview: {}",
        w.r_in,
        w.r_out,
        cnt as f64 / w.fps.max(1.0),
        w.preview_f
    ));
    ui.horizontal(|ui| {
        let br = |t: &str| egui::Button::new(RichText::new(t).strong().size(15.0)).min_size(vec2(26.0, 22.0));
        if ui.add(br("[")).on_hover_text(crate::i18n::tr("Début ici")).clicked() {
            w.r_in = w.preview_f.min(w.r_out);
        }
        if ui.add(br("]")).on_hover_text(crate::i18n::tr("Fin ici")).clicked() {
            w.r_out = w.preview_f.max(w.r_in);
        }
        if ui
            .add_enabled(
                app.play.inp.is_some() || app.play.out.is_some(),
                egui::Button::new(crate::i18n::tr("In / Out du lecteur")).small(),
            )
            .clicked()
        {
            w.r_in = app.lo();
            w.r_out = app.hi();
        }
        if ui.small_button(crate::i18n::tr("Tout le shot")).clicked() {
            w.r_in = first;
            w.r_out = last;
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
        rx: std::sync::mpsc::Receiver<(usize, readers::Pixels)>,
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
        let (tx, rx) = std::sync::mpsc::sync_channel(12);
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

    fn is_movie(&self) -> bool {
        matches!(self, Feed::Movie { .. })
    }

    /// Image of the player's frame `f` (frames requested in order for a movie).
    fn get(&mut self, f: i64) -> Option<Arc<Frame>> {
        match self {
            Feed::Images { seq, shared, layer, off } => {
                let ff = shared.map(f + *off);
                let p = seq.frames.get(&ff)?;
                readers::read_image(p, layer.as_deref(), false).ok().map(Arc::new)
            }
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
    let out = PathBuf::from(w.out.trim());
    if let Some(d) = out.parent() {
        if !d.as_os_str().is_empty() && !d.is_dir() {
            w.msg = crate::tf!("Dossier introuvable : {}", "Folder not found: {}", d.display());
            return;
        }
        app.settings.set("export/dir", d.to_string_lossy().to_string());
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
    let snap = w.snap(app);
    let (ow, oh) = w.out_size(app);
    let frames: Vec<i64> = (w.r_in..=w.r_out).collect();
    let mode = w.mode();
    let use_a = mode != Mode::B;
    let use_b = mode != Mode::A && app.b.is_some();
    let off_b = app.b_offset();
    let feeds: [Option<Feed>; 2] = [
        app.a.as_ref().filter(|_| use_a).map(|c| Feed::new(c, 0, w.r_in, w.r_out)),
        app.b.as_ref().filter(|_| use_b).map(|c| Feed::new(c, off_b, w.r_in, w.r_out)),
    ];
    let shapes: HashMap<i64, Vec<Shape>> = if w.burn_annot {
        app.notes_path().map(|p| app.store.notes(&p).shapes_by_frame()).unwrap_or_default()
    } else {
        HashMap::new()
    };
    let labels: HashMap<i64, (String, String)> =
        if w.burn_frame { frames.iter().map(|f| (*f, app.frame_labels(*f))).collect() } else { HashMap::new() };
    // ---- ffmpeg command line
    let mut args: Vec<String> =
        ["-y", "-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"]
            .map(String::from)
            .to_vec();
    args.push(format!("{ow}x{oh}"));
    args.extend(["-framerate".into(), rate_arg(w.fps), "-i".into(), "-".into()]);
    let dur = frames.len() as f64 / w.fps.max(1.0);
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
    args.extend(["-t".into(), format!("{dur:.4}"), out.to_string_lossy().to_string()]);
    log::info!("export vidéo : ffmpeg {}", args.join(" "));
    let crop = w.crop();
    let job = Arc::new(Job {
        done: AtomicUsize::new(0),
        total: frames.len(),
        cancel: AtomicBool::new(false),
        finished: AtomicBool::new(false),
        error: Mutex::new(None),
        out: out.clone(),
    });
    w.job = Some(job.clone());
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        let r = encode(&job, args, feeds, &snap, &frames, ow, oh, crop, &shapes, &labels);
        if let Err(e) = r {
            *job.error.lock().unwrap() = Some(e);
            let _ = std::fs::remove_file(&job.out).ok().filter(|_| job.cancel.load(Ordering::SeqCst));
        }
        job.finished.store(true, Ordering::SeqCst);
        ctx.request_repaint();
    });
}

#[allow(clippy::too_many_arguments)]
fn encode(
    job: &Job,
    args: Vec<String>,
    mut feeds: [Option<Feed>; 2],
    snap: &Snap,
    frames: &[i64],
    ow: u32,
    oh: u32,
    crop: Option<(f32, f32)>,
    shapes: &HashMap<i64, Vec<Shape>>,
    labels: &HashMap<i64, (String, String)>,
) -> Result<(), String> {
    use std::process::Stdio;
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
    const CHUNK: usize = 8;
    let mut broken = None;
    'outer: for chunk in frames.chunks(CHUNK) {
        if job.cancel.load(Ordering::SeqCst) {
            break;
        }
        // source images: movies in order, image sequences in parallel
        let mut got: Vec<[Option<Arc<Frame>>; 2]> = vec![[None, None]; chunk.len()];
        for (k, feed) in feeds.iter_mut().enumerate() {
            let Some(feed) = feed else { continue };
            if feed.is_movie() {
                for (i, f) in chunk.iter().enumerate() {
                    got[i][k] = feed.get(*f);
                }
            } else if let Feed::Images { seq, shared, layer, off } = feed {
                let r: Vec<Option<Arc<Frame>>> = chunk
                    .par_iter()
                    .map(|f| {
                        let ff = shared.map(*f + *off);
                        seq.frames
                            .get(&ff)
                            .and_then(|p| readers::read_image(p, layer.as_deref(), false).ok())
                            .map(Arc::new)
                    })
                    .collect();
                for (i, x) in r.into_iter().enumerate() {
                    got[i][k] = x;
                }
            }
        }
        let rendered: Vec<Vec<u8>> = chunk
            .par_iter()
            .zip(got.par_iter())
            .map(|(f, g)| {
                let sh = shapes.get(f).map(|v| v.as_slice()).unwrap_or(&[]);
                let img = compose(snap, g[0].as_deref(), g[1].as_deref(), ow, oh, crop, sh, labels.get(f)).map(|r| r.2);
                match img {
                    Some(px) if px.len() == (ow * oh * 4) as usize => px,
                    _ => [0u8, 0, 0, 255].repeat((ow * oh) as usize),
                }
            })
            .collect();
        for px in rendered {
            if let Err(e) = stdin.write_all(&px) {
                broken = Some(e.to_string());
                break 'outer;
            }
            job.done.fetch_add(1, Ordering::SeqCst);
        }
    }
    drop(stdin);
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
