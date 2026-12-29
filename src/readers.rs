//! Image decoding: EXR (rusty_exr, all compressions), JPG / PNG / TIFF (image), metadata.

use crate::color::Meta;
use crate::timecode::Timecode;
use half::f16;
use rayon::prelude::*;
use rusty_exr::{AttributeValue, ChannelSink, Decoder, Header, SampleType, Threads};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

/// Interleaved RGBA pixels.
pub enum Pixels {
    /// half floats (f16 bits)
    F16(Vec<u16>),
    /// RGB half floats without alpha (EXR without A channel): 25 % less memory, alpha = 1
    Rgb16(Vec<u16>),
    /// 8-bit
    U8(Vec<u8>),
    /// video kept as decoded (planar 8-bit YUV, original subsampling):
    /// 2 to 4× less memory than RGBA; converted at display time
    Yuv(Arc<Yuv>),
}

/// Planar 8-bit YUV image (4:2:0, 4:2:2 or 4:4:4).
///
/// The three planes share one buffer (Y, then U, then V, padded to 4 bytes): one allocation of the same size for
/// every image of a movie. Three allocations of different sizes per image fragmented the Windows heap once the
/// cache churned (tens of thousands of images), slowing every allocation and free down.
pub struct Yuv {
    data: Vec<u8>,
    /// size of the Y plane, and of each chroma plane
    y_len: usize,
    c_len: usize,
    /// size of the chroma planes
    pub cw: u32,
    pub ch: u32,
    /// luma coefficients (Kr, Kb) of the matrix (Rec.709, Rec.601…)
    pub kr: f32,
    pub kb: f32,
    /// full (0-255) or limited (16-235) range
    pub full: bool,
}

impl Yuv {
    /// From a buffer holding the planes one after the other (Y w×h, then U and V cw×ch); its length is padded to
    /// a multiple of 4 if needed.
    pub fn from_planes(mut data: Vec<u8>, w: u32, h: u32, cw: u32, ch: u32, kr: f32, kb: f32, full: bool) -> Self {
        let (y_len, c_len) = ((w * h) as usize, (cw * ch) as usize);
        assert!(data.len() >= y_len + 2 * c_len, "YUV buffer too short");
        data.truncate((y_len + 2 * c_len).next_multiple_of(4));
        data.resize((y_len + 2 * c_len).next_multiple_of(4), 0);
        Yuv { data, y_len, c_len, cw, ch, kr, kb, full }
    }
    /// From three separate planes (tests, benchmarks).
    #[allow(clippy::too_many_arguments)]
    pub fn new(y: &[u8], u: &[u8], v: &[u8], w: u32, h: u32, cw: u32, ch: u32, kr: f32, kb: f32, full: bool) -> Self {
        let mut data = Vec::with_capacity((y.len() + u.len() + v.len()).next_multiple_of(4));
        data.extend_from_slice(y);
        data.extend_from_slice(u);
        data.extend_from_slice(v);
        Self::from_planes(data, w, h, cw, ch, kr, kb, full)
    }
    pub fn y(&self) -> &[u8] {
        &self.data[..self.y_len]
    }
    pub fn u(&self) -> &[u8] {
        &self.data[self.y_len..self.y_len + self.c_len]
    }
    pub fn v(&self) -> &[u8] {
        &self.data[self.y_len + self.c_len..self.y_len + 2 * self.c_len]
    }
    /// The three planes and their padding, as uploaded to the GPU (length a multiple of 4).
    pub fn planes(&self) -> &[u8] {
        &self.data
    }
    /// Size in bytes of the three planes for a w×h image and an ffmpeg format (yuv420p, yuv422p, yuv444p…).
    pub fn plane_sizes(w: u32, h: u32, pix_fmt: &str) -> (u32, u32) {
        let cw = if pix_fmt.contains("444") { w } else { w.div_ceil(2) };
        let ch = if pix_fmt.contains("420") { h.div_ceil(2) } else { h };
        (cw, ch)
    }

    #[inline]
    fn chroma(&self, plane: &[u8], cx: f32, cy: f32) -> f32 {
        // bilinear interpolation between chroma samples
        let x0 = cx.floor().clamp(0.0, (self.cw - 1) as f32);
        let y0 = cy.floor().clamp(0.0, (self.ch - 1) as f32);
        let fx = (cx - x0).clamp(0.0, 1.0);
        let fy = (cy - y0).clamp(0.0, 1.0);
        let (x0, y0) = (x0 as usize, y0 as usize);
        let x1 = (x0 + 1).min(self.cw as usize - 1);
        let y1 = (y0 + 1).min(self.ch as usize - 1);
        let w = self.cw as usize;
        let a = plane[y0 * w + x0] as f32;
        let b = plane[y0 * w + x1] as f32;
        let c = plane[y1 * w + x0] as f32;
        let d = plane[y1 * w + x1] as f32;
        (a + (b - a) * fx) * (1.0 - fy) + (c + (d - c) * fx) * fy
    }

    /// RGB 0..1 of a pixel (x, y) of the w×h image.
    pub fn rgb(&self, w: u32, h: u32, x: u32, y: u32) -> [f32; 3] {
        let yy = self.y()[(y * w + x) as usize] as f32;
        // chroma: left-aligned horizontally, centered vertically (MPEG-2 / H.264)
        let sx = self.cw as f32 / w as f32;
        let sy = self.ch as f32 / h as f32;
        let cx = if self.cw < w { (x as f32 + 0.5) * sx - 0.5 } else { x as f32 };
        let cy = if self.ch < h { (y as f32 + 0.5) * sy - 0.5 } else { y as f32 };
        let u = self.chroma(self.u(), cx, cy);
        let v = self.chroma(self.v(), cx, cy);
        let (yn, un, vn) = if self.full {
            (yy / 255.0, (u - 128.0) / 255.0, (v - 128.0) / 255.0)
        } else {
            ((yy - 16.0) / 219.0, (u - 128.0) / 224.0, (v - 128.0) / 224.0)
        };
        let (kr, kb) = (self.kr, self.kb);
        let kg = 1.0 - kr - kb;
        let r = yn + 2.0 * (1.0 - kr) * vn;
        let b = yn + 2.0 * (1.0 - kb) * un;
        let g = (yn - kr * r - kb * b) / kg;
        [r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0)]
    }

    /// Row `y` of the w×h image, same values as `rgb` but computed together (chroma interpolated once per row).
    pub fn row(&self, w: u32, h: u32, y: u32) -> Vec<[f32; 3]> {
        let (cw, wu) = (self.cw as usize, w as usize);
        let (sx, sy) = (self.cw as f32 / w as f32, self.ch as f32 / h as f32);
        let cy = if self.ch < h { (y as f32 + 0.5) * sy - 0.5 } else { y as f32 };
        let y0 = cy.floor().clamp(0.0, (self.ch - 1) as f32);
        let fy = (cy - y0).clamp(0.0, 1.0);
        let (y0, y1) = (y0 as usize, (y0 as usize + 1).min(self.ch as usize - 1));
        let (yo, ys, cs) = if self.full { (0.0, 255.0, 255.0) } else { (16.0, 219.0, 224.0) };
        let chroma = |p: &[u8]| -> Vec<f32> {
            let (a, b) = (&p[y0 * cw..][..cw], &p[y1 * cw..][..cw]);
            a.iter().zip(b).map(|(a, b)| (*a as f32 * (1.0 - fy) + *b as f32 * fy - 128.0) / cs).collect()
        };
        let (u, v) = (chroma(self.u()), chroma(self.v()));
        let (kr, kb) = (self.kr, self.kb);
        let kg = 1.0 - kr - kb;
        let luma = &self.y()[y as usize * wu..][..wu];
        luma.iter()
            .enumerate()
            .map(|(x, l)| {
                let cx = if self.cw < w { (x as f32 + 0.5) * sx - 0.5 } else { x as f32 };
                let x0 = cx.floor().clamp(0.0, (cw - 1) as f32);
                let f = (cx - x0).clamp(0.0, 1.0);
                let (x0, x1) = (x0 as usize, (x0 as usize + 1).min(cw - 1));
                let (un, vn) = (u[x0] * (1.0 - f) + u[x1] * f, v[x0] * (1.0 - f) + v[x1] * f);
                let yn = (*l as f32 - yo) / ys;
                let r = yn + 2.0 * (1.0 - kr) * vn;
                let b = yn + 2.0 * (1.0 - kb) * un;
                [r, (yn - kr * r - kb * b) / kg, b].map(|c| c.clamp(0.0, 1.0))
            })
            .collect()
    }

    /// Full conversion to 8-bit RGBA (for the GPU), same math as `rgb` but
    /// with interpolation weights precomputed per column and per row.
    pub fn to_rgba(&self, w: u32, h: u32) -> Vec<u8> {
        use rayon::prelude::*;
        let (cw, ch) = (self.cw as usize, self.ch as usize);
        let sx = self.cw as f32 / w as f32;
        let sy = self.ch as f32 / h as f32;
        // columns: (x0, x1, fx)
        let cols: Vec<(usize, usize, f32)> = (0..w)
            .map(|x| {
                let cx = if self.cw < w { (x as f32 + 0.5) * sx - 0.5 } else { x as f32 };
                let x0 = cx.floor().clamp(0.0, (cw - 1) as f32);
                ((x0 as usize), (x0 as usize + 1).min(cw - 1), (cx - x0).clamp(0.0, 1.0))
            })
            .collect();
        let (ys, yo, cs) = if self.full { (1.0 / 255.0, 0.0, 1.0 / 255.0) } else { (1.0 / 219.0, 16.0, 1.0 / 224.0) };
        let (kr, kb) = (self.kr, self.kb);
        let kg = 1.0 - kr - kb;
        let (rv, bu) = (2.0 * (1.0 - kr) * cs, 2.0 * (1.0 - kb) * cs);
        let (gu, gv) = (-kb * bu / kg, -kr * rv / kg);
        let ylut: Vec<f32> = (0..256).map(|v| ((v as f32 - yo) * ys) * 255.0).collect();
        let (yp, up, vp) = (self.y(), self.u(), self.v());
        let mut out = vec![255u8; (w * h * 4) as usize];
        out.par_chunks_mut((w * 4) as usize).enumerate().for_each(|(y, row)| {
            let cy = if self.ch < h { (y as f32 + 0.5) * sy - 0.5 } else { y as f32 };
            let y0 = cy.floor().clamp(0.0, (ch - 1) as f32);
            let fy = (cy - y0).clamp(0.0, 1.0);
            let (y0, y1) = (y0 as usize, (y0 as usize + 1).min(ch - 1));
            // chroma row interpolated vertically, centered on 128
            let mut u = vec![0f32; cw];
            let mut v = vec![0f32; cw];
            let (u0, u1) = (&up[y0 * cw..y0 * cw + cw], &up[y1 * cw..y1 * cw + cw]);
            let (v0, v1) = (&vp[y0 * cw..y0 * cw + cw], &vp[y1 * cw..y1 * cw + cw]);
            for i in 0..cw {
                u[i] = (u0[i] as f32 + (u1[i] as f32 - u0[i] as f32) * fy - 128.0) * 255.0;
                v[i] = (v0[i] as f32 + (v1[i] as f32 - v0[i] as f32) * fy - 128.0) * 255.0;
            }
            let yrow = &yp[y * w as usize..(y + 1) * w as usize];
            for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (a, b, f) = cols[x];
                let uu = u[a] + (u[b] - u[a]) * f;
                let vv = v[a] + (v[b] - v[a]) * f;
                let l = ylut[yrow[x] as usize];
                px[0] = (l + rv * vv + 0.5).clamp(0.0, 255.0) as u8;
                px[1] = (l + gu * uu + gv * vv + 0.5).clamp(0.0, 255.0) as u8;
                px[2] = (l + bu * uu + 0.5).clamp(0.0, 255.0) as u8;
            }
        });
        out
    }

    pub fn bytes(&self) -> usize {
        self.data.len()
    }
}

pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub pixels: Pixels,
    /// alpha isn't uniformly opaque (roto matte: usable alpha)
    pub alpha_varies: bool,
    /// 8-bit cache: color already converted for the display (the GPU no longer converts)
    pub baked: bool,
}

impl Frame {
    pub fn bytes(&self) -> usize {
        match &self.pixels {
            Pixels::F16(v) | Pixels::Rgb16(v) => v.len() * 2,
            Pixels::U8(v) => v.len(),
            Pixels::Yuv(y) => y.bytes(),
        }
    }
    /// Source (float) value of a pixel.
    pub fn pixel(&self, x: u32, y: u32) -> [f32; 4] {
        let i = ((y.min(self.h - 1) * self.w + x.min(self.w - 1)) * 4) as usize;
        match &self.pixels {
            Pixels::F16(v) => [0, 1, 2, 3].map(|k| f16::from_bits(v[i + k]).to_f32()),
            Pixels::Rgb16(v) => {
                let j = i / 4 * 3;
                [
                    f16::from_bits(v[j]).to_f32(),
                    f16::from_bits(v[j + 1]).to_f32(),
                    f16::from_bits(v[j + 2]).to_f32(),
                    1.0,
                ]
            }
            Pixels::U8(v) => [0, 1, 2, 3].map(|k| v[i + k] as f32 / 255.0),
            Pixels::Yuv(yuv) => {
                let c = yuv.rgb(self.w, self.h, x.min(self.w - 1), y.min(self.h - 1));
                [c[0], c[1], c[2], 1.0]
            }
        }
    }
}

pub type ReadResult<T> = Result<T, String>;

/// Largest accepted side (pixels).
pub const MAX_SIDE: i64 = 32_768;
/// Largest accepted area: 2^27 pixels (16K × 8K), i.e. 1 GB in half-float RGBA.
pub const MAX_PIXELS: i64 = 1 << 27;

/// Rejects an absurd size read from a file (damaged or malicious) before any allocation:
/// without this check, the allocation fails and the application stops dead (can't be caught).
pub fn check_size(w: i64, h: i64) -> ReadResult<()> {
    if w <= 0 || h <= 0 || w > MAX_SIDE || h > MAX_SIDE || w * h > MAX_PIXELS {
        return Err(crate::tf!(
            "taille d'image refusée : {w} × {h} (fichier abîmé ?)",
            "image size refused: {w} × {h} (damaged file?)"
        ));
    }
    Ok(())
}

fn ext_lower(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub fn read_file(path: &Path) -> ReadResult<Vec<u8>> {
    let mut f = std::fs::File::open(path).map_err(|e| crate::tf!("lecture impossible : {e}", "cannot read: {e}"))?;
    let mut buf = Vec::with_capacity(f.metadata().map(|m| m.len() as usize).unwrap_or(0));
    f.read_to_end(&mut buf).map_err(|e| crate::tf!("lecture impossible : {e}", "cannot read: {e}"))?;
    if buf.is_empty() {
        return Err(crate::i18n::tr("fichier vide (0 octet)").into());
    }
    Ok(buf)
}

/// Reads a whole image (cache frame). `layer` = EXR AOV (None = main layer).
pub fn read_image(path: &Path, layer: Option<&str>, threads: bool) -> ReadResult<Frame> {
    let bytes = read_file(path)?;
    decode_image(&bytes, path, layer, threads)
}

pub fn decode_image(bytes: &[u8], path: &Path, layer: Option<&str>, threads: bool) -> ReadResult<Frame> {
    let ext = ext_lower(path);
    if ext == "exr" {
        decode_exr(bytes, layer, threads)
    } else if ext == "tif" || ext == "tiff" {
        decode_tiff(bytes).or_else(|e| decode_ldr(bytes).map_err(|_| e))
    } else {
        decode_ldr(bytes)
    }
}

// ------------------------------------------------------------------ EXR

fn split_name(n: &str) -> (String, String) {
    match n.rfind('.') {
        Some(i) => (n[..i].to_string(), n[i + 1..].to_string()),
        None => (String::new(), n.to_string()),
    }
}

fn part_name(h: &Header) -> Option<String> {
    h.get("name").and_then(|v| v.as_text()).map(|s| s.to_string())
}

fn layer_id(i: usize, pname: Option<&str>, prefix: &str, multipart: bool) -> String {
    if !multipart {
        return prefix.to_string();
    }
    let base = pname.filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("part{i}"));
    if prefix.is_empty() {
        base
    } else {
        format!("{base}/{prefix}")
    }
}

/// Layer (AOV) list: "" = main layer; "diffuse", "N"…; multipart: "<part>" or "<part>/<layer>".
pub fn layers_from_headers(headers: &[Header]) -> Vec<String> {
    let multi = headers.len() > 1;
    let mut out = vec![];
    for (i, h) in headers.iter().enumerate() {
        let mut prefixes: Vec<String> = vec![];
        for c in h.channels() {
            let (pre, _) = split_name(&c.name);
            if !prefixes.contains(&pre) {
                prefixes.push(pre);
            }
        }
        prefixes.sort_by_key(|p| (!p.is_empty(), p.to_lowercase()));
        let pn = part_name(h);
        for p in prefixes {
            out.push(layer_id(i, pn.as_deref(), &p, multi));
        }
    }
    out
}

/// Headers of an EXR, reading only the start of the file if possible.
pub fn exr_headers(path: &Path) -> ReadResult<Vec<Header>> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 512 * 1024];
    let n = f.read(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(n);
    if let Ok(h) = rusty_exr::read_headers(&buf) {
        return Ok(h);
    }
    let all = read_file(path)?;
    rusty_exr::read_headers(&all).map_err(|e| crate::tf!("EXR illisible : {e}", "unreadable EXR: {e}"))
}

/// Frame rate of an EXR: the standard `framesPerSecond` attribute, otherwise the one Nuke copies from its input.
fn exr_fps(h: &Header) -> Option<f64> {
    let get = |name: &str| {
        let v = match h.get(name)? {
            AttributeValue::Rational(n, d) => *n as f64 / *d as f64,
            AttributeValue::Float(v) => *v as f64,
            AttributeValue::Double(v) => *v,
            AttributeValue::Int(v) => *v as f64,
            v => v.as_text()?.trim().parse().ok()?,
        };
        (1.0..=1000.0).contains(&v).then_some(v)
    };
    get("framesPerSecond").or_else(|| get("nuke/input/frame_rate"))
}

