//! Assemble workspace: its menu, the bar of the current shot, the viewer without an image, drags from the browser.

use super::theme::Tip as _;
use super::*;
use crate::app::{shot_name, Media, Place};
use crate::i18n::tr;

/// Compare / Assemble, at the right end of the menu row.
pub(super) fn workspace_menu(app: &mut App, ui: &mut egui::Ui, row: Rect) {
    const W: f32 = 112.0;
    let r =
        Rect::from_min_max(pos2(row.right() - EDGE - W, row.top() + 4.0), pos2(row.right() - EDGE, row.bottom() - 4.0));
    let resp = ui.interact(r, ui.scope_id().with("workspace"), Sense::click());
    let hot = resp.hovered();
    ui.painter().rect_filled(r, theme::R, if hot { theme::HOVER } else { theme::RAISE });
    let names = ["Compare", "Assemble"];
    let cur = app.asm.on as usize;
    let fg = if hot { Color32::WHITE } else { theme::TX };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, names[cur], FontId::proportional(13.0), fg);
    let a = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(11.0, 11.0));
    icons::draw(ui.painter(), a, "caret-down", theme::TX2);
    let resp = resp.tip(tr("Compare : comparer deux médias. Assemble : lire des shots à la suite."));
    let mut pick = None;
    egui::Popup::menu(&resp).align(egui::RectAlign::BOTTOM_END).show(|ui| {
        // as wide as the button, the names under its own
        ui.set_width(W - ui.spacing().menu_margin.sum().x);
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, n) in names.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 29.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::MenuItem, true, *n));
            if resp.hovered() || i == cur {
                ui.painter().rect_filled(r, theme::R, if resp.hovered() { theme::SEL } else { theme::RAISE });
            }
            ui.painter().text(r.center(), Align2::CENTER_CENTER, n, FontId::proportional(13.0), theme::TX);
            if resp.clicked() {
                pick = Some(i == 1);
            }
        }
    });
    if let Some(on) = pick {
        app.set_assemble(on);
    }
}

/// Widths of a cut field, of the handles button, and of the whole up to its right edge.
fn range_w(ui: &egui::Ui, it: &crate::edit::Item) -> (f32, f32, f32) {
    let w = |t: String| ui.painter().layout_no_wrap(t, FontId::proportional(13.0), theme::TX).size().x.ceil();
    let longest =
        [it.first, it.last, it.src_in(), it.src_out()].map(|f| f.to_string()).into_iter().max_by_key(|t| t.len());
    let field = (w(longest.unwrap_or_default()) + 14.0).max(44.0);
    let button = w(tr("Poignées").into()) + 20.0;
    (field, button, CUT_X + 2.0 * (field + 8.0) + button)
}
/// Where the cut starts, after the frames of the media.
const CUT_X: f32 = 104.0;

/// Current shot: its media as in the A / B header, then its frames and its cut.
pub(super) fn shot_bar(app: &mut App, ui: &mut egui::Ui, rect: Rect) {
    app.layout.a_drop_rect = None;
    app.layout.b_drop_rect = None;
    ui.painter().rect_filled(rect, theme::PANEL_R, theme::PANEL);
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let mut x = inner.left();
    for (d, icon, tip) in [(-1, "caret-left", "Shot précédent (↑)"), (1, "caret-right", "Shot suivant (↓)")] {
        let r = Rect::from_min_size(pos2(x, rect.center().y - 15.0), vec2(26.0, 30.0));
        let on = app.asm.edit.neighbour(app.asm.pos, d).is_some();
        let clicked = ui
            .scope_builder(egui::UiBuilder::new().id_salt(icon).max_rect(r), |ui| {
                ui.add_enabled_ui(on, |ui| {
                    icons::Button::new(icon, r.size(), 14.0).bg(theme::RAISE).tip(tr(tip)).show(ui)
                })
            })
            .inner
            .inner
            .clicked();
        if clicked {
            app.asm_jump(d);
        }
        x += 28.0;
    }
    x += 10.0;
    let Some(it) = app.asm.edit.at(app.asm.pos).cloned() else {
        let t = if app.asm.edit.is_empty() { tr("Aucun shot") } else { tr("Aucun shot à cet endroit du montage") };
        ui.painter().text(pos2(x, rect.center().y), Align2::LEFT_CENTER, t, FontId::proportional(13.0), theme::TX3);
        return;
    };
    let mut job = egui::text::LayoutJob::simple_singleline(shot_name(&it.source).into(), bold(17.0), theme::TX);
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() * 0.24).max(60.0));
    let g = ui.painter().layout_job(job);
    let w = g.size().x;
    ui.painter().galley(pos2(x, rect.center().y - g.size().y / 2.0), g, theme::TX);
    x += w + 16.0;
    let range = inner.with_min_x((inner.right() - range_w(ui, &it).2).max(x + 60.0));
    let area = Rect::from_min_max(pos2(x, rect.top()), pos2(range.left() - 14.0, rect.bottom()));
    if app.a.is_some() {
        ui.scope_builder(egui::UiBuilder::new().id_salt("slot").max_rect(area), |ui| {
            ui.set_clip_rect(area.intersect(ui.clip_rect()));
            slot(app, ui, 0, area)
        });
    }
    ui.scope_builder(egui::UiBuilder::new().id_salt("range").max_rect(range), |ui| {
        ui.set_clip_rect(range.intersect(ui.clip_rect()));
        cut_fields(app, ui, range, &it)
    });
}

