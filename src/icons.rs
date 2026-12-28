//! Interface icons: Phosphor (`assets/phosphor/`, MIT), its play icon mirrored for reverse, plus three of our own drawn on the same 256 grid (zebra, crop
//! mask, TC), and the A / B / R / V letters as outlines, centered by geometry whatever the system font.
//!
//! Each icon is rasterized once per on-screen size (white, tinted when drawn), so it stays sharp at any scaling.

use crate::ui::theme;
use egui::{pos2, vec2, Color32, Painter, Rect, Vec2};
use std::collections::HashMap;
use std::sync::Mutex;

macro_rules! phosphor {
    ($($name:literal),* $(,)?) => {
        /// SVG of a Phosphor icon, with its name as a static key.
        fn phosphor(name: &str) -> Option<(&'static str, &'static str)> {
            match name {
                $($name => Some(($name, include_str!(concat!("../assets/phosphor/", $name, ".svg")))),)*
                _ => None,
            }
        }
        #[cfg(test)]
        const PHOSPHOR: &[&str] = &[$($name),*];
    };
}

phosphor!(
    "align-left",
    "app-window",
    "arrow-counter-clockwise",
    "arrow-down",
    "arrow-line-left",
    "arrow-line-right",
    "arrow-u-up-left",
    "arrow-u-up-right",
    "arrow-up",
    "arrow-up-right",
    "arrows-clockwise",
    "arrow-fat-lines-right",
    "arrows-horizontal",
    "arrows-left-right",
    "arrows-out-line-horizontal",
    "bezier-curve",
    "bounding-box",
    "caret-down",
    "caret-down-fill",
    "caret-left",
    "caret-right",
    "caret-right-fill",
    "chart-bar",
    "check-bold",
    "check-circle-fill",
    "circle",
    "columns",
    "copy",
    "copy-simple",
    "corners-in",
    "corners-out",
    "crosshair-simple",
    "cursor",
    "database",
    "dots-three-bold",
    "download-simple",
    "eraser",
    "export",
    "eye",
    "eye-slash",
    "eyedropper",
    "file",
    "file-pdf",
    "film-strip",
    "folder",
    "folder-open",
    "funnel",
    "gauge",
    "gear",
    "git-branch",
    "hand",
    "image",
    "info",
    "intersect",
    "keyboard",
    "list-bullets",
    "lock-simple",
    "magic-wand",
    "magnet-straight",
    "magnifying-glass",
    "magnifying-glass-minus",
    "magnifying-glass-plus",
    "minus",
    "note-pencil",
    "paperclip",
    "pause-fill",
    "pencil-simple",
    "play-fill",
    "plus",
    "question",
    "rectangle",
    "repeat",
    "shapes",
    "skip-back",
    "skip-forward",
    "sliders-horizontal",
    "speaker-high",
    "speaker-slash",
    "split-horizontal",
    "square-half",
    "square-split-horizontal",
    "stack",
    "star",
    "star-fill",
    "subtract-square",
    "text-t",
    "trash",
    "warning",
    "warning-fill",
    "waveform",
    "x",
);

/// Icons without a Phosphor equivalent: outlines stroked at the pack's thickness, round ends.
const ZEBRA: &str = "M48 40H208a8 8 0 0 1 8 8V208a8 8 0 0 1-8 8H48a8 8 0 0 1-8-8V48a8 8 0 0 1 8-8ZM40 128 128 40M40 200 200 40M56 216 216 56M128 216l88-88";
const CROP_MASK: &str =
    "M40 56H216a8 8 0 0 1 8 8V192a8 8 0 0 1-8 8H40a8 8 0 0 1-8-8V64a8 8 0 0 1 8-8ZM88 56V200M168 56V200";
/// Sides of the crop mask icon, darkened.
const CROP_SIDES: &str = "M32 56H88V200H32ZM168 56H224V200H168Z";
const TC: &str = "M28 80H116M72 80V176M222 97A48 48 0 1 0 222 159";
/// Phosphor's `play-fill`, mirrored.
const PLAY_REVERSE: &str = "play-reverse";
/// Stroke of the pack's regular weight, on the 256 grid.
const STROKE: f32 = 16.0;

