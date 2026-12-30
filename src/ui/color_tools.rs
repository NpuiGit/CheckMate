//! Color tools: CC button (click on/off, right-click menu) and its three floating windows,
//! Correction couleur, Niveaux (Levels) and Courbes (Curves).

use super::os_window::{footer, Part};
use super::theme::{Controls as _, Tip as _};
use super::*;
use crate::app::color_tools::{curve_eval, ToolHist, CHANNELS};

const PANEL_BG: Color32 = theme::FIELD;
const HIST_FILL: Color32 = Color32::from_gray(0xa9);
const GRID_C: Color32 = Color32::from_gray(0x44);
/// Tint of the R, G, B channels (histograms and curves).
const CH_C: [Color32; 3] =
    [Color32::from_rgb(235, 90, 90), Color32::from_rgb(110, 210, 110), Color32::from_rgb(100, 150, 245)];

fn channel_names() -> [&'static str; CHANNELS] {
    if crate::i18n::en() {
        ["RGB", "R", "G", "B"]
    } else {
        ["RVB", "R", "V", "B"]
    }
}

fn ch_color(ch: usize) -> Color32 {
    if ch == 0 {
        Color32::WHITE
    } else {
        CH_C[ch - 1]
    }
}

// ====================================================================== toolbar button
/// CC button: click, right-click or long press = menu of the three windows and "Tout réinitialiser".
/// Lit while at least one tool is on.
pub(super) fn cc_button(app: &mut App, ui: &mut egui::Ui, size: Vec2) {
    let tip = crate::i18n::tr(
        "Correction couleur : ouvre Correction, Niveaux ou Courbes ; chaque fenêtre a son interrupteur ON / OFF",
    );
    let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("cc_menu", "open")))).unwrap_or(false);
    // lit only while a tool is on and changes the image
    let active = {
        let t = &app.cc.tools;
        let changes = [!app.cc.grade.is_identity(), !t.levels_identity(), !t.curves_identity()];
        (0..3).any(|i| app.cc.on[i] && changes[i])
    };
    let r = icons::Button::new("grade", size, 18.0).on(active).menu(true).tip(if busy { "" } else { tip }).show(ui);
    let (clicked, mut open) = hold_menu(ui, &r, "cc_menu");
    if clicked {
        // a left click opens the menu too (toggles it)
        open = !busy;
        ui.data_mut(|d| d.insert_temp(egui::Id::unique(("cc_menu", "open")), open));
    }
    if !open {
        return;
    }
    let pid = egui::Id::unique("cc_menu_popup");
    let mut close = false;
    let t = &app.cc.tools;
    // tool that changes the image: on and not neutral (green dot)
    let neutral = [app.cc.grade.is_identity(), t.levels_identity(), t.curves_identity()];
    let modified: [bool; 3] = std::array::from_fn(|i| app.cc.on[i] && !neutral[i]);
    let items = [
        ("grade", crate::i18n::tr("Correction…")),
        ("levels", crate::i18n::tr("Niveaux…")),
        ("curves", crate::i18n::tr("Courbes…")),
        ("reset", crate::i18n::tr("Tout réinitialiser")),
    ];
    let area = egui::Area::new(pid)
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(pos2(r.rect.left() - 6.0, r.rect.top()))
        .constrain(true)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                theme::menu(ui, 232.0);
                let any = neutral.iter().any(|n| !*n);
                for (i, (icon, label)) in items.iter().enumerate() {
                    if i == 3 {
                        theme::menu_line(ui);
                    }
                    let shown = i < 3 && app.cc.tools.open[i];
                    let row = |ui: &mut egui::Ui| theme::item_on(ui, icon, label, "", shown);
                    let mut resp = ui.add_enabled_ui(i < 3 || any, row).inner;
                    if i == 3 {
                        resp =
                            resp.tip(crate::i18n::tr("Remet à zéro la correction couleur, les niveaux et les courbes"));
                    } else if modified[i] {
                        // tool whose settings aren't neutral: small dot at the right
                        let c = pos2(resp.rect.right() - 12.0, resp.rect.center().y);
                        ui.painter().circle_filled(c, 3.5, A_C);
                        resp = resp.tip(crate::i18n::tr("Activé, réglages modifiés"));
                    }
                    if resp.clicked() {
                        if i < 3 {
                            app.cc.tools.open[i] = true;
                            app.cc.on[i] = true;
                        } else {
                            app.cc.grade = crate::color::Grade::default();
                            app.cc.tools.reset_levels();
                            app.cc.tools.reset_curves();
                            app.save_cc();
                        }
                        close = true;
                    }
                }
            });
        });
    let outside = ui.input(|i| i.pointer.any_pressed())
        && ui
            .input(|i| i.pointer.interact_pos())
            .map(|p| !area.response.rect.contains(p) && !r.rect.contains(p))
            .unwrap_or(false);
    if close || outside || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.insert_temp(egui::Id::unique(("cc_menu", "open")), false));
    }
}

