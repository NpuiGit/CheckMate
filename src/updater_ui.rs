//! Updates, interface side: "Update" window, menu bar button, Settings section.

use crate::app::App;
use crate::i18n::tr;
use crate::settings_ui::{row, status};
use crate::ui::theme::{self, Controls as _, Tip as _};
use crate::updater::{self, State};
use egui::RichText;

pub fn include_prereleases(app: &App) -> bool {
    app.settings.get_bool("update/prereleases", false)
}

/// Check at launch, if the user left it on (default).
pub fn check_at_startup(app: &App, ctx: &egui::Context) {
    // a dev build isn't replaced by a Release: nothing to check at launch
    if app.settings.get_bool("update/auto", true) && crate::dev_builds::current().is_none() {
        app.updater.check(ctx, include_prereleases(app));
    }
}

/// Discreet button on the right of the menu bar when a newer version exists.
pub fn menu_bar_button(app: &mut App, ui: &mut egui::Ui) {
    let Some(v) = app.updater.offered() else { return };
    let text = crate::tf!("CheckMate {v} disponible", "CheckMate {v} available");
    if theme::icon_text(ui, "download-simple", &text).tip(tr("Voir la nouvelle version et l'installer")).clicked() {
        app.updater.window_open = true;
    }
}

/// Help menu entry.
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

/// "Update" window.
pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.updater.window_open {
        return;
    }
    let mut install_and_close = None;
    let win = crate::ui::OsWindow::dialog("update_window", tr("Mise à jour"), 560.0).icon("download-simple");
    let open = win.show(ctx, |ui| {
        let state = app.updater.state();
        match &state {
            State::Idle => {
                theme::title(ui, tr("Pas encore de recherche."));
            }
            State::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Recherche d'une nouvelle version…"));
                });
            }
            State::UpToDate => {
                theme::title(ui, tr("CheckMate est à jour."));
            }
            State::Error(e) => {
                ui.label(RichText::new(e).color(theme::RED));
            }
            State::Available(r) | State::Downloading { release: r, .. } | State::Ready { release: r, .. } => {
                header(ui, r)
            }
        }
        theme::dim(ui, crate::tf!("Version installée : {}", "Installed version: {}", crate::app::VERSION));
        match &state {
            State::Available(r) => release_notes(ui, r),
            State::Downloading { release, received } => {
                let f = if release.size > 0 { *received as f32 / release.size as f32 } else { 0.0 };
                ui.add_space(6.0);
                theme::progress(ui, ui.available_width(), f);
                theme::hint(ui, format!("{} / {}", format_size(*received), format_size(release.size)));
            }
            State::Ready { release, path } => {
                release_notes(ui, release);
                ui.add_space(4.0);
                if installable() {
                    theme::hint(
                        ui,
                        tr("CheckMate va se fermer, s'installer et se relancer. La session est enregistrée."),
                    );
                } else {
                    theme::hint(ui, tr("Cette copie de CheckMate n'a pas été posée par l'installateur : lancez l'installateur téléchargé vous-même."));
                    ui.label(path.display().to_string());
                }
            }
            _ => {}
        }
        crate::ui::footer(ui, |ui| {
            if theme::ghost(ui, "", tr("Réglages des mises à jour…")).clicked() {
                app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 2));
            }
            crate::ui::right(ui, |ui| {
                match &state {
                    State::Available(r) => {
                        let text = crate::tf!("Télécharger ({})", "Download ({})", format_size(r.size));
                        if theme::primary(ui, "", &text).clicked() {
                            app.updater.download(ctx);
                        }
                    }
                    State::Ready { path, .. }
                        if installable() && theme::primary(ui, "", tr("Installer et redémarrer")).clicked() =>
                    {
                        install_and_close = Some(path.clone());
                    }
                    _ => {}
                }
                ui.add_enabled_ui(!app.updater.busy(), |ui| {
                    if theme::icon_text(ui, "", tr("Rechercher à nouveau")).clicked() {
                        app.updater.check(ctx, include_prereleases(app));
                    }
                });
            });
        });
    });
    if let Some(path) = install_and_close {
        match updater::launch_installer(&path) {
            // normal close saves the note, the session and the settings (on_exit)
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(e) => app.warn(&e),
        }
    }
    if !open {
        app.updater.window_open = false;
    }
}

/// This copy was put there by the installer, which can replace it.
fn installable() -> bool {
    updater::installed_dir().is_some() && cfg!(windows)
}

fn header(ui: &mut egui::Ui, r: &updater::Release) {
    ui.horizontal(|ui| {
        theme::title(ui, r.title.as_str());
        if r.prerelease || r.version.is_prerelease() {
            ui.label(RichText::new(tr("préversion")).color(theme::WARN));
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
    ui.add_space(6.0);
    egui::ScrollArea::vertical().max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.label(RichText::new(r.notes.trim()).color(theme::TX2));
    });
}

/// "Updates" group of Settings > General.
pub fn settings_section(app: &mut App, ui: &mut egui::Ui) {
    row(ui, |ui| {
        let mut auto = app.settings.get_bool("update/auto", true);
        if ui.check(&mut auto, tr("Rechercher une nouvelle version au lancement")).changed() {
            app.settings.set("update/auto", auto);
            app.settings.save();
        }
    });
    row(ui, |ui| {
        let mut pre = include_prereleases(app);
        if ui.check(&mut pre, tr("Proposer aussi les préversions (bêta)")).changed() {
            app.settings.set("update/prereleases", pre);
            app.settings.save();
            app.updater.check(ui.ctx(), pre);
        }
        theme::help(ui, tr("Versions de test publiées avant la version finale : plus récentes, moins éprouvées."));
    });
    row(ui, |ui| {
        ui.add_enabled_ui(!app.updater.busy(), |ui| {
            if theme::icon_text(ui, "", tr("Rechercher maintenant")).clicked() {
                check_from_menu(app, ui.ctx());
            }
        });
        match app.updater.state() {
            State::Idle => {}
            State::Checking => {
                theme::hint(ui, tr("recherche…"));
            }
            State::UpToDate => status(ui, "check-circle-fill", theme::A, tr("CheckMate est à jour.")),
            State::Error(e) => status(ui, "warning", theme::RED, &e),
            State::Available(r) | State::Downloading { release: r, .. } | State::Ready { release: r, .. } => {
                ui.label(crate::tf!("Version {} disponible", "Version {} available", r.version));
            }
        }
    });
}
