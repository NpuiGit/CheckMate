//! Cryptomatte (public spec, Psyop): ID mattes stored in EXR layers `<name>00`, `<name>01`…, each RGBA holding
//! two (ID, coverage) pairs sorted by rank. Here, the false-color ID view: one stable color per ID, mixed by
//! coverage, already in display space (the frame is `baked`: no color conversion, no filtering of IDs).

use crate::readers::{check_size, Frame, Pixels, ReadResult};
use rayon::prelude::*;
use rusty_exr::{ChannelSink, Decoder, Header, Threads};
use std::collections::HashMap;
use std::path::Path;

/// Setting: also list the raw layers making up a Cryptomatte in the AOV menu (default: hidden).
pub const SHOW_RAW_KEY: &str = "crypto/show_raw";

/// Prefix of the AOV identifier of a Cryptomatte view: `#Crypto:<name>` (e.g. `#Crypto:CryptoObject`).
pub const PREFIX: &str = "#Crypto:";

/// AOV identifier of a Cryptomatte layer name.
pub fn layer_id(name: &str) -> String {
    format!("{PREFIX}{name}")
}

/// Layer name of a Cryptomatte AOV identifier (None: not a Cryptomatte view).
pub fn layer_name(layer: &str) -> Option<&str> {
    layer.strip_prefix(PREFIX)
}

/// A Cryptomatte layer of an EXR: its name and its manifest (ID bits → object / material name).
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub name: String,
    pub names: HashMap<u32, String>,
}

impl Info {
    /// AOV identifier of the layer's view.
    pub fn layer(&self) -> String {
        layer_id(&self.name)
    }
}

/// Cryptomatte layers of an EXR (`CryptoObject`, `CryptoMaterial`, `CryptoAsset`…), in header order: those
/// declared in the metadata (`cryptomatte/<key>/name`) whose rank 0 channels exist. The manifest comes from
/// `cryptomatte/<key>/manifest`, or from the sidecar JSON `cryptomatte/<key>/manif_file`, relative to `dir`.
pub fn infos(headers: &[Header], dir: Option<&Path>) -> Vec<Info> {
    let mut out: Vec<Info> = vec![];
    for h in headers {
        let text = |k: &str| h.get(k).and_then(|v| v.as_text()).map(|s| s.trim_end_matches('\0').to_string());
        for a in &h.attributes {
            let Some(key) = a.name.strip_prefix("cryptomatte/").and_then(|k| k.strip_suffix("/name")) else {
                continue;
            };
            let Some(name) = a.value.as_text().map(|s| s.trim_end_matches('\0').to_string()) else { continue };
            if name.is_empty() || out.iter().any(|i| i.name == name) || ranks(headers, &name).is_empty() {
                continue;
            }
            let json = text(&format!("cryptomatte/{key}/manifest")).or_else(|| {
                let f = text(&format!("cryptomatte/{key}/manif_file")).filter(|f| !f.is_empty())?;
                std::fs::read_to_string(dir?.join(f)).ok()
            });
            let names = json.map(|j| parse_manifest(&j)).unwrap_or_default();
            out.push(Info { name, names });
        }
    }
    out
}

/// Names of the Cryptomatte layers of an EXR (like `infos`, without reading the manifests).
pub fn names(headers: &[Header]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for h in headers {
        for a in &h.attributes {
            if !a.name.starts_with("cryptomatte/") || !a.name.ends_with("/name") {
                continue;
            }
            let Some(name) = a.value.as_text().map(|s| s.trim_end_matches('\0').to_string()) else { continue };
            if !name.is_empty() && !out.contains(&name) && !ranks(headers, &name).is_empty() {
                out.push(name);
            }
        }
    }
    out
}

/// Manifest `{"name": "3f84f1d2", …}`: ID bits (hexadecimal) → name. Unreadable entries are skipped.
pub fn parse_manifest(json: &str) -> HashMap<u32, String> {
    let Ok(serde_json::Value::Object(m)) = serde_json::from_str::<serde_json::Value>(json) else {
        return HashMap::new();
    };
    m.into_iter().filter_map(|(name, v)| Some((u32::from_str_radix(v.as_str()?.trim(), 16).ok()?, name))).collect()
}

/// Raw layer making up a Cryptomatte (`CryptoObject`, `CryptoObject00`, `CryptoObject01`…; multipart:
/// `<part>/CryptoObject00`, or a part named so), hidden from the AOV menu in favour of the computed view.
pub fn is_raw_layer(layer: &str, names: &[&str]) -> bool {
    let last = layer.rsplit('/').next().unwrap_or(layer);
    names.iter().any(|n| {
        last.strip_prefix(n).is_some_and(|r| r.is_empty() || (r.len() == 2 && r.bytes().all(|b| b.is_ascii_digit())))
    })
}

/// Channel of a Cryptomatte pair: (part, channel index in that part).
type Chan = (usize, usize);

/// Channel `comp` of the layer `layer` in a part: `<layer>.<comp>`, or the bare `<comp>` of a part named `<layer>`
/// (multipart files written one part per layer, e.g. V-Ray: part `CryptoObject00`, channels `R`, `G`, `B`, `A`).
fn find_chan(h: &Header, layer: &str, comp: [&str; 2]) -> Option<usize> {
    let own = h.get("name").and_then(|v| v.as_text()).is_some_and(|n| n.trim_end_matches('\0') == layer);
    h.channels().iter().position(|c| {
        let k = match c.name.strip_prefix(layer).and_then(|r| r.strip_prefix('.')) {
            Some(k) => k,
            None if own => c.name.as_str(),
            None => return false,
        };
        comp.contains(&k)
    })
}

