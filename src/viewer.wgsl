// CheckMate: displays A / B images with sampled OCIO color conversion and comparison modes.

struct Slot {
    // color mode: 0 direct, 1 matrix + curves, 3 3D LUT (see color.rs)
    mode: u32,
    in_curve: i32,
    disp_curve: i32,
    present: u32,      // 0 = no image, 1 = image, 2 = missing frame
    in_lo: f32,
    in_hi: f32,
    disp_xmax: f32,
    alpha_varies: u32,
    m1: mat3x3<f32>,
    m_ref: mat3x3<f32>, // linear input -> config's scene_linear reference (not read: zebras use the file values)
    size: vec2<f32>,   // texture size (pixels)
    lut_n: f32,
    z_lo: f32,         // zebras: input color space range (encoded values), clipped at or below z_lo
    rect: vec4<f32>,   // place of the image in display space: origin (xy), size (zw)
    cc0: vec4<f32>,    // color correction: gain, offset, gamma, saturation
    cc1: vec4<f32>,    // contrast, tint, on (1) or off (0), zebras: clipped at or above this value
    // levels and curves on the displayed values (tone.rs); components R, G, B, composite
    tone_on: vec4<f32>, // x: levels on, y: curves on
    lv_b: vec4<f32>,    // input black
    lv_w: vec4<f32>,    // input white
    lv_g: vec4<f32>,    // midtone gamma
    lv_ob: vec4<f32>,   // output black
    lv_ow: vec4<f32>,   // output white
};

struct Params {
    slot_a: Slot,
    slot_b: Slot,
    // viewport (physical window pixels) and screen -> image transform (A's pixels)
    vp_origin: vec2<f32>,
    img_origin: vec2<f32>,  // image position in the viewport (physical pixels)
    scale: f32,             // screen pixels per image pixel
    mode: u32,              // 0 A, 1 B, 2 split, 3 difference, 4 overlay
    ov_style: u32,          // 0 colored matte, 1 matte + outline, 2 outline, 3 cutout, 4 alpha only, 5 blend
    matte_mask: u32,        // R G B A bits (0 = auto)
    matte_from_b: u32,
    nearest: u32,
    taps: u32,
    view_chan: u32,         // channels shown: R G B A bits (0 = all)
    base_size: vec2<f32>,   // size of A (coordinate reference)
    wipe_c: vec2<f32>,
    wipe_n: vec2<f32>,
    diff_gain: f32,
    opacity: f32,
    tint: vec4<f32>,
    bg: vec4<f32>,
    zebra: u32,             // 0 none; bits 0-1: 1 animated zebras, 2 solid colours; bit 2 highlights, bit 3 blacks
    time: f32,              // seconds (zebra animation)
    // curves of A then B, sampled over 0..1 (tone.rs TONE_LUT): R, G, B, composite. Here rather than in Slot,
    // which the shader copies by value
    crv: array<vec4<f32>, 256>,
};

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var tex_a: texture_2d<f32>;
@group(0) @binding(2) var tex_b: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var curves: texture_2d<f32>;
@group(0) @binding(5) var lut_a: texture_3d<f32>;
@group(0) @binding(6) var lut_b: texture_3d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    // triangle covering the whole viewport
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -3.0), vec2<f32>(-1.0, 1.0), vec2<f32>(3.0, 1.0));
    var o: VsOut;
    o.pos = vec4<f32>(p[i], 0.0, 1.0);
    return o;
}

fn curve_eval(idx: i32, lo: f32, hi: f32, x: f32) -> f32 {
    let n = f32(textureDimensions(curves).x);
    let t = (clamp(x, lo, hi) - lo) / (hi - lo) * (n - 1.0);
    let i0 = min(floor(t), n - 2.0);
    let f = t - i0;
    let a = textureLoad(curves, vec2<i32>(i32(i0), idx), 0).r;
    let b = textureLoad(curves, vec2<i32>(i32(i0) + 1, idx), 0).r;
    return mix(a, b, f);
}

fn acescct(x: f32) -> f32 {
    if (x <= 0.0078125) {
        return 10.5402377416545 * x + 0.0729055341958355;
    }
    return (log2(x) + 9.72) / 17.52;
}

fn lut_fetch(which: u32, p: vec3<i32>) -> vec3<f32> {
    if (which == 0u) {
        return textureLoad(lut_a, p, 0).rgb;
    }
    return textureLoad(lut_b, p, 0).rgb;
}

