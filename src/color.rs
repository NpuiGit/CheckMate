//! Gestion couleur : données OCIO précalculées (studio-config ACES) appliquées sur la carte graphique.
//!
//! Config intégrée (`assets/ocio_bake.bin`, voir tools/bake_ocio.py) ou config OCIO externe (fichier .ocio,
//! variable OCIO) : celle-ci est lue par OpenColorIO et échantillonnée dans les mêmes courbes et LUT 3D
//! (`color_ocio.rs`), si bien que l'affichage suit le même chemin dans les deux cas.
//!
//! Chaîne de la config intégrée :
//!   entrée  : lin = M_in · courbe_in(code)
//!   view    : matrice (Un-tone-mapped, Video) ou LUT 3D ACES 2.0 (ACEScct -> XYZ, stockée en |v|^(1/2.4))
//!   écran   : code = courbe_disp(M_disp · xyz)  (miroir pour les négatifs)
//!   écrans non séparables (HLG) : LUT 3D complète ACEScct -> code écran.

use half::f16;
use rayon::prelude::*;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

static BAKE_BYTES: &[u8] = include_bytes!("../assets/ocio_bake.bin");

#[cfg(feature = "ocio")]
#[path = "color_ocio.rs"]
mod ocio_config;

#[derive(Deserialize, Clone, Debug)]
pub struct CsInfo {
    pub name: String,
    pub aliases: Vec<String>,
    pub encoding: String,
    pub curve: i32,
    pub matrix: [[f64; 3]; 3],
    pub raw: bool,
}

#[derive(Deserialize, Clone, Debug)]
pub struct ViewInfo {
    pub name: String,
    pub raw: bool,
    #[serde(default)]
    pub vt_kind: String,
    #[serde(default)]
    pub vt_matrix: Option<[[f64; 3]; 3]>,
    #[serde(default)]
    pub lut: Option<usize>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct DisplayInfo {
    pub name: String,
    /// présent dans le bake OCIO, pas encore utilisé
    #[allow(dead_code)]
    pub hdr: bool,
    pub xmax: f64,
    pub matrix: [[f64; 3]; 3],
    pub curve: i32,
    pub views: Vec<ViewInfo>,
}

#[derive(Deserialize)]
struct CurveMeta {
    lo: f64,
    hi: f64,
    offset: usize,
}
#[derive(Deserialize)]
struct LutMeta {
    n: usize,
    offset: usize,
}

#[derive(Deserialize)]
struct Header {
    config: String,
    curve_n: usize,
    curves: Vec<CurveMeta>,
    luts: Vec<LutMeta>,
    colorspaces: Vec<CsInfo>,
    displays: Vec<DisplayInfo>,
    identity: Vec<[String; 3]>,
    default_display: String,
    default_view: String,
    ap0_to_ap1: [[f64; 3]; 3],
}

pub struct Curve {
    pub lo: f32,
    pub hi: f32,
    pub data: Vec<f32>,
}

pub struct Lut3d {
    pub n: usize,
    /// RGB f16, ordre R le plus rapide puis G puis B
    pub data: Vec<u16>,
}

pub struct ColorConfig {
    pub config_name: String,
    pub curve_n: usize,
    pub curves: Vec<Curve>,
    /// LUT 3D : toutes remplies pour la config intégrée, calculées à la première demande pour une config OCIO
    luts: Vec<OnceLock<Lut3d>>,
    pub colorspaces: Vec<CsInfo>,
    pub displays: Vec<DisplayInfo>,
    identity: Vec<[String; 3]>,
    pub default_display: String,
    pub default_view: String,
    pub ap0_to_ap1: [[f32; 3]; 3],
    lookup: HashMap<String, usize>,
    /// config OCIO externe : de quoi calculer les conversions et les LUT
    #[cfg(feature = "ocio")]
    ocio: Option<ocio_config::Backend>,
}

/// Config couleur choisie dans les réglages (Réglages > Général > Config couleur), lue au lancement.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// config ACES studio précalculée, intégrée à l'exe
    Builtin,
    /// fichier désigné par la variable d'environnement OCIO
    Env,
    /// fichier .ocio choisi (ou config intégrée à OCIO : « ocio://studio-config-latest »…)
    File(String),
}

pub const SETTING_SOURCE: &str = "color/config";
pub const SETTING_FILE: &str = "color/config_file";

impl Source {
    pub fn from_settings(s: &crate::settings::Settings) -> Source {
        match s.get_str(SETTING_SOURCE, "builtin").as_str() {
            "env" => Source::Env,
            "file" => Source::File(s.get_str(SETTING_FILE, "")),
            _ => Source::Builtin,
        }
    }
    pub fn key(&self) -> &'static str {
        match self {
            Source::Builtin => "builtin",
            Source::Env => "env",
            Source::File(_) => "file",
        }
    }
}

/// Résultat du chargement de la config, affiché dans les réglages.
#[derive(Clone, Debug)]
pub struct Status {
    /// config demandée
    pub source: Source,
    /// fichier lu (config externe), vide pour la config intégrée
    pub path: String,
    /// erreur de chargement : la config intégrée est alors utilisée
    pub error: Option<String>,
}

static CONFIG: OnceLock<ColorConfig> = OnceLock::new();
static STATUS: OnceLock<Status> = OnceLock::new();

fn builtin() -> ColorConfig {
    ColorConfig::load(BAKE_BYTES).expect("données couleur intégrées illisibles")
}

