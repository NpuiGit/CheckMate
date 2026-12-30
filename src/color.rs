//! Color management: OCIO config read by OpenColorIO, sampled into curves and 3D LUTs applied by the
//! GPU (`viewer.wgsl`) and, identically, by the CPU (`apply`, `Baker`).
//!
//! Config: OpenColorIO's built-in one (ACES studio, `ocio://studio-config-latest`), a .ocio file or the OCIO
//! variable (Settings > General > Color config). The sampling is in `color_ocio.rs`:
//!   input  : lin = M_in · curve_in(code)          (or a full LUT if not separable)
//!   mode 1 : code = display_curve(M · lin)       ("matrix + curve" views, exact)
//!   mode 3 : code = LUT3D(ACEScct(M · lin))       (ACES renders, LUTs…)

use half::f16;
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

#[path = "color_ocio.rs"]
mod ocio_config;

/// Config built into OpenColorIO (OpenColorIO-Config-ACES configs embedded in the library).
pub const BUILTIN_CONFIG: &str = "ocio://studio-config-latest";

#[derive(Clone, Debug)]
pub struct CsInfo {
    pub name: String,
    pub aliases: Vec<String>,
    pub encoding: String,
    pub raw: bool,
}

#[derive(Clone, Debug)]
pub struct ViewInfo {
    pub name: String,
    pub raw: bool,
}

#[derive(Clone, Debug)]
pub struct DisplayInfo {
    pub name: String,
    pub views: Vec<ViewInfo>,
}

/// Sampled 1D curve (its domain is carried by each `ColorTransform`).
pub struct Curve {
    pub data: Vec<f32>,
}

pub struct Lut3d {
    pub n: usize,
    /// RGB f16, R fastest, then G, then B
    pub data: Vec<u16>,
}

pub struct ColorConfig {
    pub config_name: String,
    pub curve_n: usize,
    pub curves: Vec<Curve>,
    /// 3D LUTs, computed by OCIO on first use
    luts: Vec<OnceLock<Lut3d>>,
    pub colorspaces: Vec<CsInfo>,
    pub displays: Vec<DisplayInfo>,
    pub default_display: String,
    pub default_view: String,
    lookup: HashMap<String, usize>,
    /// what's needed to compute the conversions and LUTs
    ocio: ocio_config::Backend,
}

/// Color config chosen in the settings (Settings > General > Color config), read at launch.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// ACES studio config built into OpenColorIO
    Builtin,
    /// file named by the OCIO environment variable
    Env,
    /// chosen .ocio file (or a config built into OCIO: "ocio://studio-config-latest"…)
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

/// Result of loading the config, shown in the settings.
#[derive(Clone, Debug)]
pub struct Status {
    /// requested config
    pub source: Source,
    /// config read (file or ocio:// URI)
    pub path: String,
    /// loading error: the built-in config is used instead
    pub error: Option<String>,
}

/// Config chosen at launch, known before it is loaded.
static SOURCE: OnceLock<Source> = OnceLock::new();
static CONFIG: OnceLock<(ColorConfig, Status)> = OnceLock::new();

fn builtin() -> ColorConfig {
    ocio_config::load(BUILTIN_CONFIG).expect("built-in OCIO config unreadable")
}

/// Chooses the color config, once, at launch (before the first call to `config()`), and loads it in the background:
/// analysing it takes a few tenths of a second, during which the window opens. The first `config()` waits for it.
/// To be kept until the end of the program.
#[must_use]
pub fn init(source: Source) -> Loading {
    let first = SOURCE.set(source).is_ok();
    Loading(first.then(|| {
        std::thread::spawn(|| {
            loaded();
            ocio_config::warm_up(&STOP);
        })
    }))
}

static STOP: AtomicBool = AtomicBool::new(false);

/// The thread that loads the config, then the view LUTs. Dropped: waits for it, as it can't be using OpenColorIO while
/// the program ends (crash). At most one LUT, a few hundredths of a second.
pub struct Loading(Option<std::thread::JoinHandle<()>>);

impl Drop for Loading {
    fn drop(&mut self) {
        STOP.store(true, Ordering::Relaxed);
        if let Some(t) = self.0.take() {
            let _ = t.join();
        }
    }
}

