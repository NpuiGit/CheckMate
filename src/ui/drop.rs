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
        if unsafe { GetCursorPos(&mut pt) } != 0 {
            if let Some(inner) = ctx.input(|i| i.viewport().inner_rect) {
                let ppp = ctx.pixels_per_point();
                return Some(pos2(pt.x as f32 / ppp, pt.y as f32 / ppp) - inner.min.to_vec2());
            }
        }
    }
    ctx.input(|i| i.pointer.latest_pos())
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
            p.rect_stroke(r, 4.0, Stroke::new(2.5, Color32::from_rgb(255, 190, 0)), egui::StrokeKind::Outside);
        }
    } else if n > 0 {
        let r = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop_hint")));
        let pos = drop_pos(&ctx);
        let over_b = n == 1 && b_zone.zip(pos).map(|(z, p)| z.contains(p)).unwrap_or(false);
        let over_a = n == 1 && !over_b && a_zone.zip(pos).map(|(z, p)| z.contains(p)).unwrap_or(false);
        let over_marks = marks.zip(pos).is_some_and(|(z, p)| z.contains(p));
        p.rect_filled(r, 0.0, Color32::from_black_alpha(150));
        if let Some(z) = marks {
            p.rect(
                z.shrink(4.0),
                6.0,
                if over_marks { STAR_C.gamma_multiply(0.25) } else { Color32::from_black_alpha(120) },
                Stroke::new(2.5, STAR_C),
                egui::StrokeKind::Inside,
            );
            p.text(
                z.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Déposer ici → Bookmarks"),
                FontId::proportional(16.0),
                Color32::WHITE,
            );
        }
        if let Some(z) = a_zone.filter(|_| n == 1) {
            p.rect(
                z.expand(3.0),
                6.0,
                if over_a { A_C.gamma_multiply(0.55) } else { Color32::from_black_alpha(120) },
                Stroke::new(2.5, A_C),
                egui::StrokeKind::Outside,
            );
            p.text(
                z.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Déposer ici → A"),
                FontId::proportional(16.0),
                Color32::WHITE,
            );
        }
        if let Some(z) = b_zone.filter(|_| n == 1) {
            // B target visible above the veil
            p.rect(
                z.expand(3.0),
                6.0,
                if over_b { B_C.gamma_multiply(0.55) } else { Color32::from_black_alpha(120) },
                Stroke::new(2.5, B_C),
                egui::StrokeKind::Outside,
            );
            p.text(
                z.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Déposer ici → B"),
                FontId::proportional(16.0),
                Color32::WHITE,
            );
        }
        if !over_b && !over_a && !over_marks {
            p.rect_stroke(
                r.shrink(12.0),
                8.0,
                Stroke::new(3.0, Color32::from_rgb(30, 123, 242)),
                egui::StrokeKind::Inside,
            );
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
        let t = if over_marks {
            crate::i18n::tr("Déposer : ajouté aux bookmarks (A et B restent en place)")
        } else if over_b {
            crate::i18n::tr("Déposer : le média s'ouvre en B (A reste en place)")
        } else if over_a {
            crate::i18n::tr("Déposer : le média remplace A (B reste en place)")
        } else if n > 1 {
            crate::i18n::tr("Déposer : le 1er média s'ouvre en A, le 2e en B")
        } else {
            crate::i18n::tr("Déposer : média ou dossier d'images → A")
        };
        p.text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional(20.0), Color32::WHITE);
    }
}
