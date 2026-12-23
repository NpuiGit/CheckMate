//! Drawn vector icons (annotation tools, comparison modes, filter…).

use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Shape, Stroke};

pub const FG: Color32 = Color32::from_rgb(235, 235, 240);

fn map(r: Rect, x: f32, y: f32) -> Pos2 {
    // 64×64 grid -> rectangle
    let s = r.width().min(r.height()) / 64.0;
    let o = r.center() - vec2(32.0 * s, 32.0 * s);
    pos2(o.x + x * s, o.y + y * s)
}

fn cubic(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), out: &mut Vec<(f32, f32)>) {
    for i in 0..=16 {
        let t = i as f32 / 16.0;
        let u = 1.0 - t;
        let x = u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0;
        let y = u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1;
        out.push((x, y));
    }
}

/// Loads a supplied icon (white PNG rendered from its SVG in `assets/`) once, as a mipmapped texture.
fn png_tex(
    ctx: &egui::Context,
    cell: &'static std::sync::OnceLock<egui::TextureHandle>,
    name: &str,
    bytes: &[u8],
) -> egui::TextureHandle {
    cell.get_or_init(|| {
        let img = image::load_from_memory(bytes).map(|i| i.to_rgba8()).unwrap_or_default();
        let (w, h) = img.dimensions();
        let ci = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
        let opt =
            egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        ctx.load_texture(name, ci, opt)
    })
    .clone()
}

fn export_tex(ctx: &egui::Context) -> egui::TextureHandle {
    static TEX: std::sync::OnceLock<egui::TextureHandle> = std::sync::OnceLock::new();
    png_tex(ctx, &TEX, "ic_export", include_bytes!("../assets/ic_export.png"))
}

/// Path data (`d` attributes) of a supplied SVG icon on a 100 × 100 view box: absolute M / L / H / V / C / Z only,
/// which is what the icons drawn by the maintainer use.
fn svg_path(svg: &str) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    for d in svg.split(" d=\"").skip(1).filter_map(|t| t.split('"').next()) {
        let mut toks = vec![];
        let mut num = String::new();
        for ch in d.chars() {
            if ch.is_ascii_digit() || ch == '.' || (ch == '-' && num.is_empty()) || ch == 'e' {
                num.push(ch);
                continue;
            }
            if !num.is_empty() {
                toks.push(std::mem::take(&mut num));
            }
            if ch == '-' {
                num.push(ch);
            } else if ch.is_ascii_alphabetic() {
                toks.push(ch.to_string());
            }
        }
        if !num.is_empty() {
            toks.push(num);
        }
        let mut it = toks.iter().peekable();
        let (mut cmd, mut cur) = ('M', (0.0f32, 0.0f32));
        let nums = |it: &mut std::iter::Peekable<std::slice::Iter<String>>, n: usize| -> Option<Vec<f32>> {
            (0..n).map(|_| it.next().and_then(|t| t.parse::<f32>().ok())).collect()
        };
        while let Some(t) = it.peek() {
            if let Some(c) = t.chars().next().filter(|c| c.is_ascii_alphabetic()) {
                cmd = c;
                it.next();
                if c == 'Z' || c == 'z' {
                    pb.close();
                    continue;
                }
            }
            match cmd {
                'M' => {
                    let v = nums(&mut it, 2)?;
                    pb.move_to(v[0], v[1]);
                    cur = (v[0], v[1]);
                    cmd = 'L';
                }
                'L' => {
                    let v = nums(&mut it, 2)?;
                    pb.line_to(v[0], v[1]);
                    cur = (v[0], v[1]);
                }
                'H' => {
                    let v = nums(&mut it, 1)?;
                    pb.line_to(v[0], cur.1);
                    cur.0 = v[0];
                }
                'V' => {
                    let v = nums(&mut it, 1)?;
                    pb.line_to(cur.0, v[0]);
                    cur.1 = v[0];
                }
                'C' => {
                    let v = nums(&mut it, 6)?;
                    pb.cubic_to(v[0], v[1], v[2], v[3], v[4], v[5]);
                    cur = (v[4], v[5]);
                }
                _ => return None,
            }
        }
    }
    pb.finish()
}

