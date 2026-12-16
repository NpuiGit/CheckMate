//! Color tools: CC button (click on/off, right-click menu) and its three floating windows,
//! Correction couleur, Niveaux (Levels) and Courbes (Curves).

use super::*;
use crate::app::color_tools::{curve_eval, ToolHist, CHANNELS};

const PANEL_BG: Color32 = Color32::from_gray(38);
const HIST_FILL: Color32 = Color32::from_gray(150);
const GRID_C: Color32 = Color32::from_gray(62);
const LABEL_C: Color32 = Color32::from_gray(170);
/// Inset of the bars and histogram so that the end handles are drawn whole.
const PAD: f32 = 7.0;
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
    let r = icons::button(ui, "grade", size, active, if busy { "" } else { tip });
    menu_mark(ui, r.rect);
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
                let font = FontId::proportional(14.0);
                let w = items
                    .iter()
                    .map(|(_, l)| ui.painter().layout_no_wrap(l.to_string(), font.clone(), Color32::WHITE).size().x)
                    .fold(0.0, f32::max)
                    + 60.0;
                let any = neutral.iter().any(|n| !*n);
                for (i, (icon, label)) in items.iter().enumerate() {
                    if i == 3 {
                        ui.separator();
                    }
                    let enabled = i < 3 || any;
                    let sense = if enabled { Sense::click() } else { Sense::hover() };
                    let (row, resp) = ui.allocate_exact_size(vec2(w.max(150.0), 28.0), sense);
                    let open = i < 3 && app.cc.tools.open[i];
                    let bg = if open {
                        Color32::from_rgb(30, 123, 242)
                    } else if resp.hovered() && enabled {
                        Color32::from_gray(60)
                    } else {
                        Color32::TRANSPARENT
                    };
                    let fg = if enabled { icons::FG } else { Color32::from_gray(95) };
                    ui.painter().rect_filled(row, 4.0, bg);
                    icons::draw(
                        ui.painter(),
                        Rect::from_min_size(row.min + vec2(4.0, 4.0), vec2(20.0, 20.0)),
                        icon,
                        fg,
                    );
                    ui.painter().text(
                        pos2(row.left() + 32.0, row.center().y),
                        Align2::LEFT_CENTER,
                        *label,
                        font.clone(),
                        if enabled { Color32::WHITE } else { fg },
                    );
                    // tool whose settings aren't neutral: small dot at the right
                    if i < 3 && modified[i] {
                        ui.painter().circle_filled(pos2(row.right() - 10.0, row.center().y), 3.5, A_C);
                    }
                    let resp = if i == 3 {
                        resp.on_hover_text(crate::i18n::tr(
                            "Remet à zéro la correction couleur, les niveaux et les courbes",
                        ))
                    } else if modified[i] {
                        resp.on_hover_text(crate::i18n::tr("Activé, réglages modifiés"))
                    } else {
                        resp
                    };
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
    if app.cc.tools.open[0] {
        let win = OsWindow::new(
            "cc_correction",
            crate::i18n::tr("Correction couleur"),
            vec2(400.0, 300.0),
            vec2(360.0, 200.0),
        )
        .fit();
        app.cc.tools.open[0] = win.show(ctx, |ui| correction_body(app, ui));
    }
    if app.cc.tools.open[1] {
        let win = OsWindow::new("cc_levels", crate::i18n::tr("Niveaux"), vec2(440.0, 470.0), vec2(340.0, 400.0));
        app.cc.tools.open[1] = win.show(ctx, |ui| levels_body(app, ui));
    }
    if app.cc.tools.open[2] {
        let win = OsWindow::new("cc_curves", crate::i18n::tr("Courbes"), vec2(440.0, 640.0), vec2(320.0, 460.0));
        app.cc.tools.open[2] = win.show(ctx, |ui| curves_body(app, ui));
    }
    if app.cc.tools.open.iter().any(|o| *o) && !dragging {
        app.cc.tools.save(&mut app.settings);
    }
}

/// Top row shared by the three windows: slots the correction applies to (only with a B media), and the
/// ON / OFF switch of this tool (`tool`: 0 Correction, 1 Levels, 2 Curves).
fn header_row(app: &mut App, ui: &mut egui::Ui, tool: usize) {
    ui.horizontal(|ui| {
        if app.b.is_some() {
            ui.label(RichText::new(crate::i18n::tr("Appliquer à")).color(LABEL_C));
            let mut changed = false;
            for (w, tag, col) in [(0usize, "A", A_C), (1, "B", B_C)] {
                changed |= ui.checkbox(&mut app.cc.slots[w], RichText::new(tag).color(col).strong()).changed();
            }
            if changed {
                app.save_cc();
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let tip = crate::i18n::tr("Applique cet outil ou le coupe (les réglages sont gardés)");
            if on_off_switch(ui, app.cc.on[tool]).on_hover_text(tip).clicked() {
                app.cc.on[tool] = !app.cc.on[tool];
            }
        });
    });
    ui.add_space(4.0);
}

