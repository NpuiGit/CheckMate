//! OCIO config (built into OpenColorIO, .ocio file, OCIO variable) sampled for `color.rs`.
//!
//! Everything goes through the config's linear reference space (`scene_linear` role):
//! - input: each color space is reduced to "same 1D curve on R, G, B then 3×3 matrix" to that space, when
//!   OCIO confirms it on test points (ACES configs, camera logs, gammas…). Otherwise (3D LUTs, non-separable
//!   transforms): a full 3D LUT, color space -> display, per view;
//! - view: "matrix then display curve" (shader mode 1, exact) when its inverse decomposes like an input
//!   (Un-tone-mapped, Video…); otherwise a 3D LUT per display / view, indexed by the ACEScct of the linear
//!   reference value (mode 3, ACES rendering transforms…), computed by OCIO on first use (a background thread
//!   prepares them at launch).
//!
//! The shader, the 8-bit cache and the export then apply this data.

use super::*;
use crate::ocio;
use parking_lot::Mutex;

/// points per side of the 3D LUTs
const LUT_N: usize = 65;
/// points of the 1D curves
const CURVE_N: usize = 4096;
/// domain of the non-linear input curves
const CURVE_LO: f32 = -0.36;
const CURVE_HI: f32 = 1.5;
/// curve 0: inverse ACEScct shaper on 0..1, for full LUTs indexed by the file value when the input's neutral
/// response isn't monotonic
const SHAPER: i32 = 0;

type M3 = [[f32; 3]; 3];

/// Inverse of `acescct`: ACEScct -> linear.
#[inline]
fn acescct_inv(y: f32) -> f32 {
    if y <= 0.155_251_14 {
        (y - 0.072_905_53) / 10.540_237
    } else {
        (y * 17.52 - 9.72).exp2()
    }
}

#[derive(Clone, Debug)]
enum Input {
    /// data (normals, IDs…): shown as is
    Raw,
    /// matrix only to the reference space
    Linear(M3),
    /// 1D curve then matrix to the reference space
    Curve { curve: i32, m: M3 },
    /// non-separable (HLG, ACEScc, ADX…): full LUT n° `ordinal` per display / view. `shaper`: shaping curve (-1:
    /// none, input already linear), preferably the input's neutral response to the reference (the zebras then
    /// measure the reference luminance); `axis`: file values at the LUT nodes
    Full { ordinal: usize, shaper: i32, lo: f32, hi: f32, axis: Vec<f32> },
}

#[derive(Clone, Debug)]
enum View {
    /// view 3D LUT (n° = rank of the display / view)
    Lut,
    /// reference -> matrix `m` -> display curve `curve` (-1: none) indexed by (v / xmax)^(1/4)
    Matrix { m: M3, curve: i32, xmax: f32 },
    /// built-in config only: "ACES 1.0 - SDR Video" from the ACES 1.3 config, as a view LUT; `native`: the ACES
    /// 1.3 config has this display (exact display / view), otherwise view transform then XYZ -> display
    Aces1 { native: bool },
    /// built-in config only: display curve applied directly to the linear input values (no primaries change,
    /// like nuke-default's sRGB view)
    Direct { curve: i32, xmax: f32 },
}

impl View {
    /// view computed through a view 3D LUT
    fn is_lut(&self) -> bool {
        matches!(self, View::Lut | View::Aces1 { .. })
    }
}

/// Views added to the built-in config, as in Nuke: ACES 1.0 (ACES 1.3 config) on SDR displays, direct sRGB.
const ACES1_CONFIG: &str = "ocio://studio-config-v2.2.0_aces-v1.3_ocio-v2.4";
const ACES1_VIEW: &str = "ACES 1.0 - SDR Video";
const DIRECT_VIEW: (&str, &str) = ("sRGB", "sRGB - Display");
const ACES_REF: &str = "ACES2065-1";
const XYZ_DISPLAY: &str = "CIE XYZ-D65 - Display-referred";

/// Result of decomposing a conversion: `output = m · curve(input)`.
enum Decomp {
    Linear(M3),
    Curve(Vec<f32>, M3),
}

pub struct Backend {
    cfg: ocio::Config,
    /// linear reference color space (scene_linear role)
    reference: String,
    /// per color space (same order as `ColorConfig::colorspaces`)
    inputs: Vec<Input>,
    /// color spaces with a full LUT, by ordinal
    full: Vec<String>,
    /// display / view of each view LUT (LUT n° 0..dv.len())
    dv: Vec<(String, String)>,
    /// shape of each display / view (same order as `dv`)
    views: Vec<View>,
    /// (color space, view LUT) -> no-op conversion according to OCIO
    noop: parking_lot::Mutex<HashMap<(usize, usize), bool>>,
    /// ACES 1.3 config of the added ACES 1.0 views (built-in config)
    aces1: Option<ocio::Config>,
}

type Eval<'a> = dyn Fn(&[[f32; 3]]) -> Result<(Vec<[f32; 3]>, bool), String> + 'a;

/// Input values -> OCIO output, color space to color space.
fn eval_cs(cfg: &ocio::Config, src: &str, dst: &str, pts: &[[f32; 3]]) -> Result<(Vec<[f32; 3]>, bool), String> {
    let mut v: Vec<f32> = pts.iter().flatten().copied().collect();
    let noop = cfg.apply_cs(src, dst, &mut v)?;
    Ok((v.as_chunks::<3>().0.to_vec(), noop))
}

