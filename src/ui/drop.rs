//! Files dropped on the window (drag and drop from Explorer).

use super::*;

/// Mouse position in the window during a file drag and drop.
/// On Windows, the window doesn't receive mouse moves during the drag: read the system cursor.
pub(super) fn drop_pos(ctx: &egui::Context) -> Option<Pos2> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: `pt` is valid for the call to fill
        if unsafe { GetCursorPos(&mut pt) } != 0 {
            if let Some(inner) = ctx.input(|i| i.viewport().inner_rect) {
                let ppp = ctx.pixels_per_point();
                return Some(pos2(pt.x as f32 / ppp, pt.y as f32 / ppp) - inner.min.to_vec2());
            }
        }
    }
    ctx.input(|i| i.pointer.latest_pos())
}

/// Files dropped in Assemble: at the end of the edit.
fn dropped_in_edit(app: &mut App, ui: &egui::Ui, files: Vec<std::path::PathBuf>) {
    if !files.is_empty() {
        return app.defer(crate::app::Deferred::OpenDropped(files));
    }
    if ui.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let ctx = ui.ctx();
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop_hint")));
    p.rect_filled(ctx.content_rect(), 0.0, Color32::from_black_alpha(153));
    let c = app.view.rect.center();
    p.text(c, Align2::CENTER_CENTER, crate::i18n::tr("Ajouter à la fin du montage"), bold(20.0), Color32::WHITE);
    ctx.request_repaint_after(std::time::Duration::from_millis(30));
}

pub(super) fn dropped_files(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    // "B" drop zone: the header's B frame (and the B button), only if A is loaded
    let b_zone = app.layout.b_drop_rect.filter(|_| app.a.is_some());
    // "A" zone: the A frame, to replace A and keep B
    let a_zone = app.layout.a_drop_rect.filter(|_| app.a.is_some());
    let files: Vec<std::path::PathBuf> = ui.input(|i| {
        i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect()
    });
    // images dropped on a note card: reference images of that note
    let card = drop_pos(&ctx)
        .and_then(|p| app.notes.images.card_rects.iter().find(|(_, r)| r.contains(p)).map(|(id, _)| id.clone()));
    if let (false, Some(id)) = (files.is_empty(), card) {
        app.import_note_images(&id, files);
        return;
    }
    // browser panel: bookmarks, A and B stay as they are
    let marks = app.layout.browser_rect.filter(|_| app.projects.active().is_some());
    if !files.is_empty() && marks.zip(drop_pos(&ctx)).is_some_and(|(z, p)| z.contains(p)) {
        app.bookmark_media(files);
        return;
    }
    if app.asm.on {
        return dropped_in_edit(app, ui, files);
    }
    if !files.is_empty() {
        let pos = drop_pos(&ctx);
        let on_b = files.len() == 1 && b_zone.zip(pos).map(|(z, p)| z.contains(p)).unwrap_or(false);
        let on_a = files.len() == 1 && a_zone.zip(pos).map(|(z, p)| z.contains(p)).unwrap_or(false);
        if on_b {
            app.defer(crate::app::Deferred::OpenDroppedB(files[0].clone()));
        } else if on_a {
            app.defer(crate::app::Deferred::OpenDroppedA(files[0].clone()));
        } else {
            app.defer(crate::app::Deferred::OpenDropped(files));
        }
    }
    // hover during the drag: hint of what will happen
    let n = ui.input(|i| i.raw.hovered_files.len());
    let over_card = drop_pos(&ctx).is_some_and(|p| app.notes.images.card_rects.iter().any(|(_, r)| r.contains(p)));
    if n > 0 && over_card {
        // dropping on a note card attaches the images: outline the card instead of the window hint
        if let Some((_, r)) =
            drop_pos(&ctx).and_then(|p| app.notes.images.card_rects.iter().find(|(_, r)| r.contains(p)).cloned())
        {
            let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop_note")));
            p.rect_stroke(r, 4.0, Stroke::new(2.0, theme::AMBER), egui::StrokeKind::Outside);
        }
    } else if n > 0 {
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop_hint")));
        let pos = drop_pos(&ctx);
        let inside = |z: Option<Rect>| z.zip(pos).is_some_and(|(z, p)| z.contains(p));
        let over_marks = inside(marks);
        let over_b = n == 1 && inside(b_zone);
        let over_a = n == 1 && !over_b && inside(a_zone);
        let over_view = !over_marks && !over_b && !over_a;
        let tr = crate::i18n::tr;
        p.rect_filled(ctx.content_rect(), 0.0, Color32::from_black_alpha(153));
        // what each place does, the one under the pointer filled
        let zone = |z: Rect, edge: Color32, fill: Color32, size: f32, title: &str, sub: &str| {
            p.rect(z, theme::PANEL_R, fill, Stroke::new(2.0, edge), egui::StrokeKind::Inside);
            let dy = if sub.is_empty() { 0.0 } else { size * 0.7 };
            p.text(z.center() - vec2(0.0, dy), Align2::CENTER_CENTER, title, bold(size), Color32::WHITE);
            if !sub.is_empty() {
                let at = z.center() + vec2(0.0, size * 0.7);
                p.text(at, Align2::CENTER_CENTER, sub, FontId::proportional(14.0), Color32::from_gray(0xe0));
            }
        };
        const IDLE: Color32 = Color32::from_rgba_premultiplied(9, 9, 9, 235);
        const HOT_A: Color32 = Color32::from_rgb(0x35, 0x60, 0x4a);
        const HOT_B: Color32 = Color32::from_rgb(0x3f, 0x5f, 0x85);
        const HOT_M: Color32 = Color32::from_rgb(0x6b, 0x55, 0x24);
        let has_b = app.b.is_some();
        // dropped on the viewer, a single media takes A and empties B
        let clears_b = over_view && has_b && n == 1;
        if let Some(z) = marks {
            let z = Rect::from_min_size(z.min + vec2(4.0, 74.0), vec2(z.width() - 8.0, 104f32.min(z.height() - 78.0)));
            zone(z, theme::AMBER, if over_marks { HOT_M } else { IDLE }, 16.0, tr("Ajouter aux bookmarks"), "");
        }
        if let Some(z) = a_zone.filter(|_| n == 1) {
            let sub = if over_a && has_b { tr("B reste en place") } else { "" };
            zone(z, theme::A, if over_a { HOT_A } else { IDLE }, 16.0, tr("Remplacer A"), sub);
        }
        if let Some(z) = b_zone.filter(|_| n == 1) {
            if clears_b {
                zone(z, theme::WARN, IDLE, 16.0, tr("B sera retiré"), "");
            } else {
                let sub = if over_b { tr("A reste en place") } else { "" };
                let title = if has_b { tr("Remplacer B") } else { tr("Ouvrir en B") };
                zone(z, theme::B, if over_b { HOT_B } else { IDLE }, 16.0, title, sub);
            }
        }
        let (title, sub) = match (n > 1, clears_b, app.a.is_some()) {
            (true, ..) => (tr("Ouvrir en A et B"), tr("Le 1er média s'ouvre en A, le 2e en B")),
            (_, true, _) => (tr("Ouvrir en A, seul"), tr("Le média remplace A, et B est retiré")),
            (.., true) => (tr("Ouvrir en A"), tr("Le média remplace A")),
            _ => (tr("Ouvrir en A"), tr("Média ou dossier d'images")),
        };
        let fill = if over_view { HOT_A.gamma_multiply(0.5) } else { Color32::from_black_alpha(90) };
        zone(app.view.rect.intersect(ctx.content_rect()), theme::A, fill, 20.0, title, sub);
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
    }
}
