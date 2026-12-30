//! Interface: menus, browser, A/B header, comparison bar, viewer, playback bar, notes.
//!
//! This file holds the overall layout (`draw`) and shared constants; each interface area
//! is in its submodule.

use crate::annotations::{color_hex, parse_color, Shape};
use crate::app::{
    tool_hotkey, App, Group, Marked, Mode, Selection, SlotMenu, APP_NAME, HK_CLEAR_IN_OUT, HK_COPY_FULL,
    HK_COPY_VIEWPORT, HK_FULL_VIEWER, HK_HUD, HK_LEAVE, HK_MODES, HK_NEXT_ANNOTATED, HK_NEXT_B, HK_PREV_ANNOTATED,
    HK_PREV_B, HK_PROBE, HK_SETTINGS, HK_SET_IN, HK_SET_OUT, HK_UNDO, MODES, OVERLAY_STYLES,
};
use crate::color::config;
use crate::gpu::{DrawParams, SlotDraw, ViewerCallback};
use crate::icons;
use crate::pipeline;
use crate::scanner::{self, SeqKind, Sequence, Status, Version};
use eframe::egui_wgpu;
use egui::{pos2, vec2, Align2, Color32, FontFamily, FontId, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::sync::Arc;

mod annot_bar;
mod assemble;
mod assemble_notes;
mod assemble_timeline;
mod assemble_window;
mod browser;
mod color_tools;
mod compare;
mod dialogs;
mod drag_out;
mod drop;
mod header;
mod hud;
mod idle_cursor;
mod loupe;
mod menus;
mod notes;
mod os_window;
mod outliner;
mod overlays;
mod review_preview;
mod scenes;
mod scrub;
mod shortcuts;
pub(crate) mod slot_bar;
pub(crate) mod splitter;
pub(crate) mod theme;
mod toolbar;
mod transport;
mod viewer;
mod viewer_menu;

pub use browser::*;
use compare::*;
pub(crate) use dialogs::*;
pub use drag_out::*;
use drop::*;
use header::*;
use hud::*;
use loupe::*;
use menus::*;
use notes::*;
pub(crate) use os_window::{footer, inner_dialog, Part};
pub use os_window::{install as install_os_windows, OsWindow};
use overlays::*;
use review_preview::*;
use scenes::*;
use shortcuts::*;
use toolbar::*;
use transport::*;
pub use viewer::*;
use viewer_menu::*;

const BG: Color32 = theme::BG;
const OK_C: Color32 = theme::A;
const WARN_C: Color32 = theme::WARN;
const ERR_C: Color32 = theme::RED;
const UNK_C: Color32 = theme::TX3;
pub(crate) const A_C: Color32 = theme::A;
pub(crate) const B_C: Color32 = theme::B;
const SEP: f32 = 4.0;

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

fn status_color(s: Status) -> Color32 {
    match s {
        Status::Ok => OK_C,
        Status::Warn => WARN_C,
        Status::Error => ERR_C,
        Status::Unknown => UNK_C,
    }
}

// ====================================================================== input
pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    app.poll_background();
    app.poll_launch();
    app.retry_reads();
    app.tick();
    app.take_viewport_shot(ui.ctx());
    app.poll_copy(ui.ctx());
    app.poll_review();
    drag_out(app, &ui.ctx().clone());
    drag_choice(app, &ui.ctx().clone());
    let errs: Vec<String> = std::mem::take(&mut *app.dragout.copy_errors.lock());
    if let Some(e) = errs.into_iter().last() {
        app.warn(e);
    }
    app.update_audio();
    app.refresh_timeline();
    app.asm_poll();
    app.sync_scenes();
    app.sync_note_selection();
    app.poll_note_images();
    // damaged or unwritable note files, once the message on screen is closed
    if app.dialog.is_none() {
        let l = app.store.take_problems();
        if !l.is_empty() {
            app.warn(l.join("\n\n"));
        }
    }
    if let Some(t) = app.notes.dirty {
        if t.elapsed().as_secs_f32() > 0.8 {
            app.save_note();
        }
    }
    let title = if app.last_title.is_empty() {
        format!("{APP_NAME} {}", crate::dev_builds_ui::version_label())
    } else {
        app.last_title.clone()
    };
    // only send the title if it changes: every window command forces a new frame
    let tid = egui::Id::unique("win_title");
    if ui.data(|d| d.get_temp::<String>(tid)).as_deref() != Some(title.as_str()) {
        ui.data_mut(|d| d.insert_temp(tid, title.clone()));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title));
    }
    dropped_files(app, ui);
    // interface first: the cache readers slow down during clicks / keys / wheel
    let busy = ui.input(|i| {
        i.pointer.any_down()
            || !i.events.is_empty()
                && i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key { .. } | egui::Event::MouseWheel { .. } | egui::Event::PointerButton { .. }
                    )
                })
    });
    if busy {
        app.cache.ui_activity();
    }
    shortcuts(app, ui);

    let full = app.layout.viewer_full;
    if full {
        // A / B header hidden: no ghost drop zone
        app.layout.a_drop_rect = None;
        app.layout.b_drop_rect = None;
    }
    app.layout.browser_rect = None;
    // window geometry, remembered on close (not the full-screen one)
    let (outer, inner, maxi) =
        ui.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect, i.viewport().maximized.unwrap_or(false)));
    if let (Some(o), Some(r), false) = (outer, inner, full) {
        app.layout.win_geom = Some(([o.min.x, o.min.y], [r.width(), r.height()], maxi));
    }
    // layout also saved along the way (every 3 s if it changed), not only on close
    let lid = egui::Id::unique("layout_saved_at");
    let now = ui.input(|i| i.time);
    let last: f64 = ui.data(|d| d.get_temp(lid)).unwrap_or(0.0);
    if now - last > 3.0 && !ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| d.insert_temp(lid, now));
        app.save_layout();
    }
    let area = ui.max_rect();
    ui.painter().rect_filled(area, 0.0, BG);
    if full {
        block(ui, "viewer", area, |ui| viewer(app, ui));
    } else {
        main_window(app, ui, area);
    }
    if full {
        full_exit_button(app, ui.ctx());
    }
    scrub::mini_timeline(app, ui.ctx());
    dialogs(app, ui);
    crate::settings_ui::show(app, &ui.ctx().clone());
    crate::export_ui::show(app, &ui.ctx().clone());
    crate::scopes::window(app, &ui.ctx().clone());
    color_tools::color_windows(app, &ui.ctx().clone());
    outliner::outliner_window(app, &ui.ctx().clone());
    crate::updater_ui::window(app, &ui.ctx().clone());
    crate::dev_builds_ui::window(app, &ui.ctx().clone());
    assemble_window::window(app, &ui.ctx().clone());
    assemble::browser_drag(app, &ui.ctx().clone());
    toast(app, ui.ctx());
    idle_cursor::idle_cursor(app, ui.ctx());
    if app.play.playing || app.play.waiting {
        ui.ctx().request_repaint();
    } else if app.a.is_some() && app.loading {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
    }
}

