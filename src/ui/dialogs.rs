//! Windows: dialogs, toast, floating windows.

use super::*;

// ====================================================================== windows
pub(super) fn dialogs(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if let Some(d) = &app.dialog {
        let (title, body) = (d.title.clone(), d.body.clone());
        let mut close = false;
        egui::Window::new(title).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(
            &ctx,
            |ui| {
                ui.set_max_width(560.0);
                ui.label(body);
                ui.add_space(6.0);
                if ui.button("  OK  ").clicked()
                    || ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape))
                {
                    close = true;
                }
            },
        );
        if close {
            app.dialog = None;
        }
    }
    if app.cache_dialog.is_some() {
        let mut close = false;
        let mut ok = false;
        egui::Window::new("Cache").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(
            &ctx,
            |ui| {
                ui.label(crate::tf!(
                    "Taille du cache en Mo (RAM totale : {} Mo)",
                    "Cache size in MB (total RAM: {} MB)",
                    crate::cache::total_ram_mb()
                ));
                ui.add(egui::DragValue::new(&mut app.cache_mb_edit).range(512..=1_000_000).speed(64.0));
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ok = true;
                    }
                    if ui.button(crate::i18n::tr("Annuler")).clicked() {
                        close = true;
                    }
                });
            },
        );
        if ok {
            app.cache.set_budget_mb(app.cache_mb_edit);
            app.settings.set("cache_mb", app.cache_mb_edit as i64);
            app.settings.save();
            close = true;
        }
        if close {
            app.cache_dialog = None;
        }
    }
    if let Some((pt, mut text)) = app.annot.text_prompt.take() {
        let mut keep = true;
        let mut ok = false;
        egui::Window::new("Annotation")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(&ctx, |ui| {
                ui.label(crate::i18n::tr("Texte :"));
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(300.0));
                if text.is_empty() && !r.has_focus() {
                    r.request_focus();
                }
                if (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter)) {
                    ok = true;
                }
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ok = true;
                    }
                    if ui.button(crate::i18n::tr("Annuler")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        keep = false;
                    }
                });
            });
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
    for kind in 0..3 {
        let slot = match kind {
            0 => &mut app.root_prompt,
            1 => &mut app.file_prompt,
            _ => &mut app.export_prompt,
        };
        let Some(mut text) = slot.take() else { continue };
        let title = [
            crate::i18n::tr("Dossier projet"),
            crate::i18n::tr("Ouvrir une image / un QuickTime"),
            crate::i18n::tr("Dossier d'export de la review"),
        ][kind];
        let mut keep = true;
        let mut ok = false;
        egui::Window::new(title).collapsible(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(420.0));
            if text.is_empty() && !r.has_focus() {
                r.request_focus();
            }
            let enter = (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
            ui.horizontal(|ui| {
                ok = ui.button("OK").clicked() || enter;
                if ui.button(crate::i18n::tr("Annuler")).clicked() {
                    keep = false;
                }
            });
        });
        if ok {
            let p = std::path::PathBuf::from(text.trim().trim_matches('"'));
            match kind {
                0 => {
                    app.browser.root_text = p.to_string_lossy().to_string();
                    app.scan_root();
                }
                1 => app.defer(crate::app::Deferred::OpenFile(p)),
                _ => app.export_review(&p),
            }
        } else if keep {
            *match kind {
                0 => &mut app.root_prompt,
                1 => &mut app.file_prompt,
                _ => &mut app.export_prompt,
            } = Some(text);
        }
    }
    if app.show_help {
        let mut open = true;
        // movable and resizable; position/size kept by egui
        let c = ctx.content_rect().center();
        let win = egui::Window::new(win_title(crate::i18n::tr("Raccourcis clavier")))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .movable(true)
            .default_pos(c - vec2(330.0, 290.0))
            .default_size(vec2(660.0, 580.0))
            .min_size(vec2(320.0, 200.0));
        show_win(&ctx, win, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("help").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                for (k, t) in [
                    (crate::i18n::tr("Espace"), crate::i18n::tr("lecture / pause")),
                    (crate::i18n::tr("← →  (Maj : ×10)"), crate::i18n::tr("frame précédente / suivante")),
                    (crate::i18n::tr("Début / Fin"), crate::i18n::tr("première / dernière frame")),
                    ("I / O,  Alt+X", crate::i18n::tr("point d'entrée / sortie de la boucle, effacer")),
                    (crate::i18n::tr("Molette"), crate::i18n::tr("zoom sous le curseur")),
                    (crate::i18n::tr("Clic milieu / Alt+clic"), crate::i18n::tr("déplacer l'image")),
                    (crate::i18n::tr("F, double-clic"), crate::i18n::tr("adapter à la fenêtre")),
                    (crate::i18n::tr("Double-clic / Ctrl+double-clic"), crate::i18n::tr("charger la version en A / en B (navigateur)")),
                    (crate::i18n::tr("Maj+double-clic"), crate::i18n::tr("remplacer A en gardant B (navigateur)")),
                    ("1 / 2", "zoom 100 % / 200 %"),
                    ("Ctrl+1…6", crate::i18n::tr("A, B, côte à côte, split, différence, superposition")),
                    ("↑ / ↓", crate::i18n::tr("version B suivante / précédente")),
                    ("Split", crate::i18n::tr("glisser la ligne pour la déplacer, la poignée jaune pour la tourner (Maj : pas de 15°)")),
                    ("E R W D T", crate::i18n::tr("ellipse, rectangle, flèche, main levée, texte — Échap : naviguer")),
                    ("A", crate::i18n::tr("alterner RVB → A → damier pour visualiser A")),
                    ("Ctrl+Z", crate::i18n::tr("annuler la dernière annotation")),
                    ("Ctrl+C", crate::i18n::tr("copier le viewport tel qu'affiché (zoom compris) dans le presse-papiers")),
                    ("Ctrl+Shift+C", crate::i18n::tr("copier l'image affichée à 100 % (sans le zoom) dans le presse-papiers")),
                    ("[ / ]", crate::i18n::tr("frame annotée précédente / suivante")),
                    ("P", crate::i18n::tr("pipette (valeurs du pixel)")),
                    ("H", crate::i18n::tr("masquer les infos à l'écran")),
                    ("Ctrl+F", crate::i18n::tr("viewer en plein écran (Échap : en sortir)")),
                    (crate::i18n::tr("Ctrl+glisser"), crate::i18n::tr("en plein écran : se balader dans le plan, en butée au début et à la fin")),
                    (crate::i18n::tr("Clic long"), crate::i18n::tr("(ou clic droit) sur une icône avec une encoche en haut à droite : ouvre un menu avec des options supplémentaires")),
                    (crate::i18n::tr("Glisser-déposer"), crate::i18n::tr("depuis l'Explorateur : sur le viewer remplace tout, sur le cadre A remplace A, sur le cadre B charge en B")),
                ] {
                    ui.label(RichText::new(k).strong());
                    ui.add(egui::Label::new(t).wrap());
                    ui.end_row();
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
    let font = FontId::proportional(15.0);
    let g = p.layout_no_wrap(t.clone(), font, Color32::WHITE.gamma_multiply(a));
    let r =
        egui::Rect::from_center_size(egui::pos2(c.center().x, c.bottom() - 150.0), g.size() + egui::vec2(28.0, 16.0));
    p.rect_filled(r, 8.0, Color32::from_rgba_unmultiplied(20, 110, 60, (230.0 * a) as u8));
    p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
    ctx.request_repaint();
}

/// Title bar background of floating windows (darker than the body).
pub const WIN_TITLE_BG: Color32 = Color32::from_rgb(22, 23, 27);

/// Floating window title: light, bold text.
pub fn win_title(t: &str) -> RichText {
    RichText::new(t).color(Color32::from_gray(242)).strong()
}

/// Shows a floating window with a dark, readable title bar.
/// egui paints the active window's title bar with `widgets.open.weak_bg_fill`: replace it
/// for the title, then restore the original color for the content (open drop-down menus).
pub fn show_win<R>(
    ctx: &egui::Context,
    w: egui::Window<'_>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<egui::InnerResponse<Option<R>>> {
    let style = ctx.global_style();
    let orig = style.visuals.widgets.open.weak_bg_fill;
    let frame = egui::Frame::window(&style).fill(WIN_TITLE_BG);
    ctx.global_style_mut(|s| s.visuals.widgets.open.weak_bg_fill = WIN_TITLE_BG);
    let r = w.title_frame(frame).show(ctx, |ui| {
        ui.style_mut().visuals.widgets.open.weak_bg_fill = orig;
        add(ui)
    });
    ctx.global_style_mut(|s| s.visuals.widgets.open.weak_bg_fill = orig);
    r
}