/// A supplied SVG icon rasterized at the exact on-screen size (`px` physical pixels square), white, cached.
fn svg_tex(ctx: &egui::Context, name: &'static str, svg: &str, px: u32) -> Option<egui::TextureHandle> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: Mutex<Option<HashMap<(&'static str, u32), Option<egui::TextureHandle>>>> = Mutex::new(None);
    let mut c = CACHE.lock().ok()?;
    let map = c.get_or_insert_with(HashMap::new);
    map.entry((name, px))
        .or_insert_with(|| {
            let path = svg_path(svg)?;
            let mut pm = tiny_skia::Pixmap::new(px, px)?;
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(tiny_skia::Color::WHITE);
            paint.anti_alias = true;
            let k = px as f32 / 100.0;
            pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::from_scale(k, k), None);
            let ci = egui::ColorImage::from_rgba_premultiplied([px as usize, px as usize], pm.data());
            Some(ctx.load_texture(format!("{name}_{px}"), ci, egui::TextureOptions::NEAREST))
        })
        .clone()
}

/// Draws a supplied SVG icon in the centered square of `r`, pixel-aligned and rendered at that exact size,
/// tinted with `fg`.
fn draw_svg(p: &Painter, r: Rect, name: &'static str, svg: &str, fg: Color32) {
    let ppp = p.ctx().pixels_per_point();
    let px = (r.width().min(r.height()) * ppp).round().max(1.0);
    let min = ((r.center().to_vec2() * ppp - vec2(px, px) / 2.0).round() / ppp).to_pos2();
    let sq = Rect::from_min_size(min, vec2(px, px) / ppp);
    if let Some(tex) = svg_tex(p.ctx(), name, svg, px as u32) {
        p.image(tex.id(), sq, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), fg);
    }
}

/// Draws a supplied icon texture in the centered square of `r`, tinted with `fg`.
fn draw_tex(p: &Painter, r: Rect, tex: &egui::TextureHandle, fg: Color32) {
    let side = r.width().min(r.height());
    let sq = Rect::from_center_size(r.center(), vec2(side, side));
    p.image(tex.id(), sq, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), fg);
}

