//! "Dev builds" window: the build of main and the PRs that have a Windows build, download and launch next to
//! the installed version.

use crate::app::{App, VERSION};
use crate::dev_builds::{self, DevBuild, Job, ListState, LocalBuild};
use crate::i18n::tr;
use crate::ui::theme::{self, Tip as _};
use egui::{pos2, vec2, Align2, FontId, RichText, Sense, Stroke, Ui};

/// Displayed version (window title, About): "0.5.0" or "0.5.0-dev feat/x @ a1b2c3d (PR #12)".
pub fn version_label() -> String {
    match dev_builds::current_label() {
        Some(l) => format!("{VERSION}-dev {l}"),
        None => VERSION.to_string(),
    }
}

/// Help menu entry.
pub fn open(app: &mut App, ctx: &egui::Context) {
    app.dev_builds.window_open = true;
    app.dev_builds.refresh(ctx);
}

/// "2026-12-08T09:33:00Z" → local date and time "08/12 10:33".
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
    let mut launch_local: Option<std::path::PathBuf> = None;
    let mut delete_local: Option<u64> = None;
    let mut download: Option<DevBuild> = None;
    let win =
        crate::ui::OsWindow::new("dev_builds_window", tr("Builds de dev"), vec2(960.0, 500.0), vec2(720.0, 300.0))
            .icon("git-branch");
    let open = win.show(ctx, |ui| {
        match dev_builds::current_label() {
            Some(l) => {
                let t = crate::tf!("Ce CheckMate est un build de dev : {l}", "This CheckMate is a dev build: {l}");
                ui.label(RichText::new(t).font(crate::ui::bold(13.0)).color(theme::WARN));
            }
            None => {
                theme::title(ui, crate::tf!("Version installée : {}", "Installed version: {}", VERSION));
            }
        }
        ui.horizontal(|ui| {
            theme::hint(ui, tr("Les deux versions partagent les réglages et les annotations : un build de dev peut les modifier."));
            theme::help(ui, tr("« main » est le dernier état de la branche principale, pas encore publié ; chaque PR qui porte l'étiquette « dev-build » a aussi son exe Windows. Il est lancé à côté de cette version, qui reste installée. Les deux partagent les réglages et les annotations : un build de dev peut les modifier."));
        });
        ui.add_space(8.0);

        let local = app.dev_builds.local();
        let list = app.dev_builds.list();
        let area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        area.max_height((ui.available_height() - 50.0).max(60.0)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            match &list {
                ListState::Idle => {}
                ListState::Loading => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr("Lecture de la liste sur GitHub…"));
                    });
                }
                ListState::Error(e) => {
                    ui.label(RichText::new(e).color(theme::RED));
                }
                ListState::Loaded(v) if v.is_empty() => {
                    ui.label(tr("Aucun build de dev pour le moment (étiquette « dev-build » sur une PR pour en créer un)."));
                }
                ListState::Loaded(v) => {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        for (i, h) in ["Branche", "PR", "Commit", "Compilé le", "Taille"].into_iter().enumerate() {
                            let (r, _) = ui.allocate_exact_size(vec2(COLS[i], 28.0), Sense::hover());
                            let font = FontId::proportional(12.0);
                            ui.painter().text(r.left_center(), Align2::LEFT_CENTER, tr(h), font, theme::TX3);
                        }
                    });
                    for b in v {
                        build_row(app, ui, b, &local, &mut download, &mut launch_local, &mut delete_local);
                    }
                }
            }

            // local copies whose PR no longer has a build (PR closed, artifact expired)
            let listed: Vec<u64> = match &list {
                ListState::Loaded(v) => v.iter().map(|b| b.pr).collect(),
                _ => Vec::new(),
            };
            let orphans: Vec<&LocalBuild> = local.iter().filter(|l| !listed.contains(&l.pr)).collect();
            if matches!(list, ListState::Loaded(_)) && !orphans.is_empty() {
                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    theme::title(ui, tr("Sur ce poste seulement"));
                    theme::hint(ui, tr("(PR fermée ou build expiré)"));
                });
                ui.add_space(6.0);
                for l in orphans {
                    line(ui, |ui| {
                        text(ui, 0, RichText::new(&l.branch).font(crate::ui::bold(13.0)));
                        let pr = if l.pr == dev_builds::MAIN { "—".to_string() } else { format!("#{}", l.pr) };
                        text(ui, 1, RichText::new(pr));
                        text(ui, 2, RichText::new(dev_builds::short_sha(&l.sha)).monospace().color(theme::TX2));
                        crate::ui::right(ui, |ui| {
                            if trash(ui) {
                                delete_local = Some(l.pr);
                            }
                            if theme::icon_text(ui, "play", tr("Lancer")).clicked() {
                                launch_local = Some(l.dir.clone());
                            }
                        });
                    });
                }
            }
        });
        crate::ui::footer(ui, |ui| {
            ui.add_enabled_ui(!matches!(list, ListState::Loading), |ui| {
                if theme::icon_text(ui, "arrows-clockwise", tr("Actualiser")).clicked() {
                    app.dev_builds.refresh(ui.ctx());
                }
            });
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

/// Widths of the columns: branch, PR, commit, date, size.
const COLS: [f32; 5] = [200.0, 56.0, 80.0, 100.0, 64.0];
const GAP: f32 = 12.0;

/// Row of the list, with a line above.
fn line(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.top() + 0.5, Stroke::new(1.0, theme::ROW_LINE));
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(layout));
    row.spacing_mut().item_spacing.x = GAP;
    add(&mut row);
}