/// Capital letters (Inter Bold, OFL): left and right edges, then the outline, y up, 1490 units tall.
fn letter(c: char) -> Option<(f32, f32, &'static str)> {
    Some(match c {
        'A' => (49.0, 1480.0, "M49 0H386L497 346H1026L1141 0H1480L958 1490H558ZM573 585 616 719C661 869 705 1046 755 1251C807 1048 854 872 902 719L947 585Z"),
        'B' => (135.0, 1276.0, "M135 0H764C1100 0 1276 175 1276 411C1276 632 1118 764 950 772V787C1103 821 1218 930 1218 1107C1218 1330 1053 1490 726 1490H135ZM440 251V655H712C865 655 962 565 962 440C962 327 883 251 704 251ZM440 864V1241H687C830 1241 909 1167 909 1058C909 938 812 864 681 864Z"),
        _ => return None,
    })
}
const LETTER_H: f32 = 1490.0;

/// Phosphor name of an icon known by its function in the application.
fn alias(kind: &str) -> &str {
    match kind {
        "free" => "pencil-simple",
        "text" => "text-t",
        "ellipse" => "circle",
        "rect" => "rectangle",
        "arrow" => "arrow-up-right",
        "undo" => "arrow-u-up-left",
        "erase" => "eraser",
        "trash_all" => "trash",
        "close_box" => "x",
        "add_image" => "paperclip",
        "reset" => "arrow-counter-clockwise",
        "play" => "play-fill",
        "play_reverse" => "play-reverse",
        "pause" => "pause-fill",
        "stepf" | "next" => "caret-right",
        "stepb" | "prev" => "caret-left",
        "first" => "skip-back",
        "last" => "skip-forward",
        "scenes" => "film-strip",
        "loop_once" => "arrow-line-right",
        "loop" => "repeat",
        "pingpong" => "arrows-left-right",
        "probe" => "eyedropper",
        "scope" => "waveform",
        "outliner" => "shapes",
        "levels" => "chart-bar",
        "curves" => "bezier-curve",
        "grade" => "sliders-horizontal",
        "speaker" => "speaker-high",
        "speaker_off" => "speaker-slash",
        "center" => "crosshair-simple",
        "side" => "columns",
        "wipe" => "square-half",
        "diff" => "subtract-square",
        "overlay" => "intersect",
        "meta" => "list-bullets",
        "copy_full" => "copy-simple",
        "full" => "corners-out",
        "full_exit" => "corners-in",
        k => k,
    }
}

/// Path data of an SVG: every command (absolute or relative) except T, which the pack doesn't use.
fn svg_path(d: &str) -> Option<tiny_skia::Path> {
    let mut pb = tiny_skia::PathBuilder::new();
    let b = d.as_bytes();
    let mut i = 0;
    let skip = |i: &mut usize| {
        while *i < b.len() && (b[*i].is_ascii_whitespace() || b[*i] == b',') {
            *i += 1;
        }
    };
    let num = |i: &mut usize| -> Option<f32> {
        skip(i);
        let s = *i;
        if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
            *i += 1;
        }
        let mut dot = false;
        while *i < b.len() && (b[*i].is_ascii_digit() || (b[*i] == b'.' && !dot)) {
            dot |= b[*i] == b'.';
            *i += 1;
        }
        d[s..*i].parse().ok()
    };
    // arc flags may be written without a separator
    let flag = |i: &mut usize| -> Option<bool> {
        skip(i);
        let f = *b.get(*i)?;
        *i += 1;
        Some(f == b'1')
    };
    let (mut cmd, mut cur, mut start) = (0u8, Vec2::ZERO, Vec2::ZERO);
    // second control point of the previous curve, for S
    let mut ctrl: Option<Vec2> = None;
    loop {
        skip(&mut i);
        let Some(&c) = b.get(i) else { break };
        if c.is_ascii_alphabetic() {
            cmd = c;
            i += 1;
        }
        let o = if cmd.is_ascii_lowercase() { cur } else { Vec2::ZERO };
        let pt = |i: &mut usize| -> Option<Vec2> { Some(o + vec2(num(i)?, num(i)?)) };
        let mut next_ctrl = None;
        match cmd.to_ascii_uppercase() {
            b'M' => {
                cur = pt(&mut i)?;
                start = cur;
                pb.move_to(cur.x, cur.y);
                cmd = if cmd == b'm' { b'l' } else { b'L' };
            }
            b'L' => {
                cur = pt(&mut i)?;
                pb.line_to(cur.x, cur.y);
            }
            b'H' => {
                cur.x = o.x + num(&mut i)?;
                pb.line_to(cur.x, cur.y);
            }
            b'V' => {
                cur.y = o.y + num(&mut i)?;
                pb.line_to(cur.x, cur.y);
            }
            b'C' | b'S' => {
                let c1 =
                    if cmd.eq_ignore_ascii_case(&b'C') { pt(&mut i)? } else { ctrl.map_or(cur, |c| 2.0 * cur - c) };
                let (c2, p) = (pt(&mut i)?, pt(&mut i)?);
                pb.cubic_to(c1.x, c1.y, c2.x, c2.y, p.x, p.y);
                (cur, next_ctrl) = (p, Some(c2));
            }
            b'Q' => {
                let (c, p) = (pt(&mut i)?, pt(&mut i)?);
                pb.quad_to(c.x, c.y, p.x, p.y);
                cur = p;
            }
            b'A' => {
                let r = vec2(num(&mut i)?, num(&mut i)?);
                let _angle = num(&mut i)?;
                let (large, sweep) = (flag(&mut i)?, flag(&mut i)?);
                let p = pt(&mut i)?;
                arc(&mut pb, cur, p, r, large, sweep);
                cur = p;
            }
            b'Z' => {
                pb.close();
                cur = start;
            }
            _ => return None,
        }
        ctrl = next_ctrl;
    }
    pb.finish()
}

