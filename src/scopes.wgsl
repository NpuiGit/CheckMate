// CheckMate scopes on the GPU. Appended to viewer.wgsl, whose colour functions (convert) it reuses:
// group 0 is the viewer's layout, with the analysed image as tex_a and its slot as P.slot_a.
//
// 1. cs_accum: each sample of the grid (n.x × n.y points spread over the image, like the CPU version)
//    is converted to its displayed value and counted in the waveform, vectorscope and histogram bins.
// 2. cs_hist_norm, then one pass per scope image (cs_wave, cs_parade, cs_vector, cs_hist_draw) turn the
//    counts into an 8-bit premultiplied image that egui draws as a texture.
// The maths are those of scopes.rs (CPU fallback): keep both in step.

struct ScopeParams {
    src: vec2<f32>,  // image size (pixels)
    n: vec2<u32>,    // sample grid (columns, rows)
    wide: u32,       // 1: BT.2020 Y'CbCr in the vectorscope (Rec.2020 / Rec.2100 display)
};

const WF_W: u32 = 512u;       // waveform columns (texture width; n.x ≤ WF_W)
const WF_LEVELS: u32 = 512u;  // waveform levels
const VEC_N: u32 = 256u;      // vectorscope bins per side
const HIST_N: u32 = 256u;     // histogram bins
const COL_SCALE: f32 = 4096.0; // fixed point of the colour sums of the vectorscope

@group(1) @binding(0) var<uniform> S: ScopeParams;
// counts [channel][level][column]
@group(1) @binding(1) var<storage, read_write> wf: array<atomic<u32>>;
// [bin] count, then sums of R, G, B (fixed point)
@group(1) @binding(2) var<storage, read_write> vc: array<atomic<u32>>;
// counts [channel][level], then the samples above and below the display range
@group(1) @binding(3) var<storage, read_write> hist: array<atomic<u32>>;
// normalised histogram [channel][level]
@group(1) @binding(4) var<storage, read_write> hnorm: array<f32>;
@group(2) @binding(0) var out_tex: texture_storage_2d<rgba8unorm, write>;

fn is_finite(x: f32) -> bool {
    return (bitcast<u32>(x) & 0x7f800000u) != 0x7f800000u;
}

fn lvl(v: f32, n: u32) -> u32 {
    return min(u32(max(floor(v * f32(n - 1u) + 0.5), 0.0)), n - 1u);
}

// Cb, Cr in -0.5..0.5: Rec.709 coefficients, or BT.2020 ones
fn cbcr(p: vec3<f32>) -> vec2<f32> {
    var kr = 0.2126;
    var kb = 0.0722;
    if (S.wide == 1u) {
        kr = 0.2627;
        kb = 0.0593;
    }
    let y = kr * p.r + (1.0 - kr - kb) * p.g + kb * p.b;
    return vec2<f32>((p.b - y) / (2.0 * (1.0 - kb)), (p.r - y) / (2.0 * (1.0 - kr)));
}

@compute @workgroup_size(16, 16)
fn cs_accum(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= S.n.x || id.y >= S.n.y) {
        return;
    }
    let size = vec2<u32>(S.src);
    let sx = min(u32((f32(id.x) + 0.5) * S.src.x / f32(S.n.x)), size.x - 1u);
    let sy = min(u32((f32(id.y) + 0.5) * S.src.y / f32(S.n.y)), size.y - 1u);
    let raw = textureLoad(tex_a, vec2<i32>(i32(sx), i32(sy)), 0).rgb;
    let v = convert(P.slot_a, 0u, raw);
    // out of the display range (HDR overs, negative wide gamut values): counted, then clipped
    if (any(v > vec3<f32>(1.001))) {
        atomicAdd(&hist[3u * HIST_N], 1u);
    }
    if (any(v < vec3<f32>(-0.001))) {
        atomicAdd(&hist[3u * HIST_N + 1u], 1u);
    }
    var d = vec3<f32>(0.0);
    for (var k = 0; k < 3; k = k + 1) {
        if (is_finite(v[k])) { d[k] = clamp(v[k], 0.0, 1.0); }
    }
    for (var k = 0u; k < 3u; k = k + 1u) {
        let row = WF_LEVELS - 1u - lvl(d[k], WF_LEVELS);
        atomicAdd(&wf[(k * WF_LEVELS + row) * WF_W + id.x], 1u);
        atomicAdd(&hist[k * HIST_N + lvl(d[k], HIST_N)], 1u);
    }
    let c = cbcr(d);
    let bx = lvl(c.x + 0.5, VEC_N);
    let by = lvl(0.5 - c.y, VEC_N);
    let b = (by * VEC_N + bx) * 4u;
    atomicAdd(&vc[b], 1u);
    for (var k = 0u; k < 3u; k = k + 1u) {
        atomicAdd(&vc[b + 1u + k], u32(d[k] * COL_SCALE + 0.5));
    }
}