// ====================================================================== windows
/// The three windows, each shown while open.
pub(super) fn color_windows(app: &mut App, ctx: &egui::Context) {
    // a handle or a curve point dragged at the previous frame: nothing heavy until it's released (the
    // Curves histogram and the saved settings follow at the release)
    let drag_id = egui::Id::unique("cc_tools_dragging");
    let dragging = ctx.data_mut(|d| d.remove_temp::<bool>(drag_id)).unwrap_or(false);
    app.cc.tools.dragging = dragging;
    app.update_tools_hist();
    let tr = crate::i18n::tr;
    if app.cc.tools.open[0] {
        let win = OsWindow::new("cc_correction", tr("Correction"), vec2(WIN_W, 300.0), vec2(WIN_W, 200.0)).fit();
        app.cc.tools.open[0] = tool_window(app, ctx, 0, win.icon("grade"), correction_body);
    }
    if app.cc.tools.open[1] {
        let win = OsWindow::new("cc_levels", tr("Niveaux"), vec2(WIN_W, 468.0), vec2(WIN_W, 400.0));
        app.cc.tools.open[1] = tool_window(app, ctx, 1, win.icon("levels"), levels_body);
    }
    if app.cc.tools.open[2] {
        let win = OsWindow::new("cc_curves", tr("Courbes"), vec2(WIN_W, 510.0), vec2(WIN_W, 440.0));
        app.cc.tools.open[2] = tool_window(app, ctx, 2, win.icon("curves"), curves_body);
    }
    if app.cc.tools.open.iter().any(|o| *o) && !dragging {
        app.cc.tools.save(&mut app.settings);
    }
}

/// Width of the three windows.
const WIN_W: f32 = 380.0;

/// One of the three windows, with the on / off switch of its tool in the title bar.
fn tool_window(
    app: &mut App,
    ctx: &egui::Context,
    tool: usize,
    win: OsWindow<'_>,
    body: fn(&mut App, &mut egui::Ui),
) -> bool {
    win.show_parts(ctx, |ui, part| match part {
        Part::Head => {
            let tip = crate::i18n::tr("Applique cet outil ou le coupe (les réglages sont gardés)");
            ui.toggle(&mut app.cc.on[tool]).tip(tip);
        }
        Part::Body => body(app, ui),
    })
}

/// Slots the corrections apply to, at the right of the row (only with a B media).
fn apply_to(app: &mut App, ui: &mut egui::Ui) {
    if app.b.is_none() {
        return;
    }
    right(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for w in [1, 0] {
            let name = theme::slot_name(w);
            let tip = if app.cc.slots[w] {
                crate::tf!("Appliqué à {name} : cliquer pour l'enlever", "Applied to {name}: click to remove it")
            } else {
                crate::tf!("Appliquer à {name}", "Apply to {name}")
            };
            if theme::slot_toggle(ui, w, app.cc.slots[w], 22.0).tip(tip).clicked() {
                app.cc.slots[w] = !app.cc.slots[w];
                app.save_cc();
            }
        }
        ui.add_space(5.0);
        theme::dim(ui, crate::i18n::tr("Appliquer à"));
    });
}

