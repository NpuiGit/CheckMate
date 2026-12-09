//! Reference images attached to review notes: copied into the user folder
//! (`%APPDATA%\CheckMate\annotations\attachments\`), named by a hash of their pixels, so that a note keeps its
//! images when the originals move. Large images are shrunk on import (no source-depth copies).

use std::path::{Path, PathBuf};

/// Longest side kept on import.
pub const MAX_SIDE: u32 = 2048;

pub fn dir() -> PathBuf {
    crate::annotations::data_dir().join("annotations").join("attachments")
}

pub fn path(name: &str) -> PathBuf {
    dir().join(name)
}

/// Imports an image file; returns the attachment's name.
pub fn import_file(p: &Path) -> Result<String, String> {
    let img = image::ImageReader::open(p)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| format!("{} : {e}", p.display()))?;
    import_rgba(img.to_rgba8())
}

/// Imports RGBA pixels (clipboard); returns the attachment's name. Opaque images are kept as JPEG, others PNG.
pub fn import_rgba(img: image::RgbaImage) -> Result<String, String> {
    let img = shrink(img, MAX_SIDE);
    let opaque = img.pixels().all(|p| p.0[3] == 255);
    let mut h = sha1_smol::Sha1::new();
    h.update(&img.width().to_le_bytes());
    h.update(&img.height().to_le_bytes());
    h.update(img.as_raw());
    let name = format!("{}.{}", &h.digest().to_string()[..16], if opaque { "jpg" } else { "png" });
    let out = path(&name);
    if out.exists() {
        return Ok(name);
    }
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let tmp = out.with_extension("tmp");
    let r = if opaque {
        let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
        std::fs::File::create(&tmp).map_err(|e| e.to_string()).and_then(|f| {
            let mut w = std::io::BufWriter::new(f);
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, 90).encode_image(&rgb).map_err(|e| e.to_string())
        })
    } else {
        img.save_with_format(&tmp, image::ImageFormat::Png).map_err(|e| e.to_string())
    };
    r.and_then(|_| std::fs::rename(&tmp, &out).map_err(|e| e.to_string()))?;
    Ok(name)
}

/// Shrinks so that the longest side is at most `max` (kept as is when smaller).
pub fn shrink(img: image::RgbaImage, max: u32) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= max {
        return img;
    }
    let k = max as f32 / w.max(h) as f32;
    let (nw, nh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
    image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
}

/// Loads an attachment, shrunk to `max` (display, PDF).
pub fn load(name: &str, max: u32) -> Option<image::RgbaImage> {
    let img = image::open(path(name)).ok()?.to_rgba8();
    Some(shrink(img, max))
}

/// Image in the clipboard, if any (RGBA).
pub fn clipboard_image() -> Option<image::RgbaImage> {
    let mut cb = arboard::Clipboard::new().ok()?;
    let d = cb.get_image().ok()?;
    image::RgbaImage::from_raw(d.width as u32, d.height as u32, d.bytes.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrink_keeps_ratio() {
        let img = image::RgbaImage::new(4000, 1000);
        let s = shrink(img, 2048);
        assert_eq!(s.dimensions(), (2048, 512));
        let small = shrink(image::RgbaImage::new(300, 200), 2048);
        assert_eq!(small.dimensions(), (300, 200));
    }
}