/// Frames of the media, cut in and out.
fn cut_fields(app: &mut App, ui: &mut egui::Ui, area: Rect, it: &crate::edit::Item) {
    let label = |ui: &egui::Ui, x: f32, t: &str, c: Color32| {
        ui.painter().text(pos2(x, area.top() + 15.0), Align2::LEFT_CENTER, t, FontId::proportional(12.0), c);
    };
    let y = area.top() + 25.0;
    label(ui, area.left(), "Frame in / out", theme::TX3);
    let frames = format!("{} – {}", it.first, it.last);
    let at = pos2(area.left(), y + 13.0);
    ui.painter().text(at, Align2::LEFT_CENTER, frames, FontId::proportional(13.0), theme::TX2);
    let x = area.left() + CUT_X;
    if it.cut_set {
        label(ui, x, "Cut in / out", theme::TX3);
    } else {
        label(ui, x, tr("Cut à définir"), theme::AMBER);
    }
    let row = Rect::from_min_max(pos2(x, y), pos2(area.right(), y + 26.0));
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.scope_builder(egui::UiBuilder::new().max_rect(row).layout(layout), |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.spacing_mut().interact_size.y = 26.0;
        let (mut a, mut b) = (it.src_in(), it.src_out());
        let (field_w, button_w, _) = range_w(ui, it);
        let field = |ui: &mut egui::Ui, v: &mut i64, tip: &str| {
            let r = theme::num(
                ui,
                field_w,
                // the cut may go past the media: shown as it is, not brought back (a change nobody made)
                egui::DragValue::new(v)
                    .speed(0.2)
                    .range(it.first..=it.last)
                    .clamp_existing_to_range(false)
                    .update_while_editing(false),
            );
            // one step to undo for a whole drag
            (r.clone().tip(tip).changed() && !r.dragged()) || r.drag_stopped()
        };
        // while a field is dragged, its value is kept aside
        let id = egui::Id::unique(("asm_cut", it.id));
        if let Some((x, y)) = ui.data(|d| d.get_temp::<(i64, i64)>(id)) {
            (a, b) = (x, y);
        }
        let before = (a, b);
        let mut set = field(ui, &mut a, tr("Cut in : première image du shot dans le montage"));
        ui.add_space(4.0);
        set |= field(ui, &mut b, tr("Cut out : dernière image du shot dans le montage"));
        if set {
            ui.data_mut(|d| d.remove::<(i64, i64)>(id));
            let ripple = app.asm.ripple;
            if (a, b) != (it.src_in(), it.src_out()) || !it.cut_set {
                app.asm_edit(|e| e.set_cut(it.id, a, b, ripple));
            }
        } else if (a, b) != before {
            ui.data_mut(|d| d.insert_temp(id, (a, b)));
        }
        ui.add_space(4.0);
        let r = ui.add(egui::Button::new(tr("Poignées")).min_size(vec2(button_w, 26.0)));
        let r = r.tip(tr("Définir le cut par une longueur de poignées"));
        egui::Popup::menu(&r)
            .align(egui::RectAlign::BOTTOM_END)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| handles_menu(app, ui, it));
    });
}

