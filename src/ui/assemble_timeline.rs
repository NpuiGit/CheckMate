//! Timeline of the Assemble workspace: tools, ruler, shots on one or two tracks.

use super::assemble::dragging;
use super::theme::Tip as _;
use super::*;
use crate::app::{shot_name, Dragged, Place, Tool, HK_SNAP, HK_TOOLS};
use crate::edit::{Edit, Item};
use crate::i18n::tr;

const TOOLS_H: f32 = 28.0;
/// Ruler, above the bars of the notes.
const RULER_H: f32 = 20.0;
const ONE_H: f32 = 52.0;
const TWO_H: f32 = 50.0;
const TRACK_GAP: f32 = 4.0;
const BAR_H: f32 = 10.0;
/// Room of the triangle, left of the tracks.
const SIDE_W: f32 = 22.0;
/// Distance to a cut within which things snap, and to the end of a block within which it is grabbed (points).
const SNAP: f32 = 8.0;
const GRAB: f32 = 7.0;
const MAX_PPF: f64 = 40.0;

// grays with a little of the interface's blue
const BLOCK: Color32 = Color32::from_rgb(0x44, 0x56, 0x6c);
const BLOCK_HOVER: Color32 = Color32::from_rgb(0x50, 0x64, 0x7c);
/// Every other shot of a single track, to tell where each one ends.
const BLOCK_ALT: Color32 = Color32::from_rgb(0x2d, 0x3a, 0x4a);
const BLOCK_ALT_HOVER: Color32 = Color32::from_rgb(0x39, 0x4a, 0x5e);
const BLOCK_SEL: Color32 = Color32::from_rgb(0x6b, 0x84, 0xa3);
/// Second line of a block: a little lighter than elsewhere, the blocks are lighter than the panels.
const BLOCK_TX: Color32 = Color32::from_gray(0xc8);

pub(super) fn height(app: &App) -> f32 {
    let tracks = if app.asm.two_tracks { 2.0 * TWO_H + TRACK_GAP } else { ONE_H };
    TOOLS_H + ruler_h(app) + tracks + BAR_H
}

/// Ruler and bars of the notes, above the blocks.
fn ruler_h(app: &App) -> f32 {
    RULER_H + assemble_notes::height(app)
}

/// HH:MM:SS:FF of a frame of the edit, from 00:00:00:00.
pub(super) fn timecode(pos: i64, fps: f64) -> String {
    let (n, f) = ((pos - 1).max(0), fps.round().max(1.0) as i64);
    format!("{:02}:{:02}:{:02}:{:02}", n / (3600 * f), n / (60 * f) % 60, n / f % 60, n % f)
}
/// Frames to points.
#[derive(Clone, Copy)]
pub(super) struct Scale {
    /// edit frame at the left edge
    v0: f64,
    pub(super) ppf: f64,
    left: f32,
}
impl Scale {
    pub(super) fn x(&self, f: f64) -> f32 {
        self.left + ((f - self.v0) * self.ppf) as f32
    }
    pub(super) fn frame(&self, x: f32) -> f64 {
        self.v0 + (x - self.left) as f64 / self.ppf
    }
}

/// Frames the whole edit takes, with a little room to drop a shot at the end.
fn span(app: &App) -> f64 {
    let n = app.asm.edit.last() as f64;
    n * 1.03 + 2.0
}

/// Zoom of the last frames: stays inside the edit.
fn scale(app: &mut App, r: Rect) -> Scale {
    if let Some(d) = app.asm.drag.as_ref().filter(|d| d.view.1 > 0.0) {
        return Scale { v0: d.view.0, ppf: d.view.1, left: r.left() };
    }
    let (w, n) = (r.width().max(1.0) as f64, span(app));
    let fit = w / n;
    let Some((v0, ppf)) = app.asm.zoom else { return Scale { v0: 1.0, ppf: fit, left: r.left() } };
    let ppf = ppf.clamp(fit, MAX_PPF.max(fit));
    // moved with the middle button: the edit may leave the view, but for a bit of it
    let seen = w / ppf;
    let v0 = v0.clamp(1.0 - seen * 0.9, (n - seen * 0.1).max(1.0));
    let whole = ppf <= fit * 1.001 && (v0 - 1.0).abs() * ppf < 1.0;
    app.asm.zoom = (!whole).then_some((v0, ppf));
    Scale { v0, ppf, left: r.left() }
}

/// First frame shown, when nothing is to be left empty beside the edit.
fn inside(app: &App, v0: f64, ppf: f64, w: f32) -> f64 {
    v0.clamp(1.0, (span(app) + 1.0 - w as f64 / ppf).max(1.0))
}

/// Zooms to `ppf`, `at` staying where it is.
fn zoom_to(app: &mut App, s: Scale, ppf: f64, at: f32, w: f32) {
    let f = s.frame(at);
    let ppf = ppf.max(w as f64 / span(app));
    app.asm.zoom = Some((inside(app, f - (at - s.left) as f64 / ppf, ppf, w), ppf));
}