pub fn meta_from_headers(headers: &[Header]) -> Meta {
    let mut m = Meta::default();
    if let Some(h) = headers.first() {
        m.fps = exr_fps(h);
        for a in &h.attributes {
            match &a.value {
                AttributeValue::Text(_) => {
                    if let Some(t) = a.value.as_text() {
                        m.text.push((a.name.clone(), t.to_string()));
                    }
                }
                AttributeValue::Chromaticities(c) => {
                    m.chromaticities = Some([
                        c.red[0], c.red[1], c.green[0], c.green[1], c.blue[0], c.blue[1], c.white[0], c.white[1],
                    ]);
                }
                AttributeValue::Int(v) if a.name == "acesImageContainerFlag" => m.aces_container = *v != 0,
                AttributeValue::TimeCode(t) => {
                    m.timecode = Some(Timecode::from_smpte(t.time_and_flags));
                }
                AttributeValue::Float(v) if a.name == "pixelAspectRatio" && v.is_finite() && *v > 0.05 && *v < 20.0 => {
                    m.pixel_aspect = Some(*v);
                }
                _ => {}
            }
        }
    }
    m
}

/// All metadata of an EXR (attributes of each part), as text.
pub fn exr_attr_list(path: &Path) -> Vec<(String, String)> {
    let Ok(headers) = exr_headers(path) else { return vec![] };
    let multi = headers.len() > 1;
    let mut out = vec![];
    let txt = |b: &[u8]| String::from_utf8_lossy(b).trim_end_matches('\0').to_string();
    for (i, h) in headers.iter().enumerate() {
        let pre =
            if multi { format!("[{}] ", part_name(h).unwrap_or_else(|| format!("part{i}"))) } else { String::new() };
        for a in &h.attributes {
            use AttributeValue as V;
            let val = match &a.value {
                V::Text(t) => txt(t),
                V::TextVector(v) => v.iter().map(|t| txt(t)).collect::<Vec<_>>().join(" | "),
                V::Int(v) => v.to_string(),
                V::Float(v) => format!("{v}"),
                V::Double(v) => format!("{v}"),
                V::Rational(a, b) => format!("{a}/{b}"),
                V::Box2i(b) => format!(
                    "({}, {}) – ({}, {})  ·  {} × {}",
                    b.x_min,
                    b.y_min,
                    b.x_max,
                    b.y_max,
                    b.x_max - b.x_min + 1,
                    b.y_max - b.y_min + 1
                ),
                V::V2i(v) => format!("{} {}", v[0], v[1]),
                V::V2f(v) => format!("{} {}", v[0], v[1]),
                V::V3f(v) => format!("{} {} {}", v[0], v[1], v[2]),
                V::Channels(_) => {
                    let n: Vec<String> = h.channels().iter().map(|c| c.name.clone()).collect();
                    let mut s = format!("{} : {}", n.len(), n.iter().take(40).cloned().collect::<Vec<_>>().join(", "));
                    if n.len() > 40 {
                        s += ", …";
                    }
                    s
                }
                V::TimeCode(t) => Timecode::from_smpte(t.time_and_flags).to_string(),
                V::Chromaticities(c) => format!(
                    "R {:.4} {:.4}  G {:.4} {:.4}  B {:.4} {:.4}  W {:.4} {:.4}",
                    c.red[0], c.red[1], c.green[0], c.green[1], c.blue[0], c.blue[1], c.white[0], c.white[1]
                ),
                V::Compression(c) => format!("{c:?}"),
                V::LineOrder(l) => format!("{l:?}"),
                V::Preview(p) => format!("{} × {}", p.width, p.height),
                V::Custom { type_name, data } => format!("({type_name}, {} octets)", data.len()),
                other => {
                    let s = format!("{other:?}");
                    if s.len() > 300 {
                        format!("{}…", &s[..300])
                    } else {
                        s
                    }
                }
            };
            out.push((format!("{pre}{}", a.name), val));
        }
    }
    out
}

/// Channels to read for R, G, B, A (indices in the part's channel list).
struct Selection {
    part: usize,
    src: [Option<usize>; 4],
    alpha_from_grey: bool,
}

fn select(headers: &[Header], layer: Option<&str>) -> ReadResult<Selection> {
    let multi = headers.len() > 1;
    let pick = |part: usize, prefix: &str| -> Option<Selection> {
        let h = &headers[part];
        let mut comps: Vec<(String, usize)> = vec![];
        for (ci, c) in h.channels().iter().enumerate() {
            let (pre, comp) = split_name(&c.name);
            if pre == prefix {
                comps.push((comp.to_uppercase(), ci));
            }
        }
        if comps.is_empty() {
            return None;
        }
        let get = |k: &str| comps.iter().find(|(n, _)| n == k).map(|(_, i)| *i);
        for order in [&["R", "G", "B", "A"][..], &["R", "G", "B"], &["X", "Y", "Z"], &["U", "V"]] {
            if order.iter().all(|k| get(k).is_some()) {
                let mut src = [None; 4];
                for (j, k) in order.iter().enumerate() {
                    src[j] = get(k);
                }
                return Some(Selection { part, src, alpha_from_grey: false });
            }
        }
        // single channel (Z, depth, matte…)
        comps.sort();
        let c = comps[0].1;
        Some(Selection { part, src: [Some(c), Some(c), Some(c), None], alpha_from_grey: false })
    };
    if let Some(layer) = layer {
        for (i, h) in headers.iter().enumerate() {
            let pn = part_name(h);
            let mut prefixes: Vec<String> = h.channels().iter().map(|c| split_name(&c.name).0).collect();
            prefixes.dedup();
            for p in prefixes {
                if layer_id(i, pn.as_deref(), &p, multi) == layer {
                    if let Some(s) = pick(i, &p) {
                        return Ok(s);
                    }
                }
            }
        }
        return Err(crate::tf!("calque « {layer} » absent", "layer “{layer}” missing"));
    }
    // main layer: RGBA / RGB / shortest RGB layer / single channel
    let h = &headers[0];
    let names: Vec<String> = h.channels().iter().map(|c| c.name.clone()).collect();
    let find = |n: &str| names.iter().position(|x| x == n);
    if let (Some(r), Some(g), Some(b)) = (find("R"), find("G"), find("B")) {
        return Ok(Selection { part: 0, src: [Some(r), Some(g), Some(b), find("A")], alpha_from_grey: false });
    }
    let mut prefixes: Vec<String> = names.iter().map(|n| split_name(n).0).filter(|p| !p.is_empty()).collect();
    prefixes.sort_by_key(|p| p.len());
    prefixes.dedup();
    for p in &prefixes {
        let f = |c: &str| find(&format!("{p}.{c}"));
        if let (Some(r), Some(g), Some(b)) = (f("R"), f("G"), f("B")) {
            return Ok(Selection { part: 0, src: [Some(r), Some(g), Some(b), f("A")], alpha_from_grey: false });
        }
    }
    for k in ["A", "Y", "R", "G", "B"] {
        if let Some(i) = names.iter().position(|n| split_name(n).1.to_uppercase() == k) {
            return Ok(Selection { part: 0, src: [Some(i), Some(i), Some(i), None], alpha_from_grey: k == "A" });
        }
    }
    if !names.is_empty() {
        return Ok(Selection { part: 0, src: [Some(0), Some(0), Some(0), None], alpha_from_grey: false });
    }
    Err(crate::i18n::tr("aucun canal lisible").into())
}