fn loaded() -> &'static (ColorConfig, Status) {
    CONFIG.get_or_init(|| {
        let read = || load(SOURCE.get().cloned().unwrap_or(Source::Builtin));
        // its own threads: the shared ones may be waiting for the config
        match rayon::ThreadPoolBuilder::new().build() {
            Ok(pool) => pool.install(read),
            Err(_) => read(),
        }
    })
}

/// Reads the requested config. On error, the built-in one is used and the error is kept in the status.
fn load(source: Source) -> (ColorConfig, Status) {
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
        None => {
            status.path = BUILTIN_CONFIG.into();
            builtin()
        }
        Some(p) => {
            status.path = p.clone();
            match ocio_config::load(&p) {
                Ok(c) => {
                    log::info!("external OCIO config: {p} ({})", c.config_name);
                    c
                }
                Err(e) => {
                    log::error!("OCIO config {p} unreadable, built-in config used: {e}");
                    status.error = Some(e);
                    status.path = BUILTIN_CONFIG.into();
                    builtin()
                }
            }
        }
    };
    (cfg, status)
}

/// Built-in OpenColorIO version.
pub fn ocio_version() -> String {
    crate::ocio::version()
}

/// Config loaded at launch and possible error.
pub fn status() -> &'static Status {
    &loaded().1
}

pub fn config() -> &'static ColorConfig {
    &loaded().0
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
/// Candidate color spaces of a video from its transfer (`color_trc`) and primaries (`color_primaries`), ffprobe
/// names, by preference: the transfer wins, the primaries pick the variant when the config has it.
/// l'a.
fn movie_candidates(trc: &str, primaries: &str) -> &'static [&'static str] {
    let norm = |s: &str| s.trim().to_lowercase().replace('_', "-");
    let (trc, prim) = (norm(trc), norm(primaries));
    let p3 = prim == "smpte432";
    let wide = prim == "bt2020";
    match trc.as_str() {
        "smpte2084" if p3 => &["ST2084-P3-D65 - Display", "Rec.2100-PQ - Display"],
        "smpte2084" => &["Rec.2100-PQ - Display", "ST2084-P3-D65 - Display"],
        "arib-std-b67" => &["Rec.2100-HLG - Display"],
        "iec61966-2-1" if p3 => &["sRGB Encoded P3-D65", "sRGB Encoded Rec.709 (sRGB)"],
        "iec61966-2-1" => &["sRGB Encoded Rec.709 (sRGB)"],
        "linear" if wide => &["Linear Rec.2020", "Linear Rec.709 (sRGB)"],
        "linear" if p3 => &["Linear P3-D65", "Linear Rec.709 (sRGB)"],
        "linear" => &["Linear Rec.709 (sRGB)"],
        "gamma22" | "bt470m" => &["Gamma 2.2 Encoded Rec.709"],
        "bt709" | "smpte170m" | "smpte240m" | "bt2020-10" | "bt2020-12" | "bt601" => &["Gamma 2.4 Encoded Rec.709"],
        _ => &[],
    }
}

/// Metadata used to detect the color space.
#[derive(Clone, Debug, Default)]
pub struct Meta {
    pub text: Vec<(String, String)>,
    pub chromaticities: Option<[f32; 8]>,
    pub aces_container: bool,
    pub color_trc: String,
    /// primaries of a video (ffprobe: bt709, bt2020, smpte432…)
    pub color_primaries: String,
    /// pixel width / height ratio read from the file (anamorphic: 2, 1.8…)
    pub pixel_aspect: Option<f32>,
    /// start timecode read from the file and the frame it belongs to
    pub timecode: Option<crate::timecode::Timecode>,
    pub tc_at: i64,
    /// frame rate written in the image files (EXR; a movie's is in `MovieInfo`)
    pub fps: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Exr,
    Ldr,
    /// Radiance .hdr: linear float, Rec.709 primaries
    Hdr,
    Movie,
}

impl ColorConfig {
    pub fn lut_count(&self) -> usize {
        self.luts.len()
    }

    /// 3D LUT n° `i` (computed by OCIO on first use).
    pub fn lut(&self, i: usize) -> &Lut3d {
        self.luts[i].get_or_init(|| self.ocio.build_lut(i))
    }

