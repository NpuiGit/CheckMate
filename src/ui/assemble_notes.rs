//! Bars of the notes above the shots of the Assemble timeline.

use super::assemble_timeline::Scale;
use super::theme::Tip as _;
use super::*;
use crate::timeline::NOTE_BAR;

const LANE_H: f32 = 5.0;
const BAR_H: f32 = 3.0;
/// Rows drawn at most (deeper overlaps share the last one).
const MAX_LANES: usize = 4;
/// Distance to an end within which it is grabbed.
const EDGE: f32 = 4.0;

/// Height of the bars: there is always room for one row, so that the first note moves nothing.
pub(super) fn height(app: &App) -> f32 {
    let lanes = app.asm.notes.iter().map(|n| n.lane + 1).max().unwrap_or(1).min(MAX_LANES);
    lanes as f32 * LANE_H + 1.0
}

/// Click: goes to the note; an end dragged: changes its range, over other shots too.
pub(super) fn bars(app: &mut App, ui: &mut egui::Ui, top: f32, view: egui::Rangef, s: Scale) {
    let mut grab = None;
    let mut go = None;
    let mut scrub = None;
    for (k, n) in app.asm.notes.iter().enumerate() {
        let (a, b) = (s.x(n.from as f64), s.x(n.to as f64 + 1.0));
        if b < view.min || a > view.max {
            continue;
        }
        let y = top + 1.0 + n.lane.min(MAX_LANES - 1) as f32 * LANE_H;
        // a gap after it, as after a block: two notes end to end stay two
        let r = Rect::from_min_max(pos2(a, y), pos2((b - 1.0).max(a + 2.0), y + BAR_H));
        let id = ui.scope_id().with(("asm_note", n.shot, &n.id));
        let resp = ui.interact(r.expand2(vec2(EDGE, 1.0)), id, Sense::click_and_drag());
        let edge = |p: Pos2| {
            let (dl, dr) = ((p.x - r.left()).abs(), (p.x - r.right()).abs());
            (r.width() < 3.0 * EDGE || dl.min(dr) <= EDGE).then_some(dl < dr)
        };
        let held = app.asm.note_drag.as_ref().is_some_and(|d| d.shot == n.shot && d.id == n.id);
        let color = if app.notes.selected.as_ref() == Some(&n.id) {
            Color32::from_rgb(0xff, 0xea, 0xb0)
        } else if resp.hovered() {
            Color32::from_rgb(0xf6, 0xd0, 0x7c)
        } else {
            NOTE_BAR
        };
        ui.painter().rect_filled(r, 0.0, color);
        if held || resp.hover_pos().is_some_and(|p| edge(p).is_some()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            if let Some(left) = ui.input(|i| i.pointer.press_origin()).and_then(edge) {
                grab = Some((k, left));
            }
        }
        if resp.clicked() {
            go = Some((n.id.clone(), n.from));
        } else if app.asm.note_drag.is_none() && resp.dragged_by(egui::PointerButton::Primary) {
            // by its middle: the ruler under it
            scrub = resp.interact_pointer_pos();
        }
        if app.asm.note_drag.is_none() && !resp.dragged() {
            resp.tip_at_pointer(n.tip());
        }
    }
    if let Some((k, left)) = grab {
        let n = app.asm.notes[k].clone();
        app.asm_note_drag_start(&n, left);
    } else if let Some(p) = scrub.filter(|_| !app.asm.panning) {
        app.stop();
        app.set_pos(s.frame(p.x).floor() as i64);
    }
    if app.asm.note_drag.is_some() {
        let (at, down) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_down()));
        if let Some(p) = at {
            app.asm_note_drag_to(s.frame(p.x).floor() as i64);
        }
        if !down {
            app.asm_note_drag_end();
        }
    }
    if let Some((id, from)) = go {
        app.go_to_note(&id, from);
        app.notes.reveal = true;
    }
}
