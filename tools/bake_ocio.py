"""Précalcul de la gestion couleur de CheckMate (Rust) à partir de la studio-config ACES d'OpenColorIO.

Décomposition utilisée par le shader (exacte sauf les view transforms ACES 2.0, en LUT 3D) :
  entrée   : lin = M_in · courbe_in(code)            (courbe 1D par color space, identique sur R V B)
  view     : - matrice (Un-tone-mapped, Video) : xyz = M_vt · lin
             - ACES 2.0 : xyz = LUT3D(ACEScct(AP0->AP1 · lin))   (sortie stockée en |v|^(1/2.4) signé)
  écran    : code = courbe_disp(M_disp · xyz)        (courbe 1D, miroir pour les négatifs)
  sinon    : LUT 3D complète ACEScct -> code écran (écrans non séparables : HLG)
Views ajoutées à la config :
  - « ACES 1.0 - SDR Video » prise dans la studio-config ACES 1.3 (même que Nuke), en LUT 3D, sur les écrans SDR ;
  - « sRGB » (écran sRGB) : courbe sRGB appliquée directement aux valeurs linéaires d'entrée, sans changement de
    primaires ni tone mapping (view « sRGB » de la config nuke-default) : vt_kind « direct ».
Sortie : ocio_bake.bin (en-tête JSON + données binaires compressées zlib).
Usage : python bake_ocio.py <sortie.bin>
"""
import json
import struct
import sys
import zlib

import numpy as np
import PyOpenColorIO as ocio

cfg = ocio.Config.CreateFromFile("ocio://studio-config-latest")
# config ACES 1.3 : view transforms ACES 1.0 (même référence ACES2065-1 et même espace écran XYZ D65)
cfg13 = ocio.Config.CreateFromFile("ocio://studio-config-v2.2.0_aces-v1.3_ocio-v2.4")
ACES1_VIEWS = ["ACES 1.0 - SDR Video"]
DIRECT_VIEW = ("sRGB", ["sRGB - Display"])
REF = "ACES2065-1"
XYZ = "CIE XYZ-D65 - Display-referred"
D65 = np.array([0.95047, 1.0, 1.08883], np.float64)
CURVE_N = 4096
LUT_N = 65
SKIP_CS = {"ADX10", "ADX16"}          # densités film : non séparables, non proposés


def apply(proc, arr):
    a = np.ascontiguousarray(np.asarray(arr, np.float32).reshape(-1, 3)).copy()
    proc.getDefaultCPUProcessor().applyRGB(a)
    return a.astype(np.float64)


def P(src, dst):
    return cfg.getProcessor(src, dst)


AP0_TO_AP1 = np.stack([apply(P("ACES2065-1", "ACEScg"), np.eye(3)[i][None])[0] for i in range(3)], 1)


def acescct(x):
    x = np.asarray(x, np.float64)
    return np.where(x <= 0.0078125, 10.5402377416545 * x + 0.0729055341958355,
                    (np.log2(np.maximum(x, 1e-30)) + 9.72) / 17.52)


def interp_curve(curve, lo, hi, x):
    t = (np.clip(x, lo, hi) - lo) / (hi - lo) * (CURVE_N - 1)
    i = np.minimum(np.floor(t).astype(int), CURVE_N - 2)
    f = t - i
    return curve[i] * (1 - f) + curve[i + 1] * f


def disp_curve_eval(curve, xmax, x):
    """courbe écran : indexée par u = (|x|/xmax)^(1/4), miroir pour les négatifs."""
    u = np.clip(np.abs(x) / xmax, 0, 1) ** 0.25
    return np.sign(x) * interp_curve(curve, 0.0, 1.0, u)