/// Charge la config couleur demandée, une fois, au lancement (avant le premier appel à `config()`).
/// En cas d'erreur, la config intégrée est utilisée et l'erreur est gardée dans `status()`.
pub fn init(source: Source) {
    if CONFIG.get().is_some() {
        return;
    }
    let mut status = Status { source: source.clone(), path: String::new(), error: None };
    let path = match &source {
        Source::Builtin => None,
        Source::Env => match std::env::var("OCIO") {
            Ok(p) if !p.trim().is_empty() => Some(p.trim().to_string()),
            _ => {
                status.error = Some(crate::i18n::tr("variable d'environnement OCIO non définie").into());
                None
            }
        },
        Source::File(p) if p.trim().is_empty() => {
            status.error = Some(crate::i18n::tr("aucun fichier .ocio choisi").into());
            None
        }
        Source::File(p) => Some(p.trim().to_string()),
    };
    let cfg = match path {
        None => builtin(),
        Some(p) => {
            status.path = p.clone();
            match load_external(&p) {
                Ok(c) => {
                    log::info!("config OCIO externe : {p} ({})", c.config_name);
                    c
                }
                Err(e) => {
                    log::error!("config OCIO {p} illisible, config intégrée utilisée : {e}");
                    status.error = Some(e);
                    builtin()
                }
            }
        }
    };
    let external = cfg.is_external();
    if CONFIG.set(cfg).is_ok() {
        let _ = STATUS.set(status);
        if external {
            #[cfg(feature = "ocio")]
            ocio_config::warm_up();
        }
    }
}

#[cfg(feature = "ocio")]
fn load_external(path: &str) -> Result<ColorConfig, String> {
    ocio_config::load(path)
}
#[cfg(not(feature = "ocio"))]
fn load_external(_path: &str) -> Result<ColorConfig, String> {
    Err(crate::i18n::tr("cette version de CheckMate est compilée sans OpenColorIO").into())
}

/// Version d'OpenColorIO intégrée, si elle l'est (configs externes possibles).
pub fn ocio_version() -> Option<String> {
    #[cfg(feature = "ocio")]
    return Some(crate::ocio::version());
    #[cfg(not(feature = "ocio"))]
    None
}

/// Config chargée au lancement et éventuelle erreur.
pub fn status() -> &'static Status {
    STATUS.get_or_init(|| Status { source: Source::Builtin, path: String::new(), error: None })
}

pub fn config() -> &'static ColorConfig {
    CONFIG.get_or_init(builtin)
}

