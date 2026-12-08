//! Mises à jour, côté interface : fenêtre « Mise à jour », bouton de la barre de menus, section des Réglages.

use crate::app::App;
use crate::i18n::tr;
use crate::maj::{self, Etat};
use egui::{Color32, RichText};

const GRIS: Color32 = Color32::from_gray(185);
/// page GitHub où l'on crée un jeton fine-grained
const PAGE_JETON: &str = "https://github.com/settings/personal-access-tokens/new";

pub fn avec_preversions(app: &App) -> bool {
    app.settings.get_bool("maj/preversions", false)
}

/// Recherche au lancement, si l'utilisateur l'a laissée active (par défaut).
pub fn au_demarrage(app: &App, ctx: &egui::Context) {
    if app.settings.get_bool("maj/auto", true) {
        app.maj.rechercher(ctx, avec_preversions(app));
    }
}

/// Bouton discret à droite de la barre de menus quand une version plus récente existe.
pub fn bouton_barre(app: &mut App, ui: &mut egui::Ui) {
    let Some(v) = app.maj.proposee() else { return };
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let txt = RichText::new(crate::tf!("⬆ CheckMate {v} disponible", "⬆ CheckMate {v} available"))
            .color(Color32::from_rgb(120, 200, 255));
        if ui
            .add(egui::Button::new(txt).frame(false))
            .on_hover_text(tr("Voir la nouvelle version et l'installer"))
            .clicked()
        {
            app.maj.fenetre = true;
        }
    });
}

/// Entrée du menu Aide.
pub fn rechercher_depuis_menu(app: &mut App, ctx: &egui::Context) {
    app.maj.fenetre = true;
    if !matches!(app.maj.etat(), Etat::Disponible(_) | Etat::Telechargement { .. } | Etat::Pret { .. }) {
        app.maj.rechercher(ctx, avec_preversions(app));
    }
}

fn taille(o: u64) -> String {
    let mo = o as f64 / 1_048_576.0;
    crate::tf!("{mo:.1} Mo", "{mo:.1} MB")
}

/// Fenêtre « Mise à jour ».
pub fn fenetre(app: &mut App, ctx: &egui::Context) {
    if !app.maj.fenetre {
        return;
    }
    let mut open = true;
    let mut fermer_et_installer = None;
    let win = egui::Window::new(crate::ui::win_title(tr("Mise à jour")))
        .id(egui::Id::unique("maj_window"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(520.0)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center());
    crate::ui::show_win(ctx, win, |ui| {
        ui.label(crate::tf!("Version installée : {}", "Installed version: {}", crate::app::VERSION));
        ui.add_space(6.0);
        match app.maj.etat() {
            Etat::Inactif => {
                ui.label(tr("Pas encore de recherche."));
            }
            Etat::Recherche => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Recherche d'une nouvelle version…"));
                });
            }
            Etat::AJour => {
                ui.label(RichText::new(tr("CheckMate est à jour.")).strong());
            }
            Etat::Erreur(e) => {
                ui.label(RichText::new(e).color(Color32::from_rgb(255, 140, 120)));
            }
            Etat::Disponible(r) => {
                entete(ui, &r);
                notes(ui, &r);
                ui.add_space(6.0);
                if ui.button(crate::tf!("Télécharger ({})", "Download ({})", taille(r.taille))).clicked() {
                    app.maj.telecharger(ctx);
                }
            }
            Etat::Telechargement { rel, recu } => {
                entete(ui, &rel);
                let f = if rel.taille > 0 { recu as f32 / rel.taille as f32 } else { 0.0 };
                ui.add(egui::ProgressBar::new(f.min(1.0)).text(format!("{} / {}", taille(recu), taille(rel.taille))));
            }
            Etat::Pret { rel, chemin } => {
                entete(ui, &rel);
                notes(ui, &rel);
                ui.add_space(6.0);
                if maj::dossier_installe().is_some() && cfg!(windows) {
                    ui.label(
                        RichText::new(tr(
                            "CheckMate va se fermer, s'installer et se relancer. La session est enregistrée.",
                        ))
                        .color(GRIS),
                    );
                    if ui.button(RichText::new(tr("Installer et redémarrer")).strong()).clicked() {
                        fermer_et_installer = Some(chemin);
                    }
                } else {
                    ui.label(RichText::new(tr("Cette copie de CheckMate n'a pas été posée par l'installateur : lancez l'installateur téléchargé vous-même.")).color(GRIS));
                    ui.label(chemin.display().to_string());
                }
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(!app.maj.occupe(), egui::Button::new(tr("Rechercher à nouveau"))).clicked() {
                app.maj.rechercher(ctx, avec_preversions(app));
            }
            if ui.button(tr("Réglages des mises à jour…")).clicked() {
                app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 2));
            }
        });
    });
    if let Some(chemin) = fermer_et_installer {
        match maj::lancer_installateur(&chemin) {
            // la fermeture normale enregistre la note, la session et les réglages (on_exit)
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => app.warn(&e),
        }
    }
    if !open {
        app.maj.fenetre = false;
    }
}

