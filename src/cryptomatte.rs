//! Cryptomatte (public spec, Psyop): ID mattes stored in EXR layers `<name>00`, `<name>01`…, each RGBA holding
//! two (ID, coverage) pairs sorted by rank. Here, the false-color ID view: one stable color per ID, mixed by
//! coverage, already in display space (the frame is `baked`: no color conversion, no filtering of IDs).

use crate::readers::{check_size, Frame, Pixels, ReadResult};
use rayon::prelude::*;
use rusty_exr::{ChannelSink, Decoder, Header, Threads};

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

/// Cryptomatte layers of an EXR (`CryptoObject`, `CryptoMaterial`, `CryptoAsset`…), as AOV identifiers,
/// in header order: those declared in the metadata (`cryptomatte/<key>/name`) whose rank 0 channels exist.
pub fn layers(headers: &[Header]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for h in headers {
        for a in &h.attributes {
            let Some(key) = a.name.strip_prefix("cryptomatte/") else { continue };
            if !key.ends_with("/name") {
                continue;
            }
            let Some(name) = a.value.as_text().map(|s| s.trim_end_matches('\0').to_string()) else { continue };
            let id = layer_id(&name);
            if !name.is_empty() && !out.contains(&id) && headers.iter().any(|h| !ranks(h, &name).is_empty()) {
                out.push(id);
            }
        }
    }
    out
}

