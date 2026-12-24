//! Scene detection button (playback bar, right of the in / out range).

use super::*;

pub(super) fn scenes_button(app: &mut App, ui: &mut egui::Ui) {
    let available = app.scenes_available();
    let progress = app.scenes_progress();
    let tip = if !available {
        crate::i18n::tr("Détection des plans : vidéos seulement (pas de séquence d'images)")
    } else if progress.is_some() {
        crate::i18n::tr("Analyse des changements de plan en cours — clic pour annuler")
    } else if app.scenes.cuts.is_none() {
        crate::i18n::tr("Détection des plans : analyse le montage et marque chaque changement de plan sur la timeline — clic droit pour les options")
    } else if app.scenes.shown {
        crate::i18n::tr("Changements de plan affichés : clic pour les masquer — sur la timeline, glisser une encoche pour la déplacer, clic droit pour la supprimer, double-clic pour en ajouter — clic droit ici pour les options")
    } else {
        crate::i18n::tr("Changements de plan masqués : clic pour les afficher — clic droit pour les options")
    };
    let r = ui
        .add_enabled_ui(available, |ui| {
            icons::Button::new("scenes", [28.0, 28.0], 17.0).on(app.scenes_active()).menu(available).tip(tip).show(ui)
        })
        .inner;
    // analysis running: a progress line under the icon
    if let Some(p) = progress {
        let b = r.rect.shrink2(vec2(4.0, 2.0));
        let y = b.bottom() - 1.0;
        ui.painter().line_segment([pos2(b.left(), y), pos2(b.right(), y)], Stroke::new(2.0, Color32::from_gray(70)));
        ui.painter()
            .line_segment([pos2(b.left(), y), pos2(b.left() + b.width() * p, y)], Stroke::new(2.0, Color32::WHITE));
    }
    if r.clicked() {
        app.scenes_click();
    }
    if !available {
        return;
    }
    egui::Popup::context_menu(&r).show(|ui| {
        theme::menu(ui, 276.0);
        if app.scenes_can_choose() {
            theme::heading(ui, None, crate::i18n::tr("Média analysé"));
            let cur = app.scenes_slot().unwrap_or(0);
            for (slot, label) in [(0, "A"), (1, "B")] {
                if theme::item_check(ui, cur == slot, label, "").clicked() && cur != slot {
                    app.scenes_choose(slot);
                }
            }
            theme::menu_line(ui);
        }
        let analysed = app.scenes.cuts.is_some();
        let label = if analysed { crate::i18n::tr("Relancer l'analyse") } else { crate::i18n::tr("Analyser") };
        ui.add_enabled_ui(progress.is_none(), |ui| {
            if theme::item(ui, "arrows-clockwise", label, "").clicked() {
                app.scenes_analyse();
            }
        });
        ui.add_enabled_ui(analysed, |ui| {
            if theme::item(ui, "trash", crate::i18n::tr("Supprimer toutes les encoches"), "").clicked() {
                app.scenes_clear();
            }
        });
    });
}