fn m32(m: &[[f64; 3]; 3]) -> [[f32; 3]; 3] {
    let mut o = [[0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = m[i][j] as f32;
        }
    }
    o
}
pub fn mat_mul(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut o = [[0f32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    o
}
#[inline]
fn mv(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}
const IDENT: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

const CS_KEYS: [&str; 9] = [
    "colorspace",
    "oiio:ColorSpace",
    "ColorSpace",
    "nuke/colorspace",
    "exr/colorspace",
    "nuke/input/colorspace",
    "interim.color.space",
    "ocio:colorspace",
    "colorSpace",
];
const SYNONYMS: [(&str, &str); 15] = [
    ("linear", "Linear Rec.709 (sRGB)"),
    ("lin_srgb", "Linear Rec.709 (sRGB)"),
    ("scene_linear", "ACEScg"),
    ("lin_rec709", "Linear Rec.709 (sRGB)"),
    ("srgb", "sRGB Encoded Rec.709 (sRGB)"),
    ("srgb_texture", "sRGB Encoded Rec.709 (sRGB)"),
    ("rec709", "Gamma 2.4 Encoded Rec.709"),
    ("acescg", "ACEScg"),
    ("lin_ap1", "ACEScg"),
    ("aces", "ACES2065-1"),
    ("lin_ap0", "ACES2065-1"),
    ("acescct", "ACEScct"),
    ("raw", "Raw"),
    ("data", "Raw"),
    ("none", "Raw"),
];
const KNOWN_CHROMA: [(&str, [f32; 8]); 5] = [
    ("ACEScg", [0.713, 0.293, 0.165, 0.830, 0.128, 0.044, 0.32168, 0.33767]),
    ("ACES2065-1", [0.7347, 0.2653, 0.0, 1.0, 0.0001, -0.077, 0.32168, 0.33767]),
    ("Linear Rec.709 (sRGB)", [0.64, 0.33, 0.30, 0.60, 0.15, 0.06, 0.3127, 0.3290]),
    ("Linear P3-D65", [0.680, 0.320, 0.265, 0.690, 0.150, 0.060, 0.3127, 0.3290]),
    ("Linear Rec.2020", [0.708, 0.292, 0.170, 0.797, 0.131, 0.046, 0.3127, 0.3290]),
];
const MOVIE_TRC: [(&str, &str); 10] = [
    ("IEC61966_2_1", "sRGB Encoded Rec.709 (sRGB)"),
    ("IEC61966-2-1", "sRGB Encoded Rec.709 (sRGB)"),
    ("BT709", "Gamma 2.4 Encoded Rec.709"),
    ("SMPTE170M", "Gamma 2.4 Encoded Rec.709"),
    ("GAMMA22", "Gamma 2.2 Encoded Rec.709"),
    ("LINEAR", "Linear Rec.709 (sRGB)"),
    ("BT470M", "Gamma 2.2 Encoded Rec.709"),
    ("SMPTE240M", "Gamma 2.4 Encoded Rec.709"),
    ("BT2020_10", "Gamma 2.4 Encoded Rec.709"),
    ("BT2020_12", "Gamma 2.4 Encoded Rec.709"),
];

/// Métadonnées utiles à la détection du color space.
#[derive(Clone, Debug, Default)]
pub struct Meta {
    pub text: Vec<(String, String)>,
    pub chromaticities: Option<[f32; 8]>,
    pub aces_container: bool,
    pub color_trc: String,
    /// rapport largeur / hauteur d'un pixel lu dans le fichier (anamorphique : 2, 1.8…)
    pub pixel_aspect: Option<f32>,
    /// timecode de départ lu dans le fichier [h, m, s, f] et frame à laquelle il correspond
    pub timecode: Option<[u32; 4]>,
    pub tc_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Exr,
    Ldr,
    /// Radiance .hdr : flottant linéaire, primaires Rec.709
    Hdr,
    Movie,
}

impl ColorConfig {
    fn load(bytes: &[u8]) -> Result<Self, String> {
        if &bytes[..8] != b"CMOCIO1\0" {
            return Err("signature".into());
        }
        let rd = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap()) as usize;
        let (hl, raw_len, comp_len) = (rd(8), rd(12), rd(16));
        let hdr: Header = serde_json::from_slice(&bytes[20..20 + hl]).map_err(|e| e.to_string())?;
        let blob = miniz_oxide::inflate::decompress_to_vec_zlib(&bytes[20 + hl..20 + hl + comp_len])
            .map_err(|e| format!("{e:?}"))?;
        if blob.len() != raw_len {
            return Err("taille".into());
        }
        let curves = hdr
            .curves
            .iter()
            .map(|c| Curve {
                lo: c.lo as f32,
                hi: c.hi as f32,
                data: blob[c.offset..c.offset + hdr.curve_n * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b))
                    .collect(),
            })
            .collect();
        let luts = hdr
            .luts
            .iter()
            .map(|l| {
                let n = l.n * l.n * l.n * 3;
                OnceLock::from(Lut3d {
                    n: l.n,
                    data: blob[l.offset..l.offset + n * 2]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|b| u16::from_le_bytes(*b))
                        .collect(),
                })
            })
            .collect();
        let lookup = build_lookup(&hdr.colorspaces, &[]);
        Ok(ColorConfig {
            config_name: hdr.config,
            curve_n: hdr.curve_n,
            curves,
            luts,
            colorspaces: hdr.colorspaces,
            displays: hdr.displays,
            identity: hdr.identity,
            default_display: hdr.default_display,
            default_view: hdr.default_view,
            ap0_to_ap1: m32(&hdr.ap0_to_ap1),
            lookup,
            #[cfg(feature = "ocio")]
            ocio: None,
        })
    }

    /// Vrai pour une config OCIO externe (fichier .ocio ou variable OCIO).
    pub fn is_external(&self) -> bool {
        #[cfg(feature = "ocio")]
        return self.ocio.is_some();
        #[cfg(not(feature = "ocio"))]
        false
    }

    pub fn lut_count(&self) -> usize {
        self.luts.len()
    }

    /// LUT 3D n° `i` (calculée à la première demande pour une config externe).
    pub fn lut(&self, i: usize) -> &Lut3d {
        self.luts[i].get_or_init(|| {
            #[cfg(feature = "ocio")]
            if let Some(b) = &self.ocio {
                return b.build_lut(i);
            }
            unreachable!("LUT {i} absente de la config intégrée")
        })
    }

    pub fn colorspace_names(&self) -> Vec<String> {
        self.colorspaces.iter().map(|c| c.name.clone()).collect()
    }
    pub fn display_names(&self) -> Vec<String> {
        self.displays.iter().map(|d| d.name.clone()).collect()
    }
    pub fn display(&self, name: &str) -> Option<&DisplayInfo> {
        self.displays.iter().find(|d| d.name == name)
    }
    pub fn views(&self, display: &str) -> Vec<String> {
        self.display(display).map(|d| d.views.iter().map(|v| v.name.clone()).collect()).unwrap_or_default()
    }
    pub fn cs(&self, name: &str) -> Option<&CsInfo> {
        self.lookup.get(&name.to_lowercase()).map(|&i| &self.colorspaces[i])
    }
    pub fn default_view_for(&self, display: &str) -> String {
        let views = self.views(display);
        if display == self.default_display {
            return self.default_view.clone();
        }
        views.iter().find(|v| v.starts_with("ACES")).cloned().or_else(|| views.first().cloned()).unwrap_or_default()
    }
    pub fn untonemapped_view(&self, display: &str) -> Option<String> {
        self.views(display).into_iter().find(|v| {
            let l = v.to_lowercase();
            l.starts_with("un-tone-mapped") || l == "standard" || l == "video (colorimetric)"
        })
    }

    /// Nom de métadonnée -> nom de color space (ou None).
    pub fn resolve(&self, name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        if let Some(cs) = self.cs(name) {
            return Some(cs.name.clone());
        }
        let low = name.to_lowercase();
        let after = name.splitn(2, " - ").last().unwrap_or(name).to_string();
        let syn = |k: &str| SYNONYMS.iter().find(|(a, _)| *a == k).map(|(_, b)| b.to_string()).unwrap_or_default();
        for cand in [
            after.clone(),
            name.replace("Utility - ", ""),
            syn(&low),
            syn(&low.replace(' ', "_")),
            syn(&after.to_lowercase()),
        ] {
            if !cand.is_empty() {
                if let Some(cs) = self.cs(&cand) {
                    return Some(cs.name.clone());
                }
            }
        }
        None
    }

    pub fn is_display_referred(&self, name: &str) -> bool {
        let Some(cs) = self.cs(name) else { return false };
        match cs.encoding.as_str() {
            "sdr-video" | "hdr-video" => true,
            "scene-linear" | "log" | "data" => false,
            _ => {
                let l = name.to_lowercase();
                ["srgb encoded", "gamma", "rec.709", "rec709", "video"].iter().any(|t| l.contains(t))
                    && !l.contains("linear")
            }
        }
    }

    /// Retourne (color space, explication) depuis les métadonnées.
    pub fn detect(&self, meta: &Meta, kind: FileKind) -> (String, String) {
        if kind != FileKind::Movie {
            for k in CS_KEYS {
                let kl = k.to_lowercase();
                for (mk, mvv) in &meta.text {
                    let ml = mk.to_lowercase();
                    if ml == kl || ml.ends_with(&format!("/{kl}")) {
                        if let Some(r) = self.resolve(mvv) {
                            return (r, crate::tf!("métadonnée « {mk} = {mvv} »", "metadata “{mk} = {mvv}”"));
                        }
                    }
                }
            }
        }
        if meta.aces_container {
            if let Some(r) = self.resolve("ACES2065-1") {
                return (r, crate::i18n::tr("conteneur ACES (acesImageContainerFlag)").into());
            }
        }
        if let Some(c) = meta.chromaticities {
            for (nm, refc) in KNOWN_CHROMA {
                if c.iter().zip(refc.iter()).all(|(a, b)| (a - b).abs() <= 0.003) {
                    if let Some(r) = self.resolve(nm) {
                        return (r, crate::i18n::tr("primaires (chromaticities) de l'EXR").into());
                    }
                }
            }
        }
        if kind == FileKind::Movie {
            let trc = meta.color_trc.to_uppercase();
            if let Some((_, cs)) = MOVIE_TRC.iter().find(|(k, _)| *k == trc) {
                if let Some(r) = self.resolve(cs) {
                    return (r, format!("QuickTime color_trc = {trc}"));
                }
            }
        }
        let (def, tag) = match kind {
            FileKind::Exr => ("ACEScg", "EXR"),
            FileKind::Ldr => ("sRGB Encoded Rec.709 (sRGB)", "LDR"),
            FileKind::Hdr => ("Linear Rec.709 (sRGB)", "HDR"),
            FileKind::Movie => ("sRGB Encoded Rec.709 (sRGB)", "MOVIE"),
        };
        (
            self.resolve(def).or_else(|| self.fallback(kind)).unwrap_or_else(|| self.colorspaces[0].name.clone()),
            crate::tf!("défaut {tag} (aucune métadonnée)", "{tag} default (no metadata)"),
        )
    }

    /// Défaut d'une config externe sans les noms ACES habituels : rôle scene_linear pour les images
    /// flottantes, premier color space « sRGB » non linéaire pour les autres.
    fn fallback(&self, kind: FileKind) -> Option<String> {
        match kind {
            FileKind::Exr | FileKind::Hdr => self.cs("scene_linear").map(|c| c.name.clone()),
            FileKind::Ldr | FileKind::Movie => self
                .colorspaces
                .iter()
                .find(|c| {
                    let l = c.name.to_lowercase();
                    l.contains("srgb") && !l.contains("linear") && !c.raw
                })
                .map(|c| c.name.clone()),
        }
    }

    fn is_identity(&self, cs: &str, display: &str, view: &str) -> bool {
        self.identity.iter().any(|t| t[0] == cs && t[1] == display && t[2] == view)
    }

    /// Paramètres de conversion d'un color space d'entrée vers un écran / une view.
    pub fn transform(&self, cs: &str, display: &str, view: &str) -> Arc<ColorTransform> {
        #[cfg(feature = "ocio")]
        if let Some(b) = &self.ocio {
            return Arc::new(b.transform(self, cs, display, view));
        }
        let csi = self.cs(cs);
        let disp = self.display(display).or_else(|| self.displays.first()).unwrap();
        let vi = disp.views.iter().find(|v| v.name == view).or_else(|| disp.views.first()).unwrap();
        let mut t = ColorTransform::passthrough();
        let Some(csi) = csi else { return Arc::new(t) };
        if csi.raw || vi.raw || self.is_identity(&csi.name, &disp.name, &vi.name) {
            return Arc::new(t);
        }
        t.in_curve = csi.curve;
        if csi.curve >= 0 {
            let c = &self.curves[csi.curve as usize];
            t.in_lo = c.lo;
            t.in_hi = c.hi;
        }
        let m_in = m32(&csi.matrix);
        t.disp_curve = disp.curve;
        t.disp_xmax = disp.xmax as f32;
        let m_disp = m32(&disp.matrix);
        match vi.vt_kind.as_str() {
            "matrix" => {
                t.mode = 1;
                let m_vt = m32(vi.vt_matrix.as_ref().unwrap());
                t.m1 = mat_mul(&m_disp, &mat_mul(&m_vt, &m_in));
            }
            "lut" => {
                t.mode = 2;
                t.lut = vi.lut;
                t.m1 = mat_mul(&self.ap0_to_ap1, &m_in);
                t.m2 = m_disp;
            }
            _ => {
                t.mode = 3;
                t.lut = vi.lut;
                t.m1 = mat_mul(&self.ap0_to_ap1, &m_in);
            }
        }
        Arc::new(t)
    }

    #[inline]
    fn curve_eval(&self, idx: i32, lo: f32, hi: f32, x: f32) -> f32 {
        let c = &self.curves[idx as usize].data;
        let n = c.len();
        let t = ((x.clamp(lo, hi) - lo) / (hi - lo)) * (n - 1) as f32;
        let i = (t.floor() as usize).min(n - 2);
        let f = t - i as f32;
        c[i] * (1.0 - f) + c[i + 1] * f
    }

    #[inline]
    fn lut_eval(&self, idx: usize, x: [f32; 3]) -> [f32; 3] {
        let l = self.lut(idx);
        let n = l.n;
        let g = |r: usize, gg: usize, b: usize| -> [f32; 3] {
            let o = ((b * n + gg) * n + r) * 3;
            [
                f16::from_bits(l.data[o]).to_f32(),
                f16::from_bits(l.data[o + 1]).to_f32(),
                f16::from_bits(l.data[o + 2]).to_f32(),
            ]
        };
        let s = (n - 1) as f32;
        let p = [x[0].clamp(0.0, 1.0) * s, x[1].clamp(0.0, 1.0) * s, x[2].clamp(0.0, 1.0) * s];
        let i = [(p[0] as usize).min(n - 2), (p[1] as usize).min(n - 2), (p[2] as usize).min(n - 2)];
        let f = [p[0] - i[0] as f32, p[1] - i[1] as f32, p[2] - i[2] as f32];
        let c000 = g(i[0], i[1], i[2]);
        let c111 = g(i[0] + 1, i[1] + 1, i[2] + 1);
        let (fr, fg, fb) = (f[0], f[1], f[2]);
        let (w, c1, c2) = if fr > fg {
            if fg > fb {
                ([fr, fg, fb], g(i[0] + 1, i[1], i[2]), g(i[0] + 1, i[1] + 1, i[2]))
            } else if fr > fb {
                ([fr, fb, fg], g(i[0] + 1, i[1], i[2]), g(i[0] + 1, i[1], i[2] + 1))
            } else {
                ([fb, fr, fg], g(i[0], i[1], i[2] + 1), g(i[0] + 1, i[1], i[2] + 1))
            }
        } else if fb > fg {
            ([fb, fg, fr], g(i[0], i[1], i[2] + 1), g(i[0], i[1] + 1, i[2] + 1))
        } else if fb > fr {
            ([fg, fb, fr], g(i[0], i[1] + 1, i[2]), g(i[0], i[1] + 1, i[2] + 1))
        } else {
            ([fg, fr, fb], g(i[0], i[1] + 1, i[2]), g(i[0] + 1, i[1] + 1, i[2]))
        };
        let mut o = [0f32; 3];
        for k in 0..3 {
            o[k] = (1.0 - w[0]) * c000[k] + (w[0] - w[1]) * c1[k] + (w[1] - w[2]) * c2[k] + w[2] * c111[k];
        }
        o
    }

    /// Conversion CPU d'une valeur source -> valeur écran (0..1), identique au shader.
    pub fn apply(&self, t: &ColorTransform, rgb: [f32; 3]) -> [f32; 3] {
        self.apply_graded(t, rgb, None)
    }

    /// Comme `apply`, avec une correction colorimétrique appliquée aux valeurs linéaires d'entrée (comme le shader).
    pub fn apply_graded(&self, t: &ColorTransform, rgb: [f32; 3], grade: Option<&Grade>) -> [f32; 3] {
        if t.mode == 0 {
            return grade.map(|g| g.apply(rgb)).unwrap_or(rgb);
        }
        let lin = if t.in_curve >= 0 {
            [
                self.curve_eval(t.in_curve, t.in_lo, t.in_hi, rgb[0]),
                self.curve_eval(t.in_curve, t.in_lo, t.in_hi, rgb[1]),
                self.curve_eval(t.in_curve, t.in_lo, t.in_hi, rgb[2]),
            ]
        } else {
            rgb
        };
        let lin = grade.map(|g| g.apply(lin)).unwrap_or(lin);
        let disp = |v: [f32; 3]| -> [f32; 3] {
            if t.disp_curve < 0 {
                return v;
            }
            let mut o = [0f32; 3];
            for k in 0..3 {
                let u = (v[k].abs() / t.disp_xmax).clamp(0.0, 1.0).powf(0.25);
                o[k] = self.curve_eval(t.disp_curve, 0.0, 1.0, u).copysign(v[k]);
            }
            o
        };
        match t.mode {
            1 => disp(mv(&t.m1, lin)),
            2 => {
                let ap1 = mv(&t.m1, lin);
                let y = self.lut_eval(t.lut.unwrap(), [acescct(ap1[0]), acescct(ap1[1]), acescct(ap1[2])]);
                let xyz = [
                    y[0].abs().powf(2.4).copysign(y[0]),
                    y[1].abs().powf(2.4).copysign(y[1]),
                    y[2].abs().powf(2.4).copysign(y[2]),
                ];
                disp(mv(&t.m2, xyz))
            }
            _ => {
                let ap1 = mv(&t.m1, lin);
                self.lut_eval(t.lut.unwrap(), [acescct(ap1[0]), acescct(ap1[1]), acescct(ap1[2])])
            }
        }
    }
}