pub fn draw(p: &Painter, r: Rect, kind: &str, fg: Color32) {
    let s = r.width().min(r.height()) / 64.0;
    let st = Stroke::new(5.5 * s, fg);
    let line = |pts: &[(f32, f32)], w: f32| {
        p.add(Shape::line(pts.iter().map(|(x, y)| map(r, *x, *y)).collect(), Stroke::new(w * s, fg)));
    };
    let poly = |pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(pts.iter().map(|(x, y)| map(r, *x, *y)).collect(), fg, Stroke::NONE));
    };
    match kind {
        "hand" => {
            // outline only, in the style of the square / circle buttons
            let mut pts: Vec<(f32, f32)> = vec![(17.0, 47.0)];
            let arc = |pts: &mut Vec<(f32, f32)>, cx: f32, cy: f32, rr: f32, a0: f32, a1: f32| {
                for i in 0..=10 {
                    let a = (a0 + (a1 - a0) * i as f32 / 10.0).to_radians();
                    pts.push((cx + rr * a.cos(), cy + rr * a.sin()));
                }
            };
            // thumb
            pts.push((8.0, 36.0));
            arc(&mut pts, 10.8, 32.4, 4.4, 145.0, 325.0);
            pts.push((19.0, 37.0));
            // index, middle, ring, little finger: left side, rounded tip, right side
            // between two fingers the line turns back on itself: a small round valley, not a point (a
            // reversal makes a long miter spike)
            let fingers =
                [(22.5, 13.0, 3.6, 29.0), (31.5, 9.0, 3.6, 28.0), (40.5, 12.0, 3.6, 29.0), (49.0, 19.0, 3.3, 40.0)];
            pts.push((fingers[0].0 - fingers[0].2, fingers[0].3));
            for (i, &(cx, top, rr, base)) in fingers.iter().enumerate() {
                arc(&mut pts, cx, top, rr, 180.0, 360.0);
                if let Some(&(ncx, _, nrr, nbase)) = fingers.get(i + 1) {
                    let (x1, x2) = (cx + rr, ncx - nrr);
                    let y = base.max(nbase);
                    let vr = ((x2 - x1) / 2.0).max(0.6);
                    let vx = (x1 + x2) / 2.0;
                    pts.push((x1, y - vr));
                    arc(&mut pts, vx, y - vr, vr, 180.0, 0.0);
                    pts.push((x2, y - vr));
                } else {
                    pts.push((cx + rr, base));
                }
            }
            pts.push((52.6, 46.0));
            // rounded bottom corners: a sharp one makes a long miter spike at small sizes
            pts.push((47.0, 56.4));
            pts.push((45.4, 58.0));
            pts.push((25.0, 58.0));
            pts.push((23.2, 56.8));
            p.add(Shape::closed_line(pts.iter().map(|(x, y)| map(r, *x, *y)).collect(), Stroke::new(4.0 * s, fg)));
        }
        "free" => {
            let mut pts = vec![];
            cubic((8.0, 44.0), (18.0, 30.0), (26.0, 16.0), (32.0, 24.0), &mut pts);
            cubic((32.0, 24.0), (36.0, 30.0), (30.0, 44.0), (38.0, 42.0), &mut pts);
            cubic((38.0, 42.0), (44.0, 40.0), (50.0, 32.0), (56.0, 28.0), &mut pts);
            line(&pts, 5.5);
        }
        "text" => {
            line(&[(16.0, 12.0), (48.0, 12.0)], 5.5);
            line(&[(32.0, 12.0), (32.0, 54.0)], 5.5);
        }
        "ellipse" => {
            p.circle_stroke(map(r, 32.0, 32.0), 20.0 * s, st);
        }
        "rect" => {
            p.rect_stroke(
                Rect::from_min_max(map(r, 14.0, 14.0), map(r, 50.0, 50.0)),
                0.0,
                st,
                egui::StrokeKind::Middle,
            );
        }
        "arrow" => {
            line(&[(12.0, 52.0), (50.0, 14.0)], 5.5);
            line(&[(30.0, 14.0), (50.0, 14.0), (50.0, 34.0)], 5.5);
        }
        "undo" => {
            let mut pts = vec![(18.0, 24.0), (38.0, 24.0)];
            cubic((38.0, 24.0), (56.0, 24.0), (56.0, 50.0), (38.0, 50.0), &mut pts);
            pts.push((28.0, 50.0));
            line(&pts, 5.5);
            poly(&[(8.0, 24.0), (22.0, 12.0), (22.0, 36.0)]);
        }
        "erase" => {
            // the maintainer's eraser, measured on its 190 px drawing: a body tilted 45° whose bottom rests on
            // the line it rubs (one stroke from the right side round to the end of that line), the tip band,
            // two crumbs
            let t = |x: f32, y: f32| (32.0 + (x - 93.0) * 0.47, 32.0 + (y - 90.0) * 0.47);
            let w = Stroke::new(4.2 * s, fg);
            // corners (x, y, rounding) between the straight runs, source pixels
            let run = [
                (87.0, 131.0, 0.0),
                (146.0, 72.0, 5.0),
                (107.25, 32.75, 5.0),
                (38.5, 101.5, 14.0),
                (68.0, 131.0, 7.0),
                (147.0, 131.0, 0.0),
            ];
            let mut pts: Vec<(f32, f32)> = vec![t(run[0].0, run[0].1)];
            for i in 1..run.len() - 1 {
                let (px, py, _) = run[i - 1];
                let (cx, cy, rr) = run[i];
                let (nx, ny, _) = run[i + 1];
                let towards = |ax: f32, ay: f32| {
                    let (dx, dy) = (ax - cx, ay - cy);
                    let l = (dx * dx + dy * dy).sqrt().max(1e-3);
                    (cx + dx * rr / l, cy + dy * rr / l)
                };
                let (a0, b0) = (towards(px, py), towards(nx, ny));
                for k in 0..=10 {
                    let u = k as f32 / 10.0;
                    let v = 1.0 - u;
                    pts.push(t(
                        v * v * a0.0 + 2.0 * v * u * cx + u * u * b0.0,
                        v * v * a0.1 + 2.0 * v * u * cy + u * u * b0.1,
                    ));
                }
            }
            pts.push(t(run[5].0, run[5].1));
            let cap = |q: (f32, f32)| {
                p.circle_filled(map(r, q.0, q.1), 2.1 * s, fg);
            };
            cap(pts[0]);
            cap(pts[pts.len() - 1]);
            p.add(Shape::line(pts.iter().map(|(x, y)| map(r, *x, *y)).collect(), w));
            let seg = |a: (f32, f32), b: (f32, f32)| {
                let (a, b) = (t(a.0, a.1), t(b.0, b.1));
                p.line_segment([map(r, a.0, a.1), map(r, b.0, b.1)], w);
                cap(a);
                cap(b);
            };
            seg((60.0, 80.0), (92.0, 113.0));
            seg((39.0, 130.0), (48.0, 130.0));
            seg((52.0, 147.0), (58.0, 141.0));
        }
        "trash" => {
            line(&[(12.0, 16.0), (52.0, 16.0)], 5.5);
            line(&[(26.0, 16.0), (27.0, 9.0), (37.0, 9.0), (38.0, 16.0)], 5.5);
            line(&[(17.0, 16.0), (20.0, 55.0), (44.0, 55.0), (47.0, 16.0)], 5.5);
            line(&[(28.0, 26.0), (28.0, 46.0)], 5.5);
            line(&[(36.0, 26.0), (36.0, 46.0)], 5.5);
        }
        "close_box" => {
            // filled rounded square with an X cut out (dark): delete a note
            p.rect_filled(Rect::from_min_max(map(r, 8.0, 8.0), map(r, 56.0, 56.0)), 6.0 * s, fg);
            let cut = Stroke::new(7.0 * s, Color32::from_gray(24));
            p.line_segment([map(r, 21.0, 21.0), map(r, 43.0, 43.0)], cut);
            p.line_segment([map(r, 43.0, 21.0), map(r, 21.0, 43.0)], cut);
        }
        "add_image" => {
            // a paperclip, tilted 45°: attach a reference image. Wide loops so the stroke stays open
            // at small sizes; dense arcs and round ends for smooth curves.
            let mut pts: Vec<(f32, f32)> = Vec::new();
            let arc = |pts: &mut Vec<(f32, f32)>, cx: f32, cy: f32, rad: f32, a0: f32, a1: f32| {
                let n = ((a1 - a0).abs() / 6.0).ceil().max(12.0) as usize;
                for i in 0..=n {
                    let t = (a0 + (a1 - a0) * i as f32 / n as f32).to_radians();
                    pts.push((cx + rad * t.cos(), cy + rad * t.sin()));
                }
            };
            pts.push((47.0, 20.0));
            arc(&mut pts, 32.0, 44.0, 15.0, 0.0, 180.0);
            arc(&mut pts, 27.0, 14.0, 10.0, 180.0, 360.0);
            arc(&mut pts, 32.0, 40.0, 5.0, 0.0, 180.0);
            pts.push((27.0, 22.0));
            // tilt, then fit the clip's diagonal into the 64 grid (4..60)
            let (sn, cs) = 45f32.to_radians().sin_cos();
            let pts: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (x * cs - y * sn, x * sn + y * cs)).collect();
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for &(x, y) in &pts {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
            let k = 56.0 / (x1 - x0).max(y1 - y0);
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let pts: Vec<(f32, f32)> = pts.iter().map(|&(x, y)| (32.0 + (x - cx) * k, 32.0 + (y - cy) * k)).collect();
            let w = 6.5;
            line(&pts, w);
            for &(x, y) in [pts[0], pts[pts.len() - 1]].iter() {
                p.circle_filled(map(r, x, y), w * s / 2.0, fg);
            }
        }
        "trash_all" => {
            // two offset trash cans: delete all
            line(&[(4.0, 18.0), (36.0, 18.0)], 4.5);
            line(&[(8.0, 18.0), (11.0, 52.0), (29.0, 52.0), (32.0, 18.0)], 4.5);
            line(&[(28.0, 10.0), (60.0, 10.0)], 4.5);
            line(&[(39.0, 10.0), (40.0, 5.0), (48.0, 5.0), (49.0, 10.0)], 4.5);
            line(&[(36.0, 30.0), (53.0, 30.0)], 4.5);
            line(&[(56.0, 10.0), (53.0, 44.0), (37.0, 44.0)], 4.5);
            line(&[(20.0, 26.0), (20.0, 44.0)], 4.5);
        }
        "reset" => {
            // circular arrow (back to the default value)
            let pts: Vec<(f32, f32)> = (0..=20)
                .map(|i| {
                    let a = (-60.0 + 300.0 * i as f32 / 20.0f32).to_radians();
                    (32.0 + 20.0 * a.cos(), 32.0 + 20.0 * a.sin())
                })
                .collect();
            line(&pts, 6.0);
            let a = (-60.0f32).to_radians();
            let (ex, ey) = (32.0 + 20.0 * a.cos(), 32.0 + 20.0 * a.sin());
            poly(&[(ex - 12.0, ey - 4.0), (ex + 6.0, ey - 10.0), (ex + 2.0, ey + 10.0)]);
        }
        "play" => poly(&[(20.0, 12.0), (52.0, 32.0), (20.0, 52.0)]),
        "pause" => {
            p.rect_filled(Rect::from_min_max(map(r, 16.0, 12.0), map(r, 27.0, 52.0)), 2.0 * s, fg);
            p.rect_filled(Rect::from_min_max(map(r, 37.0, 12.0), map(r, 48.0, 52.0)), 2.0 * s, fg);
        }
        "stepf" => {
            poly(&[(14.0, 14.0), (40.0, 32.0), (14.0, 50.0)]);
            p.rect_filled(Rect::from_min_max(map(r, 42.0, 14.0), map(r, 50.0, 50.0)), 1.0, fg);
        }
        "stepb" => {
            poly(&[(50.0, 14.0), (24.0, 32.0), (50.0, 50.0)]);
            p.rect_filled(Rect::from_min_max(map(r, 14.0, 14.0), map(r, 22.0, 50.0)), 1.0, fg);
        }
        "last" => {
            poly(&[(8.0, 14.0), (30.0, 32.0), (8.0, 50.0)]);
            poly(&[(30.0, 14.0), (52.0, 32.0), (30.0, 50.0)]);
            p.rect_filled(Rect::from_min_max(map(r, 52.0, 14.0), map(r, 58.0, 50.0)), 1.0, fg);
        }
        "first" => {
            poly(&[(56.0, 14.0), (34.0, 32.0), (56.0, 50.0)]);
            poly(&[(34.0, 14.0), (12.0, 32.0), (34.0, 50.0)]);
            p.rect_filled(Rect::from_min_max(map(r, 6.0, 14.0), map(r, 12.0, 50.0)), 1.0, fg);
        }
        "prev" => poly(&[(20.0, 32.0), (42.0, 16.0), (42.0, 48.0)]),
        "next" => poly(&[(44.0, 32.0), (22.0, 16.0), (22.0, 48.0)]),
        "scenes" => {
            // two shots and the cut between them, a notch under it
            p.rect_stroke(
                Rect::from_min_max(map(r, 6.0, 14.0), map(r, 27.0, 42.0)),
                2.0 * s,
                Stroke::new(4.0 * s, fg),
                egui::StrokeKind::Middle,
            );
            p.rect_stroke(
                Rect::from_min_max(map(r, 37.0, 14.0), map(r, 58.0, 42.0)),
                2.0 * s,
                Stroke::new(4.0 * s, fg),
                egui::StrokeKind::Middle,
            );
            line(&[(32.0, 8.0), (32.0, 48.0)], 3.0);
            poly(&[(25.0, 58.0), (39.0, 58.0), (32.0, 50.0)]);
        }
        // bookmarks
        "star" => {
            let svg = r#"<svg viewBox="0 0 100 100"><path d="M 50.0 7.8 L 61.4 37.3 L 93.1 39.1 L 68.6 59.2 L 76.6 89.8 L 50.0 72.7 L 23.4 89.8 L 31.4 59.2 L 6.9 39.1 L 38.6 37.3 Z"/></svg>"#;
            draw_svg(p, r, "ic_star", svg, fg);
        }
        "star_outline" => line(
            &[
                (32.0, 5.0),
                (39.3, 23.9),
                (59.6, 25.0),
                (43.9, 37.9),
                (49.0, 57.5),
                (32.0, 46.5),
                (15.0, 57.5),
                (20.1, 37.9),
                (4.4, 25.0),
                (24.7, 23.9),
                (32.0, 5.0),
            ],
            4.5,
        ),
        "funnel" => {
            line(
                &[(10.0, 14.0), (54.0, 14.0), (37.0, 34.0), (37.0, 50.0), (27.0, 56.0), (27.0, 34.0), (10.0, 14.0)],
                4.5,
            );
        }
        "loop_once" => draw_svg(p, r, "ic_loop_once", include_str!("../assets/ic_loop_once.svg"), fg),
        "loop" => draw_svg(p, r, "ic_loop", include_str!("../assets/ic_loop.svg"), fg),
        "pingpong" => draw_svg(p, r, "ic_pingpong", include_str!("../assets/ic_pingpong.svg"), fg),
        "probe" => {
            // supplied icon, vector, rendered at the on-screen size
            draw_svg(p, r, "ic_pipette", include_str!("../assets/ic_pipette.svg"), fg);
        }
        "scope" => {
            // waveform screen: frame and trace
            p.rect_stroke(
                Rect::from_min_max(map(r, 8.0, 12.0), map(r, 56.0, 52.0)),
                3.0 * s,
                Stroke::new(4.0 * s, fg),
                egui::StrokeKind::Middle,
            );
            line(&[(14.0, 42.0), (22.0, 26.0), (29.0, 36.0), (37.0, 20.0), (44.0, 38.0), (50.0, 30.0)], 4.0);
        }
        "outliner" => {
            // Cryptomatte: a frame with two objects, one picked out as a solid matte, the other outlined
            p.rect_stroke(
                Rect::from_min_max(map(r, 8.0, 10.0), map(r, 56.0, 54.0)),
                3.0 * s,
                Stroke::new(4.0 * s, fg),
                egui::StrokeKind::Middle,
            );
            p.circle_filled(map(r, 26.0, 36.0), 12.0 * s, fg);
            p.circle_stroke(map(r, 42.0, 26.0), 9.0 * s, Stroke::new(3.5 * s, fg));
        }
        "crop_mask" => {
            // wide image, its sides darkened, a portrait frame kept in the middle
            let dim = Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 90);
            p.rect_filled(Rect::from_min_max(map(r, 6.0, 14.0), map(r, 22.0, 50.0)), 0.0, dim);
            p.rect_filled(Rect::from_min_max(map(r, 42.0, 14.0), map(r, 58.0, 50.0)), 0.0, dim);
            p.rect_stroke(
                Rect::from_min_max(map(r, 6.0, 14.0), map(r, 58.0, 50.0)),
                2.0 * s,
                Stroke::new(2.5 * s, fg),
                egui::StrokeKind::Middle,
            );
            p.rect_stroke(
                Rect::from_min_max(map(r, 22.0, 14.0), map(r, 42.0, 50.0)),
                2.0 * s,
                Stroke::new(4.0 * s, fg),
                egui::StrokeKind::Middle,
            );
        }
        "zebra" => {
            // frame and diagonal stripes (camera zebras)
            let (a, b) = (10.0f32, 54.0f32);
            p.rect_stroke(
                Rect::from_min_max(map(r, a, a), map(r, b, b)),
                3.0 * s,
                Stroke::new(4.0 * s, fg),
                egui::StrokeKind::Middle,
            );
            let mut c = a + 9.0;
            while c < 2.0 * b - 6.0 {
                // segment x + y = c in the square [a, b]
                let x0 = (c - b).max(a);
                let x1 = (c - a).min(b);
                line(&[(x0, c - x0), (x1, c - x1)], 3.5);
                c += 11.0;
            }
        }
        "levels" => {
            // Levels: histogram bars, black / grey / white sliders under them
            for (x, h) in [(14.0f32, 12.0f32), (23.0, 26.0), (32.0, 32.0), (41.0, 20.0), (50.0, 10.0)] {
                p.rect_filled(Rect::from_min_max(map(r, x - 3.5, 40.0 - h), map(r, x + 3.5, 40.0)), 0.0, fg);
            }
            for (x, filled) in [(12.0f32, true), (32.0, false), (52.0, true)] {
                let tri = vec![map(r, x, 45.0), map(r, x + 7.0, 56.0), map(r, x - 7.0, 56.0)];
                let stroke = Stroke::new(2.5 * s, fg);
                p.add(Shape::convex_polygon(tri, if filled { fg } else { Color32::TRANSPARENT }, stroke));
            }
        }
        "curves" => {
            // Curves: frame, faint diagonal, S curve with two points
            p.rect_stroke(
                Rect::from_min_max(map(r, 8.0, 8.0), map(r, 56.0, 56.0)),
                3.0 * s,
                Stroke::new(4.0 * s, fg),
                egui::StrokeKind::Middle,
            );
            let pts: Vec<(f32, f32)> = (0..=24)
                .map(|i| {
                    let t = i as f32 / 24.0;
                    let y = t - 0.18 * (std::f32::consts::TAU * t).sin();
                    (10.0 + 44.0 * t, 54.0 - 44.0 * y)
                })
                .collect();
            line(&pts, 3.5);
            p.circle_filled(map(r, 21.0, 50.9), 4.0 * s, fg);
            p.circle_filled(map(r, 43.0, 13.1), 4.0 * s, fg);
        }
        "grade" => {
            // supplied icon, vector, rendered at the on-screen size
            draw_svg(p, r, "ic_colorcorrection", include_str!("../assets/ic_colorcorrection.svg"), fg);
        }
        "info" => {
            p.circle_stroke(map(r, 32.0, 32.0), 24.0 * s, Stroke::new(4.0 * s, fg));
            p.circle_filled(map(r, 32.0, 19.0), 3.8 * s, fg);
            line(&[(27.0, 28.0), (33.0, 28.0), (33.0, 46.0)], 5.0);
            line(&[(27.0, 46.0), (39.0, 46.0)], 4.5);
        }
        "speaker" | "speaker_off" => {
            // Windows-style speaker: body + horn, waves or cross
            poly(&[(2.0, 22.0), (14.0, 22.0), (14.0, 42.0), (2.0, 42.0)]);
            poly(&[(14.0, 22.0), (31.0, 5.0), (31.0, 59.0), (14.0, 42.0)]);
            let arc = |rad: f32| {
                let pts: Vec<(f32, f32)> = (0..=12)
                    .map(|i| {
                        let a = (-50.0 + 100.0 * i as f32 / 12.0f32).to_radians();
                        (31.0 + rad * a.cos(), 32.0 + rad * a.sin())
                    })
                    .collect();
                line(&pts, 5.5);
            };
            arc(14.0);
            arc(27.0);
            if kind == "speaker_off" {
                // crossed out: diagonal line across the whole icon
                line(&[(2.0, 62.0), (62.0, 2.0)], 6.0);
            }
        }
        "eye" => {
            let mut pts = vec![];
            cubic((6.0, 32.0), (18.0, 12.0), (46.0, 12.0), (58.0, 32.0), &mut pts);
            cubic((58.0, 32.0), (46.0, 52.0), (18.0, 52.0), (6.0, 32.0), &mut pts);
            line(&pts, 5.0);
            p.circle_filled(map(r, 32.0, 32.0), 8.0 * s, fg);
        }
        "center" => {
            p.circle_stroke(map(r, 32.0, 30.0), 18.0 * s, Stroke::new(4.0 * s, fg));
            line(&[(32.0, 4.0), (32.0, 58.0)], 4.0);
            line(&[(8.0, 30.0), (56.0, 30.0)], 4.0);
        }
        "side" => {
            let st = Stroke::new(4.5 * s, fg);
            p.rect_stroke(
                Rect::from_min_max(map(r, 4.0, 14.0), map(r, 29.0, 50.0)),
                3.0 * s,
                st,
                egui::StrokeKind::Middle,
            );
            p.rect_stroke(
                Rect::from_min_max(map(r, 35.0, 14.0), map(r, 60.0, 50.0)),
                3.0 * s,
                st,
                egui::StrokeKind::Middle,
            );
        }
        "wipe" => {
            let st = Stroke::new(4.5 * s, fg);
            p.rect_stroke(
                Rect::from_min_max(map(r, 6.0, 14.0), map(r, 58.0, 50.0)),
                3.0 * s,
                st,
                egui::StrokeKind::Middle,
            );
            line(&[(32.0, 6.0), (32.0, 58.0)], 5.0);
        }
        "diff" => {
            p.text(r.center(), egui::Align2::CENTER_CENTER, "Δ", egui::FontId::proportional(r.height() * 0.75), fg);
        }
        "overlay" => {
            p.circle_stroke(map(r, 24.0, 32.0), 16.0 * s, Stroke::new(4.0 * s, fg));
            p.circle_filled(map(r, 40.0, 32.0), 16.0 * s, fg.gamma_multiply(0.4));
            p.circle_stroke(map(r, 40.0, 32.0), 16.0 * s, Stroke::new(4.0 * s, fg));
        }
        "meta" => {
            // list: bullets + lines
            for y in [16.0, 32.0, 48.0] {
                p.circle_filled(map(r, 12.0, y), 3.5 * s, fg);
                line(&[(22.0, y), (56.0, y)], 4.5);
            }
        }
        "copy" | "copy_full" => {
            // two offset sheets; image at 100 %: "1:1" on the front sheet
            p.rect_stroke(
                Rect::from_min_max(map(r, 22.0, 8.0), map(r, 54.0, 44.0)),
                4.0 * s,
                Stroke::new(4.5 * s, fg),
                egui::StrokeKind::Middle,
            );
            p.rect_filled(Rect::from_min_max(map(r, 10.0, 20.0), map(r, 42.0, 56.0)), 4.0 * s, fg);
            if kind == "copy_full" {
                p.text(
                    map(r, 26.0, 38.5),
                    egui::Align2::CENTER_CENTER,
                    "1:1",
                    egui::FontId::proportional(24.0 * s),
                    Color32::from_rgb(36, 37, 43),
                );
            }
        }
        "export" => {
            // supplied icon (assets/ic_exportFile.svg, rendered as white PNG) tinted like the others
            draw_tex(p, r, &export_tex(p.ctx()), fg);
        }
        "full" | "full_exit" => {
            // four corners: outward (enter full screen) or inward (exit it)
            let (a, b) = if kind == "full" { (8.0, 24.0) } else { (24.0, 8.0) };
            for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                let x = |v: f32| if sx > 0.0 { v } else { 64.0 - v };
                let y = |v: f32| if sy > 0.0 { v } else { 64.0 - v };
                line(&[(x(a), y(b)), (x(a), y(a)), (x(b), y(a))], 5.0);
            }
        }
        "tc" => {
            p.text(r.center(), egui::Align2::CENTER_CENTER, "TC", egui::FontId::proportional(r.height() * 0.62), fg);
        }
        "A" | "B" => {
            // same color as the other bar icons (not the slots' green / blue)
            p.text(r.center(), egui::Align2::CENTER_CENTER, kind, egui::FontId::proportional(r.height() * 0.8), fg);
        }
        _ => {}
    }
}

