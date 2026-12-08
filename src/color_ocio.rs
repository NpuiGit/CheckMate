//! Config OCIO (intégrée à OpenColorIO, fichier .ocio, variable OCIO) échantillonnée pour `color.rs`.
//!
//! Tout passe par l'espace linéaire de référence de la config (rôle `scene_linear`) :
//! - entrée : chaque color space est ramené à « courbe 1D identique sur R, V, B puis matrice 3×3 » vers cet
//!   espace, si OCIO le confirme sur des points de test (cas des configs ACES, des logs caméra, des gammas…).
//!   Sinon (LUT 3D, transformations non séparables) : LUT 3D complète, color space -> écran, par view ;
//! - view : « matrice puis courbe d'écran » (mode 1 du shader, exact) quand son inverse se décompose comme une
//!   entrée (Un-tone-mapped, Video…) ; sinon une LUT 3D par écran / view, indexée en ACEScct de la valeur
//!   linéaire de référence (mode 3, transformations de rendu ACES…), calculée par OCIO à la première demande
//!   (un fil de fond les prépare au lancement).
//!
//! Le shader, le cache 8 bits et l'export appliquent ensuite ces données comme celles de la config intégrée.

use super::*;
use crate::ocio;
use parking_lot::Mutex;

/// points par côté des LUT 3D
const LUT_N: usize = 65;
/// points des courbes 1D
const CURVE_N: usize = 4096;
/// domaine des courbes d'entrée non linéaires
const CURVE_LO: f32 = -0.36;
const CURVE_HI: f32 = 1.5;
/// courbe 0 : mise en forme ACEScct inverse sur 0..1, pour les LUT complètes indexées par la valeur du fichier
/// quand la réponse neutre de l'entrée n'est pas monotone
const SHAPER: i32 = 0;

type M3 = [[f32; 3]; 3];

/// Inverse de `acescct` : ACEScct -> linéaire.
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
    /// données (normales, ID…) : affichées telles quelles
    Raw,
    /// matrice seule vers l'espace de référence
    Linear(M3),
    /// courbe 1D puis matrice vers l'espace de référence
    Curve { curve: i32, m: M3 },
    /// non séparable (HLG, ACEScc, ADX…) : LUT complète n° `ordinal` par écran / view. `shaper` : courbe de mise
    /// en forme (-1 : aucune, entrée déjà linéaire), de préférence la réponse neutre de l'entrée vers la référence
    /// (les zébras mesurent alors la luminance de référence) ; `axis` : valeurs du fichier aux nœuds de la LUT
    Full { ordinal: usize, shaper: i32, lo: f32, hi: f32, axis: Vec<f32> },
}

#[derive(Clone, Debug)]
enum View {
    /// LUT 3D de view (n° = rang de l'écran / view)
    Lut,
    /// référence -> matrice `m` -> courbe d'écran `curve` (-1 : aucune) indexée par (v / xmax)^(1/4)
    Matrix { m: M3, curve: i32, xmax: f32 },
}

/// Résultat de la décomposition d'une conversion : `sortie = m · courbe(entrée)`.
enum Decomp {
    Linear(M3),
    Curve(Vec<f32>, M3),
}

pub struct Backend {
    cfg: ocio::Config,
    /// color space linéaire de référence (rôle scene_linear)
    reference: String,
    /// par color space (même ordre que `ColorConfig::colorspaces`)
    inputs: Vec<Input>,
    /// color spaces en LUT complète, par numéro d'ordre
    full: Vec<String>,
    /// écran / view de chaque LUT de view (LUT n° 0..dv.len())
    dv: Vec<(String, String)>,
    /// forme de chaque écran / view (même ordre que `dv`)
    views: Vec<View>,
    /// (color space, LUT de view) -> conversion sans effet selon OCIO
    noop: parking_lot::Mutex<HashMap<(usize, usize), bool>>,
}

type Eval<'a> = dyn Fn(&[[f32; 3]]) -> Result<(Vec<[f32; 3]>, bool), String> + 'a;