/// Bottom row: "Réinitialiser tout" for this tool, other buttons on the left (`left`).
fn reset_row(ui: &mut egui::Ui, enabled: bool, tip: &str, left: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut reset = false;
    footer(ui, |ui| {
        left(ui);
        right(ui, |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                reset = theme::icon_text(ui, "reset", crate::i18n::tr("Réinitialiser tout")).tip(tip).clicked();
            });
        });
    });
    reset
}

/// Height taken under the flexible part (histogram, graph) at the previous frame: the flexible part gets the
/// rest of the window, so the bottom row is never cut whatever the fonts and the scale.
fn rest_below(ui: &egui::Ui, key: &str, guess: f32) -> f32 {
    ui.data(|d| d.get_temp::<f32>(egui::Id::unique(("cc_rest_below", key)))).unwrap_or(guess)
}

/// Measures what was laid out under the flexible part (`from`: its bottom), for the next frame.
fn store_rest_below(ui: &egui::Ui, key: &str, from: f32) {
    let h = ui.min_rect().bottom() - from;
    let id = egui::Id::unique(("cc_rest_below", key));
    if ui.data(|d| d.get_temp::<f32>(id)).map(|o| (o - h).abs() > 0.5).unwrap_or(true) {
        ui.data_mut(|d| d.insert_temp(id, h));
        ui.ctx().request_repaint();
    }
}

fn channel_combo(ui: &mut egui::Ui, id: &str, ch: &mut usize) {
    theme::dim(ui, crate::i18n::tr("Canal"));
    let names = channel_names();
    theme::combo(id).width(84.0).selected_text(names[*ch]).show_ui(ui, |ui| {
        for (i, n) in names.iter().enumerate() {
            ui.selectable_value(ch, i, *n);
        }
    });
}

// ---------------------------------------------------------------------- Correction
fn correction_body(app: &mut App, ui: &mut egui::Ui) {
    if app.b.is_some() {
        ui.horizontal(|ui| apply_to(app, ui));
        ui.add_space(3.0);
    }
    let mut changed = false;
    let g = &mut app.cc.grade;
    let def = crate::color::Grade::default();
    type Row<'a> = (&'a str, &'a str, &'a mut f32, f32, std::ops::RangeInclusive<f32>);
    let tint = crate::i18n::tr("Teinte (vert ↔ magenta)");
    let rows: [Row<'_>; 6] = [
        (crate::i18n::tr("Saturation"), "", &mut g.saturation, def.saturation, 0.0..=3.0),
        (crate::i18n::tr("Contraste"), "", &mut g.contrast, def.contrast, 0.25..=3.0),
        (crate::i18n::tr("Gamma"), "", &mut g.gamma, def.gamma, 0.2..=4.0),
        (crate::i18n::tr("Gain"), "", &mut g.gain, def.gain, 0.0..=8.0),
        (crate::i18n::tr("Offset"), "", &mut g.offset, def.offset, -0.5..=0.5),
        (crate::i18n::tr("Teinte"), tint, &mut g.tint, def.tint, -1.0..=1.0),
    ];
    ui.spacing_mut().item_spacing.y = 5.0;
    for (label, more, v, d, range) in rows {
        changed |= grade_row(ui, (label, more), v, d, range);
    }
    let neutral = app.cc.grade.is_identity();
    let tip = crate::i18n::tr("Remet toutes les valeurs de la correction couleur par défaut");
    if reset_row(ui, !neutral, tip, |_| {}) {
        app.cc.grade = crate::color::Grade::default();
        changed = true;
    }
    if changed {
        app.save_cc();
    }
}