/// Decodes the wanted planes (f32 or f16) and places them in the display window.
fn decode_planes(
    bytes: &[u8],
    layer: Option<&str>,
    threads: bool,
    as_f32: bool,
) -> ReadResult<(u32, u32, Vec<Vec<f32>>, Vec<Vec<u16>>, Selection, Vec<(usize, usize)>, (i64, i64, i64, i64, i64, i64))>
{
    let dec = Decoder::new(bytes)
        .map_err(|e| crate::tf!("EXR illisible : {e}", "unreadable EXR: {e}"))?
        .threads(if threads { Threads::Auto } else { Threads::Single });
    let headers: Vec<Header> = (0..dec.part_count()).filter_map(|i| dec.header(i).cloned()).collect();
    let sel = select(&headers, layer)?;
    let h = &headers[sel.part];
    let chans = h.channels().to_vec();
    let sizes =
        dec.plane_sizes(sel.part, 0, 0).map_err(|e| crate::tf!("EXR illisible : {e}", "unreadable EXR: {e}"))?;
    let dw = h.data_window().ok_or(crate::i18n::tr("EXR sans dataWindow"))?;
    let sw = h.display_window().unwrap_or(dw);
    check_size(dw.x_max as i64 - dw.x_min as i64 + 1, dw.y_max as i64 - dw.y_min as i64 + 1)?;
    check_size(sw.x_max as i64 - sw.x_min as i64 + 1, sw.y_max as i64 - sw.y_min as i64 + 1)?;
    let need: Vec<usize> = {
        let mut v: Vec<usize> = sel.src.iter().flatten().copied().collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let mut p32: Vec<Vec<f32>> = vec![vec![]; chans.len()];
    let mut p16: Vec<Vec<u16>> = vec![vec![]; chans.len()];
    for &c in &need {
        let n = sizes[c].0 * sizes[c].1;
        let uint = chans[c].sample_type == SampleType::U32;
        if as_f32 || uint {
            p32[c] = vec![0.0; n];
        } else {
            p16[c] = vec![0; n];
        }
    }
    {
        let mut sinks: Vec<ChannelSink> = vec![];
        let mut it32 = p32.iter_mut();
        let mut it16 = p16.iter_mut();
        for _ in 0..chans.len() {
            let a = it32.next().unwrap();
            let b = it16.next().unwrap();
            if !a.is_empty() {
                sinks.push(ChannelSink::f32(a));
            } else if !b.is_empty() {
                sinks.push(ChannelSink::f16(b));
            } else {
                sinks.push(ChannelSink::skip());
            }
        }
        dec.decode_part_into(sel.part, &mut sinks)
            .map_err(|e| crate::tf!("EXR illisible : {e}", "unreadable EXR: {e}"))?;
    }
    let (sx0, sy0, sx1, sy1) = (sw.x_min as i64, sw.y_min as i64, sw.x_max as i64, sw.y_max as i64);
    let (dx0, dy0, dx1, dy1) = (dw.x_min as i64, dw.y_min as i64, dw.x_max as i64, dw.y_max as i64);
    let (w, hh) = ((sx1 - sx0 + 1).max(1) as u32, (sy1 - sy0 + 1).max(1) as u32);
    let geo = (sx0, sy0, dx0, dy0, dx1 - dx0 + 1, dy1 - dy0 + 1);
    Ok((w, hh, p32, p16, sel, sizes, geo))
}

/// Fills an RGBA buffer (display window size) from the decoded planes.
fn interleave<T: Copy + Send + Sync>(
    w: u32,
    h: u32,
    geo: (i64, i64, i64, i64, i64, i64),
    sel: &Selection,
    sizes: &[(usize, usize)],
    get: &(dyn Fn(usize, usize) -> T + Sync),
    zero: T,
    one: T,
) -> Vec<T> {
    use rayon::prelude::*;
    let (sx0, sy0, dx0, dy0, dw, dh) = geo;
    let mut out = vec![zero; (w as usize) * (h as usize) * 4];
    let src = sel.src;
    let alpha_grey = sel.alpha_from_grey;
    out.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        let py = y as i64 + sy0 - dy0;
        if py < 0 || py >= dh {
            if src[3].is_none() && !alpha_grey {
                for x in 0..w as usize {
                    row[x * 4 + 3] = one;
                }
            }
            return;
        }
        for x in 0..w as usize {
            let px = x as i64 + sx0 - dx0;
            let o = x * 4;
            if px < 0 || px >= dw {
                if src[3].is_none() && !alpha_grey {
                    row[o + 3] = one;
                }
                continue;
            }
            for k in 0..4 {
                row[o + k] = match src[k] {
                    Some(c) => {
                        let (pw, ph) = sizes[c];
                        let (xx, yy) = if pw as i64 == dw && ph as i64 == dh {
                            (px as usize, py as usize)
                        } else {
                            ((px as usize * pw / dw as usize).min(pw - 1), (py as usize * ph / dh as usize).min(ph - 1))
                        };
                        get(c, yy * pw + xx)
                    }
                    None => {
                        if k == 3 && alpha_grey {
                            row[o]
                        } else if k == 3 {
                            one
                        } else {
                            zero
                        }
                    }
                };
            }
        }
    });
    out
}

/// Internal identifier of the "ContactSheet" AOV (mosaic of all layers), without the raw layers making up a
/// Cryptomatte (`CryptoObject00`…; Settings > A-B bar > Cryptomatte).
pub const CONTACT: &str = "#ContactSheet";
/// Same mosaic with the raw Cryptomatte layers (a distinct id: the cache keeps the two apart).
pub const CONTACT_RAW: &str = "#ContactSheet+raw";

/// ContactSheet identifier for the "show the raw Cryptomatte layers" setting.
pub fn contact_id(show_raw: bool) -> &'static str {
    if show_raw {
        CONTACT_RAW
    } else {
        CONTACT
    }
}

/// Either ContactSheet identifier.
pub fn is_contact(l: &str) -> bool {
    l == CONTACT || l == CONTACT_RAW
}

/// Layers of the ContactSheet mosaic, in order (that of the AOV menu): the main layer, the Cryptomatte views,
/// then the other layers of `layers_from_headers`, without the raw Cryptomatte layers unless `show_raw`.
pub fn contact_layers(headers: &[Header], show_raw: bool) -> Vec<String> {
    let layers = layers_from_headers(headers);
    let crypto = crate::cryptomatte::names(headers);
    if crypto.is_empty() {
        return layers;
    }
    let names: Vec<&str> = if show_raw { vec![] } else { crypto.iter().map(String::as_str).collect() };
    let mut out: Vec<String> = layers.first().cloned().into_iter().collect();
    out.extend(crypto.iter().map(|n| crate::cryptomatte::layer_id(n)));
    out.extend(layers.into_iter().skip(1).filter(|l| !crate::cryptomatte::is_raw_layer(l, &names)));
    out
}

/// Display name of a layer. A Cryptomatte view is marked (`◆ CryptoObject`), so it isn't mistaken for the raw
/// layer of the same name (the preview some renderers write).
pub fn layer_label(l: &str) -> String {
    if is_contact(l) {
        "ContactSheet".into()
    } else if let Some(name) = crate::cryptomatte::layer_name(l) {
        format!("◆ {name}")
    } else if l.is_empty() {
        "RGBA".into()
    } else {
        l.into()
    }
}

/// Mosaic grid for n layers: (columns, rows).
pub fn contact_grid(n: usize) -> (usize, usize) {
    let n = n.max(1);
    let cols = (n as f64).sqrt().ceil() as usize;
    (cols, n.div_ceil(cols))
}

/// Placement of the ContactSheet thumbnails on a `w`×`h` mosaic (the image size): every thumbnail keeps the image
/// ratio (never stretched), the thumbnails touch each other and the whole grid is centered, the rest stays black.
/// The mosaic has the image ratio, so the square-ish `contact_grid` already gives the largest thumbnails.
/// Shared by `contact_f32` (pixels) and the viewer (AOV names, tile borders) so both always match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactLayout {
    pub cols: usize,
    pub rows: usize,
    /// Thumbnail size, in mosaic pixels.
    pub tw: usize,
    pub th: usize,
    /// Top left corner of the grid.
    pub x0: usize,
    pub y0: usize,
}

impl ContactLayout {
    pub fn new(n: usize, w: usize, h: usize) -> Self {
        let (cols, rows) = contact_grid(n);
        let (w, h) = (w.max(1), h.max(1));
        let (cw, ch) = ((w / cols).max(1), (h / rows).max(1));
        // fit the image ratio in a cell: limited by the cell width or by its height
        let (tw, th) = if cw * h <= ch * w {
            (cw, ((cw * h + w / 2) / w).clamp(1, ch))
        } else {
            (((ch * w + h / 2) / h).clamp(1, cw), ch)
        };
        let (x0, y0) = (w.saturating_sub(cols * tw) / 2, h.saturating_sub(rows * th) / 2);
        Self { cols, rows, tw, th, x0, y0 }
    }

    /// Top left corner of thumbnail `k` (left to right, then top to bottom).
    pub fn tile(&self, k: usize) -> (usize, usize) {
        (self.x0 + (k % self.cols) * self.tw, self.y0 + (k / self.cols) * self.th)
    }
}

