//! Images put in the clipboard: 8-bit, opaque and small enough to paste into chat apps.
//!
//! On Windows the clipboard receives a PNG (what Discord and browsers paste) and a bitmap. A noisy 4K
//! frame easily gives a PNG of 20 MB or more, which Discord refuses: the image is shrunk until its PNG
//! fits under `MAX_BYTES`.

use egui::ColorImage;

/// Default largest PNG put in the clipboard (5 MB: pastes into chat apps such as Discord).
pub const MAX_BYTES: usize = 5_000_000;
/// Weight limit choices in the settings (MB).
pub const DEFAULT_MB: f64 = 5.0;
pub const MIN_MB: f64 = 0.5;
pub const MAX_MB: f64 = 100.0;
/// Longest side choices in the settings (0 = original size).
pub const SIDES: [i64; 6] = [0, 3840, 2560, 1920, 1280, 1024];

/// Limits of the clipboard images, chosen in Settings > Annotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// largest PNG in bytes (None = no limit)
    pub max_bytes: Option<usize>,
    /// longest side in pixels (None = original size)
    pub max_side: Option<u32>,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_bytes: Some(MAX_BYTES), max_side: None }
    }
}

impl Limits {
    /// From the settings: `copy/limit` (weight limit on, default true), `copy/max_mb` (default 5) and
    /// `copy/max_side` (0 = original).
    pub fn from_settings(s: &crate::settings::Settings) -> Self {
        let on = s.get_bool("copy/limit", true);
        let mb = s.get_f64("copy/max_mb", DEFAULT_MB);
        let side = s.get_i64("copy/max_side", 0);
        Limits {
            max_bytes: (on && mb > 0.0).then(|| (mb.clamp(MIN_MB, MAX_MB) * 1e6) as usize),
            max_side: (side > 0).then(|| side.clamp(16, 65536) as u32),
        }
    }
}

/// PNG size of an image, encoded like the clipboard does it (RGBA 8 bits, default settings).
fn png_size(img: &ColorImage) -> usize {
    use image::ImageEncoder;
    let [w, h] = img.resolution();
    let mut buf = Vec::new();
    let ok = image::codecs::png::PngEncoder::new(&mut buf)
        .write_image(img.as_raw(), w as u32, h as u32, image::ExtendedColorType::Rgba8)
        .is_ok();
    if ok {
        buf.len()
    } else {
        usize::MAX
    }
}

/// Image ready for the clipboard: opaque, no larger than `max_side`, and shrunk until its PNG fits
/// `max_bytes`. Returns the image and whether it was shrunk.
pub fn fit(img: ColorImage, lim: Limits) -> (ColorImage, bool) {
    let [w, h] = img.resolution();
    let mut rgba: Vec<u8> = img.as_raw().to_vec();
    for px in rgba.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    let src = image::RgbaImage::from_raw(w as u32, h as u32, rgba).expect("ColorImage size");
    let resized = |scale: f64| {
        let nw = ((w as f64 * scale).round() as u32).max(16);
        let nh = ((h as f64 * scale).round() as u32).max(16);
        let small = image::imageops::resize(&src, nw, nh, image::imageops::FilterType::Triangle);
        ColorImage::from_rgba_unmultiplied([nw as usize, nh as usize], small.as_raw())
    };
    let mut scale = 1.0f64;
    let mut out = match lim.max_side {
        Some(m) if w.max(h) as u32 > m => {
            scale = m as f64 / w.max(h) as f64;
            resized(scale)
        }
        _ => ColorImage::from_rgba_unmultiplied([w, h], src.as_raw()),
    };
    let mut shrunk = scale < 1.0;
    let Some(max_bytes) = lim.max_bytes else { return (out, shrunk) };
    let mut size = png_size(&out);
    // PNG size goes roughly with the pixel count: aim a bit lower, a few tries at most
    for _ in 0..8 {
        if size <= max_bytes || out.resolution()[0] <= 16 || out.resolution()[1] <= 16 {
            break;
        }
        scale *= ((max_bytes as f64 / size as f64).sqrt() * 0.92).min(0.9);
        out = resized(scale);
        size = png_size(&out);
        shrunk = true;
    }
    (out, shrunk)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Noise, like a grainy render: the worst case for PNG.
    fn noise(w: usize, h: usize) -> ColorImage {
        let mut s = 0x1234_5678u32;
        let mut px = vec![0u8; w * h * 4];
        for b in px.iter_mut() {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            *b = s as u8;
        }
        ColorImage::from_rgba_unmultiplied([w, h], &px)
    }

    #[test]
    fn small_image_kept_as_is_and_opaque() {
        let img = ColorImage::from_rgba_unmultiplied([64, 32], &[10u8, 20, 30, 0].repeat(64 * 32));
        let (out, shrunk) = fit(img, Limits::default());
        assert!(!shrunk);
        assert_eq!(out.resolution(), [64, 32]);
        assert!(out.as_raw().as_chunks::<4>().0.iter().all(|c| c[3] == 255));
    }

    #[test]
    fn noisy_4k_fits_under_the_limit() {
        let (w, h) = (3840, 2160);
        assert!(png_size(&noise(w, h)) > MAX_BYTES);
        let (out, shrunk) = fit(noise(w, h), Limits::default());
        assert!(shrunk);
        let size = png_size(&out);
        assert!(size <= MAX_BYTES, "{size}");
        // not shrunk more than needed (same proportions, still large)
        assert!(out.resolution()[0] > 1200, "{:?}", out.resolution());
        assert!((out.resolution()[0] as f32 / out.resolution()[1] as f32 - w as f32 / h as f32).abs() < 0.01);
    }

    #[test]
    fn max_side_and_no_limit() {
        let none = Limits { max_bytes: None, max_side: None };
        let (out, shrunk) = fit(noise(3840, 2160), none);
        assert!(!shrunk);
        assert_eq!(out.resolution(), [3840, 2160]);
        let (out, shrunk) = fit(noise(3840, 2160), Limits { max_bytes: None, max_side: Some(1920) });
        assert!(shrunk);
        assert_eq!(out.resolution(), [1920, 1080]);
        // a smaller image is never enlarged
        let (out, shrunk) = fit(noise(800, 600), Limits { max_bytes: None, max_side: Some(1920) });
        assert!(!shrunk);
        assert_eq!(out.resolution(), [800, 600]);
        // both: the size limit still applies after the side limit
        let lim = Limits { max_bytes: Some(1_000_000), max_side: Some(2560) };
        let (out, _) = fit(noise(3840, 2160), lim);
        assert!(png_size(&out) <= 1_000_000 && out.resolution()[0] <= 2560);
    }
}