    pub fn colorspace_names(&self) -> Vec<String> {
        self.colorspaces.iter().map(|c| c.name.clone()).collect()
    }
    pub fn colorspace_count(&self) -> usize {
        self.colorspaces.len()
    }
    pub fn view_count(&self, display: &str) -> usize {
        self.display(display).map_or(0, |d| d.views.len())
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

    /// Metadata name -> color space name (or None).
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

    /// Returns (color space, explanation) from the metadata and the file path, in this order: color space written
    /// in the file, the OCIO config's file rules (`file_rules`, except the default rule), ACES container, EXR
    /// primaries, QuickTime transfer / primaries, default per file type.
    pub fn detect(&self, meta: &Meta, kind: FileKind, path: Option<&std::path::Path>) -> (String, String) {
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
        if let Some(p) = path {
            if let Some(rule) = self.ocio.file_rule(&p.to_string_lossy()) {
                if let Some(r) = self.resolve(&rule) {
                    return (r, crate::tf!("règle de fichiers OCIO « {rule} »", "OCIO file rule “{rule}”"));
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
            let (trc, prim) = (&meta.color_trc, &meta.color_primaries);
            if let Some(r) = movie_candidates(trc, prim).iter().find_map(|c| self.resolve(c)) {
                let why = if prim.is_empty() {
                    format!("color_trc = {trc}")
                } else {
                    format!("color_trc = {trc}, color_primaries = {prim}")
                };
                // primaries with no match in the config (Rec.2020 in gamma 2.4…): reported
                let gamut = matches!(prim.as_str(), "bt2020" | "smpte432" | "smpte431");
                let lr = r.to_lowercase();
                let kept = ["2020", "2100", "p3"].iter().any(|k| lr.contains(k));
                let why = if gamut && !kept {
                    crate::tf!("{why} (primaires absentes de la config)", "{why} (primaries not in the config)")
                } else {
                    why
                };
                return (r, why);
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

    /// Default for a config without the usual ACES names: scene_linear role for float images, first
    /// non-linear "sRGB" color space for the others.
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

    /// Conversion parameters from an input color space to a display / view.
    pub fn transform(&self, cs: &str, display: &str, view: &str) -> Arc<ColorTransform> {
        let mut t = self.ocio.transform(self, cs, display, view);
        if let Some(&ci) = self.lookup.get(&cs.to_lowercase()) {
            (t.zebra_lo, t.zebra_hi) = self.ocio.zebra_bounds(self, ci);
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

    /// CPU conversion of a source value -> display value (0..1), same as the shader.
    pub fn apply(&self, t: &ColorTransform, rgb: [f32; 3]) -> [f32; 3] {
        self.apply_graded(t, rgb, None)
    }

    /// Like `apply`, with a color correction applied to the linear input values (like the shader).
    /// Levels and curves (`grade.tone`) are applied to the displayed values, at the end.
    pub fn apply_graded(&self, t: &ColorTransform, rgb: [f32; 3], grade: Option<&Grade>) -> [f32; 3] {
        let d = self.apply_view(t, rgb, grade);
        match grade {
            Some(g) => g.tone.apply(d),
            None => d,
        }
    }

    /// Input conversion, color correction (`grade`, without its levels and curves) and view.
    fn apply_view(&self, t: &ColorTransform, rgb: [f32; 3], grade: Option<&Grade>) -> [f32; 3] {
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
            _ => {
                let r = mv(&t.m1, lin);
                self.lut_eval(t.lut.unwrap(), [acescct(r[0]), acescct(r[1]), acescct(r[2])])
            }
        }
    }
}

/// Name (lower case) -> color space index table: names, aliases, then `extra` (OCIO roles…) when free.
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

/// Conversion ready for the GPU / CPU.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorTransform {
    /// 0 direct read, 1 matrix + curves, 3 3D LUT (n° 2, the former pre-baked view LUT, no longer exists)
    pub mode: u32,
    pub in_curve: i32,
    pub in_lo: f32,
    pub in_hi: f32,
    pub disp_curve: i32,
    pub disp_xmax: f32,
    pub m1: [[f32; 3]; 3],
    /// linear input value -> the config's linear reference space (scene_linear role): common measure of the
    /// zebras and scopes, whatever the file's primaries and encoding (video, HDR)
    pub m_ref: [[f32; 3]; 3],
    pub lut: Option<usize>,
    /// zebras: range of the input color space, in the file's encoded values. A component at or below
    /// `zebra_lo` is clipped in the blacks, at or above `zebra_hi` clipped in the highlights.
    pub zebra_lo: f32,
    pub zebra_hi: f32,
}

/// Largest half float: the ceiling of a linear (scene-referred) EXR.
pub const HALF_MAX: f32 = 65504.0;

/// ACEScc / ACEScct code of the half-float ceiling (about 1.468).
pub(crate) fn acescct_max() -> f32 {
    (HALF_MAX.log2() + 9.72) / 17.52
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
            m_ref: IDENT,
            lut: None,
            zebra_lo: 0.0,
            zebra_hi: HALF_MAX,
        }
    }
}

/// Data AOVs (normals, position, depth, vectors, crypto…): read as Raw.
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
        // 0.18 linear -> sRGB ≈ 0.461
        assert!((o[0] - 0.4613).abs() < 0.003, "{o:?}");
        let t = c.transform("ACEScg", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)");
        let o = c.apply(&t, [0.18, 0.18, 0.18]);
        assert!(o[0] > 0.3 && o[0] < 0.5, "{o:?}");
        assert_eq!(c.resolve("lin_srgb").as_deref(), Some("Linear Rec.709 (sRGB)"));
        assert_eq!(c.resolve("ACES - ACEScg").as_deref(), Some("ACEScg"));
        let t = c.transform("sRGB Encoded Rec.709 (sRGB)", "sRGB - Display", "Un-tone-mapped");
        assert_eq!(t.mode, 0);
    }

    /// Videos: transfer and primaries read by ffprobe (lower-case names, "bt2020-10"…).
    #[test]
    fn detects_movie_transfer_and_primaries() {
        let c = config();
        let movie = |trc: &str, prim: &str| {
            let m = Meta { color_trc: trc.into(), color_primaries: prim.into(), ..Default::default() };
            c.detect(&m, FileKind::Movie, None)
        };
        assert_eq!(movie("smpte2084", "bt2020").0, "Rec.2100-PQ - Display");
        assert_eq!(movie("smpte2084", "smpte432").0, "ST2084-P3-D65 - Display");
        assert_eq!(movie("arib-std-b67", "bt2020").0, "Rec.2100-HLG - Display");
        assert_eq!(movie("iec61966-2-1", "smpte432").0, "sRGB Encoded P3-D65");
        assert_eq!(movie("IEC61966_2_1", "").0, "sRGB Encoded Rec.709 (sRGB)");
        assert_eq!(movie("linear", "bt2020").0, "Linear Rec.2020");
        assert_eq!(movie("bt709", "bt709").0, "Gamma 2.4 Encoded Rec.709");
        // Rec.2020 SDR: no match in the config, reported
        let (cs, why) = movie("bt2020-10", "bt2020");
        assert_eq!(cs, "Gamma 2.4 Encoded Rec.709");
        assert!(why.contains("bt2020"), "{why}");
        assert!(movie("", "").1.contains("MOVIE"));
    }
}

/// 8-bit cache: the color conversion is done at load time, on the CPU.
/// Same math as the shader (and `apply`), sped up by tables: input curve and ACEScct
/// indexed by the half-float bits, 3D LUT in f32, sampled display curves.
pub struct Baker {
    pub id: u64,
    t: ColorTransform,
    /// f16 bits -> linear value (input curve applied)
    lin: Vec<f32>,
    /// f16 bits -> ACEScct (mode 3)
    cct: Vec<f32>,
    /// ACEScct at each step of the f32's 16 high bits (mode 3): interpolated, for the 16-bit exports
    cct_steps: Vec<f32>,
    /// 3D LUT in f32
    lut: Vec<[f32; 3]>,
    lut_n: usize,
    /// display curve indexed by (|v|/xmax)^0.25
    disp: Vec<f32>,
    /// f16 bits -> 8-bit alpha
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
            .map(|x| {
                // direct read (mode 0): the input curve is only used by the shader's zebras
                if t.mode != 0 && t.in_curve >= 0 && x.is_finite() {
                    cfg.curve_eval(t.in_curve, t.in_lo, t.in_hi, x)
                } else {
                    x
                }
            })
            .collect();
        // ACEScct indexed by the f32's 16 high bits (middle of the interval): fast and accurate to ~0.2 %
        let cct: Vec<f32> = if t.mode == 3 {
            (0..=u16::MAX)
                .map(|b| f32::from_bits(((b as u32) << 16) | 0x8000))
                .map(|x| if x.is_nan() { 0.0 } else { acescct(x) })
                .collect()
        } else {
            vec![]
        };
        let cct_steps: Vec<f32> = if t.mode == 3 {
            // the step after the last one is read too; infinite: the largest value
            (0..=u16::MAX as u32 + 1)
                .map(|b| f32::from_bits(b.min(u16::MAX as u32) << 16))
                .map(|x| if x.is_nan() { 0.0 } else { acescct(x.clamp(f32::MIN, f32::MAX)) })
                .collect()
        } else {
            vec![]
        };
        let (lut, lut_n) = match t.lut {
            Some(i) if t.mode == 3 => {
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
        let disp = if t.disp_curve >= 0 {
            (0..=TAB).map(|i| cfg.curve_eval(t.disp_curve, 0.0, 1.0, i as f32 / TAB as f32)).collect()
        } else {
            vec![]
        };
        let alpha = f16s().map(|a| if a.is_nan() { 0 } else { (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8 }).collect();
        Baker { id, t: t.clone(), lin, cct, cct_steps, lut, lut_n, disp, alpha }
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

    /// Source value (f16 bits) -> display 0..1, like `ColorConfig::apply`.
    #[inline]
    fn eval(&self, p: &[u16]) -> [f32; 3] {
        let t = &self.t;
        let lin = [self.lin[p[0] as usize], self.lin[p[1] as usize], self.lin[p[2] as usize]];
        match t.mode {
            0 => lin,
            1 => self.disp_eval(mv(&t.m1, lin)),
            _ => {
                let r = mv(&t.m1, lin);
                self.lut_eval(r.map(|v| self.cct[(v.to_bits() >> 16) as usize]))
            }
        }
    }

    /// Half-float bits -> value after the input curve.
    #[inline]
    pub fn linear(&self, p: [u16; 3]) -> [f32; 3] {
        p.map(|b| self.lin[b as usize])
    }

    /// Same, from any value (8-bit images, video).
    pub fn input(&self, x: f32) -> f32 {
        if self.t.mode == 0 || self.t.in_curve < 0 {
            return x;
        }
        config().curve_eval(self.t.in_curve, self.t.in_lo, self.t.in_hi, x)
    }

    /// Value after the input curve (and the color correction) -> display 0..1, like `ColorConfig::apply` and precise
    /// enough for 16 bits (the 8-bit cache's `eval` rounds ACEScct to about 11 bits).
    #[inline]
    pub fn display(&self, v: [f32; 3]) -> [f32; 3] {
        match self.t.mode {
            0 => v,
            1 => self.disp_eval(mv(&self.t.m1, v)),
            _ => self.lut_eval(mv(&self.t.m1, v).map(|x| {
                let b = x.to_bits();
                let (i, f) = ((b >> 16) as usize, (b & 0xffff) as f32 / 65536.0);
                let (lo, hi) = (self.cct_steps[i], self.cct_steps[i + 1]);
                lo + (hi - lo) * f
            })),
        }
    }

    /// Half-float RGB (no alpha) -> 8-bit RGBA already converted for the display (alpha 255).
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

    /// Half-float RGBA -> 8-bit RGBA already converted for the display (alpha copied).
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
                "{view}: LUT {:.0} ms, bake 4K {:.0} ms, max error {maxe}/255, mean {:.3}",
                tb.as_secs_f64() * 1000.0,
                tk.as_secs_f64() * 1000.0,
                sum as f64 / (n / 97 * 3) as f64
            );
        }
    }
}

/// Color correction of a slot ("Color correction" window): applied to the linear input values, before
/// the display conversion. Same math as `grade()` in viewer.wgsl. `tone` (Levels and Curves windows) is
/// applied after the display conversion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grade {
    pub saturation: f32,
    pub contrast: f32,
    pub gamma: f32,
    pub gain: f32,
    pub offset: f32,
    /// green (negative) ↔ magenta (positive)
    pub tint: f32,
    /// levels and curves, on the displayed values
    pub tone: crate::tone::Tone,
}

impl Default for Grade {
    fn default() -> Self {
        Grade {
            saturation: 1.0,
            contrast: 1.0,
            gamma: 1.0,
            gain: 1.0,
            offset: 0.0,
            tint: 0.0,
            tone: crate::tone::Tone::default(),
        }
    }
}

/// Contrast pivot: mid gray in linear.
pub const GRADE_PIVOT: f32 = 0.18;
/// Bound of the corrected values before the saturation (same value in viewer.wgsl).
pub const GRADE_LIMIT: f32 = 1e18;

impl Grade {
    pub fn is_identity(&self) -> bool {
        self.sliders_identity() && self.tone.is_identity()
    }