fn handles_menu(app: &mut App, ui: &mut egui::Ui, it: &crate::edit::Item) {
    theme::menu(ui, 270.0);
    let mut n = app.settings.get_i64("assemble/handles", 10).clamp(0, 999);
    ui.horizontal(|ui| {
        ui.set_height(32.0);
        ui.add_space(10.0);
        theme::dim(ui, tr("Images de chaque côté"));
        if theme::num(ui, 52.0, egui::DragValue::new(&mut n).range(0..=999).speed(0.1)).changed() {
            app.settings.set("assemble/handles", n);
        }
    });
    if theme::item(ui, "", tr("Appliquer à ce shot"), "").clicked() {
        ui.close();
        app.asm_edit(|e| e.set_handles(it.id, n));
    }
    let count = app.asm.edit.items.len();
    let t = crate::tf!("Appliquer à tous les shots ({count})", "Apply to all the shots ({count})");
    if theme::item(ui, "", &t, "").clicked() {
        ui.close();
        app.asm_edit(|e| e.set_all_handles(n));
    }
    theme::menu_line(ui);
    ui.add_enabled_ui(it.cut_set, |ui| {
        if theme::item(ui, "", tr("Shot entier, cut à définir"), "").clicked() {
            ui.close();
            app.asm_edit(|e| e.clear_cut(it.id));
        }
    });
}

/// Viewer without an image: no edit yet, a hole, a media not read.
pub(super) fn no_image(app: &mut App, ui: &mut egui::Ui, rect: Rect) {
    let painter = ui.painter_at(rect);
    let text = |dy: f32, t: &str, size: f32, col: Color32| {
        painter.text(rect.center() + vec2(0.0, dy), Align2::CENTER_CENTER, t, FontId::proportional(size), col);
    };
    if !app.asm.edit.is_empty() {
        let c = content_size(app);
        if app.view.need_fit || (app.view.fit_auto && app.view.fit_vp != rect.size()) {
            fit(app, rect, c);
        }
        let img = Rect::from_min_max(to_screen(app, rect, c, [0.0, 0.0]), to_screen(app, rect, c, [c.x, c.y]));
        painter.rect_filled(img, 0.0, Color32::BLACK);
        if let Some(i) = app.asm.edit.at(app.asm.pos) {
            match app.asm.failed.get(&i.id) {
                Some(e) => text(0.0, e, 15.0, WARN_C),
                None => text(0.0, tr("Lecture du média…"), 14.0, theme::TX2),
            }
        }
        return;
    }
    let icon = Rect::from_center_size(rect.center() - vec2(0.0, 62.0), vec2(40.0, 40.0));
    icons::draw(&painter, icon, "film-strip", theme::TX3);
    text(-18.0, tr("Aucun montage"), 16.0, theme::TX);
    if app.asm.adding > 0 {
        return text(14.0, tr("Lecture des médias…"), 13.0, theme::TX2);
    }
    text(12.0, tr("Glissez des shots du navigateur dans la timeline."), 13.0, theme::TX2);
    text(33.0, tr("Ctrl + clic ou Maj + clic pour en choisir plusieurs."), 13.0, theme::TX3);
    let picked = app.asm.picked.len();
    let n = if picked > 0 { picked } else { app.browser.shots.len() };
    if n == 0 {
        return;
    }
    let label = match picked {
        0 => crate::tf!("Assembler tous les shots ({n})", "Assemble all shots ({n})"),
        _ => crate::tf!("Assembler les shots choisis ({n})", "Assemble the picked shots ({n})"),
    };
    let r = Rect::from_center_size(rect.center() + vec2(0.0, 72.0), vec2(270.0, 32.0));
    let clicked = ui
        .scope_builder(egui::UiBuilder::new().id_salt("asm_start").max_rect(r), |ui| {
            ui.vertical_centered(|ui| theme::primary(ui, "film-strip", &label)).inner
        })
        .inner
        .clicked();
    if clicked {
        let names: Vec<String> = match picked {
            0 => app.browser.shots.iter().map(|s| s.name.clone()).collect(),
            _ => app.asm.picked.iter().cloned().collect(),
        };
        app.asm_add_shots(names, Place::End);
    }
}

/// Shots of the browser under the mouse, dropped on the timeline or the viewer. (A version: `drag_out`.)
pub(super) fn browser_drag(app: &mut App, ctx: &egui::Context) {
    if app.asm.dragged.is_empty() {
        return;
    }
    let (down, pos, cancel) =
        ctx.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos(), i.key_pressed(Key::Escape)));
    if cancel || !app.asm.on {
        app.asm.dragged.clear();
    } else if !down {
        let names = std::mem::take(&mut app.asm.dragged);
        if let Some(p) = app.asm.drop_at.take() {
            app.asm_add_shots(names, p);
        }
    } else if let Some(pos) = pos {
        let l = &app.asm.dragged;
        let t = if l.len() == 1 { l[0].clone() } else { crate::tf!("{} shots", "{} shots", l.len()) };
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drag_shots")));
        let g = p.layout_no_wrap(t, bold(13.0), Color32::WHITE);
        let r = Rect::from_min_size(pos + vec2(14.0, 10.0), g.size() + vec2(16.0, 10.0));
        p.rect_filled(r, theme::R, theme::HOVER);
        p.galley(r.min + vec2(8.0, 5.0), g, Color32::WHITE);
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        ctx.request_repaint();
    }
}