pub(super) fn show(app: &mut App, ui: &mut egui::Ui, rect: Rect) {
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), TOOLS_H));
    let area = Rect::from_min_max(pos2(rect.left() + SIDE_W, top.bottom()), pos2(rect.right(), rect.bottom() - BAR_H));
    let mut s = scale(app, area);
    // follows the playhead
    if app.play.playing && app.asm.zoom.is_some() {
        let x = s.x(app.asm.pos as f64);
        if x < area.left() || x > area.right() - 20.0 {
            let v0 = inside(app, app.asm.pos as f64 - 20.0 / s.ppf, s.ppf, area.width());
            app.asm.zoom = Some((v0, s.ppf));
            s = scale(app, area);
        }
    }
    tool_row(app, ui, top, area, s);
    app.asm.drop_at = None;
    let tracks = Rect::from_min_max(pos2(area.left(), area.top() + ruler_h(app)), area.max);
    let n = if app.asm.two_tracks { 2 } else { 1 };
    let h = if n == 2 { TWO_H } else { ONE_H };
    let track = |k: usize| {
        Rect::from_min_size(pos2(area.left(), tracks.top() + k as f32 * (h + TRACK_GAP)), vec2(area.width(), h))
    };
    for k in 0..n {
        ui.painter().rect_filled(track(k), 0.0, theme::FIELD);
    }
    fold_button(app, ui, Rect::from_min_size(pos2(rect.left(), tracks.top()), vec2(SIDE_W - 5.0, h)));
    if app.asm.edit.is_empty() {
        let t = if app.asm.adding > 0 { tr("Lecture des médias…") } else { tr("Déposez des shots ici") };
        ui.painter().text(tracks.center(), Align2::CENTER_CENTER, t, FontId::proportional(13.0), theme::TX3);
        return drop_place(app, ui, area, s);
    }
    wheel(app, ui, area, s);
    // under the blocks: the empty parts of the tracks
    let back = ui.interact(tracks, ui.scope_id().with("asm_back"), Sense::click_and_drag());
    if back.drag_started_by(egui::PointerButton::Primary) {
        let mods = ui.input(|i| i.modifiers);
        lasso_start(app, ui, s, mods.command || mods.shift);
    }
    hole_menu(app, &back, tracks, s);
    if back.clicked() {
        app.asm.selected.clear();
        if let Some(p) = back.interact_pointer_pos() {
            app.stop();
            app.set_pos(s.frame(p.x).floor() as i64);
        }
    }
    let clip = ui.clip_rect();
    ui.set_clip_rect(area.expand2(vec2(1.0, 2.0)).intersect(clip));
    ruler(app, ui, Rect::from_min_size(area.min, vec2(area.width(), ruler_h(app))), s);
    assemble_notes::bars(app, ui, area.top() + RULER_H, area.x_range(), s);
    let items = app.asm.edit.items.clone();
    // the next shot is on top where two overlap
    for (i, it) in items.iter().enumerate() {
        let tr = track(if n == 2 { i % 2 } else { 0 });
        // two tracks: the handles don't hide the neighbours, they are on the other track
        if n == 2 {
            handles(app, ui, it, tr, s);
        }
        // where the next shot starts to hide it
        let next = if n == 1 { items[i + 1..].iter().map(|k| k.start).min() } else { None };
        let cover = next.map_or(f32::INFINITY, |k| s.x(k as f64));
        block_ui(app, ui, it, tr, s, n == 1 && i % 2 == 1, cover);
    }
    // settings just asked for: over the middle of the block, or of the part of it on screen
    if let Some(i) = app.asm.window.filter(|_| app.asm.window_ask).and_then(|id| items.iter().position(|i| i.id == id))
    {
        let r = block_rect(&items[i], track(if n == 2 { i % 2 } else { 0 }), s);
        let (a, b) = (r.left().max(area.left()), r.right().min(area.right()));
        let x = if a < b { (a + b) / 2.0 } else { r.center().x.clamp(area.left(), area.right()) };
        let count = app.asm.window_at.map_or(0, |w| w.1);
        app.asm.window_at = Some((pos2(x, r.top()), count + 1));
        app.asm.window_ask = false;
    }
    lasso(app, ui, s, |i| track(if n == 2 { i % 2 } else { 0 }));
    drag(app, ui, s);
    playhead(app, ui, area, s);
    drop_place(app, ui, area, s);
    ui.set_clip_rect(clip);
    scrollbar(
        app,
        ui,
        Rect::from_min_max(pos2(area.left(), area.bottom() + 3.0), pos2(area.right(), rect.bottom())),
        s,
    );
}

// ====================================================================== tools
fn tool_row(app: &mut App, ui: &mut egui::Ui, r: Rect, area: Rect, s: Scale) {
    let b = |id: &'static str, r: Rect, l: egui::Layout| egui::UiBuilder::new().id_salt(id).max_rect(r).layout(l);
    let size = vec2(34.0, TOOLS_H - 4.0);
    ui.scope_builder(b("tools", r, egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let back = Rect::from_min_size(r.min, vec2(7.0 * 36.0 + 2.0, TOOLS_H));
        ui.painter().rect_filled(back, theme::R, theme::FIELD);
        ui.add_space(2.0);
        let tools = [
            (Tool::Select, "cursor", "Sélection : déplacer les shots, étirer leurs bords"),
            (Tool::Push, "arrow-fat-lines-right", "Déplacer un shot et tous ceux qui le suivent"),
            (Tool::Trim, "arrows-out-line-horizontal", "Trim : change le cut in ou le cut out"),
            (Tool::Roll, "split-horizontal", "Roll : déplace la coupe entre deux shots"),
            (Tool::Slip, "arrows-left-right", "Slip : d'autres images, à la même place"),
            (Tool::Speed, "gauge", "Vitesse : étire le shot"),
            (
                Tool::Place,
                "bounding-box",
                "Position et échelle : glisser l'image, ou un coin de son cadre, dans le viewer",
            ),
        ];
        for (k, (t, icon, tip)) in tools.into_iter().enumerate() {
            let on = app.asm.tool == t;
            let mut tip = app.hotkeys.tip(tr(tip), &HK_TOOLS[k]);
            if t == Tool::Trim {
                tip += "\n";
                tip += tr("Clic droit, ou second clic : les shots suivants bougent ou non");
            }
            let resp = icons::Button::new(icon, size, 17.0).on(on).menu(t == Tool::Trim).tip(&tip).show(ui);
            if t == Tool::Trim {
                let open = resp.secondary_clicked() || (on && resp.clicked());
                trim_menu(app, &resp, open);
            }
            if resp.clicked() {
                app.asm.tool = t;
            }
        }
        ui.add_space(10.0);
        let tip =
            app.hotkeys.tip(tr("Aimant : se caler sur les coupes (Alt : l'inverse, le temps d'un geste)"), &HK_SNAP);
        if icons::Button::new("magnet-straight", size, 17.0).on(app.asm.snap).tip(&tip).show(ui).clicked() {
            app.asm.snap = !app.asm.snap;
            app.settings.set("assemble/snap", app.asm.snap);
        }
        ui.add_space(10.0);
        let undo = app.asm.can_undo();
        let redo = app.asm.can_redo();
        ui.add_enabled_ui(undo, |ui| {
            if icons::Button::new("undo", size, 17.0)
                .tip(tr("Annuler le dernier changement du montage"))
                .show(ui)
                .clicked()
            {
                app.asm_undo();
            }
        });
        ui.add_enabled_ui(redo, |ui| {
            if icons::Button::new("arrow-u-up-right", size, 17.0).tip(tr("Rétablir")).show(ui).clicked() {
                app.asm_redo();
            }
        });
        if app.asm.adding > 0 {
            ui.add_space(10.0);
            theme::hint(ui, tr("Lecture des médias…"));
        }
    });
    let zr = r.with_min_x((r.right() - 230.0).max(r.left() + 376.0));
    ui.scope_builder(b("zoom", zr, egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let small = vec2(26.0, TOOLS_H - 4.0);
        if icons::Button::new("arrows-horizontal", small, 16.0).tip(tr("Voir tout le montage")).show(ui).clicked() {
            app.asm.zoom = None;
        }
        // around the playhead when it is on screen
        let x = s.x(app.asm.pos as f64);
        let at = if area.x_range().contains(x) { x } else { area.center().x };
        let fit = area.width() as f64 / span(app);
        let top = (MAX_PPF / fit).max(1.0).ln().max(1e-6);
        if icons::Button::new("magnifying-glass-plus", small, 16.0)
            .tip(tr("Zoomer (Ctrl + molette). Clic milieu : se déplacer dans la timeline"))
            .show(ui)
            .clicked()
        {
            zoom_to(app, s, s.ppf * 1.5, at, area.width());
        }
        let mut t = ((s.ppf / fit).max(1.0).ln() / top) as f32;
        if ui.available_width() > 150.0 && theme::slider(ui, &mut t, 0.0..=1.0, 104.0, None).changed() {
            zoom_to(app, s, fit * (t as f64 * top).exp(), at, area.width());
        }
        if icons::Button::new("magnifying-glass-minus", small, 16.0).tip(tr("Dézoomer")).show(ui).clicked() {
            zoom_to(app, s, s.ppf / 1.5, at, area.width());
        }
    });
}