/// (ID, coverage) channel pairs of a layer, by rank: `<name>00.R/G`, `<name>00.B/A`, `<name>01.R/G`…, searched in
/// every part (each rank may be in its own part). Components may be spelt R/G/B/A or red/green/blue/alpha.
fn ranks(headers: &[Header], name: &str) -> Vec<(Chan, Chan)> {
    let find = |layer: &str, comp: [&str; 2]| {
        headers.iter().enumerate().find_map(|(p, h)| find_chan(h, layer, comp).map(|c| (p, c)))
    };
    let mut out = vec![];
    for n in 0..100 {
        let layer = format!("{name}{n:02}");
        let r = find(&layer, ["R", "red"]);
        let g = find(&layer, ["G", "green"]);
        match (r, g) {
            (Some(r), Some(g)) => out.push((r, g)),
            _ => break,
        }
        if let (Some(b), Some(a)) = (find(&layer, ["B", "blue"]), find(&layer, ["A", "alpha"])) {
            out.push((b, a));
        }
    }
    out
}

/// Stable false color of an ID (display-referred, 0..1); the background (ID 0) is black.
pub fn id_color(id: f32) -> [f32; 3] {
    let bits = id.to_bits();
    if bits & 0x7FFF_FFFF == 0 {
        return [0.0; 3];
    }
    // integer mix (lowbias32) so that close IDs get unrelated colors
    let mut x = bits;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    let hue = (x & 0xFFFF) as f32 / 65536.0;
    let sat = 0.5 + ((x >> 16) & 0xFF) as f32 / 255.0 * 0.4;
    let val = 0.7 + (x >> 24) as f32 / 255.0 * 0.3;
    hsv(hue, sat, val)
}

fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h6 = h * 6.0;
    let i = h6.floor();
    let f = h6 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i as i32 % 6 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

pub(crate) fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Decoded ID / coverage planes of a layer, placed in the display window.
struct Planes {
    /// display window size
    w: usize,
    h: usize,
    /// data window: offset in the display window, size
    ox: i64,
    oy: i64,
    dw: usize,
    dh: usize,
    /// (IDs, coverages) by rank, data window size
    pairs: Vec<(Vec<f32>, Vec<f32>)>,
    headers: Vec<Header>,
}

impl Planes {
    /// Index in the planes of display pixel (x, y), None outside the data window.
    #[inline]
    fn index(&self, x: usize, y: usize) -> Option<usize> {
        let (px, py) = (x as i64 - self.ox, y as i64 - self.oy);
        (px >= 0 && py >= 0 && (px as usize) < self.dw && (py as usize) < self.dh)
            .then(|| py as usize * self.dw + px as usize)
    }
}

/// Reads all the ranks of the layer `name` as 32-bit floats (never f16, never color-converted), from as many parts
/// as they are spread over; those parts must share the data window of the first one.
fn read_planes(bytes: &[u8], name: &str, threads: bool) -> ReadResult<Planes> {
    let err = |e: rusty_exr::Error| crate::tf!("EXR illisible : {e}", "unreadable EXR: {e}");
    let dec = Decoder::new(bytes).map_err(err)?.threads(if threads { Threads::Auto } else { Threads::Single });
    let headers: Vec<Header> = (0..dec.part_count()).filter_map(|i| dec.header(i).cloned()).collect();
    let pairs = ranks(&headers, name);
    let Some(&((part, _), _)) = pairs.first() else {
        return Err(crate::tf!("calque Cryptomatte « {name} » absent", "Cryptomatte layer “{name}” missing"));
    };
    let h = &headers[part];
    let dw = h.data_window().ok_or(crate::i18n::tr("EXR sans dataWindow"))?;
    let sw = h.display_window().unwrap_or(dw);
    let (dww, dwh) = (dw.x_max as i64 - dw.x_min as i64 + 1, dw.y_max as i64 - dw.y_min as i64 + 1);
    let (w, hh) = (sw.x_max as i64 - sw.x_min as i64 + 1, sw.y_max as i64 - sw.y_min as i64 + 1);
    check_size(dww, dwh)?;
    check_size(w, hh)?;
    let full = (dww.max(0) as usize, dwh.max(0) as usize);
    let n = full.0 * full.1;
    // per part read: its planes, one per channel (empty: not needed)
    let mut planes: Vec<Vec<Vec<f32>>> = headers.iter().map(|_| vec![]).collect();
    for &((pi, ci), (pc, cc)) in &pairs {
        for (p, c) in [(pi, ci), (pc, cc)] {
            if planes[p].is_empty() {
                planes[p] = headers[p].channels().iter().map(|_| vec![]).collect();
            }
            planes[p][c] = vec![0.0; n];
        }
    }
    for (p, chans) in planes.iter_mut().enumerate() {
        if chans.is_empty() {
            continue;
        }
        if headers[p].data_window() != Some(dw) {
            return Err(crate::i18n::tr("Cryptomatte : parties de tailles différentes non gérées").into());
        }
        // IDs are a per-pixel bit pattern: a subsampled plane can't be one
        let sizes = dec.plane_sizes(p, 0, 0).map_err(err)?;
        if chans.iter().zip(&sizes).any(|(c, s)| !c.is_empty() && *s != full) {
            return Err(crate::i18n::tr("Cryptomatte sous-échantillonné non géré").into());
        }
        let mut sinks: Vec<ChannelSink> =
            chans.iter_mut().map(|c| if c.is_empty() { ChannelSink::skip() } else { ChannelSink::f32(c) }).collect();
        dec.decode_part_into(p, &mut sinks).map_err(err)?;
    }
    let mut take = |(p, c): Chan| std::mem::take(&mut planes[p][c]);
    let pairs = pairs.iter().map(|&(i, c)| (take(i), take(c))).collect();
    Ok(Planes {
        w: w.max(1) as usize,
        h: hh.max(1) as usize,
        ox: dw.x_min as i64 - sw.x_min as i64,
        oy: dw.y_min as i64 - sw.y_min as i64,
        dw: full.0,
        dh: full.1,
        pairs,
        headers,
    })
}

