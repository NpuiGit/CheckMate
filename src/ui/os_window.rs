//! Floating windows (Settings, Export, Scopes, dialogs…) as real system windows.
//!
//! An `egui::Window` is drawn inside the main window: it can't leave it, stops at its edges and
//! is moved by CheckMate at each repaint (one or two frames behind the mouse). These windows are
//! egui viewports instead: separate system windows, moved and resized by the system, that can go
//! on another screen. The system title bar is hidden and replaced by the CheckMate one (same look
//! as the in-app windows); dragging it hands the move over to the system.
//!
//! Where egui can't open system windows (`ctx.embed_viewports()`, or `CHECKMATE_INNER_WINDOWS`
//! set), the window falls back to an `egui::Window` inside the main window, as before.

use super::theme::{self, Tip as _};
use crate::icons;
use egui::{pos2, vec2, Color32, CursorIcon, Pos2, Rect, Sense, Vec2, ViewportCommand, ViewportId};

/// Height of the CheckMate title bar.
const TITLE_H: f32 = 42.0;
/// Margin around the content.
pub const MARGIN: f32 = 16.0;
/// Width of the resize band along the window edges.
const GRIP: f32 = 6.0;

/// What a window's closure draws: the widgets of its title bar (from the right, before the cross) or its content.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Head,
    Body,
}

pub struct OsWindow<'a> {
    /// stable key: viewport id, remembered position
    key: &'static str,
    title: &'a str,
    /// icon in front of the title (none if empty)
    icon: &'a str,
    size: Vec2,
    min_size: Vec2,
    margin: f32,
    /// height follows the content, not resizable (dialogs); `size.y` is only the first guess
    auto_height: bool,
    /// opens centered on the main window each time, not where it was left (dialogs)
    centered: bool,
    /// drawn inside the main window, the middle of its bottom edge on this point; again each time the number changes
    over: Option<(Pos2, u64)>,
}

impl<'a> OsWindow<'a> {
    pub fn new(key: &'static str, title: &'a str, size: Vec2, min_size: Vec2) -> Self {
        Self { key, title, icon: "", size, min_size, margin: MARGIN, auto_height: false, centered: false, over: None }
    }

    /// Dialog: width `width`, height of its content, centered on the main window, not resizable.
    pub fn dialog(key: &'static str, title: &'a str, width: f32) -> Self {
        Self {
            key,
            title,
            icon: "",
            size: vec2(width, 140.0),
            min_size: vec2(width.min(200.0), 60.0),
            margin: MARGIN,
            auto_height: true,
            centered: true,
            over: None,
        }
    }

    /// Height follows the content (not resizable), opened where it was left like the other windows.
    pub fn fit(mut self) -> Self {
        self.auto_height = true;
        self
    }

    /// Comes out from under a point of the main window, `at.0`, and stops just over it, each time the number `at.1`
    /// changes; stays where the user moves it in between. Drawn inside the main window: the system animates the opening
    /// of its own windows in its own way.
    pub fn over(mut self, at: Option<(Pos2, u64)>) -> Self {
        self.over = at;
        self
    }

    pub fn icon(mut self, icon: &'a str) -> Self {
        self.icon = icon;
        self
    }

    /// Margin around the content (0: the content reaches the edges).
    pub fn margin(mut self, margin: f32) -> Self {
        self.margin = margin;
        self
    }

    /// Shows the window for this frame; returns false once the user closed it.
    /// To call every frame while the window is open (not calling it closes it).
    pub fn show(self, ctx: &egui::Context, add: impl FnOnce(&mut egui::Ui)) -> bool {
        let mut add = Some(add);
        self.show_parts(ctx, |ui, part| {
            if part == Part::Body {
                if let Some(add) = add.take() {
                    add(ui)
                }
            }
        })
    }