/// ON / OFF switch: blue pill with the knob on the right when on, grey with the knob on the left when off.
fn on_off_switch(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(58.0, 24.0), Sense::click());
    let t = ui.ctx().animate_bool_with_time(resp.id, on, 0.12);
    let p = ui.painter();
    let off_bg = if resp.hovered() { Color32::from_gray(78) } else { Color32::from_gray(64) };
    let on_bg = if resp.hovered() { Color32::from_rgb(52, 140, 250) } else { Color32::from_rgb(30, 123, 242) };
    p.rect_filled(
        r,
        r.height() / 2.0,
        egui::Color32::from(egui::lerp(egui::Rgba::from(off_bg)..=egui::Rgba::from(on_bg), t)),
    );
    let rad = r.height() / 2.0 - 3.0;
    let x = egui::lerp(r.left() + 3.0 + rad..=r.right() - 3.0 - rad, t);
    p.circle_filled(pos2(x, r.center().y), rad, Color32::WHITE);
    // label on the side opposite the knob
    let (text, pos, align, col) = if on {
        ("ON", pos2(r.left() + 9.0, r.center().y), Align2::LEFT_CENTER, Color32::WHITE)
    } else {
        ("OFF", pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, Color32::from_gray(190))
    };
    p.text(pos, align, text, FontId::proportional(11.5), col);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// Bottom row: "Réinitialiser tout" for this tool.
fn reset_row(ui: &mut egui::Ui, enabled: bool, tip: &str) -> bool {
    reset_row_with(ui, enabled, tip, |_| {})
}

/// Same, with other buttons on the left of the row (`left`).
fn reset_row_with(ui: &mut egui::Ui, enabled: bool, tip: &str, left: impl FnOnce(&mut egui::Ui)) -> bool {
    ui.add_space(6.0);
    ui.separator();
    ui.horizontal(|ui| {
        left(ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_enabled(enabled, egui::Button::new(crate::i18n::tr("Réinitialiser tout")))
                .on_hover_text(tip)
                .clicked()
        })
        .inner
    })
    .inner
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
    ui.label(RichText::new(crate::i18n::tr("Canal")).color(LABEL_C));
    let names = channel_names();
    egui::ComboBox::from_id_salt(id).width(70.0).selected_text(names[*ch]).show_ui(ui, |ui| {
        for (i, n) in names.iter().enumerate() {
            ui.selectable_value(ch, i, *n);
        }
    });
}

// ---------------------------------------------------------------------- Correction
fn correction_body(app: &mut App, ui: &mut egui::Ui) {
    header_row(app, ui, 0);
    let mut changed = false;
    let g = &mut app.cc.grade;
    let def = crate::color::Grade::default();
    egui::Grid::new("cc_grid").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
        let rows: [(&str, &mut f32, f32, std::ops::RangeInclusive<f32>); 6] = [
            (crate::i18n::tr("Saturation"), &mut g.saturation, def.saturation, 0.0..=3.0),
            (crate::i18n::tr("Contraste"), &mut g.contrast, def.contrast, 0.25..=3.0),
            (crate::i18n::tr("Gamma"), &mut g.gamma, def.gamma, 0.2..=4.0),
            (crate::i18n::tr("Gain"), &mut g.gain, def.gain, 0.0..=8.0),
            (crate::i18n::tr("Offset"), &mut g.offset, def.offset, -0.5..=0.5),
            (crate::i18n::tr("Teinte (vert ↔ magenta)"), &mut g.tint, def.tint, -1.0..=1.0),
        ];
        for (label, v, d, range) in rows {
            ui.label(RichText::new(label).color(Color32::from_gray(200)));
            changed |=
                ui.add(egui::Slider::new(v, range).max_decimals(3).clamping(egui::SliderClamping::Never)).changed();
            // small button: resets this row alone to its default
            let tip = crate::tf!("Réinitialiser {} ({})", "Reset {} ({})", label.to_lowercase(), d);
            let r = ui.add_enabled_ui(*v != d, |ui| icons::button(ui, "reset", vec2(20.0, 20.0), false, &tip)).inner;
            if r.clicked() {
                *v = d;
                changed = true;
            }
            ui.end_row();
        }
    });
    let neutral = app.cc.grade.is_identity();
    if reset_row(ui, !neutral, crate::i18n::tr("Remet toutes les valeurs de la correction couleur par défaut")) {
        app.cc.grade = crate::color::Grade::default();
        changed = true;
    }
    if changed {
        app.save_cc();
    }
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

