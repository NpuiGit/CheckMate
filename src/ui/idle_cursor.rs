//! Full screen: hides the mouse cursor after a second without mouse activity, with a short fade.
//!
//! The fade uses a real system cursor (a bitmap of the standard arrow at the fade's opacity), so it follows the
//! mouse without lag and costs nothing to the viewer: a handful of tiny images, made once per screen scale.
//! Other cursors (annotation crosshair, hand, resize…) hide and come back at once.

use super::*;
use egui::CustomCursorImage;

/// Opacity steps of the fade: one cursor bitmap each.
const STEPS: usize = 8;

/// Outline of the arrow, in points from its tip (the hotspot): a standard pointer arrow.
const ARROW: [[f32; 2]; 7] =
    [[0.0, 0.0], [0.0, 17.0], [4.0, 13.2], [6.8, 19.5], [9.6, 18.3], [7.0, 12.2], [12.3, 12.2]];
/// Width of its dark border, in points.
const BORDER: f32 = 1.0;
/// Free pixels around the arrow (anti-aliasing).
const MARGIN: f32 = 1.0;

/// Hides or fades the cursor in full screen; to call once per frame, after everything that sets the cursor.
pub(super) fn idle_cursor(app: &mut App, ctx: &egui::Context) {
    let ic = &mut app.layout.idle_cursor;
    if !app.layout.viewer_full {
        ic.reset();
        if ic.image_on {
            ic.image_on = false;
            ctx.set_cursor_image(None);
        }
        return;
    }
    let (now, active, pos) = ctx.input(|i| {
        let moved = i.events.iter().any(|e| {
            matches!(
                e,
                egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } | egui::Event::MouseWheel { .. }
            )
        });
        (i.time, moved || i.pointer.any_down(), i.pointer.latest_pos())
    });
    if let Some(s) = ic.step(now, active) {
        ctx.request_repaint_after_secs(s as f32);
    }
    let alpha = ic.alpha;
    // the fade only for the plain arrow; any other cursor (or the annotation crosshair, a system cursor of
    // CheckMate's on Windows) shows or hides at once
    let plain = app.annot.tool.is_none() && ctx.output(|o| o.cursor_icon) == egui::CursorIcon::Default;
    let fading = alpha > 0.0 && alpha < 1.0 && plain && pos.is_some();
    let image = fading.then(|| arrow(ctx, alpha));
    if image.is_some() || ic.image_on {
        ic.image_on = image.is_some();
        ctx.set_cursor_image(image);
    }
    if !fading && ic.shown() {
        return;
    }
    // hidden, or fading (the bitmap replaces the system cursor)
    ctx.set_cursor_icon(egui::CursorIcon::None);
    if crate::cursor::native() && !ic.shown() {
        crate::cursor::set(None, ctx.pixels_per_point());
    }
}

/// The arrow at opacity `alpha`, from bitmaps kept in egui's memory (one set per screen scale).
fn arrow(ctx: &egui::Context, alpha: f32) -> CustomCursorImage {
    let scale = ctx.pixels_per_point();
    let id = egui::Id::unique(("idle_cursor_arrows", scale.to_bits()));
    let make = || -> Arc<Vec<CustomCursorImage>> {
        Arc::new((1..=STEPS).map(|k| arrow_image(scale, k as f32 / STEPS as f32)).collect())
    };
    let set = ctx.data_mut(|d| d.get_temp_mut_or_insert_with(id, make).clone());
    let k = ((alpha * STEPS as f32).round() as usize).clamp(1, STEPS);
    set[k - 1].clone()
}

/// Straight RGBA bitmap of the arrow: white with a dark border, at opacity `alpha`, drawn at `scale` pixels per
/// point.
fn arrow_image(scale: f32, alpha: f32) -> CustomCursorImage {
    let pts: Vec<[f32; 2]> = ARROW.iter().map(|p| [(p[0] + MARGIN) * scale, (p[1] + MARGIN) * scale]).collect();
    let (w, h) = (((12.3 + 2.0 * MARGIN) * scale).ceil() as u16 + 1, ((19.5 + 2.0 * MARGIN) * scale).ceil() as u16 + 1);
    let mut px = vec![0u8; w as usize * h as usize * 4];
    for y in 0..h {
        for x in 0..w {
            let d = signed_distance(&pts, [x as f32 + 0.5, y as f32 + 0.5]);
            let cover = (d + 0.5).clamp(0.0, 1.0);
            let white = (d - BORDER * scale + 0.5).clamp(0.0, 1.0);
            let i = (y as usize * w as usize + x as usize) * 4;
            let v = (white * 255.0).round() as u8;
            px[i..i + 4].copy_from_slice(&[v, v, v, (cover * alpha * 255.0).round() as u8]);
        }
    }
    let hot = (MARGIN * scale).round() as u16;
    CustomCursorImage { rgba: px.into(), size: [w, h], hotspot: [hot, hot] }
}

/// Distance from `p` to the polygon's outline: positive inside, negative outside.
fn signed_distance(poly: &[[f32; 2]], p: [f32; 2]) -> f32 {
    let mut d = f32::MAX;
    let mut inside = false;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (ex, ey) = (b[0] - a[0], b[1] - a[1]);
        let (px, py) = (p[0] - a[0], p[1] - a[1]);
        let t = ((px * ex + py * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
        d = d.min(((px - ex * t).powi(2) + (py - ey * t).powi(2)).sqrt());
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * ex {
            inside = !inside;
        }
    }
    if inside {
        d
    } else {
        -d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(img: &CustomCursorImage, x: f32, y: f32, scale: f32) -> [u8; 4] {
        let (px, py) = (((x + MARGIN) * scale) as usize, ((y + MARGIN) * scale) as usize);
        let i = (py * img.size[0] as usize + px) * 4;
        img.rgba[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn arrow_is_white_inside_dark_border_clear_outside() {
        for scale in [1.0, 1.5, 2.0] {
            let img = arrow_image(scale, 1.0);
            assert_eq!(img.rgba.len(), img.size[0] as usize * img.size[1] as usize * 4);
            assert_eq!(img.hotspot, [(MARGIN * scale).round() as u16; 2]);
            // inside the head: opaque white
            assert_eq!(at(&img, 3.0, 9.0, scale), [255, 255, 255, 255]);
            // on the left border: opaque dark
            let b = at(&img, 0.5, 9.0, scale);
            assert!(b[0] < 80 && b[3] > 200, "{b:?} at scale {scale}");
            // right of the head, outside: clear
            assert_eq!(at(&img, 11.0, 3.0, scale)[3], 0);
        }
    }

    #[test]
    fn fade_scales_opacity() {
        let (full, half) = (arrow_image(1.0, 1.0), arrow_image(1.0, 0.5));
        assert_eq!(at(&half, 3.0, 9.0, 1.0)[3], 128);
        assert_eq!(at(&full, 3.0, 9.0, 1.0)[3], 255);
    }
}