/// How a selection of IDs is shown in the Cryptomatte view.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LookMode {
    /// selected IDs in their colors, the others dimmed
    #[default]
    Highlight,
    /// selected IDs only, the rest black and transparent
    Isolate,
    /// matte of the selection: white, alpha = coverage (usable as a roto matte in overlay compare)
    Matte,
}

impl LookMode {
    pub const ALL: [LookMode; 3] = [LookMode::Highlight, LookMode::Isolate, LookMode::Matte];
    /// French UI label (translated through `tr`).
    pub fn label(self) -> &'static str {
        match self {
            LookMode::Highlight => "Surligner",
            LookMode::Isolate => "Isoler",
            LookMode::Matte => "Matte",
        }
    }
}

/// Selection of a Cryptomatte layer, shown in its view or on another layer of the same file (the beauty):
/// decoded into the frame, so it goes with the cache, A / B and exports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub mode: LookMode,
    /// Cryptomatte layer the IDs come from (`CryptoObject`…)
    pub layer: String,
    /// selected IDs (float bits), sorted
    pub ids: Vec<u32>,
}

impl Look {
    pub fn new(mode: LookMode, layer: &str, ids: impl IntoIterator<Item = u32>) -> Look {
        let mut ids: Vec<u32> = ids.into_iter().collect();
        ids.sort_unstable();
        ids.dedup();
        Look { mode, layer: layer.to_string(), ids }
    }

    /// Stable key of the look (part of the cache key).
    pub fn key(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (self.mode as u64 + 1);
        for b in self.layer.bytes() {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
        for id in &self.ids {
            h = (h ^ *id as u64).wrapping_mul(0x0100_0000_01b3);
        }
        h.rotate_left(29)
    }

    #[inline]
    fn has(&self, bits: u32) -> bool {
        self.ids.binary_search(&bits).is_ok()
    }
}

/// Weight of the colors of unselected IDs in highlight mode.
const DIM: f32 = 0.18;

/// Decodes the false-color view of the Cryptomatte layer `name`: 8-bit RGBA at the display window size,
/// colors mixed linearly by coverage, alpha = total coverage. With a `look`, the selection is shown on top
/// (see `LookMode`).
pub fn decode(bytes: &[u8], name: &str, look: Option<&Look>, threads: bool) -> ReadResult<Frame> {
    let p = read_planes(bytes, name, threads)?;
    let w = p.w;
    let mode = look.map(|l| l.mode);
    let mut out = vec![0u8; w * p.h * 4];
    out.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        // last ID, its color and whether it's selected: neighbours mostly share IDs
        let mut memo = (f32::NAN.to_bits(), [0f32; 3], false);
        for x in 0..w {
            let Some(i) = p.index(x, y) else { continue };
            let mut acc = [0f32; 3];
            let (mut cov, mut sel) = (0f32, 0f32);
            for (ids, covs) in &p.pairs {
                let c = covs[i];
                if c == 0.0 || !c.is_finite() {
                    continue;
                }
                let id = ids[i];
                if id.to_bits() != memo.0 {
                    let picked = look.is_some_and(|l| l.has(id.to_bits()));
                    memo = (id.to_bits(), id_color(id).map(srgb_to_linear), picked);
                }
                let k = match (mode, memo.2) {
                    (None, _) | (Some(_), true) => 1.0,
                    (Some(LookMode::Highlight), false) => DIM,
                    (Some(_), false) => 0.0,
                };
                for j in 0..3 {
                    acc[j] += memo.1[j] * c * k;
                }
                cov += c;
                if memo.2 {
                    sel += c;
                }
            }
            let (rgb, a) = match mode {
                Some(LookMode::Matte) => ([sel; 3], sel),
                Some(LookMode::Isolate) => (acc, sel),
                _ => (acc, cov),
            };
            let o = x * 4;
            for k in 0..3 {
                row[o + k] = (linear_to_srgb(rgb[k]) * 255.0 + 0.5) as u8;
            }
            row[o + 3] = (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    });
    // a selection's matte is a real alpha: the overlay compare uses it like a roto
    let alpha_varies = matches!(mode, Some(LookMode::Matte | LookMode::Isolate));
    Ok(Frame { w: w as u32, h: p.h as u32, pixels: Pixels::U8(out), alpha_varies, baked: true })
}

/// Reads a frame of the Cryptomatte view `name` with a selection (cache).
pub fn read_view(path: &Path, name: &str, look: Option<&Look>, threads: bool) -> ReadResult<Frame> {
    let bytes = crate::readers::read_file(path)?;
    decode(&bytes, name, look, threads)
}

/// IDs kept per pixel in an `IdMap` (the highest coverages).
pub const MAP_RANKS: usize = 3;

/// IDs of a frame for the color picker: per pixel, the `MAP_RANKS` IDs with the most coverage, as indices in a
/// palette (u16; 0 = none) with 8-bit coverage. About 9 bytes per pixel instead of 8 per rank.
pub struct IdMap {
    pub w: u32,
    pub h: u32,
    /// index → ID (index 0 unused)
    palette: Vec<f32>,
    ids: Vec<[u16; MAP_RANKS]>,
    cov: Vec<[u8; MAP_RANKS]>,
    /// manifest of the frame
    pub names: HashMap<u32, String>,
}

impl IdMap {
    /// No IDs (unreadable frame).
    pub fn empty() -> IdMap {
        IdMap { w: 0, h: 0, palette: vec![0.0], ids: vec![], cov: vec![], names: HashMap::new() }
    }

