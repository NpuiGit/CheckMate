//! Images put in the clipboard: 8-bit, opaque and small enough to paste into chat apps.
//!
//! On Windows the clipboard receives a PNG (what Discord and browsers paste) and a bitmap. A noisy 4K
//! frame easily gives a PNG of 20 MB or more, which Discord refuses: the image is shrunk until its PNG
//! fits under `MAX_BYTES`.

use egui::ColorImage;

/// Largest PNG put in the clipboard (5 MB).
pub const MAX_BYTES: usize = 5_000_000;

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

/// Image ready for the clipboard: opaque, and shrunk if its PNG goes over `max_bytes`.
/// Returns the image and whether it was shrunk.
pub fn fit(img: ColorImage, max_bytes: usize) -> (ColorImage, bool) {
    let [w, h] = img.resolution();
    let mut rgba: Vec<u8> = img.as_raw().to_vec();
    for px in rgba.chunks_exact_mut(4) {
        px[3] = 255;
    }
    let src = image::RgbaImage::from_raw(w as u32, h as u32, rgba).expect("ColorImage size");
    let mut out = ColorImage::from_rgba_unmultiplied([w, h], src.as_raw());
    let mut size = png_size(&out);
    let mut scale = 1.0f64;
    let mut shrunk = false;
    // PNG size goes roughly with the pixel count: aim a bit lower, a few tries at most
    for _ in 0..8 {
        if size <= max_bytes || out.resolution()[0] <= 16 || out.resolution()[1] <= 16 {
            break;
        }
        scale *= ((max_bytes as f64 / size as f64).sqrt() * 0.92).min(0.9);
        let nw = ((w as f64 * scale).round() as u32).max(16);
        let nh = ((h as f64 * scale).round() as u32).max(16);
        let small = image::imageops::resize(&src, nw, nh, image::imageops::FilterType::Triangle);
        out = ColorImage::from_rgba_unmultiplied([nw as usize, nh as usize], small.as_raw());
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
        let (out, shrunk) = fit(img, MAX_BYTES);
        assert!(!shrunk);
        assert_eq!(out.resolution(), [64, 32]);
        assert!(out.as_raw().chunks_exact(4).all(|c| c[3] == 255));
    }

    #[test]
    fn noisy_4k_fits_under_the_limit() {
        let (w, h) = (3840, 2160);
        assert!(png_size(&noise(w, h)) > MAX_BYTES);
        let (out, shrunk) = fit(noise(w, h), MAX_BYTES);
        assert!(shrunk);
        let size = png_size(&out);
        assert!(size <= MAX_BYTES, "{size}");
        // not shrunk more than needed (same proportions, still large)
        assert!(out.resolution()[0] > 1200, "{:?}", out.resolution());
        assert!((out.resolution()[0] as f32 / out.resolution()[1] as f32 - w as f32 / h as f32).abs() < 0.01);
    }
}
