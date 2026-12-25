//! Look of the interface: colors, sizes, and the few widgets egui doesn't draw our way.
//!
//! Every grey is neutral (R = G = B), so that the interface doesn't bias how the picture's colors are perceived.
//! Color only carries a meaning: green = A, blue = B, amber = notes and bookmarks, orange = warning, red = error.

use super::bold;
use crate::icons;
use egui::emath::Numeric;
use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use std::ops::RangeInclusive;

/// Behind the panels and around the picture.
pub const BG: Color32 = Color32::from_gray(0x11);
pub const PANEL: Color32 = Color32::from_gray(0x1c);
/// Floating windows, menus.
pub const WIN: Color32 = Color32::from_gray(0x1f);
pub const WIN_LINE: Color32 = Color32::from_gray(0x38);
/// Where something is typed, tracks, inset strips.
pub const FIELD: Color32 = Color32::from_gray(0x12);
/// Buttons and lists.
pub const RAISE: Color32 = Color32::from_gray(0x2a);
/// Under the pointer.
pub const HOVER: Color32 = Color32::from_gray(0x36);
/// Selected row, open menu row.
pub const SEL: Color32 = Color32::from_gray(0x34);
pub const LINE: Color32 = Color32::from_gray(0x2e);
/// Lines between the rows of a window.
pub const ROW_LINE: Color32 = Color32::from_gray(0x33);
/// Note card, group header.
pub const CARD: Color32 = Color32::from_gray(0x26);
/// Text: normal, secondary, hints.
pub const TX: Color32 = Color32::from_gray(0xe4);
pub const TX2: Color32 = Color32::from_gray(0xad);
pub const TX3: Color32 = Color32::from_gray(0x9a);
/// Drawn in a disabled `Ui`, which already halves the opacity.
pub const OFF: Color32 = Color32::from_gray(0x9a);
/// Function turned on: light background, dark icon.
pub const ON: Color32 = Color32::from_gray(0xdc);
pub const ON_FG: Color32 = Color32::from_gray(0x16);
/// Main button of a window, play button, knobs.
pub const PRIM: Color32 = Color32::from_gray(0xde);
pub const PRIM_FG: Color32 = Color32::from_gray(0x11);
pub const RAIL: Color32 = Color32::from_gray(0x4a);
/// In / out range of the timeline.
pub const RANGE: Color32 = Color32::from_gray(0x3a);

pub const A: Color32 = Color32::from_rgb(0x7c, 0xc7, 0x95);
pub const B: Color32 = Color32::from_rgb(0x7f, 0xb0, 0xe6);
pub const AMBER: Color32 = Color32::from_rgb(0xe3, 0xb5, 0x50);
pub const WARN: Color32 = Color32::from_rgb(0xeb, 0xa0, 0x4e);
pub const RED: Color32 = Color32::from_rgb(0xf0, 0x77, 0x6c);
/// Button that deletes for good.
pub const DANGER: Color32 = Color32::from_rgb(0xa8, 0x3a, 0x32);
/// Cached frames of A and B.
pub const CACHE_A: Color32 = Color32::from_rgb(0x6d, 0x9f, 0x7c);
pub const CACHE_B: Color32 = Color32::from_rgb(0x5f, 0x86, 0xb3);
/// Red, green, blue channels in text.
pub const CH_R: Color32 = Color32::from_rgb(0xf2, 0x9a, 0x92);
pub const CH_G: Color32 = Color32::from_rgb(0x8f, 0xd3, 0xa0);
pub const CH_B: Color32 = Color32::from_rgb(0x9b, 0xbc, 0xf0);

/// Corner radius of the controls, of the panels, of the windows.
pub const R: f32 = 5.0;
pub const PANEL_R: f32 = 6.0;
pub const WIN_R: f32 = 8.0;
/// Height of a control.
pub const H: f32 = 28.0;
/// Gap between the panels.
pub const GAP: f32 = 6.0;