// tetrahedral interpolation (like OCIO)
fn lut_eval(which: u32, n: f32, x: vec3<f32>) -> vec3<f32> {
    let p = clamp(x, vec3<f32>(0.0), vec3<f32>(1.0)) * (n - 1.0);
    let i = min(floor(p), vec3<f32>(n - 2.0));
    let f = p - i;
    let b = vec3<i32>(i);
    let c000 = lut_fetch(which, b);
    let c111 = lut_fetch(which, b + vec3<i32>(1, 1, 1));
    var w: vec3<f32>;
    var c1: vec3<f32>;
    var c2: vec3<f32>;
    if (f.r > f.g) {
        if (f.g > f.b) {
            w = vec3<f32>(f.r, f.g, f.b); c1 = lut_fetch(which, b + vec3<i32>(1, 0, 0)); c2 = lut_fetch(which, b + vec3<i32>(1, 1, 0));
        } else if (f.r > f.b) {
            w = vec3<f32>(f.r, f.b, f.g); c1 = lut_fetch(which, b + vec3<i32>(1, 0, 0)); c2 = lut_fetch(which, b + vec3<i32>(1, 0, 1));
        } else {
            w = vec3<f32>(f.b, f.r, f.g); c1 = lut_fetch(which, b + vec3<i32>(0, 0, 1)); c2 = lut_fetch(which, b + vec3<i32>(1, 0, 1));
        }
    } else {
        if (f.b > f.g) {
            w = vec3<f32>(f.b, f.g, f.r); c1 = lut_fetch(which, b + vec3<i32>(0, 0, 1)); c2 = lut_fetch(which, b + vec3<i32>(0, 1, 1));
        } else if (f.b > f.r) {
            w = vec3<f32>(f.g, f.b, f.r); c1 = lut_fetch(which, b + vec3<i32>(0, 1, 0)); c2 = lut_fetch(which, b + vec3<i32>(0, 1, 1));
        } else {
            w = vec3<f32>(f.g, f.r, f.b); c1 = lut_fetch(which, b + vec3<i32>(0, 1, 0)); c2 = lut_fetch(which, b + vec3<i32>(1, 1, 0));
        }
    }
    return (1.0 - w.x) * c000 + (w.x - w.y) * c1 + (w.y - w.z) * c2 + w.z * c111;
}

fn disp_curve(s: Slot, v: vec3<f32>) -> vec3<f32> {
    if (s.disp_curve < 0) {
        return v;
    }
    var o: vec3<f32>;
    for (var k = 0; k < 3; k = k + 1) {
        let u = pow(clamp(abs(v[k]) / s.disp_xmax, 0.0, 1.0), 0.25);
        let c = curve_eval(s.disp_curve, 0.0, 1.0, u);
        o[k] = select(c, -c, v[k] < 0.0);
    }
    return o;
}

// infinite or NaN (exponent bits all set): tested on the bits, compilers may fold x != x away
fn non_finite(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7f800000u) == 0x7f800000u;
}

// color correction (same math as Grade::apply in color.rs) on the linear input values
fn grade(s: Slot, rgb: vec3<f32>) -> vec3<f32> {
    if (s.cc1.z < 0.5) {
        return rgb;
    }
    // infinite / NaN values (AOV backgrounds) are left as they are
    if (non_finite(rgb.r) || non_finite(rgb.g) || non_finite(rgb.b)) {
        return rgb;
    }
    let pivot = 0.18;
    var v = rgb * s.cc0.x + vec3<f32>(s.cc0.y);
    let inv_g = 1.0 / max(s.cc0.z, 0.01);
    for (var k = 0; k < 3; k = k + 1) {
        if (v[k] > 0.0) {
            v[k] = pow(pivot * pow(v[k] / pivot, s.cc1.x), inv_g);
        }
    }
    let t = s.cc1.y;
    // bounded (GRADE_LIMIT) so that the saturation never computes inf - inf
    v = clamp(v * vec3<f32>(exp2(t * 0.25), exp2(-t * 0.5), exp2(t * 0.25)), vec3<f32>(-1e18), vec3<f32>(1e18));
    let l = dot(v, vec3<f32>(0.2126, 0.7152, 0.0722));
    return vec3<f32>(l) + (v - vec3<f32>(l)) * s.cc0.w;
}