    fn build(p: &Planes, names: HashMap<u32, String>) -> IdMap {
        let n = p.w * p.h;
        let mut palette = vec![0f32];
        let mut index: HashMap<u32, u16> = HashMap::new();
        let mut ids = vec![[0u16; MAP_RANKS]; n];
        let mut cov = vec![[0u8; MAP_RANKS]; n];
        let mut tmp: Vec<(f32, f32)> = Vec::with_capacity(p.pairs.len());
        for y in 0..p.h {
            for x in 0..p.w {
                let Some(i) = p.index(x, y) else { continue };
                tmp.clear();
                tmp.extend(p.pairs.iter().map(|(a, c)| (a[i], c[i])).filter(|(_, c)| *c > 0.0 && c.is_finite()));
                tmp.sort_by(|a, b| b.1.total_cmp(&a.1));
                let o = y * p.w + x;
                for (k, &(id, c)) in tmp.iter().take(MAP_RANKS).enumerate() {
                    let next = palette.len();
                    // past 65535 distinct IDs in a frame, the extra ones are not named
                    let ix = *index.entry(id.to_bits()).or_insert_with(|| {
                        if next <= u16::MAX as usize {
                            palette.push(id);
                            next as u16
                        } else {
                            0
                        }
                    });
                    if ix == 0 {
                        continue;
                    }
                    ids[o][k] = ix;
                    cov[o][k] = (c.min(1.0) * 255.0 + 0.5) as u8;
                }
            }
        }
        IdMap { w: p.w as u32, h: p.h as u32, palette, ids, cov, names }
    }

    /// (ID, coverage) under pixel (x, y), most covering first.
    pub fn at(&self, x: u32, y: u32) -> Vec<(f32, f32)> {
        if x >= self.w || y >= self.h {
            return vec![];
        }
        let o = (y * self.w + x) as usize;
        (0..MAP_RANKS)
            .filter(|&k| self.ids[o][k] != 0 && self.cov[o][k] != 0)
            .map(|k| (self.palette[self.ids[o][k] as usize], self.cov[o][k] as f32 / 255.0))
            .collect()
    }

    /// Overlay of the IDs for which `hit` is true (outliner hover): RGBA, `color` with alpha = 75 % of their coverage,
    /// one texel per pixel; reduced only if the image is larger than `max` (the GPU's texture limit).
    pub fn overlay(&self, hit: impl Fn(u32) -> bool, color: [u8; 3], max: u32) -> (u32, u32, Vec<u8>) {
        if self.w == 0 || self.h == 0 {
            return (0, 0, vec![]);
        }
        let s = self.w.max(self.h).div_ceil(max.max(1)).max(1);
        let (w, h) = (self.w.div_ceil(s), self.h.div_ceil(s));
        // per palette entry, once: whether its ID is hit
        let on: Vec<bool> = self.palette.iter().enumerate().map(|(k, id)| k > 0 && hit(id.to_bits())).collect();
        let mut out = vec![0u8; (w * h * 4) as usize];
        out.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
            let sy = (y as u32 * s).min(self.h - 1);
            for (x, q) in row.chunks_mut(4).enumerate() {
                let o = (sy * self.w + (x as u32 * s).min(self.w - 1)) as usize;
                let c: u32 =
                    (0..MAP_RANKS).filter(|&k| on[self.ids[o][k] as usize]).map(|k| self.cov[o][k] as u32).sum();
                if c > 0 {
                    q.copy_from_slice(&[color[0], color[1], color[2], (c.min(255) * 190 / 255) as u8]);
                }
            }
        });
        (w, h, out)
    }

    /// Name of an ID from the manifest, or its hexadecimal value.
    pub fn name(&self, id: f32) -> String {
        self.names.get(&id.to_bits()).cloned().unwrap_or_else(|| format!("{:08x}", id.to_bits()))
    }
}

/// Coverage of the selection per pixel of the display window (for a look shown on another layer).
fn selection_mask(p: &Planes, look: &Look) -> Vec<f32> {
    let mut out = vec![0f32; p.w * p.h];
    out.par_chunks_mut(p.w).enumerate().for_each(|(y, row)| {
        for (x, m) in row.iter_mut().enumerate() {
            let Some(i) = p.index(x, y) else { continue };
            *m = p
                .pairs
                .iter()
                .filter(|(a, c)| c[i] > 0.0 && c[i].is_finite() && look.has(a[i].to_bits()))
                .map(|(_, c)| c[i])
                .sum::<f32>()
                .min(1.0);
        }
    });
    out
}