/// Elliptic arc from `a` to `b` (axes along x and y), as cubic curves of a quarter turn at most.
fn arc(pb: &mut tiny_skia::PathBuilder, a: Vec2, b: Vec2, r: Vec2, large: bool, sweep: bool) {
    // in the space where the ellipse is a unit circle
    let (p, q) = (a / r, b / r);
    let half = (q - p) / 2.0;
    let d2 = half.length_sq();
    if d2 == 0.0 {
        return;
    }
    // radii too small for the two points: scaled up, as the SVG specification asks
    let k = d2.max(1.0).sqrt();
    let h = ((k * k - d2) / d2).max(0.0).sqrt() * if large == sweep { -1.0 } else { 1.0 };
    let c = p + half + vec2(-half.y, half.x) * h;
    let ang = |v: Vec2| v.y.atan2(v.x);
    let (t0, mut dt) = (ang(p - c), ang(q - c) - ang(p - c));
    let turn = std::f32::consts::TAU;
    if sweep && dt < 0.0 {
        dt += turn;
    } else if !sweep && dt > 0.0 {
        dt -= turn;
    }
    let n = (dt.abs() / (turn / 4.0) - 1e-3).ceil().max(1.0);
    let step = dt / n;
    let t = 4.0 / 3.0 * (step / 4.0).tan();
    for i in 0..n as usize {
        let (s0, c0) = (t0 + step * i as f32).sin_cos();
        let (s1, c1) = (t0 + step * (i + 1) as f32).sin_cos();
        let at = |x: f32, y: f32| (c + k * vec2(x, y)) * r;
        let (u, v) = (at(c0 - t * s0, s0 + t * c0), at(c1 + t * s1, s1 - t * c1));
        let e = if i + 1 == n as usize { b } else { at(c1, s1) };
        pb.cubic_to(u.x, u.y, v.x, v.y, e.x, e.y);
    }
}

/// White drawing of an icon or a letter, `w` × `h` physical pixels.
fn raster(name: &str, w: u32, h: u32) -> Option<egui::ColorImage> {
    let mut pm = tiny_skia::Pixmap::new(w, h)?;
    let mut paint = tiny_skia::Paint { anti_alias: true, ..Default::default() };
    paint.set_color(tiny_skia::Color::WHITE);
    let fill = tiny_skia::FillRule::Winding;
    let k = w as f32 / 256.0;
    let grid = tiny_skia::Transform::from_scale(k, k);
    let own = match name {
        "zebra" => Some(ZEBRA),
        "crop_mask" => Some(CROP_MASK),
        "tc" => Some(TC),
        _ => None,
    };
    if let Some(d) = own {
        let stroke = tiny_skia::Stroke {
            width: STROKE,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            ..Default::default()
        };
        pm.stroke_path(&svg_path(d)?, &paint, &stroke, grid, None);
        if name == "crop_mask" {
            paint.set_color(tiny_skia::Color::from_rgba(1.0, 1.0, 1.0, 0.22)?);
            pm.fill_path(&svg_path(CROP_SIDES)?, &paint, fill, grid, None);
        }
    } else if let Some((x0, x1, d)) = name.chars().next().filter(|_| name.len() == 1).and_then(letter) {
        let (sx, sy) = (w as f32 / (x1 - x0), h as f32 / LETTER_H);
        let tr = tiny_skia::Transform::from_row(sx, 0.0, 0.0, -sy, -x0 * sx, h as f32);
        pm.fill_path(&svg_path(d)?, &paint, fill, tr, None);
    } else {
        let mirrored = name == PLAY_REVERSE;
        let grid = if mirrored { tiny_skia::Transform::from_row(-k, 0.0, 0.0, k, w as f32, 0.0) } else { grid };
        let (_, svg) = phosphor(if mirrored { "play-fill" } else { name })?;
        let d = svg.split(" d=\"").nth(1)?.split('"').next()?;
        pm.fill_path(&svg_path(d)?, &paint, fill, grid, None);
    }
    Some(egui::ColorImage::from_rgba_premultiplied([w as usize, h as usize], pm.data()))
}