/// Input values -> OCIO output, color space to display / view (or the reverse).
fn eval_view(
    cfg: &ocio::Config,
    src: &str,
    dv: &(String, String),
    inverse: bool,
    pts: &[[f32; 3]],
) -> Result<(Vec<[f32; 3]>, bool), String> {
    let mut v: Vec<f32> = pts.iter().flatten().copied().collect();
    let noop = cfg.apply_view(src, &dv.0, &dv.1, inverse, &mut v)?;
    Ok((v.as_chunks::<3>().0.to_vec(), noop))
}

/// Reproducible test points in [lo, hi]³.
fn test_points(n: usize, lo: f32, hi: f32, seed: u64) -> Vec<[f32; 3]> {
    let mut s = seed;
    let mut next = || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        lo + (hi - lo) * ((s >> 40) as f32 / (1u64 << 24) as f32)
    };
    (0..n).map(|_| [next(), next(), next()]).collect()
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|k| {
        let (x, y) = (a[k], b[k]);
        x.is_finite() && y.is_finite() && (x - y).abs() <= 2e-4 + 2e-3 * x.abs().max(y.abs())
    })
}

/// Curve sampled on [lo, hi], interpolated like `ColorConfig::curve_eval`.
fn curve_at(data: &[f32], lo: f32, hi: f32, x: f32) -> f32 {
    let n = data.len();
    let t = ((x.clamp(lo, hi) - lo) / (hi - lo)) * (n - 1) as f32;
    let i = (t.floor() as usize).min(n - 2);
    let f = t - i as f32;
    data[i] * (1.0 - f) + data[i + 1] * f
}

fn inverse(m: &M3) -> Option<M3> {
    let d = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if !d.is_finite() || d.abs() < 1e-12 {
        return None;
    }
    let c = |a: usize, b: usize, e: usize, f: usize| m[a][b] * m[e][f] - m[a][f] * m[e][b];
    Some([
        [c(1, 1, 2, 2) / d, -c(0, 1, 2, 2) / d, c(0, 1, 1, 2) / d],
        [-c(1, 0, 2, 2) / d, c(0, 0, 2, 2) / d, -c(0, 0, 1, 2) / d],
        [c(1, 0, 2, 1) / d, -c(0, 0, 2, 1) / d, c(0, 0, 1, 1) / d],
    ])
}

/// Looks for `output = m · f(input)` (f the same on R, G, B, sampled on [CURVE_LO, CURVE_HI]), checked on
/// test points. None: non-separable conversion.
fn decompose(eval: &Eval) -> Result<Option<Decomp>, String> {
    // matrix only?
    let mut pts = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 1.0]];
    let lin_tests = test_points(48, -0.5, 16.0, 1);
    pts.extend(&lin_tests);
    let (o, noop) = eval(&pts)?;
    if noop {
        return Ok(Some(Decomp::Linear(IDENT)));
    }
    let col = |j: usize, d: f32| [0, 1, 2].map(|i| (o[j + 1][i] - o[0][i]) / d);
    let matrix = |d: f32| {
        let cols = [col(0, d), col(1, d), col(2, d)];
        [0, 1, 2].map(|i| [cols[0][i], cols[1][i], cols[2][i]])
    };
    let m = matrix(1.0);
    if close(o[0], [0.0; 3]) && lin_tests.iter().zip(&o[5..]).all(|(p, a)| close(*a, mv(&m, *p))) {
        return Ok(Some(Decomp::Linear(m)));
    }
    // 1D curve (taken on gray, largest component k) then matrix normalized accordingly?
    let gray: Vec<[f32; 3]> = (0..CURVE_N)
        .map(|i| {
            let x = CURVE_LO + (CURVE_HI - CURVE_LO) * i as f32 / (CURVE_N - 1) as f32;
            [x, x, x]
        })
        .collect();
    let (g, _) = eval(&gray)?;
    let s = [0, 1, 2].map(|i| o[4][i] - o[0][i]);
    let k = (0..3).max_by(|&a, &b| s[a].abs().total_cmp(&s[b].abs())).unwrap();
    if s[k].abs() <= 1e-6 || !g.iter().all(|v| v[k].is_finite()) {
        return Ok(None);
    }
    let data: Vec<f32> = g.iter().map(|v| v[k]).collect();
    let m = matrix(s[k]);
    let tests = test_points(256, CURVE_LO, CURVE_HI, 2);
    let (a, _) = eval(&tests)?;
    let ok = tests.iter().zip(&a).all(|(p, a)| close(*a, mv(&m, p.map(|x| curve_at(&data, CURVE_LO, CURVE_HI, x)))));
    Ok(ok.then_some(Decomp::Curve(data, m)))
}

/// Adds a curve, returns its number.
fn push(curves: &Mutex<Vec<Curve>>, c: Curve) -> i32 {
    let mut curves = curves.lock();
    curves.push(c);
    curves.len() as i32 - 1
}

/// Decomposes an input color space (to the reference); adds its curve to `curves` if it has one.
fn classify(
    cfg: &ocio::Config,
    cs: &ocio::OcioColorSpace,
    reference: &str,
    curves: &Mutex<Vec<Curve>>,
    full: &Mutex<Vec<String>>,
) -> Result<Input, String> {
    if cs.data {
        return Ok(Input::Raw);
    }
    match decompose(&|p: &[[f32; 3]]| eval_cs(cfg, &cs.name, reference, p))? {
        Some(Decomp::Linear(m)) => Ok(Input::Linear(m)),
        Some(Decomp::Curve(data, m)) => Ok(Input::Curve { curve: push(curves, Curve { data }), m }),
        None => {
            let axis: Vec<f32> = (0..LUT_N).map(|j| acescct_inv(j as f32 / (LUT_N - 1) as f32)).collect();
            let (shaper, lo, hi, axis) = if cs.encoding == "scene-linear" {
                (-1, 0.0, 1.0, axis)
            } else if let Some(z) = neutral_response(cfg, &cs.name, reference) {
                // LUT nodes: file value whose neutral response equals the ACEScct node
                let axis = axis.iter().map(|&y| curve_inv(&z, CURVE_LO, CURVE_HI, y)).collect();
                (push(curves, Curve { data: z }), CURVE_LO, CURVE_HI, axis)
            } else {
                let axis = (0..LUT_N).map(|j| j as f32 / (LUT_N - 1) as f32).collect();
                (SHAPER, 0.0, 1.0, axis)
            };
            let mut full = full.lock();
            full.push(cs.name.clone());
            Ok(Input::Full { ordinal: full.len() - 1, shaper, lo, hi, axis })
        }
    }
}

