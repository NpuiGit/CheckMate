//! Minimal PDF writer for the review export: pages with text (built-in Helvetica fonts, Windows-1252
//! characters) and images (JPEG as is, or lossless RGB compressed with Flate), no dependency besides flate2.

use std::fmt::Write as _;
use std::io::Write as _;

/// A4 portrait, in points.
pub const PAGE_W: f32 = 595.0;
pub const PAGE_H: f32 = 842.0;

/// An image stored in the document, to place on pages.
#[derive(Clone, Copy)]
pub struct Img {
    obj: usize,
    pub w: u32,
    pub h: u32,
}

impl Img {
    /// Identifies the image in the document (the same for every page that shows it).
    pub fn id(&self) -> usize {
        self.obj
    }
}

pub struct Page {
    ops: String,
    images: Vec<usize>,
    /// what is drawn, for an on-screen preview
    pub items: Vec<Item>,
}

/// One drawing of a page, coordinates from the top-left corner in points.
#[derive(Clone, Debug)]
pub enum Item {
    /// `y` is the top of the line
    Text {
        x: f32,
        y: f32,
        size: f32,
        bold: bool,
        rgb: [u8; 3],
        s: String,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rgb: [u8; 3],
    },
    /// `id`: `Img::id`
    Image {
        id: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
    /// clickable area leading to `target` (an anchor index, see `Page::anchor` and `Pdf::finish`)
    Link {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        target: usize,
    },
}

/// Where an anchor is: page index and top (points from the top of the page).
#[derive(Clone, Copy, Debug, Default)]
pub struct Anchor {
    pub page: usize,
    pub y: f32,
}

pub struct Pdf {
    /// object bodies (object n = index + 1); 1 = catalog, 2 = page tree, 3 / 4 = fonts
    objs: Vec<Vec<u8>>,
    pages: Vec<usize>,
    /// per page: (content object, images, links), written in `finish` (links need every page's object)
    page_parts: Vec<(usize, Vec<usize>, Vec<([f32; 4], usize)>)>,
}

impl Default for Pdf {
    fn default() -> Self {
        Self::new()
    }
}

impl Pdf {
    pub fn new() -> Self {
        let font = |name: &str| {
            format!("<< /Type /Font /Subtype /Type1 /BaseFont /{name} /Encoding /WinAnsiEncoding >>").into_bytes()
        };
        Pdf { objs: vec![vec![], vec![], font("Helvetica"), font("Helvetica-Bold")], pages: vec![], page_parts: vec![] }
    }

    fn add_obj(&mut self, body: Vec<u8>) -> usize {
        self.objs.push(body);
        self.objs.len()
    }

    fn add_stream(&mut self, dict: &str, data: &[u8]) -> usize {
        let mut b = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
        b.extend_from_slice(data);
        b.extend_from_slice(b"\nendstream");
        self.add_obj(b)
    }

    /// JPEG file bytes (RGB or grey), stored as is.
    pub fn add_jpeg(&mut self, w: u32, h: u32, grey: bool, jpeg: &[u8]) -> Img {
        let cs = if grey { "/DeviceGray" } else { "/DeviceRGB" };
        let dict =
            format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace {cs} /BitsPerComponent 8 /Filter /DCTDecode");
        Img { obj: self.add_stream(&dict, jpeg), w, h }
    }

    /// 8-bit RGB pixels, compressed without loss.
    pub fn add_rgb(&mut self, w: u32, h: u32, rgb: &[u8]) -> Img {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        let _ = z.write_all(rgb);
        let data = z.finish().unwrap_or_default();
        let dict = format!(
            "/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode"
        );
        Img { obj: self.add_stream(&dict, &data), w, h }
    }

