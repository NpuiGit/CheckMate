//! Interface: menus, browser, A/B header, comparison bar, viewer, playback bar, notes.
//!
//! This file holds the overall layout (`draw`) and shared constants; each interface area
//! is in its submodule.

use crate::annotations::{color_hex, parse_color, Shape};
use crate::app::{
    tool_hotkey, App, Group, Marked, Mode, Selection, SlotMenu, APP_NAME, HK_CLEAR_IN_OUT, HK_COPY_FULL,
    HK_COPY_VIEWPORT, HK_FULL_VIEWER, HK_HUD, HK_LEAVE, HK_MODES, HK_NEXT_B, HK_PREV_B, HK_PROBE, HK_SETTINGS,
    HK_SET_IN, HK_SET_OUT, HK_UNDO, MODES, OVERLAY_STYLES,
};
use crate::color::config;
use crate::gpu::{DrawParams, SlotDraw, ViewerCallback};
use crate::icons;
use crate::pipeline;
use crate::scanner::{self, SeqKind, Sequence, Status, Version};
use eframe::egui_wgpu;
use egui::{pos2, vec2, Align2, Color32, FontFamily, FontId, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::sync::Arc;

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
mod toolbar;
mod transport;
mod viewer;
mod viewer_menu;

pub use browser::*;
use compare::*;
pub use dialogs::*;
pub use drag_out::*;
use drop::*;
pub(crate) use header::*;
use hud::*;
use loupe::*;
use menus::*;
use notes::*;
pub use os_window::{install as install_os_windows, OsWindow};
use overlays::*;
use review_preview::*;
use scenes::*;
use shortcuts::*;
use toolbar::*;
use transport::*;
pub use viewer::*;
use viewer_menu::*;

const BG: Color32 = Color32::from_rgb(24, 24, 26);
const OK_C: Color32 = Color32::from_rgb(90, 200, 110);
const WARN_C: Color32 = Color32::from_rgb(255, 170, 40);
const ERR_C: Color32 = Color32::from_rgb(240, 70, 70);
const UNK_C: Color32 = Color32::from_rgb(140, 140, 140);
pub(crate) const A_C: Color32 = Color32::from_rgb(90, 200, 120);
pub(crate) const B_C: Color32 = Color32::from_rgb(80, 150, 230);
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
    app.tick();
    app.take_viewport_shot(ui.ctx());
    drag_out(app, &ui.ctx().clone());
    drag_choice(app, &ui.ctx().clone());
    let errs: Vec<String> = std::mem::take(&mut *app.dragout.copy_errors.lock());
    if let Some(e) = errs.into_iter().last() {
        app.warn(e);
    }
    app.update_audio();
    app.refresh_timeline();
    app.sync_scenes();
    app.sync_note_selection();
    app.poll_note_images();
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
    if !full {
        egui::Panel::top("menu").show(ui, |ui| menu_bar(app, ui));
        egui::Panel::top("header").show(ui, |ui| header(app, ui));
    } else {
        // A / B frames hidden: no ghost drop zone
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
    // side panels: each followed by its splitter bar, which stays at the window edge when the panel is folded
    if !full {
        use splitter::{Side, BROWSER_MIN, NOTES_MIN};
        let screen_w = ui.ctx().content_rect().width();
        let bar = |id: &'static str, left: bool| {
            let p = if left { egui::Panel::left(id) } else { egui::Panel::right(id) };
            p.exact_size(splitter::WIDTH).resizable(false).show_separator_line(false).frame(egui::Frame::NONE)
        };
        let max = splitter::max_width(screen_w, BROWSER_MIN);
        if app.layout.show_browser {
            let r = egui::Panel::left("browser")
                .exact_size(app.layout.browser_w.clamp(BROWSER_MIN, max))
                .resizable(false)
                .show_separator_line(false)
                .show(ui, |ui| browser(app, ui));
            app.layout.browser_rect = Some(r.response.rect);
        }
        bar("browser_splitter", true).show(ui, |ui| {
            let l = &mut app.layout;
            splitter::splitter(ui, "browser", Side::Left, &mut l.show_browser, &mut l.browser_w, BROWSER_MIN, max);
        });
        let max = splitter::max_width(screen_w, NOTES_MIN);
        if app.layout.show_notes {
            egui::Panel::right("notes")
                .exact_size(app.layout.notes_w.clamp(NOTES_MIN, max))
                .resizable(false)
                .show_separator_line(false)
                .show(ui, |ui| notes_panel(app, ui));
        }
        bar("notes_splitter", false).show(ui, |ui| {
            let l = &mut app.layout;
            splitter::splitter(ui, "notes", Side::Right, &mut l.show_notes, &mut l.notes_w, NOTES_MIN, max);
        });
    }
    if !full {
        egui::Panel::bottom("transport").show(ui, |ui| transport(app, ui));
    }
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG)).show(ui, |ui| {
        // comparison buttons aligned with the viewer's left edge
        if !full {
            egui::Panel::top("compare")
                .frame(
                    egui::Frame::side_top_panel(&ui.ctx().global_style()).inner_margin(egui::Margin::symmetric(6, 2)),
                )
                .show(ui, |ui| compare_row(app, ui));
        }
        if app.layout.show_annot_bar && !full {
            egui::Panel::right("annot_bar")
                .exact_size(44.0)
                .resizable(false)
                .frame(egui::Frame::NONE.fill(Color32::from_rgb(30, 31, 36)).inner_margin(4.0))
                .show(ui, |ui| annot_bar(app, ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG)).show(ui, |ui| viewer(app, ui));
    });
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
    toast(app, ui.ctx());
    idle_cursor::idle_cursor(app, ui.ctx());
    if app.play.playing || app.play.waiting {
        ui.ctx().request_repaint();
    } else if app.a.is_some() && app.loading {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
    }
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
        .fixed_pos(pos2(r.right() - 48.0, r.top() + 10.0))
        .show(ctx, |ui| {
            let keys = [app.hotkeys.text(&HK_FULL_VIEWER), app.hotkeys.text(&HK_LEAVE)];
            let tip = crate::tf!("Quitter le plein écran ({}, {})", "Exit full screen ({}, {})", keys[0], keys[1]);
            if icons::button(ui, "full_exit", vec2(36.0, 28.0), false, &tip).clicked() {
                app.set_viewer_full(ctx, false);
            }
        });
}