/// Table nom (minuscules) -> indice de color space : noms, alias, puis `extra` (rôles OCIO…) s'ils sont libres.
fn build_lookup(colorspaces: &[CsInfo], extra: &[(String, String)]) -> HashMap<String, usize> {
    let mut lookup = HashMap::new();
    for (i, cs) in colorspaces.iter().enumerate() {
        lookup.insert(cs.name.to_lowercase(), i);
    }
    for (i, cs) in colorspaces.iter().enumerate() {
        for a in &cs.aliases {
            lookup.entry(a.to_lowercase()).or_insert(i);
        }
    }
    for (k, target) in extra {
        if let Some(&i) = lookup.get(&target.to_lowercase()) {
            lookup.entry(k.to_lowercase()).or_insert(i);
        }
    }
    lookup
}

#[inline]
pub fn acescct(x: f32) -> f32 {
    if x <= 0.0078125 {
        10.540_237 * x + 0.072_905_53
    } else {
        (x.log2() + 9.72) / 17.52
    }
}

/// Conversion prête pour le GPU / le CPU.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorTransform {
    /// 0 lecture directe, 1 matrice + courbes, 2 LUT 3D de view, 3 LUT 3D complète
    pub mode: u32,
    pub in_curve: i32,
    pub in_lo: f32,
    pub in_hi: f32,
    pub disp_curve: i32,
    pub disp_xmax: f32,
    pub m1: [[f32; 3]; 3],
    pub m2: [[f32; 3]; 3],
    pub lut: Option<usize>,
}

