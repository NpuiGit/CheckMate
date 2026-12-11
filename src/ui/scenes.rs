//! Scene detection button (playback bar, right of the loop menu).

use super::*;

pub(super) fn scenes_button(app: &mut App, ui: &mut egui::Ui) {
    let h = ui.spacing().interact_size.y;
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
        .add_enabled_ui(available, |ui| icons::button(ui, "scenes", vec2(h + 12.0, h + 4.0), app.scenes_active(), tip))
        .inner;
    // analysis running: a progress line under the icon
    if let Some(p) = progress {
        let b = r.rect.shrink2(vec2(4.0, 2.0));
        let y = b.bottom() - 1.0;
        ui.painter().line_segment([pos2(b.left(), y), pos2(b.right(), y)], Stroke::new(2.0, Color32::from_gray(70)));
        ui.painter().line_segment(
            [pos2(b.left(), y), pos2(b.left() + b.width() * p, y)],
            Stroke::new(2.0, Color32::from_rgb(30, 123, 242)),
        );
    }
    if r.clicked() {
        app.scenes_click();
    }
    if !available {
        return;
    }
    menu_mark(ui, r.rect);
    r.context_menu(|ui| {
        if app.scenes_can_choose() {
            ui.label(RichText::new(crate::i18n::tr("Média analysé")).color(Color32::from_gray(170)));
            let cur = app.scenes_slot().unwrap_or(0);
            for (slot, label) in [(0, "A"), (1, "B")] {
                if ui.radio(cur == slot, label).clicked() && cur != slot {
                    app.scenes_choose(slot);
                }
            }
            ui.separator();
        }
        let analysed = app.scenes.cuts.is_some();
        let label = if analysed { crate::i18n::tr("Relancer l'analyse") } else { crate::i18n::tr("Analyser") };
        if ui.add_enabled(progress.is_none(), egui::Button::new(label)).clicked() {
            app.scenes_analyse();
            ui.close();
        }
        if ui.add_enabled(analysed, egui::Button::new(crate::i18n::tr("Supprimer toutes les encoches"))).clicked() {
            app.scenes_clear();
            ui.close();
        }
        ui.separator();
        let mut on = app.scenes.match_on;
        if ui
            .checkbox(&mut on, crate::i18n::tr("Retrouver les shots du projet"))
            .on_hover_text(crate::i18n::tr("Pendant l'analyse, cherche de quel shot du projet vient chaque plan du montage (dernière version en Flame, sinon compositing, sinon motion) et affiche le shot et les frames utilisées à droite du numéro de frame. Relancer l'analyse après l'avoir activé."))
            .changed()
        {
            app.scenes_set_match(on);
        }
    });
}