/// Horizontal (left black → right white) or vertical (bottom black → top white) gradient.
fn gradient(p: &egui::Painter, r: Rect, vertical: bool) {
    let mut mesh = egui::Mesh::default();
    let (c0, c1) = (Color32::BLACK, Color32::WHITE);
    if vertical {
        mesh.colored_vertex(r.left_bottom(), c0);
        mesh.colored_vertex(r.right_bottom(), c0);
        mesh.colored_vertex(r.right_top(), c1);
        mesh.colored_vertex(r.left_top(), c1);
    } else {
        mesh.colored_vertex(r.left_top(), c0);
        mesh.colored_vertex(r.left_bottom(), c0);
        mesh.colored_vertex(r.right_bottom(), c1);
        mesh.colored_vertex(r.right_top(), c1);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
    p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::from_gray(80)), egui::StrokeKind::Inside);
}

/// Photoshop-style slider handle: triangle pointing up at `x`, its top on `y`.
fn handle(p: &egui::Painter, x: f32, y: f32, fill: Color32, active: bool) {
    let (w, h) = (6.0, 10.0);
    let pts = vec![pos2(x, y), pos2(x + w, y + h), pos2(x - w, y + h)];
    let _ = fill;
    // all white (black and grey ones were hard to see), blue outline while dragged
    let stroke = if active {
        Stroke::new(1.5, Color32::from_rgb(30, 123, 242))
    } else {
        Stroke::new(1.0, Color32::from_gray(20))
    };
    p.add(egui::Shape::convex_polygon(pts, Color32::WHITE, stroke));
}

/// A handle or a curve point is being dragged: keeps frames coming and defers the heavy work (see `color_windows`).
fn mark_dragging(ui: &egui::Ui) {
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("cc_tools_dragging"), true));
    ui.ctx().request_repaint();
}