impl ColorTransform {
    pub fn passthrough() -> Self {
        ColorTransform {
            mode: 0,
            in_curve: -1,
            in_lo: 0.0,
            in_hi: 1.0,
            disp_curve: -1,
            disp_xmax: 1.0,
            m1: IDENT,
            m2: IDENT,
            lut: None,
        }
    }
}

/// AOV de données (normales, position, profondeur, vecteurs, crypto…) : lus en Raw.
pub fn is_data_aov(layer: &str) -> bool {
    const DATA: [&str; 18] = [
        "n",
        "p",
        "pref",
        "z",
        "depth",
        "normal",
        "normals",
        "position",
        "uv",
        "st",
        "mv",
        "motion",
        "vector",
        "velocity",
        "id",
        "objectid",
        "materialid",
        "ao_raw",
    ];
    let name = layer.rsplit('/').next().unwrap_or("").to_lowercase();
    DATA.contains(&name.as_str())
        || ["crypto", "z", "depth", "motion", "velocity", "p_", "n_"].iter().any(|p| name.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loads_and_converts() {
        let c = config();
        assert!(c.colorspaces.len() > 40);
        let t = c.transform("ACEScg", "sRGB - Display", "Un-tone-mapped");
        let o = c.apply(&t, [0.18, 0.18, 0.18]);
        // 0.18 linéaire -> sRGB ≈ 0.461
        assert!((o[0] - 0.4613).abs() < 0.003, "{o:?}");
        let t = c.transform("ACEScg", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)");
        let o = c.apply(&t, [0.18, 0.18, 0.18]);
        assert!(o[0] > 0.3 && o[0] < 0.5, "{o:?}");
        assert_eq!(c.resolve("lin_srgb").as_deref(), Some("Linear Rec.709 (sRGB)"));
        assert_eq!(c.resolve("ACES - ACEScg").as_deref(), Some("ACEScg"));
        let t = c.transform("sRGB Encoded Rec.709 (sRGB)", "sRGB - Display", "Un-tone-mapped");
        assert_eq!(t.mode, 0);
    }
}

/// Cache 8 bits : la conversion couleur est faite au chargement, sur le processeur.
/// Même calcul que le shader (et que `apply`), accéléré par des tables : courbe d'entrée et ACEScct
/// indexées par les bits demi-flottants, LUT 3D en f32, courbes d'écran échantillonnées.
pub struct Baker {
    pub id: u64,
    t: ColorTransform,
    /// bits f16 -> valeur linéaire (courbe d'entrée appliquée)
    lin: Vec<f32>,
    /// bits f16 -> ACEScct (modes 2 / 3)
    cct: Vec<f32>,
    /// LUT 3D en f32
    lut: Vec<[f32; 3]>,
    lut_n: usize,
    /// courbe d'écran indexée par (|v|/xmax)^0.25
    disp: Vec<f32>,
    /// bits f16 -> alpha 8 bits
    alpha: Vec<u8>,
}

const TAB: usize = 4096;

impl Baker {
    pub fn get(t: &Arc<ColorTransform>) -> Arc<Baker> {
        use std::hash::{Hash, Hasher};
        static BAKERS: OnceLock<parking_lot::Mutex<HashMap<u64, Arc<Baker>>>> = OnceLock::new();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        format!("{t:?}").hash(&mut h);
        let id = h.finish() | 1;
        let map = BAKERS.get_or_init(|| parking_lot::Mutex::new(HashMap::new()));
        if let Some(b) = map.lock().get(&id) {
            return b.clone();
        }
        let b = Arc::new(Baker::build(t, id));
        map.lock().insert(id, b.clone());
        b
    }

    fn build(t: &ColorTransform, id: u64) -> Baker {
        let cfg = config();
        let f16s = || (0..=u16::MAX).map(|b| f16::from_bits(b).to_f32());
        let lin: Vec<f32> = f16s()
            .map(|x| if t.in_curve >= 0 && x.is_finite() { cfg.curve_eval(t.in_curve, t.in_lo, t.in_hi, x) } else { x })
            .collect();
        // ACEScct indexé par les 16 bits de poids fort du f32 (milieu de l'intervalle) : rapide et précis à ~0,2 %
        let cct: Vec<f32> = if t.mode >= 2 {
            (0..=u16::MAX)
                .map(|b| f32::from_bits(((b as u32) << 16) | 0x8000))
                .map(|x| if x.is_nan() { 0.0 } else { acescct(x) })
                .collect()
        } else {
            vec![]
        };
        let (lut, lut_n) = match t.lut {
            Some(i) if t.mode >= 2 => {
                let l = cfg.lut(i);
                (
                    l.data
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|p| {
                            [
                                f16::from_bits(p[0]).to_f32(),
                                f16::from_bits(p[1]).to_f32(),
                                f16::from_bits(p[2]).to_f32(),
                            ]
                        })
                        .collect(),
                    l.n,
                )
            }
            _ => (vec![], 0),
        };
        let mut lut: Vec<[f32; 3]> = lut;
        let disp = if t.disp_curve >= 0 {
            (0..=TAB).map(|i| cfg.curve_eval(t.disp_curve, 0.0, 1.0, i as f32 / TAB as f32)).collect()
        } else {
            vec![]
        };
        // mode 2 : la suite (puissance 2.4, matrice, courbe d'écran) est intégrée à la LUT -> sortie écran directe
        let fold = t.mode == 2;
        if fold {
            let tmp = Baker {
                id,
                t: t.clone(),
                lin: vec![],
                cct: vec![],
                lut: vec![],
                lut_n: 0,
                disp: disp.clone(),
                alpha: vec![],
            };
            for y in lut.iter_mut() {
                let xyz = y.map(|v| v.abs().powf(2.4).copysign(v));
                *y = tmp.disp_eval(mv(&t.m2, xyz)).map(|v| v.clamp(-0.5, 1.5));
            }
        }
        let alpha = f16s().map(|a| if a.is_nan() { 0 } else { (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8 }).collect();
        Baker { id, t: t.clone(), lin, cct, lut, lut_n, disp, alpha }
    }

    #[inline]
    fn table(tab: &[f32], u: f32) -> f32 {
        let x = u.clamp(0.0, 1.0) * TAB as f32;
        let i = (x as usize).min(TAB - 1);
        let f = x - i as f32;
        tab[i] + (tab[i + 1] - tab[i]) * f
    }

    #[inline]
    fn disp_eval(&self, v: [f32; 3]) -> [f32; 3] {
        if self.t.disp_curve < 0 {
            return v;
        }
        v.map(|x| Self::table(&self.disp, (x.abs() / self.t.disp_xmax).sqrt().sqrt()).copysign(x))
    }

    #[inline]
    fn lut_eval(&self, c: [f32; 3]) -> [f32; 3] {
        let n = self.lut_n;
        let s = (n - 1) as f32;
        let p = [c[0].clamp(0.0, 1.0) * s, c[1].clamp(0.0, 1.0) * s, c[2].clamp(0.0, 1.0) * s];
        let i = [(p[0] as usize).min(n - 2), (p[1] as usize).min(n - 2), (p[2] as usize).min(n - 2)];
        let (fr, fg, fb) = (p[0] - i[0] as f32, p[1] - i[1] as f32, p[2] - i[2] as f32);
        let g = |r: usize, gg: usize, b: usize| &self.lut[(b * n + gg) * n + r];
        let c000 = g(i[0], i[1], i[2]);
        let c111 = g(i[0] + 1, i[1] + 1, i[2] + 1);
        let (w, c1, c2) = if fr > fg {
            if fg > fb {
                ([fr, fg, fb], g(i[0] + 1, i[1], i[2]), g(i[0] + 1, i[1] + 1, i[2]))
            } else if fr > fb {
                ([fr, fb, fg], g(i[0] + 1, i[1], i[2]), g(i[0] + 1, i[1], i[2] + 1))
            } else {
                ([fb, fr, fg], g(i[0], i[1], i[2] + 1), g(i[0] + 1, i[1], i[2] + 1))
            }
        } else if fb > fg {
            ([fb, fg, fr], g(i[0], i[1], i[2] + 1), g(i[0], i[1] + 1, i[2] + 1))
        } else if fb > fr {
            ([fg, fb, fr], g(i[0], i[1] + 1, i[2]), g(i[0], i[1] + 1, i[2] + 1))
        } else {
            ([fg, fr, fb], g(i[0], i[1] + 1, i[2]), g(i[0] + 1, i[1] + 1, i[2]))
        };
        let mut o = [0f32; 3];
        for k in 0..3 {
            o[k] = (1.0 - w[0]) * c000[k] + (w[0] - w[1]) * c1[k] + (w[1] - w[2]) * c2[k] + w[2] * c111[k];
        }
        o
    }

    /// Valeur source (bits f16) -> écran 0..1, comme `ColorConfig::apply`.
    #[inline]
    fn eval(&self, p: &[u16]) -> [f32; 3] {
        let t = &self.t;
        let lin = [self.lin[p[0] as usize], self.lin[p[1] as usize], self.lin[p[2] as usize]];
        match t.mode {
            0 => lin,
            1 => self.disp_eval(mv(&t.m1, lin)),
            m => {
                let ap1 = mv(&t.m1, lin);
                let c = ap1.map(|v| self.cct[(v.to_bits() >> 16) as usize]);
                // mode 2 : puissance, matrice et courbe d'écran déjà intégrées à la LUT
                let _ = m;
                self.lut_eval(c)
            }
        }
    }

    /// RGB demi-flottant (sans alpha) -> RGBA 8 bits déjà converti pour l'écran (alpha 255).
    pub fn bake_rgb(&self, src: &[u16], par: bool) -> Vec<u8> {
        let mut out = vec![0u8; src.len() / 3 * 4];
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        let one = half::f16::ONE.to_bits();
        let run = |(o, s): (&mut [u8], &[u16])| {
            for (o, p) in o.as_chunks_mut::<4>().0.iter_mut().zip(s.as_chunks::<3>().0.iter()) {
                let d = self.eval(&[p[0], p[1], p[2], one]);
                o[0] = q(d[0]);
                o[1] = q(d[1]);
                o[2] = q(d[2]);
                o[3] = 255;
            }
        };
        const PX: usize = 4096;
        if par {
            out.par_chunks_mut(4 * PX).zip(src.par_chunks(3 * PX)).for_each(run);
        } else {
            out.chunks_mut(4 * PX).zip(src.chunks(3 * PX)).for_each(run);
        }
        out
    }

    /// RGBA demi-flottant -> RGBA 8 bits déjà converti pour l'écran (alpha copié).
    pub fn bake(&self, src: &[u16], par: bool) -> Vec<u8> {
        let mut out = vec![0u8; src.len()];
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        let run = |(o, s): (&mut [u8], &[u16])| {
            for (o, p) in o.as_chunks_mut::<4>().0.iter_mut().zip(s.as_chunks::<4>().0.iter()) {
                let d = self.eval(p);
                o[0] = q(d[0]);
                o[1] = q(d[1]);
                o[2] = q(d[2]);
                o[3] = self.alpha[p[3] as usize];
            }
        };
        const CH: usize = 4 * 4096;
        if par {
            out.par_chunks_mut(CH).zip(src.par_chunks(CH)).for_each(run);
        } else {
            out.chunks_mut(CH).zip(src.chunks(CH)).for_each(run);
        }
        out
    }
}

#[cfg(test)]
mod bake_tests {
    use super::*;
    #[test]
    #[ignore]
    fn bake_speed_and_error() {
        let c = config();
        for view in ["ACES 2.0 - SDR 100 nits (Rec.709)", "Un-tone-mapped"] {
            let t = c.transform("ACEScg", "sRGB - Display", view);
            let t0 = std::time::Instant::now();
            let b = Baker::get(&t);
            let tb = t0.elapsed();
            let n = 3840 * 2160;
            let mut src = vec![0u16; n * 4];
            let mut seed = 12345u64;
            for v in src.iter_mut() {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let x = ((seed >> 33) as f32 / (1u64 << 31) as f32) * 16.0 - 6.0; // log2 -6..+10
                *v = f16::from_f32(x.exp2() * 0.18 / 4.0).to_bits();
            }
            let t0 = std::time::Instant::now();
            let out = b.bake(&src, false);
            let tk = t0.elapsed();
            let mut maxe = 0i32;
            let mut sum = 0i64;
            for i in (0..n).step_by(97) {
                let p = &src[i * 4..i * 4 + 4];
                let d = c.apply(
                    &t,
                    [f16::from_bits(p[0]).to_f32(), f16::from_bits(p[1]).to_f32(), f16::from_bits(p[2]).to_f32()],
                );
                for k in 0..3 {
                    let e = ((d[k].clamp(0.0, 1.0) * 255.0).round() as i32 - out[i * 4 + k] as i32).abs();
                    maxe = maxe.max(e);
                    sum += e as i64;
                }
            }
            eprintln!(
                "{view}: LUT {:.0} ms, bake 4K {:.0} ms, erreur max {maxe}/255, moyenne {:.3}",
                tb.as_secs_f64() * 1000.0,
                tk.as_secs_f64() * 1000.0,
                sum as f64 / (n / 97 * 3) as f64
            );
        }
    }
}

/// Correction colorimétrique d'un slot (fenêtre « Correction couleur ») : appliquée aux valeurs linéaires
/// d'entrée, avant la conversion vers l'écran. Même calcul que `grade()` dans viewer.wgsl.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub saturation: f32,
    pub contrast: f32,
    pub gamma: f32,
    pub gain: f32,
    pub offset: f32,
    /// vert (négatif) ↔ magenta (positif)
    pub tint: f32,
}