/// Mosaic of all layers at the image size (like Nuke's LayerContactSheet),
/// in `contact_layers` order, left to right then top to bottom.
/// Channels are decoded in batches to limit memory.
fn contact_f32(bytes: &[u8], threads: bool, show_raw: bool) -> ReadResult<(u32, u32, Vec<f32>)> {
    use rayon::prelude::*;
    let dec = Decoder::new(bytes)
        .map_err(|e| crate::tf!("EXR illisible : {e}", "unreadable EXR: {e}"))?
        .threads(if threads { Threads::Auto } else { Threads::Single });
    let headers: Vec<Header> = (0..dec.part_count()).filter_map(|i| dec.header(i).cloned()).collect();
    let layers = contact_layers(&headers, show_raw);
    // one tile per layer; the Cryptomatte views are decoded apart (no selection of channels)
    let sels: Vec<Option<Selection>> = layers
        .iter()
        .map(|l| if crate::cryptomatte::layer_name(l).is_some() { None } else { select(&headers, Some(l)).ok() })
        .collect();
    let h0 = headers.first().ok_or(crate::i18n::tr("aucun canal lisible"))?;
    let dw0 = h0.data_window().ok_or(crate::i18n::tr("EXR sans dataWindow"))?;
    let sw0 = h0.display_window().unwrap_or(dw0);
    check_size(sw0.x_max as i64 - sw0.x_min as i64 + 1, sw0.y_max as i64 - sw0.y_min as i64 + 1)?;
    let (w, h) = (
        (sw0.x_max as i64 - sw0.x_min as i64 + 1).max(1) as usize,
        (sw0.y_max as i64 - sw0.y_min as i64 + 1).max(1) as usize,
    );
    let lay = ContactLayout::new(sels.len(), w, h);
    let (tw, th) = (lay.tw, lay.th);
    let mut out = vec![0f32; w * h * 4];
    for px in out.as_chunks_mut::<4>().0.iter_mut() {
        px[3] = 1.0;
    }
    for part in 0..headers.len() {
        let idx: Vec<usize> = (0..sels.len()).filter(|&k| sels[k].as_ref().is_some_and(|s| s.part == part)).collect();
        if idx.is_empty() {
            continue;
        }
        let hd = &headers[part];
        let chans = hd.channels().to_vec();
        let sizes =
            dec.plane_sizes(part, 0, 0).map_err(|e| crate::tf!("EXR illisible : {e}", "unreadable EXR: {e}"))?;
        let Some(dw) = hd.data_window() else { continue };
        let sw = hd.display_window().unwrap_or(dw);
        check_size(dw.x_max as i64 - dw.x_min as i64 + 1, dw.y_max as i64 - dw.y_min as i64 + 1)?;
        let (sx0, sy0) = (sw.x_min as i64, sw.y_min as i64);
        let (dx0, dy0, dww, dwh) = (
            dw.x_min as i64,
            dw.y_min as i64,
            (dw.x_max as i64 - dw.x_min as i64 + 1),
            (dw.y_max as i64 - dw.y_min as i64 + 1),
        );
        let (pw_all, ph_all) = ((sw.x_max as i64 - sx0 + 1).max(1) as f64, (sw.y_max as i64 - sy0 + 1).max(1) as f64);
        // batches of at most 8 channels
        let mut batches: Vec<Vec<usize>> = vec![];
        let mut cur: Vec<usize> = vec![];
        let mut nch = 0;
        for &k in &idx {
            let Some(s) = &sels[k] else { continue };
            let c: Vec<usize> = s.src.iter().flatten().copied().collect();
            if nch + c.len() > 8 && !cur.is_empty() {
                batches.push(std::mem::take(&mut cur));
                nch = 0;
            }
            nch += c.len();
            cur.push(k);
        }
        batches.push(cur);
        for batch in batches {
            let mut need: Vec<usize> =
                batch.iter().filter_map(|&k| sels[k].as_ref()).flat_map(|s| s.src.iter().flatten().copied()).collect();
            need.sort_unstable();
            need.dedup();
            let mut p32: Vec<Vec<f32>> = vec![vec![]; chans.len()];
            let mut p16: Vec<Vec<u16>> = vec![vec![]; chans.len()];
            for &c in &need {
                let n = sizes[c].0 * sizes[c].1;
                if chans[c].sample_type == SampleType::U32 {
                    p32[c] = vec![0.0; n];
                } else {
                    p16[c] = vec![0; n];
                }
            }
            {
                let mut sinks: Vec<ChannelSink> = vec![];
                for (a, b) in p32.iter_mut().zip(p16.iter_mut()) {
                    if !a.is_empty() {
                        sinks.push(ChannelSink::f32(a));
                    } else if !b.is_empty() {
                        sinks.push(ChannelSink::f16(b));
                    } else {
                        sinks.push(ChannelSink::skip());
                    }
                }
                dec.decode_part_into(part, &mut sinks)
                    .map_err(|e| crate::tf!("EXR illisible : {e}", "unreadable EXR: {e}"))?;
            }
            let get = |c: usize, i: usize| -> f32 {
                if !p16[c].is_empty() {
                    f16::from_bits(p16[c][i]).to_f32()
                } else {
                    p32[c][i]
                }
            };
            for &k in &batch {
                let Some(sel) = &sels[k] else { continue };
                let (ox, oy) = lay.tile(k);
                out.par_chunks_mut(w * 4).enumerate().skip(oy).take(th.min(h - oy)).for_each(|(y, line)| {
                    let ty = y - oy;
                    let py = ((ty as f64 + 0.5) * ph_all / th as f64) as i64 + sy0 - dy0;
                    for tx in 0..tw.min(w - ox) {
                        let o = (ox + tx) * 4;
                        let px = ((tx as f64 + 0.5) * pw_all / tw as f64) as i64 + sx0 - dx0;
                        if px < 0 || py < 0 || px >= dww || py >= dwh {
                            line[o..o + 4].copy_from_slice(&[0.0, 0.0, 0.0, 1.0]);
                            continue;
                        }
                        for j in 0..4 {
                            line[o + j] = match sel.src[j] {
                                Some(c) => {
                                    let (pw, ph) = sizes[c];
                                    let (xx, yy) = if pw as i64 == dww && ph as i64 == dwh {
                                        (px as usize, py as usize)
                                    } else {
                                        (
                                            (px as usize * pw / dww as usize).min(pw - 1),
                                            (py as usize * ph / dwh as usize).min(ph - 1),
                                        )
                                    };
                                    get(c, yy * pw + xx)
                                }
                                None => {
                                    if j == 3 {
                                        1.0
                                    } else {
                                        0.0
                                    }
                                }
                            };
                        }
                    }
                });
            }
        }
    }
    // Cryptomatte views: their false colors, back to linear (the mosaic goes through the view transform)
    for (k, l) in layers.iter().enumerate() {
        let Some(name) = crate::cryptomatte::layer_name(l) else { continue };
        let Ok(f) = crate::cryptomatte::decode(bytes, name, None, threads) else { continue };
        let Pixels::U8(px) = &f.pixels else { continue };
        let (fw, fh) = (f.w as usize, f.h as usize);
        let lut: Vec<f32> = (0..256).map(|v| crate::cryptomatte::srgb_to_linear(v as f32 / 255.0)).collect();
        let (ox, oy) = lay.tile(k);
        out.par_chunks_mut(w * 4).enumerate().skip(oy).take(th.min(h - oy)).for_each(|(y, line)| {
            let sy = (((y - oy) as f64 + 0.5) * fh as f64 / th as f64) as usize;
            for tx in 0..tw.min(w - ox) {
                let sx = ((tx as f64 + 0.5) * fw as f64 / tw as f64) as usize;
                let i = (sy.min(fh - 1) * fw + sx.min(fw - 1)) * 4;
                let o = (ox + tx) * 4;
                line[o..o + 3].copy_from_slice(&[
                    lut[px[i] as usize],
                    lut[px[i + 1] as usize],
                    lut[px[i + 2] as usize],
                ]);
                line[o + 3] = 1.0;
            }
        });
    }
    Ok((w as u32, h as u32, out))
}

pub fn decode_exr(bytes: &[u8], layer: Option<&str>, threads: bool) -> ReadResult<Frame> {
    if let Some(name) = layer.and_then(crate::cryptomatte::layer_name) {
        return crate::cryptomatte::decode(bytes, name, None, threads);
    }
    if let Some(l) = layer.filter(|l| is_contact(l)) {
        let (w, h, f) = contact_f32(bytes, threads, l == CONTACT_RAW)?;
        let px: Vec<u16> = f.iter().map(|v| f16::from_f32(*v).to_bits()).collect();
        return Ok(Frame { w, h, pixels: Pixels::F16(px), alpha_varies: false, baked: false });
    }
    let (w, h, p32, p16, sel, sizes, geo) = decode_planes(bytes, layer, threads, false)?;
    let get = |c: usize, i: usize| -> u16 {
        if !p16[c].is_empty() {
            p16[c][i]
        } else {
            f16::from_f32(p32[c][i]).to_bits()
        }
    };
    // no alpha channel: RGB only in the cache (alpha = 1 everywhere)
    let no_alpha = sel.src[3].is_none() && !sel.alpha_from_grey;
    if no_alpha {
        if let Some(px) = rgb_f16_direct(w, h, geo, &sel, &sizes, &p16) {
            return Ok(Frame { w, h, pixels: Pixels::Rgb16(px), alpha_varies: false, baked: false });
        }
    } else if let Some((px, alpha_varies)) = interleave_f16_direct(w, h, geo, &sel, &sizes, &p16) {
        return Ok(Frame { w, h, pixels: Pixels::F16(px), alpha_varies, baked: false });
    }
    let px = interleave(w, h, geo, &sel, &sizes, &get, 0u16, f16::ONE.to_bits());
    if no_alpha {
        let rgb: Vec<u16> = px.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        return Ok(Frame { w, h, pixels: Pixels::Rgb16(rgb), alpha_varies: false, baked: false });
    }
    let alpha_varies = px.par_chunks(4 * 4096).any(|b| b.as_chunks::<4>().0.iter().any(|p| alpha_low(p[3])));
    Ok(Frame { w, h, pixels: Pixels::F16(px), alpha_varies, baked: false })
}

