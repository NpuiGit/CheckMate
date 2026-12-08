//! État et logique de CheckMate (chargement des versions, couleur, lecture, cache, session).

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

/// Filtre des départements lu dans les réglages : (départements cochés, filtre actif).
/// Premier lancement : tous les départements sont cochés. Un département apparu depuis le dernier
/// enregistrement du filtre (ex. « edit_cut ») arrive coché lui aussi.
fn filter_from_settings(settings: &Settings, depts: &[String]) -> (HashSet<String>, bool) {
    let saved = settings.get_str("filter/depts", "__all__");
    let mut set: HashSet<String> = if saved == "__all__" {
        depts.iter().cloned().collect()
    } else {
        saved.split(',').filter(|s| depts.iter().any(|d| d == s)).map(String::from).collect()
    };
    if saved != "__all__" {
        // réglages d'avant « filter/known » : seuls les départements ajoutés depuis sont nouveaux
        let known = settings.get_str("filter/known", "");
        let new = |d: &String| {
            if known.is_empty() {
                pipeline::ADDED_DEPTS.contains(&d.as_str())
            } else {
                !known.split(',').any(|k| k == d)
            }
        };
        set.extend(depts.iter().filter(|d| new(d)).cloned());
    }
    let active = settings.get_bool("filter/active", false);
    (set.clone(), active && set.len() < depts.len())
}

/// Glisser en cours d'une version du navigateur.
pub struct DragOut {
    pub version: Version,
    /// médias de la version (séquences d'images, films)
    pub items: Vec<Arc<Sequence>>,
    pub sel: usize,
    /// ligne d'où part le glisser (pour placer le choix du média) ; pas encore lue
    #[allow(dead_code)]
    pub origin: egui::Rect,
}

/// Version glissée vers l'Explorateur, en attente du choix du média (après le lâcher).
pub struct DragChoice {
    pub version: Version,
    pub items: Vec<Arc<Sequence>>,
    /// dossier de dépôt trouvé sous le curseur
    pub dest: Option<PathBuf>,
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

/// Informations lues sur le disque pour ouvrir une séquence (en-tête EXR, taille, ffprobe).
pub struct Prep {
    pub meta: Meta,
    pub kind: FileKind,
    pub movie: Option<crate::movie::MovieInfo>,
    pub layers: Vec<String>,
    pub size: Option<(u32, u32)>,
    pub exr_half: bool,
}
pub type PrepResult = Result<Arc<Prep>, String>;

/// Clé d'une séquence (stable d'un scan à l'autre).
pub fn seq_key(seq: &Sequence) -> String {
    if seq.kind == SeqKind::Movie {
        return scanner::norm_key(&seq.movie_path);
    }
    format!("{}|{}|{}|{}", scanner::norm_key(&seq.directory), seq.prefix, seq.ext, seq.first())
}

/// Lit sur le disque ce qu'il faut pour ouvrir une séquence. Sans `&mut App` : peut tourner en tâche de fond.
pub fn prepare_seq(seq: &Sequence) -> PrepResult {
    if seq.kind == SeqKind::Movie {
        return match movie::probe(&seq.movie_path) {
            Ok(info) => Ok(Arc::new(Prep {
                meta: info.meta.clone(),
                kind: FileKind::Movie,
                size: Some((info.width, info.height)),
                movie: Some(info),
                layers: vec![],
                exr_half: false,
            })),
            Err(e) => Err(crate::tf!("Impossible d'ouvrir {} :\n{e}", "Cannot open {}:\n{e}", seq.label())),
        };
    }
    let mut size: Option<(u32, u32)> = None;
    let mut float_tiff = false;
    let mut exr_half = false;
    let is_exr = seq.ext.to_lowercase() == ".exr";
    let mut meta = Meta::default();
    let mut layers = vec![];
    if let Some((&f0, p)) = seq.frames.iter().find(|(f, _)| seq.sizes.get(f).copied().unwrap_or(1) > 0) {
        if is_exr {
            if let Ok(h) = readers::exr_headers(p) {
                meta = readers::meta_from_headers(&h);
                meta.tc_at = f0;
                layers = readers::layers_from_headers(&h);
                exr_half = h.iter().all(|hd| hd.channels().iter().all(|c| c.sample_type == rusty_exr::SampleType::F16));
                if let Some(dw) = h.first().and_then(|h0| h0.display_window().or_else(|| h0.data_window())) {
                    size = Some(((dw.x_max - dw.x_min + 1).max(1) as u32, (dw.y_max - dw.y_min + 1).max(1) as u32));
                }
            }
        } else {
            if let Ok((w, h)) = image::image_dimensions(p) {
                size = Some((w, h));
            }
            let e = seq.ext.to_lowercase();
            if (e == ".tif" || e == ".tiff") && readers::tiff_is_float(p) {
                float_tiff = true;
            }
        }
    }
    let kind = if is_exr || float_tiff {
        FileKind::Exr
    } else if seq.ext.eq_ignore_ascii_case(".hdr") {
        FileKind::Hdr
    } else {
        FileKind::Ldr
    };
    Ok(Arc::new(Prep { meta, kind, movie: None, layers, size, exr_half }))
}

/// Média d'un fichier (image d'une séquence ou QuickTime) ou d'un dossier d'images. Sans `&mut App`.
pub fn media_from_path(path: &Path, prefer: &str) -> Option<(Version, Arc<Sequence>)> {
    if path.is_dir() {
        let mut v = version_from_path(path);
        let r = scanner::scan_version_path(path, 2);
        scanner::apply_scan(&mut v, r);
        let seq = v.best_sequence(prefer)?;
        v.scanned = true;
        return Some((v, seq));
    }
    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let mut v = version_from_path(&dir);
    v.name = scanner::file_name(path);
    let r = scanner::scan_version_path(&dir, 0);
    scanner::apply_scan(&mut v, r);
    let same = |p: &Path| scanner::norm_key(p) == scanner::norm_key(path);
    let seq = v
        .sequences
        .iter()
        .find(|s| {
            (s.kind == SeqKind::Images && s.frames.values().any(|p| same(p)))
                || (s.kind == SeqKind::Movie && same(&s.movie_path))
        })
        .cloned()?;
    v.name = seq.label();
    // Chemin propre au média (comme les fichiers isolés du navigateur) : deux médias déposés depuis le
    // même dossier n'ont pas les mêmes annotations ni la même note.
    v.path = match seq.kind {
        SeqKind::Movie => seq.movie_path.clone(),
        SeqKind::Images if seq.frames.len() == 1 => seq.frames.values().next().cloned().unwrap_or_default(),
        SeqKind::Images => dir.join(format!("{}{}{}", seq.prefix, "#".repeat(seq.padding.max(1)), seq.ext)),
    };
    v.loose = true;
    Some((v, seq))
}

/// Métadonnées complètes d'un fichier, en texte (ffprobe, en-tête EXR, ou taille d'image).
pub fn read_metadata_list(p: &Path, movie: bool) -> Vec<(String, String)> {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if movie {
        movie::metadata(p)
    } else if e == "exr" {
        readers::exr_attr_list(p)
    } else {
        let mut v = vec![(crate::i18n::tr("format").to_string(), e.to_uppercase())];
        if let Ok((w, h)) = image::image_dimensions(p) {
            v.push(("resolution".into(), format!("{w} × {h}")));
        }
        if let Ok(md) = std::fs::metadata(p) {
            v.push(("size".into(), format!("{} bytes", md.len())));
        }
        v
    }
}

/// Action d'ouverture mise en attente pendant que la tâche de fond lit le serveur.
pub enum Deferred {
    /// lire en A (double-clic navigateur, menu des versions) ; auto = B automatique (plate…)
    LoadA(Version, Option<Arc<Sequence>>, bool),
    /// double-clic B dans le navigateur
    LoadB(Version),
    /// changement de B (menu, ↑/↓)
    BChanged(Option<Version>),
    /// activation de B (version proposée)
    BOn,
    /// autre séquence pour A (B gardée telle quelle)
    SeqA(Version, Arc<Sequence>),
    /// autre séquence pour B
    SeqB(Version, Arc<Sequence>),
    OpenFile(PathBuf),
    OpenDropped(Vec<PathBuf>),
    /// média déposé sur le cadre B de l'en-tête
    OpenDroppedB(PathBuf),
    /// média déposé sur le cadre A de l'en-tête : remplace A, garde B
    OpenDroppedA(PathBuf),
}

#[derive(Clone, PartialEq)]
pub enum Selection {
    Shot(String),
    Version(String, String),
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
    /// sortie son et pistes décodées par clip (uid ; None = en cours / pas de son)
    pub audio: crate::audio::Audio,
    pub audio_tracks: HashMap<u64, Option<Arc<crate::audio::Track>>>,
    /// son joué : 1 = A, 2 = B
    pub audio_src: u8,
    pub audio_on: bool,
    /// fenêtre d'infos sur les médias ouverte
    pub info_open: bool,
    /// petit message temporaire en bas du viewer
    pub toast: Option<(String, Instant)>,
    /// fenêtre d'export vidéo
    pub export_win: Option<crate::export_ui::ExportWin>,
    /// fenêtre des scopes (None = fermée)
    pub scopes_win: Option<crate::scopes::ScopesWin>,
    /// glisser d'une version du navigateur vers l'extérieur (Explorateur)
    pub drag_out: Option<DragOut>,
    pub drag_choice: Option<DragChoice>,
    /// erreurs des copies lancées après un glisser vers l'Explorateur (affichées par l'interface)
    pub copy_errors: Arc<parking_lot::Mutex<Vec<String>>>,
    /// relâcher le bouton de la souris côté egui après un glisser système (DoDragDrop avale le relâchement)
    pub fake_release: bool,
    /// bouton i : 0 = infos générales, 1 = métadonnées
    pub info_kind: u8,
    /// métadonnées déjà lues, par fichier
    pub meta_cache: HashMap<PathBuf, Arc<Vec<(String, String)>>>,
    /// métadonnées en cours de lecture, et dernières affichées par slot (pendant la lecture d'une séquence)
    pub meta_inflight: Option<PathBuf>,
    pub meta_last: [Option<(PathBuf, Arc<Vec<(String, String)>>)>; 2],
    /// en-têtes / ffprobe déjà lus, par séquence
    pub prep_cache: HashMap<String, PrepResult>,
    /// médias isolés (fichier ou dossier déposé) préparés en tâche de fond
    pub media_cache: HashMap<PathBuf, Option<(Version, Arc<Sequence>)>>,
    /// ouvertures en attente de leur préparation (n°, action, prête)
    pub deferred: std::collections::VecDeque<(u64, Deferred, bool)>,
    pub defer_gen: u64,
    /// n° du dernier scan de la racine (les résultats d'un scan plus ancien sont ignorés)
    pub scan_gen: u64,
    pub scan_keep_expanded: HashSet<String>,
    /// timecode : partir de 0 au début du shot même si le média a un timecode
    pub tc_zero: bool,
    /// forme du bouton carré / ellipse ("rect" par défaut)
    pub shape_kind: &'static str,
    pub volume: f32,
    pub rx: crossbeam_channel::Receiver<BgMsg>,
    pub ctx: egui::Context,
    // navigateur
    pub root_text: String,
    pub shots: Vec<Shot>,
    pub shots_msg: String,
    pub expanded: HashSet<String>,
    pub collapsed_depts: HashSet<(String, String)>,
    pub collapsed_groups: HashSet<(String, String, String)>,
    pub expanded_ignored: HashSet<(String, String)>,
    pub scanning_shots: HashSet<String>,
    pub selected: Option<Selection>,
    pub scroll_to_selected: bool,
    pub filter_text: String,
    pub dept_filter: HashSet<String>,
    pub filter_active: bool,
    // lecture
    pub a: Option<ClipState>,
    pub b: Option<ClipState>,
    pub b_enabled: bool,
    /// cache 8 bits (moins de mémoire, couleur appliquée au chargement)
    pub cache_8bit: bool,
    pub frame: i64,
    pub first: i64,
    pub last: i64,
    pub inp: Option<i64>,
    pub out: Option<i64>,
    pub playing: bool,
    pub play_clock: Instant,
    pub play_shown: i64,
    pub fps_t0: Instant,
    pub fps_count: u32,
    pub real_fps: f64,
    pub waiting: bool,
    pub fps_text: String,
    /// mode de lecture : 0 pas de boucle, 1 boucle, 2 ping-pong
    pub loop_mode: u8,
    /// sens de lecture (ping-pong) : +1 ou -1
    pub play_dir: i64,
    pub wait_cache: bool,
    pub display: String,
    pub mode: Mode,
    pub ov_style: usize,
    pub matte_channels: [bool; 4],
    /// canaux affichés dans le viewer (bits R V B A, 0 = tous), sur A et B
    pub view_chan: u8,
    /// cadre B de l'en-tête (zone de dépôt « B »), mis à jour à chaque image
    pub b_drop_rect: Option<egui::Rect>,
    pub a_drop_rect: Option<egui::Rect>,
    /// mode de comparaison quitté quand B a disparu (chargement raté…), rétabli au prochain B
    pub cmp_restore: Option<Mode>,
    /// source du matte en superposition : 0 auto, 1 A, 2 B (remis en auto au changement de média)
    pub matte_src: u8,
    pub opacity: f32,
    pub tint: egui::Color32,
    pub diff_gain: f32,
    pub align_starts: bool,
    pub b_offset_user: i64,
    // viewer
    pub zoom: f32,
    pub pan: egui::Vec2,
    pub need_fit: bool,
    pub fit_auto: bool,
    pub fit_vp: egui::Vec2,
    pub wipe_pos: Option<[f32; 2]>,
    pub wipe_angle: f32,
    pub tool: Option<&'static str>,
    pub annot_color: egui::Color32,
    pub pen_width: f32,
    pub show_annotations: bool,
    pub hud: bool,
    /// H : tout / n° de frame seul (infos des plates cachées) / rien
    pub hud_info: bool,
    /// afficher un timecode à la place du n° de frame
    pub show_tc: bool,
    pub probe_on: bool,
    /// demande de confirmation « effacer toutes les annotations » (menu de la corbeille)
    pub confirm_clear_all: bool,
    /// zébras sur les valeurs au-dessus de 1
    pub zebra_on: bool,
    /// 1 zébras animés, 2 aplat fuchsia (clic droit sur le bouton)
    pub zebra_style: u8,
    /// correction couleur appliquée (bouton) ; les réglages restent gardés quand elle est coupée
    pub cc_on: bool,
    pub cc: crate::color::Grade,
    /// slots corrigés : A, B
    pub cc_slots: [bool; 2],
    pub probe_text: String,
    pub probe_last: Vec<(f32, f32, usize)>,
    /// une relecture de fichier pour la pipette est en cours
    pub probe_busy: bool,
    /// loupe de la pipette : position écran du pointeur, pixel (x, y) du fichier et slot affiché dans le cercle
    pub loupe: Option<(egui::Pos2, f32, f32, usize)>,
    pub loupe_tex: Option<egui::TextureHandle>,
    pub probe_cache: HashMap<(u64, Option<String>, i64), Option<Arc<(u32, u32, Vec<f32>, bool)>>>,
    pub shown: [Option<Arc<Frame>>; 2],
    pub viewer_size: egui::Vec2,
    pub text_prompt: Option<([f32; 2], String)>,
    // notes
    pub note_text: String,
    pub note_dirty: Option<Instant>,
    pub timeline: Timeline,
    pub show_browser: bool,
    pub show_notes: bool,
    pub show_annot_bar: bool,
    /// viewer en plein écran : fenêtre en plein écran, panneaux et barres masqués (non mémorisé)
    pub viewer_full: bool,
    /// largeur des panneaux navigateur / notes (mémorisée)
    pub browser_w: f32,
    pub notes_w: f32,
    /// géométrie de la fenêtre (position, taille intérieure, maximisée), mémorisée à la fermeture
    pub win_geom: Option<([f32; 2], [f32; 2], bool)>,
    pub dialog: Option<Dialog>,
    pub cache_dialog: Option<String>,
    pub show_help: bool,
    pub last_title: String,
    pub restore_pending: bool,
    pub tl_refresh: Instant,
    pub drag: Option<&'static str>,
    pub draft: Option<Shape>,
    pub missing: [Option<String>; 2],
    pub loading: bool,
    pub cache_mb_edit: u64,
    pub root_prompt: Option<String>,
    pub settings_win: Option<crate::settings_ui::SettingsWin>,
    /// profil pipeline en service et sa provenance (affiché dans les réglages)
    pub pipe_source: String,
    pub file_prompt: Option<String>,
    pub export_prompt: Option<String>,
}

fn version_from_path(path: &Path) -> Version {
    Version::new("", "", &scanner::file_name(path), path.to_path_buf())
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
        let mut app = App {
            fps_text: settings.get_str("fps", "25"),
            show_annot_bar: settings.get_bool("view/annot_bar", true),
            settings,
            cache,
            store: AnnotationStore::new(),
            tx,
            rx,
            ctx,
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
            a: None,
            b: None,
            b_enabled: false,
            cache_8bit,
            frame: 1,
            first: 1,
            last: 1,
            inp: None,
            out: None,
            playing: false,
            play_clock: Instant::now(),
            play_shown: 0,
            fps_t0: Instant::now(),
            fps_count: 0,
            real_fps: 0.0,
            waiting: false,
            loop_mode: l_loop_mode,
            audio: crate::audio::Audio::new(),
            audio_tracks: HashMap::new(),
            audio_src: 1,
            audio_on: l_audio_on,
            info_open: false,
            toast: None,
            export_win: None,
            scopes_win: None,
            drag_out: None,
            drag_choice: None,
            copy_errors: Default::default(),
            fake_release: false,
            info_kind: l_info_kind,
            meta_cache: HashMap::new(),
            meta_inflight: None,
            meta_last: [None, None],
            prep_cache: HashMap::new(),
            media_cache: HashMap::new(),
            deferred: std::collections::VecDeque::new(),
            defer_gen: 0,
            scan_gen: 0,
            scan_keep_expanded: HashSet::new(),
            tc_zero: l_tc_zero,
            shape_kind: l_shape_kind,
            volume: l_volume,
            play_dir: 1,
            wait_cache: l_wait_cache,
            display,
            mode: Mode::A,
            ov_style: 0,
            matte_src: 0,
            matte_channels: [chans.contains('0'), chans.contains('1'), chans.contains('2'), chans.contains('3')],
            view_chan: l_view_chan,
            b_drop_rect: None,
            a_drop_rect: None,
            cmp_restore: None,
            opacity: 0.5,
            tint: egui::Color32::from_rgb(255, 40, 60),
            diff_gain: 4.0,
            align_starts: false,
            b_offset_user: 0,
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            need_fit: true,
            fit_auto: true,
            fit_vp: egui::Vec2::ZERO,
            wipe_pos: None,
            wipe_angle: 90.0,
            tool: None,
            annot_color: egui::Color32::from_rgb(255, 59, 48),
            pen_width: 3.0,
            show_annotations: true,
            hud: l_hud,
            hud_info: l_hud_info,
            show_tc: l_show_tc,
            probe_on: false,
            confirm_clear_all: false,
            zebra_on: false,
            zebra_style: l_zebra_style,
            cc_on: false,
            cc: l_cc,
            cc_slots: l_cc_slots,
            probe_text: String::new(),
            probe_last: vec![],
            probe_busy: false,
            loupe: None,
            loupe_tex: None,
            probe_cache: HashMap::new(),
            shown: [None, None],
            viewer_size: egui::vec2(1280.0, 720.0),
            text_prompt: None,
            note_text: String::new(),
            note_dirty: None,
            timeline: Timeline::default(),
            show_browser: l_show_browser,
            show_notes: l_show_notes,
            browser_w: l_browser_w,
            notes_w: l_notes_w,
            win_geom: None,
            viewer_full: false,
            dialog: None,
            cache_dialog: None,
            show_help: false,
            last_title: String::new(),
            restore_pending: false,
            tl_refresh: Instant::now(),
            drag: None,
            draft: None,
            missing: [None, None],
            loading: false,
            cache_mb_edit: 0,
            root_prompt: None,
            settings_win: None,
            pipe_source: String::new(),
            file_prompt: None,
            export_prompt: None,
        };
        app.select_pipeline(Path::new(""));
        if !root.is_empty() {
            app.scan_root();
            app.restore_pending = true;
        }
        app
    }