/// Shows the selection of `look` on a frame of another layer of the same file (the beauty), before any color
/// conversion: highlight dims the rest, isolate keeps the selection only (premultiplied by its coverage), matte
/// replaces the image by the selection's coverage. Frames other than half floats, or of another size, are left
/// as is; a frame without alpha gets one.
pub fn apply_look(frame: &mut Frame, bytes: &[u8], look: &Look, threads: bool) -> ReadResult<()> {
    if !matches!(frame.pixels, Pixels::F16(_) | Pixels::Rgb16(_)) {
        return Ok(());
    }
    let p = read_planes(bytes, &look.layer, threads)?;
    if (p.w, p.h) != (frame.w as usize, frame.h as usize) {
        return Ok(());
    }
    if let Pixels::Rgb16(rgb) = &frame.pixels {
        let one = half::f16::ONE.to_bits();
        let rgba = rgb.as_chunks::<3>().0.iter().flat_map(|q| [q[0], q[1], q[2], one]).collect();
        frame.pixels = Pixels::F16(rgba);
    }
    let Pixels::F16(px) = &mut frame.pixels else { return Ok(()) };
    let mask = selection_mask(&p, look);
    let mode = look.mode;
    px.par_chunks_mut(4).zip(mask.par_iter()).for_each(|(q, &m)| {
        let f = |v: u16| half::f16::from_bits(v).to_f32();
        let t = |v: f32| half::f16::from_f32(v).to_bits();
        match mode {
            LookMode::Highlight => {
                let k = DIM + (1.0 - DIM) * m;
                for v in &mut q[..3] {
                    *v = t(f(*v) * k);
                }
            }
            LookMode::Isolate => {
                for v in q.iter_mut() {
                    *v = t(f(*v) * m);
                }
            }
            LookMode::Matte => q.copy_from_slice(&[t(m); 4]),
        }
    });
    if mode != LookMode::Highlight {
        frame.alpha_varies = true;
    }
    Ok(())
}

/// Reads the IDs of a frame and its manifest (color picker).
pub fn read_id_map(path: &Path, name: &str) -> ReadResult<IdMap> {
    let bytes = crate::readers::read_file(path)?;
    let p = read_planes(&bytes, name, true)?;
    let names = infos(&p.headers, path.parent()).into_iter().find(|i| i.name == name).map(|i| i.names);
    Ok(IdMap::build(&p, names.unwrap_or_default()))
}