/// Setting of the correction: name (`more`: its tooltip), slider with a mark at the default value once changed,
/// value, and the arrow that resets this one alone.
fn grade_row(
    ui: &mut egui::Ui,
    (label, more): (&str, &str),
    v: &mut f32,
    def: f32,
    range: std::ops::RangeInclusive<f32>,
) -> bool {
    let on = *v != def;
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 22.0;
        ui.spacing_mut().item_spacing.x = 0.0;
        let (r, resp) = ui.allocate_exact_size(vec2(80.0, 22.0), Sense::hover());
        let (fg, font) = if on { (theme::TX, bold(13.0)) } else { (theme::TX2, FontId::proportional(13.0)) };
        ui.painter().text(r.left_center(), Align2::LEFT_CENTER, label, FontId::proportional(13.0), fg);
        if !more.is_empty() {
            resp.tip(more);
        }
        let w = ui.available_width() - 74.0;
        let mut changed = theme::slider(ui, v, range, w, on.then_some(def)).changed();
        ui.scope(|ui| {
            // plain value: drag it or click it to type
            let s = ui.style_mut();
            for x in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active] {
                x.weak_bg_fill = Color32::TRANSPARENT;
            }
            s.visuals.widgets.inactive.fg_stroke.color = if on { theme::TX } else { theme::TX3 };
            s.text_styles.insert(egui::TextStyle::Button, font);
            s.spacing.button_padding.x = 0.0;
            let field = egui::DragValue::new(v).speed(0.005).min_decimals(2).max_decimals(3);
            changed |= ui.add_sized(vec2(50.0, 22.0), field).changed();
        });
        if *v != def {
            let name = label.to_lowercase();
            let tip = crate::tf!("Réinitialiser {} ({})", "Reset {} ({})", name, def);
            if icons::Button::new("reset", vec2(22.0, 22.0), 14.0).tip(&tip).show(ui).clicked() {
                *v = def;
                changed = true;
            }
        }
        changed
    })
    .inner
}

// ---------------------------------------------------------------------- shared drawing
fn hist_bins(h: &ToolHist, ch: usize) -> &[f32] {
    if ch == 0 {
        &h.bins[3]
    } else {
        &h.bins[ch - 1]
    }
}

/// Histogram filled from the bottom of `r` (bins spread over its width).
fn draw_hist(p: &egui::Painter, r: Rect, bins: &[f32], fill: Color32) {
    let n = bins.len().max(1);
    let w = r.width() / n as f32;
    for (i, b) in bins.iter().enumerate() {
        if *b <= 0.0 {
            continue;
        }
        let x = r.left() + i as f32 * w;
        let top = r.bottom() - b * r.height();
        p.rect_filled(Rect::from_min_max(pos2(x, top), pos2(x + w + 0.5, r.bottom())), 0.0, fill);
    }
}

/// Black on the left, white on the right.
fn gradient(p: &egui::Painter, r: Rect) {
    let mut mesh = egui::Mesh::default();
    let (c0, c1) = (Color32::BLACK, Color32::WHITE);
    mesh.colored_vertex(r.left_top(), c0);
    mesh.colored_vertex(r.left_bottom(), c0);
    mesh.colored_vertex(r.right_bottom(), c1);
    mesh.colored_vertex(r.right_top(), c1);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
}

/// Slider handle: white triangle pointing up at `x`, its top on `y`, larger while dragged.
fn handle(p: &egui::Painter, x: f32, y: f32, active: bool) {
    let (w, h) = if active { (7.5, 10.0) } else { (6.0, 8.0) };
    let pts = vec![pos2(x, y), pos2(x + w, y + h), pos2(x - w, y + h)];
    p.add(egui::Shape::convex_polygon(pts, Color32::WHITE, Stroke::NONE));
}

/// A handle or a curve point is being dragged: keeps frames coming and defers the heavy work (see `color_windows`).
fn mark_dragging(ui: &egui::Ui) {
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("cc_tools_dragging"), true));
    ui.ctx().request_repaint();
}

