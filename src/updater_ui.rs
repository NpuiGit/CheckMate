//! Mises à jour, côté interface : fenêtre « Mise à jour », bouton de la barre de menus, section des Réglages.

use crate::app::App;
use crate::i18n::tr;
use crate::updater::{self, State};
use egui::{Color32, RichText};

const GREY: Color32 = Color32::from_gray(185);
/// page GitHub où l'on crée un jeton fine-grained
const TOKEN_PAGE: &str = "https://github.com/settings/personal-access-tokens/new";

pub fn include_prereleases(app: &App) -> bool {
    app.settings.get_bool("update/prereleases", false)
}

/// Recherche au lancement, si l'utilisateur l'a laissée active (par défaut).
pub fn check_at_startup(app: &App, ctx: &egui::Context) {
    // un build de dev ne se remplace pas par une Release : rien à chercher au lancement
    if app.settings.get_bool("update/auto", true) && crate::dev_builds::current().is_none() {
        app.updater.check(ctx, include_prereleases(app));
    }
}

/// Bouton discret à droite de la barre de menus quand une version plus récente existe.
pub fn menu_bar_button(app: &mut App, ui: &mut egui::Ui) {
    let Some(v) = app.updater.offered() else { return };
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let text = RichText::new(crate::tf!("⬆ CheckMate {v} disponible", "⬆ CheckMate {v} available"))
            .color(Color32::from_rgb(120, 200, 255));
        if ui
            .add(egui::Button::new(text).frame(false))
            .on_hover_text(tr("Voir la nouvelle version et l'installer"))
            .clicked()
        {
            app.updater.window_open = true;
        }
    });
}

/// Entrée du menu Aide.
pub fn check_from_menu(app: &mut App, ctx: &egui::Context) {
    app.updater.window_open = true;
    if !matches!(app.updater.state(), State::Available(_) | State::Downloading { .. } | State::Ready { .. }) {
        app.updater.check(ctx, include_prereleases(app));
    }
}

fn format_size(o: u64) -> String {
    let mb = o as f64 / 1_048_576.0;
    crate::tf!("{mb:.1} Mo", "{mb:.1} MB")
}

/// Fenêtre « Mise à jour ».
pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.updater.window_open {
        return;
    }
    let mut open = true;
    let mut install_and_close = None;
    let win = egui::Window::new(crate::ui::win_title(tr("Mise à jour")))
        .id(egui::Id::unique("update_window"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(520.0)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center());
    crate::ui::show_win(ctx, win, |ui| {
        ui.label(crate::tf!("Version installée : {}", "Installed version: {}", crate::app::VERSION));
        ui.add_space(6.0);
        match app.updater.state() {
            State::Idle => {
                ui.label(tr("Pas encore de recherche."));
            }
            State::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Recherche d'une nouvelle version…"));
                });
            }
            State::UpToDate => {
                ui.label(RichText::new(tr("CheckMate est à jour.")).strong());
            }
            State::Error(e) => {
                ui.label(RichText::new(e).color(Color32::from_rgb(255, 140, 120)));
            }
            State::Available(r) => {
                header(ui, &r);
                release_notes(ui, &r);
                ui.add_space(6.0);
                if ui.button(crate::tf!("Télécharger ({})", "Download ({})", format_size(r.size))).clicked() {
                    app.updater.download(ctx);
                }
            }
            State::Downloading { release, received } => {
                header(ui, &release);
                let f = if release.size > 0 { received as f32 / release.size as f32 } else { 0.0 };
                ui.add(egui::ProgressBar::new(f.min(1.0)).text(format!(
                    "{} / {}",
                    format_size(received),
                    format_size(release.size)
                )));
            }
            State::Ready { release, path } => {
                header(ui, &release);
                release_notes(ui, &release);
                ui.add_space(6.0);
                if updater::installed_dir().is_some() && cfg!(windows) {
                    ui.label(
                        RichText::new(tr(
                            "CheckMate va se fermer, s'installer et se relancer. La session est enregistrée.",
                        ))
                        .color(GREY),
                    );
                    if ui.button(RichText::new(tr("Installer et redémarrer")).strong()).clicked() {
                        install_and_close = Some(path);
                    }
                } else {
                    ui.label(RichText::new(tr("Cette copie de CheckMate n'a pas été posée par l'installateur : lancez l'installateur téléchargé vous-même.")).color(GREY));
                    ui.label(path.display().to_string());
                }
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(!app.updater.busy(), egui::Button::new(tr("Rechercher à nouveau"))).clicked() {
                app.updater.check(ctx, include_prereleases(app));
            }
            if ui.button(tr("Réglages des mises à jour…")).clicked() {
                app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 2));
            }
        });
    });
    if let Some(path) = install_and_close {
        match updater::launch_installer(&path) {
            // la fermeture normale enregistre la note, la session et les réglages (on_exit)
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => app.warn(&e),
        }
    }
    if !open {
        app.updater.window_open = false;
    }
}