/// Always dark, whatever the system theme (egui follows it by default: light Windows 10 → light interface).
pub fn setup(ctx: &egui::Context) {
    ctx.set_theme(egui::ThemePreference::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, egui::Visuals::dark());
    ctx.style_mut_of(egui::Theme::Dark, |s| {
        let sp = &mut s.spacing;
        sp.item_spacing = vec2(8.0, 6.0);
        sp.button_padding = vec2(10.0, 4.0);
        sp.interact_size = vec2(40.0, H);
        sp.menu_margin = egui::Margin::same(6);
        sp.window_margin = egui::Margin::same(14);
        sp.icon_width = 15.0;
        sp.icon_spacing = 8.0;
        sp.tooltip_width = 380.0;
        sp.combo_width = 60.0;
        let v = &mut s.visuals;
        v.panel_fill = PANEL;
        v.window_fill = WIN;
        v.window_stroke = Stroke::new(1.0, WIN_LINE);
        v.window_corner_radius = (WIN_R as u8).into();
        v.menu_corner_radius = (WIN_R as u8).into();
        let shadow =
            egui::epaint::Shadow { offset: [0, 6], blur: 14, spread: 0, color: Color32::from_black_alpha(140) };
        v.popup_shadow = shadow;
        v.window_shadow = shadow;
        v.extreme_bg_color = FIELD;
        v.faint_bg_color = CARD;
        v.weak_text_color = Some(TX3);
        v.hyperlink_color = Color32::from_gray(0xdd);
        v.warn_fg_color = WARN;
        v.error_fg_color = RED;
        v.selection.bg_fill = Color32::from_gray(0x4a);
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.text_cursor.stroke = Stroke::new(1.5, Color32::WHITE);
        let w = &mut v.widgets;
        let set = |x: &mut egui::style::WidgetVisuals, bg: Color32, fg: Color32| {
            (x.weak_bg_fill, x.bg_fill, x.bg_stroke) = (bg, bg, Stroke::NONE);
            (x.fg_stroke, x.corner_radius, x.expansion) = (Stroke::new(1.0, fg), (R as u8).into(), 0.0);
        };
        set(&mut w.noninteractive, PANEL, TX);
        w.noninteractive.bg_stroke = Stroke::new(1.0, ROW_LINE);
        set(&mut w.inactive, RAISE, TX);
        set(&mut w.hovered, HOVER, Color32::WHITE);
        set(&mut w.active, Color32::from_gray(0x40), Color32::WHITE);
        set(&mut w.open, HOVER, Color32::WHITE);
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(13.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(11.5));
    });
}

/// Inside a lighter box (settings of a sub-folder): lists and hints one step lighter.
pub fn lift(ui: &mut Ui) {
    let v = ui.visuals_mut();
    v.weak_text_color = Some(Color32::from_gray(0xa6));
    let w = &mut v.widgets;
    for (x, bg) in [(&mut w.inactive, 0x3a), (&mut w.hovered, 0x46), (&mut w.open, 0x46), (&mut w.active, 0x50)] {
        (x.weak_bg_fill, x.bg_fill) = (Color32::from_gray(bg), Color32::from_gray(bg));
    }
}

// ------------------------------------------------------------------ text
/// Section title.
pub fn title(ui: &mut Ui, t: impl Into<String>) -> Response {
    ui.label(RichText::new(t).font(bold(13.0)).color(TX))
}
/// Name of a setting, in front of it.
pub fn dim(ui: &mut Ui, t: impl Into<String>) -> Response {
    ui.label(RichText::new(t).color(TX2))
}
/// Explanation under or beside a setting.
pub fn hint(ui: &mut Ui, t: impl Into<String>) -> Response {
    ui.label(RichText::new(t).weak())
}
/// Name of a setting in a column `w` wide.
pub fn name(ui: &mut Ui, t: impl Into<String>, w: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(w, H), Sense::hover());
    let g = egui::WidgetText::from(RichText::new(t).color(TX2)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        w,
        egui::TextStyle::Body,
    );
    ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, TX2);
    resp
}