// levels of one value (same math as tone::level)
fn level(x: f32, b: f32, w: f32, g: f32, ob: f32, ow: f32) -> f32 {
    // neutral: unchanged, not clamped to 0..1
    if (b == 0.0 && w == 1.0 && g == 1.0 && ob == 0.0 && ow == 1.0) {
        return x;
    }
    let t = pow(clamp((x - b) / max(w - b, 1e-12), 0.0, 1.0), 1.0 / max(g, 0.01));
    return ob + t * (ow - ob);
}

// curve k at x (same math as Tone::curve_at): table over 0..1, parallel to the diagonal outside
fn curve_at(which: u32, x: f32, k: u32) -> f32 {
    let n = 127u;
    let o = which * 128u;
    if (x <= 0.0) {
        return x + P.crv[o][k];
    }
    if (x >= 1.0) {
        return x - 1.0 + P.crv[o + n][k];
    }
    let u = x * f32(n);
    let i = min(u32(u), n - 1u);
    let f = u - f32(i);
    return mix(P.crv[o + i][k], P.crv[o + i + 1u][k], f);
}

// levels then curves on the displayed values (tone.rs)
fn tone(s: Slot, which: u32, rgb: vec3<f32>) -> vec3<f32> {
    if ((s.tone_on.x < 0.5 && s.tone_on.y < 0.5) || non_finite(rgb.r) || non_finite(rgb.g) || non_finite(rgb.b)) {
        return rgb;
    }
    var v = rgb;
    if (s.tone_on.x > 0.5) {
        for (var k = 0u; k < 3u; k = k + 1u) {
            let x = level(v[k], s.lv_b[k], s.lv_w[k], s.lv_g[k], s.lv_ob[k], s.lv_ow[k]);
            v[k] = level(x, s.lv_b.w, s.lv_w.w, s.lv_g.w, s.lv_ob.w, s.lv_ow.w);
        }
    }
    if (s.tone_on.y > 0.5) {
        for (var k = 0u; k < 3u; k = k + 1u) {
            v[k] = curve_at(which, curve_at(which, v[k], k), 3u);
        }
    }
    return v;
}

fn convert(s: Slot, which: u32, rgb: vec3<f32>) -> vec3<f32> {
    return tone(s, which, convert_view(s, which, rgb));
}

// input conversion, color correction and view
fn convert_view(s: Slot, which: u32, rgb: vec3<f32>) -> vec3<f32> {
    if (s.mode == 0u) {
        return grade(s, rgb);
    }
    var lin = rgb;
    if (s.in_curve >= 0) {
        lin = vec3<f32>(curve_eval(s.in_curve, s.in_lo, s.in_hi, rgb.r),
                        curve_eval(s.in_curve, s.in_lo, s.in_hi, rgb.g),
                        curve_eval(s.in_curve, s.in_lo, s.in_hi, rgb.b));
    }
    lin = grade(s, lin);
    if (s.mode == 1u) {
        return disp_curve(s, s.m1 * lin);
    }
    let r = s.m1 * lin;
    return lut_eval(which, s.lut_n, vec3<f32>(acescct(r.r), acescct(r.g), acescct(r.b)));
}

