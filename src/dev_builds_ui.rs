//! Fenêtre « Builds de dev » : liste des PR qui ont un build Windows, téléchargement et lancement à côté de
//! la version installée.

use crate::app::{App, VERSION};
use crate::dev_builds::{self, DevBuild, Job, ListState, LocalBuild};
use crate::i18n::tr;
use egui::{Color32, RichText};

const GREY: Color32 = Color32::from_gray(185);
const RED: Color32 = Color32::from_rgb(255, 140, 120);
const ORANGE: Color32 = Color32::from_rgb(255, 190, 90);

/// Version affichée (titre de la fenêtre, À propos) : « 0.5.0 » ou « 0.5.0-dev feat/x @ a1b2c3d (PR #12) ».
pub fn version_label() -> String {
    match dev_builds::current_label() {
        Some(l) => format!("{VERSION}-dev {l}"),
        None => VERSION.to_string(),
    }
}

/// Entrée du menu Aide.
pub fn open(app: &mut App, ctx: &egui::Context) {
    app.dev_builds.window_open = true;
    app.dev_builds.refresh(ctx);
}

/// « 2026-12-08T09:33:00Z » → date et heure locales « 08/12 10:33 ».
fn format_date(iso: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(iso)
        .map(|d| d.with_timezone(&chrono::Local).format("%d/%m %H:%M").to_string())
        .unwrap_or_else(|_| iso.to_string())
}

fn format_size(o: u64) -> String {
    let mb = o as f64 / 1_048_576.0;
    crate::tf!("{mb:.0} Mo", "{mb:.0} MB")
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.dev_builds.window_open {
        return;
    }
    let mut open = true;
    let mut launch_local: Option<std::path::PathBuf> = None;
    let mut delete_local: Option<u64> = None;
    let mut download: Option<DevBuild> = None;
    let win = egui::Window::new(crate::ui::win_title(tr("Builds de dev")))
        .id(egui::Id::unique("dev_builds_window"))
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_width(760.0)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center());
    crate::ui::show_win(ctx, win, |ui| {
        match dev_builds::current_label() {
            Some(l) => ui.label(
                RichText::new(crate::tf!(
                    "Ce CheckMate est un build de dev : {l}",
                    "This CheckMate is a dev build: {l}"
                ))
                .color(ORANGE),
            ),
            None => ui.label(crate::tf!("Version installée : {}", "Installed version: {}", VERSION)),
        };
        ui.label(
            RichText::new(tr(
                "Chaque PR qui porte l'étiquette « dev-build » a son exe Windows. Il est lancé à côté de cette version, \
                 qui reste installée. Les deux partagent les réglages et les annotations : un build de dev peut les modifier.",
            ))
            .color(GREY),
        );
        ui.add_space(6.0);

        let local = app.dev_builds.local();
        let list = app.dev_builds.list();
        match &list {
            ListState::Idle => {}
            ListState::Loading => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(tr("Lecture de la liste sur GitHub…"));
                });
            }
            ListState::Error(e) => {
                ui.label(RichText::new(e).color(RED));
            }
            ListState::Loaded(v) if v.is_empty() => {
                ui.label(tr(
                    "Aucun build de dev pour le moment (étiquette « dev-build » sur une PR pour en créer un).",
                ));
            }
            ListState::Loaded(v) => {
                egui::ScrollArea::vertical().max_height(420.0).auto_shrink([false, true]).show(ui, |ui| {
                    egui::Grid::new("dev_builds_grid").num_columns(6).spacing([14.0, 8.0]).striped(true).show(
                        ui,
                        |ui| {
                            for h in ["Branche", "PR", "Commit", "Compilé le", "Taille", ""] {
                                ui.label(RichText::new(tr(h)).strong());
                            }
                            ui.end_row();
                            for b in v {
                                build_row(app, ui, b, &local, &mut download, &mut launch_local, &mut delete_local);
                            }
                        },
                    );
                });
            }
        }

        // copies locales dont la PR n'a plus de build (PR fermée, artefact expiré)
        let listed: Vec<u64> = match &list {
            ListState::Loaded(v) => v.iter().map(|b| b.pr).collect(),
            _ => Vec::new(),
        };
        let orphans: Vec<&LocalBuild> = local.iter().filter(|l| !listed.contains(&l.pr)).collect();
        if matches!(list, ListState::Loaded(_)) && !orphans.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(tr("Sur ce poste seulement (PR fermée ou build expiré)")).strong());
            for l in orphans {
                ui.horizontal(|ui| {
                    ui.label(format!("{}  ·  PR #{}  ·  {}", l.branch, l.pr, dev_builds::short_sha(&l.sha)));
                    if ui.button(tr("Lancer")).clicked() {
                        launch_local = Some(l.dir.clone());
                    }
                    if ui.button(tr("Effacer")).clicked() {
                        delete_local = Some(l.pr);
                    }
                });
            }
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if ui.add_enabled(!matches!(list, ListState::Loading), egui::Button::new(tr("Actualiser"))).clicked() {
                app.dev_builds.refresh(ui.ctx());
            }
            if ui.button(tr("Réglages des mises à jour…")).on_hover_text(tr("Jeton GitHub")).clicked() {
                app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 2));
            }
        });
    });

    if let Some(b) = download {
        app.dev_builds.download_and_launch(ctx, b);
    }
    if let Some(dir) = launch_local {
        if let Err(e) = dev_builds::launch(&dir) {
            app.warn(e);
        }
    }
    if let Some(pr) = delete_local {
        if let Err(e) = dev_builds::delete_local(pr) {
            app.warn(e);
        }
        app.dev_builds.refresh_local();
    }
    if !open {
        app.dev_builds.window_open = false;
    }
}

