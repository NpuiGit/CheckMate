//! Full screen: Ctrl + drag scrubbing and its mini timeline (bottom centre, quick fade in and out).

use super::*;

/// Fade in / fade out duration of the mini timeline (seconds).
const FADE_S: f32 = 0.15;

/// Mini timeline track on screen: centred near the bottom. Dragging the mouse by its width
/// goes through the whole shot.
pub(super) fn bar_rect(screen: Rect) -> Rect {
    let w = (screen.width() * 0.4).clamp(240.0, 900.0);
    Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 56.0), vec2(w, 4.0))
}

/// Frames moved per point of horizontal mouse travel.
pub(super) fn frames_per_point(app: &App, screen: Rect) -> f64 {
    let (first, last) = app.pos_range();
    let n = (last - first).max(0) as f64;
    n / bar_rect(screen).width().max(1.0) as f64
}

/// Draws the mini timeline while scrubbing, fading out after 1 s of inactivity or when playback resumes.
pub(super) fn mini_timeline(app: &App, ctx: &egui::Context) {
    let shown = app.scrub_shown_for();
    let t = ctx.animate_bool_with_time(egui::Id::unique("scrub_mini_timeline"), shown.is_some(), FADE_S);
    if let Some(left) = shown {
        ctx.request_repaint_after(std::time::Duration::from_secs_f32(left));
    }
    if t <= 0.0 || !app.layout.viewer_full {
        return;
    }
    let screen = ctx.content_rect();
    let bar = bar_rect(screen);
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("scrub_mini_timeline")));
    let a = |c: Color32| c.gamma_multiply(t);
    p.rect_filled(bar.expand2(vec2(14.0, 12.0)), 8.0, a(Color32::from_black_alpha(150)));
    p.rect_filled(bar, 2.0, a(Color32::from_gray(110)));
    let (first, last) = app.pos_range();
    let span = (last - first).max(1) as f32;
    let k = ((app.pos() - first) as f32 / span).clamp(0.0, 1.0);
    let x = bar.left() + k * bar.width();
    p.line_segment([pos2(x, bar.center().y - 8.0), pos2(x, bar.center().y + 8.0)], Stroke::new(2.0, a(Color32::WHITE)));
}