/// Smallest positive f16 pattern whose value reaches 0.98 (threshold for "alpha is not opaque").
const ALPHA_OPAQUE_BITS: u16 = 0x3BD8;

/// f16 alpha < 0.98, tested on the bits (no float conversion); NaN = false, like the float comparison.
#[inline]
fn alpha_low(a: u16) -> bool {
    let mag = a & 0x7FFF;
    if mag > 0x7C00 {
        return false;
    }
    (a & 0x8000) != 0 || a < ALPHA_OPAQUE_BITS
}

/// Like `interleave_f16_direct`, for an image without alpha: RGB only.
fn rgb_f16_direct(
    w: u32,
    h: u32,
    geo: (i64, i64, i64, i64, i64, i64),
    sel: &Selection,
    sizes: &[(usize, usize)],
    p16: &[Vec<u16>],
) -> Option<Vec<u16>> {
    let (sx0, sy0, dx0, dy0, dw, dh) = geo;
    let (wu, hu) = (w as usize, h as usize);
    if sx0 != dx0 || sy0 != dy0 || dw != w as i64 || dh != h as i64 {
        return None;
    }
    let mut src: [&[u16]; 3] = [&[]; 3];
    for k in 0..3 {
        let c = sel.src[k]?;
        if sizes[c] != (wu, hu) || p16[c].len() != wu * hu {
            return None;
        }
        src[k] = p16[c].as_slice();
    }
    let mut out = vec![0u16; wu * hu * 3];
    const ROWS: usize = 16;
    out.par_chunks_mut(wu * 3 * ROWS).enumerate().for_each(|(bi, blk)| {
        let base = bi * wu * ROWS;
        for (i, o) in blk.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            o[0] = src[0][base + i];
            o[1] = src[1][base + i];
            o[2] = src[2][base + i];
        }
    });
    Some(out)
}

/// Common case (data = display windows, full-resolution f16 planes): direct copy of the planes
/// into the RGBA buffer, alpha tested on the way. 3 to 4× faster than the general path.
fn interleave_f16_direct(
    w: u32,
    h: u32,
    geo: (i64, i64, i64, i64, i64, i64),
    sel: &Selection,
    sizes: &[(usize, usize)],
    p16: &[Vec<u16>],
) -> Option<(Vec<u16>, bool)> {
    let (sx0, sy0, dx0, dy0, dw, dh) = geo;
    let (wu, hu) = (w as usize, h as usize);
    if sx0 != dx0 || sy0 != dy0 || dw != w as i64 || dh != h as i64 {
        return None;
    }
    let mut src: [Option<&[u16]>; 4] = [None; 4];
    for k in 0..4 {
        if let Some(c) = sel.src[k] {
            if sizes[c] != (wu, hu) || p16[c].len() != wu * hu {
                return None;
            }
            src[k] = Some(p16[c].as_slice());
        }
    }
    let one = f16::ONE.to_bits();
    let alpha_grey = sel.alpha_from_grey;
    let mut out = vec![0u16; wu * hu * 4];
    const ROWS: usize = 16;
    let low = out
        .par_chunks_mut(wu * 4 * ROWS)
        .enumerate()
        .map(|(bi, blk)| {
            let base = bi * wu * ROWS;
            for k in 0..3 {
                if let Some(pl) = src[k] {
                    for (i, o) in blk.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        o[k] = pl[base + i];
                    }
                }
            }
            match (src[3], alpha_grey) {
                (Some(pl), _) => {
                    for (i, o) in blk.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        o[3] = pl[base + i];
                    }
                }
                (None, true) => {
                    for o in blk.as_chunks_mut::<4>().0.iter_mut() {
                        o[3] = o[0];
                    }
                }
                (None, false) => {
                    for o in blk.as_chunks_mut::<4>().0.iter_mut() {
                        o[3] = one;
                    }
                }
            }
            blk.as_chunks::<4>().0.iter().any(|p| alpha_low(p[3]))
        })
        .reduce(|| false, |a, b| a || b);
    Some((out, low))
}

/// Source values as f32 (color picker).
pub fn read_exr_f32(path: &Path, layer: Option<&str>) -> ReadResult<(u32, u32, Vec<f32>)> {
    let bytes = read_file(path)?;
    if let Some(l) = layer.filter(|l| is_contact(l)) {
        return contact_f32(&bytes, true, l == CONTACT_RAW);
    }
    if let Some(name) = layer.and_then(crate::cryptomatte::layer_name) {
        return crate::cryptomatte::decode_f32(&bytes, name);
    }
    let (w, h, p32, _p16, sel, sizes, geo) = decode_planes(&bytes, layer, true, true)?;
    let get = |c: usize, i: usize| -> f32 { p32[c][i] };
    let px = interleave(w, h, geo, &sel, &sizes, &get, 0f32, 1f32);
    Ok((w, h, px))
}

// ------------------------------------------------------------------ JPG / PNG / TIFF

/// Half-float bits of each 16-bit integer value (65535 = 1): 16-bit images are read without going through f32.
fn half_of_u16() -> &'static [u16] {
    static T: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
    T.get_or_init(|| (0..=u16::MAX).map(|v| f16::from_f32(v as f32 / 65535.0).to_bits()).collect())
}

/// Interleaved 16-bit integers, `spp` per pixel, starting with grey (`nc` = 1), RGB (3) or RGBA (4): half-float frame,
/// without an alpha when the source has none.
fn frame_from_u16(w: u32, h: u32, v: &[u16], nc: usize, spp: usize) -> Frame {
    let half = half_of_u16();
    let at = |x: u16| half[x as usize];
    let px = v.chunks_exact(spp);
    let (pixels, alpha_varies) = match nc {
        1 => (Pixels::Rgb16(px.flat_map(|p| [at(p[0]); 3]).collect()), false),
        3 if spp == 3 => (Pixels::Rgb16(v.iter().map(|x| at(*x)).collect()), false),
        3 => (Pixels::Rgb16(px.flat_map(|p| [at(p[0]), at(p[1]), at(p[2])]).collect()), false),
        _ => {
            // same threshold as the other formats: an alpha of 0.98 is opaque
            let varies = px.clone().any(|p| (p[3] as f32 / 65535.0) < 0.98);
            (Pixels::F16(px.flat_map(|p| [at(p[0]), at(p[1]), at(p[2]), at(p[3])]).collect()), varies)
        }
    };
    Frame { w, h, pixels, alpha_varies, baked: false }
}

pub fn decode_ldr(bytes: &[u8]) -> ReadResult<Frame> {
    let img =
        image::load_from_memory(bytes).map_err(|e| crate::tf!("image illisible : {e}", "unreadable image: {e}"))?;
    let (w, h) = (img.width(), img.height());
    use image::DynamicImage as D;
    match img {
        D::ImageRgb8(_) | D::ImageRgba8(_) | D::ImageLuma8(_) | D::ImageLumaA8(_) => {
            let has_alpha = img.color().has_alpha();
            let px = img.into_rgba8().into_raw();
            let alpha_varies = has_alpha && px.as_chunks::<4>().0.iter().any(|p| p[3] < 250);
            Ok(Frame { w, h, pixels: Pixels::U8(px), alpha_varies, baked: false })
        }
        D::ImageLuma16(i) => Ok(frame_from_u16(w, h, i.as_raw(), 1, 1)),
        D::ImageRgb16(i) => Ok(frame_from_u16(w, h, i.as_raw(), 3, 3)),
        D::ImageRgba16(i) => Ok(frame_from_u16(w, h, i.as_raw(), 4, 4)),
        _ => {
            let has_alpha = img.color().has_alpha();
            let f = img.into_rgba32f().into_raw();
            let px: Vec<u16> = f.iter().map(|v| f16::from_f32(*v).to_bits()).collect();
            let alpha_varies = has_alpha && f.as_chunks::<4>().0.iter().any(|p| p[3] < 0.98);
            Ok(Frame { w, h, pixels: Pixels::F16(px), alpha_varies, baked: false })
        }
    }
}

/// Samples of a TIFF as they are in the file.
struct TiffSamples {
    w: u32,
    h: u32,
    /// components used per pixel
    nc: usize,
    /// 0 grey, 1 grey + alpha, 2 RGB, 3 RGBA, 4 CMYK, 5 CMYK + alpha
    kind: u8,
    img: tiff::decoder::DecodingResult,
}

fn tiff_samples(bytes: &[u8]) -> ReadResult<TiffSamples> {
    use tiff::decoder::{Decoder, Limits};
    use tiff::ColorType as C;
    let mut dec = Decoder::new(std::io::Cursor::new(bytes))
        .map_err(|e| crate::tf!("TIFF illisible : {e}", "unreadable TIFF: {e}"))?
        .with_limits(Limits::unlimited());
    let (w, h) = dec.dimensions().map_err(|e| crate::tf!("TIFF illisible : {e}", "unreadable TIFF: {e}"))?;
    check_size(w as i64, h as i64)?;
    let ct = dec.colortype().map_err(|e| crate::tf!("TIFF illisible : {e}", "unreadable TIFF: {e}"))?;
    let (nc, kind) = match ct {
        C::Gray(_) => (1, 0),
        C::GrayA(_) => (2, 1),
        C::RGB(_) => (3, 2),
        C::RGBA(_) => (4, 3),
        C::CMYK(_) => (4, 4),
        C::CMYKA(_) => (5, 5),
        other => {
            return Err(crate::tf!(
                "TIFF : type de couleur non géré ({other:?})",
                "TIFF: unsupported colour type ({other:?})"
            ))
        }
    };
    let img = dec.read_image().map_err(|e| crate::tf!("TIFF illisible : {e}", "unreadable TIFF: {e}"))?;
    Ok(TiffSamples { w, h, nc, kind, img })
}