// ------------------------------------------------------------------ tooltips
fn tip_frame(margin: egui::Margin) -> egui::Frame {
    egui::Frame::NONE
        .fill(Color32::from_gray(0x48))
        .stroke(Stroke::new(1.0, Color32::from_gray(0x5e)))
        .corner_radius(R as u8)
        .inner_margin(margin)
}

const TIP_FG: Color32 = Color32::from_gray(0xf2);

fn show_tip(mut t: egui::Tooltip<'_>, margin: egui::Margin, w: f32, add: impl FnOnce(&mut Ui)) {
    t.popup = t.popup.frame(tip_frame(margin)).width(w);
    t.show(|ui| {
        ui.set_max_width(w);
        let v = &mut ui.visuals_mut().widgets.noninteractive;
        (v.fg_stroke.color, v.bg_stroke.color) = (TIP_FG, Color32::from_gray(0x66));
        add(ui)
    });
}

/// Tooltips: mid grey and light text, readable without dazzling next to a dark picture.
pub trait Tip {
    fn tip(self, text: impl Into<egui::WidgetText>) -> Self;
    fn tip_ui(self, add: impl FnOnce(&mut Ui)) -> Self;
    fn tip_at_pointer(self, text: impl Into<egui::WidgetText>) -> Self;
    fn tip_disabled(self, text: impl Into<egui::WidgetText>) -> Self;
}

const TIP_MARGIN: egui::Margin = egui::Margin::symmetric(10, 6);

impl Tip for Response {
    fn tip(self, text: impl Into<egui::WidgetText>) -> Self {
        let text = text.into();
        if text.is_empty() {
            return self;
        }
        self.tip_ui(|ui| {
            ui.label(text);
        })
    }
    fn tip_ui(self, add: impl FnOnce(&mut Ui)) -> Self {
        show_tip(egui::Tooltip::for_enabled(&self), TIP_MARGIN, 380.0, add);
        self
    }
    fn tip_at_pointer(self, text: impl Into<egui::WidgetText>) -> Self {
        show_tip(egui::Tooltip::for_enabled(&self).at_pointer().gap(12.0), TIP_MARGIN, 380.0, |ui| {
            ui.label(text);
        });
        self
    }
    fn tip_disabled(self, text: impl Into<egui::WidgetText>) -> Self {
        show_tip(egui::Tooltip::for_disabled(&self), TIP_MARGIN, 380.0, |ui| {
            ui.label(text);
        });
        self
    }
}

/// "?" beside a setting: its full explanation on hover, or on a click until the next one.
pub fn help(ui: &mut Ui, text: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    let hot = resp.hovered();
    if hot {
        ui.painter().rect_filled(r, 4.0, Color32::from_gray(0x44));
    }
    icons::draw_sized(ui.painter(), r, "question", 15.0, if hot { Color32::WHITE } else { Color32::from_gray(0xa0) });
    let w = if text.chars().count() > 500 { 470.0 } else { 380.0 };
    let margin = egui::Margin::symmetric(13, 10);
    // egui hides a tooltip as soon as its widget is clicked: the click keeps it open, any other click closes it
    let key = resp.id.with("pinned");
    let mut pinned = ui.data(|d| d.get_temp(key)).unwrap_or(false);
    if resp.clicked() || (pinned && resp.clicked_elsewhere()) {
        pinned = !pinned;
        ui.data_mut(|d| d.insert_temp(key, pinned));
    }
    let mut tip = egui::Tooltip::for_enabled(&resp);
    if pinned {
        tip.popup = tip.popup.open(true);
    }
    show_tip(tip, margin, w, |ui| {
        ui.label(RichText::new(text).line_height(Some(19.5)));
    });
    resp
}

