//! État et logique de CheckMate (chargement des versions, couleur, lecture, cache, session).
//!
//! `App` réunit l'état partagé (réglages, cache, clips A / B, canal des tâches de fond) et un état par
//! sujet (`browser`, `play`, `cmp`, `view`…). Chaque sujet a son fichier : la structure de son état et
//! les méthodes de `App` qui s'en occupent.

use crate::annotations::{AnnotationStore, Shape};
use crate::cache::{CacheEvent, ClipShared, FrameCache, Request, Variant};
use crate::color::{self, config, ColorTransform, FileKind, Meta};
use crate::movie;
use crate::pipeline::{self, Role};
use crate::readers::{self, Frame};
use crate::scanner::{self, SeqKind, Sequence, Shot, Version, VersionScan};
use crate::settings::Settings;
use crate::timeline::Timeline;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

mod annot;
mod browser;
mod colors;
mod compare;
mod diagnostic;
mod drag_out;
mod media;
mod meta;
mod playback;
mod probe;
mod session;
mod sound;
mod view;

pub use annot::*;
pub use browser::*;
pub use colors::*;
pub use compare::*;
pub use drag_out::*;
pub use media::*;
pub use meta::*;
pub use playback::*;
pub use probe::*;
pub use session::*;
pub use sound::*;
pub use view::*;

pub const APP_NAME: &str = "CheckMate";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    A,
    B,
    Side,
    Wipe,
    Diff,
    Overlay,
}
pub const MODES: [(Mode, &str, &str); 6] = [
    (Mode::A, "A", "A seul"),
    (Mode::B, "B", "B seul"),
    (Mode::Side, "side", "Côte à côte"),
    (Mode::Wipe, "wipe", "Split (ligne pivotable)"),
    (Mode::Diff, "diff", "Différence"),
    (Mode::Overlay, "overlay", "Superposition"),
];
impl Mode {
    pub fn key(self) -> &'static str {
        MODES.iter().find(|m| m.0 == self).map(|m| m.1).unwrap_or("A")
    }
    pub fn from_key(k: &str) -> Mode {
        MODES.iter().find(|m| m.1 == k).map(|m| m.0).unwrap_or(Mode::A)
    }
    pub fn label(self) -> &'static str {
        MODES.iter().find(|m| m.0 == self).map(|m| crate::i18n::tr(m.2)).unwrap_or("")
    }
}
pub const OVERLAY_STYLES: [&str; 6] =
    ["Matte coloré", "Matte coloré + contour", "Contour seul", "Découpe (plate × alpha)", "Alpha seul", "Fondu A/B"];

/// Une source lisible (séquence d'images ou QuickTime) + son réglage couleur.
pub struct ClipState {
    pub shared: Arc<ClipShared>,
    pub version: Version,
    pub seq: Arc<Sequence>,
    pub meta: Meta,
    pub kind: FileKind,
    pub layer: Option<String>,
    pub layers: Vec<String>,
    pub colorspace: String,
    pub colorspace_auto: String,
    pub reason: String,
    pub view: String,
    pub transform: Arc<ColorTransform>,
    /// cache 8 bits : conversion appliquée au chargement (None = cache flottant)
    pub bake: Option<Arc<color::Baker>>,
    /// pixel aspect ratio lu dans les métadonnées (1 si rien)
    pub par_auto: f32,
    /// pixel aspect ratio forcé par l'utilisateur pour ce média
    pub par_over: Option<f32>,
    /// EXR dont tous les canaux sont en demi-flottant : le cache flottant garde les valeurs exactes
    /// (la pipette les lit directement, sans relire le fichier)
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
    /// Pixel aspect ratio appliqué (forcé, sinon métadonnées).
    pub fn par(&self) -> f32 {
        self.par_over.unwrap_or(self.par_auto)
    }
    /// Clé de mémorisation du forçage : chemin du média.
    pub fn media_key(&self) -> String {
        if self.seq.kind == SeqKind::Movie {
            self.seq.movie_path.to_string_lossy().to_string()
        } else {
            self.seq.directory.join(format!("{}{}", self.seq.prefix, self.seq.ext)).to_string_lossy().to_string()
        }
    }
    pub fn var(&self) -> Variant {
        Variant { layer: self.layer.clone(), bake: self.bake.clone() }
    }
}

pub enum BgMsg {
    ShotScanned(String, Shot),
    VersionScanned(String, String, VersionScan),
    Probe((u64, Option<String>, i64), Option<Arc<(u32, u32, Vec<f32>, bool)>>),
    Diag(Result<String, String>),
    /// piste son décodée d'un clip (uid), None si illisible
    Audio(u64, Option<Arc<crate::audio::Track>>),
    /// préparation d'une ouverture faite en tâche de fond (scans, en-têtes, ffprobe, médias isolés)
    Prepared(
        u64,
        Vec<(String, String, VersionScan)>,
        Vec<(String, PrepResult)>,
        Vec<(PathBuf, Option<(Version, Arc<Sequence>)>)>,
    ),
    /// liste des shots (scan de la racine), numéro de scan
    ShotList(u64, Vec<Shot>),
    /// métadonnées complètes d'un fichier
    Meta(PathBuf, Arc<Vec<(String, String)>>),
}