/// Text cut at the width of its column.
fn text(ui: &mut Ui, col: usize, t: RichText) {
    let (r, resp) = ui.allocate_exact_size(vec2(COLS[col], 20.0), Sense::hover());
    let full = t.text().to_string();
    let g =
        egui::WidgetText::from(t).into_galley(ui, Some(egui::TextWrapMode::Truncate), COLS[col], egui::TextStyle::Body);
    let cut = g.elided;
    ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, theme::TX);
    if cut {
        resp.tip(full);
    }
}

fn trash(ui: &mut Ui) -> bool {
    let b = crate::icons::Button::new("trash", vec2(28.0, 28.0), 16.0).fg(theme::TX2);
    b.tip(tr("Effacer la copie sur ce poste")).show(ui).clicked()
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
    let running_this = dev_builds::current().is_some_and(|c| c.is(b));
    line(ui, |ui| {
        let branch = RichText::new(&b.branch).font(crate::ui::bold(13.0));
        text(ui, 0, if running_this { branch.color(theme::WARN) } else { branch });
        let (link, _) = ui.allocate_exact_size(vec2(COLS[1], 20.0), Sense::hover());
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(link).layout(layout));
        let repo = crate::updater::REPO;
        if b.pr == dev_builds::MAIN {
            let commits = if b.sha.is_empty() { "main" } else { &b.sha };
            cell.hyperlink_to("—", format!("https://github.com/{repo}/commits/{commits}"))
                .tip(tr("Historique de main"));
        } else {
            cell.hyperlink_to(format!("#{}", b.pr), format!("https://github.com/{repo}/pull/{}", b.pr));
        }

        text(ui, 2, RichText::new(dev_builds::short_sha(&b.sha)).monospace().color(theme::TX2));
        text(ui, 3, RichText::new(format_date(&b.created_at)).color(theme::TX2));
        text(ui, 4, RichText::new(format_size(b.size)).color(theme::TX2));
        // from the right
        crate::ui::right(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let copy = local.iter().find(|l| l.pr == b.pr);
            let up_to_date = copy.is_some_and(|l| l.asset_id == b.asset_id);
            let job = app.dev_builds.job(b.pr);
            if let Some(Job::Downloading { received }) = job {
                let total = format_size(b.size);
                theme::hint(ui, crate::tf!("{} sur {total}", "{} of {total}", format_size(received)));
                theme::progress(ui, 110.0, received as f32 / b.size.max(1) as f32);
                return;
            }
            if copy.is_some() && !running_this && trash(ui) {
                *delete_local = Some(b.pr);
            }
            match copy {
                Some(l) if up_to_date => {
                    if theme::icon_text(ui, "play", tr("Lancer")).clicked() {
                        *launch_local = Some(l.dir.clone());
                    }
                }
                Some(l) => {
                    if theme::ghost(ui, "", tr("Lancer l'ancien")).clicked() {
                        *launch_local = Some(l.dir.clone());
                    }
                    let update = theme::icon_text(ui, "", tr("Mettre à jour et lancer"));
                    if update.tip(tr("Un build plus récent existe sur GitHub")).clicked() {
                        *download = Some(b.clone());
                    }
                }
                None => {
                    if theme::icon_text(ui, "download-simple", tr("Télécharger et lancer")).clicked() {
                        *download = Some(b.clone());
                    }
                }
            }
            if running_this {
                ui.label(RichText::new(tr("(en cours)")).color(theme::WARN));
            }
            if let Some(Job::Error(e)) = job {
                let (r, resp) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
                crate::icons::draw_sized(ui.painter(), r, "warning", 16.0, theme::RED);
                resp.tip(e);
            }
        });
    });
}
