//! Review PDF preview window: the pages as they will be exported, with the Export button at the top.

use super::*;
use crate::pdf::{Item, PAGE_H, PAGE_W};
use std::collections::HashMap;

pub(super) fn review_preview_window(app: &mut App, ctx: &egui::Context) {
    if app.notes.preview.is_none() {
        return;
    }
    let mut escape = false;
    let mut export = false;
    // the background changed: the pages are built again
    let mut refresh = false;
    // page background: the same setting as in Settings > Annotation
    let mut opt = crate::app::ReviewExport::from_settings(&app.settings);
    let before = opt;
    // crop mask shown in the viewer: the captures can include it or not
    let crop_shown = app.crop_frame().is_some();
    let size = vec2(720.0, 900.0);
    let win =
        crate::ui::OsWindow::new("review_preview", crate::i18n::tr("Aperçu de la review"), size, vec2(360.0, 300.0));
    let open = win.show(ctx, |ui| {
        escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let Some(pv) = app.notes.preview.as_mut() else { return };
        let bar = ui.horizontal(|ui| {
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
                if crop_shown {
                    ui.checkbox(&mut opt.crop_mask, crate::i18n::tr("Masque de recadrage"))
                        .on_hover_text(crate::i18n::tr("Appliquer le masque de recadrage aux captures"));
                }
            });
        });
        // zoom, centered on the window: − / percentage (click: 100 %) / +
        {
            let r = bar.response.rect;
            let zr = Rect::from_center_size(pos2(ui.max_rect().center().x, r.center().y), vec2(130.0, r.height()));
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(zr).layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if sign_button(ui, false).on_hover_text(crate::i18n::tr("Dézoomer")).clicked() {
                        pv.zoom = zoom_step(pv.zoom, -1);
                    }
                    let pct = format!("{:.0} %", pv.zoom * 100.0);
                    if ink_centered_label(ui, &pct, vec2(56.0, 20.0))
                        .on_hover_text(crate::i18n::tr("Clic : 100 % (largeur de la fenêtre)"))
                        .clicked()
                    {
                        pv.zoom = 1.0;
                    }
                    if sign_button(ui, true).on_hover_text(crate::i18n::tr("Zoomer")).clicked() {
                        pv.zoom = zoom_step(pv.zoom, 1);
                    }
                },
            );
        }
        for e in &pv.review.errors {
            ui.colored_label(WARN_C, e);
        }
        ui.separator();
        let w = ((ui.available_width() - 8.0).clamp(200.0, 1100.0) * pv.zoom).round();
        let k = w / PAGE_W;
        let gap = 12.0;
        let mut sa = egui::ScrollArea::both().id_salt("review_preview_pages").auto_shrink([false, false]);
        if let Some(a) = pv.jump.take().and_then(|i| pv.review.anchors.get(i).copied()) {
            // the note's top a little under the top of the view
            sa = sa.vertical_scroll_offset((a.page as f32 * (PAGE_H * k + gap) + (a.y - 12.0) * k).max(0.0));
        }
        let mut jump = None;
        sa.show(ui, |ui| {
            for items in &pv.review.pages {
                let (rect, resp) = ui.allocate_exact_size(vec2(w, PAGE_H * k), Sense::click());
                if ui.is_rect_visible(rect) {
                    draw_page(ui, rect, k, items, &pv.review.images, &mut pv.textures);
                    // the summary's rows lead to their note
                    let link_at = |p: Pos2| {
                        items.iter().find_map(|it| match it {
                            Item::Link { x, y, w, h, target } => {
                                Rect::from_min_size(rect.min + vec2(x * k, y * k), vec2(w * k, h * k))
                                    .contains(p)
                                    .then_some(*target)
                            }
                            _ => None,
                        })
                    };
                    if let Some(t) = resp.hover_pos().and_then(link_at) {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            jump = Some(t);
                        }
                    }
                }
                ui.add_space(gap);
            }
        });
        if jump.is_some() {
            pv.jump = jump;
            ui.ctx().request_repaint();
        }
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
    if !open || escape {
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
            Item::Link { .. } => {}
            Item::Text { x, y, size, bold, rgb, s } => {
                let font = if *bold { crate::ui::bold(size * k) } else { FontId::proportional(size * k) };
                // the PDF puts the baseline at 0.8 × size under the top of the line
                painter.text(at(*x, *y), Align2::LEFT_TOP, s, font, col(*rgb));
            }
        }
    }
}

/// Next zoom step of the preview, up (`dir` 1) or down (-1), from 50 % to 400 %.
fn zoom_step(z: f32, dir: i32) -> f32 {
    let steps = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0];
    if dir > 0 {
        steps.iter().copied().find(|s| *s > z + 1e-3).unwrap_or(4.0)
    } else {
        steps.iter().rev().copied().find(|s| *s < z - 1e-3).unwrap_or(0.5)
    }
}

/// Zoom button whose − or + is drawn as lines on the exact centre of the button
/// (font glyphs sit at different heights than digits).
fn sign_button(ui: &mut egui::Ui, plus: bool) -> egui::Response {
    let resp = ui.add_sized([24.0, 20.0], egui::Button::new(""));
    let c = resp.rect.center();
    let stroke = egui::Stroke::new(1.5, ui.visuals().widgets.style(&resp).fg_stroke.color);
    let h = 4.5;
    ui.painter().line_segment([pos2(c.x - h, c.y), pos2(c.x + h, c.y)], stroke);
    if plus {
        ui.painter().line_segment([pos2(c.x, c.y - h), pos2(c.x, c.y + h)], stroke);
    }
    resp
}

/// Clickable text centred on the ink of its glyphs, so digits sit on the same
/// line as the − and + of the buttons beside it.
fn ink_centered_label(ui: &mut egui::Ui, text: &str, size: egui::Vec2) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let color = ui.visuals().widgets.style(&resp).text_color();
    let font = egui::TextStyle::Button.resolve(ui.style());
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, color);
    let (mut top, mut bottom) = (f32::MAX, f32::MIN);
    for row in &galley.rows {
        for g in row.glyphs.iter().filter(|g| g.uv_rect.size.y > 0.0) {
            let y = row.pos.y + g.pos.y + g.uv_rect.offset.y;
            top = top.min(y);
            bottom = bottom.max(y + g.uv_rect.size.y);
        }
    }
    let ink_mid = if top < bottom { (top + bottom) / 2.0 } else { galley.size().y / 2.0 };
    let origin = pos2(rect.center().x - galley.size().x / 2.0, rect.center().y - ink_mid);
    ui.painter().galley(origin, galley, color);
    resp
}