/// Static key of an icon name (the cache keeps no allocated string).
fn key(name: &str) -> Option<&'static str> {
    ["zebra", "crop_mask", "tc", PLAY_REVERSE, "A", "B"]
        .into_iter()
        .find(|k| *k == name)
        .or_else(|| phosphor(name).map(|p| p.0))
}

type Textures = HashMap<(&'static str, u32, u32), Option<egui::TextureHandle>>;

/// Texture of an icon at this size in physical pixels, kept for the session.
fn texture(ctx: &egui::Context, name: &str, w: u32, h: u32) -> Option<egui::TextureId> {
    static CACHE: Mutex<Option<Textures>> = Mutex::new(None);
    let name = key(name)?;
    let mut c = CACHE.lock().ok()?;
    c.get_or_insert_with(HashMap::new)
        .entry((name, w, h))
        .or_insert_with(|| {
            let img = raster(name, w, h)?;
            Some(ctx.load_texture(format!("{name}_{w}x{h}"), img, egui::TextureOptions::NEAREST))
        })
        .as_ref()
        .map(|t| t.id())
}

/// Draws a texture of `w` × `h` physical pixels centered on `r`, on whole pixels.
fn paint(p: &Painter, r: Rect, name: &str, w: f32, h: f32, fg: Color32) {
    let ppp = p.ctx().pixels_per_point();
    if let Some(tex) = texture(p.ctx(), name, w as u32, h as u32) {
        let min = ((r.center().to_vec2() * ppp - vec2(w, h) / 2.0).round() / ppp).to_pos2();
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        p.image(tex, Rect::from_min_size(min, vec2(w, h) / ppp), uv, fg);
    }
}

/// Draws an icon in the centered square of `r`.
pub fn draw(p: &Painter, r: Rect, kind: &str, fg: Color32) {
    let side = r.width().min(r.height());
    if matches!(kind, "A" | "B") {
        return draw_letter(p, r, kind, side * 0.8, fg);
    }
    let px = (side * p.ctx().pixels_per_point()).round().max(1.0);
    paint(p, r, alias(kind), px, px, fg);
}

/// Draws an icon `size` points wide, centered on `r`.
pub fn draw_sized(p: &Painter, r: Rect, kind: &str, size: f32, fg: Color32) {
    draw(p, Rect::from_center_size(r.center(), Vec2::splat(size)), kind, fg);
}

/// Draws the letter "A" or "B", `height` points tall, exactly centered on `r` (same margins on both sides).
pub fn draw_letter(p: &Painter, r: Rect, l: &str, height: f32, fg: Color32) {
    let Some((x0, x1, _)) = l.chars().next().and_then(letter) else { return };
    let ppp = p.ctx().pixels_per_point();
    // even or odd like the box around it, so that both margins are the same number of pixels
    let fit = |size: f32, around: f32| {
        let (s, a) = (size.round(), (around * ppp).round());
        (if (a - s) % 2.0 == 0.0 { s } else { s + 1.0 }).max(1.0)
    };
    let h = fit(height * ppp, r.height());
    let w = fit((x1 - x0) / LETTER_H * h, r.width());
    paint(p, r, l, w, h, fg);
}

/// Icon button: transparent until pointed at, light when `on`.
pub struct Button<'a> {
    kind: &'a str,
    size: Vec2,
    icon: f32,
    on: bool,
    menu: bool,
    bg: Color32,
    fg: Color32,
    tip: &'a str,
}

