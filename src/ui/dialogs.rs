//! Windows: dialogs, toast, floating windows.

use super::*;

// ====================================================================== windows
pub(super) fn dialogs(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if let Some(d) = &app.dialog {
        let (title, body) = (d.title.clone(), d.body.clone());
        let mut close = false;
        let open = OsWindow::dialog("message_dialog", &title, 480.0).show(&ctx, |ui| {
            ui.label(body);
            footer(ui, |ui| {
                let key = ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape));
                if right(ui, |ui| theme::primary(ui, "", "OK").clicked()) || key {
                    close = true;
                }
            });
        });
        if close || !open {
            app.dialog = None;
        }
    }
    if app.cache_dialog.is_some() {
        let mut close = false;
        let mut ok = false;
        let open = OsWindow::dialog("cache_dialog", crate::i18n::tr("Taille du cache"), 340.0).show(&ctx, |ui| {
            ui.label(crate::tf!(
                "Taille du cache en Mo (RAM totale : {} Mo)",
                "Cache size in MB (total RAM: {} MB)",
                crate::cache::total_ram_mb()
            ));
            theme::num(ui, 90.0, egui::DragValue::new(&mut app.cache_mb_edit).range(512..=1_000_000).speed(64.0));
            footer(ui, |ui| ok_cancel(ui, &mut ok, &mut close));
        });
        if ok {
            app.cache.set_budget_mb(app.cache_mb_edit);
            app.settings.set("cache_mb", app.cache_mb_edit as i64);
            app.settings.save();
            close = true;
        }
        if close || !open {
            app.cache_dialog = None;
        }
    }
    if let Some((pt, mut text)) = app.annot.text_prompt.take() {
        let mut keep = true;
        let mut ok = false;
        let open =
            OsWindow::dialog("annotation_text", crate::i18n::tr("Texte de l'annotation"), 340.0).show(&ctx, |ui| {
                let w = ui.available_width();
                let r = ui.add(theme::field(&mut text, w));
                if text.is_empty() && !r.has_focus() {
                    r.request_focus();
                }
                if (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter)) {
                    ok = true;
                }
                let mut cancel = ui.input(|i| i.key_pressed(Key::Escape));
                footer(ui, |ui| ok_cancel(ui, &mut ok, &mut cancel));
                keep &= !cancel;
            });
        if !open {
            keep = false;
        }
        if ok {
            if !text.trim().is_empty() {
                app.add_shape(Shape {
                    kind: "text".into(),
                    pts: vec![pt],
                    color: color_hex([app.annot.color.r(), app.annot.color.g(), app.annot.color.b()]),
                    width: app.annot.pen_width,
                    text: Some(text.clone()),
                    size: Some(22.0),
                    side: app.annot.draft_vp.min(1) as u8,
                });
            }
        } else if keep {
            app.annot.text_prompt = Some((pt, text));
        }
    }
    // path inputs (outside Windows: no native picker)
    for kind in 0..2 {
        let slot = if kind == 0 { &mut app.file_prompt } else { &mut app.export_prompt };
        let Some(mut text) = slot.take() else { continue };
        let title =
            [crate::i18n::tr("Ouvrir une image / un QuickTime"), crate::i18n::tr("Dossier d'export de la review")]
                [kind];
        let mut keep = true;
        let mut ok = false;
        let key = ["prompt_file", "prompt_export"][kind];
        let open = OsWindow::dialog(key, title, 460.0).show(&ctx, |ui| {
            let w = ui.available_width();
            let r = ui.add(theme::field(&mut text, w));
            if text.is_empty() && !r.has_focus() {
                r.request_focus();
            }
            let enter = (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
            ok = enter;
            let mut cancel = false;
            footer(ui, |ui| ok_cancel(ui, &mut ok, &mut cancel));
            keep &= !cancel;
        });
        if !open {
            keep = false;
        }
        if ok {
            let p = std::path::PathBuf::from(text.trim().trim_matches('"'));
            match kind {
                0 => app.defer(crate::app::Deferred::OpenFile(p)),
                _ => app.export_review(&p),
            }
        } else if keep {
            *if kind == 0 { &mut app.file_prompt } else { &mut app.export_prompt } = Some(text);
        }
    }
    if app.show_help {
        let win = OsWindow::new(
            "shortcuts_window",
            crate::i18n::tr("Raccourcis clavier"),
            vec2(660.0, 580.0),
            vec2(320.0, 200.0),
        )
        .icon("keyboard");
        let open = win.show(&ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // keyboard: generated from the actions declared to the hotkey manager, by group
            let row = |ui: &mut egui::Ui, k: &str, t: &str| {
                ui.label(RichText::new(k).font(bold(13.0)));
                ui.add(egui::Label::new(RichText::new(t).color(theme::TX2)).wrap());
                ui.end_row();
            };
            let head = |ui: &mut egui::Ui, t: &str| {
                // a grid takes no blank space: a taller cell instead
                let (r, _) = ui.allocate_exact_size(vec2(120.0, 30.0), Sense::hover());
                let font = FontId::proportional(13.0);
                ui.painter().text(r.left_bottom() - vec2(0.0, 2.0), Align2::LEFT_BOTTOM, t, font, theme::TX3);
                ui.end_row();
            };
            egui::Grid::new("help").num_columns(2).spacing([20.0, 6.0]).show(ui, |ui| {
                for g in Group::ALL {
                    head(ui, crate::i18n::tr(g.title()));
                    for a in app.hotkeys.actions().iter().filter(|a| a.group == g) {
                        row(ui, &app.hotkeys.text(a), crate::i18n::tr(a.label));
                    }
                }
                head(ui, crate::i18n::tr("Souris"));
                for (k, t) in [
                    (crate::i18n::tr("Molette"), crate::i18n::tr("zoom sous le curseur")),
                    (crate::i18n::tr("Clic milieu / Alt+clic"), crate::i18n::tr("déplacer l'image")),
                    (crate::i18n::tr("Double-clic"), crate::i18n::tr("adapter à la fenêtre")),
                    (crate::i18n::tr("Double-clic / Ctrl+double-clic"), crate::i18n::tr("charger la version en A / en B (navigateur)")),
                    (crate::i18n::tr("Maj+double-clic"), crate::i18n::tr("remplacer A en gardant B (navigateur)")),
                    ("Split", crate::i18n::tr("glisser la ligne pour la déplacer, la poignée jaune pour la tourner (Maj : pas de 15°)")),
                    (crate::i18n::tr("Ctrl+glisser"), crate::i18n::tr("en plein écran : se balader dans le plan, en butée au début et à la fin")),
                    (crate::i18n::tr("Clic long"), crate::i18n::tr("(ou clic droit) sur une icône avec une encoche en haut à droite : ouvre un menu avec des options supplémentaires")),
                    (crate::i18n::tr("Glisser-déposer"), crate::i18n::tr("depuis l'Explorateur : sur le viewer remplace tout, sur le cadre A remplace A, sur le cadre B charge en B")),
                ] {
                    row(ui, k, t);
                }
            });
            });
        });
        app.show_help = open;
    }
}

