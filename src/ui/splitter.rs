//! Side-panel splitters: the 6 px bar between the project browser or the review notes and the viewer.
//!
//! Drag it to resize the panel; double-click it to fold or unfold the panel. Dragged past the panel's minimum
//! width, a short magnet zone folds the panel at once. A folded panel keeps its bar at the window edge, so it can
//! be brought back with the mouse; the width it reopens at is the one it had before folding. Folded = the panel's
//! `show_*` flag is off, which is also what the "Affichage" menu shows.

use egui::{pos2, vec2, Color32, CursorIcon, Id, Rect, Sense};

/// Bar width (points).
pub const WIDTH: f32 = 6.0;
/// Magnet zone: dragged this far past its minimum width, the panel folds.
pub const SNAP: f32 = 12.0;
/// Smallest open width of the project browser / the review notes (points).
pub const BROWSER_MIN: f32 = 220.0;
pub const NOTES_MIN: f32 = 180.0;
/// An open panel never takes more than this share of the window width.
pub const MAX_SHARE: f32 = 0.45;

const FILL: Color32 = Color32::from_rgb(44, 45, 51);
const FILL_HOVER: Color32 = Color32::from_rgb(66, 68, 77);
const FILL_DRAG: Color32 = Color32::from_rgb(52, 92, 160);
const EDGE: Color32 = Color32::from_rgb(13, 14, 17);
const GRIP: Color32 = Color32::from_rgb(104, 106, 116);
/// Grip: 8 squares of 2 points, one every 4 points.
const GRIP_DOTS: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    /// Panel on the left of the viewer (project browser): dragging right widens it.
    Left,
    /// Panel on the right of the viewer (review notes): dragging left widens it.
    Right,
}

/// Panel width while dragging, from the width at the start of the drag (`0` if it was folded) and the pointer's
/// horizontal move. `None` = folded: the pointer went past the magnet zone below `min`.
pub fn drag_width(side: Side, start: f32, dx: f32, min: f32, max: f32) -> Option<f32> {
    let raw = match side {
        Side::Left => start + dx,
        Side::Right => start - dx,
    };
    (raw >= min - SNAP).then(|| raw.clamp(min, max.max(min)))
}

/// Largest open width for a panel in a window of width `screen_w`.
pub fn max_width(screen_w: f32, min: f32) -> f32 {
    (screen_w * MAX_SHARE).max(min)
}

/// State kept from the start of a drag.
#[derive(Clone, Copy)]
struct Drag {
    /// panel width at the start (0 if folded)
    start: f32,
    /// open width remembered at the start, given back if the drag ends folded
    width: f32,
    /// pointer x where the button was pressed
    x0: f32,
}