    /// Same, for a window with widgets in its title bar: `add` is called once for each [`Part`].
    pub fn show_parts(self, ctx: &egui::Context, mut add: impl FnMut(&mut egui::Ui, Part)) -> bool {
        if ctx.embed_viewports() || self.over.is_some() {
            return self.show_inside(ctx, add);
        }
        let vid = ViewportId::from_hash_of(self.key);
        let pos = self.position(ctx);
        let builder = egui::ViewportBuilder::default()
            .with_title(self.title)
            .with_decorations(false)
            .with_resizable(!self.auto_height)
            .with_taskbar(false)
            .with_inner_size(self.size)
            .with_min_inner_size(self.min_size)
            .with_position(pos);
        let key = self.key;
        let open = ctx.show_viewport_immediate(vid, builder, |ui, _class| {
            let open = viewport_ui(ui, &self, &mut add);
            // where the user left it: reopened there during the session
            if let Some(r) = ui.input(|i| i.viewport().outer_rect) {
                ui.data_mut(|d| d.insert_temp(egui::Id::unique(("os_window_pos", key)), r.min));
            }
            open
        });
        #[cfg(windows)]
        if open {
            owner::attach(self.title);
        }
        open
    }

    /// Position given to the system window. It must not change while the window is open: egui would send
    /// it to the system at each frame and fight the move done by the system (window shaking and moving
    /// by jumps). So it is fixed at each opening: centered on the main window the first time, then where
    /// the window was left. "Open" = shown at the previous pass of the main window.
    fn position(&self, ctx: &egui::Context) -> Pos2 {
        let open_id = egui::Id::unique(("os_window_open", self.key));
        let pass = ctx.cumulative_pass_nr();
        if let Some((p, last)) = ctx.data(|d| d.get_temp::<(Pos2, u64)>(open_id)) {
            if pass <= last + 1 {
                ctx.data_mut(|d| d.insert_temp(open_id, (p, pass)));
                return p;
            }
        }
        let left = if self.centered {
            None
        } else {
            ctx.data(|d| d.get_temp::<Pos2>(egui::Id::unique(("os_window_pos", self.key))))
        };
        let p = left.unwrap_or_else(|| {
            let main = ctx.input(|i| i.viewport().outer_rect).unwrap_or(Rect::from_min_size(Pos2::ZERO, self.size));
            let p = main.center() - self.size / 2.0;
            pos2(p.x.max(main.left()), p.y.max(main.top()))
        });
        ctx.data_mut(|d| d.insert_temp(open_id, (p, pass)));
        p
    }