/// (ID, coverage) channel pairs of a layer in a part, by rank: `<name>00.R/G`, `<name>00.B/A`, `<name>01.R/G`…
/// Components may be spelt R/G/B/A or red/green/blue/alpha.
fn ranks(h: &Header, name: &str) -> Vec<(usize, usize)> {
    let chans = h.channels();
    let find = |layer: &str, comp: [&str; 2]| {
        chans.iter().position(|c| {
            c.name.strip_prefix(layer).and_then(|r| r.strip_prefix('.')).is_some_and(|k| comp.contains(&k))
        })
    };
    let mut out = vec![];
    for n in 0..100 {
        let layer = format!("{name}{n:02}");
        let r = find(&layer, ["R", "red"]);
        let g = find(&layer, ["G", "green"]);
        let b = find(&layer, ["B", "blue"]);
        let a = find(&layer, ["A", "alpha"]);
        match (r, g) {
            (Some(r), Some(g)) => out.push((r, g)),
            _ => break,
        }
        if let (Some(b), Some(a)) = (b, a) {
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

fn srgb_to_linear(v: f32) -> f32 {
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

/// Decodes the false-color view of the Cryptomatte layer `name`: 8-bit RGBA at the display window size,
/// colors mixed linearly by coverage, alpha = total coverage. IDs are read as 32-bit floats, never converted.
pub fn decode(bytes: &[u8], name: &str, threads: bool) -> ReadResult<Frame> {
    let err = |e: rusty_exr::Error| crate::tf!("EXR illisible : {e}", "unreadable EXR: {e}");
    let dec = Decoder::new(bytes).map_err(err)?.threads(if threads { Threads::Auto } else { Threads::Single });
    let headers: Vec<Header> = (0..dec.part_count()).filter_map(|i| dec.header(i).cloned()).collect();
    let Some((part, pairs)) = headers.iter().enumerate().map(|(i, h)| (i, ranks(h, name))).find(|(_, r)| !r.is_empty())
    else {
        return Err(crate::tf!("calque Cryptomatte « {name} » absent", "Cryptomatte layer “{name}” missing"));
    };
    let h = &headers[part];
    let sizes = dec.plane_sizes(part, 0, 0).map_err(err)?;
    let dw = h.data_window().ok_or(crate::i18n::tr("EXR sans dataWindow"))?;
    let sw = h.display_window().unwrap_or(dw);
    let (dww, dwh) = (dw.x_max as i64 - dw.x_min as i64 + 1, dw.y_max as i64 - dw.y_min as i64 + 1);
    let (w, hh) = (sw.x_max as i64 - sw.x_min as i64 + 1, sw.y_max as i64 - sw.y_min as i64 + 1);
    check_size(dww, dwh)?;
    check_size(w, hh)?;
    // IDs are a per-pixel bit pattern: a subsampled plane can't be one
    let full = (dww.max(0) as usize, dwh.max(0) as usize);
    let need: Vec<usize> = pairs.iter().flat_map(|&(i, c)| [i, c]).collect();
    if need.iter().any(|&c| sizes[c] != full) {
        return Err(crate::i18n::tr("Cryptomatte sous-échantillonné non géré").into());
    }
    let n = full.0 * full.1;
    let mut planes: Vec<Vec<f32>> = h.channels().iter().map(|_| vec![]).collect();
    for &c in &need {
        planes[c] = vec![0.0; n];
    }
    {
        let mut sinks: Vec<ChannelSink> =
            planes.iter_mut().map(|p| if p.is_empty() { ChannelSink::skip() } else { ChannelSink::f32(p) }).collect();
        dec.decode_part_into(part, &mut sinks).map_err(err)?;
    }
    let (w, hh) = (w.max(1) as usize, hh.max(1) as usize);
    let (ox, oy) = (dw.x_min as i64 - sw.x_min as i64, dw.y_min as i64 - sw.y_min as i64);
    let mut out = vec![0u8; w * hh * 4];
    out.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        let py = y as i64 - oy;
        if py < 0 || py >= dwh {
            return;
        }
        // last ID and its color: neighbours mostly share IDs
        let mut memo = (f32::NAN.to_bits(), [0f32; 3]);
        for x in 0..w {
            let px = x as i64 - ox;
            if px < 0 || px >= dww {
                continue;
            }
            let i = py as usize * full.0 + px as usize;
            let mut acc = [0f32; 3];
            let mut cov = 0f32;
            for &(ci, cc) in &pairs {
                let c = planes[cc][i];
                if c == 0.0 || !c.is_finite() {
                    continue;
                }
                let id = planes[ci][i];
                if id.to_bits() != memo.0 {
                    let col = id_color(id);
                    memo = (id.to_bits(), col.map(srgb_to_linear));
                }
                for k in 0..3 {
                    acc[k] += memo.1[k] * c;
                }
                cov += c;
            }
            let o = x * 4;
            for k in 0..3 {
                row[o + k] = (linear_to_srgb(acc[k]) * 255.0 + 0.5) as u8;
            }
            row[o + 3] = (cov.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
    });
    Ok(Frame { w: w as u32, h: hh as u32, pixels: Pixels::U8(out), alpha_varies: false, baked: true })
}

/// Same view as f32 RGBA (color picker).
pub fn decode_f32(bytes: &[u8], name: &str) -> ReadResult<(u32, u32, Vec<f32>)> {
    let f = decode(bytes, name, true)?;
    let Pixels::U8(px) = f.pixels else { unreachable!() };
    Ok((f.w, f.h, px.iter().map(|v| *v as f32 / 255.0).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty_exr::{AttributeValue, EncodeOptions, Image, Samples};

    /// 4×1 image: background, object 1, object 2, half/half edge between 1 and 2.
    fn sample_exr(comp: [&str; 4]) -> Vec<u8> {
        let (a, b) = (1.5f32, -2.25e-3f32);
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
        rusty_exr::encode(&img, &EncodeOptions::default()).unwrap()
    }

    #[test]
    fn lists_and_decodes_layer() {
        for comp in [["R", "G", "B", "A"], ["red", "green", "blue", "alpha"]] {
            let bytes = sample_exr(comp);
            let headers = rusty_exr::read_headers(&bytes).unwrap();
            assert_eq!(layers(&headers), vec!["#Crypto:CryptoObject".to_string()]);
            let f = decode(&bytes, "CryptoObject", false).unwrap();
            assert!(f.baked);
            let Pixels::U8(px) = f.pixels else { panic!() };
            // background: black, transparent
            assert_eq!(&px[0..4], &[0, 0, 0, 0]);
            // whole objects: their own color, opaque
            let c = |id: f32| id_color(id).map(|v| (v * 255.0 + 0.5) as u8);
            let (ca, cb) = (c(1.5), c(-2.25e-3));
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
        assert!(decode(&bytes, "CryptoMaterial", false).is_err());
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
}