/// Same view as f32 RGBA (color picker).
pub fn decode_f32(bytes: &[u8], name: &str) -> ReadResult<(u32, u32, Vec<f32>)> {
    let f = decode(bytes, name, None, true)?;
    let Pixels::U8(px) = f.pixels else { unreachable!() };
    Ok((f.w, f.h, px.iter().map(|v| *v as f32 / 255.0).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty_exr::{AttributeValue, EncodeOptions, Image, Samples};

    /// MurmurHash3 x86 32-bit (the Cryptomatte name hash).
    pub fn murmur3_32(data: &[u8], seed: u32) -> u32 {
        let (c1, c2) = (0xcc9e_2d51u32, 0x1b87_3593u32);
        let mut h = seed;
        let (blocks, tail) = data.as_chunks::<4>();
        for b in blocks {
            let k = u32::from_le_bytes(*b).wrapping_mul(c1).rotate_left(15).wrapping_mul(c2);
            h = (h ^ k).rotate_left(13).wrapping_mul(5).wrapping_add(0xe654_6b64);
        }
        if !tail.is_empty() {
            let mut k = 0u32;
            for (i, b) in tail.iter().enumerate() {
                k ^= (*b as u32) << (8 * i);
            }
            h ^= k.wrapping_mul(c1).rotate_left(15).wrapping_mul(c2);
        }
        h ^= data.len() as u32;
        h ^= h >> 16;
        h = h.wrapping_mul(0x85eb_ca6b);
        h ^= h >> 13;
        h = h.wrapping_mul(0xc2b2_ae35);
        h ^ (h >> 16)
    }

    /// ID of a name, as stored in the ID channels (spec: hash as float bits, never denormal, inf or NaN).
    pub fn name_id(name: &str) -> f32 {
        let mut h = murmur3_32(name.as_bytes(), 0);
        let exp = (h >> 23) & 0xFF;
        if exp == 0 || exp == 0xFF {
            h ^= 1 << 23;
        }
        f32::from_bits(h)
    }

    /// 4×1 image: background, object 1, object 2, half/half edge between 1 and 2.
    fn sample_exr(comp: [&str; 4]) -> Vec<u8> {
        let (a, b) = (name_id("chair"), name_id("table"));
        let ids0 = vec![0.0, a, b, a];
        let cov0 = vec![0.0, 1.0, 1.0, 0.5];
        let ids1 = vec![0.0, 0.0, 0.0, b];
        let cov1 = vec![0.0, 0.0, 0.0, 0.5];
        let mut img = Image::new(4, 1)
            .with_channel(format!("CryptoObject00.{}", comp[0]), Samples::F32(ids0))
            .with_channel(format!("CryptoObject00.{}", comp[1]), Samples::F32(cov0))
            .with_channel(format!("CryptoObject00.{}", comp[2]), Samples::F32(ids1))
            .with_channel(format!("CryptoObject00.{}", comp[3]), Samples::F32(cov1))
            .with_channel("R", Samples::F32(vec![0.2; 4]))
            .with_channel("G", Samples::F32(vec![0.2; 4]))
            .with_channel("B", Samples::F32(vec![0.2; 4]));
        img.header.set("cryptomatte/f834d0a/name", AttributeValue::Text(b"CryptoObject".to_vec()));
        img.header.set("cryptomatte/f834d0a/hash", AttributeValue::Text(b"MurmurHash3_32".to_vec()));
        let manifest =
            format!(r#"{{"chair":"{:08x}","table":"{:08x}"}}"#, name_id("chair").to_bits(), name_id("table").to_bits());
        img.header.set("cryptomatte/f834d0a/manifest", AttributeValue::Text(manifest.into_bytes()));
        rusty_exr::encode(&img, &EncodeOptions::default()).unwrap()
    }

    /// Uncompressed multipart scanline EXR (rusty_exr writes single parts only): parts of `w` × 1 pixels, each
    /// (name, channels (name, f32 or else f16, samples), extra string attributes).
    #[allow(clippy::type_complexity)]
    fn multipart_exr(w: usize, parts: &[(&str, Vec<(&str, bool, Vec<f32>)>, Vec<(String, String)>)]) -> Vec<u8> {
        let mut out = vec![];
        out.extend(20000630u32.to_le_bytes());
        out.extend((2u32 | 0x1000).to_le_bytes());
        let attr = |out: &mut Vec<u8>, name: &str, ty: &str, v: &[u8]| {
            for s in [name, ty] {
                out.extend(s.as_bytes());
                out.push(0);
            }
            out.extend((v.len() as i32).to_le_bytes());
            out.extend(v);
        };
        let wbox: Vec<u8> = [0i32, 0, w as i32 - 1, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        let mut sorted = vec![];
        for (name, chans, extra) in parts {
            let mut chans = chans.clone();
            chans.sort_by(|a, b| a.0.cmp(b.0));
            let mut list = vec![];
            for (c, float, _) in &chans {
                list.extend(c.as_bytes());
                list.push(0);
                list.extend((if *float { 2i32 } else { 1 }).to_le_bytes());
                list.extend([0u8; 4]);
                list.extend(1i32.to_le_bytes());
                list.extend(1i32.to_le_bytes());
            }
            list.push(0);
            attr(&mut out, "channels", "chlist", &list);
            attr(&mut out, "compression", "compression", &[0]);
            attr(&mut out, "dataWindow", "box2i", &wbox);
            attr(&mut out, "displayWindow", "box2i", &wbox);
            attr(&mut out, "lineOrder", "lineOrder", &[0]);
            attr(&mut out, "pixelAspectRatio", "float", &1f32.to_le_bytes());
            attr(&mut out, "screenWindowCenter", "v2f", &[0; 8]);
            attr(&mut out, "screenWindowWidth", "float", &1f32.to_le_bytes());
            attr(&mut out, "name", "string", name.as_bytes());
            attr(&mut out, "type", "string", b"scanlineimage");
            attr(&mut out, "chunkCount", "int", &1i32.to_le_bytes());
            for (k, v) in extra {
                attr(&mut out, k, "string", v.as_bytes());
            }
            out.push(0);
            sorted.push(chans);
        }
        out.push(0);
        // one chunk (one scanline) per part
        let chunks: Vec<Vec<u8>> = sorted
            .iter()
            .map(|chans| {
                let mut d = vec![];
                for (_, float, v) in chans {
                    for x in v {
                        if *float {
                            d.extend(x.to_le_bytes());
                        } else {
                            d.extend(half::f16::from_f32(*x).to_le_bytes());
                        }
                    }
                }
                d
            })
            .collect();
        let mut at = out.len() + 8 * parts.len();
        for d in &chunks {
            out.extend((at as u64).to_le_bytes());
            at += 12 + d.len();
        }
        for (i, d) in chunks.iter().enumerate() {
            out.extend((i as i32).to_le_bytes());
            out.extend(0i32.to_le_bytes());
            out.extend((d.len() as i32).to_le_bytes());
            out.extend(d);
        }
        out
    }

    /// The image of `sample_exr` laid out like V-Ray's multipart EXRs: one part per layer, bare R/G/B/A channels,
    /// one rank per part, a half-float preview part named like the layer, the metadata on the first part.
    fn vray_exr() -> Vec<u8> {
        let (a, b) = (name_id("chair"), name_id("table"));
        let z = vec![0.0; 4];
        let manifest =
            format!(r#"{{"chair":"{:08x}","table":"{:08x}"}}"#, name_id("chair").to_bits(), name_id("table").to_bits());
        let meta = vec![
            ("cryptomatte/f834d0a/name".to_string(), "CryptoObject".to_string()),
            ("cryptomatte/f834d0a/hash".to_string(), "MurmurHash3_32".to_string()),
            ("cryptomatte/f834d0a/manifest".to_string(), manifest),
        ];
        let rgba = |r: Vec<f32>, g: Vec<f32>, b: Vec<f32>, a: Vec<f32>, float: bool| {
            vec![("A", float, a), ("B", float, b), ("G", float, g), ("R", float, r)]
        };
        multipart_exr(
            4,
            &[
                ("rgba", rgba(vec![0.2; 4], vec![0.2; 4], vec![0.2; 4], vec![1.0; 4], false), meta),
                ("CryptoObject", rgba(vec![0.5; 4], vec![0.5; 4], vec![0.5; 4], vec![1.0; 4], false), vec![]),
                (
                    "CryptoObject00",
                    rgba(vec![0.0, a, b, a], vec![0.0, 1.0, 1.0, 0.5], z.clone(), z.clone(), true),
                    vec![],
                ),
                ("CryptoObject01", rgba(vec![0.0, 0.0, 0.0, b], vec![0.0, 0.0, 0.0, 0.5], z.clone(), z, true), vec![]),
            ],
        )
    }

    #[test]
    fn multipart_layer_per_part() {
        let bytes = vray_exr();
        let headers = rusty_exr::read_headers(&bytes).unwrap();
        assert_eq!(names(&headers), vec!["CryptoObject".to_string()]);
        let info = infos(&headers, None);
        assert_eq!(info.len(), 1);
        assert_eq!(info[0].names.len(), 2);
        // the preview and the rank parts are raw layers, hidden behind the view
        let view = layer_id("CryptoObject");
        assert_eq!(crate::readers::contact_layers(&headers, false), vec!["rgba".to_string(), view]);
        // same pixels as the single-part layout
        let px = |b: &[u8]| match decode(b, "CryptoObject", None, false).unwrap().pixels {
            Pixels::U8(v) => v,
            _ => panic!(),
        };
        assert_eq!(px(&bytes), px(&sample_exr(["R", "G", "B", "A"])));
        let p = read_planes(&bytes, "CryptoObject", false).unwrap();
        assert_eq!(p.pairs.len(), 4);
        let m = IdMap::build(&p, info[0].names.clone());
        assert_eq!(m.at(1, 0), vec![(name_id("chair"), 1.0)]);
        assert_eq!(m.at(3, 0).len(), 2);
    }

    #[test]
    fn lists_and_decodes_layer() {
        for comp in [["R", "G", "B", "A"], ["red", "green", "blue", "alpha"]] {
            let bytes = sample_exr(comp);
            let headers = rusty_exr::read_headers(&bytes).unwrap();
            let layers: Vec<String> = infos(&headers, None).iter().map(Info::layer).collect();
            assert_eq!(layers, vec!["#Crypto:CryptoObject".to_string()]);
            let f = decode(&bytes, "CryptoObject", None, false).unwrap();
            assert!(f.baked);
            let Pixels::U8(px) = f.pixels else { panic!() };
            // background: black, transparent
            assert_eq!(&px[0..4], &[0, 0, 0, 0]);
            // whole objects: their own color, opaque
            let c = |id: f32| id_color(id).map(|v| (v * 255.0 + 0.5) as u8);
            let (ca, cb) = (c(name_id("chair")), c(name_id("table")));
            for k in 0..3 {
                assert!(px[4 + k].abs_diff(ca[k]) <= 1);
                assert!(px[8 + k].abs_diff(cb[k]) <= 1);
            }
            assert_eq!(px[7], 255);
            // edge: between the two colors, opaque
            for k in 0..3 {
                let (lo, hi) = (ca[k].min(cb[k]), ca[k].max(cb[k]));
                assert!(px[12 + k] >= lo.saturating_sub(1) && px[12 + k] <= hi + 1);
            }
            assert_eq!(px[15], 255);
        }
    }

    #[test]
    fn missing_layer_is_an_error() {
        let bytes = sample_exr(["R", "G", "B", "A"]);
        assert!(decode(&bytes, "CryptoMaterial", None, false).is_err());
    }

    #[test]
    fn colors_are_stable_and_distinct() {
        assert_eq!(id_color(0.0), [0.0; 3]);
        assert_eq!(id_color(-0.0), [0.0; 3]);
        assert_eq!(id_color(3.0), id_color(3.0));
        assert_ne!(id_color(3.0), id_color(f32::from_bits(3.0f32.to_bits() + 1)));
        for v in id_color(123.456) {
            assert!((0.0..=1.0).contains(&v));
        }
    }

    #[test]
    fn murmur3_vectors() {
        assert_eq!(murmur3_32(b"", 0), 0);
        assert_eq!(murmur3_32(b"", 1), 0x514e_28b7);
        assert_eq!(murmur3_32(b"hello", 0), 0x248b_fa47);
        assert_eq!(murmur3_32(b"The quick brown fox jumps over the lazy dog", 0), 0x2e4f_f723);
        // name IDs are never denormal, infinite or NaN
        for n in ["", "a", "chair", "/root/geo/set/table_01"] {
            assert!(name_id(n).is_normal());
        }
    }

    #[test]
    fn manifest_and_raw_layers() {
        let m = parse_manifest(r#"{"chair": "3f84f1d2", "bad": 12, "table":"0000ff00"}"#);
        assert_eq!(m.get(&0x3f84_f1d2).map(String::as_str), Some("chair"));
        assert_eq!(m.get(&0xff00).map(String::as_str), Some("table"));
        assert_eq!(m.len(), 2);
        assert!(parse_manifest("not json").is_empty());
        let names = ["CryptoObject", "CryptoMaterial"];
        for l in ["CryptoObject", "CryptoObject00", "CryptoMaterial02", "part1/CryptoObject01"] {
            assert!(is_raw_layer(l, &names), "{l}");
        }
        for l in ["", "CryptoObjectX", "CryptoObject000", "CryptoAsset00", "diffuse", "#Crypto:CryptoObject"] {
            assert!(!is_raw_layer(l, &names), "{l}");
        }
    }

    #[test]
    fn id_map_names_ids() {
        let bytes = sample_exr(["R", "G", "B", "A"]);
        let headers = rusty_exr::read_headers(&bytes).unwrap();
        let info = infos(&headers, None);
        assert_eq!(info.len(), 1);
        assert_eq!(info[0].names.len(), 2);
        let p = read_planes(&bytes, "CryptoObject", false).unwrap();
        let m = IdMap::build(&p, info[0].names.clone());
        assert!(m.at(0, 0).is_empty());
        assert_eq!(m.at(1, 0), vec![(name_id("chair"), 1.0)]);
        let edge = m.at(3, 0);
        assert_eq!(edge.len(), 2);
        assert!((edge[0].1 - 0.5).abs() < 0.01 && (edge[1].1 - 0.5).abs() < 0.01);
        assert_eq!(m.name(name_id("table")), "table");
        assert_eq!(m.name(1.0), "3f800000");
        assert!(m.at(9, 9).is_empty());
    }

    #[test]
    fn looks_show_the_selection() {
        let bytes = sample_exr(["R", "G", "B", "A"]);
        let px = |look: Option<&Look>| {
            let f = decode(&bytes, "CryptoObject", look, false).unwrap();
            let av = f.alpha_varies;
            let Pixels::U8(p) = f.pixels else { panic!() };
            (p, av)
        };
        let chair = name_id("chair").to_bits();
        let (plain, av) = px(None);
        assert!(!av);
        // highlight: chair as is, table dimmed, coverage alpha
        let (hi, av) = px(Some(&Look::new(LookMode::Highlight, "CryptoObject", [chair])));
        assert!(!av);
        assert_eq!(&hi[4..8], &plain[4..8]);
        assert!(hi[8..11].iter().zip(&plain[8..11]).all(|(a, b)| a < b || *b == 0));
        assert_eq!(hi[11], 255);
        // isolate: table black and transparent
        let (iso, av) = px(Some(&Look::new(LookMode::Isolate, "CryptoObject", [chair])));
        assert!(av);
        assert_eq!(&iso[8..12], &[0, 0, 0, 0]);
        assert_eq!(&iso[4..8], &plain[4..8]);
        // matte: white where chair, half on the chair / table edge
        let (m, av) = px(Some(&Look::new(LookMode::Matte, "CryptoObject", [chair])));
        assert!(av);
        assert_eq!(&m[4..8], &[255; 4]);
        assert_eq!(&m[8..12], &[0; 4]);
        assert!((m[15] as i32 - 128).abs() <= 1);
        // keys differ by mode and selection, not by order
        let k = |m, ids: &[u32]| Look::new(m, "CryptoObject", ids.iter().copied()).key();
        assert_eq!(k(LookMode::Matte, &[1, 2]), k(LookMode::Matte, &[2, 1, 2]));
        assert_ne!(k(LookMode::Matte, &[1, 2]), k(LookMode::Isolate, &[1, 2]));
        assert_ne!(k(LookMode::Matte, &[1, 2]), k(LookMode::Matte, &[1]));
    }

    #[test]
    fn contact_sheet_hides_raw_layers() {
        let bytes = sample_exr(["R", "G", "B", "A"]);
        let headers = rusty_exr::read_headers(&bytes).unwrap();
        assert_eq!(names(&headers), vec!["CryptoObject".to_string()]);
        let view = layer_id("CryptoObject");
        assert_eq!(
            crate::readers::contact_layers(&headers, true),
            vec!["".to_string(), view.clone(), "CryptoObject00".to_string()]
        );
        assert_eq!(crate::readers::contact_layers(&headers, false), vec!["".to_string(), view]);
        // the Cryptomatte tile shows the false colors (4 × 1 image, 2 tiles of 2 × 1)
        let f = crate::readers::decode_exr(&bytes, Some(crate::readers::CONTACT), false).unwrap();
        let Pixels::F16(px) = &f.pixels else { panic!() };
        let v = |i: usize| half::f16::from_bits(px[i]).to_f32();
        let chair = id_color(name_id("chair")).map(|c| srgb_to_linear((c * 255.0 + 0.5).floor() / 255.0));
        for k in 0..3 {
            assert!((v(2 * 4 + k) - chair[k]).abs() < 0.01, "{k}: {} vs {}", v(2 * 4 + k), chair[k]);
        }
        assert!(crate::readers::is_contact(crate::readers::contact_id(true)));
        assert_ne!(crate::readers::contact_id(true), crate::readers::contact_id(false));
    }

    #[test]
    fn look_on_another_layer() {
        let bytes = sample_exr(["R", "G", "B", "A"]);
        let chair = name_id("chair").to_bits();
        let one = half::f16::ONE.to_bits();
        let frame = |rgb: bool| Frame {
            w: 4,
            h: 1,
            pixels: if rgb { Pixels::Rgb16(vec![one; 12]) } else { Pixels::F16(vec![one; 16]) },
            alpha_varies: false,
            baked: false,
        };
        let px = |f: &Frame| match &f.pixels {
            Pixels::F16(v) => v.iter().map(|b| half::f16::from_bits(*b).to_f32()).collect::<Vec<f32>>(),
            _ => panic!(),
        };
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        // highlight: the rest dimmed, alpha kept; pixels: background, chair, table, chair / table at 50 %
        let mut f = frame(false);
        apply_look(&mut f, &bytes, &Look::new(LookMode::Highlight, "CryptoObject", [chair]), false).unwrap();
        let v = px(&f);
        assert!(near(v[0], DIM) && near(v[4], 1.0) && near(v[8], DIM) && near(v[12], DIM + (1.0 - DIM) * 0.5));
        assert!(v.chunks(4).all(|q| near(q[3], 1.0)) && !f.alpha_varies);
        // isolate, on a frame without alpha: premultiplied by the coverage, alpha added
        let mut f = frame(true);
        apply_look(&mut f, &bytes, &Look::new(LookMode::Isolate, "CryptoObject", [chair]), false).unwrap();
        let v = px(&f);
        assert!(near(v[3], 0.0) && near(v[7], 1.0) && near(v[11], 0.0) && near(v[15], 0.5) && near(v[12], 0.5));
        assert!(f.alpha_varies);
        // matte: the coverage everywhere
        let mut f = frame(false);
        apply_look(&mut f, &bytes, &Look::new(LookMode::Matte, "CryptoObject", [chair]), false).unwrap();
        assert_eq!(px(&f)[12..], [0.5; 4]);
        // another size: left as is
        let mut f = Frame { w: 2, ..frame(false) };
        apply_look(&mut f, &bytes, &Look::new(LookMode::Matte, "CryptoObject", [chair]), false).unwrap();
        assert!(px(&f).iter().all(|v| *v == 1.0));
    }

    #[test]
    fn hover_overlay() {
        let bytes = sample_exr(["R", "G", "B", "A"]);
        let m = IdMap::build(&read_planes(&bytes, "CryptoObject", false).unwrap(), HashMap::new());
        let chair = name_id("chair").to_bits();
        let (w, h, px) = m.overlay(|b| b == chair, [255, 0, 0], 2048);
        assert_eq!((w, h), (4, 1));
        let alpha: Vec<u8> = px.chunks(4).map(|q| q[3]).collect();
        assert_eq!(alpha, [0, 190, 0, 95]);
        // downscaled to the longest side
        assert_eq!(m.overlay(|_| true, [255, 0, 0], 2).0, 2);
    }
}