/// Square button with a drawn icon; `selected` = blue background.
pub fn button(ui: &mut egui::Ui, kind: &str, size: egui::Vec2, selected: bool, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    if ui.is_rect_visible(rect) {
        let bg = if selected {
            Color32::from_rgb(30, 123, 242)
        } else if resp.hovered() {
            Color32::from_rgb(47, 48, 56)
        } else {
            Color32::from_rgb(36, 37, 43)
        };
        ui.painter().rect(
            rect,
            6.0,
            bg,
            Stroke::new(1.0, if selected { Color32::from_rgb(30, 123, 242) } else { Color32::from_rgb(52, 53, 61) }),
            egui::StrokeKind::Inside,
        );
        let pad = (rect.height() * 0.18).max(3.0);
        draw(ui.painter(), rect.shrink(pad), kind, if ui.is_enabled() { FG } else { Color32::from_gray(110) });
    }
    resp
}

/// Icon button without a background (flat): only a faint highlight under the pointer.
pub fn flat_button(ui: &mut egui::Ui, kind: &str, size: egui::Vec2, tip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let resp = if tip.is_empty() { resp } else { resp.on_hover_text(tip) };
    if ui.is_rect_visible(rect) {
        if resp.hovered() {
            ui.painter().rect_filled(rect, 4.0, Color32::from_white_alpha(16));
        }
        let fg = if !ui.is_enabled() {
            Color32::from_gray(110)
        } else if resp.hovered() {
            Color32::WHITE
        } else {
            FG
        };
        draw(ui.painter(), rect.shrink(2.0), kind, fg);
    }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_icons_parse() {
        for svg in [
            include_str!("../assets/ic_pipette.svg"),
            include_str!("../assets/ic_colorcorrection.svg"),
            include_str!("../assets/ic_loop_once.svg"),
            include_str!("../assets/ic_loop.svg"),
            include_str!("../assets/ic_pingpong.svg"),
        ] {
            let p = svg_path(svg).expect("path");
            let b = p.bounds();
            assert!(b.left() > 0.0 && b.right() < 100.0 && b.top() > 0.0 && b.bottom() < 100.0, "{b:?}");
        }
    }
}