    /// `egui::Window` inside the main window, with the same title bar: for [`OsWindow::over`], or as a fallback.
    fn show_inside(self, ctx: &egui::Context, mut add: impl FnMut(&mut egui::Ui, Part)) -> bool {
        let screen = ctx.content_rect();
        let size = vec2(self.size.x.min(screen.width() - 40.0), self.size.y.min(screen.height() - 40.0));
        let style = ctx.global_style();
        let mut open = true;
        let mut win = egui::Window::new(self.title);
        let mut hidden_under = None;
        if let Some((at, n)) = self.over {
            let half = size.x / 2.0;
            let x = at.x.min(screen.right() - half).max(screen.left() + half);
            let at = pos2(x.round(), at.y.round());
            win = win.pivot(egui::Align2::CENTER_BOTTOM).fade_in(false);
            if let Some(left) = rise(ctx, self.key, n) {
                let h = ctx.data(|d| d.get_temp::<f32>(height_id(self.key))).unwrap_or(size.y);
                win = win.current_pos(at + vec2(0.0, (left * h).round())).constrain(left == 0.0);
                hidden_under = (left > 0.0).then_some(at.y);
            }
        }
        let shown = win
            .id(egui::Id::unique(("os_window_inside", self.key)))
            .title_bar(false)
            .frame(egui::Frame::window(&style).inner_margin(0.0))
            .collapsible(false)
            .resizable(!self.auto_height)
            .default_size(size)
            .default_pos(screen.center() - size / 2.0)
            .min_size(self.min_size)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if self.auto_height {
                    ui.set_width(self.size.x);
                }
                let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), TITLE_H), Sense::hover());
                open = self.title_bar(ui, bar, &mut add);
                self.body(ui, &mut add);
            });
        if let Some(shown) = shown {
            let r = shown.response;
            ctx.data_mut(|d| d.insert_temp(height_id(self.key), r.rect.height()));
            if let Some(y) = hidden_under {
                cut_below(ctx, r.layer_id, y);
            }
        }
        open
    }

    /// Title bar in `bar`: icon, title, the window's own widgets, cross. False: the cross was clicked.
    fn title_bar(&self, ui: &mut egui::Ui, bar: Rect, add: &mut impl FnMut(&mut egui::Ui, Part)) -> bool {
        let mut x = bar.left() + MARGIN;
        if !self.icon.is_empty() {
            let r = Rect::from_min_size(pos2(x, bar.top()), vec2(18.0, bar.height()));
            icons::draw_sized(ui.painter(), r, self.icon, 18.0, theme::TX2);
            x += 26.0;
        }
        let g = ui.painter().layout_no_wrap(self.title.into(), super::bold(14.0), theme::TX);
        x += g.size().x + 12.0;
        ui.painter().galley(pos2(x - 12.0 - g.size().x, bar.center().y - g.size().y / 2.0), g, theme::TX);
        let right =
            Rect::from_min_max(pos2(x.min(bar.right() - 40.0), bar.top()), pos2(bar.right() - 8.0, bar.bottom()));
        let b = egui::UiBuilder::new().id_salt("os_window_head").max_rect(right);
        let b = b.layout(egui::Layout::right_to_left(egui::Align::Center));
        ui.scope_builder(b, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let closed = close_button(ui).clicked();
            add(ui, Part::Head);
            !closed
        })
        .inner
    }

    /// Content, inside its margin; returns its height.
    fn body(&self, ui: &mut egui::Ui, add: &mut impl FnMut(&mut egui::Ui, Part)) -> f32 {
        let m = self.margin;
        egui::Frame::NONE
            .inner_margin(egui::Margin { top: m.min(4.0) as i8, ..egui::Margin::same(m as i8) })
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = ui.ctx().global_style().spacing.item_spacing.y;
                if self.auto_height {
                    return add(ui, Part::Body);
                }
                // fills the window it is given, never enlarges it
                let r = ui.max_rect();
                add(&mut ui.new_child(egui::UiBuilder::new().max_rect(r)), Part::Body);
                ui.expand_to_include_rect(r);
            })
            .response
            .rect
            .height()
    }
}

/// Seconds a window takes to come out ([`OsWindow::over`]).
const RISE: f64 = 0.18;

fn height_id(key: &str) -> egui::Id {
    egui::Id::unique(("os_window_height", key))
}
/// Part of the way still to go for the window `key`, opened for the `n`th time: 1 to 0, slowing down. None once it has
/// arrived.
fn rise(ctx: &egui::Context, key: &str, n: u64) -> Option<f32> {
    let id = egui::Id::unique(("os_window_rise", key));
    let now = ctx.input(|i| i.time);
    let (start, arrived) = match ctx.data(|d| d.get_temp::<(u64, f64, bool)>(id)) {
        Some((m, start, arrived)) if m == n => (start, arrived),
        _ => (now, false),
    };
    if arrived {
        return None;
    }
    let left = (1.0 - (now - start) / RISE).clamp(0.0, 1.0) as f32;
    ctx.data_mut(|d| d.insert_temp(id, (n, start, left == 0.0)));
    if left > 0.0 {
        ctx.request_repaint();
    }
    Some(left.powi(3))
}
/// Hides what a window has below `y`.
fn cut_below(ctx: &egui::Context, layer: egui::LayerId, y: f32) {
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        for i in 0..list.next_idx().0 {
            list.mutate_shape(egui::layers::ShapeIdx(i), |s| s.clip_rect.max.y = s.clip_rect.max.y.min(y));
        }
    });
}