pub struct Dialog {
    pub title: String,
    pub body: String,
}

pub struct App {
    pub settings: Settings,
    pub cache: FrameCache,
    pub store: AnnotationStore,
    pub tx: crossbeam_channel::Sender<BgMsg>,
    /// petit message temporaire en bas du viewer
    pub toast: Option<(String, Instant)>,
    /// fenêtre d'export vidéo
    pub export_win: Option<crate::export_ui::ExportWin>,
    /// fenêtre des scopes (None = fermée)
    pub scopes_win: Option<crate::scopes::ScopesWin>,
    /// en-têtes / ffprobe déjà lus, par séquence
    pub prep_cache: HashMap<String, PrepResult>,
    /// médias isolés (fichier ou dossier déposé) préparés en tâche de fond
    pub media_cache: HashMap<PathBuf, Option<(Version, Arc<Sequence>)>>,
    /// ouvertures en attente de leur préparation (n°, action, prête)
    pub deferred: std::collections::VecDeque<(u64, Deferred, bool)>,
    pub defer_gen: u64,
    pub rx: crossbeam_channel::Receiver<BgMsg>,
    pub ctx: egui::Context,
    pub a: Option<ClipState>,
    pub b: Option<ClipState>,
    /// cache 8 bits (moins de mémoire, couleur appliquée au chargement)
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
    pub root_prompt: Option<String>,
    pub settings_win: Option<crate::settings_ui::SettingsWin>,
    /// mises à jour depuis GitHub (recherche et téléchargement en tâche de fond)
    pub updater: crate::updater::Updater,
    /// builds de dev des PR (liste, téléchargement, lancement à côté)
    pub dev_builds: crate::dev_builds::DevBuilds,
    /// profil pipeline en service et sa provenance (affiché dans les réglages)
    pub pipe_source: String,
    pub file_prompt: Option<String>,
    pub export_prompt: Option<String>,
    /// Navigateur : racine, shots, arbre déplié, sélection, filtres.
    pub browser: BrowserState,
    /// Glisser d'une version vers l'extérieur (Explorateur).
    pub dragout: DragOutState,
    /// Lecture : frame courante, plage, entrée / sortie, cadence, boucle.
    pub play: Playback,
    /// Comparaison A / B : mode, wipe, superposition, différence, décalage de B.
    pub cmp: Compare,
    /// Viewer : zoom, pan, canaux, HUD, zébras, images affichées.
    pub view: ViewState,
    /// Correction couleur (bouton CC).
    pub cc: ColorCorrection,
    /// Pipette et loupe.
    pub probe: Probe,
    /// Outils d'annotation : outil choisi, couleur, épaisseur, forme en cours.
    pub annot: AnnotTools,
    /// Panneau des notes.
    pub notes: NotesState,
    /// Fenêtres d'infos et de métadonnées.
    pub meta: MediaInfo,
    /// Son : sortie, pistes décodées, source, volume.
    pub audio: AudioState,
    /// Disposition : panneaux affichés, largeurs, plein écran, géométrie de la fenêtre.
    pub layout: Layout,
}

fn version_from_path(path: &Path) -> Version {
    Version::new("", "", &scanner::file_name(path), path.to_path_buf())
}

fn role(dept: &str) -> Role {
    pipeline::current().role(dept)
}