// ------------------------------------------------------------------ controls
/// Text beside a box or a dot; returns the area of the mark (vertically centered) and the click.
fn marked(ui: &mut Ui, text: egui::WidgetText, mark: Vec2) -> (Rect, Response) {
    let has_text = !text.is_empty();
    let room = (ui.available_width() - mark.x - 8.0).max(20.0);
    let g = text.into_galley(ui, None, room, egui::TextStyle::Body);
    let w = mark.x + if has_text { 8.0 + g.size().x } else { 0.0 };
    let (r, resp) = ui.allocate_exact_size(vec2(w, mark.y.max(g.size().y).max(22.0)), Sense::click());
    let m = Rect::from_center_size(pos2(r.left() + mark.x / 2.0, r.center().y), mark);
    if ui.is_rect_visible(r) && has_text {
        let col = if resp.hovered() { Color32::WHITE } else { TX };
        ui.painter().galley(pos2(m.right() + 8.0, r.center().y - g.size().y / 2.0), g, col);
    }
    (m, resp)
}

fn draw_check(ui: &Ui, m: Rect, on: bool, hot: bool) {
    let p = ui.painter();
    if on {
        p.rect_filled(m, 4.0, PRIM);
        icons::draw_sized(p, m, "check-bold", 11.0, PRIM_FG);
    } else {
        let edge = Stroke::new(1.0, if hot { TX } else { TX3 });
        p.rect(m, 4.0, FIELD, edge, StrokeKind::Inside);
    }
}

/// Our widgets, called like egui's own.
pub trait Controls {
    fn check(&mut self, on: &mut bool, text: impl Into<egui::WidgetText>) -> Response;
    fn dot(&mut self, on: bool, text: impl Into<egui::WidgetText>) -> Response;
    fn dot_value<T: PartialEq>(&mut self, cur: &mut T, val: T, text: impl Into<egui::WidgetText>) -> Response;
    /// On / off switch.
    fn toggle(&mut self, on: &mut bool) -> Response;
}

impl Controls for Ui {
    fn check(&mut self, on: &mut bool, text: impl Into<egui::WidgetText>) -> Response {
        let text = text.into();
        let label = text.text().to_string();
        let (m, mut resp) = marked(self, text, vec2(15.0, 15.0));
        if resp.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        let (state, enabled) = (*on, self.is_enabled());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::CheckBox, enabled, state, &label));
        draw_check(self, m, *on, resp.hovered());
        resp
    }
    fn dot(&mut self, on: bool, text: impl Into<egui::WidgetText>) -> Response {
        let text = text.into();
        let label = text.text().to_string();
        let (m, resp) = marked(self, text, vec2(15.0, 15.0));
        let enabled = self.is_enabled();
        resp.widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::RadioButton, enabled, on, &label));
        let (w, col) = if on { (5.0, PRIM) } else { (1.0, if resp.hovered() { TX } else { TX3 }) };
        self.painter().circle_stroke(m.center(), 7.5 - w / 2.0, Stroke::new(w, col));
        resp
    }
    fn dot_value<T: PartialEq>(&mut self, cur: &mut T, val: T, text: impl Into<egui::WidgetText>) -> Response {
        let mut r = self.dot(*cur == val, text);
        if r.clicked() && *cur != val {
            *cur = val;
            r.mark_changed();
        }
        r
    }
    fn toggle(&mut self, on: &mut bool) -> Response {
        let (r, mut resp) = self.allocate_exact_size(vec2(30.0, 16.0), Sense::click());
        if resp.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        let x = if *on { r.right() - 8.0 } else { r.left() + 8.0 };
        let (bg, knob) = if *on { (PRIM, PRIM_FG) } else { (Color32::from_gray(0x44), TX2) };
        self.painter().rect_filled(r, 8.0, bg);
        self.painter().circle_filled(pos2(x, r.center().y), 6.0, knob);
        resp
    }
}

