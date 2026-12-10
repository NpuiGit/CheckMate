//! Review PDF preview window: the pages as they will be exported, with the Export button at the top.

use super::*;
use crate::pdf::{Item, PAGE_H, PAGE_W};
use std::collections::HashMap;

pub(super) fn review_preview_window(app: &mut App, ctx: &egui::Context) {
    if app.notes.preview.is_none() {
        return;
    }
    let mut open = true;
    let mut export = false;
    // the background changed: the pages are built again
    let mut refresh = false;
    // page background: the same setting as in Settings > Annotation
    let mut opt = crate::app::ReviewExport::from_settings(&app.settings);
    let before = opt;
    let screen = ctx.content_rect();
    let size = vec2(720.0f32.min(screen.width() - 40.0), (screen.height() - 60.0).max(300.0));
    let win = egui::Window::new(crate::ui::win_title(crate::i18n::tr("Aperçu de la review")))
        .id(egui::Id::unique("review_preview"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(size)
        .default_pos(screen.center() - size / 2.0)
        .min_size([360.0, 300.0]);
    crate::ui::show_win(ctx, win, |ui| {
        let Some(pv) = app.notes.preview.as_mut() else { return };
        ui.horizontal(|ui| {
            let n = pv.review.pages.len();
            ui.label(RichText::new(crate::tf!("{n} page(s)", "{n} page(s)")).color(Color32::from_gray(170)));
            // right, from left to right: background, Export (added in reverse order)
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let blue = ui.visuals().selection.bg_fill;
                export = ui
                    .add(
                        egui::Button::new(RichText::new(crate::i18n::tr("Export")).strong().color(Color32::WHITE))
                            .fill(blue),
                    )
                    .on_hover_text(crate::i18n::tr("Exporter la review (PDF) dans un dossier"))
                    .clicked();
                let label = |dark: bool| crate::i18n::tr(if dark { "Sombre" } else { "Clair" });
                egui::ComboBox::from_id_salt("review_preview_bg")
                    .selected_text(label(opt.dark))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut opt.dark, false, label(false));
                        ui.selectable_value(&mut opt.dark, true, label(true));
                    })
                    .response
                    .on_hover_text(crate::i18n::tr("Fond des pages"));
            });
        });
        for e in &pv.review.errors {
            ui.colored_label(WARN_C, e);
        }
        ui.separator();
        egui::ScrollArea::vertical().id_salt("review_preview_pages").auto_shrink([false, false]).show(ui, |ui| {
            let w = (ui.available_width() - 8.0).clamp(200.0, 1100.0);
            let k = w / PAGE_W;
            for items in &pv.review.pages {
                let (rect, _) = ui.allocate_exact_size(vec2(w, PAGE_H * k), Sense::hover());
                if ui.is_rect_visible(rect) {
                    draw_page(ui, rect, k, items, &pv.review.images, &mut pv.textures);
                }
                ui.add_space(12.0);
            }
        });
    });
    if opt != before {
        opt.save(&mut app.settings);
        app.settings.save();
        refresh = true;
    }
    if export {
        pick_export(app);
    }
    if refresh {
        app.preview_review();
    }
    if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        app.notes.preview = None;
    }
}

fn draw_page(
    ui: &egui::Ui,
    rect: Rect,
    k: f32,
    items: &[Item],
    images: &HashMap<usize, image::RgbImage>,
    textures: &mut HashMap<usize, egui::TextureHandle>,
) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::WHITE);
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let col = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    for it in items {
        match it {
            Item::Rect { x, y, w, h, rgb } => {
                painter.rect_filled(Rect::from_min_size(at(*x, *y), vec2(w * k, (h * k).max(0.5))), 0.0, col(*rgb));
            }
            Item::Image { id, x, y, w, h } => {
                let r = Rect::from_min_size(at(*x, *y), vec2(w * k, h * k));
                let tex = textures.entry(*id).or_insert_with(|| {
                    let img = &images[id];
                    let (iw, ih) = img.dimensions();
                    let ci = egui::ColorImage::from_rgb([iw as usize, ih as usize], img.as_raw());
                    ui.ctx().load_texture(format!("review_preview_{id}"), ci, egui::TextureOptions::LINEAR)
                });
                painter.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            Item::Text { x, y, size, bold, rgb, s } => {
                let font = if *bold { crate::ui::bold(size * k) } else { FontId::proportional(size * k) };
                // the PDF puts the baseline at 0.8 × size under the top of the line
                painter.text(at(*x, *y), Align2::LEFT_TOP, s, font, col(*rgb));
            }
        }
    }
}