/// Valeurs d'entrée -> sortie OCIO, color space vers color space.
fn eval_cs(cfg: &ocio::Config, src: &str, dst: &str, pts: &[[f32; 3]]) -> Result<(Vec<[f32; 3]>, bool), String> {
    let mut v: Vec<f32> = pts.iter().flatten().copied().collect();
    let noop = cfg.apply_cs(src, dst, &mut v)?;
    Ok((v.as_chunks::<3>().0.to_vec(), noop))
}

/// Valeurs d'entrée -> sortie OCIO, color space vers écran / view (ou l'inverse).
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

/// Points de test reproductibles dans [lo, hi]³.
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

/// Courbe échantillonnée sur [lo, hi], interpolée comme `ColorConfig::curve_eval`.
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

/// Cherche `sortie = m · f(entrée)` (f identique sur R, V, B, échantillonnée sur [CURVE_LO, CURVE_HI]),
/// vérifié sur des points de test. None : conversion non séparable.
fn decompose(eval: &Eval) -> Result<Option<Decomp>, String> {
    // matrice seule ?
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
    // courbe 1D (prise sur le gris, composante k la plus grande) puis matrice normalisée en conséquence ?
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

/// Ajoute une courbe, renvoie son numéro.
fn push(curves: &Mutex<Vec<Curve>>, c: Curve) -> i32 {
    let mut curves = curves.lock();
    curves.push(c);
    curves.len() as i32 - 1
}

/// Décompose un color space d'entrée (vers la référence) ; ajoute sa courbe à `curves` s'il en a une.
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
                // nœuds de la LUT : valeur du fichier dont la réponse neutre vaut le nœud ACEScct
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

/// Réponse d'un color space sur l'axe neutre (moyenne R, G, B dans la référence), si elle est croissante :
/// sert de mise en forme aux LUT complètes et de linéarisation approchée pour les zébras.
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

/// Inverse d'une courbe croissante échantillonnée sur [lo, hi] (bornée au domaine).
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

/// Forme d'une view : son inverse (écran -> référence) est-il « courbe puis matrice » ? Alors la view est
/// « matrice inverse puis courbe inverse », calculée exactement (mode 1) ; la courbe d'écran est échantillonnée
/// par OCIO dans le sens direct. Sinon (rendu ACES…, view non inversible) : LUT 3D.
fn classify_view(cfg: &ocio::Config, reference: &str, dv: &(String, String), curves: &Mutex<Vec<Curve>>) -> View {
    let Ok(Some(d)) = decompose(&|p: &[[f32; 3]]| eval_view(cfg, reference, dv, true, p)) else { return View::Lut };
    let (m_inv, curve) = match d {
        Decomp::Linear(m) => (m, None),
        Decomp::Curve(data, m) => (m, Some(data)),
    };
    let Some(m) = inverse(&m_inv) else { return View::Lut };
    // valeur linéaire d'écran du blanc (code 1) : borne de la courbe
    let xmax = curve.as_ref().map(|c| curve_at(c, CURVE_LO, CURVE_HI, 1.0)).unwrap_or(1.0);
    if !(xmax.is_finite() && xmax > 1e-6) {
        return View::Lut;
    }
    let mut disp = None;
    if curve.is_some() {
        // courbe d'écran directe : g(y) pour y = xmax · u⁴, lue par OCIO sur la référence m_inv · (y, y, y)
        let ys: Vec<f32> = (0..CURVE_N).map(|i| xmax * (i as f32 / (CURVE_N - 1) as f32).powi(4)).collect();
        let pts: Vec<[f32; 3]> = ys.iter().map(|&y| mv(&m_inv, [y, y, y])).collect();
        let Ok((out, _)) = eval_view(cfg, reference, dv, false, &pts) else { return View::Lut };
        let data: Vec<f32> = out.iter().map(|o| o[0]).collect();
        if !data.iter().all(|v| v.is_finite()) {
            return View::Lut;
        }
        disp = Some(data);
    }
    // vérification dans le sens direct, sur des valeurs de référence qui tombent dans [0, xmax]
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

/// Lit une config OCIO et prépare ses données (les LUT sont calculées plus tard, à la demande).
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
    let dv: Vec<(String, String)> =
        displays.iter().flat_map(|x| x.views.iter().map(|v| (x.name.clone(), v.name.clone()))).collect();
    // courbe 0 : ACEScct inverse sur 0..1
    let shaper = (0..CURVE_N).map(|i| acescct_inv(i as f32 / (CURVE_N - 1) as f32)).collect();
    let curves = Mutex::new(vec![Curve { data: shaper }]);
    let full = Mutex::new(vec![]);
    let t0 = std::time::Instant::now();
    // analyse en parallèle (avant l'ouverture de la fenêtre)
    let views: Vec<View> = dv.par_iter().map(|x| classify_view(&cfg, &reference, x, &curves)).collect();
    let inputs: Vec<Input> = d
        .colorspaces
        .par_iter()
        .map(|cs| {
            classify(&cfg, cs, &reference, &curves, &full).unwrap_or_else(|e| {
                log::warn!("OCIO : color space « {} » non converti ({e})", cs.name);
                Input::Raw
            })
        })
        .collect();
    let (curves, full) = (curves.into_inner(), full.into_inner());
    // processeurs d'analyse : inutiles ensuite
    cfg.clear_cache();
    log::info!(
        "OCIO : {} color spaces ({} en LUT complète), {} écrans / views ({} en LUT), analysés en {:.0} ms",
        inputs.len(),
        full.len(),
        dv.len(),
        views.iter().filter(|v| matches!(v, View::Lut)).count(),
        t0.elapsed().as_secs_f64() * 1000.0
    );
    let colorspaces: Vec<CsInfo> = d
        .colorspaces
        .iter()
        .map(|c| CsInfo { name: c.name.clone(), aliases: c.aliases.clone(), encoding: c.encoding.clone(), raw: c.data })
        .collect();
    // rôles (scene_linear…) et « raw » cherchables comme des noms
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
        ocio: Backend { cfg, reference, inputs, full, dv, views, noop: Default::default() },
    })
}