impl App {
    pub fn new(ctx: egui::Context, root_arg: Option<String>) -> Self {
        let settings = Settings::load();
        crate::i18n::set_lang(&settings.get_str("lang", "fr"));
        let cache_8bit = settings.get_bool("cache/8bit", false);
        let ram = crate::cache::total_ram_mb();
        let cache_mb = settings.get_i64("cache_mb", (ram / 2).max(2048) as i64) as u64;
        let cache = FrameCache::new(cache_mb);
        cache.set_context(ctx.clone());
        let (tx, rx) = crossbeam_channel::unbounded();
        let cfg = config();
        let mut display = settings.get_str("display", &cfg.default_display);
        if cfg.display(&display).is_none() {
            display = cfg.default_display.clone();
        }
        let depts = pipeline::current().dept_names();
        let (dept_filter, filter_active) = filter_from_settings(&settings, &depts);
        let chans = settings.get_str("overlay/channels", "");
        // RVB à chaque lancement (choix non mémorisé)
        let l_zebra_style = settings.get_i64("view/zebra_style", 1).clamp(1, 2) as u8;
        let l_cc = crate::color::Grade {
            saturation: settings.get_f64("cc/saturation", 1.0) as f32,
            contrast: settings.get_f64("cc/contrast", 1.0) as f32,
            gamma: settings.get_f64("cc/gamma", 1.0) as f32,
            gain: settings.get_f64("cc/gain", 1.0) as f32,
            offset: settings.get_f64("cc/offset", 0.0) as f32,
            tint: settings.get_f64("cc/tint", 0.0) as f32,
        };
        let l_cc_slots = [settings.get_bool("cc/a", true), settings.get_bool("cc/b", true)];
        let l_view_chan = 0u8;
        let root = root_arg.unwrap_or_else(|| settings.get_str("root", ""));
        let l_show_browser = settings.get_bool("layout/browser", true);
        let l_show_notes = settings.get_bool("layout/notes", true);
        let l_browser_w = settings.get_f64("layout/browser_w", 380.0) as f32;
        let l_notes_w = settings.get_f64("layout/notes_w", 260.0) as f32;
        let l_expanded = settings
            .get_value("layout/expanded")
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect();
        let l_collapsed_depts = settings
            .get_value("layout/collapsed_depts")
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|x| x.as_str().and_then(|t| t.split_once('|')).map(|(a, b)| (a.to_string(), b.to_string())))
            .collect();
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
        let mut app = App {
            settings,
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
            dialog: None,
            cache_dialog: None,
            show_help: false,
            last_title: String::new(),
            restore_pending: false,
            tl_refresh: Instant::now(),
            missing: [None, None],
            loading: false,
            cache_mb_edit: 0,
            root_prompt: None,
            settings_win: None,
            updater: Default::default(),
            dev_builds: Default::default(),
            pipe_source: String::new(),
            file_prompt: None,
            export_prompt: None,
            browser: BrowserState {
                root_text: root.clone(),
                shots: vec![],
                shots_msg: String::new(),
                expanded: l_expanded,
                collapsed_depts: l_collapsed_depts,
                collapsed_groups: HashSet::new(),
                expanded_ignored: HashSet::new(),
                scanning_shots: HashSet::new(),
                selected: None,
                scroll_to_selected: false,
                filter_text: String::new(),
                dept_filter,
                filter_active,
                scan_gen: 0,
                scan_keep_expanded: HashSet::new(),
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
                wait_cache: l_wait_cache,
                tc_zero: l_tc_zero,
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
                fit_auto: true,
                fit_vp: egui::Vec2::ZERO,
                size: egui::vec2(1280.0, 720.0),
                chan: l_view_chan,
                hud: l_hud,
                hud_info: l_hud_info,
                show_tc: l_show_tc,
                zebra_on: false,
                zebra_style: l_zebra_style,
                drag: None,
                shown: [None, None],
            },
            cc: ColorCorrection { on: false, grade: l_cc, slots: l_cc_slots },
            probe: Probe {
                on: false,
                text: String::new(),
                last: vec![],
                busy: false,
                loupe: None,
                loupe_tex: None,
                cache: HashMap::new(),
            },
            annot: AnnotTools {
                tool: None,
                color: egui::Color32::from_rgb(255, 59, 48),
                pen_width: 3.0,
                show: true,
                shape_kind: l_shape_kind,
                text_prompt: None,
                draft: None,
                confirm_clear_all: false,
            },
            notes: NotesState { text: String::new(), dirty: None },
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
            },
        };
        app.select_pipeline(Path::new(""));
        crate::updater_ui::check_at_startup(&app, &app.ctx);
        if !root.is_empty() {
            app.scan_root();
            app.restore_pending = true;
        }
        app
    }

    pub fn warn(&mut self, msg: impl Into<String>) {
        self.dialog = Some(Dialog { title: APP_NAME.into(), body: msg.into() });
    }

    pub fn poll_background(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                BgMsg::ShotScanned(n, s) => {
                    self.on_shot_scanned(n, s);
                    if self.restore_pending {
                        // la session peut attendre le scan
                    }
                }
                BgMsg::VersionScanned(shot, key, r) => {
                    if let Some(v) = self.shot_mut(&shot).and_then(|s| s.find_version_mut(&key)) {
                        if !v.scanned {
                            scanner::apply_scan(v, r);
                        }
                    }
                    self.after_version_scanned(&shot, &key);
                }
                BgMsg::Probe(k, v) => {
                    self.probe.busy = false;
                    // seules les images déjà relues restent (chacune peut peser 133 Mo en 4K) : 2 au plus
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
                BgMsg::Audio(uid, t) => {
                    self.audio.tracks.insert(uid, t);
                }
                BgMsg::ShotList(gen, shots) => self.on_shot_list(gen, shots),
                BgMsg::Meta(p, m) => {
                    self.meta.inflight = None;
                    if self.meta.cache.len() > 200 {
                        self.meta.cache.clear();
                    }
                    self.meta.cache.insert(p, m);
                }
                BgMsg::Prepared(gen, scans, preps, medias) => {
                    for (shot, key, scan) in scans {
                        if let Some(v) = self.shot_mut(&shot).and_then(|s| s.find_version_mut(&key)) {
                            if !v.scanned {
                                scanner::apply_scan(v, scan);
                            }
                        }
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
                CacheEvent::Failed(uid, f) => {
                    let off = self.b_offset();
                    if self.a.as_ref().map(|c| c.shared.uid) == Some(uid) {
                        self.timeline.missing.insert(f);
                    } else if self.b.as_ref().map(|c| c.shared.uid) == Some(uid) {
                        self.timeline.missing_b.insert(f - off);
                    }
                }
            }
        }
    }
}