    pub fn add_page(&mut self, page: Page) {
        let content = self.add_stream("", page.ops.as_bytes());
        // the page object is written in `finish`
        let p = self.add_obj(vec![]);
        self.pages.push(p);
        let links = page
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Link { x, y, w, h, target } => Some(([*x, *y, *w, *h], *target)),
                _ => None,
            })
            .collect();
        self.page_parts.push((content, page.images, links));
    }

    /// The whole file. `anchors[i]` is where a link to target `i` leads.
    pub fn finish(mut self, anchors: &[Anchor]) -> Vec<u8> {
        for (k, (content, images, links)) in std::mem::take(&mut self.page_parts).into_iter().enumerate() {
            let mut xo = String::new();
            for o in &images {
                let _ = write!(xo, "/Im{o} {o} 0 R ");
            }
            let mut annots = String::new();
            for ([x, y, w, h], target) in links {
                let Some(a) = anchors.get(target) else { continue };
                let Some(dest) = self.pages.get(a.page) else { continue };
                let _ = write!(
                    annots,
                    "<< /Type /Annot /Subtype /Link /Rect [{x:.2} {:.2} {:.2} {:.2}] /Border [0 0 0] \
                     /Dest [{dest} 0 R /XYZ 0 {:.2} null] >> ",
                    PAGE_H - y - h,
                    x + w,
                    PAGE_H - y,
                    PAGE_H - a.y + 8.0
                );
            }
            let annots = if annots.is_empty() { String::new() } else { format!(" /Annots [{annots}]") };
            self.objs[self.pages[k] - 1] = format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Contents {content} 0 R \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R >> /XObject << {xo}>> >>{annots} >>"
            )
            .into_bytes();
        }
        self.objs[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
        let kids: Vec<String> = self.pages.iter().map(|p| format!("{p} 0 R")).collect();
        self.objs[1] =
            format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), self.pages.len()).into_bytes();
        let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets = vec![];
        for (i, body) in self.objs.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let mut t = format!("xref\n0 {}\n0000000000 65535 f \n", self.objs.len() + 1);
        for o in offsets {
            let _ = writeln!(t, "{o:010} 00000 n ");
        }
        let _ = write!(t, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", self.objs.len() + 1);
        out.extend_from_slice(t.as_bytes());
        out
    }
}

impl Default for Page {
    fn default() -> Self {
        Self::new()
    }
}

/// Page drawing, coordinates from the top-left corner in points.
impl Page {
    pub fn new() -> Self {
        Page { ops: String::new(), images: vec![], items: vec![] }
    }

    /// Text on one line; `y` is the top of the line.
    pub fn text(&mut self, x: f32, y: f32, size: f32, bold: bool, rgb: [u8; 3], s: &str) {
        let f = if bold { "F2" } else { "F1" };
        let [r, g, b] = rgb.map(|c| c as f32 / 255.0);
        let _ = writeln!(
            self.ops,
            "BT {r:.3} {g:.3} {b:.3} rg /{f} {size} Tf {x:.2} {:.2} Td ({}) Tj ET",
            PAGE_H - y - size * 0.8,
            escape(s)
        );
        self.items.push(Item::Text { x, y, size, bold, rgb, s: s.to_string() });
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: [u8; 3]) {
        let [r, g, b] = rgb.map(|c| c as f32 / 255.0);
        let _ = writeln!(self.ops, "{r:.3} {g:.3} {b:.3} rg {x:.2} {:.2} {w:.2} {h:.2} re f", PAGE_H - y - h);
        self.items.push(Item::Rect { x, y, w, h, rgb });
    }

    /// Clickable area leading to anchor `target`.
    pub fn link(&mut self, x: f32, y: f32, w: f32, h: f32, target: usize) {
        self.items.push(Item::Link { x, y, w, h, target });
    }

    pub fn image(&mut self, img: Img, x: f32, y: f32, w: f32, h: f32) {
        let _ = writeln!(self.ops, "q {w:.2} 0 0 {h:.2} {x:.2} {:.2} cm /Im{} Do Q", PAGE_H - y - h, img.obj);
        if !self.images.contains(&img.obj) {
            self.images.push(img.obj);
        }
        self.items.push(Item::Image { id: img.obj, x, y, w, h });
    }
}

/// Size of `img` fitted in a `w` x `h` box (ratio kept).
pub fn fit(img: Img, w: f32, h: f32) -> (f32, f32) {
    let k = (w / img.w.max(1) as f32).min(h / img.h.max(1) as f32);
    (img.w as f32 * k, img.h as f32 * k)
}

/// Windows-1252 byte of a character (`?` when it has none).
fn cp1252(c: char) -> u8 {
    let u = c as u32;
    match u {
        0x20..=0x7e | 0xa0..=0xff => u as u8,
        0x20ac => 0x80,
        0x201a => 0x82,
        0x0192 => 0x83,
        0x201e => 0x84,
        0x2026 => 0x85,
        0x2020 => 0x86,
        0x2021 => 0x87,
        0x02c6 => 0x88,
        0x2030 => 0x89,
        0x0160 => 0x8a,
        0x2039 => 0x8b,
        0x0152 => 0x8c,
        0x017d => 0x8e,
        0x2018 => 0x91,
        0x2019 => 0x92,
        0x201c => 0x93,
        0x201d => 0x94,
        0x2022 => 0x95,
        0x2013 => 0x96,
        0x2014 => 0x97,
        0x02dc => 0x98,
        0x2122 => 0x99,
        0x0161 => 0x9a,
        0x203a => 0x9b,
        0x0153 => 0x9c,
        0x017e => 0x9e,
        0x0178 => 0x9f,
        0x09 => b' ',
        _ => b'?',
    }
}