/// Prépare en fond les LUT de view (écran par défaut d'abord) pour ne pas attendre au premier affichage.
pub fn warm_up() {
    std::thread::spawn(|| {
        crate::cache::lower_thread_priority();
        let c = config();
        let b = &c.ocio;
        let mut order: Vec<usize> = (0..b.dv.len()).filter(|&i| matches!(b.views[i], View::Lut)).collect();
        order.sort_by_key(|&i| (b.dv[i].0 != c.default_display, b.dv[i].1 != c.default_view));
        let t0 = std::time::Instant::now();
        let n = order.len();
        for i in order {
            c.lut(i);
        }
        b.cfg.clear_cache();
        log::info!("OCIO : {n} LUT de view prêtes en {:.1} s", t0.elapsed().as_secs_f64());
    });
}

impl Backend {
    /// Conversion d'un color space vers un écran / une view.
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
        // sans effet selon OCIO, ou identité à la mesure (fichier sRGB vers l'écran sRGB sans rendu… : les
        // matrices aller-retour d'OCIO ne s'annulent pas exactement) : lecture directe, exacte et plus rapide
        let noop = *self.noop.lock().entry((ci, k)).or_insert_with(|| {
            let ocio_noop = self
                .cfg
                .apply_view(&c.colorspaces[ci].name, &disp.name, &vi.name, false, &mut [])
                .unwrap_or_else(|e| {
                    log::warn!("OCIO : {} -> {} / {} : {e}", c.colorspaces[ci].name, disp.name, vi.name);
                    true
                });
            ocio_noop
                || (t.mode == 1
                    && test_points(64, 0.0, 1.0, 5).into_iter().all(|p| {
                        let o = c.apply(&t, p);
                        (0..3).all(|k| (o[k] - p[k]).abs() < 1e-4)
                    }))
        });
        if noop {
            // lecture directe ; la linéarisation de l'entrée reste connue pour les zébras (HDR : PQ vers PQ…)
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

    /// Color space des règles de fichiers de la config pour ce chemin (hors règle par défaut).
    pub fn file_rule(&self, path: &str) -> Option<String> {
        self.cfg.file_rule(path)
    }

    fn build_transform(&self, ci: usize, k: usize) -> ColorTransform {
        let mut t = ColorTransform::passthrough();
        // vue « matrice + courbe d'écran » et entrée séparable : calcul exact, sans LUT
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

    /// Calcule la LUT n° `i` : LUT de view (référence -> écran) ou LUT complète (color space -> écran).
    pub fn build_lut(&self, i: usize) -> Lut3d {
        let n = LUT_N;
        let nd = self.dv.len();
        // index de la LUT = ACEScct(valeur linéaire) ; LUT complète : valeur du fichier mise en forme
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
        let res: Result<(), String> =
            rgb.par_chunks_mut(CH).try_for_each(|c| self.cfg.apply_view(src, display, view, false, c).map(|_| ()));
        if let Err(e) = res {
            log::error!("OCIO : LUT {src} -> {display} / {view} impossible : {e}");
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

    /// Config ACES studio d'OCIO : conversions échantillonnées comparées à OCIO appliqué pixel par pixel.
    #[test]
    fn studio_config_matches_ocio() {
        let ext = load("ocio://studio-config-latest").unwrap();
        let be = &ext.ocio;
        assert!(be.inputs.iter().filter(|i| matches!(i, Input::Curve { .. })).count() > 10);
        // ACEScc (aller-retour AP0 non séparable dans OCIO), ADX (matrice avant la courbe) et HLG (OOTF selon
        // la luminance) : LUT complètes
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
            // fichiers HDR (encodés pour un écran) vus sur un écran SDR et HDR
            ("Rec.2100-PQ - Display", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)", false),
            ("Rec.2100-HLG - Display", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)", false),
        ];
        for (cs, d, v, exact) in cases {
            let t = ext.transform(cs, d, v);
            assert_eq!(t.mode == 1, exact, "{cs} -> {d} / {v} : mode {}", t.mode);
            let pts = test_points(2000, 0.0, 1.0, 7);
            // valeurs linéaires de -8 à +6 stops autour de 0.18, valeurs 0..1 pour les autres encodages
            let lin = ext.cs(cs).unwrap().encoding == "scene-linear";
            let pts: Vec<[f32; 3]> =
                pts.iter().map(|p| if lin { p.map(|u| 0.18 * (u * 14.0 - 8.0).exp2()) } else { *p }).collect();
            let mut want: Vec<f32> = pts.iter().flatten().copied().collect();
            be.cfg.apply_view(cs, d, v, false, &mut want).unwrap();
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
                assert!(maxe < 0.5, "{cs} -> {d} / {v} : écart max {maxe:.2}/255");
            } else {
                // LUT 65³ : comme la config intégrée, des couleurs très saturées (points tirés au hasard sur
                // 14 stops par canal) s'écartent davantage ; moins de 5 % au-delà de 2/255
                assert!(
                    mean < 0.5 && over * 20 < pts.len() * 3,
                    "{cs} -> {d} / {v} : moyenne {mean:.2}/255, {over} > 2/255"
                );
            }
        }
        // sRGB vers l'écran sRGB sans rendu : (presque) l'identité
        let t = ext.transform("sRGB Encoded Rec.709 (sRGB)", "sRGB - Display", "Un-tone-mapped");
        for p in test_points(200, 0.0, 1.0, 9) {
            let o = ext.apply(&t, p);
            assert!((0..3).all(|k| (o[k] - p[k]).abs() < 0.5 / 255.0), "{p:?} -> {o:?}");
        }
        // zébras : linéaire de référence d'un fichier HDR (le blanc de 100 nits vaut 1)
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
        // HLG : réponse neutre en mise en forme ; blanc de référence BT.2408 (75 %) = 203 nits, soit 2.03
        let t = ext.transform("Rec.2100-HLG - Display", "sRGB - Display", "ACES 2.0 - SDR 100 nits (Rec.709)");
        assert!(t.in_curve > SHAPER, "{}", t.in_curve);
        let l = ext.curve_eval(t.in_curve, t.in_lo, t.in_hi, 0.75);
        assert!((l / 2.03 - 1.0).abs() < 0.03, "HLG 75 % -> {l}");
        // sans rendu vers le même écran : lecture directe, linéarisation gardée pour les zébras
        let t = ext.transform("Rec.2100-PQ - Display", "Rec.2100-PQ - Display", "Un-tone-mapped");
        assert!(t.mode == 0 && t.in_curve >= 0, "mode {}", t.mode);
        assert_eq!(ext.resolve("lin_srgb").as_deref(), Some("Linear Rec.709 (sRGB)"));
        assert_eq!(ext.resolve("scene_linear").as_deref(), Some("ACEScg"));
        assert!(load("/nexiste/pas.ocio").is_err());
    }

    /// Mesures (cargo test --release perf_audit -- --ignored --nocapture) : analyse de la config, LUT 3D.
    #[test]
    #[ignore]
    fn perf_audit() {
        let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
        let rss = || {
            let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
            s.lines().find(|l| l.starts_with("VmRSS")).map(|l| l.to_string()).unwrap_or_default()
        };
        eprintln!("mémoire avant : {}", rss());
        let t0 = std::time::Instant::now();
        let ext = load("ocio://studio-config-latest").unwrap();
        eprintln!("analyse de la config : {:.0} ms ; mémoire après : {}", ms(t0), rss());
        let be = &ext.ocio;
        let nd = be.dv.len();
        let (mut view_ms, mut views) = (0.0, 0);
        for (k, v) in be.views.iter().enumerate() {
            if matches!(v, View::Lut) {
                let t = std::time::Instant::now();
                std::hint::black_box(be.build_lut(k));
                view_ms += ms(t);
                views += 1;
            }
        }
        eprintln!("{views} LUT de view : {view_ms:.0} ms en tout ({:.1} ms chacune)", view_ms / views as f64);
        for (o, name) in be.full.iter().enumerate() {
            let t = std::time::Instant::now();
            std::hint::black_box(be.build_lut(nd * (1 + o)));
            eprintln!("LUT complète {name} (1 écran / view) : {:.0} ms", ms(t));
        }
        be.cfg.clear_cache();
        eprintln!("mémoire après les LUT (cache OCIO vidé) : {}", rss());
        eprintln!("LUT complètes possibles : {} ({} entrées × {nd} écrans / views)", be.full.len() * nd, be.full.len());
    }

    /// Config minimale écrite à la main : LUT 3D non séparable en entrée, rôles, valeurs attendues.
    #[test]
    fn custom_config_with_3d_lut() {
        let dir = std::env::temp_dir().join(format!("checkmate_ocio_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // LUT 3D 2×2×2 non séparable : R × V, V, B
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
        // fichier en g22 vers la view Gamma : sans effet
        assert_eq!(c.transform("g22", "sRGB", "Gamma").mode, 0);
        let t = c.transform("mixed", "sRGB", "Gamma");
        let o = c.apply(&t, [0.25, 0.5, 0.75]);
        let want = [0.125f32, 0.5, 0.75].map(|x| x.powf(1.0 / 2.2));
        assert!(close_to(o, want, 0.004), "{o:?} / {want:?}");
        assert_eq!(c.transform("lin", "sRGB", "Raw").mode, 0);
        // règles de fichiers : après le color space écrit dans le fichier, avant les défauts
        let p = std::path::Path::new("/projet/plate_g22.0001.exr");
        let (cs, why) = c.detect(&Meta::default(), FileKind::Exr, Some(p));
        assert_eq!(cs, "g22", "{why}");
        let (cs, _) = c.detect(&Meta::default(), FileKind::Exr, Some(std::path::Path::new("/projet/plate.0001.exr")));
        assert_eq!(cs, "lin");
        let meta = Meta { text: vec![("colorspace".into(), "mixed".into())], ..Meta::default() };
        assert_eq!(c.detect(&meta, FileKind::Exr, Some(p)).0, "mixed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn close_to(a: [f32; 3], b: [f32; 3], tol: f32) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() <= tol)
    }
}