/// Track of draggable handles under a bar. `vals` in 0..1 of the track; returns the dragged one and its new value.
fn handle_track(ui: &mut egui::Ui, id: &str, width: f32, vals: &[f32]) -> Option<(usize, f32)> {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 13.0), Sense::click_and_drag());
    // the end handles stick out of the bar
    let p = ui.painter();
    let key = egui::Id::unique((id, "drag"));
    let x_of = |t: f32| r.left() + t.clamp(0.0, 1.0) * r.width();
    let mut dragging: Option<usize> = ui.data(|d| d.get_temp::<Option<usize>>(key)).flatten();
    if resp.drag_started() {
        if let Some(pp) = resp.interact_pointer_pos() {
            // nearest handle; on a tie (handles on top of each other) the last one, so the white point can leave the right end
            dragging = vals
                .iter()
                .enumerate()
                .min_by(|a, b| (x_of(*a.1) - pp.x).abs().total_cmp(&(x_of(*b.1) - pp.x).abs()))
                .map(|(i, _)| i);
            ui.data_mut(|d| d.insert_temp(key, dragging));
        }
    }
    for (i, t) in vals.iter().enumerate() {
        handle(p, x_of(*t), r.top() + 3.0, dragging == Some(i) && resp.dragged());
    }
    let mut out = None;
    if resp.dragged() {
        mark_dragging(ui);
        if let (Some(i), Some(pp)) = (dragging, resp.interact_pointer_pos()) {
            out = Some((i, ((pp.x - r.left()) / r.width()).clamp(0.0, 1.0)));
        }
    }
    if resp.drag_stopped() {
        ui.data_mut(|d| d.remove::<Option<usize>>(key));
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    out
}

/// Width of the value fields.
const FIELD_W: f32 = 58.0;

fn value_field(ui: &mut egui::Ui, v: &mut f32, span: f32, range: std::ops::RangeInclusive<f32>) -> bool {
    let decimals = if span > 100.0 { 1 } else { 3 };
    let field = egui::DragValue::new(v).speed(span / 500.0).range(range).fixed_decimals(decimals);
    theme::num(ui, FIELD_W, field).changed()
}

/// No image or no histogram yet: a dark empty box with a hint.
fn empty_box(ui: &mut egui::Ui, size: Vec2) {
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(r, 2.0, PANEL_BG);
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        crate::i18n::tr("Pas d'image affichée"),
        egui::FontId::proportional(13.0),
        theme::TX2,
    );
}

/// Short number: no decimals for large values (depth), three for 0..1 values.
fn num(v: f32) -> String {
    if v == 0.0 {
        "0".into()
    } else if v.abs() >= 100.0 {
        format!("{v:.0}")
    } else if v.abs() >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.3}")
    }
}

fn source_note(app: &App, ui: &mut egui::Ui, h: &ToolHist) {
    let slot = if app.cmp.mode == Mode::B && app.b.is_some() { "B" } else { "A" };
    let range = if h.hi > 1.0 + 1e-6 || h.lo < -1e-6 {
        let (lo, hi) = (num(h.lo), num(h.hi));
        crate::tf!(
            "Histogramme de {slot} · valeurs affichées de {lo} à {hi}",
            "Histogram of {slot} · displayed values from {lo} to {hi}"
        )
    } else {
        crate::tf!(
            "Histogramme de {slot} · valeurs affichées de 0 à 1",
            "Histogram of {slot} · displayed values from 0 to 1"
        )
    };
    theme::hint(ui, range);
}