/// A color space's response on the neutral axis (mean of R, G, B in the reference), if increasing: used as
/// the shaper of full LUTs and as an approximate linearization for the zebras.
fn neutral_response(cfg: &ocio::Config, name: &str, reference: &str) -> Option<Vec<f32>> {
    let pts: Vec<[f32; 3]> = (0..CURVE_N)
        .map(|i| CURVE_LO + (CURVE_HI - CURVE_LO) * i as f32 / (CURVE_N - 1) as f32)
        .map(|c| [c, c, c])
        .collect();
    let (out, _) = eval_cs(cfg, name, reference, &pts).ok()?;
    let z: Vec<f32> = out.iter().map(|o| (o[0] + o[1] + o[2]) / 3.0).collect();
    let ok = z.iter().all(|v| v.is_finite())
        && z.windows(2).all(|w| w[1] >= w[0] - 1e-6 * w[0].abs().max(1e-3))
        && z[CURVE_N - 1] > z[0] + 1e-3;
    ok.then_some(z)
}

/// Inverse of an increasing curve sampled on [lo, hi] (clamped to the domain).
fn curve_inv(data: &[f32], lo: f32, hi: f32, y: f32) -> f32 {
    let n = data.len();
    if y <= data[0] {
        return lo;
    }
    if y >= data[n - 1] {
        return hi;
    }
    let i = data.partition_point(|&v| v < y).clamp(1, n - 1);
    let (a, b) = (data[i - 1], data[i]);
    let f = if b > a { (y - a) / (b - a) } else { 0.0 };
    lo + (hi - lo) * ((i - 1) as f32 + f) / (n - 1) as f32
}

/// Built-in config: adds the views Nuke users expect (ACES 1.0 - SDR Video on SDR displays, right after the first
/// ACES view; direct sRGB on the sRGB display). Returns the ACES 1.3 config with the names of its displays that
/// have the ACES 1.0 view, and the added display / views.
#[allow(clippy::type_complexity)]
fn add_nuke_views(
    d: &ocio::Description,
    displays: &mut [DisplayInfo],
) -> Option<((ocio::Config, Vec<String>), Vec<(String, String)>)> {
    let c13 = ocio::Config::open(ACES1_CONFIG)
        .map_err(|e| log::warn!("OCIO: ACES 1.3 config unavailable, no ACES 1.0 view ({e})"))
        .ok()?;
    let d13 = c13.describe().ok()?;
    let native: Vec<String> =
        d13.displays.iter().filter(|x| x.views.iter().any(|v| v.name == ACES1_VIEW)).map(|x| x.name.clone()).collect();
    let sdr = |name: &str| d.colorspaces.iter().any(|c| c.name == name && c.encoding == "sdr-video");
    let mut added = vec![];
    for disp in displays.iter_mut().filter(|x| sdr(&x.name)) {
        if disp.views.iter().any(|v| v.name == ACES1_VIEW) {
            continue;
        }
        let mut pos = usize::from(disp.views.first().is_some_and(|v| v.name.starts_with("ACES")));
        disp.views.insert(pos, ViewInfo { name: ACES1_VIEW.into(), raw: false });
        added.push((disp.name.clone(), ACES1_VIEW.to_string()));
        pos += 1;
        if disp.name == DIRECT_VIEW.1 && !disp.views.iter().any(|v| v.name == DIRECT_VIEW.0) {
            disp.views.insert(pos, ViewInfo { name: DIRECT_VIEW.0.into(), raw: false });
            added.push((disp.name.clone(), DIRECT_VIEW.0.to_string()));
        }
    }
    Some(((c13, native), added))
}