fn entete(ui: &mut egui::Ui, r: &maj::Release) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(&r.titre).strong().size(15.0));
        if r.prerelease || r.version.est_preversion() {
            ui.label(RichText::new(tr("préversion")).color(Color32::from_rgb(255, 190, 90)));
        }
        if !r.page.is_empty() {
            ui.hyperlink_to(tr("page GitHub"), &r.page);
        }
    });
}

fn notes(ui: &mut egui::Ui, r: &maj::Release) {
    if r.notes.trim().is_empty() {
        return;
    }
    egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.label(RichText::new(r.notes.trim()).color(Color32::from_gray(215)));
    });
}

/// Section « Mises à jour » de Réglages > Général (dans la grille à deux colonnes).
/// `saisie` : texte du champ jeton, gardé par la fenêtre Réglages.
pub fn section_reglages(app: &mut App, ui: &mut egui::Ui, saisie: &mut String) {
    crate::settings_ui::grid_label(ui, tr("Mises à jour"));
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.label(tr("Jeton GitHub"));
            ui.add(egui::TextEdit::singleline(saisie).password(true).desired_width(260.0).hint_text("github_pat_…"));
            if ui.add_enabled(!saisie.trim().is_empty(), egui::Button::new(tr("Enregistrer"))).clicked() {
                match maj::jeton::ecrire(saisie) {
                    Ok(()) => {
                        saisie.clear();
                        app.maj.rechercher(ui.ctx(), avec_preversions(app));
                    }
                    Err(e) => app.warn(&crate::tf!("Jeton non enregistré : {e}", "Token not saved: {e}")),
                }
            }
            match maj::jeton::apercu() {
                Some(a) => {
                    ui.label(RichText::new(crate::tf!("enregistré ({a})", "saved ({a})")).color(GRIS));
                    if ui.button(tr("Supprimer")).clicked() {
                        maj::jeton::effacer();
                    }
                }
                None => {
                    ui.label(RichText::new(tr("aucun")).color(GRIS));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Le dépôt est privé : créez un jeton « fine-grained » limité au dépôt NpuiGit/CheckMate, avec le seul droit « Contents : lecture ».")).color(GRIS));
            ui.hyperlink_to(tr("Créer un jeton"), PAGE_JETON);
        });
        let mut auto = app.settings.get_bool("maj/auto", true);
        if ui.checkbox(&mut auto, tr("Rechercher une nouvelle version au lancement")).changed() {
            app.settings.set("maj/auto", auto);
            app.settings.save();
        }
        let mut pre = avec_preversions(app);
        if ui
            .checkbox(&mut pre, tr("Proposer aussi les préversions (bêta)"))
            .on_hover_text(tr("Versions de test publiées avant la version finale : plus récentes, moins éprouvées."))
            .changed()
        {
            app.settings.set("maj/preversions", pre);
            app.settings.save();
            app.maj.rechercher(ui.ctx(), pre);
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!app.maj.occupe(), egui::Button::new(tr("Rechercher maintenant"))).clicked() {
                rechercher_depuis_menu(app, ui.ctx());
            }
            let (txt, c) = match app.maj.etat() {
                Etat::Inactif => (String::new(), GRIS),
                Etat::Recherche => (tr("recherche…").to_string(), GRIS),
                Etat::AJour => (tr("CheckMate est à jour.").to_string(), GRIS),
                Etat::Erreur(e) => (e, Color32::from_rgb(255, 140, 120)),
                Etat::Disponible(r) | Etat::Telechargement { rel: r, .. } | Etat::Pret { rel: r, .. } => {
                    (crate::tf!("Version {} disponible", "Version {} available", r.version), Color32::from_rgb(120, 200, 255))
                }
            };
            ui.label(RichText::new(txt).color(c));
        });
    });
    ui.end_row();
}
