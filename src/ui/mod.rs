//! Interface : menus, navigateur, en-tête A/B, barre de comparaison, viewer, barre de lecture, notes.
//!
//! Ce fichier garde la mise en page générale (`draw`) et les constantes partagées ; chaque zone de
//! l'interface est dans son sous-module.

use crate::annotations::{color_hex, parse_color, Shape};
use crate::app::{App, Mode, Selection, APP_NAME, MODES, OVERLAY_STYLES};
use crate::color::config;
use crate::gpu::{DrawParams, SlotDraw, ViewerCallback};
use crate::icons;
use crate::pipeline;
use crate::scanner::{self, SeqKind, Sequence, Status, Version};
use eframe::egui_wgpu;
use egui::{
    pos2, vec2, Align2, Color32, FontFamily, FontId, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};
use std::sync::Arc;

mod browser;
mod compare;
mod dialogs;
mod drag_out;
mod drop;
mod header;
mod hud;
mod loupe;
mod menus;
mod notes;
mod overlays;
mod shortcuts;
mod toolbar;
mod transport;
mod viewer;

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
use overlays::*;
use shortcuts::*;
use toolbar::*;
use transport::*;
pub use viewer::*;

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

// ====================================================================== entrée
pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    app.poll_background();
    if app.restore_pending && !app.browser.shots.is_empty() {
        app.restore_session();
    }
    app.tick();
    drag_out(app, &ui.ctx().clone());
    drag_choice(app, &ui.ctx().clone());
    let errs: Vec<String> = std::mem::take(&mut *app.dragout.copy_errors.lock());
    if let Some(e) = errs.into_iter().last() {
        app.warn(e);
    }
    app.update_audio();
    app.refresh_timeline();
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
    // n'envoyer le titre que s'il change : chaque commande de fenêtre force une nouvelle image
    let tid = egui::Id::unique("win_title");
    if ui.data(|d| d.get_temp::<String>(tid)).as_deref() != Some(title.as_str()) {
        ui.data_mut(|d| d.insert_temp(tid, title.clone()));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title));
    }
    dropped_files(app, ui);
    // interface prioritaire : les lecteurs du cache ralentissent pendant les clics / touches / molette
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
        // cadres A / B masqués : pas de zone de dépôt fantôme
        app.layout.a_drop_rect = None;
        app.layout.b_drop_rect = None;
    }
    // géométrie de la fenêtre, mémorisée à la fermeture (pas celle du plein écran)
    let (outer, inner, maxi) =
        ui.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect, i.viewport().maximized.unwrap_or(false)));
    if let (Some(o), Some(r), false) = (outer, inner, full) {
        app.layout.win_geom = Some(([o.min.x, o.min.y], [r.width(), r.height()], maxi));
    }
    // disposition enregistrée aussi en cours de route (toutes les 3 s si elle a changé), pas seulement à la fermeture
    let lid = egui::Id::unique("layout_saved_at");
    let now = ui.input(|i| i.time);
    let last: f64 = ui.data(|d| d.get_temp(lid)).unwrap_or(0.0);
    if now - last > 3.0 && !ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| d.insert_temp(lid, now));
        app.save_layout();
    }
    if app.layout.show_browser && !full {
        let bw = app.layout.browser_w;
        let r = egui::Panel::left("browser")
            .resizable(true)
            .default_size(bw)
            .min_size(220.0)
            .show(ui, |ui| browser(app, ui));
        app.layout.browser_w = r.response.rect.width();
    }
    if app.layout.show_notes && !full {
        let nw = app.layout.notes_w;
        let r = egui::Panel::right("notes")
            .resizable(true)
            .default_size(nw)
            .min_size(180.0)
            .show(ui, |ui| notes_panel(app, ui));
        app.layout.notes_w = r.response.rect.width();
    }
    if !full {
        egui::Panel::bottom("transport").show(ui, |ui| transport(app, ui));
    }
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG)).show(ui, |ui| {
        // boutons de comparaison alignés sur le bord gauche du viewer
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
                .frame(egui::Frame::NONE.fill(Color32::from_rgb(30, 31, 36)).inner_margin(4.0))
                .show(ui, |ui| annot_bar(app, ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG)).show(ui, |ui| viewer(app, ui));
    });
    if full {
        full_exit_button(app, ui.ctx());
    }
    dialogs(app, ui);
    crate::settings_ui::show(app, &ui.ctx().clone());
    crate::export_ui::show(app, &ui.ctx().clone());
    crate::scopes::window(app, &ui.ctx().clone());
    crate::updater_ui::window(app, &ui.ctx().clone());
    crate::dev_builds_ui::window(app, &ui.ctx().clone());
    toast(app, ui.ctx());
    if app.play.playing || app.play.waiting {
        ui.ctx().request_repaint();
    } else if app.a.is_some() && app.loading {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
    }
}

// ====================================================================== plein écran
/// Entre dans le viewer plein écran (fenêtre en plein écran, panneaux et barres masqués) ou en sort.
pub fn set_viewer_full(app: &mut App, ctx: &egui::Context, on: bool) {
    if app.layout.viewer_full == on {
        return;
    }
    app.layout.viewer_full = on;
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
}

/// En plein écran : bouton de sortie en haut à droite, visible quand la souris approche du haut de l'écran.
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
            if icons::button(
                ui,
                "full_exit",
                vec2(36.0, 28.0),
                false,
                crate::i18n::tr("Quitter le plein écran (Ctrl+F, Échap)"),
            )
            .clicked()
            {
                set_viewer_full(app, ctx, false);
            }
        });
}