    /// The six sliders of the Correction window are neutral (levels and curves aside).
    pub fn sliders_identity(&self) -> bool {
        Grade { tone: crate::tone::Tone::default(), ..*self } == Grade::default()
    }

    /// Values passed to the shader: cc0 = [gain, offset, gamma, saturation], cc1.xy = [contrast, tint].
    /// cc1.z (on / off) and cc1.w (zebra threshold) are written apart: they must not be overwritten here.
    pub fn gpu(&self) -> [f32; 6] {
        [self.gain, self.offset, self.gamma.max(0.01), self.saturation, self.contrast, self.tint]
    }

    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        // infinite / NaN values (depth or position AOV backgrounds...) are left as they are: the maths below
        // would turn them into NaN, i.e. a background whose colour changes as soon as a slider moves
        if rgb.iter().any(|x| !x.is_finite()) {
            return rgb;
        }
        let tint = [(self.tint * 0.25).exp2(), (-self.tint * 0.5).exp2(), (self.tint * 0.25).exp2()];
        let inv_g = 1.0 / self.gamma.max(0.01);
        let mut v = [0f32; 3];
        for k in 0..3 {
            let mut x = rgb[k] * self.gain + self.offset;
            if x > 0.0 {
                x = GRADE_PIVOT * (x / GRADE_PIVOT).powf(self.contrast);
                x = x.powf(inv_g);
            }
            // bounded so that the saturation never computes inf - inf (huge AOV values, low gamma)
            v[k] = (x * tint[k]).clamp(-GRADE_LIMIT, GRADE_LIMIT);
        }
        let l = 0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2];
        v.map(|x| l + (x - l) * self.saturation)
    }
}

