//! Dragging a version outside (Explorer).

use super::*;

// ====================================================================== drag outside
/// Label of a version's media: "EXR 1001-1048 (48 images)", "QuickTime name.mov"…
pub(super) fn media_label(s: &Sequence) -> String {
    if s.kind == SeqKind::Movie {
        return format!(
            "{} · {}",
            s.ext_upper(),
            s.movie_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
        );
    }
    crate::tf!("{} {}-{}  ({} images)", "{} {}-{}  ({} images)", s.ext_upper(), s.first(), s.last(), s.frames.len())
}

/// What Explorer gets for a media: the movie file, or a folder named after the version with the sequence.
pub(super) fn drag_payload(v: &Version, s: &Sequence) -> crate::dragout::Payload {
    if s.kind == SeqKind::Movie {
        return crate::dragout::Payload::Files(vec![s.movie_path.clone()]);
    }
    let n_img = v.sequences.iter().filter(|x| x.kind == SeqKind::Images).count();
    let base = if v.name.is_empty() { s.prefix.trim_end_matches(['.', '_', '-']).to_string() } else { v.name.clone() };
    let folder = if n_img > 1 { format!("{base}_{}", s.ext.trim_start_matches('.').to_lowercase()) } else { base };
    let files = s
        .frames
        .iter()
        .map(|(f, p)| {
            (
                p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                p.clone(),
                s.sizes.get(f).copied(),
            )
        })
        .collect();
    crate::dragout::Payload::Folder { folder, files }
}

/// Tracks a version drag: label under the mouse, media choice if there are several,
/// and handoff to the system drag and drop when the mouse leaves the window.
pub(super) fn drag_out(app: &mut App, ctx: &egui::Context) {
    let Some(d) = app.dragout.current.as_mut() else { return };
    let (down, pos, screen, gone) = ctx.input(|i| {
        (i.pointer.primary_down(), i.pointer.latest_pos(), i.content_rect(), i.pointer.hover_pos().is_none())
    });
    let cancel = ctx.input(|i| i.key_pressed(Key::Escape));
    if !down || cancel {
        let d = app.dragout.current.take();
        // Assemble: dropped in the edit
        if let (Some(d), Some(place)) = (d, app.asm.drop_at.take().filter(|_| app.asm.on && !cancel)) {
            app.asm_add(vec![crate::app::Media::Version(Box::new(d.version), None)], place);
        }
        return;
    }
    let Some(pos) = pos else { return };
    // label under the mouse
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drag_out_tag")));
    let txt = if app.asm.on {
        d.version.short()
    } else if d.items.len() > 1 {
        crate::tf!(
            "⇲ {} — {} médias : choix au lâcher",
            "⇲ {} — {} media: pick on release",
            d.version.short(),
            d.items.len()
        )
    } else {
        crate::tf!("⇲ {} — {}", "⇲ {} — {}", d.version.short(), media_label(&d.items[d.sel]))
    };
    let g = p.layout_no_wrap(txt, FontId::proportional(13.0), Color32::WHITE);
    let r = Rect::from_min_size(pos + vec2(14.0, 10.0), g.size() + vec2(12.0, 6.0));
    p.rect_filled(r, 4.0, Color32::from_black_alpha(200));
    p.galley(r.min + vec2(6.0, 3.0), g, Color32::WHITE);
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    // leaving the window: system drag and drop (Explorer)
    if gone || !screen.shrink(2.0).contains(pos) {
        let d = app.dragout.current.take().unwrap();
        // several media: the choice happens after the drop (the mouse is then outside CheckMate)
        let multi = d.items.len() > 1;
        let payload = drag_payload(&d.version, &d.items[d.sel]);
        match crate::dragout::start(payload, multi) {
            Ok(crate::dragout::Outcome::Released(x, y)) => match crate::dragout::target_at(x, y) {
                crate::dragout::Target::Own => log::info!("glisser vers l'extérieur : relâché sur CheckMate"),
                t => {
                    let dest = if let crate::dragout::Target::Folder(p) = t { Some(p) } else { None };
                    log::info!("glisser vers l'extérieur : relâché, choix du média (destination {:?})", dest);
                    app.dragout.choice = Some(crate::app::DragChoice { version: d.version, items: d.items, dest });
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            },
            Ok(o) => log::info!(
                "glisser vers l'extérieur : {}",
                if matches!(o, crate::dragout::Outcome::Dropped) { "déposé" } else { "annulé" }
            ),
            Err(e) => log::warn!("glisser vers l'extérieur : {e}"),
        }
        app.dragout.fake_release = true;
    }
    ctx.request_repaint();
}

/// Media choice after a drag to Explorer (multi-media version), then copy.
pub fn drag_choice(app: &mut App, ctx: &egui::Context) {
    let Some(c) = app.dragout.choice.take() else { return };
    let mut keep = true;
    let mut pick: Option<usize> = None;
    let open = OsWindow::dialog("drag_choice", crate::i18n::tr("Média à copier"), 380.0).show(ctx, |ui| {
        theme::title(ui, c.version.name.clone());
        match &c.dest {
            Some(d) => ui.label(crate::tf!("Vers : {}", "To: {}", d.display())),
            None => ui.colored_label(
                WARN_C,
                crate::i18n::tr("Dossier de dépôt non trouvé : choisissez le dossier après le média."),
            ),
        };
        ui.add_space(6.0);
        for (i, s) in c.items.iter().enumerate() {
            let b = egui::Button::new(media_label(s)).min_size(vec2(ui.available_width(), theme::H));
            if ui.add(b).clicked() {
                pick = Some(i);
            }
        }
        footer(ui, |ui| {
            right(ui, |ui| keep = !theme::icon_text(ui, "", crate::i18n::tr("Annuler")).clicked());
        });
        keep &= !ui.input(|i| i.key_pressed(Key::Escape));
    });
    if !open {
        keep = false;
    }
    if let Some(i) = pick {
        #[cfg_attr(not(windows), allow(clippy::unnecessary_lazy_evaluations))]
        let dest = c.dest.clone().or_else(|| {
            #[cfg(windows)]
            {
                rfd::FileDialog::new().set_title(crate::i18n::tr("Dossier où copier le média")).pick_folder()
            }
            #[cfg(not(windows))]
            {
                None
            }
        });
        if let Some(dest) = dest {
            let payload = drag_payload(&c.version, &c.items[i]);
            let label = media_label(&c.items[i]);
            log::info!("copie de {label} vers {}", dest.display());
            app.toast = Some((
                crate::tf!("Copie de {label} vers {}…", "Copying {label} to {}…", dest.display()),
                std::time::Instant::now(),
            ));
            let ctx2 = ctx.clone();
            let errs = app.dragout.copy_errors.clone();
            crate::dragout::copy_to(payload, dest, move |r| {
                if let Err(e) = r {
                    log::warn!("copie : {e}");
                    errs.lock().push(e);
                }
                ctx2.request_repaint();
            });
        }
        return;
    }
    if keep {
        app.dragout.choice = Some(c);
    }
}