/// Height of the menu row, margin around the panels.
const MENU_H: f32 = 32.0;
const EDGE: f32 = 6.0;

/// One area of the window, at a fixed place.
fn block<R>(ui: &mut egui::Ui, id: &str, r: Rect, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope_builder(egui::UiBuilder::new().id_salt(id).max_rect(r), |ui| {
        ui.set_clip_rect(r.intersect(ui.clip_rect()));
        add(ui)
    })
    .inner
}

/// Menu row, project browser, center column (A / B header, viewer and tools, playback), notes.
fn main_window(app: &mut App, ui: &mut egui::Ui, area: Rect) {
    use splitter::{Side, BROWSER_MIN, NOTES_MIN};
    let menu = Rect::from_min_size(area.min, vec2(area.width(), MENU_H));
    block(ui, "menu", menu, |ui| menu_bar(app, ui));
    let body = Rect::from_min_max(pos2(area.left() + EDGE, menu.bottom()), area.max - vec2(EDGE, EDGE));
    let screen_w = area.width();
    let (mut x0, mut x1) = (body.left(), body.right());
    // side panels: each followed by its splitter bar, which stays at the window edge when the panel is folded
    let max = splitter::max_width(screen_w, BROWSER_MIN);
    if app.layout.show_browser {
        let w = app.layout.browser_w.clamp(BROWSER_MIN, max);
        let r = Rect::from_min_size(body.min, vec2(w, body.height()));
        ui.painter().rect_filled(r, theme::PANEL_R, theme::PANEL);
        block(ui, "browser", r, |ui| browser(app, ui));
        app.layout.browser_rect = Some(r);
        x0 += w;
    }
    let bar = Rect::from_min_size(pos2(x0, body.top()), vec2(splitter::WIDTH, body.height()));
    block(ui, "browser_splitter", bar, |ui| {
        let l = &mut app.layout;
        splitter::splitter(ui, "browser", Side::Left, &mut l.show_browser, &mut l.browser_w, BROWSER_MIN, max);
    });
    x0 += splitter::WIDTH;
    let max = splitter::max_width(screen_w, NOTES_MIN);
    if app.layout.show_notes {
        let w = app.layout.notes_w.clamp(NOTES_MIN, max);
        let r = Rect::from_min_max(pos2(x1 - w, body.top()), pos2(x1, body.bottom()));
        ui.painter().rect_filled(r, theme::PANEL_R, theme::PANEL);
        block(ui, "notes", r, |ui| notes_panel(app, ui));
        x1 -= w;
    }
    let bar = Rect::from_min_size(pos2(x1 - splitter::WIDTH, body.top()), vec2(splitter::WIDTH, body.height()));
    block(ui, "notes_splitter", bar, |ui| {
        let l = &mut app.layout;
        splitter::splitter(ui, "notes", Side::Right, &mut l.show_notes, &mut l.notes_w, NOTES_MIN, max);
    });
    x1 -= splitter::WIDTH;

    // center column
    let col = Rect::from_min_max(pos2(x0, body.top()), pos2(x1.max(x0 + 100.0), body.bottom()));
    let head = Rect::from_min_size(col.min, vec2(col.width(), HEADER_H));
    let top = head.bottom() + theme::GAP;
    let bar = Rect::from_min_max(pos2(col.left(), col.bottom() - transport_height(app)), col.max);
    let mut view =
        Rect::from_min_max(pos2(col.left(), top), pos2(col.right(), (bar.top() - theme::GAP).max(top + 1.0)));
    let tool_area = app.layout.show_annot_bar.then(|| {
        let (w, ..) = tools_layout(view.height());
        let r = Rect::from_min_max(pos2(view.right() - w, view.top()), view.max);
        view.max.x = r.left() - theme::GAP;
        r
    });
    // comparison modes and the play button are centered on the viewer, not on the column
    let cx = view.center().x;
    block(
        ui,
        "header",
        head,
        |ui| if app.asm.on { assemble::shot_bar(app, ui, head) } else { header(app, ui, head, cx) },
    );
    block(ui, "transport", bar, |ui| transport(app, ui, bar, cx));
    if let Some(r) = tool_area {
        block(ui, "tools", r, |ui| tools(app, ui, r));
    }
    block(ui, "viewer", view, |ui| viewer(app, ui));
}