#[cfg(test)]
mod grade_tests {
    use super::Grade;
    #[test]
    fn identity_and_gain() {
        let g = Grade::default();
        let p = [0.3, 0.18, 1.7];
        let o = g.apply(p);
        for k in 0..3 {
            assert!((o[k] - p[k]).abs() < 1e-5);
        }
        let g = Grade { gain: 2.0, ..Grade::default() };
        assert!((g.apply([0.25, 0.25, 0.25])[1] - 0.5).abs() < 1e-5);
        // the contrast pivot doesn't move
        let g = Grade { contrast: 1.6, ..Grade::default() };
        assert!((g.apply([0.18, 0.18, 0.18])[0] - 0.18).abs() < 1e-5);
        // saturation 0: gray
        let g = Grade { saturation: 0.0, ..Grade::default() };
        let o = g.apply([1.0, 0.0, 0.0]);
        assert!((o[0] - o[1]).abs() < 1e-6 && (o[1] - o[2]).abs() < 1e-6);
    }

    /// Every slider over its whole range (the UI ranges), on AOV-like values: black backgrounds stay
    /// black (only the offset lifts them, by design), infinite / NaN backgrounds stay as they are, and no
    /// finite value turns into NaN / inf.
    #[test]
    fn every_param_on_aov_backgrounds() {
        let d = Grade::default();
        let steps = |lo: f32, hi: f32| (0..=8).map(move |i| lo + (hi - lo) * i as f32 / 8.0);
        let mut grades: Vec<(&str, Grade)> = vec![];
        grades.extend(steps(0.0, 3.0).map(|v| ("saturation", Grade { saturation: v, ..d })));
        grades.extend(steps(0.25, 3.0).map(|v| ("contrast", Grade { contrast: v, ..d })));
        grades.extend(steps(0.2, 4.0).map(|v| ("gamma", Grade { gamma: v, ..d })));
        grades.extend(steps(0.0, 8.0).map(|v| ("gain", Grade { gain: v, ..d })));
        grades.extend(steps(-0.5, 0.5).map(|v| ("offset", Grade { offset: v, ..d })));
        grades.extend(steps(-1.0, 1.0).map(|v| ("tint", Grade { tint: v, ..d })));
        // the extremes all together
        grades.push((
            "all",
            Grade { saturation: 3.0, contrast: 3.0, gamma: 0.2, gain: 8.0, offset: 0.5, tint: 1.0, ..Grade::default() },
        ));
        let finite: [[f32; 3]; 7] = [
            [0.0; 3],
            [-0.0; 3],
            [1e-6, 0.0, 0.0],
            [-1.0, 0.0, 1.0],
            [65504.0; 3],
            [1e10, 1e10, 1e10],
            [3e38, -3e38, 0.5],
        ];
        let odd = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3], [f32::NAN; 3], [f32::INFINITY, 0.0, f32::NAN]];
        for (name, g) in &grades {
            for p in finite {
                let o = g.apply(p);
                assert!(o.iter().all(|x| x.is_finite()), "{name} {g:?} {p:?} -> {o:?}");
            }
            let o = g.apply([0.0; 3]);
            if *name != "offset" && *name != "all" {
                assert!(o.iter().all(|x| x.abs() < 1e-6), "{name} {g:?}: black background -> {o:?}");
            }
            for p in odd {
                let o = g.apply(p);
                for k in 0..3 {
                    assert!(o[k] == p[k] || (o[k].is_nan() && p[k].is_nan()), "{name} {g:?} {p:?} -> {o:?}");
                }
            }
        }
    }
}