/// Shape of a view: is its inverse (display -> reference) "curve then matrix"? Then the view is "inverse
/// matrix then inverse curve", computed exactly (mode 1); the display curve is sampled by OCIO in the
/// forward direction. Otherwise (ACES render, non-invertible view): 3D LUT.
fn classify_view(cfg: &ocio::Config, reference: &str, dv: &(String, String), curves: &Mutex<Vec<Curve>>) -> View {
    let Ok(Some(d)) = decompose(&|p: &[[f32; 3]]| eval_view(cfg, reference, dv, true, p)) else { return View::Lut };
    let (m_inv, curve) = match d {
        Decomp::Linear(m) => (m, None),
        Decomp::Curve(data, m) => (m, Some(data)),
    };
    let Some(m) = inverse(&m_inv) else { return View::Lut };
    // linear display value of white (code 1): end of the curve
    let xmax = curve.as_ref().map(|c| curve_at(c, CURVE_LO, CURVE_HI, 1.0)).unwrap_or(1.0);
    if !(xmax.is_finite() && xmax > 1e-6) {
        return View::Lut;
    }
    let mut disp = None;
    if curve.is_some() {
        // forward display curve: g(y) for y = xmax · u⁴, read by OCIO on the reference m_inv · (y, y, y)
        let ys: Vec<f32> = (0..CURVE_N).map(|i| xmax * (i as f32 / (CURVE_N - 1) as f32).powi(4)).collect();
        let pts: Vec<[f32; 3]> = ys.iter().map(|&y| mv(&m_inv, [y, y, y])).collect();
        let Ok((out, _)) = eval_view(cfg, reference, dv, false, &pts) else { return View::Lut };
        let data: Vec<f32> = out.iter().map(|o| o[0]).collect();
        if !data.iter().all(|v| v.is_finite()) {
            return View::Lut;
        }
        disp = Some(data);
    }
    // check in the forward direction, on reference values that land in [0, xmax]
    let tests: Vec<[f32; 3]> =
        test_points(512, 0.0, 1.0, 3).into_iter().map(|p| p.map(|u| xmax * u * u)).map(|y| mv(&m_inv, y)).collect();
    let Ok((a, _)) = eval_view(cfg, reference, dv, false, &tests) else { return View::Lut };
    let pred = |x: [f32; 3]| -> [f32; 3] {
        let y = mv(&m, x);
        match &disp {
            None => y,
            Some(d) => y.map(|v| curve_at(d, 0.0, 1.0, (v.abs() / xmax).sqrt().sqrt()).copysign(v)),
        }
    };
    let ok = tests.iter().zip(&a).all(|(x, a)| {
        let p = pred(*x);
        (0..3).all(|k| a[k].is_finite() && (a[k] - p[k]).abs() <= 1e-3 + 1e-3 * a[k].abs())
    });
    if !ok {
        return View::Lut;
    }
    let curve = match disp {
        None => -1,
        Some(data) => push(curves, Curve { data }),
    };
    View::Matrix { m, curve, xmax }
}

/// Reads an OCIO config and prepares its data (LUTs are computed later, on demand).
pub fn load(path: &str) -> Result<ColorConfig, String> {
    let cfg = ocio::Config::open(path)?;
    let d = cfg.describe()?;
    let role = |r: &str| d.roles.iter().find(|(k, _)| k == r).map(|(_, v)| v.clone());
    let reference = role("scene_linear")
        .or_else(|| role("reference"))
        .or_else(|| d.colorspaces.iter().find(|c| c.encoding == "scene-linear").map(|c| c.name.clone()))
        .ok_or_else(|| crate::i18n::tr("pas de rôle scene_linear dans la config").to_string())?;
    let displays: Vec<DisplayInfo> = d
        .displays
        .iter()
        .filter(|x| !x.views.is_empty())
        .map(|x| DisplayInfo {
            name: x.name.clone(),
            views: x.views.iter().map(|v| ViewInfo { name: v.name.clone(), raw: v.raw }).collect(),
        })
        .collect();
    if displays.is_empty() || d.colorspaces.is_empty() {
        return Err(crate::i18n::tr("aucun écran ou aucun color space dans la config").into());
    }
    let mut displays = displays;
    let aces1 = if path == super::BUILTIN_CONFIG { add_nuke_views(&d, &mut displays) } else { None };
    let dv: Vec<(String, String)> =
        displays.iter().flat_map(|x| x.views.iter().map(|v| (x.name.clone(), v.name.clone()))).collect();
    // curve 0: inverse ACEScct on 0..1
    let shaper = (0..CURVE_N).map(|i| acescct_inv(i as f32 / (CURVE_N - 1) as f32)).collect();
    let curves = Mutex::new(vec![Curve { data: shaper }]);
    let full = Mutex::new(vec![]);
    let t0 = std::time::Instant::now();
    // parallel analysis (before the window opens)
    let added = |x: &(String, String)| aces1.as_ref().is_some_and(|(_, a)| a.iter().any(|y| y == x));
    let mut views: Vec<View> =
        dv.par_iter().map(|x| if added(x) { View::Lut } else { classify_view(&cfg, &reference, x, &curves) }).collect();
    let aces1 = aces1.map(|(c13, added)| {
        for (k, x) in dv.iter().enumerate().filter(|(_, x)| added.contains(x)) {
            views[k] = if x.1 == ACES1_VIEW {
                View::Aces1 { native: c13.1.contains(&x.0) }
            } else {
                // display curve of a sibling "matrix + curve" view (Un-tone-mapped…)
                dv.iter()
                    .zip(&views)
                    .find_map(|(y, v)| match v {
                        View::Matrix { curve, xmax, .. } if y.0 == x.0 && *curve >= 0 => {
                            Some(View::Direct { curve: *curve, xmax: *xmax })
                        }
                        _ => None,
                    })
                    .unwrap_or(View::Lut)
            };
        }
        c13.0
    });
    let inputs: Vec<Input> = d
        .colorspaces
        .par_iter()
        .map(|cs| {
            classify(&cfg, cs, &reference, &curves, &full).unwrap_or_else(|e| {
                log::warn!("OCIO: color space \"{}\" not converted ({e})", cs.name);
                Input::Raw
            })
        })
        .collect();
    let (curves, full) = (curves.into_inner(), full.into_inner());
    // analysis processors: no longer needed
    cfg.clear_cache();
    log::info!(
        "OCIO: {} color spaces ({} with a full LUT), {} displays / views ({} as LUTs), analysed in {:.0} ms",
        inputs.len(),
        full.len(),
        dv.len(),
        views.iter().filter(|v| v.is_lut()).count(),
        t0.elapsed().as_secs_f64() * 1000.0
    );
    let colorspaces: Vec<CsInfo> = d
        .colorspaces
        .iter()
        .map(|c| CsInfo { name: c.name.clone(), aliases: c.aliases.clone(), encoding: c.encoding.clone(), raw: c.data })
        .collect();
    // roles (scene_linear…) and "raw" searchable as names
    let mut extra = d.roles.clone();
    if let Some(r) = d.colorspaces.iter().find(|c| c.data) {
        extra.push(("raw".into(), r.name.clone()));
    }
    let lookup = build_lookup(&colorspaces, &extra);
    let default_display = if displays.iter().any(|x| x.name == d.default_display) {
        d.default_display.clone()
    } else {
        displays[0].name.clone()
    };
    let name = if d.name.trim().is_empty() {
        std::path::Path::new(path).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or(path.into())
    } else {
        d.name.clone()
    };
    let n_luts = dv.len() * (1 + full.len());
    Ok(ColorConfig {
        config_name: name,
        curve_n: CURVE_N,
        curves,
        luts: (0..n_luts).map(|_| OnceLock::new()).collect(),
        colorspaces,
        displays,
        default_display,
        default_view: d.default_view.clone(),
        lookup,
        ocio: Backend { cfg, reference, inputs, full, dv, views, noop: Default::default(), aces1 },
    })
}