def tetra(lut, x):
    n = lut.shape[0]
    x = np.clip(x, 0, 1) * (n - 1)
    i = np.minimum(np.floor(x).astype(int), n - 2)
    f = x - i
    fr, fg, fb = f[:, 0:1], f[:, 1:2], f[:, 2:3]
    r, g, b = i[:, 0], i[:, 1], i[:, 2]

    def L(dr, dg, db):
        return lut[r + dr, g + dg, b + db]
    c000, c111 = L(0, 0, 0), L(1, 1, 1)
    out = np.zeros_like(c000)
    conds = [
        (fr > fg) & (fg > fb), (fr > fb) & (fb >= fg), (fb >= fr) & (fr > fg),
        (fg >= fr) & (fr > fb), (fg > fb) & (fb >= fr), (fb >= fg) & (fg >= fr),
    ]
    # (ordre des axes, coins intermédiaires)
    tables = [
        ((fr, fg, fb), L(1, 0, 0), L(1, 1, 0)), ((fr, fb, fg), L(1, 0, 0), L(1, 0, 1)),
        ((fb, fr, fg), L(0, 0, 1), L(1, 0, 1)), ((fg, fr, fb), L(0, 1, 0), L(1, 1, 0)),
        ((fg, fb, fr), L(0, 1, 0), L(0, 1, 1)), ((fb, fg, fr), L(0, 0, 1), L(0, 1, 1)),
    ]
    done = np.zeros(len(x), bool)
    for cond, ((a, b_, c_), c1, c2) in zip(conds, tables):
        m = cond[:, 0] & ~done
        res = (1 - a) * c000 + (a - b_) * c1 + (b_ - c_) * c2 + c_ * c111
        out[m] = res[m]
        done |= m
    return out


def enc24(v):
    return np.sign(v) * np.abs(v) ** (1 / 2.4)


def dec24(v):
    return np.sign(v) * np.abs(v) ** 2.4


# ------------------------------------------------------------------ entrées
colorspaces = []
curves = []          # liste de (lo, hi, np.array CURVE_N)
rng = np.random.default_rng(0)
for cs in cfg.getColorSpaces(ocio.SEARCH_REFERENCE_SPACE_SCENE, ocio.COLORSPACE_ACTIVE):
    name = cs.getName()
    if name in SKIP_CS:
        continue
    enc = cs.getEncoding() or ""
    entry = {"name": name, "aliases": list(cs.getAliases()), "encoding": enc, "curve": -1,
             "matrix": np.eye(3).tolist(), "raw": name == "Raw"}
    if name != "Raw":
        proc = P(name, REF)
        if enc == "scene-linear":
            M = np.stack([apply(proc, np.eye(3)[i][None])[0] for i in range(3)], 1)
            X = rng.random((2000, 3)) * 4 - 0.5
            err = np.abs(apply(proc, X) - X @ M.T).max()
        else:
            lo, hi = (0.0, 1.0) if enc == "sdr-video" else (-0.36, 1.5)
            t = np.linspace(lo, hi, CURVE_N)
            g = apply(proc, np.stack([t, t, t], 1))
            curve = g[:, 1]
            X = rng.random((4000, 3)) * (hi - lo) + lo
            C = interp_curve(curve, lo, hi, X)
            F = apply(proc, X)
            M = np.linalg.lstsq(C, F, rcond=None)[0].T
            err = np.abs(C @ M.T - F).max() / max(1.0, np.abs(F).max())
            entry["curve"] = len(curves)
            curves.append((lo, hi, curve))
        entry["matrix"] = M.tolist()
        entry["fit_err"] = float(err)
        if err > 1e-3:
            print("  !! décomposition imprécise :", name, err)
    colorspaces.append(entry)
print(len(colorspaces), "color spaces d'entrée")