/// Thin track with a round knob, `w` wide. `default`: a small mark at that value. The value itself isn't clamped.
pub fn slider<N: Numeric>(ui: &mut Ui, v: &mut N, range: RangeInclusive<N>, w: f32, default: Option<N>) -> Response {
    let (r, mut resp) = ui.allocate_exact_size(vec2(w, 22.0), Sense::click_and_drag());
    let (lo, hi) = (range.start().to_f64(), range.end().to_f64());
    let (x0, x1) = (r.left() + 6.0, r.right() - 6.0);
    let at = |v: f64| egui::lerp(x0..=x1, ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32);
    if let Some(p) = resp.interact_pointer_pos() {
        let t = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0) as f64;
        let new = N::from_f64(lo + t * (hi - lo));
        if new.to_f64() != v.to_f64() {
            *v = new;
            resp.mark_changed();
        }
    }
    let (p, y) = (ui.painter(), r.center().y);
    p.rect_filled(Rect::from_min_max(pos2(r.left(), y - 1.0), pos2(r.right(), y + 1.0)), 0.0, RAIL);
    if let Some(d) = default {
        p.vline(at(d.to_f64()), y - 5.0..=y + 5.0, Stroke::new(1.0, Color32::from_gray(0x8a)));
    }
    let hot = resp.hovered() || resp.dragged();
    p.circle_filled(pos2(at(v.to_f64()), y), 6.0, if hot { Color32::WHITE } else { TX });
    resp
}

/// Dark, borderless field look for the numbers typed or dragged inside `add`.
pub fn field_style(ui: &mut Ui) {
    let w = &mut ui.visuals_mut().widgets;
    w.inactive.weak_bg_fill = FIELD;
    w.hovered.weak_bg_fill = Color32::from_gray(0x18);
    w.active.weak_bg_fill = Color32::from_gray(0x0c);
}

/// Number field `w` wide: click to type, drag to change.
pub fn num(ui: &mut Ui, w: f32, v: egui::DragValue<'_>) -> Response {
    ui.scope(|ui| {
        field_style(ui);
        ui.spacing_mut().button_padding.x = 6.0;
        ui.spacing_mut().interact_size.x = w;
        ui.add_sized(vec2(w, ui.spacing().interact_size.y), v)
    })
    .inner
}

/// One control holding a value and its unit ("25 fps", "32768 Mo") and, with `list`, the arrow opening its
/// values. `edit` draws the value, without a background, in `w` points.
pub fn unit(
    ui: &mut Ui,
    w: f32,
    unit: &str,
    edit: impl FnOnce(&mut Ui) -> Response,
    list: bool,
) -> (Response, Option<Response>) {
    let g = ui.painter().layout_no_wrap(unit.into(), FontId::proportional(13.0), TX2);
    let tail = g.size().x + 9.0 + if list { 23.0 } else { 0.0 };
    // clicks next to the value (on the unit) count as clicks on the field
    let (r, around) = ui.allocate_exact_size(vec2(w + 11.0 + tail, H), Sense::CLICK);
    ui.painter().rect_filled(r, R, FIELD);
    let inner = Rect::from_min_max(pos2(r.left() + 3.0, r.top()), pos2(r.left() + 8.0 + w, r.bottom()));
    // a child: the row goes on after the whole field, not after its text
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let resp = edit(&mut ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout)));
    let x = inner.right() + 3.0;
    ui.painter().galley(pos2(x, r.center().y - g.size().y / 2.0), g.clone(), TX2);
    let arrow = list.then(|| {
        let a = Rect::from_min_max(pos2(r.right() - 24.0, r.top()), r.max);
        ui.painter().vline(
            a.left(),
            r.center().y - 7.0..=r.center().y + 7.0,
            Stroke::new(1.0, Color32::from_gray(0x44)),
        );
        let resp = ui.interact(a, ui.scope_id().with(("unit_list", r.left() as i32, unit)), Sense::click());
        icons::draw_sized(ui.painter(), a, "caret-down", 11.0, if resp.hovered() { Color32::WHITE } else { TX2 });
        resp
    });
    (resp | around, arrow)
}

/// Text typed in a [`unit`] field.
pub fn unit_text(ui: &mut Ui, text: &mut String) -> Response {
    let w = ui.available_width();
    ui.add(
        egui::TextEdit::singleline(text)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            .align(Align2::RIGHT_CENTER)
            .desired_width(w),
    )
}

/// Number dragged or typed in a [`unit`] field.
pub fn bare(ui: &mut Ui, v: egui::DragValue<'_>) -> Response {
    ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    ui.spacing_mut().button_padding.x = 5.0;
    ui.add_sized(ui.available_size(), v)
}