/// Prepares the view LUTs (default display first) so the first display doesn't wait. Runs in the background, until
/// `stop`.
pub fn warm_up(stop: &std::sync::atomic::AtomicBool) {
    crate::cache::lower_thread_priority();
    let c = config();
    let b = &c.ocio;
    let mut order: Vec<usize> = (0..b.dv.len()).filter(|&i| b.views[i].is_lut()).collect();
    order.sort_by_key(|&i| (b.dv[i].0 != c.default_display, b.dv[i].1 != c.default_view));
    let t0 = std::time::Instant::now();
    let n = order.len();
    for i in order {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        c.lut(i);
    }
    b.cfg.clear_cache();
    if let Some(c13) = &b.aces1 {
        c13.clear_cache();
    }
    log::info!("OCIO: {n} view LUTs ready in {:.1} s", t0.elapsed().as_secs_f64());
}

impl Backend {
    /// Conversion from a color space to a display / view.
    pub fn transform(&self, c: &ColorConfig, cs: &str, display: &str, view: &str) -> ColorTransform {
        let t = ColorTransform::passthrough();
        let Some(&ci) = c.lookup.get(&cs.to_lowercase()) else { return t };
        let disp = c.display(display).or_else(|| c.displays.first()).unwrap();
        let vi = disp.views.iter().find(|v| v.name == view).or_else(|| disp.views.first()).unwrap();
        if c.colorspaces[ci].raw || vi.raw {
            return t;
        }
        let Some(k) = self.dv.iter().position(|(d, v)| *d == disp.name && *v == vi.name) else { return t };
        let t = self.build_transform(ci, k);
        // no-op according to OCIO, or measured identity (sRGB file to the sRGB display without rendering…: OCIO's
        // round-trip matrices don't cancel exactly): direct read, exact and faster
        let noop = *self.noop.lock().entry((ci, k)).or_insert_with(|| {
            let added = matches!(self.views[k], View::Aces1 { .. } | View::Direct { .. });
            let ocio_noop = !added
                && self.cfg.apply_view(&c.colorspaces[ci].name, &disp.name, &vi.name, false, &mut []).unwrap_or_else(
                    |e| {
                        log::warn!("OCIO: {} -> {} / {}: {e}", c.colorspaces[ci].name, disp.name, vi.name);
                        true
                    },
                );
            ocio_noop
                || (t.mode == 1
                    && test_points(64, 0.0, 1.0, 5).into_iter().all(|p| {
                        let o = c.apply(&t, p);
                        (0..3).all(|k| (o[k] - p[k]).abs() < 1e-4)
                    }))
        });
        if noop {
            // direct read; the input's linearization stays known for the zebras (HDR: PQ to PQ…)
            let mut p = ColorTransform::passthrough();
            match &self.inputs[ci] {
                Input::Linear(m) => p.m_ref = *m,
                Input::Curve { curve, m } => {
                    p.in_curve = *curve;
                    p.in_lo = CURVE_LO;
                    p.in_hi = CURVE_HI;
                    p.m_ref = *m;
                }
                _ => {}
            }
            return p;
        }
        t
    }

    /// Range of input color space n° `ci` in encoded values, for the zebras.
    /// Linear spaces: 0 to the half-float ceiling. Encoded spaces (video, log, HDR): from the code of linear 0
    /// (black) to 1; ACEScc / ACEScct go up to 1.468, the code of the half-float ceiling.
    pub fn zebra_bounds(&self, c: &ColorConfig, ci: usize) -> (f32, f32) {
        let top = if c.colorspaces[ci].name.to_lowercase().contains("acescc") { acescct_max() } else { 1.0 };
        // first code whose linear value reaches 0 (black), on a curve sampled over [lo, hi]
        let black = |curve: i32, lo: f32, hi: f32| {
            let data = &c.curves[curve as usize].data;
            let n = data.len().max(2);
            data.iter()
                .position(|v| *v >= 0.0)
                .map(|i| lo + (hi - lo) * i as f32 / (n - 1) as f32)
                .unwrap_or(0.0)
                .max(0.0)
        };
        match &self.inputs[ci] {
            Input::Raw | Input::Linear(_) | Input::Full { shaper: -1, .. } => (0.0, HALF_MAX),
            Input::Curve { curve, .. } => (black(*curve, CURVE_LO, CURVE_HI), top),
            // no neutral response known: the generic shaper says nothing about the black code
            Input::Full { shaper: SHAPER, .. } => (0.0, top),
            Input::Full { shaper, lo, hi, .. } => (black(*shaper, *lo, *hi), top),
        }
    }