var<workgroup> h_raw: array<f32, 256>;
var<workgroup> h_smooth: array<f32, 256>;
var<workgroup> h_top: f32;

// one workgroup per channel: [1 2 1] smoothing, then normalised on the 99th percentile of the bins
@compute @workgroup_size(256)
fn cs_hist_norm(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) i: u32) {
    let k = wg.x;
    h_raw[i] = f32(atomicLoad(&hist[k * HIST_N + i]));
    workgroupBarrier();
    let v = (h_raw[max(i, 1u) - 1u] + 2.0 * h_raw[i] + h_raw[min(i + 1u, HIST_N - 1u)]) / 4.0;
    h_smooth[i] = v;
    workgroupBarrier();
    // rank of this bin in ascending order (ties by index): the bin of rank 99 % gives the top
    var rank = 0u;
    for (var j = 0u; j < HIST_N; j = j + 1u) {
        let o = h_smooth[j];
        if (o < v || (o == v && j < i)) { rank = rank + 1u; }
    }
    if (rank == (HIST_N * 99u) / 100u) {
        h_top = max(v, 1.0);
    }
    workgroupBarrier();
    hnorm[k * HIST_N + i] = min(v / h_top, 1.0);
}

// count of one channel at a level, in a waveform column (parade: three columns of one channel)
fn wf_count(k: u32, row: u32, col: u32, parade: bool) -> f32 {
    if (!parade) {
        return f32(atomicLoad(&wf[(k * WF_LEVELS + row) * WF_W + col]));
    }
    let w = i32(S.n.x);
    let x0 = 3 * i32(col) - i32(k) * w;
    var c = 0u;
    for (var x = x0; x < x0 + 3; x = x + 1) {
        if (x >= 0 && x < w) {
            c = c + atomicLoad(&wf[(k * WF_LEVELS + row) * WF_W + u32(x)]);
        }
    }
    return f32(c);
}

// [1 2 1] / 4 vertical blur, edges clamped
fn wf_blur1(k: u32, row: u32, col: u32, parade: bool) -> f32 {
    let up = max(row, 1u) - 1u;
    let dn = min(row + 1u, WF_LEVELS - 1u);
    return (wf_count(k, up, col, parade) + 2.0 * wf_count(k, row, col, parade) + wf_count(k, dn, col, parade)) / 4.0;
}

// the blur applied twice (an 8-bit image has only 256 values: without it, every other row is empty)
fn wf_blur2(k: u32, row: u32, col: u32, parade: bool) -> f32 {
    let up = max(row, 1u) - 1u;
    let dn = min(row + 1u, WF_LEVELS - 1u);
    return (wf_blur1(k, up, col, parade) + 2.0 * wf_blur1(k, row, col, parade) + wf_blur1(k, dn, col, parade)) / 4.0;
}

// colour of each component (additive)
fn tint(ch: u32) -> vec3<f32> {
    if (ch == 0u) { return vec3<f32>(1.0, 0.18, 0.15); }
    if (ch == 1u) { return vec3<f32>(0.15, 1.0, 0.2); }
    return vec3<f32>(0.2, 0.35, 1.0);
}

fn wave(id: vec2<u32>, parade: bool) {
    if (id.x >= WF_W || id.y >= WF_LEVELS) {
        return;
    }
    if (id.x >= S.n.x) {
        textureStore(out_tex, vec2<i32>(id), vec4<f32>(0.0));
        return;
    }
    var per_col = f32(S.n.y);
    if (parade) { per_col = per_col * 3.0; }
    let kk = 1.0 / max(0.04 * per_col, 1.0);
    var rgb = vec3<f32>(0.0);
    if (parade) {
        let ch = id.x * 3u / S.n.x;
        let c = wf_blur2(ch, id.y, id.x, true);
        let v = pow(1.0 - exp(-c * kk * 1.6), 0.8);
        // whitened core when the trace is dense, like in Resolve
        rgb = v * (tint(ch) + (vec3<f32>(1.0) - tint(ch)) * v * v * 0.6);
    } else {
        for (var ch = 0u; ch < 3u; ch = ch + 1u) {
            let c = wf_blur2(ch, id.y, id.x, false);
            rgb = rgb + pow(1.0 - exp(-c * kk * 1.6), 0.8) * tint(ch);
        }
    }
    rgb = min(rgb, vec3<f32>(1.0));
    // premultiplied: the colour at full strength, times its alpha
    textureStore(out_tex, vec2<i32>(id), vec4<f32>(rgb, max(rgb.r, max(rgb.g, rgb.b))));
}