/// One-line text field, as high as the other controls.
pub fn field(text: &mut String, w: f32) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .desired_width(w)
        .min_size(vec2(w, H))
        .margin(egui::Margin::symmetric(9, 4))
        .align(Align2::LEFT_CENTER)
}

/// Field with a magnifying glass, `w` wide.
pub fn search(ui: &mut Ui, text: &mut String, hint: &str, w: f32) -> Response {
    let mut margin = egui::Margin::symmetric(9, 4);
    margin.left = 30;
    let resp = ui.add(field(text, w).margin(margin).hint_text(hint));
    let r = Rect::from_min_size(resp.rect.min + vec2(9.0, 0.0), vec2(14.0, resp.rect.height()));
    icons::draw_sized(ui.painter(), r, "magnifying-glass", 14.0, TX3);
    resp
}

/// List box with our arrow.
pub fn combo(id: impl egui::AsIdSalt) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(id).icon(|ui, r, v, _| {
        let c = if v.fg_stroke.color == TX { TX2 } else { v.fg_stroke.color };
        icons::draw_sized(ui.painter(), r, "caret-down", 11.0, c);
    })
}

/// Text button with an icon in front (none if empty).
pub fn icon_text(ui: &mut Ui, icon: &str, text: &str) -> Response {
    text_button(ui, icon, text, RAISE, TX, false)
}
/// Main action of a window.
pub fn primary(ui: &mut Ui, icon: &str, text: &str) -> Response {
    text_button(ui, icon, text, PRIM, PRIM_FG, true)
}
/// Secondary action: no background until pointed at.
pub fn ghost(ui: &mut Ui, icon: &str, text: &str) -> Response {
    text_button(ui, icon, text, Color32::TRANSPARENT, TX, false)
}
/// Deletes for good.
pub fn danger(ui: &mut Ui, text: &str) -> Response {
    text_button(ui, "", text, DANGER, Color32::WHITE, true)
}

/// Button as wide as the room left, its text centered.
pub fn wide(ui: &mut Ui, icon: &str, text: &str) -> Response {
    let w = ui.available_width();
    text_button_w(ui, icon, text, RAISE, TX, false, w)
}

fn text_button(ui: &mut Ui, icon: &str, text: &str, bg: Color32, fg: Color32, strong: bool) -> Response {
    text_button_w(ui, icon, text, bg, fg, strong, 0.0)
}

fn text_button_w(ui: &mut Ui, icon: &str, text: &str, bg: Color32, fg: Color32, strong: bool, min: f32) -> Response {
    let font = if strong { bold(13.0) } else { FontId::proportional(13.0) };
    let g = ui.painter().layout_no_wrap(text.into(), font, fg);
    let lead = if icon.is_empty() { 0.0 } else { 22.0 };
    let h = ui.spacing().interact_size.y;
    let w = g.size().x + 22.0 + lead;
    let (r, resp) = ui.allocate_exact_size(vec2(w.max(min), h), Sense::click());
    let x = r.center().x - w / 2.0 + 11.0;
    let label = text.to_string();
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, &label));
    if ui.is_rect_visible(r) {
        let raised = ui.visuals().widgets.inactive.weak_bg_fill;
        let hover = ui.visuals().widgets.hovered.weak_bg_fill;
        let (bg, fg) = match (resp.hovered(), strong) {
            (true, true) => (bg.lerp_to_gamma(Color32::WHITE, 0.25), fg),
            (true, false) => (hover, Color32::WHITE),
            _ => (if bg == RAISE { raised } else { bg }, fg),
        };
        ui.painter().rect_filled(r, R, bg);
        if lead > 0.0 {
            let i = Rect::from_min_size(pos2(x, r.top()), vec2(15.0, r.height()));
            icons::draw_sized(ui.painter(), i, icon, 15.0, fg);
        }
        ui.painter().galley_with_override_text_color(pos2(x + lead, r.center().y - g.size().y / 2.0), g, fg);
    }
    resp
}