    pub fn warn(&mut self, msg: impl Into<String>) {
        self.dialog = Some(Dialog { title: APP_NAME.into(), body: msg.into() });
    }

    // ============================================================ navigateur
    pub fn shot(&self, name: &str) -> Option<&Shot> {
        self.shots.iter().find(|s| s.name == name)
    }
    pub fn shot_mut(&mut self, name: &str) -> Option<&mut Shot> {
        self.shots.iter_mut().find(|s| s.name == name)
    }
    pub fn version(&self, shot: &str, key: &str) -> Option<&Version> {
        self.shot(shot)?.find_version(key)
    }

    /// Choisit le profil pipeline : fichier posé à la racine du projet, sinon profil choisi dans les réglages.
    pub fn select_pipeline(&mut self, root: &Path) {
        let named = || {
            let name = self.settings.get_str("pipeline/active", pipeline::BUILTIN_NAME);
            pipeline::list_profiles().into_iter().find(|p| p.name == name).unwrap_or_default()
        };
        let (p, src) = match pipeline::project_profile(root) {
            Some((f, Ok(p))) => {
                let n = p.name.clone();
                (p, crate::tf!("« {n} » (fichier du projet {})", "“{n}” (project file {})", f.display()))
            }
            Some((f, Err(e))) => {
                log::warn!("{} : {e}", f.display());
                let p = named();
                let n = p.name.clone();
                (
                    p,
                    crate::tf!(
                        "« {n} » — le fichier du projet {} est illisible : {e}",
                        "“{n}” — the project file {} is unreadable: {e}",
                        f.display()
                    ),
                )
            }
            None => {
                let p = named();
                let n = p.name.clone();
                (p, crate::tf!("« {n} » (réglages de ce poste)", "“{n}” (this workstation's settings)"))
            }
        };
        pipeline::set_current(p);
        self.pipe_source = src;
        // filtre des départements : relu pour la liste de départements du profil
        let depts = pipeline::current().dept_names();
        let (f, active) = filter_from_settings(&self.settings, &depts);
        self.dept_filter = f;
        self.filter_active = active || (self.filter_active && self.dept_filter.len() < depts.len());
    }