# ---------------------------------------------------------------- écrans
displays = []
for d in cfg.getDisplays():
    proc = P(XYZ, d)
    t_hdr = apply(proc, (D65 * 1.0)[None])[0]
    hdr = t_hdr[1] < 0.9          # 100 nits loin du blanc écran : HDR
    xmax = 100.0 if hdr else 1.0
    u = np.linspace(0, 1, CURVE_N)
    xs = xmax * u ** 4
    g = apply(proc, xs[:, None] * D65[None])
    curve = g[:, 1]
    # matrice : moindres carrés sur des couleurs peu saturées (sorties dans la partie non écrêtée)
    inv = lambda y: np.interp(y, curve, xs)
    lvl = 0.5 * xmax if hdr else 0.4
    Xf = D65[None] * lvl * (1 + 0.25 * (rng.random((3000, 3)) - 0.5))
    Yf = inv(apply(proc, Xf))
    M = np.linalg.lstsq(Xf, Yf, rcond=None)[0].T
    X = (rng.random((4000, 3)) * 1.2 - 0.1) * (xmax if hdr else 1.0)
    F = apply(proc, X)
    A = disp_curve_eval(curve, xmax, X @ M.T)
    ok = np.abs(np.clip(F, 0, 1) - np.clip(A, 0, 1)).max() * 255
    entry = {"name": d, "hdr": bool(hdr), "xmax": xmax, "matrix": M.tolist(), "curve": -1,
             "separable": bool(ok < 0.5), "fit_err_8bit": float(ok)}
    if entry["separable"]:
        entry["curve"] = len(curves)
        curves.append((0.0, 1.0, curve))
    print(f"écran {d}: hdr={hdr} séparable={entry['separable']} ({ok:.3f}/255)")
    entry["views"] = []
    displays.append(entry)

# --------------------------------------------------------- view transforms
grid_axis = np.linspace(0, 1, LUT_N)
r_, g_, b_ = np.meshgrid(grid_axis, grid_axis, grid_axis, indexing="ij")
GRID = np.stack([r_, g_, b_], -1).reshape(-1, 3)
luts = []            # tableaux (N,N,N,3) float16
view_transforms = {}
for vt_name in cfg.getViewTransformNames():
    vt = cfg.getViewTransform(vt_name)
    tr = vt.getTransform(ocio.VIEWTRANSFORM_DIR_FROM_REFERENCE)
    if tr is None:
        tr = vt.getTransform(ocio.VIEWTRANSFORM_DIR_TO_REFERENCE)
        tr.setDirection(ocio.TRANSFORM_DIR_INVERSE)
    proc = cfg.getProcessor(tr)
    M = np.stack([apply(proc, np.eye(3)[i][None])[0] for i in range(3)], 1)
    X = rng.random((3000, 3)) * 8 - 1
    err = np.abs(apply(proc, X) - X @ M.T).max()
    if err < 1e-5:
        view_transforms[vt_name] = {"kind": "matrix", "matrix": M.tolist(), "proc": proc}
        print(f"view transform {vt_name}: matrice")
    else:
        # LUT : ACEScct -> XYZ (encodé |v|^(1/2.4))
        cct_to_ap0 = P("ACEScct", REF)
        lin = apply(cct_to_ap0, GRID)
        out = enc24(apply(proc, lin)).reshape(LUT_N, LUT_N, LUT_N, 3)
        view_transforms[vt_name] = {"kind": "lut", "lut": len(luts), "proc": proc}
        luts.append(out.astype(np.float16))
        print(f"view transform {vt_name}: LUT 3D {LUT_N}³")

for vt_name in ACES1_VIEWS:
    vt = cfg13.getViewTransform(vt_name)
    tr = vt.getTransform(ocio.VIEWTRANSFORM_DIR_FROM_REFERENCE)
    proc = cfg13.getProcessor(tr)
    cct_to_ap0 = P("ACEScct", REF)
    lin = apply(cct_to_ap0, GRID)
    out = enc24(apply(proc, lin)).reshape(LUT_N, LUT_N, LUT_N, 3)
    view_transforms[vt_name] = {"kind": "lut", "lut": len(luts), "proc": proc, "aces1": True}
    luts.append(out.astype(np.float16))
    print(f"view transform {vt_name} (ACES 1.3) : LUT 3D {LUT_N}³")