/// Short message at the bottom of the viewer (e.g. "Image copied").
pub(super) fn toast(app: &mut App, ctx: &egui::Context) {
    let Some((t, at)) = &app.toast else { return };
    let el = at.elapsed().as_secs_f32();
    if el > 2.2 {
        app.toast = None;
        return;
    }
    let a = (2.2 - el).min(0.4) / 0.4;
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("toast")));
    let c = ctx.content_rect();
    let font = bold(13.0);
    let g = p.layout_no_wrap(t.clone(), font, Color32::WHITE.gamma_multiply(a));
    let r =
        egui::Rect::from_center_size(egui::pos2(c.center().x, c.bottom() - 150.0), g.size() + egui::vec2(28.0, 16.0));
    let edge = Stroke::new(1.0, theme::WIN_LINE.gamma_multiply(a));
    p.rect(r, theme::WIN_R, theme::WIN.gamma_multiply(a), edge, egui::StrokeKind::Inside);
    p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
    ctx.request_repaint();
}

/// Widgets against the right edge of a row.
pub(crate) fn right<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add).inner
}

/// "Cancel" and "OK" at the right of a dialog's footer.
fn ok_cancel(ui: &mut egui::Ui, ok: &mut bool, cancel: &mut bool) {
    right(ui, |ui| {
        *ok |= theme::primary(ui, "", "OK").clicked();
        *cancel |= theme::ghost(ui, "", crate::i18n::tr("Annuler")).clicked();
    });
}
