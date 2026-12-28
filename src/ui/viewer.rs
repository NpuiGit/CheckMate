//! Viewer: zoom, pan, wipe, interactions and annotation drawing.

use super::*;

// ====================================================================== viewer
pub(super) fn content_size(app: &App) -> Vec2 {
    // display space: A desqueezed (width × pixel aspect ratio)
    let (w, h) = app.base_size();
    vec2(w, h)
}

pub(super) fn viewports(rect: Rect, mode: Mode) -> Vec<Rect> {
    if mode == Mode::Side {
        let half = (rect.width() - SEP) / 2.0;
        vec![
            Rect::from_min_size(rect.min, vec2(half, rect.height())),
            Rect::from_min_size(rect.min + vec2(half + SEP, 0.0), vec2(half, rect.height())),
        ]
    } else {
        vec![rect]
    }
}

pub(super) fn to_screen(app: &App, vp: Rect, c: Vec2, p: [f32; 2]) -> Pos2 {
    vp.center() + app.view.pan + (vec2(p[0], p[1]) - c / 2.0) * app.view.zoom
}
pub(super) fn to_image(app: &App, vp: Rect, c: Vec2, s: Pos2) -> [f32; 2] {
    let v = (s - vp.center() - app.view.pan) / app.view.zoom + c / 2.0;
    [v.x, v.y]
}

/// Screen to the space of the annotations: the display space, or in Assemble the current shot, moved and scaled in it.
fn to_note(app: &App, vp: Rect, c: Vec2, s: Pos2) -> [f32; 2] {
    let p = to_image(app, vp, c, s);
    let (o, k) = app.note_space();
    [(p[0] - o[0]) / k[0], (p[1] - o[1]) / k[1]]
}
/// Eraser radius in that space.
fn eraser_r(app: &App) -> f32 {
    ERASER_R / (app.view.zoom * app.note_space().1[0]).max(1e-3)
}

// ---------------------------------------------------------------------- position and scale (Assemble)
/// The current shot can be moved and scaled with the mouse: its frame shows. Not during playback.
fn placing(app: &App) -> bool {
    app.asm.on
        && app.asm.tool == crate::app::Tool::Place
        && app.asm.cur.is_some()
        && app.annot.tool.is_none()
        && !app.play.playing
}
/// The picture of the current shot on screen.
fn place_frame(app: &App, vp: Rect, c: Vec2) -> Rect {
    let r = app.slot_rect(0);
    Rect::from_min_max(to_screen(app, vp, c, [r[0], r[1]]), to_screen(app, vp, c, [r[0] + r[2], r[1] + r[3]]))
}
/// Its corner handles, brought back inside the viewer when the picture is larger.
fn place_corners(app: &App, vp: Rect, c: Vec2) -> Vec<Pos2> {
    let (r, inside) = (place_frame(app, vp, c), vp.shrink(HANDLE));
    if !r.intersects(inside) {
        return vec![];
    }
    [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()].map(|p| inside.clamp(p)).to_vec()
}
/// Half the side of a handle, in points.
const HANDLE: f32 = 5.0;
fn place_corner(app: &App, vp: Rect, c: Vec2, at: Pos2) -> Option<Pos2> {
    place_corners(app, vp, c).into_iter().find(|p| (at - *p).abs().max_elem() <= HANDLE + 5.0)
}
fn draw_place(app: &App, p: &egui::Painter, vp: Rect, c: Vec2, pointer: Option<Pos2>) {
    let r = place_frame(app, vp, c);
    // white over a dark line: seen on any picture
    p.rect_stroke(r, 0.0, Stroke::new(3.0, Color32::from_black_alpha(130)), egui::StrokeKind::Middle);
    p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Middle);
    let m = r.center();
    for d in [vec2(7.0, 0.0), vec2(0.0, 7.0)] {
        p.line_segment([m - d, m + d], Stroke::new(3.0, Color32::from_black_alpha(130)));
        p.line_segment([m - d, m + d], Stroke::new(1.0, Color32::WHITE));
    }
    for q in place_corners(app, vp, c) {
        let h = Rect::from_center_size(q, Vec2::splat(2.0 * HANDLE));
        p.rect(h, 1.0, Color32::WHITE, Stroke::new(1.0, Color32::from_black_alpha(200)), egui::StrokeKind::Inside);
    }
    let Some(i) = app.asm.cur.and_then(|id| app.asm.edit.get(id)) else { return };
    let text = match app.view.drag {
        Some("scale") => format!("{} %", i.scale),
        Some("place") => format!("{:+}, {:+}", i.pos[0], i.pos[1]),
        _ => return,
    };
    if let Some(at) = pointer {
        let g = p.layout_no_wrap(text, FontId::proportional(13.0), Color32::WHITE);
        let b = Rect::from_min_size(at + vec2(16.0, 16.0), g.size() + vec2(16.0, 8.0));
        p.rect_filled(b, theme::R, Color32::from_black_alpha(220));
        p.galley(b.min + vec2(8.0, 4.0), g, Color32::WHITE);
    }
}

pub(super) fn fit_zoom(vp: Rect, c: Vec2) -> f32 {
    ((vp.width() - 2.0) / c.x).min((vp.height() - 2.0) / c.y).max(0.01)
}

pub(super) fn fit(app: &mut App, vp: Rect, c: Vec2) {
    app.view.zoom = fit_zoom(vp, c);
    app.view.pan = Vec2::ZERO;
    app.view.need_fit = false;
    app.view.fit_auto = true;
    app.view.fit_vp = vp.size();
}