// ====================================================================== full screen
/// In full screen: exit button at the top right, visible when the mouse nears the top of the screen.
fn full_exit_button(app: &mut App, ctx: &egui::Context) {
    let r = ctx.content_rect();
    let near = ctx.input(|i| i.pointer.latest_pos()).map(|p| p.y < r.top() + 60.0 && r.contains(p)).unwrap_or(false);
    if !near {
        return;
    }
    egui::Area::new(egui::Id::unique("full_exit"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(r.right() - 48.0, r.top() + 16.0))
        .show(ctx, |ui| {
            ui.painter().rect_filled(
                Rect::from_min_size(ui.max_rect().min, vec2(32.0, 32.0)),
                theme::R,
                Color32::from_black_alpha(128),
            );
            let keys = [app.hotkeys.text(&HK_FULL_VIEWER), app.hotkeys.text(&HK_LEAVE)];
            let tip = crate::tf!("Quitter le plein écran ({}, {})", "Exit full screen ({}, {})", keys[0], keys[1]);
            if icons::button(ui, "full_exit", vec2(32.0, 32.0), false, &tip).clicked() {
                app.set_viewer_full(ctx, false);
            }
        });
}

#[cfg(test)]
mod tests {
    use crate::app::Dialog;
    use crate::perf::headless::Headless;
    use crate::settings_ui::{SettingsWin, TABS};

    /// Every window, dialog and settings tab draws, without a media and without a panic.
    #[test]
    fn every_window_draws() {
        let mut h = Headless::new(None);
        for tab in 0..TABS.len() {
            h.app.settings_win = Some(SettingsWin::open(&h.app, tab));
            h.frame();
            h.frame();
        }
        h.app.settings_win = None;
        let a = &mut h.app;
        a.show_help = true;
        a.outliner.open = true;
        a.updater.window_open = true;
        a.dev_builds.window_open = true;
        a.meta.open = true;
        a.cc.tools.open = [true; 3];
        a.annot.confirm_clear_all = true;
        a.dialog = Some(Dialog { title: "Title".into(), body: "Body".into() });
        a.cache_dialog = Some(String::new());
        a.file_prompt = Some(String::new());
        a.export_prompt = Some(String::new());
        a.export_win = Some(crate::export_ui::ExportWin::open(a));
        a.scopes_win = Some(crate::scopes::ScopesWin::open(a));
        for _ in 0..3 {
            h.frame();
        }
        assert!(h.app.show_help && h.app.export_win.is_some(), "a window closed by itself");
    }
}