    /// Color space from the config's file rules for this path (except the default rule).
    pub fn file_rule(&self, path: &str) -> Option<String> {
        self.cfg.file_rule(path)
    }

    fn build_transform(&self, ci: usize, k: usize) -> ColorTransform {
        let mut t = ColorTransform::passthrough();
        // direct view: display curve on the input's own linear values
        if let View::Direct { curve, xmax } = &self.views[k] {
            t.mode = 1;
            t.disp_curve = *curve;
            t.disp_xmax = *xmax;
            match &self.inputs[ci] {
                Input::Raw => return ColorTransform::passthrough(),
                Input::Linear(m) => t.m_ref = *m,
                Input::Curve { curve, m } => {
                    t.in_curve = *curve;
                    t.in_lo = CURVE_LO;
                    t.in_hi = CURVE_HI;
                    t.m_ref = *m;
                }
                Input::Full { shaper, lo, hi, .. } => {
                    t.in_curve = *shaper;
                    t.in_lo = *lo;
                    t.in_hi = *hi;
                }
            }
            return t;
        }
        // "matrix + display curve" view and separable input: exact computation, no LUT
        if let View::Matrix { m, curve, xmax } = &self.views[k] {
            let input = match &self.inputs[ci] {
                Input::Linear(mi) => Some((-1, *mi)),
                Input::Curve { curve, m } => Some((*curve, *m)),
                _ => None,
            };
            if let Some((in_curve, mi)) = input {
                t.mode = 1;
                t.in_curve = in_curve;
                if in_curve >= 0 {
                    t.in_lo = CURVE_LO;
                    t.in_hi = CURVE_HI;
                }
                t.m1 = mat_mul(m, &mi);
                t.m_ref = mi;
                t.disp_curve = *curve;
                t.disp_xmax = *xmax;
                return t;
            }
        }
        t.mode = 3;
        match &self.inputs[ci] {
            Input::Raw => return ColorTransform::passthrough(),
            Input::Linear(m) => {
                t.m1 = *m;
                t.m_ref = *m;
                t.lut = Some(k);
            }
            Input::Curve { curve, m } => {
                t.in_curve = *curve;
                t.in_lo = CURVE_LO;
                t.in_hi = CURVE_HI;
                t.m1 = *m;
                t.m_ref = *m;
                t.lut = Some(k);
            }
            Input::Full { ordinal, shaper, lo, hi, .. } => {
                t.in_curve = *shaper;
                t.in_lo = *lo;
                t.in_hi = *hi;
                t.lut = Some(self.dv.len() * (1 + ordinal) + k);
            }
        }
        t
    }

    /// Input color space -> display / view n° `k`, in place, as OCIO computes it (including the added views).
    fn eval_view(&self, src: &str, k: usize, rgb: &mut [f32]) -> Result<(), String> {
        let (display, view) = &self.dv[k];
        match (&self.views[k], &self.aces1) {
            (View::Aces1 { native }, Some(c13)) => {
                self.cfg.apply_cs(src, ACES_REF, rgb)?;
                if *native {
                    c13.apply_view(ACES_REF, display, view, false, rgb)?;
                } else {
                    c13.apply_vt(view, rgb)?;
                    self.cfg.apply_cs(XYZ_DISPLAY, display, rgb)?;
                }
                Ok(())
            }
            (View::Direct { .. }, _) => Err(format!("{view}: direct view, no OCIO transform")),
            _ => self.cfg.apply_view(src, display, view, false, rgb).map(|_| ()),
        }
    }