// ---------------------------------------------------------------------- Levels
fn levels_body(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        channel_combo(ui, "levels_ch", &mut app.cc.tools.levels_ch);
        apply_to(app, ui);
    });
    ui.add_space(3.0);
    let t = &mut app.cc.tools;
    let w = ui.available_width();
    let ch = t.levels_ch;
    // the histogram takes the height left by the rest (resizable window)
    let hist_h = (ui.available_height() - rest_below(ui, "levels", 204.0)).max(100.0);
    let Some(h) = t.hist.as_ref() else {
        empty_box(ui, vec2(w, hist_h));
        return;
    };
    let (lo, hi) = (h.lo, h.hi);
    let span = (hi - lo).max(1e-9);
    // histogram
    ui.spacing_mut().item_spacing.y = 0.0;
    let (r, _) = ui.allocate_exact_size(vec2(w, hist_h), Sense::hover());
    let hist_bottom = r.bottom();
    let p = ui.painter();
    p.rect_filled(r, 0.0, PANEL_BG);
    let fill = if ch == 0 { HIST_FILL } else { CH_C[ch - 1].gamma_multiply(0.8) };
    draw_hist(p, r.shrink2(vec2(0.0, 2.0)), hist_bins(h, ch), fill);
    // input handles: black, mid, white
    let l = t.levels[ch];
    let tb = (l.in_black - lo) / span;
    let tw = (l.in_white - lo) / span;
    let tm = tb + (tw - tb) * l.mid_t();
    let in_handles = [tb, tm, tw];
    if let Some((i, v)) = handle_track(ui, "levels_in", w, &in_handles) {
        let l = &mut t.levels[ch];
        let val = lo + v * span;
        match i {
            0 => l.in_black = val.min(l.in_white - span * 0.004),
            2 => l.in_white = val.max(l.in_black + span * 0.004),
            _ => l.set_mid_t((v - tb) / (tw - tb).max(1e-6)),
        }
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let l = &mut t.levels[ch];
        value_field(ui, &mut l.in_black, span, f32::MIN..=f32::MAX);
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(((w - 3.0 * FIELD_W) / 2.0).max(0.0));
        let gamma = egui::DragValue::new(&mut l.gamma).speed(0.01).range(0.1..=9.99).fixed_decimals(2);
        theme::num(ui, FIELD_W, gamma).tip(crate::i18n::tr("Gamma des tons moyens (1 = neutre)"));
        right(ui, |ui| {
            value_field(ui, &mut l.in_white, span, f32::MIN..=f32::MAX);
        });
        // typed values: the white point stays above the black point
        if l.in_white <= l.in_black {
            l.in_white = l.in_black + span * 0.004;
        }
    });
    ui.add_space(9.0);
    theme::dim(ui, crate::i18n::tr("Sortie")).tip(crate::i18n::tr("Niveaux de sortie"));
    ui.add_space(6.0);
    let (gr, _) = ui.allocate_exact_size(vec2(w, 12.0), Sense::hover());
    gradient(ui.painter(), gr);
    let l = t.levels[ch];
    let out_handles = [l.out_black, l.out_white];
    if let Some((i, v)) = handle_track(ui, "levels_out", w, &out_handles) {
        let l = &mut t.levels[ch];
        if i == 0 {
            l.out_black = v;
        } else {
            l.out_white = v;
        }
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let l = &mut t.levels[ch];
        value_field(ui, &mut l.out_black, 1.0, 0.0..=1.0);
        right(ui, |ui| {
            value_field(ui, &mut l.out_white, 1.0, 0.0..=1.0);
        });
    });
    ui.add_space(9.0);
    source_note(app, ui, app.cc.tools.hist.as_ref().unwrap());
    let any = !app.cc.tools.levels_identity();
    let t = &mut app.cc.tools;
    let auto = |ui: &mut egui::Ui| {
        if theme::icon_text(ui, "magic-wand", crate::i18n::tr("Auto")).clicked() {
            t.auto_levels();
        }
        theme::help(ui, crate::i18n::tr("Place les points noir et blanc aux bornes de l'histogramme de l'image affichée, pour retirer les parties vides à gauche et à droite, et remet les tons moyens au centre. Calculé une fois, au clic, sur la frame courante"));
    };
    if reset_row(ui, any, crate::i18n::tr("Remet les niveaux des quatre canaux par défaut"), auto) {
        app.cc.tools.reset_levels();
    }
    store_rest_below(ui, "levels", hist_bottom);
}