    fn update_shots_msg(&mut self, root: &str) {
        if self.shots.is_empty() {
            let tree = pipeline::current().tree.replace('/', "\\");
            self.shots_msg = crate::tf!("Aucun shot trouvé dans\n{root}\n\nAttendu (profil pipeline) : <racine>\\{tree}\n\nRéglages > Pipeline pour adapter l'arborescence.", "No shot found in\n{root}\n\nExpected (pipeline profile): <root>\\{tree}\n\nSettings > Pipeline to adapt the folder tree.");
        } else {
            self.shots_msg = crate::tf!("{} shots dans {}.\nDépliez un shot pour voir les sorties par département ; double-cliquez une version pour la lire.", "{} shots in {}.\nExpand a shot to see outputs by department; double-click a version to play it.", self.shots.len(), root);
        }
    }

    /// Textes calculés (messages, provenance du profil) refaits après un changement de langue.
    pub fn refresh_texts(&mut self) {
        let root = self.root_text.trim().trim_matches('"').to_string();
        self.select_pipeline(Path::new(&root));
        if !root.is_empty() {
            self.update_shots_msg(&root);
        }
    }

    pub fn scan_root(&mut self) {
        let root = self.root_text.trim().trim_matches('"').to_string();
        if root.is_empty() {
            return;
        }
        self.select_pipeline(Path::new(&root));
        self.settings.set("root", root.clone());
        // la liste des shots se lit en tâche de fond : l'interface ne gèle pas sur un serveur lent
        if self.scan_gen == 0 || !self.shots.is_empty() {
            self.scan_keep_expanded = self.expanded.clone();
        }
        self.scan_gen += 1;
        self.prep_cache.clear();
        self.media_cache.clear();
        self.meta_cache.clear();
        self.shots.clear();
        self.scanning_shots.clear();
        self.shots_msg = crate::tf!("Lecture des shots de\n{root}…", "Reading shots in\n{root}…");
        let (gen, tx, ctx) = (self.scan_gen, self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let shots = scanner::scan_shot_list(Path::new(&root));
            let _ = tx.send(BgMsg::ShotList(gen, shots));
            ctx.request_repaint();
        });
    }

    fn on_shot_list(&mut self, gen: u64, shots: Vec<Shot>) {
        if gen != self.scan_gen {
            return;
        }
        let root = self.root_text.trim().trim_matches('"').to_string();
        self.shots = shots;
        self.scanning_shots.clear();
        self.update_shots_msg(&root);
        self.expanded.clear();
        for name in std::mem::take(&mut self.scan_keep_expanded) {
            if self.shot(&name).is_some() {
                self.expand_shot(&name);
            }
        }
    }

    pub fn expand_shot(&mut self, name: &str) {
        self.expanded.insert(name.to_string());
        let Some(s) = self.shot(name) else { return };
        if s.scanned || self.scanning_shots.contains(name) {
            return;
        }
        let mut shot = s.clone();
        self.scanning_shots.insert(name.to_string());
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            scanner::scan_shot(&mut shot);
            let _ = tx.send(BgMsg::ShotScanned(shot.name.clone(), shot));
            ctx.request_repaint();
        });
    }

    fn on_shot_scanned(&mut self, name: String, shot: Shot) {
        self.scanning_shots.remove(&name);
        let Some(slot) = self.shot_mut(&name) else { return };
        *slot = shot;
        let mut to_scan = vec![];
        for d in &slot.departments {
            for v in &d.versions {
                if !v.scanned {
                    to_scan.push((v.key(), v.path.clone()));
                }
            }
        }
        let keys: Vec<String> =
            slot.departments.iter().flat_map(|d| d.versions.iter().filter(|v| v.scanned).map(|v| v.key())).collect();
        for k in keys {
            self.after_version_scanned(&name, &k);
        }
        // scan des versions en tâche de fond (6 à la fois)
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let shot_name = name.clone();
        let depth = pipeline::current().version_depth;
        std::thread::spawn(move || {
            use rayon::prelude::*;
            let pool = rayon::ThreadPoolBuilder::new().num_threads(6).build().unwrap();
            pool.install(|| {
                to_scan.par_iter().for_each(|(k, p)| {
                    let r = scanner::scan_version_path(p, depth);
                    let _ = tx.send(BgMsg::VersionScanned(shot_name.clone(), k.clone(), r));
                    ctx.request_repaint();
                });
            });
        });
    }

    /// (version précédente, suivante) du même département, même sous-dossier et même branche.
    fn dept_neighbours(shot: &Shot, v: &Version) -> (Option<Version>, Option<Version>) {
        let Some(d) = shot.dept(&v.dept) else { return (None, None) };
        if v.is_loose_movie {
            return (None, None);
        }
        let same: Vec<&Version> = d
            .versions
            .iter()
            .filter(|x| x.group == v.group && x.branch.to_lowercase() == v.branch.to_lowercase() && !x.is_loose_movie)
            .collect();
        let older = same.iter().filter(|x| x.number < v.number).max_by_key(|x| x.number).map(|x| (*x).clone());
        let newer = same.iter().filter(|x| x.number > v.number).min_by_key(|x| x.number).map(|x| (*x).clone());
        (older, newer)
    }

    pub fn prev_version(&self, v: &Version) -> Option<Version> {
        self.shot(&v.shot).and_then(|s| Self::dept_neighbours(s, v).0)
    }

    // ============================================================ validation manuelle
    fn validated_list(&self) -> Vec<String> {
        self.settings
            .get_value("validated_versions")
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect()
    }
    pub fn is_validated(&self, path: &std::path::Path) -> bool {
        let k = path.to_string_lossy().to_string();
        self.validated_list().contains(&k)
    }
    /// Valide (vert, avertissement ignoré) ou dé-valide une version ; mémorisé entre deux lancements.
    pub fn set_validated(&mut self, shot: &str, key: &str, on: bool) {
        let Some(path) = self.shot(shot).and_then(|s| s.find_version(key)).map(|v| v.path.clone()) else { return };
        let k = path.to_string_lossy().to_string();
        let mut list = self.validated_list();
        list.retain(|x| x != &k);
        if on {
            list.push(k);
        }
        self.settings.set(
            "validated_versions",
            serde_json::Value::Array(list.into_iter().map(serde_json::Value::String).collect()),
        );
        self.settings.save();
        if let Some(v) = self.shot_mut(shot).and_then(|s| s.find_version_mut(key)) {
            v.validated = on;
        }
        for c in [self.a.as_mut(), self.b.as_mut()].into_iter().flatten() {
            if c.version.path == path {
                c.version.validated = on;
            }
        }
    }

    /// Compare la plage de frames avec la version précédente uniquement. Retourne true si changé.
    fn check_range(&mut self, shot: &str, key: &str) -> bool {
        let Some(s) = self.shot(shot) else { return false };
        let Some(v) = s.find_version(key) else { return false };
        let (prev, _) = Self::dept_neighbours(s, v);
        let mut warn = String::new();
        if let Some(p) = prev {
            if v.scanned && p.scanned {
                if let (Some(r), Some(pr)) = (v.image_range(), p.image_range()) {
                    if r != pr {
                        warn = crate::tf!(
                            "{}-{} au lieu de {}-{} ({})",
                            "{}-{} instead of {}-{} ({})",
                            r.0,
                            r.1,
                            pr.0,
                            pr.1,
                            p.short()
                        );
                    }
                }
            }
        }
        let validated = self.is_validated(&v.path);
        let v = self.shot_mut(shot).unwrap().find_version_mut(key).unwrap();
        let changed = v.range_warning != warn;
        v.range_warning = warn;
        v.validated = validated;
        changed
    }

    fn after_version_scanned(&mut self, shot: &str, key: &str) {
        self.check_range(shot, key);
        let next = self.shot(shot).and_then(|s| s.find_version(key).map(|v| Self::dept_neighbours(s, v).1)).flatten();
        if let Some(n) = next {
            if n.scanned && self.check_range(shot, &n.key()) {
                self.after_version_scanned(shot, &n.key());
            }
        }
    }

    pub fn ensure_scanned(&mut self, shot: &str, key: &str) {
        let Some(v) = self.version(shot, key) else { return };
        if v.scanned {
            return;
        }
        let r = scanner::scan_version_path(&v.path.clone(), pipeline::current().version_depth);
        if let Some(v) = self.shot_mut(shot).and_then(|s| s.find_version_mut(key)) {
            scanner::apply_scan(v, r);
        }
        self.after_version_scanned(shot, key);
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
                    self.probe_busy = false;
                    // seules les images déjà relues restent (chacune peut peser 133 Mo en 4K) : 2 au plus
                    self.probe_cache.retain(|_, x| x.is_some());
                    while self.probe_cache.len() > 1 {
                        let first = self.probe_cache.keys().next().cloned().unwrap();
                        self.probe_cache.remove(&first);
                    }
                    self.probe_cache.insert(k, v);
                    let pts = self.probe_last.clone();
                    if !pts.is_empty() {
                        self.update_probes(pts);
                    }
                }
                BgMsg::Audio(uid, t) => {
                    self.audio_tracks.insert(uid, t);
                }
                BgMsg::ShotList(gen, shots) => self.on_shot_list(gen, shots),
                BgMsg::Meta(p, m) => {
                    self.meta_inflight = None;
                    if self.meta_cache.len() > 200 {
                        self.meta_cache.clear();
                    }
                    self.meta_cache.insert(p, m);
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

    // ============================================================ chargement
    fn make_clip(&mut self, v: &Version, seq: Option<Arc<Sequence>>) -> Option<ClipState> {
        let mut v = v.clone();
        if !v.scanned {
            if !v.shot.is_empty() {
                self.ensure_scanned(&v.shot.clone(), &v.key());
                if let Some(nv) = self.version(&v.shot, &v.key()) {
                    v = nv.clone();
                }
            }
            if !v.scanned {
                let r = scanner::scan_version_path(&v.path, pipeline::current().version_depth);
                scanner::apply_scan(&mut v, r);
            }
        }
        let prefer = self.settings.get_str("prefer", "EXR");
        let seq = match seq.or_else(|| v.best_sequence(&prefer)) {
            Some(s) => s,
            None => {
                self.warn(crate::tf!("Aucune image lisible dans\n{}", "No readable image in\n{}", v.path.display()));
                return None;
            }
        };
        // en-têtes / ffprobe : déjà lus en tâche de fond le plus souvent, sinon lus ici
        let key = seq_key(&seq);
        let prep = match self.prep_cache.get(&key) {
            Some(p) => p.clone(),
            None => {
                let p = prepare_seq(&seq);
                self.prep_cache.insert(key, p.clone());
                p
            }
        };
        let prep = match prep {
            Ok(p) => p,
            Err(e) => {
                self.warn(e);
                return None;
            }
        };
        let (meta, kind, movie_info, layers, size, exr_half) =
            (prep.meta.clone(), prep.kind, prep.movie.clone(), prep.layers.clone(), prep.size, prep.exr_half);
        let par_auto = meta.pixel_aspect.filter(|p| (p - 1.0).abs() > 1e-3).unwrap_or(1.0);
        let shared = ClipShared::new(seq.clone(), movie_info);
        if size.is_some() && shared.size.lock().is_none() {
            *shared.size.lock() = size;
        }
        Some(ClipState {
            shared,
            version: v,
            seq,
            meta,
            kind,
            layer: None,
            layers,
            colorspace: String::new(),
            colorspace_auto: String::new(),
            reason: String::new(),
            view: String::new(),
            transform: Arc::new(ColorTransform::passthrough()),
            bake: None,
            par_auto,
            par_over: None,
            exr_half,
        })
    }

    pub fn default_view(&self, cs: &str) -> String {
        let cfg = config();
        let views = cfg.views(&self.display);
        if !cs.is_empty() && cfg.is_display_referred(cs) {
            if let Some(v) = cfg.untonemapped_view(&self.display) {
                return v;
            }
        }
        let pref = self.settings.get_str("view", "");
        if views.contains(&pref) {
            pref
        } else {
            cfg.default_view_for(&self.display)
        }
    }

    // ============================================================ pixel aspect ratio
    /// Taille d'affichage (pixels carrés) d'un slot : largeur × PAR.
    pub fn disp_size(&self, which: usize) -> Option<(f32, f32)> {
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() }?;
        let (w, h) = if let Some(f) = &self.shown[which] {
            (f.w, f.h)
        } else if let Some(s) = *c.shared.size.lock() {
            s
        } else if let Some(m) = &c.shared.movie {
            (m.width, m.height)
        } else {
            return None;
        };
        Some((w as f32 * c.par(), h as f32))
    }
    /// Taille de référence du viewer (A désanamorphosée).
    pub fn base_size(&self) -> (f32, f32) {
        self.disp_size(0).or_else(|| self.disp_size(1)).unwrap_or((1920.0, 1080.0))
    }
    /// Place d'un slot dans l'espace d'affichage [x, y, w, h] : A le remplit ; B aussi s'il a les mêmes
    /// proportions, sinon B est centré sans déformation.
    pub fn slot_rect(&self, which: usize) -> [f32; 4] {
        let (bw, bh) = self.base_size();
        let full = [0.0, 0.0, bw, bh];
        if which == 0 {
            return full;
        }
        let Some((w, h)) = self.disp_size(1) else { return full };
        let (ra, rb) = (bw / bh, w / h);
        if (rb / ra - 1.0).abs() < 0.01 {
            return full;
        }
        if rb > ra {
            let hh = bw / rb;
            [0.0, (bh - hh) / 2.0, bw, hh]
        } else {
            let ww = bh * rb;
            [(bw - ww) / 2.0, 0.0, ww, bh]
        }
    }
    /// Force (ou rend à l'automatique avec None) le pixel aspect ratio d'un slot ; mémorisé par média.
    pub fn set_par(&mut self, which: usize, v: Option<f32>) {
        let Some(c) = (if which == 0 { self.a.as_mut() } else { self.b.as_mut() }) else { return };
        c.par_over = v.filter(|p| p.is_finite() && *p > 0.05 && *p < 20.0);
        let key = c.media_key();
        let mut map = self.settings.get_value("par_overrides").and_then(|v| v.as_object().cloned()).unwrap_or_default();
        match c.par_over {
            Some(p) => {
                map.insert(key, serde_json::json!(p));
            }
            None => {
                map.remove(&key);
            }
        }
        self.settings.set("par_overrides", serde_json::Value::Object(map));
        self.settings.save();
        self.need_fit = true;
    }
    fn restore_par(&self, c: &mut ClipState) {
        let key = c.media_key();
        c.par_over = self
            .settings
            .get_value("par_overrides")
            .and_then(|v| v.get(&key).and_then(|x| x.as_f64()))
            .map(|x| x as f32);
    }

    fn setup_color(&mut self, c: &mut ClipState) {
        self.restore_par(c);
        let cfg = config();
        let (mut cs, mut why) = cfg.detect(&c.meta, c.kind);
        // Entrée par défaut du département (profil pipeline), si les métadonnées ne disent rien
        let dept_input = pipeline::current().dept(&c.version.dept).map(|d| d.input.clone()).unwrap_or_default();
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

    /// Bascule cache flottant / 8 bits : les clips sont rechargés avec la nouvelle variante.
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
        self.request();
    }

    pub fn apply_color(&self, c: &mut ClipState) {
        let cfg = config();
        if !cfg.views(&self.display).contains(&c.view) {
            c.view = self.default_view(&c.colorspace);
        }
        c.transform = cfg.transform(&c.colorspace, &self.display, &c.view);
        // cache 8 bits : seules les images flottantes (EXR, TIFF flottant) sont converties au chargement
        c.bake = if self.cache_8bit && matches!(c.kind, FileKind::Exr | FileKind::Hdr) {
            Some(color::Baker::get(&c.transform))
        } else {
            None
        };
    }

    pub fn load_version(&mut self, v: &Version, seq: Option<Arc<Sequence>>, auto_b: bool) {
        self.matte_src = 0;
        log::info!("lire en A : {} ({})", v.name, seq.as_ref().map(|s| s.label()).unwrap_or_default());
        let Some(mut clip) = self.make_clip(v, seq) else { return };
        self.stop();
        if let Some(a) = &self.a {
            self.cache.drop_clip(a.shared.uid);
        }
        self.setup_color(&mut clip);
        self.first = clip.first();
        self.last = clip.last();
        self.inp = None;
        self.out = None;
        if let Some(m) = &clip.shared.movie {
            self.fps_text = format!("{}", (m.fps * 1000.0).round() / 1000.0);
        }
        let path = clip.version.path.clone();
        let title = clip.version.name.clone();
        self.a = Some(clip);
        self.load_notes_ui(&path);
        self.timeline.inp = None;
        self.timeline.out = None;
        self.timeline.missing = self.a.as_ref().unwrap().shared.bad_frames().into_iter().collect();
        self.need_fit = true;
        self.wipe_pos = None;
        self.shown[0] = None;
        if !(self.first..=self.last).contains(&self.frame) {
            self.frame = self.first;
        }
        self.last_title = format!("{APP_NAME} {VERSION} — {title}");
        if auto_b {
            self.auto_pair(v);
        }
        self.request();
        self.save_session();
    }

    /// B proposée quand on active B : plate pour roto/paint, sinon version précédente.
    fn default_b(&self, v: &Version) -> Option<Version> {
        let shot = self.shot(&v.shot)?;
        let plate = shot.plate(Some(v)).cloned();
        if matches!(role(&v.dept), Role::Roto | Role::Paint)
            && plate.as_ref().map(|p| p.key() != v.key()).unwrap_or(false)
        {
            return plate;
        }
        let d = shot.dept(&v.dept);
        let vs: Vec<&Version> =
            d.map(|d| d.versions.iter().filter(|x| x.key() != v.key()).collect()).unwrap_or_default();
        let mut older: Vec<&Version> =
            vs.iter().filter(|x| x.number < v.number && x.branch == v.branch).copied().collect();
        if older.is_empty() {
            older = vs.iter().filter(|x| x.number < v.number).copied().collect();
        }
        if older.is_empty() {
            older = vs.clone();
        }
        if let Some(o) = older.first() {
            return Some((*o).clone());
        }
        plate.filter(|p| p.key() != v.key())
    }

    fn auto_pair(&mut self, v: &Version) {
        let plate = self.shot(&v.shot).and_then(|s| s.plate(Some(v)).cloned());
        if role(&v.dept) == Role::Roto && plate.is_some() {
            self.set_b(plate.as_ref(), None);
            self.ov_style = 0;
            self.set_mode(Mode::Overlay);
        } else if role(&v.dept) == Role::Paint && plate.is_some() {
            self.set_b(plate.as_ref(), None);
            self.set_mode(Mode::Wipe);
        } else {
            self.set_b(None, None);
            self.set_mode(Mode::A);
        }
    }

    pub fn set_b(&mut self, v: Option<&Version>, seq: Option<Arc<Sequence>>) {
        self.matte_src = 0;
        log::info!("B : {}", v.map(|v| v.name.clone()).unwrap_or_else(|| "(aucune)".into()));
        if let Some(b) = self.b.take() {
            self.cache.drop_clip(b.shared.uid);
        }
        self.shown[1] = None;
        if let Some(v) = v {
            if let Some(mut clip) = self.make_clip(v, seq) {
                self.setup_color(&mut clip);
                let still = clip.shared.is_still() || self.a.as_ref().map(|a| a.shared.is_still()).unwrap_or(false);
                if still
                    || clip.kind == FileKind::Movie
                    || self.a.as_ref().map(|a| a.kind == FileKind::Movie).unwrap_or(false)
                {
                    self.align_starts = true;
                }
                self.b = Some(clip);
            }
        }
        self.fit_range();
        let off = self.b_offset();
        self.timeline.missing_b =
            self.b.as_ref().map(|b| b.shared.bad_frames().into_iter().map(|f| f - off).collect()).unwrap_or_default();
        self.b_enabled = self.b.is_some() || (v.is_some() && self.b_enabled);
        if self.b.is_none() {
            self.b_enabled = v.is_some() && self.b_enabled;
            if self.mode != Mode::A {
                // mode de comparaison mis de côté : il revient dès qu'un B est rechargé
                if !matches!(self.mode, Mode::B) {
                    self.cmp_restore = Some(self.mode);
                }
                self.mode = Mode::A;
            }
        }
        self.request();
    }

    pub fn b_toggled(&mut self, on: bool) {
        if on {
            self.b_enabled = true;
            if self.b.is_none() {
                if let Some(a) = &self.a {
                    let va = a.version.clone();
                    if let Some(cand) = self.default_b(&va) {
                        self.set_b(Some(&cand), None);
                        self.center_wipe();
                        let m = if role(&va.dept) == Role::Roto { Mode::Overlay } else { self.cmp_mode_for_new_b() };
                        self.set_mode(m);
                    }
                }
            }
        } else {
            self.set_b(None, None);
            self.b_enabled = false;
        }
    }

    /// Mode à prendre quand un B arrive alors qu'on affiche A ou B seule : le mode de comparaison
    /// que le remplacement de B a dû quitter (ex. Différence), sinon Split.
    fn cmp_mode_for_new_b(&mut self) -> Mode {
        self.cmp_restore.take().filter(|m| !matches!(m, Mode::A | Mode::B)).unwrap_or(Mode::Wipe)
    }

    pub fn read_in_b(&mut self, v: &Version) {
        let before = self.mode;
        self.set_b(Some(v), None);
        self.b_enabled = self.b.is_some();
        if self.b.is_some() && role(&v.dept) == Role::Roto {
            self.set_mode(Mode::Overlay);
        } else if self.b.is_some() && matches!(self.mode, Mode::A | Mode::B) {
            // garder le mode de comparaison en cours (Différence, Superposition…) : seul A / B seule passe en Split
            let m = if matches!(before, Mode::A | Mode::B) { self.cmp_mode_for_new_b() } else { before };
            self.center_wipe();
            self.set_mode(m);
        }
    }

    pub fn center_wipe(&mut self) {
        self.wipe_pos = None;
        self.wipe_angle = 90.0;
    }

    /// La roto peut être en A (plate en B) ou en B (plate en A) : le matte vient du slot qui porte la roto.
    pub fn matte_from_b(&self) -> bool {
        match self.matte_src {
            1 => return false,
            2 => return true,
            _ => {}
        }
        // AOV de données (masque embarqué) d'un seul côté : c'est lui le matte
        let is_aov = |c: &ClipState| c.layer.as_deref().map(|l| l != readers::CONTACT).unwrap_or(false);
        let la = self.a.as_ref().map(is_aov).unwrap_or(false);
        let lb = self.b.as_ref().map(is_aov).unwrap_or(false);
        if la != lb {
            return lb;
        }
        let va = self.a.as_ref().map(|c| &c.version);
        let vb = self.b.as_ref().map(|c| &c.version);
        if va.map(|v| role(&v.dept) == Role::Roto).unwrap_or(false) {
            return false;
        }
        let plate = pipeline::current().plate_dept();
        vb.map(|vb| role(&vb.dept) == Role::Roto || (va.map(|v| v.dept == plate).unwrap_or(false) && vb.dept != plate))
            .unwrap_or(false)
    }

    /// Versions du shot de A (département de A, puis labo, puis les autres) : (libellé, version).
    pub fn version_items(&self) -> Vec<(String, Version)> {
        let Some(a) = &self.a else { return vec![] };
        let Some(shot) = self.shot(&a.version.shot) else { return vec![] };
        let pipe = pipeline::current();
        let plate = pipe.plate_dept();
        let names = pipe.dept_names();
        let mut order: Vec<&str> = vec![a.version.dept.as_str(), plate.as_str()];
        for d in names.iter() {
            if !order.contains(&d.as_str()) {
                order.push(d);
            }
        }
        let mut out = vec![];
        for dn in order {
            // seulement les départements cochés dans le filtre du navigateur (le département de A reste listé)
            if self.filter_active && !self.dept_filter.contains(dn) && dn != a.version.dept {
                continue;
            }
            if let Some(d) = shot.dept(dn) {
                for v in &d.versions {
                    out.push((format!("{} · {}", dn, v.short()), v.clone()));
                }
            }
        }
        out
    }

    pub fn cycle_b(&mut self, d: i64) {
        let Some(a) = &self.a else { return };
        let akey = a.version.key();
        let items: Vec<Version> = self.version_items().into_iter().map(|x| x.1).filter(|v| v.key() != akey).collect();
        if items.is_empty() {
            return;
        }
        let cur = self.b.as_ref().and_then(|b| items.iter().position(|v| v.key() == b.version.key()));
        let n = items.len() as i64;
        let i = match cur {
            Some(i) => (i as i64 + d).rem_euclid(n),
            None => {
                if d > 0 {
                    0
                } else {
                    n - 1
                }
            }
        };
        let v = items[i as usize].clone();
        self.defer(Deferred::BChanged(Some(v)));
    }

    pub fn b_changed(&mut self, v: Option<&Version>) {
        let before = self.mode;
        self.set_b(v, None);
        if self.b.is_some() {
            self.b_enabled = true;
            self.center_wipe();
            if matches!(self.mode, Mode::A | Mode::B) {
                let m = if matches!(before, Mode::A | Mode::B) { self.cmp_mode_for_new_b() } else { before };
                self.set_mode(m);
            }
        }
    }

    // ============================================================ ouvertures sans geler l'interface
    /// Lance une ouverture : ce qu'il faut lire sur le serveur (scan de version, en-tête EXR, ffprobe)
    /// est lu en tâche de fond, puis l'action est faite. Si tout est déjà connu, elle est faite tout de suite.
    pub fn defer(&mut self, d: Deferred) {
        let prefer = self.settings.get_str("prefer", "EXR");
        // (shot, clé, chemin, déjà scannée, séquence imposée ou choisie)
        let mut needs: Vec<(String, String, PathBuf, bool, Option<Arc<Sequence>>)> = vec![];
        let mut paths: Vec<PathBuf> = vec![];
        let mut add = |app: &App, v: &Version, seq: Option<Arc<Sequence>>| {
            let tv = app.version(&v.shot, &v.key()).cloned().unwrap_or_else(|| v.clone());
            let seq = seq.or_else(|| if tv.scanned { tv.best_sequence(&prefer) } else { None });
            needs.push((tv.shot.clone(), tv.key(), tv.path.clone(), tv.scanned || seq.is_some(), seq));
        };
        let mut label = String::new();
        match &d {
            Deferred::LoadA(v, seq, auto) => {
                add(self, v, seq.clone());
                label = v.name.clone();
                if *auto && matches!(role(&v.dept), Role::Roto | Role::Paint) {
                    if let Some(p) = self.shot(&v.shot).and_then(|s| s.plate(Some(v)).cloned()) {
                        add(self, &p, None);
                    }
                }
            }
            Deferred::LoadB(v) | Deferred::BChanged(Some(v)) => {
                add(self, v, None);
                label = v.name.clone();
            }
            Deferred::BChanged(None) => {}
            Deferred::BOn => {
                if let Some(c) = self.a.as_ref().and_then(|a| self.default_b(&a.version)) {
                    add(self, &c, None);
                    label = c.name.clone();
                }
            }
            Deferred::SeqA(v, s) | Deferred::SeqB(v, s) => {
                add(self, v, Some(s.clone()));
                label = v.name.clone();
            }
            Deferred::OpenFile(p) => {
                paths.push(p.clone());
                label = scanner::file_name(p);
            }
            Deferred::OpenDroppedB(p) | Deferred::OpenDroppedA(p) => {
                paths.push(p.clone());
                label = scanner::file_name(p);
            }
            Deferred::OpenDropped(ps) => {
                paths.extend(ps.iter().take(2).cloned());
                label = ps.first().map(|p| scanner::file_name(p)).unwrap_or_default();
            }
        }
        // déjà tout en mémoire : rien à lire
        let missing = |app: &App, n: &(String, String, PathBuf, bool, Option<Arc<Sequence>>)| {
            !n.3 || n.4.as_ref().map(|s| !app.prep_cache.contains_key(&seq_key(s))).unwrap_or(false)
        };
        let busy = !self.deferred.is_empty();
        if !busy && paths.is_empty() && !needs.iter().any(|n| missing(self, n)) {
            self.do_deferred(d);
            return;
        }
        self.defer_gen += 1;
        let gen = self.defer_gen;
        self.deferred.push_back((gen, d, false));
        if !label.is_empty() {
            self.toast = Some((crate::tf!("Ouverture de {label}…", "Opening {label}…"), Instant::now()));
        }
        let known: HashSet<String> = self.prep_cache.keys().cloned().collect();
        let depth = pipeline::current().version_depth;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let mut scans = vec![];
            let mut preps: Vec<(String, PrepResult)> = vec![];
            let mut medias = vec![];
            let prep = |seq: &Arc<Sequence>, preps: &mut Vec<(String, PrepResult)>| {
                let k = seq_key(seq);
                if !known.contains(&k) && !preps.iter().any(|(x, _)| *x == k) {
                    let r = std::panic::catch_unwind(|| prepare_seq(seq))
                        .unwrap_or_else(|_| Err(crate::i18n::tr("erreur de lecture").into()));
                    preps.push((k, r));
                }
            };
            for (shot, key, path, scanned, seq) in needs {
                let seq = match (seq, scanned) {
                    (Some(s), _) => Some(s),
                    (None, true) => None,
                    (None, false) => {
                        let r = scanner::scan_version_path(&path, depth);
                        let mut tv = Version::default();
                        scanner::apply_scan(
                            &mut tv,
                            VersionScan { sequences: r.sequences.clone(), error: r.error.clone() },
                        );
                        scans.push((shot, key, r));
                        tv.best_sequence(&prefer)
                    }
                };
                if let Some(s) = seq {
                    prep(&s, &mut preps);
                }
            }
            for p in paths {
                let m = media_from_path(&p, &prefer);
                if let Some((_, s)) = &m {
                    prep(s, &mut preps);
                }
                medias.push((p, m));
            }
            let _ = tx.send(BgMsg::Prepared(gen, scans, preps, medias));
            ctx.request_repaint();
        });
    }

    /// Fait, dans l'ordre, les ouvertures dont la préparation est arrivée.
    fn run_deferred(&mut self) {
        while self.deferred.front().map(|d| d.2).unwrap_or(false) {
            let (_, d, _) = self.deferred.pop_front().unwrap();
            self.do_deferred(d);
        }
    }

    fn do_deferred(&mut self, d: Deferred) {
        match d {
            Deferred::LoadA(v, seq, auto) => self.load_version(&v, seq, auto),
            Deferred::LoadB(v) => {
                if self.a.is_none() {
                    self.load_version(&v, None, true);
                } else {
                    self.read_in_b(&v);
                }
            }
            Deferred::BChanged(v) => self.b_changed(v.as_ref()),
            Deferred::BOn => self.b_toggled(true),
            Deferred::SeqA(v, s) => {
                let (b, mode) = (self.b.as_ref().map(|b| (b.version.clone(), b.seq.clone())), self.mode);
                self.load_version(&v, Some(s), false);
                if let Some((bv, bs)) = b {
                    self.set_b(Some(&bv), Some(bs));
                    self.b_enabled = true;
                    self.set_mode(mode);
                }
            }
            Deferred::SeqB(v, s) => {
                self.set_b(Some(&v), Some(s));
                self.b_enabled = true;
            }
            Deferred::OpenFile(p) => self.open_file(p),
            Deferred::OpenDropped(ps) => self.open_dropped(ps),
            Deferred::OpenDroppedB(p) => self.open_dropped_b(p),
            Deferred::OpenDroppedA(p) => self.open_dropped_a(p),
        }
        if self.deferred.is_empty() {
            self.toast = None;
        }
    }

    /// Média d'un fichier (image d'une séquence ou QuickTime) ou d'un dossier d'images.
    fn media_from(&mut self, path: &Path) -> Option<(Version, Arc<Sequence>)> {
        if let Some(m) = self.media_cache.remove(path) {
            return m;
        }
        let prefer = self.settings.get_str("prefer", "EXR");
        media_from_path(path, &prefer)
    }

    pub fn open_file(&mut self, path: PathBuf) {
        let Some((v, seq)) = self.media_from(&path) else {
            self.warn(crate::tf!("Format non reconnu :\n{}", "Unrecognised format:\n{}", path.display()));
            return;
        };
        self.load_version(&v, Some(seq), false);
        self.set_b(None, None);
        self.set_mode(Mode::A);
    }

    /// Glisser-déposer : un dossier projet devient la racine du navigateur ; un média ou un dossier
    /// d'images s'ouvre en A ; un second élément déposé en même temps s'ouvre en B.
    /// Média déposé sur le cadre B : chargé en B, A reste en place (sans A : ouvert en A).
    pub fn open_dropped_b(&mut self, p: PathBuf) {
        if self.a.is_none() {
            return self.open_dropped(vec![p]);
        }
        match self.media_from(&p) {
            Some((v, seq)) => {
                self.set_b(Some(&v), Some(seq));
                if self.b.is_some() {
                    self.b_enabled = true;
                    self.center_wipe();
                    if matches!(self.mode, Mode::A | Mode::B) {
                        let m =
                            self.cmp_restore.take().filter(|m| !matches!(m, Mode::A | Mode::B)).unwrap_or(Mode::Side);
                        self.set_mode(m);
                    }
                }
            }
            None => self.warn(crate::tf!("Rien de lisible dans :\n{}", "Nothing readable in:\n{}", p.display())),
        }
    }

    /// Dépôt sur le cadre A : remplace A sans toucher à B (même logique que le cadre B).
    pub fn open_dropped_a(&mut self, p: PathBuf) {
        if self.a.is_none() {
            return self.open_dropped(vec![p]);
        }
        match self.media_from(&p) {
            Some((v, seq)) => self.load_version(&v, Some(seq), false),
            None => self.warn(crate::tf!("Rien de lisible dans :\n{}", "Nothing readable in:\n{}", p.display())),
        }
    }

    pub fn open_dropped(&mut self, paths: Vec<PathBuf>) {
        let mut slot = 0;
        for p in paths.into_iter().take(2) {
            let media = self.media_from(&p);
            match media {
                Some((v, seq)) => {
                    if slot == 0 {
                        self.load_version(&v, Some(seq), false);
                        self.set_b(None, None);
                        self.set_mode(Mode::A);
                    } else {
                        self.set_b(Some(&v), Some(seq));
                        if self.b.is_some() {
                            self.b_enabled = true;
                            self.center_wipe();
                            self.set_mode(Mode::Side);
                        }
                    }
                    slot += 1;
                }
                None if p.is_dir() && slot == 0 => {
                    // pas d'images directement dedans : dossier projet
                    self.root_text = p.to_string_lossy().to_string();
                    self.scan_root();
                    return;
                }
                None => self.warn(crate::tf!("Rien de lisible dans :\n{}", "Nothing readable in:\n{}", p.display())),
            }
        }
    }

    // ============================================================ couleur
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
        self.shown[which] = None;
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
    }

    fn after_color(&mut self) {
        if let Some(a) = &self.a {
            self.cache.load_priority(&a.shared, &a.var(), self.frame);
        }
        if let Some(b) = &self.b {
            if self.mode != Mode::A {
                self.cache.load_priority(&b.shared, &b.var(), self.frame + self.b_offset());
            }
        }
        self.request();
    }

    // ============================================================ lecture
    pub fn b_offset(&self) -> i64 {
        match (&self.a, &self.b) {
            (Some(a), Some(b)) => self.b_offset_user + if self.align_starts { b.first() - a.first() } else { 0 },
            _ => 0,
        }
    }
    pub fn lo(&self) -> i64 {
        self.inp.unwrap_or(self.first)
    }
    pub fn hi(&self) -> i64 {
        self.out.unwrap_or(self.last)
    }

    pub fn b_active(&self) -> bool {
        self.b.is_some() && self.mode != Mode::A
    }

    pub fn request(&mut self) {
        let Some(a) = &self.a else { return };
        let mut reqs = vec![a.request(0)];
        if let Some(b) = &self.b {
            if self.mode != Mode::A {
                reqs.push(b.request(self.b_offset()));
            }
        }
        let (lo, hi) = (self.lo(), self.hi());
        self.cache.request(&reqs, self.frame, lo, hi);
    }

    pub fn set_frame(&mut self, f: i64) {
        if self.a.is_none() {
            return;
        }
        self.frame = f.clamp(self.first, self.last);
        if !self.playing {
            self.request();
        }
    }

    pub fn step(&mut self, d: i64) {
        if self.playing {
            self.stop();
        }
        let (lo, hi) = (self.lo(), self.hi());
        let mut f = self.frame + d;
        if f > hi {
            f = if self.loop_mode == 1 { lo } else { hi };
        }
        if f < lo {
            f = if self.loop_mode == 1 { hi } else { lo };
        }
        self.set_frame(f);
    }

    /// Timecode HH:MM:SS:FF de la frame `f` de A : celui des métadonnées s'il existe, sinon 0 au début du shot.
    pub fn timecode(&self, f: i64) -> String {
        let Some(a) = &self.a else { return String::new() };
        let fps = a.shared.movie.as_ref().map(|m| m.fps).unwrap_or_else(|| self.fps()).round().max(1.0) as i64;
        let total = match a.meta.timecode.filter(|_| !self.tc_zero) {
            Some([h, m, s, fr]) => ((h as i64 * 60 + m as i64) * 60 + s as i64) * fps + fr as i64 + (f - a.meta.tc_at),
            None => f - self.first,
        };
        let day = 24 * 3600 * fps;
        let t = total.rem_euclid(day);
        format!("{:02}:{:02}:{:02}:{:02}", t / (3600 * fps), (t / (60 * fps)) % 60, (t / fps) % 60, t % fps)
    }

    /// Textes du cartouche de frame : grand (n° ou timecode) et compteur « n / total ».
    pub fn frame_labels(&self, f: i64) -> (String, String) {
        let big = if self.show_tc { self.timecode(f) } else { format!("{f}") };
        (big, format!("{} / {}", f - self.first + 1, self.last - self.first + 1))
    }

    /// Fichier affiché par un slot à la frame courante (film : le fichier du film).
    pub fn slot_file(&self, which: usize) -> Option<PathBuf> {
        let c = if which == 0 { self.a.as_ref()? } else { self.b.as_ref()? };
        if c.seq.kind == SeqKind::Movie {
            return Some(c.seq.movie_path.clone());
        }
        let f = if which == 0 { self.frame } else { self.frame + self.b_offset() };
        let f = c.shared.map(f);
        c.seq.frames.get(&f).or_else(|| c.seq.frames.values().next()).cloned()
    }

    /// Métadonnées complètes du fichier affiché par un slot (lues une fois par fichier).
    /// Lue en tâche de fond (une lecture à la fois, aucune pendant la lecture) : en attendant,
    /// on garde les dernières métadonnées affichées pour ce slot.
    pub fn slot_metadata(&mut self, which: usize) -> Option<(PathBuf, Arc<Vec<(String, String)>>)> {
        let which = which.min(1);
        let p = self.slot_file(which)?;
        if let Some(m) = self.meta_cache.get(&p) {
            self.meta_last[which] = Some((p.clone(), m.clone()));
            return Some((p, m.clone()));
        }
        if self.meta_inflight.is_none() && !self.playing {
            self.meta_inflight = Some(p.clone());
            let movie = self.slot_is_movie(which);
            let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
            std::thread::spawn(move || {
                let list = std::panic::catch_unwind(|| read_metadata_list(&p, movie)).unwrap_or_default();
                let _ = tx.send(BgMsg::Meta(p, Arc::new(list)));
                ctx.request_repaint();
            });
        }
        self.meta_last[which].clone()
    }
    fn slot_is_movie(&self, which: usize) -> bool {
        (if which == 0 { self.a.as_ref() } else { self.b.as_ref() })
            .map(|c| c.seq.kind == SeqKind::Movie)
            .unwrap_or(false)
    }

    /// Copie le contenu du slot A dans B (même version, même séquence, mêmes réglages de couleur, AOV et pixel ratio).
    pub fn copy_a_to_b(&mut self) {
        let Some(a) = &self.a else { return };
        let (v, seq, layer, cs, view, par) =
            (a.version.clone(), a.seq.clone(), a.layer.clone(), a.colorspace.clone(), a.view.clone(), a.par_over);
        self.b_enabled = true;
        self.set_b(Some(&v), Some(seq));
        let mut b = self.b.take();
        if let Some(c) = b.as_mut() {
            c.layer = layer;
            c.colorspace = cs;
            c.view = view;
            c.par_over = par;
            self.apply_color(c);
        }
        self.b = b;
        self.shown[1] = None;
        if self.mode == Mode::A {
            self.set_mode(Mode::Wipe);
            self.center_wipe();
        }
        self.after_color();
        self.request();
    }

    pub fn fps(&self) -> f64 {
        self.fps_text.replace(',', ".").trim().parse::<f64>().ok().filter(|v| *v >= 1.0).unwrap_or(25.0)
    }

    pub fn toggle_play(&mut self) {
        if self.playing {
            self.stop();
        } else if self.a.is_some() {
            self.playing = true;
            self.play_dir = 1;
            self.play_clock = Instant::now();
            self.play_shown = 0;
            self.fps_t0 = Instant::now();
            self.fps_count = 0;
            self.request();
        }
    }

    pub fn stop(&mut self) {
        if !self.playing {
            return;
        }
        self.playing = false;
        self.waiting = false;
        self.request();
    }

    pub fn ready(&self, c: &ClipState, f: i64) -> bool {
        let f = c.shared.map(f);
        if !c.shared.has(f) || c.shared.error(f).is_some() {
            return true; // frame manquante : on l'affiche (en rouge) sans attendre
        }
        self.cache.contains(&c.shared, &c.var(), f)
    }

    /// Avance la lecture selon l'horloge (appelé à chaque image de l'interface).
    pub fn tick(&mut self) {
        if !self.playing || self.a.is_none() {
            return;
        }
        let fps = self.fps();
        let due = (self.play_clock.elapsed().as_secs_f64() * fps).floor() as i64;
        if due <= self.play_shown {
            return;
        }
        let (lo, hi) = (self.lo(), self.hi());
        // frame suivante selon le mode de lecture (pas de boucle / boucle / ping-pong)
        let advance = |f: i64, dir: i64, mode: u8| -> Option<(i64, i64)> {
            let n = f + dir;
            if n > hi {
                return match mode {
                    0 => None,
                    1 => Some((lo, 1)),
                    _ => Some(((hi - 1).max(lo), -1)),
                };
            }
            if n < lo {
                return match mode {
                    0 => None,
                    1 => Some((hi, dir)),
                    _ => Some(((lo + 1).min(hi), 1)),
                };
            }
            Some((n, dir))
        };
        let Some((nxt, _)) = advance(self.frame, self.play_dir, self.loop_mode) else {
            self.stop();
            return;
        };
        let a = self.a.as_ref().unwrap();
        let off = self.b_offset();
        let ready = self.ready(a, nxt) && (!self.b_active() || self.ready(self.b.as_ref().unwrap(), nxt + off));
        if !ready && self.wait_cache {
            self.waiting = true;
            // l'horloge attend : pas de saut de frame
            self.play_clock = Instant::now() - std::time::Duration::from_secs_f64(self.play_shown as f64 / fps);
            return;
        }
        self.waiting = false;
        // temps réel : on rattrape le retard en sautant des frames si « attendre le cache » est décoché
        let mut steps = 1;
        if !self.wait_cache {
            steps = (due - self.play_shown).max(1);
        }
        let (mut f, mut dir) = (self.frame, self.play_dir);
        for _ in 0..steps {
            match advance(f, dir, self.loop_mode) {
                Some((n, d)) => {
                    f = n;
                    dir = d;
                }
                None => break,
            }
        }
        self.play_dir = dir;
        self.frame = f;
        self.play_shown = due;
        self.fps_count += 1;
        if self.fps_count.is_multiple_of(12) || f == lo {
            self.request();
        }
        let el = self.fps_t0.elapsed().as_secs_f64();
        if el > 1.0 {
            self.real_fps = self.fps_count as f64 / el;
            self.fps_t0 = Instant::now();
            self.fps_count = 0;
        }
    }

    // ============================================================ son
    /// Lance le décodage du son d'un clip QuickTime (une fois par clip).
    fn ensure_audio(&mut self, which: usize) {
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
        let Some(c) = c else { return };
        let Some(m) = &c.shared.movie else { return };
        if m.audio.is_none() || self.audio_tracks.contains_key(&c.shared.uid) {
            return;
        }
        let uid = c.shared.uid;
        self.audio_tracks.insert(uid, None);
        // on ne garde que les pistes des clips encore chargés
        let keep: Vec<u64> = [self.a.as_ref(), self.b.as_ref()].into_iter().flatten().map(|c| c.shared.uid).collect();
        self.audio_tracks.retain(|k, _| keep.contains(k));
        let path = c.seq.movie_path.clone();
        let rate = self.audio.rate;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let t = crate::audio::decode(&path, rate).ok().map(Arc::new);
            let _ = tx.send(BgMsg::Audio(uid, t));
        });
    }

    /// Clip dont on joue le son (A, ou B si choisi et chargé).
    pub fn audio_clip(&self) -> Option<usize> {
        if self.audio_src == 2 && self.b.is_some() && self.b_active() {
            Some(1)
        } else if self.a.is_some() {
            Some(0)
        } else {
            None
        }
    }

    /// Cale le son sur l'image : joue pendant la lecture avant à vitesse normale, sinon silence.
    pub fn update_audio(&mut self) {
        let which = self.audio_clip();
        if let Some(w) = which {
            self.ensure_audio(w);
        }
        let c = which.and_then(|w| if w == 0 { self.a.as_ref() } else { self.b.as_ref() });
        let track = c.and_then(|c| self.audio_tracks.get(&c.shared.uid).cloned().flatten());
        self.audio.set_track(track.clone());
        self.audio.set_volume(self.volume);
        let (Some(c), Some(_)) = (c, track) else { return };
        let movie_fps = c.shared.movie.as_ref().map(|m| m.fps).unwrap_or(0.0);
        // le son n'est joué qu'à la cadence du film (sinon il serait décalé en permanence)
        let same_speed = movie_fps > 0.0 && (self.fps() - movie_fps).abs() < 0.01;
        if !self.audio_on || !self.playing || self.waiting || self.play_dir < 0 || !same_speed {
            self.audio.pause();
            return;
        }
        let f = self.frame + if which == Some(1) { self.b_offset() } else { 0 };
        let secs = (f - 1) as f64 / movie_fps;
        self.audio.play_at(secs, 0.12);
    }

    pub fn set_mode(&mut self, m: Mode) {
        log::info!("mode {:?}", m);
        let m = if self.b.is_none() { Mode::A } else { m };
        if self.b.is_some() {
            self.cmp_restore = None;
        }
        if m == Mode::Wipe && self.mode != Mode::Wipe {
            self.center_wipe();
        }
        if (m == Mode::Side) != (self.mode == Mode::Side) {
            self.need_fit = true;
        }
        self.mode = m;
        self.request();
    }

    /// Image d'un slot pour la frame : (image, texte si manquante).
    pub fn image_for(&self, which: usize, f: i64) -> (Option<Arc<Frame>>, Option<String>) {
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
        let Some(c) = c else { return (None, None) };
        let f = c.shared.map(f);
        if !c.shared.has(f) || c.shared.error(f).is_some() {
            if c.seq.kind == SeqKind::Images && (f < c.first() || f > c.last()) {
                return (None, Some(crate::tf!("HORS PLAGE\n{f}", "OUT OF RANGE\n{f}")));
            }
            let mut reason = c.shared.error(f);
            if c.seq.kind == SeqKind::Images && c.seq.empty_files.contains(&f) {
                reason = Some(crate::i18n::tr("fichier vide / tronqué").into());
            }
            return (
                None,
                Some(crate::tf!(
                    "FRAME MANQUANTE\n{f}{}",
                    "MISSING FRAME\n{f}{}",
                    reason.map(|r| format!("\n{r}")).unwrap_or_default()
                )),
            );
        }
        (self.cache.get(&c.shared, &c.var(), f), None)
    }

    pub fn refresh_timeline(&mut self) {
        self.timeline.first = self.first;
        self.timeline.last = self.last;
        self.timeline.frame = self.frame;
        self.timeline.inp = self.inp;
        self.timeline.out = self.out;
        if self.tl_refresh.elapsed().as_millis() < 150 {
            return;
        }
        self.tl_refresh = Instant::now();
        self.timeline.cached =
            self.a.as_ref().map(|a| self.cache.cached_frames(&a.shared, &a.var())).unwrap_or_default();
        let off = self.b_offset();
        self.timeline.cached_b = self
            .b
            .as_ref()
            .map(|b| self.cache.cached_frames(&b.shared, &b.var()).into_iter().map(|f| f - off).collect())
            .unwrap_or_default();
        if let Some(a) = &self.a {
            for f in a.shared.bad_frames() {
                self.timeline.missing.insert(f);
            }
            if a.shared.is_movie() {
                self.last = a.last();
            }
        }
        if self.a.as_ref().map(|a| a.shared.is_still()).unwrap_or(false) {
            self.fit_range();
        }
    }

    /// Plage de lecture : celle de A, ou celle de B (recalée) quand A est une image fixe.
    pub fn fit_range(&mut self) {
        let Some(a) = &self.a else { return };
        let (mut first, mut last) = (a.first(), a.last());
        if a.shared.is_still() {
            if let Some(b) = self.b.as_ref().filter(|b| !b.shared.is_still()) {
                let off = self.b_offset();
                first = b.first() - off;
                last = b.last() - off;
            }
        }
        if (first, last) != (self.first, self.last) {
            self.first = first;
            self.last = last;
            self.frame = self.frame.clamp(first, last);
        }
    }

    // ============================================================ correction couleur
    /// Correction couleur du slot (None = coupée, slot non coché ou valeurs neutres).
    pub fn grade_for(&self, which: usize) -> Option<crate::color::Grade> {
        (self.cc_on && self.cc_slots[which.min(1)] && !self.cc.is_identity()).then_some(self.cc)
    }

    pub fn save_cc(&mut self) {
        let g = self.cc;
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
        self.settings.set("cc/a", self.cc_slots[0]);
        self.settings.set("cc/b", self.cc_slots[1]);
    }

    // ============================================================ notes / annotations
    pub fn load_notes_ui(&mut self, path: &Path) {
        let n = self.store.notes(path);
        self.note_text = n.note.clone();
        self.note_dirty = None;
        self.timeline.annotated = n.frames.keys().copied().collect();
    }

    pub fn notes_path(&self) -> Option<PathBuf> {
        self.a.as_ref().map(|a| a.version.path.clone())
    }

    pub fn add_shape(&mut self, s: Shape) {
        let Some(p) = self.notes_path() else { return };
        let f = self.frame;
        let n = self.store.notes(&p);
        n.add(f, s);
        self.timeline.annotated = n.frames.keys().copied().collect();
    }
    pub fn undo_shape(&mut self) {
        let Some(p) = self.notes_path() else { return };
        let f = self.frame;
        let n = self.store.notes(&p);
        n.undo(f);
        self.timeline.annotated = n.frames.keys().copied().collect();
    }
    pub fn clear_shapes(&mut self) {
        let Some(p) = self.notes_path() else { return };
        let f = self.frame;
        let n = self.store.notes(&p);
        n.clear(f);
        self.timeline.annotated = n.frames.keys().copied().collect();
    }
    /// Efface les annotations de toutes les frames de la version (la note et le statut restent).
    pub fn clear_all_shapes(&mut self) {
        let Some(p) = self.notes_path() else { return };
        let n = self.store.notes(&p);
        if !n.frames.is_empty() {
            n.frames.clear();
            n.save();
        }
        self.timeline.annotated = n.frames.keys().copied().collect();
    }
    pub fn jump_annot(&mut self, d: i64) {
        let Some(p) = self.notes_path() else { return };
        let fr: Vec<i64> = self.store.notes(&p).frames.keys().copied().collect();
        if fr.is_empty() {
            return;
        }
        let cand: Vec<i64> =
            fr.iter().copied().filter(|f| if d > 0 { *f > self.frame } else { *f < self.frame }).collect();
        let t = if d > 0 {
            cand.first().copied().unwrap_or(fr[0])
        } else {
            cand.last().copied().unwrap_or(*fr.last().unwrap())
        };
        self.set_frame(t);
    }
    pub fn save_note(&mut self) {
        if let Some(p) = self.notes_path() {
            let t = self.note_text.clone();
            let n = self.store.notes(&p);
            if n.note != t {
                n.note = t;
                n.save();
            }
        }
        self.note_dirty = None;
    }

    // ============================================================ pipette
    /// Pipette sur un ou deux slots (superposition / différence : A et B au même endroit).
    pub fn update_probes(&mut self, pts: Vec<(f32, f32, usize)>) {
        self.probe_last = pts.clone();
        let blocks: Vec<String> =
            pts.iter().map(|(x, y, w)| self.probe_block(*x, *y, *w)).filter(|t| !t.is_empty()).collect();
        self.probe_text = blocks.join("\n");
    }

    /// Valeurs d'un pixel : ligne coordonnées, ligne source, ligne affichée.
    fn probe_block(&mut self, x: f32, y: f32, which: usize) -> String {
        let tag = if which == 0 { "A" } else { "B" };
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
        let Some(c) = c else { return String::new() };
        let Some(img) = self.shown[which].clone() else {
            return String::new();
        };
        let (xi, yi) = (x.floor() as i64, y.floor() as i64);
        if xi < 0 || yi < 0 || xi >= img.w as i64 || yi >= img.h as i64 {
            return crate::tf!("{tag}  x {xi}  y {yi}  (hors image)", "{tag}  x {xi}  y {yi}  (outside image)");
        }
        let px = img.pixel(xi as u32, yi as u32);
        // cache 8 bits : l'image est déjà convertie pour l'écran
        let d = if img.baked { [px[0], px[1], px[2]] } else { config().apply(&c.transform, [px[0], px[1], px[2]]) };
        let disp = crate::tf!(
            "affiché {:3} {:3} {:3}",
            "displayed {:3} {:3} {:3}",
            (d[0].clamp(0.0, 1.0) * 255.0).round() as i32,
            (d[1].clamp(0.0, 1.0) * 255.0).round() as i32,
            (d[2].clamp(0.0, 1.0) * 255.0).round() as i32
        );
        let frame = self.frame + if which == 1 { self.b_offset() } else { 0 };
        let mut src = String::new();
        // valeurs exactes déjà en mémoire : image 8 bits, ou EXR tout en demi-flottant (cache flottant)
        let exact = !img.baked
            && match &img.pixels {
                crate::readers::Pixels::U8(_) => true,
                crate::readers::Pixels::F16(_) | crate::readers::Pixels::Rgb16(_) => {
                    c.kind == FileKind::Exr && c.exr_half
                }
                crate::readers::Pixels::Yuv(_) => false,
            };
        if exact && c.seq.kind == SeqKind::Images {
            let fl = matches!(img.pixels, crate::readers::Pixels::F16(_) | crate::readers::Pixels::Rgb16(_));
            let g = if crate::i18n::en() { "G" } else { "V" };
            src = if fl {
                format!("R {:7.4}  {g} {:7.4}  B {:7.4}  A {:7.4}", px[0], px[1], px[2], px[3])
            } else {
                format!(
                    "R {:5}  {g} {:5}  B {:5}  A {:5}",
                    (px[0] * 255.0).round(),
                    (px[1] * 255.0).round(),
                    (px[2] * 255.0).round(),
                    (px[3] * 255.0).round()
                )
            };
        } else if c.seq.kind == SeqKind::Images && c.shared.has(frame) {
            let key = (c.shared.uid, c.layer.clone(), frame);
            match self.probe_cache.get(&key) {
                // une seule relecture de fichier à la fois (pendant la lecture, sinon une par image)
                None if self.probe_busy => src = "source …".into(),
                None => {
                    src = "source …".into();
                    self.probe_busy = true;
                    self.probe_cache.insert(key.clone(), None);
                    let path = c.seq.frames[&frame].clone();
                    let layer = c.layer.clone();
                    let tx = self.tx.clone();
                    let ctx = self.ctx.clone();
                    std::thread::spawn(move || {
                        let r = std::panic::catch_unwind(|| readers::read_source_f32(&path, layer.as_deref()))
                            .ok()
                            .and_then(|r| r.ok())
                            .map(|(w, h, v, fl)| Arc::new((w, h, v, fl)));
                        let _ = tx.send(BgMsg::Probe(key, r.or_else(|| Some(Arc::new((0, 0, vec![], false))))));
                        ctx.request_repaint();
                    });
                }
                Some(None) => src = "source …".into(),
                Some(Some(arr)) => {
                    let (w, h, data, is_float) = (&arr.0, &arr.1, &arr.2, arr.3);
                    if *w > 0 {
                        let sx = ((xi as f64 * *w as f64 / img.w as f64) as usize).min(*w as usize - 1);
                        let sy = ((yi as f64 * *h as f64 / img.h as f64) as usize).min(*h as usize - 1);
                        let i = (sy * *w as usize + sx) * 4;
                        let v = &data[i..i + 4];
                        src = if is_float {
                            format!(
                                "R {:7.4}  {g} {:7.4}  B {:7.4}  A {:7.4}",
                                v[0],
                                v[1],
                                v[2],
                                v[3],
                                g = if crate::i18n::en() { "G" } else { "V" }
                            )
                        } else {
                            format!(
                                "R {:5}  {g} {:5}  B {:5}  A {:5}",
                                (v[0] * 255.0).round(),
                                (v[1] * 255.0).round(),
                                (v[2] * 255.0).round(),
                                (v[3] * 255.0).round(),
                                g = if crate::i18n::en() { "G" } else { "V" }
                            )
                        };
                    }
                }
            }
        } else {
            src = format!(
                "R {:.4}  {g} {:.4}  B {:.4}  A {:.4}",
                px[0],
                px[1],
                px[2],
                px[3],
                g = if crate::i18n::en() { "G" } else { "V" }
            );
        }
        format!("{tag}  x {xi}  y {yi}\n{src}\n{disp}")
    }

    // ============================================================ session
    /// Disposition de l'interface : panneaux, largeurs, arborescence, fenêtre.
    pub fn save_layout(&mut self) {
        let st = &mut self.settings;
        st.set("layout/browser", self.show_browser);
        st.set("layout/notes", self.show_notes);
        st.set("layout/hud", self.hud);
        st.set("layout/hud_info", self.hud_info);
        st.set("view/annot_bar", self.show_annot_bar);
        st.set("layout/browser_w", (self.browser_w as f64).round());
        st.set("layout/notes_w", (self.notes_w as f64).round());
        let mut ex: Vec<String> = self.expanded.iter().cloned().collect();
        ex.sort();
        st.set("layout/expanded", serde_json::json!(ex));
        let mut cd: Vec<String> = self.collapsed_depts.iter().map(|(a, b)| format!("{a}|{b}")).collect();
        cd.sort();
        st.set("layout/collapsed_depts", serde_json::json!(cd));
        if let Some((pos, size, max)) = self.win_geom {
            st.set("layout/win_maximized", max);
            if !max {
                st.set("layout/win_x", pos[0].round() as f64);
                st.set("layout/win_y", pos[1].round() as f64);
                st.set("layout/win_w", size[0].round() as f64);
                st.set("layout/win_h", size[1].round() as f64);
            }
        }
        st.save();
    }

    pub fn save_session(&mut self) {
        let Some(a) = &self.a else { return };
        if a.version.shot.is_empty() {
            return;
        }
        let st = &mut self.settings;
        st.set("session/root", self.root_text.trim().trim_matches('"').to_string());
        st.set("session/shot", a.version.shot.clone());
        st.set("session/dept", a.version.dept.clone());
        st.set("session/version", a.version.name.clone());
        st.set("session/version_short", a.version.short());
        st.set("session/seq", a.seq.ext_upper());
        st.set("session/frame", self.frame);
        st.set("session/mode", self.mode.key());
        let b = self.b.as_ref();
        st.set("session/b_dept", b.map(|b| b.version.dept.clone()).unwrap_or_default());
        st.set("session/b_version", b.map(|b| b.version.name.clone()).unwrap_or_default());
        st.set("session/b_version_short", b.map(|b| b.version.short()).unwrap_or_default());
        st.set("session/b_seq", b.map(|b| b.seq.ext_upper()).unwrap_or_default());
        st.set("fps", self.fps_text.clone());
        st.save();
    }

    pub fn restore_session(&mut self) {
        self.restore_pending = false;
        let st = &self.settings;
        let root = self.root_text.trim().trim_matches('"').to_string();
        let shot_name = st.get_str("session/shot", "");
        if shot_name.is_empty()
            || scanner::norm_key(Path::new(&st.get_str("session/root", ""))) != scanner::norm_key(Path::new(&root))
        {
            return;
        }
        let Some(idx) = self.shots.iter().position(|s| s.name == shot_name) else { return };
        let mut shot = self.shots[idx].clone();
        scanner::scan_shot(&mut shot);
        self.scanning_shots.insert(shot_name.clone());
        self.on_shot_scanned(shot_name.clone(), shot);
        self.expanded.insert(shot_name.clone());
        let find = |app: &App, dept: &str, name: &str, short: &str| -> Option<Version> {
            let d = app.shot(&shot_name)?.dept(dept)?;
            d.versions
                .iter()
                .find(|x| !short.is_empty() && x.short() == short)
                .or_else(|| d.versions.iter().find(|x| x.name == name))
                .cloned()
        };
        let st = &self.settings;
        let (dept, name, short, seqx) = (
            st.get_str("session/dept", ""),
            st.get_str("session/version", ""),
            st.get_str("session/version_short", ""),
            st.get_str("session/seq", ""),
        );
        let (bdept, bname, bshort, bseqx) = (
            st.get_str("session/b_dept", ""),
            st.get_str("session/b_version", ""),
            st.get_str("session/b_version_short", ""),
            st.get_str("session/b_seq", ""),
        );
        let mode = Mode::from_key(&st.get_str("session/mode", "A"));
        let frame = st.get_i64("session/frame", 0);
        let v = find(self, &dept, &name, &short)
            .or_else(|| self.shot(&shot_name).and_then(|s| s.dept(&dept)).and_then(|d| d.versions.first().cloned()));
        let Some(v) = v else {
            self.selected = Some(Selection::Shot(shot_name));
            return;
        };
        let pick = |app: &mut App, v: &Version, ext: &str| -> Option<Arc<Sequence>> {
            app.ensure_scanned(&v.shot, &v.key());
            let v2 = app.version(&v.shot, &v.key())?.clone();
            if ext.is_empty() {
                None
            } else {
                v2.sequences.iter().find(|s| s.ext_upper() == ext).cloned()
            }
        };
        let seq = pick(self, &v, &seqx);
        self.load_version(&v, seq, true);
        if let Some(vb) = find(self, &bdept, &bname, &bshort) {
            if self.b.as_ref().map(|b| b.version.key()) != Some(vb.key()) {
                let sq = pick(self, &vb, &bseqx);
                self.set_b(Some(&vb), sq);
                self.b_enabled = self.b.is_some();
            }
        }
        if mode != self.mode {
            self.set_mode(mode);
        }
        self.set_frame(frame);
        self.selected = Some(Selection::Version(shot_name, v.key()));
        self.scroll_to_selected = true;
    }

    // ============================================================ diagnostic
    pub fn speed_diagnostic(&mut self) {
        let Some(a) = &self.a else {
            self.warn(crate::i18n::tr("Chargez d'abord une séquence d'images en A."));
            return;
        };
        if a.seq.kind != SeqKind::Images {
            self.warn(crate::i18n::tr("Chargez d'abord une séquence d'images en A."));
            return;
        }
        let cached = self.cache.cached_frames(&a.shared, &a.var());
        let frames: Vec<i64> = a.seq.frames.keys().copied().filter(|f| a.shared.has(*f)).collect();
        let mut fresh: Vec<i64> = frames.iter().copied().filter(|f| !cached.contains(f)).collect();
        if fresh.is_empty() {
            fresh = frames.clone();
        }
        let step = (fresh.len() / 12).max(1);
        let mut pick: Vec<i64> = fresh.iter().step_by(step).take(12).copied().collect();
        if pick.len() < 2 {
            pick = frames.iter().take(12).copied().collect();
        }
        let paths: Vec<PathBuf> = pick.iter().map(|f| a.seq.frames[f].clone()).collect();
        let layer = a.layer.clone();
        let workers = self.cache.n_workers;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        self.dialog = Some(Dialog {
            title: APP_NAME.into(),
            body: crate::tf!(
                "Diagnostic en cours sur {} images de {}…",
                "Running diagnostic on {} images of {}…",
                paths.len(),
                a.label()
            ),
        });
        std::thread::spawn(move || {
            let r = (|| -> Result<String, String> {
                use std::time::Instant;
                let half = (paths.len() / 2).max(1);
                let t = Instant::now();
                let mut nb = 0usize;
                for p in &paths[..half] {
                    nb += std::fs::read(p).map_err(|e| e.to_string())?.len();
                }
                let dt = t.elapsed().as_secs_f64();
                let seq_mbs = nb as f64 / dt / 1048576.0;
                let seq_ms = 1000.0 * dt / half as f64;
                let size_mb = nb as f64 / half as f64 / 1048576.0;
                let rest: Vec<PathBuf> = if paths.len() > half { paths[half..].to_vec() } else { paths.clone() };
                let t = Instant::now();
                let pool = rayon::ThreadPoolBuilder::new().num_threads(workers.min(rest.len()).max(1)).build().unwrap();
                let nb: usize = pool.install(|| {
                    use rayon::prelude::*;
                    rest.par_iter().map(|p| std::fs::read(p).map(|b| b.len()).unwrap_or(0)).sum()
                });
                let dt = t.elapsed().as_secs_f64();
                let par_mbs = nb as f64 / dt / 1048576.0;
                let bytes = std::fs::read(&paths[0]).map_err(|e| e.to_string())?;
                let _ = readers::decode_image(&bytes, &paths[0], layer.as_deref(), false)?;
                let t = Instant::now();
                let mut fr = None;
                for _ in 0..3 {
                    fr = Some(readers::decode_image(&bytes, &paths[0], layer.as_deref(), false)?);
                }
                let dec_ms = 1000.0 * t.elapsed().as_secs_f64() / 3.0;
                let fr = fr.unwrap();
                let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
                let cpu_ips = workers.min(cores) as f64 * 1000.0 / dec_ms.max(1e-3);
                let net_ips = par_mbs / size_mb.max(1e-6);
                let best = cpu_ips.min(net_ips);
                let neck = if net_ips < cpu_ips {
                    crate::i18n::tr("le RÉSEAU (lecture des fichiers)")
                } else {
                    crate::i18n::tr("le PROCESSEUR (décodage)")
                };
                Ok(crate::tf!("Image : {}×{}, {:.1} Mo par fichier\n\nRéseau : {:.0} Mo/s un fichier à la fois ({:.0} ms/image), {:.0} Mo/s en parallèle → {:.1} img/s max\nDécodage (en mémoire) : {:.0} ms/image (sur un cœur)\nConversion couleur : sur la carte graphique (0 ms)\nProcesseur : {} cœurs, {} lecteurs → {:.1} img/s max\n\nDébit attendu ≈ {:.1} img/s. Facteur limitant : {}.\n\nLe réseau est mesuré sur des images pas encore en cache ; si Windows les a déjà lues récemment, la mesure peut être optimiste.", "Image: {}×{}, {:.1} MB per file\n\nNetwork: {:.0} MB/s one file at a time ({:.0} ms/image), {:.0} MB/s in parallel → {:.1} img/s max\nDecoding (in memory): {:.0} ms/image (on one core)\nColour conversion: on the graphics card (0 ms)\nCPU: {} cores, {} readers → {:.1} img/s max\n\nExpected throughput ≈ {:.1} img/s. Limiting factor: {}.\n\nThe network is measured on images not yet cached; if Windows read them recently, the measurement may be optimistic.",
                    fr.w, fr.h, size_mb, seq_mbs, seq_ms, par_mbs, net_ips, dec_ms, cores, workers, cpu_ips, best, neck
                ))
            })();
            let _ = tx.send(BgMsg::Diag(r));
            ctx.request_repaint();
        });
    }
}

fn role(dept: &str) -> Role {
    pipeline::current().role(dept)
}