impl Default for Grade {
    fn default() -> Self {
        Grade { saturation: 1.0, contrast: 1.0, gamma: 1.0, gain: 1.0, offset: 0.0, tint: 0.0 }
    }
}

/// Pivot du contraste : gris moyen en linéaire.
pub const GRADE_PIVOT: f32 = 0.18;

impl Grade {
    pub fn is_identity(&self) -> bool {
        *self == Grade::default()
    }

    /// Valeurs passées au shader : [gain, offset, gamma, saturation], [contraste, teinte, 0, 0].
    pub fn gpu(&self) -> [f32; 8] {
        [self.gain, self.offset, self.gamma.max(0.01), self.saturation, self.contrast, self.tint, 0.0, 0.0]
    }

    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let tint = [(self.tint * 0.25).exp2(), (-self.tint * 0.5).exp2(), (self.tint * 0.25).exp2()];
        let inv_g = 1.0 / self.gamma.max(0.01);
        let mut v = [0f32; 3];
        for k in 0..3 {
            let mut x = rgb[k] * self.gain + self.offset;
            if x > 0.0 {
                x = GRADE_PIVOT * (x / GRADE_PIVOT).powf(self.contrast);
                x = x.powf(inv_g);
            }
            v[k] = x * tint[k];
        }
        let l = 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
        v.map(|x| l + (x - l) * self.saturation)
    }
}

#[cfg(test)]
mod grade_tests {
    use super::Grade;
    #[test]
    fn identite_et_gain() {
        let g = Grade::default();
        let p = [0.3, 0.18, 1.7];
        let o = g.apply(p);
        for k in 0..3 {
            assert!((o[k] - p[k]).abs() < 1e-5);
        }
        let g = Grade { gain: 2.0, ..Grade::default() };
        assert!((g.apply([0.25, 0.25, 0.25])[1] - 0.5).abs() < 1e-5);
        // le pivot du contraste ne bouge pas
        let g = Grade { contrast: 1.6, ..Grade::default() };
        assert!((g.apply([0.18, 0.18, 0.18])[0] - 0.18).abs() < 1e-5);
        // saturation 0 : gris
        let g = Grade { saturation: 0.0, ..Grade::default() };
        let o = g.apply([1.0, 0.0, 0.0]);
        assert!((o[0] - o[1]).abs() < 1e-6 && (o[1] - o[2]).abs() < 1e-6);
    }
}