pub(super) fn set_zoom(app: &mut App, vp: Rect, c: Vec2, z: f32, anchor: Pos2) {
    app.view.fit_auto = false;
    let z = z.clamp(0.02, 64.0);
    let z0 = app.view.zoom;
    let prev = app.view.pan;
    let before = to_image(app, vp, c, anchor);
    app.view.zoom = z;
    let after = to_screen(app, vp, c, before);
    app.view.pan += anchor - after;
    app.recenter_after_zoom(prev, z0, z);
}

pub(super) fn wipe_dir(app: &App) -> (Vec2, Vec2) {
    let a = app.cmp.wipe_angle.to_radians();
    let d = vec2(a.cos(), a.sin());
    (d, vec2(-d.y, d.x))
}

pub(super) fn viewer(app: &mut App, ui: &mut egui::Ui) {
    let rect = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    app.view.size = rect.size();
    app.view.rect = rect;
    let painter = ui.painter_at(rect);
    if app.asm.on && app.a.is_none() {
        return assemble::no_image(app, ui, rect);
    }
    if app.a.is_none() {
        let c = rect.center();
        let icon = Rect::from_center_size(c - vec2(0.0, 46.0), vec2(46.0, 46.0));
        icons::draw(&painter, icon, "film-strip", theme::TX3);
        let at = |dy: f32, t: &str, size: f32, col: Color32| {
            painter.text(c + vec2(0.0, dy), Align2::CENTER_CENTER, t, FontId::proportional(size), col);
        };
        let tr = crate::i18n::tr;
        at(1.0, tr("Aucun média ouvert"), 16.0, theme::TX);
        at(29.0, tr("Double-cliquez une version dans le navigateur pour l'ouvrir en A"), 13.0, theme::TX2);
        at(55.0, tr("Ctrl + double-clic : l'ouvrir en B · ou déposez un fichier ici"), 13.0, theme::TX3);
        return;
    }
    // Cryptomatte selection into the cache variants (after an AOV change, a click…)
    app.sync_crypto_looks();
    // crop mask offsets of A's shot
    app.crop_sync_shot();
    // outliner row under the pointer: its objects highlighted over the image
    let hover = app.outliner_hover_overlays(ui.ctx());
    // current frame images
    let f = app.play.frame;
    let (ia, ma) = app.image_for(0, f);
    let b_frame = f + app.b_offset();
    let (ib, mb) = if app.b.is_some() { app.image_for(1, b_frame) } else { (None, None) };
    app.loading = (ia.is_none() && ma.is_none()) || (app.b_active() && ib.is_none() && mb.is_none());
    // movie dragged through images not decoded yet: the nearest keyframe meanwhile
    app.view.approx = [(0, &app.a, ia.is_none() && ma.is_none()), (1, &app.b, ib.is_none() && mb.is_none())].map(
        |(which, clip, waiting)| {
            let c = clip.as_ref().filter(|c| c.shared.is_movie())?;
            if waiting {
                return c.shared.peeked(which);
            }
            c.shared.end_peek(which);
            None
        },
    );
    if ia.is_some() || ma.is_some() {
        app.view.shown[0] = ia;
    }
    if app.b.is_some() && (ib.is_some() || mb.is_some()) {
        app.view.shown[1] = ib;
    }
    if app.b.is_none() {
        app.view.shown[1] = None;
    }
    app.missing = [ma, mb];
    if app.view.shot_late && !app.play.rushing && app.view.approx.iter().all(|f| f.is_none()) {
        app.copy_viewport(ui.ctx());
    }
    if app.view.shown[0].is_none() && app.missing[0].is_none() && !app.loading {
        app.view.shown[0] = None;
    }
    let c = content_size(app);
    let vps = viewports(rect, app.cmp.mode);
    (app.view.vp_size, app.view.content) = (vps[0].size(), c);
    if app.view.fit_auto && app.view.fit_vp != vps[0].size() {
        app.view.need_fit = true;
    }
    if app.view.need_fit
        && (app.view.shown[0].is_some()
            || app.missing[0].is_some()
            || app.a.as_ref().map(|a| a.shared.size.lock().is_some()).unwrap_or(false))
    {
        fit(app, vps[0], c);
    }
    let wipe_c = app.cmp.wipe_pos.unwrap_or([c.x / 2.0, c.y / 2.0]);
    let vp_at = |pos: Pos2| -> (usize, Rect) {
        for (i, v) in vps.iter().enumerate() {
            if v.contains(pos) {
                return (i, *v);
            }
        }
        (0, vps[0])
    };
    // ---------------------------------------------------------------- mouse
    let ctx = ui.ctx().clone();
    if resp.hovered() {
        let (scroll, zd, hover, sd, shift) = ctx.input(|i| {
            (i.smooth_scroll_delta.y, i.zoom_delta(), i.pointer.hover_pos(), i.smooth_scroll_delta, i.modifiers.shift)
        });
        if shift && app.crop_frame().is_some() {
            // Shift + wheel: zooms the crop frame (tighter reframe), not the view; egui turns a Shift + wheel into a
            // horizontal scroll, so both axes count
            let d = sd.x + sd.y;
            if d.abs() > 0.0 {
                let k = (1.0f32 + 0.0030 * d).clamp(0.5, 2.0);
                app.crop_set_zoom(app.crop.zoom() * k);
            }
        } else if let Some(hp) = hover {
            let (_, vp) = vp_at(hp);
            if scroll.abs() > 0.0 {
                let k = (1.0f32 + 0.0030 * scroll).clamp(0.5, 2.0);
                set_zoom(app, vp, c, app.view.zoom * k, hp);
            } else if (zd - 1.0).abs() > 1e-4 {
                set_zoom(app, vp, c, app.view.zoom * zd, hp);
            }
        }
    }
    let (pointer, mods, middle_down, primary_pressed) =
        ctx.input(|i| (i.pointer.interact_pos(), i.modifiers, i.pointer.middle_down(), i.pointer.primary_pressed()));
    if resp.drag_started() {
        let pos = ctx.input(|i| i.pointer.press_origin()).or(pointer).unwrap_or(rect.center());
        let (vi, vp) = vp_at(pos);
        let crop_grab = mods.shift
            && !mods.command
            && !middle_down
            && resp.dragged_by(egui::PointerButton::Primary)
            && app.crop_frame().is_some();
        if crop_grab {
            // Shift + drag: moves the crop mask frame along its free axis
            app.view.drag = Some("crop");
        } else if app.layout.viewer_full
            && mods.command
            && !middle_down
            && resp.dragged_by(egui::PointerButton::Primary)
        {
            // full screen: Ctrl + drag scrubs through the shot
            app.view.drag = Some("scrub");
            app.scrub_start();
        } else if middle_down || mods.alt || !resp.dragged_by(egui::PointerButton::Primary) {
            app.view.drag = Some("pan");
        } else if let Some(id) = app.asm.cur.filter(|_| placing(app)) {
            app.asm_drag_start(crate::app::Dragged::Place(id), 0.0, (0.0, 0.0));
            app.view.drag = Some(if place_corner(app, vp, c, pos).is_some() { "scale" } else { "place" });
        } else if app.annot.tool == Some("erase") {
            app.annot.draft_vp = vi;
            app.view.drag = Some("erase");
            app.erase_begin();
            let side = if app.cmp.mode == Mode::Side { vi.min(1) as u8 } else { 0 };
            app.erase_at(side, to_note(app, vp, c, pos), eraser_r(app));
        } else if let Some(t) = app.annot.tool {
            if t != "text" {
                let ip = to_note(app, vp, c, pos);
                app.annot.draft = Some(Shape {
                    kind: t.into(),
                    pts: vec![ip, ip],
                    color: color_hex([app.annot.color.r(), app.annot.color.g(), app.annot.color.b()]),
                    width: app.annot.pen_width,
                    text: None,
                    size: None,
                    side: if app.cmp.mode == Mode::Side { vi.min(1) as u8 } else { 0 },
                });
                app.annot.draft_vp = vi;
                app.view.drag = Some("draw");
            }
        } else if app.cmp.mode == Mode::Wipe {
            let cs = to_screen(app, vp, c, wipe_c);
            let (d, _) = wipe_dir(app);
            let handle = cs - d * 90.0;
            let v = pos - cs;
            let dist = (v.x * -d.y + v.y * d.x).abs();
            if (pos - handle).length() < 14.0 {
                app.view.drag = Some("wipe_rot");
            } else if dist < 12.0 || (pos - cs).length() < 16.0 {
                app.view.drag = Some("wipe_move");
            } else {
                app.view.drag = Some("pan");
            }
        } else {
            app.view.drag = Some("pan");
        }
    }
    if resp.dragged() {
        let delta = resp.drag_delta();
        if let Some(pos) = pointer {
            let (_, vp) = vp_at(pos);
            match app.view.drag {
                Some("pan") => {
                    app.view.pan += delta;
                    // egui only starts the drag once the mouse has moved a few points (click or drag?):
                    // catch up on that start, or the image stays behind the grabbed point for the whole drag
                    if resp.drag_started() {
                        if let Some(origin) = ctx.input(|i| i.pointer.press_origin()) {
                            app.view.pan += (pos - origin) - delta;
                        }
                    }
                    app.view.fit_auto = false;
                }
                Some("draw") => {
                    // side by side: the stroke stays in the half where it started, even past the separator
                    let vp = vps.get(app.annot.draft_vp).copied().unwrap_or(vp);
                    // every pointer move since the last frame, not only the latest: fast curves stay round
                    // even when a frame takes long
                    let mut moves: Vec<Pos2> = ctx.input(|i| {
                        i.events
                            .iter()
                            .filter_map(|e| match e {
                                egui::Event::PointerMoved(p) => Some(*p),
                                _ => None,
                            })
                            .collect()
                    });
                    if moves.last() != Some(&pos) {
                        moves.push(pos);
                    }
                    let ips: Vec<[f32; 2]> = moves.iter().map(|p| to_note(app, vp, c, *p)).collect();
                    if let Some(d) = app.annot.draft.as_mut() {
                        if d.kind == "free" {
                            d.pts.extend(ips);
                        } else if let (Some(l), Some(ip)) = (d.pts.last_mut(), ips.last()) {
                            *l = *ip;
                        }
                    }
                }
                Some("erase") => {
                    let vi = app.annot.draft_vp;
                    let vp = vps.get(vi).copied().unwrap_or(vp);
                    let side = if app.cmp.mode == Mode::Side { vi.min(1) as u8 } else { 0 };
                    let r = eraser_r(app);
                    // along the whole move, so a fast swipe doesn't jump over a thin line
                    let mut moves: Vec<Pos2> = ctx.input(|i| {
                        i.events
                            .iter()
                            .filter_map(|e| match e {
                                egui::Event::PointerMoved(p) => Some(*p),
                                _ => None,
                            })
                            .collect()
                    });
                    if moves.last() != Some(&pos) {
                        moves.push(pos);
                    }
                    let mut last = pos - delta;
                    for m in moves {
                        let steps = ((m - last).length() / ERASER_R).ceil().max(1.0) as usize;
                        for k in 1..=steps {
                            let q = last + (m - last) * (k as f32 / steps as f32);
                            app.erase_at(side, to_note(app, vp, c, q), r);
                        }
                        last = m;
                    }
                }
                Some("place") => {
                    let from = ctx.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                    let d = (pos - from) / app.view.zoom.max(1e-3);
                    let id = app.asm.cur.unwrap_or_default();
                    app.asm_drag_to(
                        |e| {
                            if let Some(i) = e.get_mut(id) {
                                i.pos = [(i.pos[0] + d.x).round(), (i.pos[1] + d.y).round()];
                            }
                        },
                        |_| None,
                    );
                }
                Some("scale") => {
                    // around the center of the picture: as far from it as the mouse is, compared with the start
                    let from = ctx.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                    let center = place_frame(app, vp, c).center();
                    let k = (pos - center).length() / (from - center).length().max(1.0);
                    let id = app.asm.cur.unwrap_or_default();
                    app.asm_drag_to(
                        |e| {
                            if let Some(i) = e.get_mut(id) {
                                let s = (i.scale * k * 10.0).round() / 10.0;
                                i.scale = s.clamp(*crate::edit::SCALES.start(), *crate::edit::SCALES.end());
                            }
                        },
                        |_| None,
                    );
                }
                Some("scrub") => {
                    let k = super::scrub::frames_per_point(app, ctx.content_rect());
                    app.scrub_by(delta.x as f64 * k);
                }
                Some("crop") => {
                    let d = delta / app.view.zoom.max(1e-3);
                    app.crop_move([d.x, d.y]);
                }
                Some("wipe_move") => app.cmp.wipe_pos = Some(to_image(app, vp, c, pos)),
                Some("wipe_rot") => {
                    let cs = to_screen(app, vp, c, wipe_c);
                    let v = cs - pos;
                    let mut ang = v.y.atan2(v.x).to_degrees();
                    if mods.shift {
                        ang = (ang / 15.0).round() * 15.0;
                    }
                    app.cmp.wipe_angle = ang;
                }
                _ => {}
            }
        }
    }
    if resp.drag_stopped() {
        if app.view.drag == Some("draw") {
            if let Some(mut d) = app.annot.draft.take() {
                let (p0, p1) = (d.pts[0], *d.pts.last().unwrap());
                let big = (p0[0] - p1[0]).abs() + (p0[1] - p1[1]).abs() > 2.0 / app.view.zoom.max(1e-3);
                if big || (d.kind == "free" && d.pts.len() > 3) {
                    if d.kind == "free" {
                        // a smooth curve through the recorded points (they are far apart on fast moves),
                        // then only the points the curve needs; tolerances in screen pixels at this zoom
                        d.pts = crate::annotations::smooth_stroke(&d.pts, 1.0 / app.view.zoom.max(1e-3));
                    }
                    app.add_shape(d);
                }
            }
        }
        if matches!(app.view.drag, Some("place" | "scale")) {
            app.asm_drag_end();
        }
        if app.view.drag == Some("scrub") {
            app.scrub_end();
        }
        if app.view.drag == Some("erase") {
            app.erase_end();
        }
        app.view.drag = None;
    }
    if resp.clicked() && app.annot.tool == Some("erase") {
        if let Some(pos) = pointer {
            let (vi, vp) = vp_at(pos);
            let side = if app.cmp.mode == Mode::Side { vi.min(1) as u8 } else { 0 };
            app.erase_begin();
            app.erase_at(side, to_note(app, vp, c, pos), eraser_r(app));
            app.erase_end();
        }
    }
    if resp.clicked() && app.annot.tool == Some("text") && !(app.layout.viewer_full && mods.command) {
        if let Some(pos) = pointer {
            let (vi, vp) = vp_at(pos);
            app.annot.draft_vp = if app.cmp.mode == Mode::Side { vi.min(1) } else { 0 };
            app.annot.text_prompt = Some((to_note(app, vp, c, pos), String::new()));
        }
    }
    if resp.double_clicked() && mods.shift && app.crop_frame().is_some() {
        // Shift + double-click: crop frame back to the center
        app.crop_recenter();
    } else if resp.double_clicked() && app.annot.tool.is_none() {
        app.view.need_fit = true;
    }
    if app.view.drag == Some("crop") || (mods.shift && resp.hovered() && app.crop_frame().is_some()) {
        ctx.set_cursor_icon(egui::CursorIcon::Move);
    }
    let _ = primary_pressed;
    if placing(app) {
        if app.view.drag == Some("place") {
            ctx.set_cursor_icon(egui::CursorIcon::Move);
        } else if let Some(p) = resp.hover_pos().or(pointer.filter(|_| app.view.drag == Some("scale"))) {
            let corner = place_corner(app, vps[0], c, p);
            if app.view.drag == Some("scale") || (app.view.drag.is_none() && corner.is_some()) {
                let v = p - place_frame(app, vps[0], c).center();
                let down = (v.x > 0.0) == (v.y > 0.0);
                ctx.set_cursor_icon(if down { egui::CursorIcon::ResizeNwSe } else { egui::CursorIcon::ResizeNeSw });
            } else if app.view.drag.is_none() && place_frame(app, vps[0], c).contains(p) {
                ctx.set_cursor_icon(egui::CursorIcon::Move);
            }
        }
    }
    if app.cmp.mode == Mode::Wipe && app.annot.tool.is_none() {
        if let Some(hp) = resp.hover_pos() {
            let cs = to_screen(app, vps[0], c, wipe_c);
            let (d, _) = wipe_dir(app);
            if (hp - (cs - d * 90.0)).length() < 14.0 {
                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
            }
        }
    }
    // own crosshair, white over a dark outline: visible on black as on white images (the system crosshair
    // disappears on dark frames). A system cursor on Windows (no lag), drawn here elsewhere.
    let erasing = app.annot.tool == Some("erase");
    // (none while the cursor is hidden in full screen)
    let annot_hover = if app.annot.tool.is_some() && resp.hovered() && app.layout.idle_cursor.shown() {
        resp.hover_pos()
    } else {
        None
    };
    if erasing {
        // eraser: a ring of its size, white over a dark outline
        if crate::cursor::native() {
            crate::cursor::set(None, ctx.pixels_per_point());
        }
        if let Some(hp) = annot_hover {
            ctx.set_cursor_icon(egui::CursorIcon::None);
            let painter = ctx
                .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("eraser_cursor")))
                .with_clip_rect(resp.rect);
            painter.circle_stroke(hp, ERASER_R, Stroke::new(3.0, Color32::from_black_alpha(200)));
            painter.circle_stroke(hp, ERASER_R, Stroke::new(1.5, Color32::WHITE));
        }
    } else if crate::cursor::native() {
        crate::cursor::set(annot_hover.map(|_| app.annot.color), ctx.pixels_per_point());
    } else if let Some(hp) = annot_hover {
        ctx.set_cursor_icon(egui::CursorIcon::None);
        draw_annot_cursor(&ctx, resp.rect, hp, app.annot.color);
    }
    // right-click (a drag with that button pans)
    let slots = pointer.filter(|_| resp.secondary_clicked()).map(|pos| {
        let (vi, vp) = vp_at(pos);
        slots_at(app, vi, to_image(app, vp, c, pos), wipe_c)
    });
    viewer_menu(app, &resp, slots);
    // color picker
    if app.probe.on {
        if let Some(hp) = resp.hover_pos() {
            let (vi, vp) = vp_at(hp);
            let ip = to_image(app, vp, c, hp);
            // display coordinates -> file pixels (slot place, pixel aspect ratio)
            let to_file = |which: usize| -> Option<(f32, f32, usize)> {
                // no values from an approximate image
                let f = app.view.shown[which].as_ref().filter(|_| app.view.approx[which].is_none())?;
                let r = app.slot_rect(which);
                Some(((ip[0] - r[0]) * f.w as f32 / r[2], (ip[1] - r[1]) * f.h as f32 / r[3], which))
            };
            // overlay / difference: A and B are at the same place, give both
            let pts: Vec<(f32, f32, usize)> = slots_at(app, vi, ip, wipe_c).into_iter().filter_map(to_file).collect();
            app.probe.loupe = pts.first().map(|p| (hp, p.0, p.1, p.2));
            // click on a Cryptomatte view: selects the object (Shift / Ctrl: adds or removes it)
            if resp.clicked() && app.annot.tool.is_none() {
                let how = if mods.shift || mods.command { crate::app::Pick::Toggle } else { crate::app::Pick::Replace };
                app.crypto_click(&pts, how);
            }
            if pts.is_empty() {
                app.probe.text.clear();
            } else {
                app.update_probes(pts);
            }
            ctx.set_cursor_icon(egui::CursorIcon::None);
        } else {
            app.probe.loupe = None;
            if !app.probe.text.is_empty() {
                app.probe.text.clear();
                app.probe.last.clear();
            }
        }
    } else {
        app.probe.loupe = None;
    }
    // ---------------------------------------------------------------- GPU rendering
    let ppp = ctx.pixels_per_point();
    let tr = |which: usize| -> Arc<crate::color::ColorTransform> {
        let cl = if which == 0 { app.a.as_ref() } else { app.b.as_ref() };
        // 8-bit cache: image already converted, the GPU shows it as is
        let baked = app.view.shown[which].as_ref().map(|f| f.baked).unwrap_or(false);
        cl.filter(|_| !baked)
            .map(|c| c.transform.clone())
            .unwrap_or_else(|| Arc::new(crate::color::ColorTransform::passthrough()))
    };
    let slot = |which: usize| SlotDraw {
        frame: app.view.approx[which].clone().or_else(|| app.view.shown[which].clone()),
        missing: app.missing[which].is_some(),
        color: tr(which),
        rect: app.slot_rect(which),
        grade: app.grade_for(which),
    };
    // style (1 animated, 2 solid) + bit 4 highlights, bit 8 blacks
    let zebra = if app.view.zebra_on && (app.view.zebra_high || app.view.zebra_low) {
        app.view.zebra_style as u32 | if app.view.zebra_high { 4 } else { 0 } | if app.view.zebra_low { 8 } else { 0 }
    } else {
        0
    };
    if zebra & 3 == 1 {
        // animated zebras: about 30 frames/s
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
    let time = (ctx.input(|i| i.time) % 3600.0) as f32;
    let mode_code = |m: Mode| match m {
        Mode::A => 0u32,
        Mode::B => 1,
        Mode::Side => 0,
        Mode::Wipe => 2,
        Mode::Diff => 3,
        Mode::Overlay => 4,
    };
    let scale = app.view.zoom * ppp;
    let outline = app.cmp.mode == Mode::Overlay && (app.cmp.ov_style == 1 || app.cmp.ov_style == 2);
    let taps = ((1.0 / scale).ceil() as u32).clamp(1, if outline { 2 } else { 4 });
    let (_, n) = wipe_dir(app);
    let mask = (0..4).filter(|i| app.cmp.matte_channels[*i]).fold(0u32, |m, i| m | (1 << i));
    let tint = [app.cmp.tint.r() as f32 / 255.0, app.cmp.tint.g() as f32 / 255.0, app.cmp.tint.b() as f32 / 255.0];
    for (i, vp) in vps.iter().enumerate() {
        let mode = if app.cmp.mode == Mode::Side {
            if i == 0 {
                0
            } else {
                1
            }
        } else {
            mode_code(app.cmp.mode)
        };
        let mode = if app.b.is_none() { 0 } else { mode };
        let origin = ((vp.center() - vp.min + app.view.pan) - c / 2.0 * app.view.zoom) * ppp;
        let p = DrawParams {
            mode,
            ov_style: app.cmp.ov_style as u32,
            matte_mask: mask,
            matte_from_b: app.matte_from_b(),
            nearest: scale >= 1.5,
            taps,
            view_chan: app.view.chan as u32,
            base_size: [c.x, c.y],
            wipe_c,
            wipe_n: [n.x, n.y],
            diff_gain: app.cmp.diff_gain,
            opacity: app.cmp.opacity,
            tint,
            bg: [BG.r() as f32 / 255.0, BG.g() as f32 / 255.0, BG.b() as f32 / 255.0],
            img_origin: [origin.x, origin.y],
            scale,
            zebra,
            time,
        };
        let cb = ViewerCallback { index: i, rect_px: [vp.min.x * ppp, vp.min.y * ppp], a: slot(0), b: slot(1), p };
        painter.add(egui_wgpu::Callback::new_paint_callback(*vp, cb));
    }
    // ---------------------------------------------------------------- overlays
    let shapes: Vec<Shape> = if app.annot.show {
        let mut v = app.notes_path().map(|p| app.store.notes(&p).shapes(f)).unwrap_or_default();
        if let Some(d) = &app.annot.draft {
            v.push(d.clone());
        }
        v
    } else {
        vec![]
    };
    let crop = app.crop_frame();
    let mut images: Vec<Rect> = vec![];
    for (i, vp) in vps.iter().enumerate() {
        let p = painter.with_clip_rect(*vp);
        let img_rect = Rect::from_min_max(to_screen(app, *vp, c, [0.0, 0.0]), to_screen(app, *vp, c, [c.x, c.y]));
        if let Some(r) = crop {
            let fr = Rect::from_min_max(
                to_screen(app, *vp, c, [r[0], r[1]]),
                to_screen(app, *vp, c, [r[0] + r[2], r[1] + r[3]]),
            );
            let zoom = app.crop.zoom_label();
            draw_crop_mask(&p, img_rect, fr, app.crop.opacity, app.crop.color, &app.crop.label(), zoom.as_deref());
        }
        let which_missing: Option<String> = if app.cmp.mode == Mode::Side {
            app.missing[i].clone()
        } else {
            match app.cmp.mode {
                Mode::B => app.missing[1].clone(),
                Mode::Wipe => app.missing[0]
                    .clone()
                    .map(|m| format!("A : {m}"))
                    .or_else(|| app.missing[1].clone().map(|m| format!("B : {m}"))),
                _ => app.missing[0].clone(),
            }
        };
        if let Some(m) = which_missing {
            p.text(img_rect.center(), Align2::CENTER_CENTER, m, bold(20.0), WARN_C);
        } else if matches!(app.cmp.mode, Mode::Diff | Mode::Overlay) {
            if let Some(m) = &app.missing[1] {
                let h = (img_rect.height() / 25.0).max(12.0);
                let r = Rect::from_min_size(img_rect.min, vec2(img_rect.width(), h * 2.0));
                p.rect_filled(r, 0.0, Color32::from_black_alpha(200));
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    format!("B : {}", m.replace('\n', " ")),
                    bold(h.min(20.0)),
                    WARN_C,
                );
            }
        }
        // AOV names on the ContactSheet mosaic
        let is_cs = |w: usize| {
            let c = if w == 0 { app.a.as_ref() } else { app.b.as_ref() };
            c.and_then(|c| c.layer.as_deref()).is_some_and(crate::readers::is_contact)
        };
        let label_slot = match app.cmp.mode {
            Mode::Side => Some(i).filter(|&w| is_cs(w)),
            Mode::B => Some(1).filter(|&w| is_cs(w)),
            Mode::A => Some(0).filter(|&w| is_cs(w)),
            _ => [0, 1].into_iter().find(|&w| is_cs(w) && (w == 0 || app.b_active())),
        };
        if let Some(w) = label_slot {
            contact_labels(app, &p, w, |q| to_screen(app, *vp, c, q));
        }
        for (w, tex) in &hover {
            // each slot's overlay where that slot is shown: its half side by side, B in B mode; in the modes that
            // mix A and B (same place), A's, or B's when only B is listed
            let shown = match app.cmp.mode {
                Mode::Side => i == *w,
                Mode::B => *w == 1,
                Mode::A => *w == 0,
                _ => *w == 0 || hover.iter().all(|(x, _)| *x == 1),
            };
            if shown {
                let r = app.slot_rect(*w);
                let rr = Rect::from_min_max(
                    to_screen(app, *vp, c, [r[0], r[1]]),
                    to_screen(app, *vp, c, [r[0] + r[2], r[1] + r[3]]),
                );
                p.image(tex.id(), rr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
        }
        // side by side: each half shows the shapes drawn on it; the other modes show the A ones
        let half: Vec<Shape> = shapes.iter().filter(|s| s.side as usize == i).cloned().collect();
        let (o, k) = app.note_space();
        draw_shapes(&p, &half, |q| to_screen(app, *vp, c, [o[0] + q[0] * k[0], o[1] + q[1] * k[1]]), 1.0);
        images.push(img_rect.intersect(*vp));
    }
    if placing(app) {
        draw_place(app, &painter.with_clip_rect(vps[0]), vps[0], c, pointer);
    }
    if app.cmp.mode == Mode::Side && vps.len() > 1 {
        let sep = Rect::from_min_max(pos2(vps[0].right(), rect.top()), pos2(vps[1].left(), rect.bottom()));
        painter.rect_filled(sep, 0.0, BG);
    }
    if app.cmp.mode == Mode::Wipe && app.b.is_some() {
        let cs = to_screen(app, vps[0], c, wipe_c);
        let (d, n) = wipe_dir(app);
        painter.line_segment([cs - d * 4000.0, cs + d * 4000.0], Stroke::new(2.0, Color32::WHITE));
        painter.circle_filled(cs, 6.0, Color32::WHITE);
        painter.circle_filled(cs - d * 90.0, 7.0, theme::AMBER);
        painter.text(cs + n * 34.0 + d * 190.0, Align2::CENTER_CENTER, "A", bold(13.0), Color32::WHITE);
        painter.text(cs - n * 34.0 + d * 190.0, Align2::CENTER_CENTER, "B", bold(13.0), Color32::WHITE);
    }
    hud(app, &painter, rect, &images);
    if app.probe.on {
        draw_loupe(app, &painter, rect);
    }
}

/// Color of the frame zoom ("×1.5") in the crop mask's label: light amber, apart from the white ratio and the orange
/// of warnings.
const CROP_ZOOM_C: Color32 = theme::AMBER;

/// Crop mask: the image outside the frame `fr` covered with `color` at `opacity`, a thin line around the frame, its
/// ratio and, when the frame is zoomed, the zoom (`CROP_ZOOM_C`).
fn draw_crop_mask(
    p: &egui::Painter,
    img: Rect,
    fr: Rect,
    opacity: f32,
    color: [u8; 3],
    ratio: &str,
    zoom: Option<&str>,
) {
    let a = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    let fill = Color32::from_rgba_unmultiplied(color[0], color[1], color[2], a);
    if fill.a() > 0 {
        for r in [
            Rect::from_min_max(img.min, pos2(img.max.x, fr.min.y)),
            Rect::from_min_max(pos2(img.min.x, fr.max.y), img.max),
            Rect::from_min_max(pos2(img.min.x, fr.min.y), pos2(fr.min.x, fr.max.y)),
            Rect::from_min_max(pos2(fr.max.x, fr.min.y), pos2(img.max.x, fr.max.y)),
        ] {
            if r.width() > 0.0 && r.height() > 0.0 {
                p.rect_filled(r, 0.0, fill);
            }
        }
    }
    p.rect_stroke(fr, 0.0, Stroke::new(1.0, Color32::from_white_alpha(170)), egui::StrokeKind::Outside);
    let font = FontId::proportional(12.0);
    let mut job = egui::text::LayoutJob::default();
    job.append(ratio, 0.0, egui::TextFormat::simple(font.clone(), Color32::from_white_alpha(220)));
    if let Some(z) = zoom {
        job.append(z, 4.0, egui::TextFormat::simple(font, CROP_ZOOM_C));
    }
    let g = p.layout_job(job);
    let at = pos2(fr.right() - g.size().x - 6.0, fr.bottom() - g.size().y - 4.0);
    p.rect_filled(
        Rect::from_min_size(at - vec2(4.0, 2.0), g.size() + vec2(8.0, 4.0)),
        3.0,
        Color32::from_black_alpha(140),
    );
    p.galley(at, g, Color32::WHITE);
}

/// Name of each AOV at the top left of its thumbnail (same grid as `readers::contact_f32`).
pub(super) fn contact_labels(app: &App, p: &egui::Painter, which: usize, map: impl Fn([f32; 2]) -> Pos2) {
    let Some(c) = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }) else { return };
    // the mosaic holds the layers of the AOV menu: the Cryptomatte views, not the raw layers making them up unless
    // asked (same list as `readers::contact_layers`)
    let with_raw = c.layer.as_deref() == Some(crate::readers::CONTACT_RAW);
    let names: Vec<&str> = if with_raw { vec![] } else { c.crypto.iter().map(|i| i.name.as_str()).collect() };
    let layers: Vec<&String> = c
        .layers
        .iter()
        .enumerate()
        .filter(|(i, l)| *i == 0 || !crate::cryptomatte::is_raw_layer(l, &names))
        .map(|(_, l)| l)
        .collect();
    let n = layers.len();
    if n == 0 {
        return;
    }
    let r = app.slot_rect(which);
    let (fw, fh) = app.view.shown[which]
        .as_ref()
        .map(|f| (f.w as usize, f.h as usize))
        .unwrap_or((r[2].round() as usize, r[3].round() as usize));
    let lay = crate::readers::ContactLayout::new(n, fw, fh);
    // mosaic pixels to slot units
    let (sx, sy) = (r[2] / fw.max(1) as f32, r[3] / fh.max(1) as f32);
    let (tw, th) = (lay.tw as f32 * sx, lay.th as f32 * sy);
    for (k, l) in layers.into_iter().enumerate() {
        let (tx, ty) = lay.tile(k);
        let (x, y) = (r[0] + tx as f32 * sx, r[1] + ty as f32 * sy);
        let a = map([x, y]);
        let b = map([x + tw, y + th]);
        let tile = Rect::from_min_max(a, b);
        let size = (tile.width() / 12.0).clamp(9.0, 14.0);
        let tp = p.with_clip_rect(tile.intersect(p.clip_rect()));
        let g =
            tp.layout_no_wrap(crate::readers::layer_label(l).to_string(), FontId::proportional(size), Color32::WHITE);
        let bg = Rect::from_min_size(tile.min, g.size() + vec2(8.0, 4.0));
        tp.rect_filled(bg, 0.0, Color32::from_black_alpha(170));
        tp.galley(tile.min + vec2(4.0, 2.0), g, Color32::WHITE);
        tp.rect_stroke(tile, 0.0, Stroke::new(1.0, Color32::from_white_alpha(40)), egui::StrokeKind::Inside);
    }
}