/// Draws the bar over the whole of `ui`'s rect and handles it. `open` / `width`: the panel's state and its open
/// width (kept while folded).
pub fn splitter(ui: &mut egui::Ui, id: &str, side: Side, open: &mut bool, width: &mut f32, min: f32, max: f32) {
    let rect = ui.max_rect();
    let id = Id::unique(("side_splitter", id));
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let drag_id = id.with("drag");
    if resp.double_clicked() {
        *open = !*open;
        *width = width.clamp(min, max.max(min));
    }
    if resp.drag_started() {
        let start = if *open { *width } else { 0.0 };
        let x0 = ui.input(|i| i.pointer.press_origin().or(i.pointer.latest_pos())).map_or(rect.center().x, |p| p.x);
        ui.data_mut(|d| d.insert_temp(drag_id, Drag { start, width: *width, x0 }));
    }
    if resp.dragged() {
        let d = ui.data(|d| d.get_temp::<Drag>(drag_id));
        if let (Some(d), Some(p)) = (d, ui.input(|i| i.pointer.latest_pos())) {
            match drag_width(side, d.start, p.x - d.x0, min, max) {
                Some(w) => {
                    *open = true;
                    *width = w;
                }
                None => {
                    *open = false;
                    *width = d.width.clamp(min, max.max(min));
                }
            }
        }
    }
    if resp.drag_stopped() {
        ui.data_mut(|d| d.remove::<Drag>(drag_id));
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    paint(
        ui.painter(),
        rect,
        if resp.dragged() {
            FILL_DRAG
        } else if resp.hovered() {
            FILL_HOVER
        } else {
            FILL
        },
    );
}

/// Bar: fill, a dark 1 point line on each edge, the grip in the middle of its height.
fn paint(p: &egui::Painter, r: Rect, fill: Color32) {
    p.rect_filled(r, 0.0, fill);
    p.rect_filled(Rect::from_min_max(r.min, pos2(r.left() + 1.0, r.bottom())), 0.0, EDGE);
    p.rect_filled(Rect::from_min_max(pos2(r.right() - 1.0, r.top()), r.max), 0.0, EDGE);
    let cx = r.center().x.round();
    let top = (r.center().y - (GRIP_DOTS as f32 * 4.0) / 2.0).round() + 1.0;
    for i in 0..GRIP_DOTS {
        let min = pos2(cx - 1.0, top + i as f32 * 4.0);
        p.rect_filled(Rect::from_min_size(min, vec2(2.0, 2.0)), 0.0, GRIP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perf::headless::Headless;
    use crate::settings::Settings;

    #[test]
    fn drag_resizes_then_folds_past_the_magnet_zone() {
        let (min, max) = (220.0, 700.0);
        assert_eq!(drag_width(Side::Left, 380.0, 20.0, min, max), Some(400.0));
        assert_eq!(drag_width(Side::Left, 380.0, -160.0, min, max), Some(min), "stops at the minimum");
        assert_eq!(drag_width(Side::Left, 380.0, -160.0 - SNAP, min, max), Some(min), "edge of the zone");
        assert_eq!(drag_width(Side::Left, 380.0, -161.0 - SNAP, min, max), None, "past it: folded");
        assert_eq!(drag_width(Side::Left, 380.0, 900.0, min, max), Some(max));
        // right panel: dragging left widens it
        assert_eq!(drag_width(Side::Right, 260.0, -40.0, 180.0, max), Some(300.0));
        assert_eq!(drag_width(Side::Right, 260.0, 80.0 + SNAP + 1.0, 180.0, max), None);
        // folded panel dragged out: reopens once the pointer leaves the zone
        assert_eq!(drag_width(Side::Left, 0.0, 100.0, min, max), None);
        assert_eq!(drag_width(Side::Left, 0.0, min - SNAP, min, max), Some(min));
    }

    /// Headless app on its own settings file, the browser 300 points wide.
    fn app(name: &str) -> Headless {
        let dir = std::env::temp_dir().join(format!("checkmate-splitter-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut h = Headless::new(None);
        h.app.settings = Settings::load_from(dir.join("settings.json"));
        h.app.layout.show_browser = true;
        h.app.layout.show_notes = true;
        h.app.layout.viewer_full = false;
        h.app.layout.browser_w = 300.0;
        h
    }

    /// One frame with these pointer events at time `t`.
    fn frame(h: &mut Headless, t: f64, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600.0, 950.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let mut out = h.ctx.run_ui(input, |ui| crate::ui::draw(&mut h.app, ui));
        out.textures_delta.clear();
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }
    }

    /// Double-click on the browser's bar folds it (bar now at the window edge); double-click there unfolds it
    /// at its former width.
    #[test]
    fn double_click_folds_and_unfolds_at_the_same_width() {
        let mut h = app("dbl");
        frame(&mut h, 0.0, vec![]);
        frame(&mut h, 0.1, vec![]);
        let double = |h: &mut Headless, x: f32, t: f64| {
            let p = pos2(x, 500.0);
            frame(h, t, vec![egui::Event::PointerMoved(p)]);
            frame(h, t + 0.02, vec![button(p, true)]);
            frame(h, t + 0.04, vec![button(p, false)]);
            frame(h, t + 0.06, vec![button(p, true)]);
            frame(h, t + 0.08, vec![button(p, false)]);
            frame(h, t + 0.10, vec![]);
        };
        double(&mut h, 300.0 + WIDTH / 2.0, 1.0);
        assert!(!h.app.layout.show_browser, "browser not folded");
        assert_eq!(h.app.layout.browser_w, 300.0);
        double(&mut h, WIDTH / 2.0, 3.0);
        assert!(h.app.layout.show_browser, "browser not unfolded");
        assert_eq!(h.app.layout.browser_w, 300.0);
    }

    /// Dragging the notes bar past the magnet zone folds the notes and keeps their former width.
    #[test]
    fn drag_into_the_magnet_zone_folds() {
        let mut h = app("snap");
        h.app.layout.notes_w = 260.0;
        frame(&mut h, 0.0, vec![]);
        frame(&mut h, 0.1, vec![]);
        let x0 = 1600.0 - 260.0 - WIDTH / 2.0;
        let mut t = 1.0;
        frame(&mut h, t, vec![egui::Event::PointerMoved(pos2(x0, 500.0))]);
        frame(&mut h, t + 0.02, vec![button(pos2(x0, 500.0), true)]);
        // 10 points past the minimum, inside the magnet zone: still open, at its minimum
        let mut x = x0;
        while x < x0 + 260.0 - NOTES_MIN + 10.0 {
            x += 10.0;
            t += 0.02;
            frame(&mut h, t, vec![egui::Event::PointerMoved(pos2(x, 500.0))]);
        }
        assert!(h.app.layout.show_notes);
        assert_eq!(h.app.layout.notes_w, NOTES_MIN);
        // past the zone: folded
        x += SNAP + 10.0;
        frame(&mut h, t + 0.02, vec![egui::Event::PointerMoved(pos2(x, 500.0))]);
        frame(&mut h, t + 0.04, vec![button(pos2(x, 500.0), false)]);
        assert!(!h.app.layout.show_notes, "notes not folded");
        assert_eq!(h.app.layout.notes_w, 260.0, "width before the drag kept");
    }
}