/// Contents of the system window: CheckMate title bar, content, border, resize bands.
fn viewport_ui(ui: &mut egui::Ui, win: &OsWindow<'_>, add: &mut impl FnMut(&mut egui::Ui, Part)) -> bool {
    let auto = win.auto_height;
    let ctx = ui.ctx().clone();
    let mut open = !ui.input(|i| i.viewport().close_requested());
    let style = ctx.global_style();
    let full = ctx.content_rect();
    ui.painter().rect_filled(full, 0.0, style.visuals.window_fill);
    let bar = Rect::from_min_size(full.min, vec2(full.width(), TITLE_H));
    // whole bar: drag = system move (no lag, can leave the main window)
    let drag = ui.interact(bar, egui::Id::unique("os_window_drag"), Sense::click_and_drag());
    if drag.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    open &= win.title_bar(ui, bar, add);
    let inner = Rect::from_min_max(pos2(full.left(), bar.bottom()), full.max);
    let height = ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| win.body(ui, add)).inner;
    if auto {
        let want = (TITLE_H + height).ceil();
        if (want - full.height()).abs() > 1.0 {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(full.width(), want)));
            ctx.request_repaint();
        }
    }

    // thin border: the system one is hidden with the title bar
    ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("os_window_border"))).rect_stroke(
        full.shrink(0.5),
        0.0,
        style.visuals.window_stroke,
        egui::StrokeKind::Inside,
    );
    if !auto {
        resize_bands(ui, full);
    }
    if !open {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
    open
}

/// Close cross.
fn close_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let resp = resp.tip(crate::i18n::tr("Fermer"));
    if resp.hovered() {
        ui.painter().rect_filled(rect, theme::R, Color32::from_rgb(196, 43, 28));
    }
    icons::draw_sized(ui.painter(), rect, "x", 14.0, if resp.hovered() { Color32::WHITE } else { theme::TX2 });
    resp
}

/// Buttons at the bottom of a window, in one row. Call it last.
pub fn footer(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(28.0 - ui.spacing().item_spacing.y);
    ui.horizontal(add);
    // the margin under the content is wider than the one under the buttons
    ui.add_space(-4.0 - ui.spacing().item_spacing.y);
}

/// Small dialog drawn inside the window `ctx` belongs to (settings), centered, with the same title bar. False once
/// closed with the cross.
pub fn inner_dialog(ctx: &egui::Context, key: &str, title: &str, width: f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let mut open = true;
    let mut body = Some(add);
    egui::Window::new(title)
        .id(egui::Id::unique(("inner_dialog", key)))
        .title_bar(false)
        .frame(egui::Frame::window(&ctx.global_style()).inner_margin(0.0))
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            let win = OsWindow::dialog("inner_dialog", title, width);
            ui.set_width(width);
            let gap = ui.spacing().item_spacing.y;
            ui.spacing_mut().item_spacing.y = 0.0;
            let (bar, _) = ui.allocate_exact_size(vec2(width, TITLE_H), Sense::hover());
            let mut parts = |ui: &mut egui::Ui, part: Part| {
                if part == Part::Body {
                    ui.spacing_mut().item_spacing.y = gap;
                    if let Some(add) = body.take() {
                        add(ui)
                    }
                }
            };
            open = win.title_bar(ui, bar, &mut parts);
            win.body(ui, &mut parts);
        });
    open
}