#[cfg(test)]
mod view_tests {
    use super::*;
    /// Zebra range per input color space (encoded values).
    #[test]
    fn zebra_bounds() {
        let c = config();
        let v = "ACES 2.0 - SDR 100 nits (Rec.709)";
        let t = c.transform("ACEScg", "sRGB - Display", v);
        assert_eq!((t.zebra_lo, t.zebra_hi), (0.0, HALF_MAX));
        let t = c.transform("sRGB Encoded Rec.709 (sRGB)", "sRGB - Display", v);
        assert!(t.zebra_lo.abs() < 1e-3 && t.zebra_hi == 1.0, "{:?}", (t.zebra_lo, t.zebra_hi));
        let t = c.transform("ACEScct", "sRGB - Display", v);
        assert!(
            (t.zebra_lo - 0.0729).abs() < 2e-3 && (t.zebra_hi - 1.468).abs() < 1e-3,
            "{:?}",
            (t.zebra_lo, t.zebra_hi)
        );
    }
    /// ACES 1.0 - SDR Video: reference values from OCIO 2.6, ACES 1.3 studio-config (Nuke's).
    #[test]
    fn aces1_matches_ocio() {
        let c = config();
        let views = c.views("sRGB - Display");
        assert_eq!(views.iter().position(|v| v == "ACES 1.0 - SDR Video"), Some(1), "{views:?}");
        assert_eq!(views.iter().position(|v| v == "sRGB"), Some(2), "{views:?}");
        let t = c.transform("ACEScg", "sRGB - Display", "ACES 1.0 - SDR Video");
        assert_eq!(t.mode, 3, "ACES 1.0 view missing");
        for (src, want) in
            [([0.18, 0.18, 0.18], [0.35595, 0.35595, 0.35595]), ([1.5, 0.4, 0.1], [0.98360, 0.55837, 0.20159])]
        {
            let got = c.apply(&t, src);
            for k in 0..3 {
                assert!((got[k] - want[k]).abs() < 2.0 / 255.0, "{src:?} -> {got:?}, expected {want:?}");
            }
        }
        // not on HDR displays
        assert!(!c.views("Rec.2100-PQ - Display").iter().any(|v| v == "ACES 1.0 - SDR Video"));
    }
    /// "sRGB" view: sRGB curve on the linear input values, no primaries change.
    #[test]
    fn srgb_direct() {
        let c = config();
        let oetf = |x: f32| if x <= 0.0031308 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
        let t = c.transform("ACEScg", "sRGB - Display", "sRGB");
        let got = c.apply(&t, [0.18, 0.5, 1.0]);
        for (k, x) in [0.18f32, 0.5, 1.0].iter().enumerate() {
            assert!((got[k] - oetf(*x)).abs() < 1.0 / 255.0, "{got:?}");
        }
        // log input: its own linear values (ARRI LogC4 -> linear AWG4), not ACEScg
        let t = c.transform("ARRI LogC4", "sRGB - Display", "sRGB");
        assert_eq!(t.mode, 1);
        // an sRGB file on the sRGB view: direct read
        assert_eq!(c.transform("sRGB Encoded Rec.709 (sRGB)", "sRGB - Display", "sRGB").mode, 0);
    }
}