/// Track of draggable handles under a bar. `vals` in 0..1 of the track; returns the dragged one and its new value.
fn handle_track(ui: &mut egui::Ui, id: &str, width: f32, vals: &[(f32, Color32)]) -> Option<(usize, f32)> {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 14.0), Sense::click_and_drag());
    let p = ui.painter();
    let key = egui::Id::unique((id, "drag"));
    let tr = r.shrink2(vec2(PAD, 0.0));
    let x_of = |t: f32| tr.left() + t.clamp(0.0, 1.0) * tr.width();
    let mut dragging: Option<usize> = ui.data(|d| d.get_temp::<Option<usize>>(key)).flatten();
    if resp.drag_started() {
        if let Some(pp) = resp.interact_pointer_pos() {
            // nearest handle; on a tie (handles on top of each other) the last one, so the white point can leave the right end
            dragging = vals
                .iter()
                .enumerate()
                .min_by(|a, b| (x_of(a.1 .0) - pp.x).abs().total_cmp(&(x_of(b.1 .0) - pp.x).abs()))
                .map(|(i, _)| i);
            ui.data_mut(|d| d.insert_temp(key, dragging));
        }
    }
    for (i, (t, c)) in vals.iter().enumerate() {
        handle(p, x_of(*t), r.top() + 1.0, *c, dragging == Some(i) && resp.dragged());
    }
    let mut out = None;
    if resp.dragged() {
        mark_dragging(ui);
        if let (Some(i), Some(pp)) = (dragging, resp.interact_pointer_pos()) {
            out = Some((i, ((pp.x - tr.left()) / tr.width()).clamp(0.0, 1.0)));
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

fn value_field(ui: &mut egui::Ui, v: &mut f32, span: f32, range: std::ops::RangeInclusive<f32>) -> bool {
    let decimals = if span > 100.0 { 1 } else { 3 };
    ui.add(egui::DragValue::new(v).speed(span / 500.0).range(range).fixed_decimals(decimals)).changed()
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
        LABEL_C,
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
    ui.label(RichText::new(range).color(Color32::from_gray(130)).small());
}

// ---------------------------------------------------------------------- Levels
fn levels_body(app: &mut App, ui: &mut egui::Ui) {
    header_row(app, ui, 1);
    let t = &mut app.cc.tools;
    ui.horizontal(|ui| channel_combo(ui, "levels_ch", &mut t.levels_ch));
    ui.add_space(6.0);
    let w = ui.available_width();
    let ch = t.levels_ch;
    ui.label(RichText::new(crate::i18n::tr("Niveaux d'entrée")).color(LABEL_C));
    // the histogram takes the height left by the rest (resizable window)
    let hist_h = (ui.available_height() - rest_below(ui, "levels", 196.0)).max(100.0);
    let Some(h) = t.hist.as_ref() else {
        empty_box(ui, vec2(w, hist_h));
        return;
    };
    let (lo, hi) = (h.lo, h.hi);
    let span = (hi - lo).max(1e-9);
    // histogram
    let (r, _) = ui.allocate_exact_size(vec2(w, hist_h), Sense::hover());
    let hist_bottom = r.bottom();
    let p = ui.painter();
    p.rect_filled(r, 2.0, PANEL_BG);
    let fill = if ch == 0 { HIST_FILL } else { CH_C[ch - 1].gamma_multiply(0.8) };
    draw_hist(p, r.shrink2(vec2(PAD, 2.0)), hist_bins(h, ch), fill);
    // input handles: black, mid, white
    let l = t.levels[ch];
    let tb = (l.in_black - lo) / span;
    let tw = (l.in_white - lo) / span;
    let tm = tb + (tw - tb) * l.mid_t();
    let in_handles = [(tb, Color32::from_gray(10)), (tm, Color32::from_gray(128)), (tw, Color32::WHITE)];
    if let Some((i, v)) = handle_track(ui, "levels_in", w, &in_handles) {
        let l = &mut t.levels[ch];
        let val = lo + v * span;
        match i {
            0 => l.in_black = val.min(l.in_white - span * 0.004),
            2 => l.in_white = val.max(l.in_black + span * 0.004),
            _ => l.set_mid_t((v - tb) / (tw - tb).max(1e-6)),
        }
    }
    ui.horizontal(|ui| {
        let l = &mut t.levels[ch];
        value_field(ui, &mut l.in_black, span, f32::MIN..=f32::MAX);
        let cw = ui.available_width();
        ui.add_space((cw / 2.0 - 60.0).max(0.0));
        ui.add(egui::DragValue::new(&mut l.gamma).speed(0.01).range(0.1..=9.99).fixed_decimals(2))
            .on_hover_text(crate::i18n::tr("Gamma des tons moyens (1 = neutre)"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            value_field(ui, &mut l.in_white, span, f32::MIN..=f32::MAX);
        });
        // typed values: the white point stays above the black point
        if l.in_white <= l.in_black {
            l.in_white = l.in_black + span * 0.004;
        }
    });
    ui.add_space(10.0);
    ui.label(RichText::new(crate::i18n::tr("Niveaux de sortie")).color(LABEL_C));
    let (gr, _) = ui.allocate_exact_size(vec2(w, 14.0), Sense::hover());
    gradient(ui.painter(), gr.shrink2(vec2(PAD, 0.0)), false);
    let l = t.levels[ch];
    let out_handles = [(l.out_black, Color32::from_gray(10)), (l.out_white, Color32::WHITE)];
    if let Some((i, v)) = handle_track(ui, "levels_out", w, &out_handles) {
        let l = &mut t.levels[ch];
        if i == 0 {
            l.out_black = v;
        } else {
            l.out_white = v;
        }
    }
    ui.horizontal(|ui| {
        let l = &mut t.levels[ch];
        value_field(ui, &mut l.out_black, 1.0, 0.0..=1.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            value_field(ui, &mut l.out_white, 1.0, 0.0..=1.0);
        });
    });
    ui.add_space(4.0);
    source_note(app, ui, app.cc.tools.hist.as_ref().unwrap());
    let any = !app.cc.tools.levels_identity();
    let t = &mut app.cc.tools;
    let auto = |ui: &mut egui::Ui| {
        if ui
            .add(egui::Button::new(crate::i18n::tr("Auto")).min_size(vec2(64.0, 0.0)))
            .on_hover_text(crate::i18n::tr("Place les points noir et blanc aux bornes de l'histogramme de l'image affichée, pour retirer les parties vides à gauche et à droite. Calculé une fois, au clic, sur la frame courante"))
            .clicked()
        {
            t.auto_levels();
        }
    };
    if reset_row_with(ui, any, crate::i18n::tr("Remet les niveaux des quatre canaux par défaut"), auto) {
        app.cc.tools.reset_levels();
    }
    store_rest_below(ui, "levels", hist_bottom);
}

// ---------------------------------------------------------------------- Curves
fn curves_body(app: &mut App, ui: &mut egui::Ui) {
    header_row(app, ui, 2);
    let t = &mut app.cc.tools;
    let before = t.curves_ch;
    ui.horizontal(|ui| channel_combo(ui, "curves_ch", &mut t.curves_ch));
    if t.curves_ch != before {
        t.curve_sel = None;
    }
    ui.add_space(6.0);
    let ch = t.curves_ch;
    let bar = 12.0;
    let gap = 4.0;
    // the graph fills the window (resizable), square or not
    let gw = (ui.available_width() - bar - gap).max(160.0);
    let gh = (ui.available_height() - bar - gap - rest_below(ui, "curves", 122.0)).max(160.0);
    // curves work over 0..1: the values after the levels (Auto in the Levels window brings a depth pass there)
    let (lo, hi) = (0.0f32, 1.0f32);
    let span = (hi - lo).max(1e-9);
    // [vertical gradient][graph] then [horizontal gradient] under the graph
    let (outer, _) = ui.allocate_exact_size(vec2(bar + gap + gw, gh + gap + bar), Sense::hover());
    let g = Rect::from_min_size(pos2(outer.left() + bar + gap, outer.top()), vec2(gw, gh));
    let graph_bottom = outer.bottom();
    gradient(ui.painter(), Rect::from_min_size(outer.min, vec2(bar, gh)), true);
    gradient(ui.painter(), Rect::from_min_size(pos2(g.left(), g.bottom() + gap), vec2(gw, bar)), false);
    let resp = ui.interact(g, egui::Id::unique("curves_graph"), Sense::click_and_drag());
    let p = ui.painter_at(g.expand(6.0));
    p.rect_filled(g, 0.0, PANEL_BG);
    if let Some(h) = t.curves_hist.as_ref() {
        let fill = if ch == 0 { Color32::from_gray(88) } else { CH_C[ch - 1].gamma_multiply(0.35) };
        draw_hist(&p, g, hist_bins(h, ch), fill);
    }
    for i in 1..4 {
        let f = i as f32 / 4.0;
        p.vline(g.left() + f * gw, g.y_range(), Stroke::new(1.0, GRID_C));
        p.hline(g.x_range(), g.bottom() - f * gh, Stroke::new(1.0, GRID_C));
    }
    p.rect_stroke(g, 0.0, Stroke::new(1.0, Color32::from_gray(75)), egui::StrokeKind::Inside);
    p.line_segment([g.left_bottom(), g.right_top()], Stroke::new(1.0, Color32::from_gray(105)));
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
    p.add(egui::Shape::line(poly(&shown), Stroke::new(1.5, ch_color(ch))));
    for (i, q) in c.iter().enumerate() {
        if removing && dragging == Some(i) {
            continue;
        }
        let s = to_screen(*q);
        let r = Rect::from_center_size(s, vec2(7.0, 7.0));
        if t.curve_sel == Some(i) {
            p.rect_filled(r, 0.0, Color32::WHITE);
        } else {
            p.rect_filled(r, 0.0, PANEL_BG);
            p.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Inside);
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
            ui.label(RichText::new(crate::i18n::tr("Entrée")).color(LABEL_C));
            let a = value_field(ui, &mut vin, span, lo..=hi);
            ui.add_space(12.0);
            ui.label(RichText::new(crate::i18n::tr("Sortie")).color(LABEL_C));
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
    ui.label(
        RichText::new(crate::i18n::tr(
            "Clic : ajouter un point · glisser : le déplacer · glisser hors du graphe ou Suppr : le retirer",
        ))
        .color(Color32::from_gray(130))
        .small(),
    );
    if app.cc.tools.curves_hist.is_some() {
        let slot = if app.cmp.mode == Mode::B && app.b.is_some() { "B" } else { "A" };
        let text = crate::tf!(
            "Histogramme de {slot} après les niveaux · de 0 à 1",
            "Histogram of {slot} after the levels · from 0 to 1"
        );
        ui.label(RichText::new(text).color(Color32::from_gray(130)).small());
    }
    let any = !app.cc.tools.curves_identity();
    if reset_row(ui, any, crate::i18n::tr("Remet les courbes des quatre canaux en diagonale")) {
        app.cc.tools.reset_curves();
    }
    store_rest_below(ui, "curves", graph_bottom);
}