/// Edges and corners: drag = system resize.
fn resize_bands(ui: &mut egui::Ui, full: Rect) {
    use egui::ResizeDirection as D;
    let (l, r, t, b) = (full.left(), full.right(), full.top(), full.bottom());
    let c = GRIP * 2.0;
    let bands = [
        (Rect::from_min_max(pos2(l, t), pos2(l + c, t + c)), D::NorthWest, CursorIcon::ResizeNorthWest),
        (Rect::from_min_max(pos2(r - c, t), pos2(r, t + c)), D::NorthEast, CursorIcon::ResizeNorthEast),
        (Rect::from_min_max(pos2(l, b - c), pos2(l + c, b)), D::SouthWest, CursorIcon::ResizeSouthWest),
        (Rect::from_min_max(pos2(r - c, b - c), pos2(r, b)), D::SouthEast, CursorIcon::ResizeSouthEast),
        (Rect::from_min_max(pos2(l + c, t), pos2(r - c, t + GRIP)), D::North, CursorIcon::ResizeNorth),
        (Rect::from_min_max(pos2(l + c, b - GRIP), pos2(r - c, b)), D::South, CursorIcon::ResizeSouth),
        (Rect::from_min_max(pos2(l, t + c), pos2(l + GRIP, b - c)), D::West, CursorIcon::ResizeWest),
        (Rect::from_min_max(pos2(r - GRIP, t + c), pos2(r, b - c)), D::East, CursorIcon::ResizeEast),
    ];
    for (i, (rect, dir, icon)) in bands.into_iter().enumerate() {
        let resp = ui.interact(rect, egui::Id::unique(("os_window_resize", i)), Sense::drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(icon);
        }
        if resp.drag_started_by(egui::PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}

/// Windows: the window is owned by the main one, like a dialog box: always above it,
/// minimized and restored with it, not in the taskbar.
#[cfg(windows)]
mod owner {
    use std::sync::atomic::{AtomicIsize, Ordering};
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, GetWindowLongPtrW, GetWindowTextW, SetWindowLongPtrW, GWLP_HWNDPARENT,
    };

    static MAIN: AtomicIsize = AtomicIsize::new(0);

    pub fn set_main(hwnd: isize) {
        MAIN.store(hwnd, Ordering::Relaxed);
    }

    /// Gives the window titled `title` (in this thread) the main window as owner, if not done yet.
    /// A few windows to go through: cheap enough for every frame.
    pub fn attach(title: &str) {
        let main = MAIN.load(Ordering::Relaxed);
        if main == 0 {
            return;
        }
        struct Search {
            title: Vec<u16>,
            main: isize,
            found: isize,
        }
        unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> i32 {
            // SAFETY: `lp` is the `Search` given to `EnumThreadWindows`, which nothing else uses during the call
            let s = unsafe { &mut *(lp as *mut Search) };
            if hwnd as isize == s.main {
                return 1;
            }
            let mut buf = [0u16; 256];
            // SAFETY: the buffer is given with its size
            let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if n > 0 && buf[..n as usize] == s.title[..] {
                s.found = hwnd as isize;
                return 0;
            }
            1
        }
        let mut s = Search { title: title.encode_utf16().collect(), main, found: 0 };
        // SAFETY: `each` only runs during the call, while `s` is alive
        unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), &mut s as *mut Search as LPARAM) };
        // SAFETY: a window of this thread, found just above
        if s.found != 0 && unsafe { GetWindowLongPtrW(s.found as HWND, GWLP_HWNDPARENT) } != main {
            // SAFETY: same window; its owner is a window of this thread too
            unsafe { SetWindowLongPtrW(s.found as HWND, GWLP_HWNDPARENT, main) };
        }
    }
}

/// Remembers the main window (Windows: owner of the system windows).
pub fn install(cc: &eframe::CreationContext<'_>) {
    if std::env::var_os("CHECKMATE_INNER_WINDOWS").is_some() {
        cc.egui_ctx.set_embed_viewports(true);
        log::info!("floating windows: inside the main window (CHECKMATE_INNER_WINDOWS)");
    }
    #[cfg(windows)]
    {
        use eframe::egui_wgpu::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = cc.window_handle() {
            if let RawWindowHandle::Win32(w) = h.as_raw() {
                owner::set_main(w.hwnd.get());
            }
        }
    }
}
