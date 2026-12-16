//! Depth view panel: range, focus picked with the color picker, focus zone and edge softness.

use super::*;

/// Colors of the zones in the panel's legend (those of viewer.wgsl's `depth_view`).
const NEAR_C: Color32 = Color32::from_rgb(38, 217, 64);
const FOCUS_C: Color32 = Color32::from_rgb(51, 115, 255);
const FAR_C: Color32 = Color32::from_rgb(255, 51, 38);

/// Panel shown next to the depth view button while the view is on.
pub(super) fn depth_overlay(app: &mut App, ctx: &egui::Context, btn: Rect) {
    // range shown: the first slot in the depth view (automatic range of its current frame)
    let which = (0..2).find(|w| app.depth_active(*w)).unwrap_or(0);
    let (near, far) = app.depth_range(which);
    let speed = ((far - near).abs() / 500.0).max(1e-4) as f64;
    egui::Area::new(egui::Id::unique("depth_view"))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_CENTER)
        .fixed_pos(pos2(btn.left() - 6.0, btn.center().y))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(Color32::from_black_alpha(215))
                .corner_radius(6)
                .stroke(Stroke::new(1.0, Color32::from_gray(70)))
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_width(300.0);
                    ui.label(RichText::new(crate::i18n::tr("Vue profondeur")).color(Color32::WHITE).strong());
                    ui.add_space(4.0);
                    let d = &mut app.depth;
                    let mut changed = false;
                    changed |= ui
                        .checkbox(&mut d.auto, crate::i18n::tr("Plage automatique"))
                        .on_hover_text(crate::i18n::tr(
                            "Proche et loin pris dans l'image, sans le fond infini ; décoché : valeurs saisies",
                        ))
                        .changed();
                    egui::Grid::new("depth_grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        let label = |ui: &mut egui::Ui, t: &str| {
                            ui.label(RichText::new(t).color(Color32::from_gray(200)));
                        };
                        label(ui, crate::i18n::tr("Proche (blanc)"));
                        if d.auto {
                            ui.label(crate::app::fmt_depth(near));
                        } else {
                            changed |= ui.add(egui::DragValue::new(&mut d.near).speed(speed)).changed();
                        }
                        ui.end_row();
                        label(ui, crate::i18n::tr("Loin (noir)"));
                        if d.auto {
                            ui.label(crate::app::fmt_depth(far));
                        } else {
                            changed |= ui.add(egui::DragValue::new(&mut d.far).speed(speed)).changed();
                        }
                        ui.end_row();
                        label(ui, crate::i18n::tr("Mise au point"));
                        match d.focus.as_mut() {
                            Some(f) => {
                                ui.add(egui::DragValue::new(f).speed(speed));
                            }
                            None => {
                                ui.label(RichText::new(crate::i18n::tr("aucune")).color(Color32::from_gray(150)));
                            }
                        }
                        ui.end_row();
                        label(ui, crate::i18n::tr("Zone nette ±"));
                        ui.add_enabled(
                            d.focus.is_some(),
                            egui::DragValue::new(&mut d.band).speed(speed).range(0.0..=f32::MAX),
                        )
                        .on_hover_text(crate::i18n::tr(
                            "Demi-profondeur de la zone nette (bleue), en unités de la scène",
                        ));
                        ui.end_row();
                        label(ui, crate::i18n::tr("Adoucissement"));
                        changed |= ui
                            .add_enabled(d.focus.is_some(), egui::Slider::new(&mut d.soft, 0.0..=1.0).max_decimals(2))
                            .on_hover_text(crate::i18n::tr(
                                "Largeur des transitions entre zones : 0 bord net, 1 aussi large que la zone nette",
                            ))
                            .changed();
                        ui.end_row();
                    });
                    ui.add_space(6.0);
                    // legend
                    ui.horizontal(|ui| {
                        for (c, t) in [
                            (NEAR_C, crate::i18n::tr("devant")),
                            (FOCUS_C, crate::i18n::tr("net")),
                            (FAR_C, crate::i18n::tr("derrière")),
                        ] {
                            let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                            ui.painter().rect_filled(r, 2.0, c);
                            ui.label(RichText::new(t).color(Color32::from_gray(200)));
                            ui.add_space(6.0);
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let has_focus = app.depth.focus.is_some();
                        if !app.probe.on
                            && ui
                                .button(crate::i18n::tr("Pipette"))
                                .on_hover_text(crate::i18n::tr(
                                    "Active la pipette : un clic dans l'image place la mise au point",
                                ))
                                .clicked()
                        {
                            app.toggle_probe();
                        }
                        if ui
                            .add_enabled(has_focus, egui::Button::new(crate::i18n::tr("Effacer la mise au point")))
                            .clicked()
                        {
                            app.depth.focus = None;
                        }
                    });
                    if app.depth.focus.is_none() {
                        ui.label(
                            RichText::new(crate::i18n::tr(
                                "Pipette : cliquez dans l'image pour placer la mise au point",
                            ))
                            .color(Color32::from_gray(150)),
                        );
                    }
                    if changed {
                        app.depth.save(&mut app.settings);
                    }
                });
        });
}