/// PDF string literal body: Windows-1252 bytes, `( ) \` escaped, other bytes above 127 in octal.
fn escape(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match cp1252(c) {
            b'(' => o.push_str("\\("),
            b')' => o.push_str("\\)"),
            b'\\' => o.push_str("\\\\"),
            b if b < 0x80 => o.push(b as char),
            b => {
                let _ = write!(o, "\\{b:03o}");
            }
        }
    }
    o
}

/// Helvetica advance widths (1/1000 em) of ASCII 32..=126.
const HELV: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556,
    556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833,
    722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556,
    556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334,
    260, 334, 584,
];

/// Width of a text in Helvetica at `size` points (accented letters counted like an average letter).
pub fn text_width(s: &str, size: f32) -> f32 {
    s.chars()
        .map(|c| match c as u32 {
            u @ 32..=126 => HELV[(u - 32) as usize] as f32,
            _ => 556.0,
        })
        .sum::<f32>()
        * size
        / 1000.0
}

/// Lines of at most `w` points (words kept whole unless longer than a line); `\n` starts a new line.
pub fn wrap(s: &str, w: f32, size: f32) -> Vec<String> {
    let mut lines = vec![];
    for para in s.split('\n') {
        let mut cur = String::new();
        for word in para.split(' ') {
            let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if text_width(&cand, size) <= w || cur.is_empty() && text_width(word, size) <= w {
                cur = cand;
                continue;
            }
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
            }
            // word longer than the line: cut it
            let mut part = String::new();
            for c in word.chars() {
                part.push(c);
                if text_width(&part, size) > w {
                    part.pop();
                    lines.push(std::mem::take(&mut part));
                    part.push(c);
                }
            }
            cur = part;
        }
        lines.push(cur);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_encodes() {
        assert_eq!(escape("a(b)\\"), "a\\(b\\)\\\\");
        assert_eq!(escape("é – …"), "\\351 \\226 \\205");
        assert_eq!(escape("日"), "?");
    }

    #[test]
    fn wraps_on_words() {
        let l = wrap("aaa bbb ccc", text_width("aaa bbb", 10.0) + 0.1, 10.0);
        assert_eq!(l, vec!["aaa bbb", "ccc"]);
        assert_eq!(wrap("x\ny", 100.0, 10.0), vec!["x", "y"]);
        let long = wrap("abcdefghij", text_width("abcd", 10.0), 10.0);
        assert!(long.len() >= 2 && long.iter().all(|s| text_width(s, 10.0) <= text_width("abcd", 10.0)));
    }

    /// The file has a header, one object per entry and a cross-reference table pointing at them.
    #[test]
    fn writes_a_valid_structure() {
        let mut pdf = Pdf::new();
        let img = pdf.add_rgb(2, 1, &[255, 0, 0, 0, 255, 0]);
        let mut p = Page::new();
        p.text(36.0, 36.0, 12.0, true, [0, 0, 0], "Review é");
        p.image(img, 36.0, 60.0, 100.0, 50.0);
        pdf.add_page(p);
        let out = pdf.finish(&[]);
        // byte offsets: search the bytes (the file holds binary data, not UTF-8)
        let find = |pat: &[u8], from: usize| out[from..].windows(pat.len()).position(|w| w == pat).map(|i| i + from);
        let text = String::from_utf8_lossy(&out);
        assert!(out.starts_with(b"%PDF-1.4"));
        assert!(text.contains("/Count 1") && text.contains("/Im5 5 0 R") && text.trim_end().ends_with("%%EOF"));
        let sx = find(b"startxref\n", 0).unwrap() + 10;
        let end = find(b"\n", sx).unwrap();
        let xref: usize = std::str::from_utf8(&out[sx..end]).unwrap().parse().unwrap();
        assert!(out[xref..].starts_with(b"xref"));
        // every offset points at "n 0 obj"
        let table = std::str::from_utf8(&out[xref..sx]).unwrap().to_string();
        for (i, line) in table.lines().skip(3).take(6).enumerate() {
            let off: usize = line[..10].parse().unwrap();
            assert!(out[off..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "object {}", i + 1);
        }
    }
}