# ------------------------------------------------------- vues par écran
full_luts = {}
for d in displays:
    for v in cfg.getViews(d["name"]):
        if v == "Raw" or cfg.getDisplayViewColorSpaceName(d["name"], v) == "Raw":
            d["views"].append({"name": v, "raw": True})
            continue
        vt = cfg.getDisplayViewTransformName(d["name"], v)
        info = view_transforms[vt]
        ventry = {"name": v, "raw": False, "vt_kind": info["kind"]}
        if info["kind"] == "matrix":
            ventry["vt_matrix"] = info["matrix"]
        else:
            ventry["lut"] = info["lut"]
        if not d["separable"]:
            # LUT 3D complète ACEScct -> code écran
            proc = cfg.getProcessor(ocio.DisplayViewTransform(src="ACEScct", display=d["name"], view=v))
            out = apply(proc, GRID).reshape(LUT_N, LUT_N, LUT_N, 3)
            ventry["vt_kind"] = "full"
            ventry["lut"] = len(luts)
            luts.append(out.astype(np.float16))
        d["views"].append(ventry)
    # ACES 1.0 : écrans SDR séparables, juste après la première view ACES 2.0
    if d["separable"] and not d["hdr"]:
        pos = 1 if d["views"] and d["views"][0]["name"].startswith("ACES") else 0
        for vt_name in ACES1_VIEWS:
            info = view_transforms[vt_name]
            d["views"].insert(pos, {"name": vt_name, "raw": False, "vt_kind": "lut", "lut": info["lut"]})
            pos += 1
        if d["name"] in DIRECT_VIEW[1]:
            d["views"].insert(pos, {"name": DIRECT_VIEW[0], "raw": False, "vt_kind": "direct"})


# ------------------------------------------------------------ simulation
def simulate(cs, d, v, code):
    if cs["raw"] or v["raw"]:
        return code
    lin = code if cs["curve"] < 0 else interp_curve(curves[cs["curve"]][2], curves[cs["curve"]][0],
                                                    curves[cs["curve"]][1], code)
    if v["vt_kind"] == "direct":
        c = curves[d["curve"]]
        return disp_curve_eval(c[2], d["xmax"], lin)
    ap0 = lin @ np.array(cs["matrix"]).T
    if v["vt_kind"] == "full":
        return tetra(luts[v["lut"]].astype(np.float64), acescct(ap0 @ AP0_TO_AP1.T))
    if v["vt_kind"] == "matrix":
        xyz = ap0 @ np.array(v["vt_matrix"]).T
    else:
        xyz = dec24(tetra(luts[v["lut"]].astype(np.float64), acescct(ap0 @ AP0_TO_AP1.T)))
    rgb = xyz @ np.array(d["matrix"]).T
    c = curves[d["curve"]]
    return disp_curve_eval(c[2], d["xmax"], rgb)


def srgb_oetf(x):
    x = np.clip(x, 0, None)
    return np.where(x <= 0.0031308, 12.92 * x, 1.055 * x ** (1 / 2.4) - 0.055)


def exact(cs, d, v, code):
    if v["name"] in ACES1_VIEWS:
        # référence : config ACES 1.3 (comme Nuke), entrée convertie en ACES2065-1 par la config actuelle
        ap0 = apply(P(cs["name"], REF), code)
        if d["name"] in cfg13.getDisplays():
            proc = cfg13.getProcessor(ocio.DisplayViewTransform(src=REF, display=d["name"], view=v["name"]))
            return apply(proc, ap0)
        xyz = apply(view_transforms[v["name"]]["proc"], ap0)
        return apply(P(XYZ, d["name"]), xyz)
    if v["vt_kind"] == "direct":
        lin = code if cs["curve"] < 0 else apply(P(cs["name"], cs["name"]), code)
        if cs["curve"] >= 0:
            # linéaire d'entrée = valeurs ACES2065-1 ramenées par la matrice inverse de l'espace
            lin = apply(P(cs["name"], REF), code) @ np.linalg.inv(np.array(cs["matrix"])).T
        return srgb_oetf(lin)
    proc = cfg.getProcessor(ocio.DisplayViewTransform(src=cs["name"], display=d["name"], view=v["name"]))
    return apply(proc, code)


