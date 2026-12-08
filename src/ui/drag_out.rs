//! Glisser d'une version vers l'extérieur (Explorateur).

use super::*;

// ====================================================================== glisser vers l'extérieur
/// Libellé d'un média de version : « EXR 1001-1048 (48 images) », « QuickTime nom.mov »…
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

/// Ce qu'on donne à l'Explorateur pour un média : le fichier du film, ou un dossier au nom de la version avec la séquence.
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

/// Suivi du glisser d'une version : étiquette sous la souris, choix du média s'il y en a plusieurs,
/// et passage au glisser-déposer du système quand la souris sort de la fenêtre.
pub(super) fn drag_out(app: &mut App, ctx: &egui::Context) {
    let Some(d) = app.dragout.current.as_mut() else { return };
    let (down, pos, screen, gone) = ctx.input(|i| {
        (i.pointer.primary_down(), i.pointer.latest_pos(), i.content_rect(), i.pointer.hover_pos().is_none())
    });
    if !down || ctx.input(|i| i.key_pressed(Key::Escape)) {
        app.dragout.current = None;
        return;
    }
    let Some(pos) = pos else { return };
    // étiquette sous la souris
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drag_out_tag")));
    let txt = if d.items.len() > 1 {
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
    // sortie de la fenêtre : glisser-déposer du système (Explorateur)
    if gone || !screen.shrink(2.0).contains(pos) {
        let d = app.dragout.current.take().unwrap();
        // plusieurs médias : le choix se fait après le lâcher (la souris est alors hors de CheckMate)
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

/// Choix du média après un glisser vers l'Explorateur (version à plusieurs médias), puis copie.
pub fn drag_choice(app: &mut App, ctx: &egui::Context) {
    let Some(c) = app.dragout.choice.take() else { return };
    let mut keep = true;
    let mut pick: Option<usize> = None;
    let win = egui::Window::new(win_title(crate::i18n::tr("Média à copier")))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0]);
    show_win(ctx, win, |ui| {
        ui.label(RichText::new(c.version.name.clone()).strong());
        match &c.dest {
            Some(d) => ui.label(crate::tf!("Vers : {}", "To: {}", d.display())),
            None => ui.colored_label(
                WARN_C,
                crate::i18n::tr("Dossier de dépôt non trouvé : choisissez le dossier après le média."),
            ),
        };
        ui.add_space(6.0);
        for (i, s) in c.items.iter().enumerate() {
            if ui.add(egui::Button::new(media_label(s)).min_size(vec2(320.0, 28.0))).clicked() {
                pick = Some(i);
            }
        }
        ui.add_space(6.0);
        if ui.button(crate::i18n::tr("Annuler")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
            keep = false;
        }
    });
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