fn trim_menu(app: &mut App, r: &egui::Response, open: bool) {
    let mut pick = None;
    let set = open.then_some(egui::SetOpenCommand::Toggle);
    egui::Popup::from_response(r).open_memory(set).align(egui::RectAlign::TOP_START).show(|ui| {
        theme::menu(ui, 260.0);
        for (v, t) in [(false, "Les autres shots ne bougent pas"), (true, "Les shots suivants se décalent")] {
            if theme::item_check(ui, app.asm.ripple == v, tr(t), "").clicked() {
                pick = Some(v);
                ui.close();
            }
        }
    });
    if let Some(v) = pick {
        app.asm.ripple = v;
        app.asm.tool = Tool::Trim;
        app.settings.set("assemble/ripple", v);
    }
}

/// Triangle that unfolds the timeline on two tracks.
fn fold_button(app: &mut App, ui: &mut egui::Ui, r: Rect) {
    let resp = ui.interact(r, ui.scope_id().with("asm_fold"), Sense::click());
    ui.painter().rect_filled(r, 3.0, if resp.hovered() { theme::HOVER } else { theme::RAISE });
    let icon = if app.asm.two_tracks { "caret-down-fill" } else { "caret-right-fill" };
    icons::draw_sized(ui.painter(), r, icon, 11.0, if resp.hovered() { Color32::WHITE } else { theme::TX2 });
    let tip = if app.asm.two_tracks {
        tr("Tout sur une piste")
    } else {
        tr("Un shot sur deux sur une seconde piste, avec les poignées")
    };
    if resp.tip(tip).clicked() {
        app.asm.two_tracks = !app.asm.two_tracks;
        app.settings.set("assemble/two_tracks", app.asm.two_tracks);
    }
}

/// Right-click on a hole between two shots: takes it out.
fn hole_menu(app: &mut App, back: &egui::Response, tracks: Rect, s: Scale) {
    if back.secondary_clicked() {
        let f = back.interact_pointer_pos().map(|p| s.frame(p.x).floor() as i64);
        app.asm.hole = f.filter(|f| app.asm.edit.hole_at(*f).is_some());
    }
    let Some((f, (a, b))) = app.asm.hole.and_then(|f| Some((f, app.asm.edit.hole_at(f)?))) else { return };
    let open = back.context_menu(|ui| {
        theme::menu(ui, 220.0);
        if theme::item(ui, "trash", tr("Supprimer et raccorder"), "").clicked() {
            app.asm_edit(|e| e.close_hole_at(f));
            ui.close();
        }
    });
    if open.is_some() {
        let r = Rect::from_x_y_ranges(s.x(a as f64)..=s.x(b as f64), tracks.y_range());
        back.ctx.layer_painter(back.layer_id).with_clip_rect(tracks).rect_filled(r, 2.0, Color32::from_white_alpha(28));
    }
}

/// Ctrl + wheel zooms around the pointer, the wheel alone moves along the edit; so does the middle button, further
/// than its ends too.
fn wheel(app: &mut App, ui: &egui::Ui, area: Rect, s: Scale) {
    let middle = egui::PointerButton::Middle;
    let (pressed, down, dx) =
        ui.input(|i| (i.pointer.button_pressed(middle), i.pointer.button_down(middle), i.pointer.delta().x));
    if pressed && ui.rect_contains_pointer(area) && app.asm.drag.is_none() {
        app.asm.panning = true;
    }
    app.asm.panning &= down;
    if app.asm.panning {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if dx != 0.0 {
            app.asm.zoom = Some((s.v0 - dx as f64 / s.ppf, s.ppf));
            ui.ctx().request_repaint();
        }
        return;
    }
    let Some(p) = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p) && ui.rect_contains_pointer(area))
    else {
        return;
    };
    let (zoom, d) = ui.input(|i| (i.zoom_delta() as f64, i.smooth_scroll_delta));
    if (zoom - 1.0).abs() > 1e-4 {
        zoom_to(app, s, s.ppf * zoom, p.x, area.width());
    } else if app.asm.zoom.is_some() && d != Vec2::ZERO {
        app.asm.zoom = Some((inside(app, s.v0 - (d.x + d.y) as f64 / s.ppf, s.ppf, area.width()), s.ppf));
    }
}

fn scrollbar(app: &mut App, ui: &mut egui::Ui, r: Rect, s: Scale) {
    if app.asm.zoom.is_none() {
        return;
    }
    let n = span(app);
    let seen = r.width() as f64 / s.ppf;
    let x = |f: f64| r.left() + (f / n) as f32 * r.width();
    let left = x(s.v0 - 1.0).clamp(r.left(), r.right() - 24.0);
    let thumb =
        Rect::from_min_max(pos2(left, r.top()), pos2(x(s.v0 - 1.0 + seen).clamp(left + 24.0, r.right()), r.bottom()));
    let resp = ui.interact(r, ui.scope_id().with("asm_scroll"), Sense::click_and_drag());
    if resp.dragged() {
        let v0 = s.v0 + resp.drag_delta().x as f64 / r.width() as f64 * n;
        app.asm.zoom = Some((inside(app, v0, s.ppf, r.width()), s.ppf));
    } else if let Some(p) = resp.interact_pointer_pos().filter(|p| resp.clicked() && !thumb.contains(*p)) {
        let v0 = (p.x - r.left()) as f64 / r.width() as f64 * n - seen / 2.0;
        app.asm.zoom = Some((inside(app, v0, s.ppf, r.width()), s.ppf));
    }
    let c = if resp.hovered() || resp.dragged() { theme::TX3 } else { theme::RAIL };
    ui.painter().rect_filled(thumb.shrink2(vec2(0.0, 1.0)), 3.0, c);
}

// ====================================================================== ruler, playhead
/// Frames between two labels `room` points wide.
fn tick_step(ppf: f64, room: f64) -> i64 {
    let steps = (0..7).flat_map(|e| [1, 2, 5].map(|k| k * 10i64.pow(e)));
    steps.clone().find(|n| *n as f64 * ppf >= room).or(steps.last()).unwrap_or(1)
}