impl<'a> Button<'a> {
    pub fn new(kind: &'a str, size: impl Into<Vec2>, icon: f32) -> Self {
        let (size, bg) = (size.into(), Color32::TRANSPARENT);
        Self { kind, size, icon, on: false, menu: false, bg, fg: theme::TX, tip: "" }
    }
    /// Lit: the function is on.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    /// Small triangle at the top right: a menu is available (right-click, long press).
    pub fn menu(mut self, menu: bool) -> Self {
        self.menu = menu;
        self
    }
    pub fn bg(mut self, bg: Color32) -> Self {
        self.bg = bg;
        self
    }
    pub fn fg(mut self, fg: Color32) -> Self {
        self.fg = fg;
        self
    }
    pub fn tip(mut self, tip: &'a str) -> Self {
        self.tip = tip;
        self
    }
    pub fn show(self, ui: &mut egui::Ui) -> egui::Response {
        use theme::Tip as _;
        let (rect, resp) = ui.allocate_exact_size(self.size, egui::Sense::click());
        if ui.is_rect_visible(rect) {
            let hot = resp.hovered();
            let bg = match (self.on, hot) {
                (true, _) => theme::ON,
                (false, true) => theme::HOVER,
                _ => self.bg,
            };
            ui.painter().rect_filled(rect, theme::R, bg);
            let fg = if !ui.is_enabled() {
                theme::OFF
            } else if self.on {
                theme::ON_FG
            } else if hot {
                Color32::WHITE
            } else {
                self.fg
            };
            draw_sized(ui.painter(), rect, self.kind, self.icon, fg);
            if self.menu {
                let (x, y) = (rect.right() - 3.0, rect.top() + 3.0);
                let tri = vec![pos2(x - 4.0, y), pos2(x, y), pos2(x, y + 4.0)];
                ui.painter().add(egui::Shape::convex_polygon(tri, fg.gamma_multiply(0.75), egui::Stroke::NONE));
            }
        }
        if self.tip.is_empty() {
            resp
        } else {
            resp.tip(self.tip)
        }
    }
}

impl egui::Widget for Button<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        self.show(ui)
    }
}

/// Icon button of the usual look, the icon sized from the button's height.
pub fn button(ui: &mut egui::Ui, kind: &str, size: Vec2, selected: bool, tip: &str) -> egui::Response {
    let icon = if size.y >= 32.0 { 20.0 } else { (size.y * 0.66).round() };
    Button::new(kind, size, icon).on(selected).tip(tip).show(ui)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws_inside_its_grid() {
        for name in PHOSPHOR.iter().copied().chain(["zebra", "crop_mask", "tc", PLAY_REVERSE]) {
            let img = raster(name, 64, 64).unwrap_or_else(|| panic!("{name}"));
            let ink = |x: usize, y: usize| img[(x, y)].a() > 0;
            let n = (0..64).flat_map(|y| (0..64).map(move |x| (x, y))).filter(|&(x, y)| ink(x, y)).count();
            assert!(n > 60 && n < 3400, "{name}: {n} pixels");
            assert!((0..64).all(|i| !ink(0, i) && !ink(63, i) && !ink(i, 0) && !ink(i, 63)), "{name} touches the edge");
        }
    }

    #[test]
    fn arcs_follow_the_circle() {
        // half circle of radius 10 through (10, 10), then a three-quarter turn
        let p = svg_path("M0,0a10,10,0,0,1,20,0").unwrap().bounds();
        assert!((p.top() + 10.0).abs() < 0.05 && p.bottom().abs() < 0.05, "{p:?}");
        let p = svg_path("M10 0A10 10 0 1 1 0-10").unwrap().bounds();
        assert!((p.left() + 10.0).abs() < 0.05 && (p.bottom() - 10.0).abs() < 0.05, "{p:?}");
    }

    #[test]
    fn letters_fill_their_box() {
        for l in ["A", "B"] {
            let img = raster(l, 17, 18).unwrap();
            for col in [0, 16] {
                assert!((0..18).any(|y| img[(col, y)].a() > 40), "{l}: column {col} empty");
            }
        }
    }

    /// Every icon the interface asks for by function exists in the pack.
    #[test]
    fn aliases_exist() {
        for k in [
            "free",
            "text",
            "ellipse",
            "rect",
            "arrow",
            "undo",
            "erase",
            "trash_all",
            "close_box",
            "add_image",
            "reset",
            "play",
            "pause",
            "stepf",
            "stepb",
            "first",
            "last",
            "next",
            "prev",
            "scenes",
            "loop_once",
            "loop",
            "pingpong",
            "probe",
            "scope",
            "outliner",
            "levels",
            "curves",
            "grade",
            "speaker",
            "speaker_off",
            "center",
            "side",
            "wipe",
            "diff",
            "overlay",
            "meta",
            "copy_full",
            "full",
            "full_exit",
            "zebra",
            "crop_mask",
            "tc",
            "A",
            "B",
        ] {
            assert!(key(alias(k)).is_some(), "{k}");
        }
    }
}