/// Something of the browser is being dragged, that can go in the edit.
pub(super) fn dragging(app: &App) -> bool {
    app.asm.on && (!app.asm.dragged.is_empty() || app.dragout.current.is_some())
}

/// Entries of the browser's menus: puts a shot or a version in the edit.
pub(super) fn insert_entries(app: &App, ui: &mut egui::Ui, again: bool) -> Option<Place> {
    let mut place = None;
    let cur = app.asm.edit.at(app.asm.pos);
    let name = cur.map(|i| shot_name(&i.source).to_string());
    if let (Some(i), Some(n)) = (cur, name) {
        let t = if again {
            crate::tf!("Insérer encore après {n}", "Insert again after {n}")
        } else {
            crate::tf!("Insérer après {n}", "Insert after {n}")
        };
        if theme::item(ui, "", &t, "").clicked() {
            place = Some(Place::At { frame: i.end(), shift: true });
        }
        if theme::item(ui, "", &crate::tf!("Insérer avant {n}", "Insert before {n}"), "").clicked() {
            place = Some(Place::At { frame: i.start, shift: true });
        }
    }
    if theme::item(ui, "film-strip", tr("Ajouter à la fin du montage"), "").clicked() {
        place = Some(Place::End);
    }
    place
}

/// What the browser's menus do to the edit.
pub(super) enum Do {
    Shots(Vec<String>, Place),
    Version(String, String, Place),
    /// takes the place of the version of its shot
    Use(String, String),
    GoTo(u64),
    Settings(u64),
    Remove(u64),
    Compare(String, String, bool),
    Drag(String),
    /// Ctrl or Shift + click on a shot
    Pick(String, bool),
}

pub(super) fn apply(app: &mut App, d: Do) {
    match d {
        Do::Shots(l, p) => app.asm_add_shots(l, p),
        Do::Version(s, k, p) => {
            if let Some(v) = app.version(&s, &k).cloned() {
                app.asm_add(vec![Media::Version(Box::new(v), None)], p);
            }
        }
        Do::Use(s, k) => {
            if let Some(v) = app.version(&s, &k).cloned() {
                app.defer(crate::app::Deferred::LoadA(v, None, false));
            }
        }
        Do::GoTo(id) => {
            if let Some(f) = app.asm.edit.get(id).map(|i| i.start) {
                app.stop();
                app.set_pos(f);
                app.asm.selected = [id].into();
            }
        }
        Do::Settings(id) => app.asm_open_settings(id),
        Do::Remove(id) => app.asm_remove(&[id], false),
        Do::Compare(s, k, b) => {
            if let Some(v) = app.version(&s, &k).cloned() {
                app.set_assemble(false);
                app.restore_pending = false;
                app.defer(if b { crate::app::Deferred::LoadB(v) } else { crate::app::Deferred::LoadA(v, None, true) });
            }
        }
        Do::Drag(n) => {
            app.asm.dragged =
                if app.asm.picked.contains(&n) { app.asm.picked.iter().cloned().collect() } else { vec![n] };
        }
        Do::Pick(n, range) => {
            let from = match &app.browser.selected {
                Some(Selection::Shot(s)) => Some(s.clone()),
                _ => None,
            };
            let at = |x: &str| app.browser.shots.iter().position(|s| s.name == x);
            if let (true, Some(a), Some(b)) = (range, from.as_deref().and_then(at), at(&n)) {
                let l: Vec<String> = app.browser.shots[a.min(b)..=a.max(b)].iter().map(|s| s.name.clone()).collect();
                app.asm.picked.extend(l);
            } else {
                // the shot already selected counts as the first one picked
                if app.asm.picked.is_empty() {
                    app.asm.picked.extend(from.filter(|f| *f != n));
                }
                if !app.asm.picked.remove(&n) {
                    app.asm.picked.insert(n.clone());
                }
                app.browser.selected = Some(Selection::Shot(n));
            }
        }
    }
}