/// Always in frames: the TC button is for the picture.
fn ruler(app: &mut App, ui: &mut egui::Ui, r: Rect, s: Scale) {
    let resp = ui.interact(r, ui.scope_id().with("asm_ruler"), Sense::click_and_drag());
    if let Some(p) = resp.interact_pointer_pos().filter(|_| !app.asm.panning) {
        if resp.drag_started() {
            app.stop();
        }
        let f = s.frame(p.x).floor() as i64;
        if f != app.asm.pos {
            app.set_pos(f);
        }
    }
    let p = ui.painter();
    let step = tick_step(s.ppf, 60.0);
    // in and out points
    if app.asm.inp.is_some() || app.asm.out.is_some() {
        let (a, b) = (s.x(app.lo() as f64), s.x(app.hi() as f64 + 1.0));
        p.rect_filled(
            Rect::from_min_max(pos2(a, r.top() + RULER_H - 4.0), pos2(b, r.top() + RULER_H - 1.0)),
            0.0,
            theme::AMBER,
        );
    }
    // round numbers, after 1
    let at = |k: i64| (k * step).max(1);
    let (from, to) = ((s.frame(r.left()) as i64 / step).max(0), s.frame(r.right()) as i64 / step + 1);
    for k in from..=to {
        let f = at(k);
        let x = s.x(f as f64).round() + 0.5;
        p.vline(x, r.top() + 5.0..=r.top() + 14.0, Stroke::new(1.0, theme::RAIL));
        let g = p.layout_no_wrap(f.to_string(), FontId::proportional(11.5), theme::TX3);
        // no half number at the right end
        if x + 4.0 + g.size().x <= r.right() {
            p.galley(pos2(x + 4.0, r.top() + 10.0 - g.size().y / 2.0), g, theme::TX3);
        }
    }
}

fn playhead(app: &App, ui: &egui::Ui, area: Rect, s: Scale) {
    let (a, b) = (s.x(app.asm.pos as f64), s.x(app.asm.pos as f64 + 1.0));
    let p = ui.painter();
    if b - a > 3.0 {
        p.rect_filled(
            Rect::from_x_y_ranges(a..=b, area.top() + ruler_h(app)..=area.bottom()),
            0.0,
            Color32::from_white_alpha(26),
        );
    }
    let x = a.max(area.left() + 1.0);
    p.vline(x, area.top() + 12.0..=area.bottom(), Stroke::new(2.0, Color32::WHITE));
    let y = area.top() + 12.0;
    let tri = vec![pos2(x - 5.0, y - 7.0), pos2(x + 5.0, y - 7.0), pos2(x, y)];
    p.add(egui::Shape::convex_polygon(tri, Color32::WHITE, Stroke::NONE));
}

// ====================================================================== shots
fn block_rect(it: &Item, track: Rect, s: Scale) -> Rect {
    let (a, b) = (s.x(it.start as f64), s.x(it.end() as f64));
    Rect::from_min_max(pos2(a, track.top()), pos2((b - 1.0).max(a + 1.0), track.bottom()))
}

/// Images around the cut, as far as the media goes.
fn handles(app: &App, ui: &egui::Ui, it: &Item, track: Rect, s: Scale) {
    let r = block_rect(it, track, s);
    let (before, after) = it.sides();
    let w = |n: i64| (n as f64 * 100.0 / it.speed.abs() * s.ppf) as f32;
    let left = Rect::from_min_max(pos2(r.left() - w(before), r.top()), r.left_bottom());
    let right = Rect::from_min_max(r.right_top(), pos2(r.right() + w(after), r.bottom()));
    let sel = app.asm.selected.contains(&it.id);
    for (h, n) in [(left, before), (right, after)] {
        if h.width() < 1.0 {
            continue;
        }
        let p = ui.painter();
        p.rect_filled(h, 2.0, if sel { BLOCK_SEL } else { BLOCK }.gamma_multiply(0.42));
        p.rect_stroke(h, 2.0, Stroke::new(1.0, Color32::from_white_alpha(38)), egui::StrokeKind::Inside);
        if h.width() > 16.0 {
            p.text(h.center(), Align2::CENTER_CENTER, n.to_string(), FontId::proportional(11.0), theme::TX3);
        }
    }
}