// ------------------------------------------------------------------ A and B
pub fn slot_color(which: usize) -> Color32 {
    [A, B][which.min(1)]
}
pub fn slot_name(which: usize) -> &'static str {
    ["A", "B"][which.min(1)]
}

/// Colored square with the letter A or B, dark.
pub fn paint_tag(p: &egui::Painter, r: Rect, which: usize) {
    p.rect_filled(r, 4.0, slot_color(which));
    let h = 2.0 * (r.height() * 0.3).round();
    icons::draw_letter(p, r, slot_name(which), h, Color32::from_gray(0x10));
}
pub fn tag(ui: &mut Ui, which: usize, size: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_tag(ui.painter(), r, which);
    resp
}

/// A / B square that can be lit or not: "applies to", source of the matte, exported slot.
pub fn slot_toggle(ui: &mut Ui, which: usize, on: bool, size: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    if on {
        paint_tag(ui.painter(), r, which);
    } else {
        ui.painter().rect_filled(r, 4.0, if resp.hovered() { HOVER } else { RAISE });
        let fg = if resp.hovered() { TX } else { Color32::from_gray(0x8c) };
        icons::draw_letter(ui.painter(), r, slot_name(which), 2.0 * (size * 0.3).round(), fg);
    }
    resp
}

/// Progress bar `w` wide, `f` from 0 to 1.
pub fn progress(ui: &mut Ui, w: f32, f: f32) {
    let (r, _) = ui.allocate_exact_size(vec2(w, 12.0), Sense::hover());
    let bar = Rect::from_center_size(r.center(), vec2(w, 4.0));
    ui.painter().rect_filled(bar, 2.0, Color32::from_gray(0x44));
    let done = Rect::from_min_size(bar.min, vec2(w * f.clamp(0.0, 1.0), 4.0));
    ui.painter().rect_filled(done, 2.0, PRIM);
}

/// Row of choices in a dark strip, the current one light. Returns the clicked one.
pub fn segments(ui: &mut Ui, w: f32, names: &[&str], cur: usize) -> Option<usize> {
    let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    ui.painter().rect_filled(r, R, FIELD);
    let cw = (w - 2.0 - 2.0 * names.len() as f32) / names.len() as f32;
    let mut pick = None;
    for (i, n) in names.iter().enumerate() {
        let c = Rect::from_min_size(pos2(r.left() + 2.0 + i as f32 * (cw + 2.0), r.top() + 2.0), vec2(cw, 22.0));
        let resp = ui.interact(c, ui.scope_id().with(("seg", names[0], i)), Sense::click());
        let (bg, fg) = match (i == cur, resp.hovered()) {
            (true, _) => (ON, ON_FG),
            (_, true) => (HOVER, Color32::WHITE),
            _ => (Color32::TRANSPARENT, TX2),
        };
        ui.painter().rect_filled(c, 3.0, bg);
        ui.painter().text(c.center(), Align2::CENTER_CENTER, *n, FontId::proportional(13.0), fg);
        if resp.clicked() {
            pick = Some(i);
        }
    }
    pick
}