    /// Computes LUT n° `i`: view LUT (reference -> display) or full LUT (color space -> display).
    pub fn build_lut(&self, i: usize) -> Lut3d {
        let n = LUT_N;
        let nd = self.dv.len();
        // LUT index = ACEScct(linear value); full LUT: shaped file value
        let (src, (display, view), axis) = if i < nd {
            (self.reference.as_str(), &self.dv[i], (0..n).map(|j| acescct_inv(j as f32 / (n - 1) as f32)).collect())
        } else {
            let ord = (i - nd) / nd;
            let axis = self
                .inputs
                .iter()
                .find_map(|x| match x {
                    Input::Full { ordinal, axis, .. } if *ordinal == ord => Some(axis.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            (self.full[ord].as_str(), &self.dv[(i - nd) % nd], axis)
        };
        let mut rgb = vec![0f32; n * n * n * 3];
        for (p, px) in rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            *px = [axis[p % n], axis[p / n % n], axis[p / (n * n)]];
        }
        const CH: usize = 3 * 8192;
        let k = if i < nd { i } else { (i - nd) % nd };
        let res: Result<(), String> = rgb.par_chunks_mut(CH).try_for_each(|c| self.eval_view(src, k, c));
        if let Err(e) = res {
            log::error!("OCIO: LUT {src} -> {display} / {view} failed: {e}");
        }
        let data = rgb
            .iter()
            .map(|v| f16::from_f32(if v.is_finite() { v.clamp(-65504.0, 65504.0) } else { 0.0 }).to_bits())
            .collect();
        Lut3d { n, data }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OCIO's ACES studio config: sampled conversions compared with OCIO applied pixel by pixel.
    #[test]
    fn studio_config_matches_ocio() {
        let ext = load("ocio://studio-config-latest").unwrap();
        let be = &ext.ocio;
        assert!(be.inputs.iter().filter(|i| matches!(i, Input::Curve { .. })).count() > 10);
        // ACEScc (non-separable AP0 round trip in OCIO), ADX (matrix before the curve) and HLG (luminance-dependent
        // OOTF): full LUTs
        assert!(be.full.iter().all(|n| n == "ACEScc" || n.starts_with("ADX") || n.contains("HLG")), "{:?}", be.full);
        let matrix_views = be.views.iter().filter(|v| matches!(v, View::Matrix { .. })).count();
        assert!(matrix_views >= 10, "{matrix_views}");
        let cases = [
            ("ACEScg", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)", false),
            ("ACEScg", "sRGB - Display", "Un-tone-mapped", true),
            ("ACEScct", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)", false),
            ("ACEScc", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)", false),
            ("ARRI LogC4", "Rec.1886 Rec.709 - Display", "ACES 2.0 - SDR 100 nits (Rec.709)", false),
            ("ARRI LogC4", "Rec.1886 Rec.709 - Display", "Video (colorimetric)", true),
            ("sRGB Encoded Rec.709 (sRGB)", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)", false),
            ("Linear Rec.709 (sRGB)", "Display P3 - Display", "Un-tone-mapped", true),
            ("ACES2065-1", "Rec.2100-PQ - Display", "ACES 2.0 - HDR 1000 nits (P3 D65)", false),
            ("ACES2065-1", "Rec.2100-PQ - Display", "Un-tone-mapped", true),
            // HDR files (encoded for a display) seen on an SDR display
            ("Rec.2100-PQ - Display", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)", false),
            ("Rec.2100-HLG - Display", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)", false),
            // added ACES 1.0 view: display of the ACES 1.3 config, and a display it doesn't have
            ("ACEScg", "sRGB - Display", ACES1_VIEW, false),
            // (very saturated log codes outside AP1: the ACES 1.0 RRT is too sharp there for a 65³ LUT, like
            // the former pre-baked table; not tested)
            ("ACEScg", "Gamma 2.2 Rec.709 - Display", ACES1_VIEW, false),
            ("ACEScc", "Rec.1886 Rec.709 - Display", ACES1_VIEW, false),
        ];
        for (cs, d, v, exact) in cases {
            let t = ext.transform(cs, d, v);
            assert_eq!(t.mode == 1, exact, "{cs} -> {d} / {v}: mode {}", t.mode);
            let pts = test_points(2000, 0.0, 1.0, 7);
            // linear values from -8 to +6 stops around 0.18, values 0..1 for the other encodings
            let lin = ext.cs(cs).unwrap().encoding == "scene-linear";
            let pts: Vec<[f32; 3]> =
                pts.iter().map(|p| if lin { p.map(|u| 0.18 * (u * 14.0 - 8.0).exp2()) } else { *p }).collect();
            let mut want: Vec<f32> = pts.iter().flatten().copied().collect();
            let k = be.dv.iter().position(|x| x.0 == d && x.1 == v).unwrap();
            be.eval_view(cs, k, &mut want).unwrap();
            let (mut maxe, mut sum, mut over) = (0f32, 0f32, 0);
            for (p, w) in pts.iter().zip(want.as_chunks::<3>().0) {
                let o = ext.apply(&t, *p);
                for k in 0..3 {
                    let e = (o[k].clamp(0.0, 1.0) - w[k].clamp(0.0, 1.0)).abs() * 255.0;
                    maxe = maxe.max(e);
                    sum += e;
                    over += (e > 2.0) as usize;
                }
            }
            let mean = sum / (pts.len() * 3) as f32;
            if exact {
                assert!(maxe < 0.5, "{cs} -> {d} / {v}: max error {maxe:.2}/255");
            } else {
                // 65³ LUT: very saturated colors (random points over 14 stops per channel) deviate more; fewer than
                // 5 % beyond 2/255
                assert!(
                    mean < 0.5 && over * 20 < pts.len() * 3,
                    "{cs} -> {d} / {v}: mean {mean:.2}/255, {over} > 2/255"
                );
            }
        }
        // sRGB to the sRGB display without rendering: (almost) identity
        let t = ext.transform("sRGB Encoded Rec.709 (sRGB)", "sRGB - Display", "Un-tone-mapped");
        for p in test_points(200, 0.0, 1.0, 9) {
            let o = ext.apply(&t, p);
            assert!((0..3).all(|k| (o[k] - p[k]).abs() < 0.5 / 255.0), "{p:?} -> {o:?}");
        }
        // zebras: reference linear value of an HDR file (100-nit white is 1)
        let pq = |nits: f32| {
            let (m1, m2, c1, c2, c3) = (0.159_301_76, 78.843_75, 0.835_937_5, 18.851_563, 18.6875);
            let y = (nits / 10000.0).powf(m1);
            ((c1 + c2 * y) / (1.0 + c3 * y)).powf(m2)
        };
        let t = ext.transform("Rec.2100-PQ - Display", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)");
        for (nits, want) in [(100.0, 1.0), (1000.0, 10.0)] {
            let v = pq(nits);
            let l = ext.curve_eval(t.in_curve, t.in_lo, t.in_hi, v);
            let g = mv(&t.m_ref, [l, l, l]);
            assert!(g.iter().all(|x| (x / want - 1.0).abs() < 0.02), "PQ {nits} nits -> {g:?}");
        }
        // HLG: neutral response as the shaper; BT.2408 reference white (75 %) = 203 nits, i.e. 2.03
        let t = ext.transform("Rec.2100-HLG - Display", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)");
        assert!(t.in_curve > SHAPER, "{}", t.in_curve);
        let l = ext.curve_eval(t.in_curve, t.in_lo, t.in_hi, 0.75);
        assert!((l / 2.03 - 1.0).abs() < 0.03, "HLG 75 % -> {l}");
        // no rendering to the same display: direct read, linearization kept for the zebras
        let t = ext.transform("Rec.2100-PQ - Display", "Rec.2100-PQ - Display", "Un-tone-mapped");
        assert!(t.mode == 0 && t.in_curve >= 0, "mode {}", t.mode);
        assert_eq!(ext.resolve("lin_srgb").as_deref(), Some("Linear Rec.709 (sRGB)"));
        assert_eq!(ext.resolve("scene_linear").as_deref(), Some("ACEScg"));
        assert!(load("/does/not/exist.ocio").is_err());
    }

    /// Measurements (cargo test --release perf_audit -- --ignored --nocapture): config analysis, 3D LUTs.
    #[test]
    #[ignore]
    fn perf_audit() {
        let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
        let rss = || {
            let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
            s.lines().find(|l| l.starts_with("VmRSS")).map(|l| l.to_string()).unwrap_or_default()
        };
        eprintln!("memory before: {}", rss());
        let t0 = std::time::Instant::now();
        let ext = load("ocio://studio-config-latest").unwrap();
        eprintln!("config analysis: {:.0} ms; memory after: {}", ms(t0), rss());
        let be = &ext.ocio;
        let nd = be.dv.len();
        let (mut view_ms, mut views) = (0.0, 0);
        for (k, v) in be.views.iter().enumerate() {
            if v.is_lut() {
                let t = std::time::Instant::now();
                std::hint::black_box(be.build_lut(k));
                view_ms += ms(t);
                views += 1;
            }
        }
        eprintln!("{views} view LUTs: {view_ms:.0} ms in all ({:.1} ms each)", view_ms / views as f64);
        for (o, name) in be.full.iter().enumerate() {
            let t = std::time::Instant::now();
            std::hint::black_box(be.build_lut(nd * (1 + o)));
            eprintln!("full LUT {name} (1 display / view): {:.0} ms", ms(t));
        }
        be.cfg.clear_cache();
        eprintln!("memory after the LUTs (OCIO cache cleared): {}", rss());
        eprintln!("possible full LUTs: {} ({} inputs × {nd} displays / views)", be.full.len() * nd, be.full.len());
    }

    /// Minimal handwritten config: non-separable 3D LUT input, roles, expected values.
    #[test]
    fn custom_config_with_3d_lut() {
        let dir = std::env::temp_dir().join(format!("checkmate_ocio_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // non-separable 2×2×2 3D LUT: R × G, G, B
        let mut cube = String::from("LUT_3D_SIZE 2\n");
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    cube += &format!("{} {g} {b}\n", r * g);
                }
            }
        }
        std::fs::write(dir.join("mix.cube"), cube).unwrap();
        std::fs::write(
            dir.join("config.ocio"),
            "ocio_profile_version: 2\n\
             search_path: .\n\
             roles:\n  scene_linear: lin\n  default: lin\n\
             file_rules:\n\
             \x20 - !<Rule> {name: gamma, pattern: \"*_g22*\", extension: \"*\", colorspace: g22}\n\
             \x20 - !<Rule> {name: Default, colorspace: default}\n\
             displays:\n  sRGB:\n    - !<View> {name: Gamma, colorspace: g22}\n    - !<View> {name: Raw, colorspace: raw}\n\
             colorspaces:\n\
             \x20 - !<ColorSpace> {name: lin, encoding: scene-linear}\n\
             \x20 - !<ColorSpace>\n    name: g22\n    to_scene_reference: !<ExponentTransform> {value: 2.2}\n\
             \x20 - !<ColorSpace>\n    name: mixed\n    to_scene_reference: !<FileTransform> {src: mix.cube, interpolation: linear}\n\
             \x20 - !<ColorSpace> {name: raw, isdata: true}\n",
        )
        .unwrap();
        let c = load(dir.join("config.ocio").to_str().unwrap()).unwrap();
        let b = &c.ocio;
        assert!(matches!(b.inputs[0], Input::Linear(_)));
        assert!(matches!(b.inputs[1], Input::Curve { .. }));
        assert!(matches!(b.inputs[2], Input::Full { .. }));
        assert!(matches!(b.inputs[3], Input::Raw));
        assert_eq!(c.resolve("Raw").as_deref(), Some("raw"));
        let t = c.transform("lin", "sRGB", "Gamma");
        let o = c.apply(&t, [0.18, 0.5, 1.0]);
        let want = [0.18f32, 0.5, 1.0].map(|x| x.powf(1.0 / 2.2));
        assert!(close_to(o, want, 0.003), "{o:?} / {want:?}");
        // g22 file to the Gamma view: no-op
        assert_eq!(c.transform("g22", "sRGB", "Gamma").mode, 0);
        let t = c.transform("mixed", "sRGB", "Gamma");
        let o = c.apply(&t, [0.25, 0.5, 0.75]);
        let want = [0.125f32, 0.5, 0.75].map(|x| x.powf(1.0 / 2.2));
        assert!(close_to(o, want, 0.004), "{o:?} / {want:?}");
        assert_eq!(c.transform("lin", "sRGB", "Raw").mode, 0);
        // file rules: after the color space written in the file, before the defaults
        let p = std::path::Path::new("/project/plate_g22.0001.exr");
        let (cs, why) = c.detect(&Meta::default(), FileKind::Exr, Some(p));
        assert_eq!(cs, "g22", "{why}");
        let (cs, _) = c.detect(&Meta::default(), FileKind::Exr, Some(std::path::Path::new("/project/plate.0001.exr")));
        assert_eq!(cs, "lin");
        let meta = Meta { text: vec![("colorspace".into(), "mixed".into())], ..Meta::default() };
        assert_eq!(c.detect(&meta, FileKind::Exr, Some(p)).0, "mixed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn close_to(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() <= tol)
    }
}