fn block_ui(app: &mut App, ui: &mut egui::Ui, it: &Item, track: Rect, s: Scale, alt: bool, cover: f32) {
    let r = block_rect(it, track, s);
    if r.right() < ui.clip_rect().left() || r.left() > ui.clip_rect().right() {
        return;
    }
    let resp = ui.interact(r, ui.scope_id().with(("asm_block", it.id)), Sense::click_and_drag());
    let sel = app.asm.selected.contains(&it.id);
    let failed = app.asm.failed.get(&it.id).cloned();
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    let bg = match (sel, resp.hovered()) {
        (true, _) => BLOCK_SEL,
        (_, true) if alt => BLOCK_ALT_HOVER,
        (_, true) => BLOCK_HOVER,
        _ if alt => BLOCK_ALT,
        _ => BLOCK,
    };
    p.rect_filled(r, 2.0, bg);
    // what is written stays on the part that shows: on screen, and not under the next shot
    let seen = Rect::from_x_y_ranges(
        r.left().max(ui.clip_rect().left())..=r.right().min(ui.clip_rect().right()).min(cover),
        r.y_range(),
    );
    let mut x = seen.left() + 8.0;
    let (y1, y2) = (r.top() + 13.0, r.top() + 36.0);
    let formats = formats(app, it);
    let src = &it.source;
    let small = FontId::proportional(10.5);
    let text = |t: &str, w: f32, c: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(t.into(), small.clone(), c);
        job.wrap = egui::text::TextWrapping::truncate_at_width(w);
        p.layout_job(job)
    };
    // department, version and format, side by side under the name; none for a file, which is only itself
    let mut chips = Chips::default();
    let has_dept = !src.shot.is_empty() && !src.dept.is_empty();
    if !is_file(it) {
        let version = match src.number {
            n if n > 0 => format!("v{n:03}"),
            _ => src.name.clone(),
        };
        let format = text(&it.format, 60.0, theme::TX);
        let fw = format.size().x + if formats.len() > 1 { CHIP_PAD } else { 12.0 };
        let (d, v) = (text(&src.dept, 130.0, theme::TX), text(&version, 90.0, theme::TX));
        let (dw, vw) = (d.size().x + CHIP_PAD, v.size().x + CHIP_PAD);
        const GAP: f32 = 4.0;
        const DEPT_MIN: f32 = 50.0;
        let mut room = seen.width() - 13.0;
        let with_format = room >= fw;
        if with_format {
            room -= fw + GAP;
        }
        let with_dept = has_dept && room >= DEPT_MIN;
        let with_version = has_dept && room >= DEPT_MIN + GAP + vw;
        let mut cx = seen.left() + 8.0;
        let mut place = |w: f32| {
            let c = Rect::from_min_size(pos2(cx, y2 - CHIP_H / 2.0), vec2(w, CHIP_H));
            cx += w + GAP;
            c
        };
        if with_dept {
            let w = dw.min(if with_version { room - GAP - vw } else { room });
            let d = if w < dw { text(&src.dept, w - CHIP_PAD, theme::TX) } else { d };
            chips.dept = Some((place(w), d));
        }
        if with_version {
            chips.version = Some((place(vw), v));
        }
        if with_format {
            chips.format = Some((place(fw), format));
        }
    }
    let (range, col) = match &failed {
        Some(_) => (tr("Média introuvable").to_string(), theme::RED),
        None if !it.cut_set => (tr("Cut à définir").to_string(), theme::AMBER),
        None => (format!("{} – {}", it.src_in(), it.src_out()), if it.uncovered() { theme::WARN } else { BLOCK_TX }),
    };
    if seen.width() > 14.0 {
        // what differs from the media played plainly, after the name
        let slip = (it.slip != 0).then(|| format!("{:+}", it.slip));
        let speed = (it.speed != 100.0).then(|| format!("{} %", (it.speed * 10.0).round() / 10.0));
        let marks: Vec<_> = [slip, speed]
            .into_iter()
            .flatten()
            .map(|m| p.layout_no_wrap(m, bold(11.0), theme::ON_FG))
            .map(|g| (g.clone(), g.size().x + 12.0))
            .collect();
        let marks_w: f32 = marks.iter().map(|m| m.1).sum();
        // the cut at the end of the first row, when the name keeps enough room to be told from the others
        let state = text(&range, f32::INFINITY, col);
        let full = p.layout_no_wrap(shot_name(src).into(), bold(13.0), theme::TX).size().x;
        let mut name_r = seen.right() - 4.0;
        let sx = seen.right() - 7.0 - state.size().x;
        if sx - 8.0 - x >= full.min(66.0) + if marks_w > 0.0 { marks_w + 8.0 } else { 0.0 } {
            p.galley(pos2(sx, y1 - state.size().y / 2.0), state, col);
            name_r = sx - 8.0;
        } else if (failed.is_some() || !it.cut_set) && seen.width() > 30.0 {
            // no room for the words (the tooltip of the block has them): a dot
            p.circle_filled(pos2(seen.right() - 9.0, y1), 3.0, col);
            name_r = seen.right() - 16.0;
        }
        let name = {
            let w = name_r - x;
            // the marks go before the end of a long name
            let kept = if marks_w > 0.0 && w - marks_w - 8.0 >= 40.0 { marks_w + 8.0 } else { 0.0 };
            fit_end(&p, shot_name(src), w - kept)
        };
        let np = p.with_clip_rect(Rect::from_min_max(r.min, pos2(name_r, r.bottom())).intersect(p.clip_rect()));
        np.galley(pos2(x, y1 - name.size().y / 2.0), name.clone(), theme::TX);
        x += name.size().x + 8.0;
        for (g, w) in marks {
            let b = Rect::from_min_size(pos2(x, y1 - 7.5), vec2(w - 4.0, 15.0));
            if b.right() > name_r + 4.0 {
                break;
            }
            p.rect_filled(b, 3.0, theme::ON);
            p.galley(pos2(x + 4.0, y1 - g.size().y / 2.0), g, theme::ON_FG);
            x += w;
        }
    }
    // images in memory
    for &(a, b) in app.asm.cached.get(&it.id).into_iter().flatten() {
        let (a, b) = (s.x(a.max(it.start) as f64), s.x((b + 1).min(it.end()) as f64));
        p.rect_filled(Rect::from_min_max(pos2(a, r.bottom() - 3.0), pos2(b, r.bottom())), 0.0, theme::CACHE_A);
    }
    if sel || failed.is_some() {
        let c = if failed.is_some() { theme::RED } else { Color32::WHITE };
        p.rect_stroke(r, 2.0, Stroke::new(1.5, c), egui::StrokeKind::Inside);
    }
    mouse(app, ui, it, r, &resp, s);
    block_menu(app, &resp, it, &formats);
    if let Some((c, t)) = chips.dept {
        let r = chip(ui, ("asm_dept", it.id), c, t, true);
        egui::Popup::menu(&r).align(egui::RectAlign::TOP_START).show(|ui| {
            theme::menu(ui, 160.0);
            dept_items(app, ui, it);
        });
    }
    if let Some((c, t)) = chips.version {
        let r = chip(ui, ("asm_version", it.id), c, t, true);
        egui::Popup::menu(&r).align(egui::RectAlign::TOP_START).show(|ui| {
            theme::menu(ui, 160.0);
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| version_items(app, ui, it));
        });
    }
    if let Some((c, t)) = chips.format {
        let r = chip(ui, ("asm_format", it.id), c, t, formats.len() > 1);
        if formats.len() > 1 {
            egui::Popup::menu(&r).align(egui::RectAlign::TOP_START).show(|ui| {
                theme::menu(ui, 110.0);
                format_items(app, ui, it, &formats);
            });
        }
    }
    if app.asm.drag.is_none() && !dragging(app) {
        let c = app.asm_clip(it.id).map(|c| c.label()).unwrap_or_else(|| it.source.name.clone());
        let mut tip = crate::tf!(
            "{c}\nFrames {} – {} · cut {} – {} · {} images",
            "{c}\nFrames {} – {} · cut {} – {} · {} frames",
            it.first,
            it.last,
            it.src_in(),
            it.src_out(),
            it.len()
        );
        if it.uncovered() {
            tip += "\n";
            tip += tr("Le média n'a pas toutes les images du cut");
        }
        if let Some(e) = failed {
            tip = e;
        }
        resp.tip(tip);
    }
}

/// Shot name in `w` points. Cut from its start: the shots of a project often share it, and differ at the end.
fn fit_end(p: &egui::Painter, name: &str, w: f32) -> std::sync::Arc<egui::Galley> {
    let lay = |t: String| p.layout_no_wrap(t, bold(13.0), theme::TX);
    let full = lay(name.into());
    if full.size().x <= w {
        return full;
    }
    let mut g = full;
    for (i, _) in name.char_indices().skip(1) {
        g = lay(format!("…{}", &name[i..]));
        if g.size().x <= w {
            break;
        }
    }
    g
}

/// A file or a sequence dropped from the explorer, not a version of the project.
fn is_file(it: &Item) -> bool {
    it.source.shot.is_empty() && it.source.loose
}

/// Formats the version exists in.
fn formats(app: &App, it: &Item) -> Vec<String> {
    let mut l: Vec<String> = vec![];
    if is_file(it) {
        return l;
    }
    for q in app.asm_clip(it.id).iter().flat_map(|c| &c.version.sequences) {
        let e = q.ext_upper();
        if !l.contains(&e) {
            l.push(e);
        }
    }
    l
}

/// Room a chip takes around its text, with the arrow of its list.
const CHIP_PAD: f32 = 25.0;
const CHIP_H: f32 = 16.0;