// ---------------------------------------------------------------------- Curves
fn curves_body(app: &mut App, ui: &mut egui::Ui) {
    let before = app.cc.tools.curves_ch;
    ui.horizontal(|ui| {
        channel_combo(ui, "curves_ch", &mut app.cc.tools.curves_ch);
        apply_to(app, ui);
    });
    let t = &mut app.cc.tools;
    if t.curves_ch != before {
        t.curve_sel = None;
    }
    ui.add_space(3.0);
    let ch = t.curves_ch;
    // the graph fills the window (resizable), square or not
    let gw = ui.available_width().max(160.0);
    let gh = (ui.available_height() - rest_below(ui, "curves", 160.0)).max(160.0);
    // curves work over 0..1: the values after the levels (Auto in the Levels window brings a depth pass there)
    let (lo, hi) = (0.0f32, 1.0f32);
    let span = (hi - lo).max(1e-9);
    let (g, _) = ui.allocate_exact_size(vec2(gw, gh), Sense::hover());
    let graph_bottom = g.bottom();
    let resp = ui.interact(g, egui::Id::unique("curves_graph"), Sense::click_and_drag());
    let p = ui.painter_at(g.expand(6.0));
    p.rect_filled(g, 0.0, PANEL_BG);
    if let Some(h) = t.curves_hist.as_ref() {
        let fill = if ch == 0 { Color32::from_gray(0x3d) } else { CH_C[ch - 1].gamma_multiply(0.35) };
        draw_hist(&p, g, hist_bins(h, ch), fill);
    }
    for i in 1..4 {
        let f = i as f32 / 4.0;
        p.vline(g.left() + f * gw, g.y_range(), Stroke::new(1.0, GRID_C));
        p.hline(g.x_range(), g.bottom() - f * gh, Stroke::new(1.0, GRID_C));
    }
    p.line_segment([g.left_bottom(), g.right_top()], Stroke::new(1.0, GRID_C));
    let to_screen = |q: [f32; 2]| pos2(g.left() + q[0] * gw, g.bottom() - q[1] * gh);
    let to_curve = |s: Pos2| [((s.x - g.left()) / gw).clamp(0.0, 1.0), ((g.bottom() - s.y) / gh).clamp(0.0, 1.0)];
    let poly = |c: &[[f32; 2]]| -> Vec<Pos2> {
        (0..=160).map(|i| i as f32 / 160.0).map(|x| to_screen([x, curve_eval(c, x).clamp(0.0, 1.0)])).collect()
    };
    // composite: the modified R, G, B curves shown faintly behind
    if ch == 0 {
        for k in 1..CHANNELS {
            if !crate::app::color_tools::curve_is_identity(&t.curves[k]) {
                p.add(egui::Shape::line(poly(&t.curves[k]), Stroke::new(1.0, CH_C[k - 1].gamma_multiply(0.6))));
            }
        }
    }
    // interaction: press near a point = take it, elsewhere = new point; drag out of the graph = remove
    let drag_key = egui::Id::unique("curves_drag");
    let mut dragging: Option<usize> = ui.data(|d| d.get_temp(drag_key)).flatten();
    let mut removing = false;
    if resp.drag_started() || resp.clicked() {
        if let Some(pp) = resp.interact_pointer_pos() {
            let c = &mut t.curves[ch];
            let near =
                c.iter().enumerate().map(|(i, q)| (i, to_screen(*q).distance(pp))).min_by(|a, b| a.1.total_cmp(&b.1));
            let i = match near {
                Some((i, d)) if d < 9.0 => i,
                _ => {
                    let q = to_curve(pp);
                    let i = c.iter().position(|x| x[0] > q[0]).unwrap_or(c.len());
                    // not on top of a neighbour
                    let free = c.get(i.wrapping_sub(1)).map(|x| q[0] - x[0] > 0.01).unwrap_or(true)
                        && c.get(i).map(|x| x[0] - q[0] > 0.01).unwrap_or(true);
                    if free {
                        c.insert(i, q);
                        i
                    } else {
                        i.min(c.len() - 1)
                    }
                }
            };
            t.curve_sel = Some(i);
            dragging = Some(i);
        }
    }
    if resp.dragged() {
        mark_dragging(ui);
        if let (Some(i), Some(pp)) = (dragging, resp.interact_pointer_pos()) {
            let c = &mut t.curves[ch];
            let n = c.len();
            if i < n {
                let q = to_curve(pp);
                let xmin = if i == 0 { 0.0 } else { c[i - 1][0] + 0.01 };
                let xmax = if i + 1 == n { 1.0 } else { c[i + 1][0] - 0.01 };
                c[i] = [q[0].clamp(xmin, xmax), q[1]];
                // dragged well out of the graph: removed on release (not the two ends)
                removing = n > 2 && i > 0 && i + 1 < n && !g.expand(20.0).contains(pp);
            }
        }
    }
    if resp.drag_stopped() {
        if let (Some(i), Some(pp)) = (dragging, resp.interact_pointer_pos()) {
            let c = &mut t.curves[ch];
            if c.len() > 2 && i > 0 && i + 1 < c.len() && !g.expand(20.0).contains(pp) {
                c.remove(i);
                t.curve_sel = None;
            }
        }
        dragging = None;
    }
    ui.data_mut(|d| d.insert_temp(drag_key, dragging));
    if let Some(i) = t.curve_sel {
        let c = &mut t.curves[ch];
        let del = ui.input(|inp| inp.key_pressed(egui::Key::Delete) || inp.key_pressed(egui::Key::Backspace));
        if del && i > 0 && i + 1 < c.len() {
            c.remove(i);
            t.curve_sel = None;
        }
    }
    let c = &t.curves[ch];
    let shown: Vec<[f32; 2]> =
        c.iter().enumerate().filter(|(i, _)| !(removing && dragging == Some(*i))).map(|(_, q)| *q).collect();
    p.add(egui::Shape::line(poly(&shown), Stroke::new(2.0, ch_color(ch))));
    for (i, q) in c.iter().enumerate() {
        if removing && dragging == Some(i) {
            continue;
        }
        let s = to_screen(*q);
        let r = Rect::from_center_size(s, vec2(8.0, 8.0));
        if t.curve_sel == Some(i) {
            p.rect_filled(r, 0.0, Color32::WHITE);
        } else {
            p.rect_filled(r, 0.0, PANEL_BG);
            p.rect_stroke(r, 0.0, Stroke::new(1.5, Color32::WHITE), egui::StrokeKind::Inside);
        }
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    // Input / Output of the selected point, in displayed values
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let sel = t.curve_sel.filter(|i| *i < t.curves[ch].len());
        ui.add_enabled_ui(sel.is_some(), |ui| {
            let mut q = sel.map(|i| t.curves[ch][i]).unwrap_or([0.0, 0.0]);
            let (mut vin, mut vout) = (lo + q[0] * span, lo + q[1] * span);
            theme::dim(ui, crate::i18n::tr("Entrée"));
            let a = value_field(ui, &mut vin, span, lo..=hi);
            ui.add_space(4.0);
            theme::dim(ui, crate::i18n::tr("Sortie"));
            let b = value_field(ui, &mut vout, span, lo..=hi);
            if let (Some(i), true) = (sel, a || b) {
                let c = &mut t.curves[ch];
                let n = c.len();
                let xmin = if i == 0 { 0.0 } else { c[i - 1][0] + 0.01 };
                let xmax = if i + 1 == n { 1.0 } else { c[i + 1][0] - 0.01 };
                q = [((vin - lo) / span).clamp(xmin, xmax), ((vout - lo) / span).clamp(0.0, 1.0)];
                c[i] = q;
            }
        });
    });
    ui.add_space(2.0);
    theme::hint(
        ui,
        crate::i18n::tr(
            "Clic : ajouter un point · glisser : le déplacer · glisser hors du graphe ou Suppr : le retirer",
        ),
    );
    if app.cc.tools.curves_hist.is_some() {
        let slot = if app.cmp.mode == Mode::B && app.b.is_some() { "B" } else { "A" };
        let text = crate::tf!(
            "Histogramme de {slot} après les niveaux · de 0 à 1",
            "Histogram of {slot} after the levels · from 0 to 1"
        );
        theme::hint(ui, text);
    }
    let any = !app.cc.tools.curves_identity();
    if reset_row(ui, any, crate::i18n::tr("Remet les courbes des quatre canaux en diagonale"), |_| {}) {
        app.cc.tools.reset_curves();
    }
    store_rest_below(ui, "curves", graph_bottom);
}