/// TIFF via the `tiff` decoder: 8/16/32-bit integers, 16/32/64-bit floats, grey / RGB / RGBA / CMYK.
/// Returns (w, h, RGBA f32, float?, alpha?).
pub fn tiff_rgba_f32(bytes: &[u8]) -> ReadResult<(u32, u32, Vec<f32>, bool, bool)> {
    tiff_to_f32(tiff_samples(bytes)?)
}

fn tiff_to_f32(TiffSamples { w, h, nc, kind, img }: TiffSamples) -> ReadResult<(u32, u32, Vec<f32>, bool, bool)> {
    use tiff::decoder::DecodingResult as R;
    let (v, is_float): (Vec<f32>, bool) = match img {
        R::U8(v) => (v.iter().map(|x| *x as f32 / 255.0).collect(), false),
        R::U16(v) => (v.iter().map(|x| *x as f32 / 65535.0).collect(), false),
        R::U32(v) => (v.iter().map(|x| (*x as f64 / u32::MAX as f64) as f32).collect(), false),
        R::U64(v) => (v.iter().map(|x| (*x as f64 / u64::MAX as f64) as f32).collect(), false),
        R::I8(v) => (v.iter().map(|x| (*x as f32 / 127.0).max(0.0)).collect(), false),
        R::I16(v) => (v.iter().map(|x| (*x as f32 / 32767.0).max(0.0)).collect(), false),
        R::I32(v) => (v.iter().map(|x| (*x as f64 / i32::MAX as f64).max(0.0) as f32).collect(), false),
        R::F16(v) => (v.iter().map(|x| x.to_f32()).collect(), true),
        R::F32(v) => (v, true),
        R::F64(v) => (v.iter().map(|x| *x as f32).collect(), true),
        #[allow(unreachable_patterns)]
        _ => return Err(crate::i18n::tr("TIFF : format d'échantillons non géré").into()),
    };
    let n = (w as usize) * (h as usize);
    // the decoder may return more samples per pixel (extra channels): go by the size
    let spp = v.len().checked_div(n).map_or(nc, |s| s.max(nc));
    if v.len() < n * nc {
        return Err(crate::i18n::tr("TIFF : données incomplètes").into());
    }
    let mut out = vec![0f32; n * 4];
    for i in 0..n {
        let p = &v[i * spp..i * spp + nc];
        let o = &mut out[i * 4..i * 4 + 4];
        match kind {
            0 => {}
            1 => o.copy_from_slice(&[p[0], p[0], p[0], p[1]]),
            2 => o.copy_from_slice(&[p[0], p[1], p[2], 1.0]),
            3 => o.copy_from_slice(&[p[0], p[1], p[2], p[3]]),
            _ => {
                let k = 1.0 - p[3];
                let a = if kind == 5 { p[4] } else { 1.0 };
                o.copy_from_slice(&[(1.0 - p[0]) * k, (1.0 - p[1]) * k, (1.0 - p[2]) * k, a]);
            }
        }
        if kind == 0 {
            o.copy_from_slice(&[p[0], p[0], p[0], 1.0]);
        }
    }
    Ok((w, h, out, is_float, kind == 1 || kind == 3 || kind == 5))
}

/// Bits per sample of a TIFF (header only).
fn tiff_bits(bytes: &[u8]) -> u32 {
    let Ok(mut d) = tiff::decoder::Decoder::new(std::io::Cursor::new(bytes)) else { return 16 };
    d.get_tag_u32_vec(tiff::tags::Tag::BitsPerSample).ok().and_then(|v| v.into_iter().max()).unwrap_or(8)
}

/// Float TIFF (16/32/64-bit)? Reads only the header.
pub fn tiff_is_float(path: &Path) -> bool {
    let Ok(f) = std::fs::File::open(path) else { return false };
    let Ok(mut d) = tiff::decoder::Decoder::new(std::io::BufReader::new(f)) else { return false };
    d.get_tag_u32_vec(tiff::tags::Tag::SampleFormat).map(|v| v.first() == Some(&3)).unwrap_or(false)
}

/// (bits per sample, float?) of a TIFF, header only.
fn tiff_format(bytes: &[u8]) -> (u32, bool) {
    let Ok(mut d) = tiff::decoder::Decoder::new(std::io::Cursor::new(bytes)) else { return (16, false) };
    let bits = d.get_tag_u32_vec(tiff::tags::Tag::BitsPerSample).ok().and_then(|v| v.into_iter().max()).unwrap_or(8);
    let float = d.get_tag_u32_vec(tiff::tags::Tag::SampleFormat).map(|v| v.first() == Some(&3)).unwrap_or(false);
    (bits, float)
}

pub fn decode_tiff(bytes: &[u8]) -> ReadResult<Frame> {
    // 8-bit TIFF: direct 8-bit decoding, 5× faster than going through float
    let (bits, float) = tiff_format(bytes);
    if bits <= 8 && !float {
        if let Ok((w, h)) = tiff::decoder::Decoder::new(std::io::Cursor::new(bytes)).and_then(|mut d| d.dimensions()) {
            check_size(w as i64, h as i64)?;
        }
        if let Ok(f) = decode_ldr(bytes) {
            if matches!(f.pixels, Pixels::U8(_)) {
                return Ok(f);
            }
        }
    }
    let s = tiff_samples(bytes)?;
    // 16-bit integers: directly to half floats
    if let (tiff::decoder::DecodingResult::U16(v), 0 | 2 | 3) = (&s.img, s.kind) {
        let n = s.w as usize * s.h as usize;
        // the decoder may return more samples per pixel (extra channels): go by the size
        let spp = v.len().checked_div(n).unwrap_or(0);
        if spp >= s.nc && v.len() == n * spp {
            return Ok(frame_from_u16(s.w, s.h, v, s.nc, spp));
        }
    }
    let (w, h, f, is_float, has_alpha) = tiff_to_f32(s)?;
    let alpha_varies = has_alpha && f.as_chunks::<4>().0.iter().any(|p| p[3] < 0.98);
    // never deeper than the source: an 8-bit TIFF stays 8-bit (half the memory)
    if !is_float && tiff_bits(bytes) <= 8 {
        let px: Vec<u8> = f.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
        return Ok(Frame { w, h, pixels: Pixels::U8(px), alpha_varies, baked: false });
    }
    let px: Vec<u16> = f.iter().map(|v| f16::from_f32(*v).to_bits()).collect();
    Ok(Frame { w, h, pixels: Pixels::F16(px), alpha_varies, baked: false })
}

/// Source values as f32 of any image (color picker).
pub fn read_source_f32(path: &Path, layer: Option<&str>) -> ReadResult<(u32, u32, Vec<f32>, bool)> {
    if ext_lower(path) == "exr" {
        let (w, h, px) = read_exr_f32(path, layer)?;
        return Ok((w, h, px, true));
    }
    let bytes = read_file(path)?;
    let e = ext_lower(path);
    if e == "tif" || e == "tiff" {
        if let Ok((w, h, px, fl, _)) = tiff_rgba_f32(&bytes) {
            return Ok((w, h, px, fl));
        }
    }
    let img =
        image::load_from_memory(&bytes).map_err(|e| crate::tf!("image illisible : {e}", "unreadable image: {e}"))?;
    let is_float = !matches!(
        img,
        image::DynamicImage::ImageRgb8(_)
            | image::DynamicImage::ImageRgba8(_)
            | image::DynamicImage::ImageLuma8(_)
            | image::DynamicImage::ImageLumaA8(_)
    );
    let (w, h) = (img.width(), img.height());
    let px = img.into_rgba32f().into_raw();
    Ok((w, h, px, is_float))
}

#[cfg(test)]
mod tiff_tests {
    use super::*;
    use tiff::encoder::{colortype, TiffEncoder, TiffValue};

    /// A 3×2 TIFF of `v`, read like a dropped file.
    fn read<C: colortype::ColorType>(v: &[C::Inner]) -> Frame
    where
        [C::Inner]: TiffValue,
    {
        let mut bytes = std::io::Cursor::new(vec![]);
        TiffEncoder::new(&mut bytes).unwrap().write_image::<C>(3, 2, v).unwrap();
        let f = decode_image(bytes.get_ref(), Path::new("a.tif"), None, false).unwrap();
        assert_eq!((f.w, f.h), (3, 2));
        f
    }

    fn near(got: [f32; 4], want: [f32; 4]) {
        assert!((0..4).all(|k| (got[k] - want[k]).abs() < 1e-3), "{got:?} != {want:?}");
    }