/// Lists shown on a block.
#[derive(Default)]
struct Chips {
    dept: Option<(Rect, std::sync::Arc<egui::Galley>)>,
    version: Option<(Rect, std::sync::Arc<egui::Galley>)>,
    format: Option<(Rect, std::sync::Arc<egui::Galley>)>,
}

/// Small button of a block: what is chosen, with an arrow when it opens a list.
fn chip(
    ui: &egui::Ui,
    id: (&'static str, u64),
    r: Rect,
    text: std::sync::Arc<egui::Galley>,
    list: bool,
) -> egui::Response {
    let sense = if list { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(r, ui.scope_id().with(id), sense);
    let p = ui.painter();
    // a darker shade of the block, whatever its color: quieter than the name
    p.rect_filled(r, 3.0, Color32::from_black_alpha(if list && resp.hovered() { 140 } else { 85 }));
    let x = if list { r.left() + (r.width() - 13.0 - text.size().x) / 2.0 } else { r.center().x - text.size().x / 2.0 };
    p.galley(pos2(x, r.center().y - text.size().y / 2.0), text, theme::TX);
    if list {
        let caret = Rect::from_center_size(pos2(r.right() - 9.0, r.center().y), vec2(10.0, 10.0));
        icons::draw_sized(p, caret, "caret-down", 9.0, theme::TX2);
    }
    resp
}

fn format_items(app: &mut App, ui: &mut egui::Ui, it: &Item, formats: &[String]) {
    for f in formats {
        if theme::item_check(ui, *f == it.format, f, "").clicked() && *f != it.format {
            app.asm_set_format(it.id, f.clone());
        }
    }
}

fn version_items(app: &mut App, ui: &mut egui::Ui, it: &Item) {
    for v in app.asm_dept_versions(it.id) {
        let on = v.path == it.source.path;
        if theme::item_check(ui, on, &v.short(), "").clicked() && !on {
            app.asm_set_version(it.id, v);
        }
    }
}

fn dept_items(app: &mut App, ui: &mut egui::Ui, it: &Item) {
    for d in app.asm_depts(it.id) {
        if theme::item_check(ui, d == it.source.dept, &d, "").clicked() && d != it.source.dept {
            app.asm_set_dept(it.id, d);
        }
    }
}

fn block_menu(app: &mut App, resp: &egui::Response, it: &Item, formats: &[String]) {
    resp.context_menu(|ui| {
        theme::menu(ui, 240.0);
        if theme::item(ui, "sliders-horizontal", tr("Réglages du shot…"), "").clicked() {
            app.asm_open_settings(it.id);
        }
        // for all the shots selected, when it is one of them
        let ids = if app.asm.selected.contains(&it.id) { app.asm_targets() } else { vec![it.id] };
        if theme::item_check(ui, it.reversed(), tr("Lire à l'envers"), "").clicked() {
            app.asm_edit(|e| {
                for id in &ids {
                    let speed = e.get(*id).map_or(100.0, |i| i.speed);
                    e.set_speed(*id, speed.copysign(-it.speed));
                }
            });
        }
        if theme::item(ui, "", tr("Ouvrir dans Compare"), "").clicked() {
            app.asm_open_in_compare(it.id, false);
            return;
        }
        if app.asm_in_browser(it.id).is_some()
            && theme::item(ui, "", tr("Ouvrir dans le navigateur"), "")
                .tip(tr("Montre où se trouve ce shot dans le navigateur"))
                .clicked()
        {
            app.asm_reveal(it.id);
        }
        // the block may be too small for its own lists
        if !it.source.dept.is_empty() {
            theme::menu_line(ui);
            dept_items(app, ui, it);
            theme::menu_line(ui);
            version_items(app, ui, it);
        }
        if formats.len() > 1 {
            theme::menu_line(ui);
            format_items(app, ui, it, formats);
        }
        theme::menu_line(ui);
        if theme::item(ui, "trash", tr("Retirer du montage"), "").clicked() {
            app.asm_remove(&ids, false);
        }
        if theme::item(ui, "", tr("Retirer et raccorder"), "").clicked() {
            app.asm_remove(&ids, true);
        }
        if app.asm.edit.hole_after(it.id).is_some()
            && theme::item(ui, "", tr("Supprimer l'espace qui suit"), "").clicked()
        {
            app.asm_edit(|e| e.close_hole(it.id));
        }
        theme::menu_line(ui);
        let dir = folder_of(&it.source.path);
        if theme::item(ui, "folder-open", tr("Ouvrir le dossier"), "").clicked() {
            open_folder(&it.source.path);
        }
        if theme::item(ui, "copy", tr("Copier le chemin"), "").clicked() {
            ui.ctx().copy_text(shown_path(dir));
        }
    });
}

// ====================================================================== mouse on the shots
/// What a drag starting at `x` changes, with the current tool.
fn grabbed(app: &App, it: &Item, r: Rect, x: f32) -> Dragged {
    let e = &app.asm.edit;
    let grab = GRAB.min(r.width() / 4.0);
    let left_half = x < r.center().x;
    let before = || e.items.iter().find(|i| i.id != it.id && i.end() == it.start);
    let after = || e.items.iter().find(|i| i.id != it.id && i.start == it.end());
    match app.asm.tool {
        Tool::Push => Dragged::Push(it.id),
        Tool::Trim if left_half => Dragged::In(it.id),
        Tool::Trim => Dragged::Out(it.id),
        Tool::Roll => match if left_half { before().map(|b| (b.id, it.id)) } else { after().map(|a| (it.id, a.id)) } {
            Some((a, b)) => Dragged::Roll(a, b),
            None if left_half => Dragged::In(it.id),
            None => Dragged::Out(it.id),
        },
        Tool::Slip => Dragged::Slip(it.id),
        Tool::Speed => Dragged::Speed(it.id),
        _ if x < r.left() + grab => Dragged::In(it.id),
        _ if x > r.right() - grab => Dragged::Out(it.id),
        _ => Dragged::Move(it.id),
    }
}

fn mouse(app: &mut App, ui: &egui::Ui, it: &Item, r: Rect, resp: &egui::Response, s: Scale) {
    let mods = ui.input(|i| i.modifiers);
    if let Some(p) = resp.hover_pos().filter(|_| app.asm.drag.is_none()) {
        ui.ctx().set_cursor_icon(match grabbed(app, it, r, p.x) {
            Dragged::In(_) | Dragged::Out(_) | Dragged::Speed(_) => egui::CursorIcon::ResizeHorizontal,
            Dragged::Roll(..) | Dragged::Slip(_) => egui::CursorIcon::ResizeColumn,
            _ => egui::CursorIcon::Default,
        });
    }
    if resp.double_clicked() {
        app.asm_open_settings(it.id);
    } else if resp.clicked() {
        if mods.shift {
            app.asm_select_to(it.id, mods.command);
        } else {
            if !mods.command {
                app.asm.selected = [it.id].into();
            } else if !app.asm.selected.remove(&it.id) {
                app.asm.selected.insert(it.id);
            }
            app.asm.anchor = Some(it.id);
        }
    } else if resp.secondary_clicked() && !app.asm.selected.contains(&it.id) {
        app.asm.selected = [it.id].into();
    }
    if resp.drag_started_by(egui::PointerButton::Primary) && (mods.command || mods.shift) {
        // blocks that touch leave no empty place to start from
        lasso_start(app, ui, s, true);
    } else if resp.drag_started_by(egui::PointerButton::Primary) {
        // where the button went down: egui starts the drag a few points later
        let from = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
        if let Some(p) = from {
            if !app.asm.selected.contains(&it.id) {
                app.asm.selected = [it.id].into();
            }
            app.asm_drag_start(grabbed(app, it, r, p.x), s.frame(p.x), (s.v0, s.ppf));
        }
    }
}

/// Offset that brings one of the `edges` (frames) moved by `d` on a cut, when one is near enough.
fn snapped(edges: &[i64], d: f64, cuts: &[i64], ppf: f64) -> Option<(i64, i64)> {
    let near = edges.iter().flat_map(|e| cuts.iter().map(move |c| (*c, *e)));
    let gap = |(c, e): (i64, i64)| (e as f64 + d - c as f64).abs() * ppf;
    let best = near.min_by(|a, b| gap(*a).total_cmp(&gap(*b)))?;
    (gap(best) <= SNAP as f64).then_some((best.0 - best.1, best.0))
}

/// Starts a selection rectangle where the button went down; `add`: besides the shots selected already.
fn lasso_start(app: &mut App, ui: &egui::Ui, s: Scale, add: bool) {
    let Some(p) = ui.input(|i| i.pointer.press_origin()) else { return };
    let before = if add { app.asm.selected.clone() } else { Default::default() };
    app.asm.lasso = Some(crate::app::Lasso { from: (s.frame(p.x), p.y), before });
}

/// Selects the shots the rectangle touches, until the button is released.
fn lasso(app: &mut App, ui: &egui::Ui, s: Scale, track: impl Fn(usize) -> Rect) {
    let Some(l) = &app.asm.lasso else { return };
    let (down, pos, cancel) =
        ui.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos(), i.key_pressed(Key::Escape)));
    if cancel {
        app.asm.selected = l.before.clone();
    }
    let Some(pos) = pos.filter(|_| down && !cancel) else {
        app.asm.lasso = None;
        return;
    };
    let r = Rect::from_two_pos(pos2(s.x(l.from.0), l.from.1), pos);
    let mut now = l.before.clone();
    let items = app.asm.edit.items.iter().enumerate();
    now.extend(items.filter(|(k, i)| block_rect(i, track(*k), s).intersects(r)).map(|(_, i)| i.id));
    app.asm.selected = now;
    ui.painter().rect(
        r,
        0.0,
        Color32::from_white_alpha(22),
        Stroke::new(1.0, Color32::from_white_alpha(190)),
        egui::StrokeKind::Inside,
    );
    // the blocks under it are already drawn
    ui.ctx().request_repaint();
}