// displayed pixel (0..1) of a slot in A's coordinates
fn slot_color(which: u32, p: vec2<f32>) -> vec4<f32> {
    var s: Slot;
    if (which == 0u) { s = P.slot_a; } else { s = P.slot_b; }
    if (s.present == 2u) {
        return vec4<f32>(60.0 / 255.0, 0.0, 0.0, 1.0);
    }
    if (s.present == 0u) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let uv = (p - s.rect.xy) / s.rect.zw;
    if (uv.x < 0.0 || uv.y < 0.0 || uv.x >= 1.0 || uv.y >= 1.0) {
        // around a shot moved or scaled in Assemble: nothing there, so the checkerboard shows
        if (P.view_chan == 16u && P.mode == 0u) { return view_channels(vec4<f32>(0.0)); }
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    var raw: vec4<f32>;
    if (P.nearest == 1u) {
        let ip = vec2<i32>(min(floor(uv * s.size), s.size - 1.0));
        if (which == 0u) { raw = textureLoad(tex_a, ip, 0); } else { raw = textureLoad(tex_b, ip, 0); }
    } else {
        if (which == 0u) { raw = textureSampleLevel(tex_a, samp, uv, 0.0); } else { raw = textureSampleLevel(tex_b, samp, uv, 0.0); }
    }
    let c = clamp(convert(s, which, raw.rgb), vec3<f32>(0.0), vec3<f32>(1.0));
    // zebras: a component on a bound of the input color space (the file's values, before any conversion)
    let eps = 1e-5;
    let high = any(raw.rgb >= vec3<f32>(s.cc1.w - eps)) || any(raw.rgb != raw.rgb);
    let low = any(raw.rgb <= vec3<f32>(s.z_lo + eps));
    return zebra(high, low, view_channels(vec4<f32>(c, clamp(raw.a, 0.0, 1.0))));
}

// Zebras on clipped values: highlights (a component at the top of the input color space) and blacks
// (a component at its bottom), both at once.
fn zebra(high_in: bool, low_in: bool, c: vec4<f32>) -> vec4<f32> {
    if (P.zebra == 0u || P.mode == 3u) {
        return c;
    }
    let high = high_in && (P.zebra & 4u) != 0u;
    let low = low_in && (P.zebra & 8u) != 0u;
    if (!high && !low) {
        return c;
    }
    if ((P.zebra & 3u) == 2u) {
        // solid: fuchsia highlights, cyan shadows
        return select(vec4<f32>(0.0, 0.85, 1.0, c.a), vec4<f32>(1.0, 0.0, 1.0, c.a), high);
    }
    // scrolling 6-screen-px diagonal stripes: black / white on highlights, black / cyan the other way on shadows
    if (high) {
        let k = fract((g_screen.x + g_screen.y + P.time * 24.0) / 12.0);
        return vec4<f32>(vec3<f32>(select(0.0, 1.0, k < 0.5)), c.a);
    }
    let k = fract((g_screen.x - g_screen.y + P.time * 24.0) / 12.0);
    return vec4<f32>(select(vec3<f32>(0.0), vec3<f32>(0.0, 0.85, 1.0), k < 0.5), c.a);
}

// R G B A buttons: a single channel ticked = that channel in greyscale; several = the others at zero
var<private> g_screen: vec2<f32>;

fn view_channels(c: vec4<f32>) -> vec4<f32> {
    let m = P.view_chan;
    if (m == 16u) {
        // Photoshop-style checkerboard (8-screen-px squares) under the image (premultiplied colors)
        let q = vec2<i32>(floor(g_screen / 8.0));
        let k = select(1.0, 0.8, ((q.x + q.y) & 1) == 1);
        return vec4<f32>(c.rgb + (1.0 - c.a) * vec3<f32>(k), 1.0);
    }
    if (m == 0u || m == 7u || m == 15u) { return c; }
    let rgb = m & 7u;
    if (rgb == 0u) { return vec4<f32>(vec3<f32>(c.a), c.a); }        // A alone
    if (rgb == 1u) { return vec4<f32>(vec3<f32>(c.r), c.a); }
    if (rgb == 2u) { return vec4<f32>(vec3<f32>(c.g), c.a); }
    if (rgb == 4u) { return vec4<f32>(vec3<f32>(c.b), c.a); }
    let k = vec3<f32>(f32(rgb & 1u), f32((rgb >> 1u) & 1u), f32((rgb >> 2u) & 1u));
    return vec4<f32>(c.rgb * k, c.a);
}

fn matte_value(c: vec4<f32>, varies: u32) -> f32 {
    let m = P.matte_mask;
    if (m == 0u) {
        if (varies == 1u) { return c.a; }
        return c.r;
    }
    var v = 0.0;
    if ((m & 1u) != 0u) { v = max(v, c.r); }
    if ((m & 2u) != 0u) { v = max(v, c.g); }
    if ((m & 4u) != 0u) { v = max(v, c.b); }
    if ((m & 8u) != 0u) { v = max(v, c.a); }
    return v;
}

// raw value (no color conversion) of the slot carrying the matte: the roto is data
fn matte_at(p: vec2<f32>) -> f32 {
    var s: Slot;
    if (P.matte_from_b == 1u) { s = P.slot_b; } else { s = P.slot_a; }
    if (s.present != 1u) { return 0.0; }
    let uv = (p - s.rect.xy) / s.rect.zw;
    if (uv.x < 0.0 || uv.y < 0.0 || uv.x >= 1.0 || uv.y >= 1.0) { return 0.0; }
    let ip = vec2<i32>(min(floor(uv * s.size), s.size - 1.0));
    var raw: vec4<f32>;
    if (P.matte_from_b == 1u) { raw = textureLoad(tex_b, ip, 0); } else { raw = textureLoad(tex_a, ip, 0); }
    return matte_value(clamp(raw, vec4<f32>(0.0), vec4<f32>(1.0)), s.alpha_varies);
}

fn hard(p: vec2<f32>) -> bool {
    return matte_at(p) > 0.5;
}

// 2 px outline: inner edge of the matte, thickened by one pixel to the right and down
fn is_edge(p: vec2<f32>) -> bool {
    let q = floor(p) + vec2<f32>(0.5);
    for (var dy = 0; dy < 2; dy = dy + 1) {
        for (var dx = 0; dx < 2; dx = dx + 1) {
            let c = q - vec2<f32>(f32(dx), f32(dy));
            if (hard(c)) {
                let inner = hard(c + vec2<f32>(1.0, 0.0)) && hard(c - vec2<f32>(1.0, 0.0)) &&
                            hard(c + vec2<f32>(0.0, 1.0)) && hard(c - vec2<f32>(0.0, 1.0));
                if (!inner) { return true; }
            }
        }
    }
    return false;
}

fn shade(p: vec2<f32>) -> vec3<f32> {
    let mode = P.mode;
    if (mode == 0u) {
        return slot_color(0u, p).rgb;
    }
    if (mode == 1u) {
        return slot_color(1u, p).rgb;
    }
    if (mode == 2u) {
        let side = dot(p - P.wipe_c, P.wipe_n);
        if (side > 0.0) { return slot_color(0u, p).rgb; }
        return slot_color(1u, p).rgb;
    }
    if (mode == 3u) {
        let a = slot_color(0u, p).rgb;
        let b = slot_color(1u, p).rgb;
        return clamp(abs(a - b) * P.diff_gain, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    // overlay
    let st = P.ov_style;
    if (st == 5u) {
        let a = slot_color(0u, p).rgb;
        let b = slot_color(1u, p).rgb;
        return mix(b, a, P.opacity);
    }
    var mw = 0u;
    var pw = 1u;
    if (P.matte_from_b == 1u) { mw = 1u; pw = 0u; }
    let m = matte_at(p);
    if (st == 4u) {
        return vec3<f32>(m);
    }
    let plate = slot_color(pw, p).rgb;
    if (st == 3u) {
        let cell = (i32(floor(p.x / 16.0)) + i32(floor(p.y / 16.0))) % 2;
        let chk = select(60.0 / 255.0, 90.0 / 255.0, cell == 0);
        return plate * m + vec3<f32>(chk) * (1.0 - m);
    }
    var out = plate;
    if (st == 0u || st == 1u) {
        let a = P.opacity * m;
        out = plate * (1.0 - a) + P.tint.rgb * a;
    }
    if (st == 1u || st == 2u) {
        if (is_edge(p)) {
            if (st == 1u) { out = vec3<f32>(1.0, 1.0, 0.0); } else { out = P.tint.rgb; }
        }
    }
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let local = in.pos.xy - P.vp_origin;
    g_screen = local;
    let p0 = (local - P.img_origin) / P.scale;      // image coordinates (A's pixels) of the screen pixel's corner
    let foot = 1.0 / P.scale;                         // size of a screen pixel in image pixels
    // outside the image: background
    let pc = (local + vec2<f32>(0.5) - P.img_origin) / P.scale;
    if (pc.x < 0.0 || pc.y < 0.0 || pc.x >= P.base_size.x || pc.y >= P.base_size.y) {
        return P.bg;
    }
    let n = P.taps;
    if (n <= 1u) {
        return vec4<f32>(shade(pc), 1.0);
    }
    // minification: average of n×n samples in the screen pixel's footprint
    var acc = vec3<f32>(0.0);
    for (var j = 0u; j < n; j = j + 1u) {
        for (var i = 0u; i < n; i = i + 1u) {
            let o = (vec2<f32>(f32(i), f32(j)) + vec2<f32>(0.5)) / f32(n);
            acc = acc + shade(p0 + o * foot);
        }
    }
    return vec4<f32>(acc / f32(n * n), 1.0);
}