tests = {
    "srgb8": rng.integers(0, 256, (6000, 3)) / 255.0,
    "hdr": np.exp(rng.uniform(np.log(1e-4), np.log(40), (6000, 3))),
    "natural": np.exp(rng.normal(np.log(0.18), 1.5, (6000, 1))) * (1 + 0.3 * rng.standard_normal((6000, 3))).clip(0.2),
}
report = []
cs_by = {c["name"]: c for c in colorspaces}
for csn, tname in (("sRGB Encoded Rec.709 (sRGB)", "srgb8"), ("ACEScg", "hdr"), ("ACEScg", "natural"),
                   ("Gamma 2.4 Encoded Rec.709", "srgb8"), ("ARRI LogC3 (EI800)", "srgb8")):
    for d in displays:
        if d["hdr"]:
            continue
        for v in d["views"]:
            if v["raw"]:
                continue
            ex = np.clip(exact(cs_by[csn], d, v, tests[tname]), 0, 1)
            ap = np.clip(simulate(cs_by[csn], d, v, tests[tname]), 0, 1)
            e = np.abs(ex - ap) * 255
            line = f"{csn[:22]:22s} {tname:7s} {d['name'][:22]:22s} {v['name'][:34]:34s} max {e.max():6.2f}  p99 {np.percentile(e, 99):5.2f}  moy {e.mean():.3f}"
            report.append(line)
            print(line)

# ---------------------------------------------- combinaisons identité (lecture directe)
identity = []
g17 = np.linspace(0, 1, 17)
r_, g_, b_ = np.meshgrid(g17, g17, g17, indexing="ij")
G17 = np.stack([r_, g_, b_], -1).reshape(-1, 3)
for cs in colorspaces:
    if cs["encoding"] not in ("sdr-video",):
        continue
    for d in displays:
        for v in d["views"]:
            if v["raw"] or v.get("vt_kind") != "matrix":
                continue
            out = exact(cs, d, v, G17)
            if np.abs(out - G17).max() < 0.25 / 255:
                identity.append([cs["name"], d["name"], v["name"]])
print(len(identity), "combinaisons identité")

# ----------------------------------------------------------------- écriture
blob = bytearray()
curve_meta = []
for lo, hi, c in curves:
    curve_meta.append({"lo": lo, "hi": hi, "offset": len(blob)})
    blob += np.asarray(c, "<f4").tobytes()
lut_meta = []
for lut in luts:
    lut_meta.append({"n": LUT_N, "offset": len(blob)})
    # ordre GPU : x = R le plus rapide -> on transpose (b, g, r)
    blob += np.ascontiguousarray(lut.transpose(2, 1, 0, 3)).astype("<f2").tobytes()
for d in displays:
    for v in d["views"]:
        v.pop("proc", None)
header = {
    "config": cfg.getName(), "curve_n": CURVE_N, "curves": curve_meta, "luts": lut_meta,
    "colorspaces": colorspaces, "displays": displays, "identity": identity,
    "default_display": cfg.getDefaultDisplay(), "default_view": cfg.getDefaultView(cfg.getDefaultDisplay()),
    "ap0_to_ap1": AP0_TO_AP1.tolist(), "report": report,
}
hj = json.dumps(header, ensure_ascii=False).encode("utf-8")
comp = zlib.compress(bytes(blob), 9)
with open(sys.argv[1] if len(sys.argv) > 1 else "ocio_bake.bin", "wb") as f:
    f.write(b"CMOCIO1\0")
    f.write(struct.pack("<III", len(hj), len(blob), len(comp)))
    f.write(hj)
    f.write(comp)
print("taille", len(hj) + len(comp), "octets (données brutes", len(blob), ")")