fn build_row(
    app: &App,
    ui: &mut egui::Ui,
    b: &DevBuild,
    local: &[LocalBuild],
    download: &mut Option<DevBuild>,
    launch_local: &mut Option<std::path::PathBuf>,
    delete_local: &mut Option<u64>,
) {
    let running_this = dev_builds::current().is_some_and(|c| c.pr == b.pr.to_string() && c.sha == b.sha);
    let branch = RichText::new(&b.branch).strong();
    ui.label(if running_this { branch.color(ORANGE) } else { branch });
    ui.hyperlink_to(format!("#{}", b.pr), format!("https://github.com/{}/pull/{}", crate::updater::REPO, b.pr));
    ui.label(RichText::new(dev_builds::short_sha(&b.sha)).monospace());
    ui.label(format_date(&b.created_at));
    ui.label(format_size(b.size));
    ui.horizontal(|ui| {
        let copy = local.iter().find(|l| l.pr == b.pr);
        let up_to_date = copy.is_some_and(|l| l.artifact_id == b.artifact_id);
        match app.dev_builds.job(b.pr) {
            Some(Job::Downloading { received }) => {
                ui.spinner();
                ui.label(crate::tf!("téléchargement… {}", "downloading… {}", format_size(received)));
                return;
            }
            Some(Job::Error(e)) => {
                ui.label(RichText::new("⚠").color(RED)).on_hover_text(e);
            }
            None => {}
        }
        if running_this {
            ui.label(RichText::new(tr("(en cours)")).color(ORANGE));
        }
        match copy {
            Some(l) if up_to_date => {
                if ui.button(tr("Lancer")).clicked() {
                    *launch_local = Some(l.dir.clone());
                }
            }
            Some(l) => {
                if ui
                    .button(tr("Mettre à jour et lancer"))
                    .on_hover_text(tr("Un build plus récent existe pour cette PR"))
                    .clicked()
                {
                    *download = Some(b.clone());
                }
                if ui.button(tr("Lancer l'ancien")).clicked() {
                    *launch_local = Some(l.dir.clone());
                }
            }
            None => {
                if ui.button(tr("Télécharger et lancer")).clicked() {
                    *download = Some(b.clone());
                }
            }
        }
        if copy.is_some()
            && !running_this
            && ui.button(tr("Effacer")).on_hover_text(tr("Effacer la copie sur ce poste")).clicked()
        {
            *delete_local = Some(b.pr);
        }
    });
    ui.end_row();
}