/// Eraser radius, in screen points (whatever the zoom).
const ERASER_R: f32 = 8.0;

/// Draws the annotations; `map` converts image coordinates to screen; `k` = width scale.
pub fn draw_shapes(p: &egui::Painter, shapes: &[Shape], map: impl Fn([f32; 2]) -> Pos2, k: f32) {
    for s in shapes {
        let [r, g, b] = parse_color(&s.color);
        let col = Color32::from_rgb(r, g, b);
        let w = s.width * k;
        let st = Stroke::new(w, col);
        let pts: Vec<Pos2> = s.pts.iter().map(|q| map(*q)).collect();
        match s.kind.as_str() {
            "ellipse" | "rect" if pts.len() >= 2 => {
                let r = Rect::from_two_pos(pts[0], *pts.last().unwrap());
                if s.kind == "rect" {
                    p.rect_stroke(r, 0.0, st, egui::StrokeKind::Middle);
                } else {
                    let n = 96;
                    let e: Vec<Pos2> = (0..n)
                        .map(|i| {
                            let t = i as f32 / n as f32 * std::f32::consts::TAU;
                            pos2(r.center().x + r.width() / 2.0 * t.cos(), r.center().y + r.height() / 2.0 * t.sin())
                        })
                        .collect();
                    p.add(egui::Shape::closed_line(e, st));
                }
            }
            "arrow" if pts.len() >= 2 => {
                let (a, b) = (pts[0], *pts.last().unwrap());
                p.line_segment([a, b], st);
                let ang = (b.y - a.y).atan2(b.x - a.x);
                let l = (12.0 * k).max(w * 4.0);
                let h1 = pos2(b.x - l * (ang - 0.45).cos(), b.y - l * (ang - 0.45).sin());
                let h2 = pos2(b.x - l * (ang + 0.45).cos(), b.y - l * (ang + 0.45).sin());
                p.add(egui::Shape::convex_polygon(vec![b, h1, h2], col, Stroke::new(w * 0.5, col)));
            }
            "free" if pts.len() >= 2 => {
                p.add(egui::Shape::line(pts, st));
            }
            "text" if !pts.is_empty() => {
                let size = (s.size.unwrap_or(22.0) * k).max(6.0);
                let t = s.text.clone().unwrap_or_default();
                let font = bold(size);
                let o = (size / 12.0).max(1.0);
                for (dx, dy) in [(-o, 0.0), (o, 0.0), (0.0, -o), (0.0, o), (-o, -o), (o, o), (-o, o), (o, -o)] {
                    p.text(
                        pts[0] + vec2(dx, dy),
                        Align2::LEFT_BOTTOM,
                        &t,
                        font.clone(),
                        Color32::from_black_alpha(200),
                    );
                }
                p.text(pts[0], Align2::LEFT_BOTTOM, &t, font, col);
            }
            _ => {}
        }
    }
}

/// Annotation cursor: a crosshair drawn twice (dark then light) and a dot of the pen color in the middle.
fn draw_annot_cursor(ctx: &egui::Context, clip: Rect, p: Pos2, pen: Color32) {
    let painter = ctx
        .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("annot_cursor")))
        .with_clip_rect(clip);
    use crate::cursor::{ARM as arm, DOT_R, GAP as gap, LINE_W, OUTLINE_W};
    let segs = [
        [pos2(p.x - arm, p.y), pos2(p.x - gap, p.y)],
        [pos2(p.x + gap, p.y), pos2(p.x + arm, p.y)],
        [pos2(p.x, p.y - arm), pos2(p.x, p.y - gap)],
        [pos2(p.x, p.y + gap), pos2(p.x, p.y + arm)],
    ];
    for (w, c) in [(OUTLINE_W, Color32::from_black_alpha(200)), (LINE_W, Color32::WHITE)] {
        for s in segs {
            painter.line_segment(s, Stroke::new(w, c));
        }
    }
    painter.circle(p, DOT_R, pen, Stroke::new(1.0, Color32::from_black_alpha(200)));
}