// ------------------------------------------------------------------ menus
/// Menu row: icon (may be empty), text, shortcut on the right.
pub fn item(ui: &mut Ui, icon: &str, text: &str, keys: &str) -> Response {
    item_on(ui, icon, text, keys, false)
}
/// Menu row with a tick when `on`.
pub fn item_check(ui: &mut Ui, on: bool, text: &str, keys: &str) -> Response {
    item_on(ui, if on { "check-bold" } else { "" }, text, keys, false)
}
/// Menu row, highlighted when it is the current choice (its icon leaves no room for a tick).
pub fn item_on(ui: &mut Ui, icon: &str, text: &str, keys: &str, on: bool) -> Response {
    let font = FontId::proportional(13.0);
    let (g, k) = (
        ui.painter().layout_no_wrap(text.into(), font.clone(), TX),
        ui.painter().layout_no_wrap(keys.into(), font, TX3),
    );
    let need = 46.0 + g.size().x + if keys.is_empty() { 0.0 } else { 24.0 + k.size().x };
    ui.data_mut(|d| {
        if let Some(menu) = d.get_temp::<egui::Id>(menu_key()) {
            let widest = d.get_temp_mut_or(menu, need);
            *widest = widest.max(need);
        }
    });
    let (r, resp) = ui.allocate_exact_size(vec2(need.max(ui.available_width()), 29.0), Sense::click());
    let (label, enabled) = (text.to_string(), ui.is_enabled());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::MenuItem, enabled, &label));
    if ui.is_rect_visible(r) {
        let hot = resp.hovered();
        if hot || on {
            ui.painter().rect_filled(r, R, if hot { SEL } else { RAISE });
        }
        if !icon.is_empty() {
            let i = Rect::from_min_size(pos2(r.left() + 10.0, r.top()), vec2(16.0, r.height()));
            let size = if icon == "check-bold" { 13.0 } else { 16.0 };
            icons::draw_sized(ui.painter(), i, icon, size, if hot || on { TX } else { TX2 });
        }
        let y = r.center().y;
        ui.painter().galley(pos2(r.left() + 36.0, y - g.size().y / 2.0), g, TX);
        let kx = r.right() - 10.0 - k.size().x;
        ui.painter().galley(pos2(kx, y - k.size().y / 2.0), k, TX3);
    }
    resp
}

/// Small grey heading in a menu, with an A / B tag for the entries about one slot.
pub fn heading(ui: &mut Ui, slot: Option<usize>, text: &str) {
    let g = ui.painter().layout_no_wrap(text.into(), FontId::proportional(12.0), TX3);
    let lead = if slot.is_some() { 21.0 } else { 0.0 };
    let w = (g.size().x + 20.0 + lead).max(ui.available_width());
    let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    if let Some(s) = slot {
        let t = Rect::from_center_size(pos2(r.left() + 17.0, r.center().y), vec2(14.0, 14.0));
        paint_tag(ui.painter(), t, s);
    }
    ui.painter().galley(pos2(r.left() + 10.0 + lead, r.center().y - g.size().y / 2.0), g, TX3);
}

/// Line between two groups of a menu.
pub fn menu_line(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 11.0), Sense::hover());
    ui.painter().hline(r.left() + 8.0..=r.right() - 8.0, r.center().y, Stroke::new(1.0, WIN_LINE));
}

/// Where the widest row of the menu being drawn is noted.
fn menu_key() -> egui::Id {
    egui::Id::unique("theme_menu")
}

/// Start of a menu: `w` wide, or as wide as its longest row (known from the previous frame); rows touch each other.
pub fn menu(ui: &mut Ui, w: f32) {
    let id = ui.scope_id().with("menu_width");
    let need = ui.data_mut(|d| {
        d.insert_temp(menu_key(), id);
        d.get_temp::<f32>(id).unwrap_or(0.0)
    });
    ui.set_width(w.max(need));
    ui.spacing_mut().item_spacing.y = 0.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The interface never tints what surrounds the picture.
    #[test]
    fn greys_are_neutral() {
        let greys = [
            BG, PANEL, WIN, WIN_LINE, FIELD, RAISE, HOVER, SEL, LINE, ROW_LINE, CARD, TX, TX2, TX3, ON, PRIM, RAIL,
            RANGE,
        ];
        for c in greys {
            assert!(c.r() == c.g() && c.g() == c.b(), "{c:?}");
        }
        let ctx = egui::Context::default();
        setup(&ctx);
        let s = ctx.style_of(egui::Theme::Dark);
        let v = &s.visuals;
        let w = &v.widgets;
        let mut used = vec![v.panel_fill, v.window_fill, v.extreme_bg_color, v.selection.bg_fill, v.hyperlink_color];
        for x in [&w.noninteractive, &w.inactive, &w.hovered, &w.active, &w.open] {
            used.extend([x.bg_fill, x.weak_bg_fill, x.fg_stroke.color, x.bg_stroke.color]);
        }
        for c in used {
            assert!(c.r() == c.g() && c.g() == c.b(), "{c:?}");
        }
    }
}