/// Follows a drag started on a shot, until the button is released.
fn drag(app: &mut App, ui: &egui::Ui, s: Scale) {
    let Some(g) = &app.asm.drag else { return };
    let (what, base, from) = (g.what, g.base.clone(), g.from);
    if matches!(what, Dragged::Settings(_) | Dragged::Place(_)) {
        return;
    }
    let (down, pos, alt, cancel) =
        ui.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos(), i.modifiers.alt, i.key_pressed(Key::Escape)));
    if cancel {
        app.asm_drag_to(|e| *e = base, |_| None);
        app.asm_drag_end();
        return;
    }
    let Some(pos) = pos.filter(|_| down) else { return app.asm_drag_end() };
    let d = s.frame(pos.x) - from;
    // what moves, and the edges that snap
    let moved: Vec<u64> = match what {
        Dragged::Move(_) => app.asm.selected.iter().copied().collect(),
        Dragged::Push(id) => {
            let from = base.get(id).map_or(0, |i| i.start);
            base.items.iter().filter(|i| i.start >= from).map(|i| i.id).collect()
        }
        _ => vec![],
    };
    let item = |id: u64| base.get(id);
    let edges: Vec<i64> = match what {
        Dragged::Move(id) => item(id).map(|i| vec![i.start, i.end()]).unwrap_or_default(),
        Dragged::In(id) | Dragged::Push(id) => item(id).map(|i| vec![i.start]).unwrap_or_default(),
        Dragged::Out(id) | Dragged::Speed(id) | Dragged::Roll(id, _) => {
            item(id).map(|i| vec![i.end()]).unwrap_or_default()
        }
        _ => vec![],
    };
    let mut still = base.clone();
    still.items.retain(|i| !moved.contains(&i.id) && !is_part(what, i.id));
    let mut cuts = still.cuts(None);
    cuts.push(app.asm.pos);
    // a trim shows the image at its edge: the playhead follows it
    if !matches!(what, Dragged::Move(_) | Dragged::Push(_)) {
        cuts.pop();
    }
    let snap = if app.asm.snap != alt { snapped(&edges, d, &cuts, s.ppf) } else { None };
    let n = snap.map_or(d.round() as i64, |x| x.0);
    let ripple = app.asm.ripple;
    let apply = |e: &mut Edit| match what {
        Dragged::Move(_) => {
            let first = moved.iter().filter_map(|id| base.get(*id)).map(|i| i.start).min().unwrap_or(1);
            let n = n.max(1 - first);
            for id in &moved {
                if let Some(i) = base.get(*id) {
                    e.move_to(*id, i.start + n);
                }
            }
        }
        Dragged::Push(id) => e.push(id, n),
        Dragged::In(id) => e.trim_in(id, n, ripple),
        Dragged::Out(id) => e.trim_out(id, n, ripple),
        Dragged::Roll(a, b) => e.roll(a, b, n),
        Dragged::Slip(id) => {
            // the images follow the mouse: to the right, earlier ones
            if let Some(i) = e.get_mut(id) {
                let n = (d * i.speed / 100.0).round() as i64;
                i.set_slip(i.slip - n);
            }
        }
        Dragged::Speed(id) => {
            if let Some(i) = base.get(id) {
                let len = (i.len() + n).max(1);
                let speed = (i.cut_out - i.cut_in + 1) as f64 * 100.0 / len as f64;
                e.set_speed(id, speed.copysign(i.speed));
            }
        }
        Dragged::Settings(_) | Dragged::Place(_) => {}
    };
    let pos_now = app.asm.pos;
    app.asm_drag_to(apply, |e| match what {
        Dragged::In(id) => e.get(id).map(|i| i.start),
        Dragged::Out(id) => e.get(id).map(|i| i.end() - 1),
        Dragged::Roll(_, b) => e.get(b).map(|i| i.start),
        Dragged::Slip(id) => e.get(id).map(|i| pos_now.clamp(i.start, i.end() - 1)),
        _ => None,
    });
    if let Some((_, c)) = snap {
        let x = s.x(c as f64);
        ui.painter().vline(x, ui.clip_rect().y_range(), Stroke::new(1.5, theme::B));
    }
    if let Some(t) = drag_text(app, what) {
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("asm_drag")));
        let g = p.layout_no_wrap(t, FontId::proportional(13.0), Color32::WHITE);
        let at = pos2(pos.x + 14.0, ui.clip_rect().top() - g.size().y - 12.0);
        p.rect_filled(
            Rect::from_min_size(at - vec2(8.0, 4.0), g.size() + vec2(16.0, 8.0)),
            theme::R,
            Color32::from_black_alpha(220),
        );
        p.galley(at, g, Color32::WHITE);
    }
}