@compute @workgroup_size(16, 16)
fn cs_wave(@builtin(global_invocation_id) id: vec3<u32>) {
    wave(id.xy, false);
}

@compute @workgroup_size(16, 16)
fn cs_parade(@builtin(global_invocation_id) id: vec3<u32>) {
    wave(id.xy, true);
}

// each point spreads over 5×5 bins (visible even when the vectorscope is shown small), white tinted by
// the points' average colour, brightness on a log scale of the count
@compute @workgroup_size(16, 16)
fn cs_vector(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= VEC_N || id.y >= VEC_N) {
        return;
    }
    var c = 0u;
    var col = vec3<f32>(0.0);
    for (var dy = -2; dy <= 2; dy = dy + 1) {
        for (var dx = -2; dx <= 2; dx = dx + 1) {
            let x = i32(id.x) + dx;
            let y = i32(id.y) + dy;
            if (x < 0 || y < 0 || x >= i32(VEC_N) || y >= i32(VEC_N)) { continue; }
            let b = (u32(y) * VEC_N + u32(x)) * 4u;
            c = c + atomicLoad(&vc[b]);
            col = col + vec3<f32>(f32(atomicLoad(&vc[b + 1u])), f32(atomicLoad(&vc[b + 2u])), f32(atomicLoad(&vc[b + 3u])));
        }
    }
    if (c == 0u) {
        textureStore(out_tex, vec2<i32>(id.xy), vec4<f32>(0.0));
        return;
    }
    let norm = max(log(1.0 + f32(S.n.x * S.n.y) / 400.0), 1.0);
    let d = min(log(1.0 + f32(c)) / norm, 1.0);
    let m = col / (f32(c) * COL_SCALE);
    let a = sqrt(d);
    textureStore(out_tex, vec2<i32>(id.xy), vec4<f32>((vec3<f32>(0.55) + 0.45 * m) * d * a, a));
}

const HIST_TEX_W: u32 = 512u;
const HIST_BAND: u32 = 128u;  // rows per channel (texture height: 3 bands)
fn hist_col(k: u32) -> vec3<f32> {
    if (k == 0u) { return vec3<f32>(200.0, 70.0, 70.0) / 255.0; }
    if (k == 1u) { return vec3<f32>(70.0, 190.0, 70.0) / 255.0; }
    return vec3<f32>(70.0, 110.0, 220.0) / 255.0;
}

// histogram value at a bin position (linear between bins, like the drawn line)
fn hist_at(k: u32, t: f32) -> f32 {
    let tc = clamp(t, 0.0, f32(HIST_N - 1u));
    let i0 = u32(floor(tc));
    let i1 = min(i0 + 1u, HIST_N - 1u);
    return mix(hnorm[k * HIST_N + i0], hnorm[k * HIST_N + i1], tc - f32(i0));
}

// three bands (R, G, B): columns filled at 45 %, outline at full strength
@compute @workgroup_size(16, 16)
fn cs_hist_draw(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= HIST_TEX_W || id.y >= 3u * HIST_BAND) {
        return;
    }
    let k = id.y / HIST_BAND;
    let base = f32(HIST_BAND) - 2.0;
    let hh = f32(HIST_BAND) - 6.0;
    // height of the pixel centre above the band's base line
    let h = base - (f32(id.y % HIST_BAND) + 0.5);
    let px = f32(HIST_N - 1u) / f32(HIST_TEX_W - 1u);  // bins per texture pixel
    let t = f32(id.x) * px;
    let a = hist_at(k, t - 0.5 * px) * hh;
    let b = hist_at(k, t + 0.5 * px) * hh;
    var out = vec4<f32>(0.0);
    let fill = hnorm[k * HIST_N + u32(floor(t + 0.5))] * hh;
    if (h >= 0.0 && h <= fill) {
        out = vec4<f32>(hist_col(k) * 0.45, 0.45);
    }
    if (h >= min(a, b) - 0.8 && h <= max(a, b) + 0.8) {
        out = vec4<f32>(hist_col(k), 1.0);
    }
    textureStore(out_tex, vec2<i32>(id.xy), out);
}
