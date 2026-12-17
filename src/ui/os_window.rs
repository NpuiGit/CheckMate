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

use super::{show_win, win_title, WIN_TITLE_BG};
use egui::{pos2, vec2, Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Vec2, ViewportCommand, ViewportId};

/// Height of the CheckMate title bar.
const TITLE_H: f32 = 30.0;
/// Width of the resize band along the window edges.
const GRIP: f32 = 6.0;

pub struct OsWindow<'a> {
    /// stable key: viewport id, remembered position
    key: &'static str,
    title: &'a str,
    size: Vec2,
    min_size: Vec2,
    /// content in a vertical scroll area (windows whose content has its own height)
    scroll: bool,
    /// height follows the content, not resizable (dialogs); `size.y` is only the first guess
    auto_height: bool,
    /// opens centered on the main window each time, not where it was left (dialogs)
    centered: bool,
}

impl<'a> OsWindow<'a> {
    pub fn new(key: &'static str, title: &'a str, size: Vec2, min_size: Vec2) -> Self {
        Self { key, title, size, min_size, scroll: false, auto_height: false, centered: false }
    }

    /// Dialog: width `width`, height of its content, centered on the main window, not resizable.
    pub fn dialog(key: &'static str, title: &'a str, width: f32) -> Self {
        Self {
            key,
            title,
            size: vec2(width, 140.0),
            min_size: vec2(width.min(200.0), 60.0),
            scroll: false,
            auto_height: true,
            centered: true,
        }
    }

    /// Height follows the content (not resizable), opened where it was left like the other windows.
    pub fn fit(mut self) -> Self {
        self.auto_height = true;
        self
    }

    #[cfg_attr(not(feature = "online"), allow(dead_code))] // only the dev builds window scrolls
    pub fn scroll(mut self) -> Self {
        self.scroll = true;
        self
    }

    /// Shows the window for this frame; returns false once the user closed it.
    /// To call every frame while the window is open (not calling it closes it).
    pub fn show(self, ctx: &egui::Context, add: impl FnOnce(&mut egui::Ui)) -> bool {
        if ctx.embed_viewports() {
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
        let title = self.title;
        let scroll = self.scroll;
        let auto = self.auto_height;
        let mut add = Some(add);
        let open = ctx.show_viewport_immediate(vid, builder, |ui, _class| {
            let open = viewport_ui(ui, title, scroll, auto, |ui| {
                if let Some(add) = add.take() {
                    add(ui)
                }
            });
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

    /// Fallback: `egui::Window` inside the main window.
    fn show_inside(self, ctx: &egui::Context, add: impl FnOnce(&mut egui::Ui)) -> bool {
        let mut open = true;
        let screen = ctx.content_rect();
        let size = vec2(self.size.x.min(screen.width() - 40.0), self.size.y.min(screen.height() - 40.0));
        let win = egui::Window::new(win_title(self.title))
            .id(egui::Id::unique(("os_window_inside", self.key)))
            .open(&mut open)
            .collapsible(false)
            .resizable(!self.auto_height)
            .default_size(size)
            .default_pos(screen.center() - size / 2.0)
            .min_size(self.min_size);
        let scroll = self.scroll;
        show_win(ctx, win, |ui| {
            if scroll {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, add);
            } else {
                add(ui)
            }
        });
        open
    }
}

/// Contents of the system window: CheckMate title bar, content, border, resize bands.
/// `auto`: the window height follows the content (dialogs).
fn viewport_ui(ui: &mut egui::Ui, title: &str, scroll: bool, auto: bool, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let ctx = ui.ctx().clone();
    let mut open = !ui.input(|i| i.viewport().close_requested());
    let style = ctx.global_style();
    let full = ctx.content_rect();

    egui::Panel::top("os_window_title")
        .exact_size(TITLE_H)
        .resizable(false)
        .frame(egui::Frame::NONE.fill(WIN_TITLE_BG).inner_margin(egui::Margin::symmetric(10, 0)))
        .show(ui, |ui| {
            let bar = ui.max_rect().expand2(vec2(10.0, 0.0));
            // whole bar: drag = system move (no lag, can leave the main window)
            let drag = ui.interact(bar, egui::Id::unique("os_window_drag"), Sense::click_and_drag());
            if drag.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            ui.horizontal_centered(|ui| {
                ui.label(win_title(title));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if close_button(ui).clicked() {
                        open = false;
                    }
                });
            });
        });

    let frame = egui::Frame::NONE.fill(style.visuals.window_fill).inner_margin(style.spacing.window_margin);
    let content = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
        if scroll {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, add);
            0.0
        } else {
            ui.scope(add).response.rect.height()
        }
    });
    if auto {
        let m = style.spacing.window_margin;
        let want = (TITLE_H + content.inner + (m.top + m.bottom) as f32).ceil();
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

/// Close cross, like the in-app windows.
fn close_button(ui: &mut egui::Ui) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
    let resp = resp.on_hover_text(crate::i18n::tr("Fermer"));
    if resp.hovered() {
        ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(196, 43, 28));
    }
    let c = if resp.hovered() { Color32::WHITE } else { Color32::from_gray(200) };
    let r = Rect::from_center_size(rect.center(), vec2(9.0, 9.0));
    let s = Stroke::new(1.5, c);
    ui.painter().line_segment([r.left_top(), r.right_bottom()], s);
    ui.painter().line_segment([r.right_top(), r.left_bottom()], s);
    resp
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
            let s = unsafe { &mut *(lp as *mut Search) };
            if hwnd as isize == s.main {
                return 1;
            }
            let mut buf = [0u16; 256];
            let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            if n > 0 && buf[..n as usize] == s.title[..] {
                s.found = hwnd as isize;
                return 0;
            }
            1
        }
        let mut s = Search { title: title.encode_utf16().collect(), main, found: 0 };
        unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), &mut s as *mut Search as LPARAM) };
        if s.found != 0 && unsafe { GetWindowLongPtrW(s.found as HWND, GWLP_HWNDPARENT) } != main {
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