fn is_part(what: Dragged, id: u64) -> bool {
    match what {
        Dragged::Roll(a, b) => a == id || b == id,
        Dragged::Move(i)
        | Dragged::Push(i)
        | Dragged::In(i)
        | Dragged::Out(i)
        | Dragged::Slip(i)
        | Dragged::Speed(i) => i == id,
        Dragged::Settings(i) | Dragged::Place(i) => i == id,
    }
}

/// Values under the mouse during a drag.
fn drag_text(app: &App, what: Dragged) -> Option<String> {
    let get = |id| app.asm.edit.get(id);
    // the cut at the left or the right edge of a block: swapped in reverse
    let edge = |i: &Item, left: bool| match left != i.reversed() {
        true => format!("cut in {}", i.src_in()),
        false => format!("cut out {}", i.src_out()),
    };
    Some(match what {
        Dragged::Move(id) | Dragged::Push(id) => crate::tf!("début {}", "start {}", get(id)?.start),
        Dragged::In(id) => {
            crate::tf!("{} · {} images", "{} · {} frames", edge(get(id)?, true), get(id)?.len())
        }
        Dragged::Out(id) => {
            crate::tf!("{} · {} images", "{} · {} frames", edge(get(id)?, false), get(id)?.len())
        }
        Dragged::Roll(a, b) => format!("{} · {}", edge(get(a)?, false), edge(get(b)?, true)),
        Dragged::Slip(id) => format!("slip {:+} · {} – {}", get(id)?.slip, get(id)?.src_in(), get(id)?.src_out()),
        Dragged::Speed(id) => crate::tf!("{:.1} % · {} images", "{:.1} % · {} frames", get(id)?.speed, get(id)?.len()),
        Dragged::Settings(_) | Dragged::Place(_) => return None,
    })
}

// ====================================================================== drop from the browser
/// Where something dropped at `x` goes: on the nearest end of the shot under the mouse, at the start of a hole, or
/// after the last shot.
fn place_at(e: &Edit, x: f64, shift: bool) -> Place {
    let f = (x.floor() as i64).max(1);
    if let Some(i) = e.at(f) {
        let first = x < (i.start + i.end()) as f64 / 2.0;
        return Place::At { frame: if first { i.start } else { i.end() }, shift };
    }
    if f > e.last() {
        return Place::End;
    }
    let hole = e.items.iter().map(|i| i.end()).filter(|n| *n <= f).max().unwrap_or(1);
    Place::At { frame: hole, shift }
}

fn drop_place(app: &mut App, ui: &egui::Ui, area: Rect, s: Scale) {
    if !dragging(app) {
        return;
    }
    let (pos, ctrl) = ui.input(|i| (i.pointer.latest_pos(), i.modifiers.command));
    let Some(pos) = pos else { return };
    if app.view.rect.contains(pos) {
        app.asm.drop_at = Some(Place::End);
    } else if area.expand(10.0).contains(pos) {
        app.asm.drop_at = Some(place_at(&app.asm.edit, s.frame(pos.x), !ctrl));
    }
    let Some(place) = app.asm.drop_at else { return };
    let (f, shift) = match place {
        Place::At { frame, shift } => (frame, shift),
        _ => (app.asm.edit.append_at(), false),
    };
    let x = s.x(f as f64).max(area.left() + 1.0);
    let p = ui.painter();
    p.vline(x, area.top() + 6.0..=area.bottom(), Stroke::new(4.0, theme::B));
    if shift && f <= app.asm.edit.last() {
        let t = tr("Les suivants se décalent · Ctrl : sans décaler");
        let g = p.layout_no_wrap(t.into(), FontId::proportional(12.0), theme::TX);
        let at = pos2((x + 8.0).min(area.right() - g.size().x - 8.0), area.top() + 3.0);
        p.rect_filled(Rect::from_min_size(at - vec2(5.0, 1.0), g.size() + vec2(10.0, 3.0)), 3.0, theme::HOVER);
        p.galley(at, g, theme::TX);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::Source;

    #[test]
    fn timecodes_read_back() {
        for (f, t) in [(1, "00:00:00:00"), (25, "00:00:00:24"), (26, "00:00:01:00"), (90_001, "01:00:00:00")] {
            assert_eq!(timecode(f, 25.0), t);
        }
        assert_eq!(timecode(25, 23.976), "00:00:01:00");
    }

    #[test]
    fn labels_have_room() {
        for ppf in [0.01, 0.4, 3.0, 40.0] {
            assert!(tick_step(ppf, 60.0) as f64 * ppf >= 60.0);
        }
        assert_eq!(tick_step(1.0, 60.0), 100);
    }

    #[test]
    fn snaps_the_nearest_edge() {
        // a shot of 10 frames moved by 38.6, near a cut at 50 by its end
        assert_eq!(snapped(&[1, 11], 38.6, &[1, 30, 50], 4.0), Some((39, 50)));
        assert_eq!(snapped(&[1, 11], 34.0, &[1, 30, 50], 4.0), None);
    }

    #[test]
    fn a_drop_goes_to_the_nearest_cut() {
        let mut e = Edit::default();
        e.insert(
            vec![Item::new(Source::default(), "JPG", 1, 10), Item::new(Source::default(), "JPG", 1, 10)],
            1,
            false,
        );
        assert_eq!(place_at(&e, 3.0, true), Place::At { frame: 1, shift: true });
        assert_eq!(place_at(&e, 9.0, true), Place::At { frame: 11, shift: true });
        assert_eq!(place_at(&e, 12.0, false), Place::At { frame: 11, shift: false });
        assert_eq!(place_at(&e, 30.0, true), Place::End);
        let last = e.items[1].id;
        e.move_to(last, 31);
        assert_eq!(
            place_at(&e, 20.0, true),
            Place::At { frame: 11, shift: true },
            "in the hole, against the first shot"
        );
    }
}