    /// Integers and floats of each depth, with the alpha only where the file has one. The 16-bit integers are in
    /// `sixteen_bit_images_match_the_f32_path`.
    #[test]
    fn tiff_depths_and_alpha() {
        let v8: Vec<u8> = (0..18).map(|i| i * 15).collect();
        let f = read::<colortype::RGB8>(&v8);
        assert!(matches!(f.pixels, Pixels::U8(_)) && !f.alpha_varies);
        near(f.pixel(2, 1), [225.0 / 255.0, 240.0 / 255.0, 1.0, 1.0]);

        let v8: Vec<u8> = (0..24).map(|i| i * 11).collect();
        let f = read::<colortype::RGBA8>(&v8);
        assert!(f.alpha_varies);
        near(f.pixel(1, 0), [44.0 / 255.0, 55.0 / 255.0, 66.0 / 255.0, 77.0 / 255.0]);

        // above 1 and negative values stay
        let v32: Vec<f32> = (0..18).map(|i| i as f32 - 2.0).collect();
        let f = read::<colortype::RGB32Float>(&v32);
        assert!(!f.alpha_varies);
        near(f.pixel(0, 0), [-2.0, -1.0, 0.0, 1.0]);
        near(f.pixel(2, 1), [13.0, 14.0, 15.0, 1.0]);

        let v32: Vec<u32> = (0..6).map(|i| u32::MAX / 5 * i).collect();
        let f = read::<colortype::Gray32>(&v32);
        near(f.pixel(1, 1), [0.8, 0.8, 0.8, 1.0]);
    }

    /// Cut or damaged file: an error, never a crash.
    #[test]
    fn damaged_tiff_is_an_error() {
        let mut bytes = std::io::Cursor::new(vec![]);
        TiffEncoder::new(&mut bytes).unwrap().write_image::<colortype::RGB8>(3, 2, &[7; 18]).unwrap();
        let bytes = bytes.into_inner();
        for n in [4, 12, bytes.len() / 2] {
            assert!(decode_image(&bytes[..n], Path::new("a.tif"), None, false).is_err(), "{n} bytes");
        }
    }
}

#[cfg(test)]
mod alpha_tests {
    #[test]
    fn alpha_bits_match_float() {
        for b in 0..=u16::MAX {
            let f = half::f16::from_bits(b).to_f32();
            assert_eq!(super::alpha_low(b), f < 0.98, "bits {b:#06x} = {f}");
        }
    }
}

#[cfg(test)]
mod hdr_tests {
    use super::*;
    #[test]
    fn hdr_float() {
        // 2×1 Radiance image: a value above 1 must stay above 1 (half floats)
        let px = [image::Rgb([2.5f32, 0.5, 0.25]), image::Rgb([0.1, 0.2, 0.3])];
        let mut bytes = vec![];
        image::codecs::hdr::HdrEncoder::new(&mut bytes).encode(&px, 2, 1).unwrap();
        let f = decode_image(&bytes, Path::new("x.hdr"), None, false).unwrap();
        assert_eq!((f.w, f.h), (2, 1));
        let Pixels::F16(v) = &f.pixels else { panic!("HDR expected in half floats") };
        let r = f16::from_bits(v[0]).to_f32();
        assert!((r - 2.5).abs() < 0.05, "{r}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 16-bit PNG and TIFF read straight to half floats: the values of the f32 path, without an alpha the source
    /// doesn't have.
    #[test]
    fn sixteen_bit_images_match_the_f32_path() {
        use image::{ExtendedColorType as C, ImageEncoder};
        let (w, h) = (33u32, 7u32);
        for (color, nc) in [(C::L16, 1usize), (C::La16, 2), (C::Rgb16, 3), (C::Rgba16, 4)] {
            let v: Vec<u16> = (0..w as usize * h as usize * nc).map(|i| (i * 7919 % 65536) as u16).collect();
            let raw: Vec<u8> = v.iter().flat_map(|x| x.to_ne_bytes()).collect();
            let mut png = vec![];
            image::codecs::png::PngEncoder::new(&mut png).write_image(&raw, w, h, color).unwrap();
            let mut files = vec![("png", png)];
            if nc != 2 {
                let mut tif = std::io::Cursor::new(vec![]);
                image::codecs::tiff::TiffEncoder::new(&mut tif).write_image(&raw, w, h, color).unwrap();
                files.push(("tif", tif.into_inner()));
            }
            for (ext, bytes) in files {
                let f = decode_image(&bytes, Path::new(&format!("a.{ext}")), None, false).unwrap();
                let alpha = nc == 2 || nc == 4;
                assert_eq!(matches!(f.pixels, Pixels::Rgb16(_)), !alpha, "{ext} {color:?}");
                assert_eq!((f.w, f.h, f.alpha_varies), (w, h, alpha));
                let want = image::load_from_memory(&bytes).unwrap().into_rgba32f().into_raw();
                for (i, p) in want.chunks(4).enumerate() {
                    let got = f.pixel(i as u32 % w, i as u32 / w);
                    assert_eq!(got, [0, 1, 2, 3].map(|k| f16::from_f32(p[k]).to_f32()), "{ext} {color:?}, pixel {i}");
                }
            }
        }
    }

    /// A row of a video image has the values of its pixels read one by one.
    #[test]
    fn yuv_row_matches_the_pixels() {
        let (w, h) = (14u32, 10u32);
        let plane = |w: u32, h: u32, k: u32| (0..w * h).map(|i| ((i * 37 + k * 91) % 256) as u8).collect::<Vec<u8>>();
        for (cw, ch, full) in [(7, 5, false), (7, 10, true), (14, 10, false)] {
            let (y, u, v) = (plane(w, h, 0), plane(cw, ch, 1), plane(cw, ch, 2));
            let yuv = Yuv::new(&y, &u, &v, w, h, cw, ch, 0.2126, 0.0722, full);
            for y in 0..h {
                for (x, got) in yuv.row(w, h, y).into_iter().enumerate() {
                    let want = yuv.rgb(w, h, x as u32, y);
                    assert!((0..3).all(|k| (got[k] - want[k]).abs() < 1e-4), "{x},{y}: {got:?} != {want:?}");
                }
            }
        }
    }

    #[test]
    fn reads_webp() {
        // 3×2 lossless WebP with a varying alpha
        let mut rgba = vec![];
        for i in 0..6u8 {
            rgba.extend([i * 40, 255 - i * 40, 7, if i == 0 { 0 } else { 255 }]);
        }
        let mut bytes = vec![];
        image::codecs::webp::WebPEncoder::new_lossless(&mut bytes)
            .encode(&rgba, 3, 2, image::ExtendedColorType::Rgba8)
            .unwrap();
        let f = decode_image(&bytes, Path::new("plate.0001.webp"), None, false).unwrap();
        assert_eq!((f.w, f.h), (3, 2));
        assert!(f.alpha_varies);
        match f.pixels {
            Pixels::U8(px) => assert_eq!(px, rgba),
            _ => panic!("8-bit WebP read as float"),
        }
        assert!(crate::pipeline::Pipeline::default().is_image_ext("WEBP"));
    }
}

#[cfg(test)]
mod contact_layout_tests {
    use super::ContactLayout;

    #[test]
    fn thumbnails_keep_the_image_ratio() {
        let sizes = [(1920, 1080), (1344, 756), (1000, 1000), (2048, 858), (1080, 1920), (4096, 2160), (97, 41)];
        for (w, h) in sizes {
            for n in 1..=20 {
                let l = ContactLayout::new(n, w, h);
                assert!(l.cols * l.rows >= n, "{n} AOVs on {w}x{h}: too few cells");
                assert!(l.tw >= 1 && l.th >= 1);
                // same ratio as the image, within one pixel of the thumbnail
                let err = (l.tw * h).abs_diff(l.th * w);
                assert!(err <= w.max(h), "{n} AOVs on {w}x{h}: thumbnail {}x{} is stretched", l.tw, l.th);
                // the whole grid fits in the mosaic
                let (x, y) = l.tile(l.cols * l.rows - 1);
                assert!(x + l.tw <= w && y + l.th <= h, "{n} AOVs on {w}x{h}: grid out of the mosaic");
            }
        }
    }

    #[test]
    fn grid_is_centered_and_fills_one_side() {
        // 2 AOVs, 16:9: side by side at half size, black bands above and below
        let l = ContactLayout::new(2, 1344, 756);
        assert_eq!((l.cols, l.rows, l.tw, l.th, l.x0, l.y0), (2, 1, 672, 378, 0, 189));
        // 5 AOVs (issue #135): 3x2 grid of 448x252, centered vertically
        let l = ContactLayout::new(5, 1344, 756);
        assert_eq!((l.cols, l.rows, l.tw, l.th, l.x0, l.y0), (3, 2, 448, 252, 0, 126));
        assert_eq!(l.tile(4), (448, 126 + 252));
        // square grid: unchanged, fills the mosaic
        let l = ContactLayout::new(4, 1920, 1080);
        assert_eq!((l.tw, l.th, l.x0, l.y0), (960, 540, 0, 0));
    }
}
