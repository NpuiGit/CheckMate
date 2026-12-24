//! Color picker loupe.

use super::*;

/// Number of file pixels visible across the loupe's diameter (odd: target pixel in the center).
pub(super) const LOUPE_N: usize = 17;
pub(super) const LOUPE_R: f32 = 75.0;

/// Color picker loupe: magnified circle around the pointer, pixel values below.
pub(super) fn draw_loupe(app: &mut App, p: &egui::Painter, rect: Rect) {
    let Some((pos, x, y, which)) = app.probe.loupe else { return };
    let Some(img) = app.view.shown[which].clone() else { return };
    let cl = if which == 0 { app.a.as_ref() } else { app.b.as_ref() };
    let Some(cl) = cl else { return };
    let cfg = config();
    let n = LOUPE_N as i64;
    let (cx, cy) = (x.floor() as i64, y.floor() as i64);
    let mut pix = Vec::with_capacity(LOUPE_N * LOUPE_N);
    for j in 0..n {
        for i in 0..n {
            let (sx, sy) = (cx + i - n / 2, cy + j - n / 2);
            if sx < 0 || sy < 0 || sx >= img.w as i64 || sy >= img.h as i64 {
                pix.push(Color32::from_gray(28));
                continue;
            }
            let v = img.pixel(sx as u32, sy as u32);
            let d = if img.baked { [v[0], v[1], v[2]] } else { cfg.apply(&cl.transform, [v[0], v[1], v[2]]) };
            let q = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
            pix.push(Color32::from_rgb(q(d[0]), q(d[1]), q(d[2])));
        }
    }
    let pix_center = pix[pix.len() / 2];
    let ci = egui::ColorImage::new([LOUPE_N, LOUPE_N], pix);
    match &mut app.probe.loupe_tex {
        Some(t) => t.set(ci, egui::TextureOptions::NEAREST),
        None => app.probe.loupe_tex = Some(p.ctx().load_texture("loupe", ci, egui::TextureOptions::NEAREST)),
    }
    let tex = app.probe.loupe_tex.as_ref().unwrap().id();
    // textured disc (triangle fan)
    let r = LOUPE_R;
    let mut mesh = egui::Mesh::with_texture(tex);
    mesh.vertices.push(egui::epaint::Vertex { pos, uv: pos2(0.5, 0.5), color: Color32::WHITE });
    let seg = 72u32;
    for k in 0..=seg {
        let t = k as f32 / seg as f32 * std::f32::consts::TAU;
        let d = vec2(t.cos(), t.sin());
        mesh.vertices.push(egui::epaint::Vertex {
            pos: pos + d * r,
            uv: pos2(0.5 + d.x * 0.5, 0.5 + d.y * 0.5),
            color: Color32::WHITE,
        });
        if k > 0 {
            mesh.indices.extend_from_slice(&[0, k, k + 1]);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    p.circle_stroke(pos, r, Stroke::new(3.0, Color32::from_black_alpha(200)));
    p.circle_stroke(pos, r, Stroke::new(1.5, Color32::WHITE));
    // target pixel
    let cell = 2.0 * r / LOUPE_N as f32;
    let cr = Rect::from_center_size(pos, vec2(cell, cell));
    p.rect_stroke(cr, 0.0, Stroke::new(2.0, Color32::BLACK), egui::StrokeKind::Outside);
    p.rect_stroke(cr, 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
    // values below the circle (above if at the bottom of the viewer)
    if app.probe.text.is_empty() {
        return;
    }
    let rows: Vec<Vec<Run>> = app.probe.text.lines().map(|l| runs(p, l)).collect();
    let row_w = |r: &[Run]| r.iter().map(Run::width).sum::<f32>() + 8.0 * (r.len() as f32 - 1.0);
    let w = rows.iter().map(|r| row_w(r)).fold(0.0, f32::max).max(212.0) + 24.0;
    const ROW: f32 = 24.0;
    let size = vec2(w.max(row_w(&rows[0]) + 90.0), rows.len() as f32 * ROW + 16.0);
    let mut top = pos.y + r + 10.0;
    if top + size.y > rect.bottom() - 4.0 {
        top = pos.y - r - 10.0 - size.y;
    }
    let left = (pos.x - size.x / 2.0).clamp(rect.left() + 4.0, (rect.right() - size.x - 4.0).max(rect.left() + 4.0));
    let br = Rect::from_min_size(pos2(left, top), size);
    p.rect(br, theme::WIN_R, theme::WIN, Stroke::new(1.0, theme::WIN_LINE), egui::StrokeKind::Inside);
    for (i, row) in rows.into_iter().enumerate() {
        let y = br.top() + 8.0 + (i as f32 + 0.5) * ROW;
        let mut x = br.left() + 12.0;
        if i == 0 {
            // displayed color of the pixel
            let sw = Rect::from_center_size(pos2(br.right() - 26.0, y), vec2(28.0, 18.0));
            p.rect_filled(sw, 2.0, pix_center);
        }
        for run in row {
            let w = run.width();
            run.paint(p, pos2(x, y));
            x += w + 8.0;
        }
    }
}

/// Piece of a line of values.
enum Run {
    Tag(usize),
    Text(Arc<egui::Galley>, Color32),
}

impl Run {
    fn width(&self) -> f32 {
        match self {
            Run::Tag(_) => 16.0,
            Run::Text(g, _) => g.size().x,
        }
    }
    fn paint(self, p: &egui::Painter, at: Pos2) {
        match self {
            Run::Tag(w) => theme::paint_tag(p, Rect::from_center_size(pos2(at.x + 8.0, at.y), vec2(16.0, 16.0)), w),
            Run::Text(g, c) => {
                let y = at.y - g.size().y / 2.0;
                p.galley(pos2(at.x, y), g, c);
            }
        }
    }
}

/// A line of the color picker's text: slot letter as a tag, position in bold, channels in their color.
fn runs(p: &egui::Painter, line: &str) -> Vec<Run> {
    let text = |t: String, font: FontId, c: Color32| Run::Text(p.layout_no_wrap(t, font, c), c);
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        // "A  x 12  y 34"
        [tag @ ("A" | "B"), "x", rest @ ..] => {
            vec![Run::Tag((*tag == "B") as usize), text(format!("x {}", rest.join(" ")), bold(13.0), theme::TX)]
        }
        // "R 0.1  V 0.2  B 0.3  A 1.0"
        ["R", r, "V" | "G", g, "B", b, "A", a] => {
            let n = |t: &str, c| text(t.to_string(), FontId::monospace(13.0), c);
            vec![n(r, theme::CH_R), n(g, theme::CH_G), n(b, theme::CH_B), n(a, theme::TX2)]
        }
        _ => vec![text(line.to_string(), FontId::proportional(13.0), theme::TX3)],
    }
}
