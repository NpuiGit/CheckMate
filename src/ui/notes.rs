//! Panneau des notes.

use super::*;

// ====================================================================== notes
pub(super) fn notes_panel(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::tr("Notes de review")).strong());
    let Some(path) = app.notes_path() else {
        ui.label("—");
        return;
    };
    let title = app.a.as_ref().map(|a| a.version.name.clone()).unwrap_or_default();
    ui.label(RichText::new(title).color(A_C));
    let status = app.store.notes(&path).status.clone();
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Statut :"));
        let mut ns = None;
        egui::ComboBox::from_id_salt("status").selected_text(status_label(&status)).show_ui(ui, |ui| {
            for (k, l) in STATUSES {
                if ui.selectable_label(k == status, crate::i18n::tr(l)).clicked() {
                    ns = Some(k);
                }
            }
        });
        if let Some(k) = ns {
            let n = app.store.notes(&path);
            n.status = k.to_string();
            n.save();
        }
    });
    let r = ui.add(
        egui::TextEdit::multiline(&mut app.notes.text)
            .desired_rows(6)
            .desired_width(f32::INFINITY)
            .hint_text(crate::i18n::tr("Remarques générales sur cette version…")),
    );
    if r.changed() {
        app.notes.dirty = Some(std::time::Instant::now());
    }
    if r.lost_focus() {
        app.save_note();
    }
    ui.add_space(4.0);
    ui.label(crate::i18n::tr("Frames annotées :"));
    let frames: Vec<(i64, String)> = {
        let n = app.store.notes(&path);
        n.frames
            .iter()
            .map(|(f, shapes)| {
                let texts: Vec<String> =
                    shapes.iter().filter(|s| s.kind == "text").filter_map(|s| s.text.clone()).collect();
                (
                    *f,
                    if texts.is_empty() {
                        crate::tf!("{} forme(s)", "{} shape(s)", shapes.len())
                    } else {
                        texts.join("; ")
                    },
                )
            })
            .collect()
    };
    let list_h = (ui.available_height() - 36.0).max(60.0);
    egui::ScrollArea::vertical().id_salt("annlist").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
        for (f, t) in frames {
            if ui.selectable_label(f == app.play.frame, format!("{f} : {t}")).clicked() {
                app.stop();
                app.set_frame(f);
            }
        }
    });
    if ui.button(crate::i18n::tr("Exporter la review (PNG + notes)…")).clicked() {
        pick_export(app);
    }
}