fn header(ui: &mut egui::Ui, r: &updater::Release) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(&r.title).strong().size(15.0));
        if r.prerelease || r.version.is_prerelease() {
            ui.label(RichText::new(tr("préversion")).color(Color32::from_rgb(255, 190, 90)));
        }
        if !r.page.is_empty() {
            ui.hyperlink_to(tr("page GitHub"), &r.page);
        }
    });
}

fn release_notes(ui: &mut egui::Ui, r: &updater::Release) {
    if r.notes.trim().is_empty() {
        return;
    }
    egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.label(RichText::new(r.notes.trim()).color(Color32::from_gray(215)));
    });
}

/// Section « Mises à jour » de Réglages > Général (dans la grille à deux colonnes).
/// `token_input` : texte du champ jeton, gardé par la fenêtre Réglages.
pub fn settings_section(app: &mut App, ui: &mut egui::Ui, token_input: &mut String) {
    crate::settings_ui::grid_label(ui, tr("Mises à jour"));
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.label(tr("Jeton GitHub"));
            ui.add(egui::TextEdit::singleline(token_input).password(true).desired_width(260.0).hint_text("github_pat_…"));
            if ui.add_enabled(!token_input.trim().is_empty(), egui::Button::new(tr("Enregistrer"))).clicked() {
                match updater::token::write(token_input) {
                    Ok(()) => {
                        token_input.clear();
                        app.updater.check(ui.ctx(), include_prereleases(app));
                    }
                    Err(e) => app.warn(&crate::tf!("Jeton non enregistré : {e}", "Token not saved: {e}")),
                }
            }
            match updater::token::preview() {
                Some(a) => {
                    ui.label(RichText::new(crate::tf!("enregistré ({a})", "saved ({a})")).color(GREY));
                    if ui.button(tr("Supprimer")).clicked() {
                        updater::token::delete();
                    }
                }
                None => {
                    ui.label(RichText::new(tr("aucun")).color(GREY));
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(tr("Le dépôt est privé : créez un jeton « fine-grained » limité au dépôt NpuiGit/CheckMate, avec les droits « Contents » et « Actions » en lecture seule (Actions sert aux builds de dev).")).color(GREY));
            ui.hyperlink_to(tr("Créer un jeton"), TOKEN_PAGE);
        });
        let mut auto = app.settings.get_bool("update/auto", true);
        if ui.checkbox(&mut auto, tr("Rechercher une nouvelle version au lancement")).changed() {
            app.settings.set("update/auto", auto);
            app.settings.save();
        }
        let mut pre = include_prereleases(app);
        if ui
            .checkbox(&mut pre, tr("Proposer aussi les préversions (bêta)"))
            .on_hover_text(tr("Versions de test publiées avant la version finale : plus récentes, moins éprouvées."))
            .changed()
        {
            app.settings.set("update/prereleases", pre);
            app.settings.save();
            app.updater.check(ui.ctx(), pre);
        }
        ui.horizontal(|ui| {
            if ui.add_enabled(!app.updater.busy(), egui::Button::new(tr("Rechercher maintenant"))).clicked() {
                check_from_menu(app, ui.ctx());
            }
            let (text, c) = match app.updater.state() {
                State::Idle => (String::new(), GREY),
                State::Checking => (tr("recherche…").to_string(), GREY),
                State::UpToDate => (tr("CheckMate est à jour.").to_string(), GREY),
                State::Error(e) => (e, Color32::from_rgb(255, 140, 120)),
                State::Available(r) | State::Downloading { release: r, .. } | State::Ready { release: r, .. } => {
                    (crate::tf!("Version {} disponible", "Version {} available", r.version), Color32::from_rgb(120, 200, 255))
                }
            };
            ui.label(RichText::new(text).color(c));
        });
    });
    ui.end_row();
}
