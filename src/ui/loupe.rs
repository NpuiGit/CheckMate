//! Loupe de la pipette.

use super::*;

/// Nombre de pixels du fichier visibles sur le diamètre de la loupe (impair : pixel visé au centre).
pub(super) const LOUPE_N: usize = 17;
pub(super) const LOUPE_R: f32 = 75.0;

/// Loupe de la pipette : cercle grossi autour du pointeur, valeurs du pixel en dessous.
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
    let ci = egui::ColorImage::new([LOUPE_N, LOUPE_N], pix);
    match &mut app.probe.loupe_tex {
        Some(t) => t.set(ci, egui::TextureOptions::NEAREST),
        None => app.probe.loupe_tex = Some(p.ctx().load_texture("loupe", ci, egui::TextureOptions::NEAREST)),
    }
    let tex = app.probe.loupe_tex.as_ref().unwrap().id();
    // disque texturé (éventail de triangles)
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
    // pixel visé
    let cell = 2.0 * r / LOUPE_N as f32;
    let cr = Rect::from_center_size(pos, vec2(cell, cell));
    p.rect_stroke(cr, 0.0, Stroke::new(2.0, Color32::BLACK), egui::StrokeKind::Outside);
    p.rect_stroke(cr, 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
    // valeurs sous le cercle (au-dessus si on est en bas de l'écran)
    if app.probe.text.is_empty() {
        return;
    }
    let g = p.layout_no_wrap(app.probe.text.clone(), FontId::monospace(12.0), Color32::WHITE);
    let size = g.size() + vec2(14.0, 10.0);
    let mut top = pos.y + r + 8.0;
    if top + size.y > rect.bottom() - 4.0 {
        top = pos.y - r - 8.0 - size.y;
    }
    let left = (pos.x - size.x / 2.0).clamp(rect.left() + 4.0, (rect.right() - size.x - 4.0).max(rect.left() + 4.0));
    let br = Rect::from_min_size(pos2(left, top), size);
    p.rect_filled(br, 4.0, Color32::from_black_alpha(190));
    p.galley(br.min + vec2(7.0, 5.0), g, Color32::WHITE);
}
