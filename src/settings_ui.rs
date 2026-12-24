//! Settings window: General, Cache (size, 8-bit, annotations folder), Project (projects and
//! templates; drawn by `project_settings_ui`), A-B bar (menus of the slot headers, Cryptomatte; drawn by `ui::slot_bar`) and Annotation (clipboard copies,
//! review export).

use crate::app::App;
use crate::color::config;
use crate::project_settings_ui::ProjectTab;
use crate::ui::theme::{self, Controls as _, Tip as _};
use egui::{vec2, Color32, RichText, Sense, Stroke, Ui};

pub struct SettingsWin {
    pub tab: usize,
    project: ProjectTab,
    cache_mb: u64,
    /// "clear the annotations" confirmation: what would be deleted
    clear_plan: Option<crate::annotations::ClearPlan>,
    /// keep the notes of the version in A when clearing (checked by default)
    keep_open: bool,
    /// result of the last clearing, under the buttons
    annot_msg: String,
}

impl SettingsWin {
    pub fn open(app: &App, tab: usize) -> Self {
        SettingsWin {
            tab,
            project: ProjectTab::open(app),
            cache_mb: app.cache.budget_mb(),
            clear_plan: None,
            keep_open: true,
            annot_msg: String::new(),
        }
    }

    /// Project tab, ready to add a project (browser without any).
    pub fn new_project(app: &App) -> Self {
        let mut w = Self::open(app, 1);
        w.project.start_new(app);
        w
    }
}

/// Tabs in the order of the left column: number, icon, name.
pub(crate) const TABS: [(usize, &str, &str); 5] = [
    (2, "app-window", "Général"),
    (0, "database", "Cache"),
    (1, "folder", "Projets"),
    (4, "square-split-horizontal", "Barre A-B"),
    (3, "note-pencil", "Annotation"),
];

/// Draws the window; returns false when it's closed.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut w) = app.settings_win.take() else { return };
    // system window: movable anywhere, fixed size when opened, resizable by the user
    let title = crate::i18n::tr("Réglages");
    let win = crate::ui::OsWindow::new("settings_window", title, vec2(1140.0, 802.0), vec2(700.0, 420.0)).icon("gear");
    let open = win.show(ctx, |ui| {
        let area = ui.available_rect_before_wrap();
        let nav = egui::Rect::from_min_size(area.min, vec2(140.0, area.height()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(nav), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (tab, icon, name) in TABS {
                if nav_item(ui, icon, crate::i18n::tr(name), w.tab == tab) {
                    w.tab = tab;
                }
            }
        });
        // the content always fills the window: switching tabs doesn't resize it
        let page = egui::Rect::from_min_max(egui::pos2(nav.right() + 20.0, area.top()), area.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(page), |ui| {
            if w.tab == 1 {
                w.project.show(app, ui);
                return;
            }
            egui::ScrollArea::vertical().id_salt(("settings_page", w.tab)).auto_shrink([false, false]).show(ui, |ui| {
                match w.tab {
                    0 => cache_tab(app, &mut w, ui),
                    4 => crate::ui::slot_bar::settings_tab(app, ui),
                    3 => annotation_tab(app, ui),
                    _ => general_tab(app, ui),
                }
            });
        });
        // dialogs of the settings: inside its window
        let ctx = ui.ctx().clone();
        w.project.dialogs(app, &ctx);
        clear_confirm(app, &mut w, &ctx);
    });
    if open {
        app.settings_win = Some(w);
    }
}

/// Row of the left column. True when clicked.
fn nav_item(ui: &mut Ui, icon: &str, name: &str, on: bool) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    if on || resp.hovered() {
        ui.painter().rect_filled(r, theme::R, if on { theme::SEL } else { theme::RAISE });
    }
    let fg = if on || resp.hovered() { theme::TX } else { theme::TX2 };
    let i = egui::Rect::from_min_size(egui::pos2(r.left() + 10.0, r.top()), vec2(17.0, r.height()));
    crate::icons::draw_sized(ui.painter(), i, icon, 17.0, fg);
    let font = egui::FontId::proportional(13.0);
    ui.painter().text(egui::pos2(r.left() + 37.0, r.center().y), egui::Align2::LEFT_CENTER, name, font, fg);
    resp.clicked()
}

/// Group of settings: its name on the left, a line above unless it is the first.
pub(crate) fn group(ui: &mut Ui, first: bool, name: &str, add: impl FnOnce(&mut Ui)) {
    if !first {
        ui.add_space(18.0 - ui.spacing().item_spacing.y);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, theme::ROW_LINE));
        ui.add_space(18.0 - ui.spacing().item_spacing.y);
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (r, _) = ui.allocate_exact_size(vec2(166.0, theme::H), Sense::hover());
        ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, name, crate::ui::bold(13.0), theme::TX);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            add(ui)
        });
    });
}

/// Controls of one setting, side by side.
pub(crate) fn row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(theme::H);
        add(ui)
    })
    .inner
}

/// Text under a setting, on lines of a readable length.
pub(crate) fn note(ui: &mut Ui, text: impl Into<String>, color: Color32) {
    let w = ui.available_width().min(640.0);
    ui.scope(|ui| {
        ui.set_max_width(w);
        ui.label(RichText::new(text).color(color));
    });
}

fn general_tab(app: &mut App, ui: &mut Ui) {
    let tr = crate::i18n::tr;
    group(ui, true, tr("Langue"), |ui| {
        let cur = crate::i18n::lang();
        let cur_name = crate::i18n::LANGS.iter().find(|l| l.0 == cur).map(|l| l.1).unwrap_or("Français");
        let mut pick = None;
        theme::combo("lang").selected_text(cur_name).width(180.0).show_ui(ui, |ui| {
            for (code, name) in crate::i18n::LANGS {
                if ui.selectable_label(code == cur, name).clicked() {
                    pick = Some(code);
                }
            }
        });
        if let Some(code) = pick {
            crate::i18n::set_lang(code);
            app.settings.set("lang", code);
            app.settings.save();
            app.refresh_texts();
        }
    });
    group(ui, false, tr("Écran"), |ui| {
        row(ui, |ui| {
            let cur = app.display.clone();
            let mut new = None;
            theme::combo("display_setting").selected_text(&cur).width(240.0).show_ui(ui, |ui| {
                for d in config().display_names() {
                    if ui.selectable_label(d == cur, &d).clicked() {
                        new = Some(d);
                    }
                }
            });
            if let Some(d) = new {
                app.change_display(d);
                app.settings.save();
            }
            theme::hint(ui, tr("type d'écran, commun à A et B"));
        });
        row(ui, |ui| {
            let mut on = app.settings.get_bool(crate::VSYNC_KEY, true);
            if ui.check(&mut on, tr("Synchronisation verticale (VSync)")).changed() {
                app.settings.set(crate::VSYNC_KEY, on);
                app.settings.save();
            }
            theme::help(ui, tr("Coché (par défaut) : images sans déchirure. Décoché : l'interface et le trait à main levée réagissent plus vite, mais l'image peut se déchirer pendant la lecture. Pris en compte au prochain lancement."));
            theme::hint(ui, tr("au prochain lancement"));
        });
        row(ui, |ui| {
            let mut on = app.settings.get_bool(crate::app::RECENTER_KEY, false);
            if ui.check(&mut on, tr("Recentrer l'image en dézoomant")).changed() {
                app.settings.set(crate::app::RECENTER_KEY, on);
                app.settings.save();
            }
            theme::help(ui, tr("Coché : en dézoomant, l'image revient vers le centre, sans jamais glisser plus vite qu'elle ne rétrécit, et y arrive quand elle tient dans la fenêtre. Décoché (par défaut) : le dézoom suit la souris. Le zoom avant suit toujours la souris."));
        });
    });
    group(ui, false, tr("Config couleur"), |ui| color_config(app, ui));
    if crate::shell_menu::SUPPORTED {
        group(ui, false, tr("Explorateur"), |ui| {
            shell_menu_section(app, ui);
            file_assoc_section(app, ui);
        });
    }
    group(ui, false, tr("Mises à jour"), |ui| crate::updater_ui::settings_section(app, ui));
}

/// "Open with CheckMate" in Explorer's right-click menu (Windows): same keys as the installer component.
fn shell_menu_section(app: &mut App, ui: &mut egui::Ui) {
    let st = crate::shell_menu::status();
    let mut on = st.on;
    row(ui, |ui| {
        if ui.check(&mut on, crate::i18n::tr("« Ouvrir avec CheckMate » dans le menu clic droit")).changed() {
            if let Err(e) = crate::shell_menu::set(on) {
                app.warn(crate::tf!("Menu clic droit non modifié :\n{}", "Right-click menu not changed:\n{}", e));
            }
        }
        theme::help(ui, crate::i18n::tr("Sur les médias (EXR, MOV…) et les dossiers, pour vous seul (sans droits administrateur) ; ne change pas le programme qui ouvre les fichiers. Sous Windows 11 : « Afficher d'autres options »."));
    });
    if let Some(exe) = st.other_exe {
        ui.horizontal(|ui| {
            theme::hint(
                ui,
                crate::tf!("Le menu ouvre un autre CheckMate : {}", "The menu opens another CheckMate: {}", exe),
            );
            if theme::icon_text(ui, "", crate::i18n::tr("Utiliser celui-ci")).clicked() {
                if let Err(e) = crate::shell_menu::set(true) {
                    app.warn(crate::tf!("Menu clic droit non modifié :\n{}", "Right-click menu not changed:\n{}", e));
                }
            }
        });
    }
}

/// CheckMate as the program of .mov / .mp4 files (Windows): registered as a candidate, confirmed in Windows.
fn file_assoc_section(app: &mut App, ui: &mut egui::Ui) {
    let st = crate::file_assoc::status();
    let mut on = st.reg.on;
    row(ui, |ui| {
        if ui.check(&mut on, crate::i18n::tr("Proposer CheckMate pour ouvrir les .mov et .mp4")).changed() {
            if let Err(e) = crate::file_assoc::set(on) {
                app.warn(crate::tf!("Association non modifiée :\n{}", "Association not changed:\n{}", e));
            }
        }
        theme::help(ui, crate::i18n::tr("Décoché (par défaut) : les .mov et .mp4 s'ouvrent avec votre lecteur habituel. Coché : CheckMate apparaît dans « Ouvrir avec » et dans les applications par défaut de Windows, qui demande de confirmer le choix."));
    });
    if !st.reg.on {
        return;
    }
    ui.horizontal(|ui| {
        if theme::icon_text(ui, "", crate::i18n::tr("Ouvrir les applications par défaut de Windows…"))
            .tip(crate::i18n::tr("Choisir CheckMate pour les .mov et .mp4"))
            .clicked()
        {
            if let Err(e) = crate::file_assoc::open_default_apps() {
                app.warn(e);
            }
        }
        let n = st.default_for.len();
        let t = if n == crate::file_assoc::EXTS.len() {
            crate::i18n::tr("Les .mov et .mp4 s'ouvrent avec CheckMate.").to_string()
        } else if n > 0 {
            let exts: Vec<String> = st.default_for.iter().map(|e| format!(".{e}")).collect();
            crate::tf!("S'ouvrent avec CheckMate : {}", "Open with CheckMate: {}", exts.join(", "))
        } else {
            crate::i18n::tr("Pas encore choisi dans Windows.").to_string()
        };
        theme::hint(ui, t);
    });
    if let Some(exe) = st.reg.other_exe {
        ui.horizontal(|ui| {
            theme::hint(
                ui,
                crate::tf!(
                    "Les fichiers s'ouvrent dans un autre CheckMate : {}",
                    "Files open in another CheckMate: {}",
                    exe
                ),
            );
            if theme::icon_text(ui, "", crate::i18n::tr("Utiliser celui-ci")).clicked() {
                if let Err(e) = crate::file_assoc::set(true) {
                    app.warn(crate::tf!("Association non modifiée :\n{}", "Association not changed:\n{}", e));
                }
            }
        });
    }
}

/// Cryptomatte setting (A-B bar tab): raw layers in the AOV menu.
pub(crate) fn cryptomatte_section(app: &mut App, ui: &mut egui::Ui) {
    row(ui, |ui| {
        let mut on = app.settings.get_bool(crate::cryptomatte::SHOW_RAW_KEY, false);
        if ui.check(&mut on, crate::i18n::tr("Afficher les calques bruts dans le menu AOV")).changed() {
            app.settings.set(crate::cryptomatte::SHOW_RAW_KEY, on);
            app.settings.save();
            // a ContactSheet on screen follows (its id selects the mosaic's layers)
            for which in 0..2 {
                let c = if which == 0 { app.a.as_ref() } else { app.b.as_ref() };
                if c.and_then(|c| c.layer.as_deref()).is_some_and(crate::readers::is_contact) {
                    app.change_aov(which, Some(crate::readers::contact_id(on).to_string()));
                }
            }
        }
        theme::help(ui, crate::i18n::tr("Décoché (par défaut) : seules les vues calculées (CryptoObject, CryptoMaterial…) sont proposées ; les calques qui les composent (CryptoObject00, CryptoObject01…) sont masqués, dans le menu AOV comme dans la ContactSheet."));
    });
}

/// Annotation tab: clipboard copies and review export.
fn annotation_tab(app: &mut App, ui: &mut Ui) {
    group(ui, true, crate::i18n::tr("Copie presse-papiers"), |ui| clipboard_section(app, ui));
    group(ui, false, crate::i18n::tr("Export de la review"), |ui| review_export_section(app, ui));
}

/// Notes folder: open it in Explorer, or clear it (after confirmation, see `clear_confirm`).
fn annotation_cache_section(app: &mut App, w: &mut SettingsWin, ui: &mut Ui) {
    let tr = crate::i18n::tr;
    row(ui, |ui| {
        let open = theme::icon_text(ui, "folder-open", tr("Ouvrir le dossier"));
        if open.tip(tr("Ouvrir le dossier de cache des annotations")).clicked() {
            let dir = app.store.dir().to_path_buf();
            let _ = std::fs::create_dir_all(&dir);
            crate::ui::open_folder(&dir);
        }
        if theme::icon_text(ui, "trash", tr("Vider le cache des annotations…")).clicked() {
            w.annot_msg.clear();
            w.clear_plan = Some(plan_clear(app, w.keep_open));
        }
        theme::help(ui, tr("Les notes de review (commentaires, dessins, note générale), leurs images de référence et les encoches de la détection des plans sont enregistrées sur ce poste, dans ce dossier : un fichier par média, les images dans « attachments ». Rien n'est écrit sur le serveur du projet.\nCe cache contient les notes elles-mêmes : le vider les supprime définitivement, pour tous les médias, encoches de plans comprises. Les notes de la version ouverte dans A peuvent être gardées. Pour garder une trace d'une review, exportez-la d'abord en PDF."));
    });
    if !w.annot_msg.is_empty() {
        ui.label(RichText::new(&w.annot_msg).color(theme::A));
    }
    ui.label(RichText::new(app.store.dir().display().to_string()).monospace().color(theme::TX2));
    status(
        ui,
        "warning",
        theme::WARN,
        tr("Ce cache contient les notes elles-mêmes : le vider les supprime définitivement."),
    );
}

/// State or warning: icon, then the text in the same color (`TX3` text for a green tick).
pub(crate) fn status(ui: &mut Ui, icon: &str, color: Color32, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (r, _) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
        crate::icons::draw_sized(ui.painter(), r, icon, 16.0, color);
        ui.label(RichText::new(text).color(if color == theme::A { theme::TX3 } else { color }));
    });
}

/// What clearing would delete, keeping the version in A when asked.
fn plan_clear(app: &mut App, keep_open: bool) -> crate::annotations::ClearPlan {
    let keep = if keep_open { app.notes_path() } else { None };
    app.store.plan_clear(keep.as_deref())
}

fn size_text(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        crate::tf!("{:.2} Go", "{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        crate::tf!("{:.1} Mo", "{:.1} MB", b / 1e6)
    } else {
        crate::tf!("{:.0} Ko", "{:.0} KB", (b / 1e3).ceil())
    }
}

/// Confirmation before clearing the annotations: lists what will be deleted, offers to keep the notes of the
/// version in A (checked by default). Esc or Cancel closes it without deleting anything.
fn clear_confirm(app: &mut App, w: &mut SettingsWin, ctx: &egui::Context) {
    let Some(plan) = &w.clear_plan else { return };
    let (versions, images, bytes, empty) = (plan.versions, plan.images, plan.bytes, plan.files.is_empty());
    let open_name = app.a.as_ref().map(|a| a.version.name.clone());
    let (mut ok, mut cancel, mut replan) = (false, false, false);
    let title = crate::i18n::tr("Vider le cache des annotations");
    let open = crate::ui::inner_dialog(ctx, "clear_annotations", title, 560.0, |ui| {
        if let Some(name) = &open_name {
            let label = crate::tf!(
                "Garder les notes de la version ouverte ({name})",
                "Keep the notes of the open version ({name})"
            );
            if ui.check(&mut w.keep_open, label).changed() {
                replan = true;
            }
            ui.add_space(6.0);
        }
        if empty {
            ui.label(crate::i18n::tr("Aucune note à supprimer."));
        } else {
            ui.label(crate::i18n::tr("Seront supprimés définitivement :"));
            ui.label(crate::tf!(
                "  • les notes de {versions} média(s) : commentaires, dessins, note générale et encoches de plans",
                "  • the notes of {versions} media: comments, drawings, general note and shot cut marks"
            ));
            ui.label(crate::tf!("  • {images} image(s) de référence", "  • {images} reference image(s)"));
            ui.label(crate::tf!("  • soit {}", "  • {} in all", size_text(bytes)));
            ui.add_space(6.0);
            let text = "Les fichiers ne passent pas par la corbeille : cette action est irréversible.";
            status(ui, "warning", theme::WARN, crate::i18n::tr(text));
        }
        crate::ui::footer(ui, |ui| {
            crate::ui::right(ui, |ui| {
                ui.add_enabled_ui(!empty, |ui| {
                    ok = theme::danger(ui, crate::i18n::tr("Supprimer les notes")).clicked()
                });
                cancel = theme::icon_text(ui, "", crate::i18n::tr("Annuler")).clicked();
            });
        });
        cancel |= ui.input(|i| i.key_pressed(egui::Key::Escape));
    });
    cancel |= !open;
    if replan {
        w.clear_plan = Some(plan_clear(app, w.keep_open));
    } else if ok {
        // recomputed at the click: notes may have been added since the window opened
        let plan = plan_clear(app, w.keep_open);
        let n = plan.files.len();
        let failed = app.clear_annotation_files(&plan);
        w.annot_msg = if failed == 0 {
            crate::tf!("{n} fichier(s) supprimé(s).", "{n} file(s) deleted.")
        } else {
            crate::tf!(
                "{} fichier(s) supprimé(s), {failed} n'ont pas pu l'être (ouverts ailleurs ?).",
                "{} file(s) deleted, {failed} could not be (open elsewhere?).",
                n - failed
            )
        };
        w.clear_plan = None;
    } else if cancel {
        w.clear_plan = None;
    }
}

/// Color config: built-in, OCIO variable or .ocio file. Read at launch: a change waits for the next one.
fn color_config(app: &mut App, ui: &mut egui::Ui) {
    use crate::color::{Source, SETTING_FILE, SETTING_SOURCE};
    let ocio = crate::color::ocio_version();
    let chosen = Source::from_settings(&app.settings);
    let mut key = chosen.key();
    let tr = crate::i18n::tr;
    row(ui, |ui| ui.dot_value(&mut key, "builtin", tr("Intégrée à OpenColorIO : ACES studio (ACES 2.0)")));
    row(ui, |ui| {
        ui.dot_value(&mut key, "env", tr("Variable d'environnement OCIO"));
        let env = std::env::var("OCIO").unwrap_or_default();
        theme::hint(ui, if env.trim().is_empty() { tr("(non définie)").to_string() } else { env });
    });
    row(ui, |ui| {
        ui.dot_value(&mut key, "file", tr("Fichier .ocio"));
        let mut path = app.settings.get_str(SETTING_FILE, "");
        let edit = theme::field(&mut path, 410.0)
            .hint_text(tr("chemin du fichier config.ocio, ou ocio://studio-config-latest"));
        if ui.add(edit).changed() {
            app.settings.set(SETTING_FILE, path.clone());
            app.settings.set(SETTING_SOURCE, "file");
            key = "file";
            app.settings.save();
        }
        if let Some(f) = pick_ocio_file(ui) {
            app.settings.set(SETTING_FILE, f);
            app.settings.set(SETTING_SOURCE, "file");
            key = "file";
            app.settings.save();
        }
    });
    if key != chosen.key() {
        app.settings.set(SETTING_SOURCE, key);
        app.settings.save();
    }
    // status: current config, error, change waiting for the next launch
    let st = crate::color::status();
    let cfg = config();
    let now = crate::tf!(
        "En cours : {} ({}) · OpenColorIO {ocio}. Un changement est pris en compte au prochain lancement.",
        "In use: {} ({}) · OpenColorIO {ocio}. A change is taken into account at the next launch.",
        cfg.config_name,
        st.path
    );
    note(ui, now, theme::TX3);
    if let Some(e) = &st.error {
        let text = crate::tf!(
            "Config OCIO non chargée, config intégrée utilisée : {e}",
            "OCIO config not loaded, built-in config used: {e}"
        );
        status(ui, "warning", theme::RED, &text);
    }
    if Source::from_settings(&app.settings) != st.source {
        status(ui, "warning", theme::WARN, tr("Pris en compte au prochain lancement de CheckMate."));
    }
}

#[cfg(windows)]
fn pick_ocio_file(ui: &mut egui::Ui) -> Option<String> {
    if !theme::icon_text(ui, "", crate::i18n::tr("Parcourir…")).clicked() {
        return None;
    }
    rfd::FileDialog::new()
        .set_title(crate::i18n::tr("Config OCIO"))
        .add_filter("OCIO", &["ocio"])
        .pick_file()
        .map(|f| f.display().to_string())
}
#[cfg(not(windows))]
fn pick_ocio_file(_ui: &mut egui::Ui) -> Option<String> {
    None
}

/// Review export: image format (JPEG by default, PNG), JPEG quality, images next to the PDF.
fn review_export_section(app: &mut App, ui: &mut egui::Ui) {
    use crate::app::ReviewExport;
    let tr = crate::i18n::tr;
    let mut o = ReviewExport::from_settings(&app.settings);
    let before = o;
    row(ui, |ui| {
        theme::name(ui, tr("Format des images"), 130.0);
        ui.dot_value(&mut o.png, false, "JPEG");
        ui.dot_value(&mut o.png, true, "PNG");
        theme::help(ui, &crate::tf!(
            "L'export de la review écrit un PDF A4 : une page de sommaire, puis une page par note (capture avec ses dessins, frames, timecode, commentaire, images de référence), sur fond clair ou sombre. Les captures sont en JPEG (léger) ou PNG (sans perte, plus lourd).",
            "Export review writes an A4 PDF: a summary page, then one page per note (capture with its drawings, frames, timecode, comment, reference images), on light or dark pages. Captures are JPEG (light) or PNG (lossless, heavier)."
        ));
    });
    ui.add_enabled_ui(!o.png, |ui| {
        row(ui, |ui| {
            theme::name(ui, tr("Qualité JPEG"), 130.0);
            theme::slider(ui, &mut o.jpeg_quality, 50..=100, 170.0, None);
            theme::num(ui, 44.0, egui::DragValue::new(&mut o.jpeg_quality).range(50..=100));
        });
    });
    row(ui, |ui| {
        theme::name(ui, tr("Fond des pages"), 130.0);
        ui.dot_value(&mut o.dark, false, tr("Clair"));
        ui.dot_value(&mut o.dark, true, tr("Sombre"));
    });
    row(ui, |ui| ui.check(&mut o.images, tr("Exporter aussi les images à côté du PDF")));
    row(ui, |ui| ui.check(&mut o.crop_mask, tr("Appliquer le masque de recadrage aux captures (s'il est affiché)")));
    if o != before {
        o.save(&mut app.settings);
        app.settings.save();
    }
}

/// Clipboard copies (Ctrl+C, Ctrl+Shift+C): weight limit and longest side.
fn clipboard_section(app: &mut App, ui: &mut egui::Ui) {
    use crate::app::clipboard::{DEFAULT_MB, MAX_MB, MIN_MB, SIDES};
    let mut changed = false;
    row(ui, |ui| {
        let mut on = app.settings.get_bool("copy/limit", true);
        if ui.check(&mut on, crate::i18n::tr("Poids maximum")).changed() {
            app.settings.set("copy/limit", on);
            changed = true;
        }
        let mut mb = app.settings.get_f64("copy/max_mb", DEFAULT_MB);
        ui.add_enabled_ui(on, |ui| {
            let edit = egui::DragValue::new(&mut mb).range(MIN_MB..=MAX_MB).speed(0.1).max_decimals(1);
            if theme::unit(ui, 36.0, crate::i18n::tr("Mo"), |ui| theme::bare(ui, edit), false).0.changed() {
                app.settings.set("copy/max_mb", mb);
                changed = true;
            }
        });
        theme::help(ui, &crate::tf!(
            "Ctrl+C et Ctrl+Maj+C mettent une image PNG 8 bits dans le presse-papiers (sans perte : son poids dépend de la taille et du grain). Une image plus lourde que le poids maximum est réduite jusqu'à passer : 5 Mo par défaut, pour pouvoir la coller dans Discord. La taille maximum réduit d'abord toute copie à ce plus grand côté.",
            "Ctrl+C and Ctrl+Shift+C put an 8-bit PNG in the clipboard (lossless: its weight depends on the size and the grain). An image over the maximum weight is shrunk until it fits: 5 MB by default, so it can be pasted into Discord. The maximum size shrinks every copy to that longest side first."
        ));
    });
    row(ui, |ui| {
        theme::dim(ui, crate::i18n::tr("Taille maximum"));
        let cur = app.settings.get_i64("copy/max_side", 0);
        let label = |s: i64| {
            if s == 0 {
                crate::i18n::tr("Originale").to_string()
            } else {
                crate::tf!("{s} px (plus grand côté)", "{s} px (longest side)")
            }
        };
        theme::combo("copy_max_side").selected_text(label(cur)).width(210.0).show_ui(ui, |ui| {
            for s in SIDES {
                if ui.selectable_label(s == cur, label(s)).clicked() {
                    app.settings.set("copy/max_side", s);
                    changed = true;
                }
            }
        });
    });
    note(
        ui,
        crate::i18n::tr("Une image trop lourde est réduite : 5 Mo permettent de la coller dans Discord."),
        theme::TX3,
    );
    if changed {
        app.settings.save();
    }
}

fn cache_tab(app: &mut App, w: &mut SettingsWin, ui: &mut Ui) {
    let tr = crate::i18n::tr;
    group(ui, true, tr("Taille du cache"), |ui| {
        row(ui, |ui| {
            let edit = egui::DragValue::new(&mut w.cache_mb).range(512..=1_000_000).speed(64.0);
            theme::unit(ui, 64.0, tr("Mo"), |ui| theme::bare(ui, edit), false);
            if theme::icon_text(ui, "", tr("Appliquer")).clicked() {
                app.cache.set_budget_mb(w.cache_mb);
                app.settings.set("cache_mb", w.cache_mb as i64);
                app.settings.save();
            }
            theme::hint(ui, crate::tf!("RAM totale : {} Mo", "Total RAM: {} MB", crate::cache::total_ram_mb()));
        });
    });
    group(ui, false, tr("Précision du cache"), |ui| {
        let mut b8 = app.cache_8bit;
        row(ui, |ui| {
            ui.dot_value(&mut b8, false, tr("Flottant (par défaut)"));
            ui.add_space(12.0);
            ui.dot_value(&mut b8, true, tr("8 bits (moins de mémoire)"));
            theme::help(ui, &crate::tf!(
                "Flottant : les EXR sont gardés en demi-flottant ; changer d'Entrée, de View ou d'Écran est instantané. 8 bits : les EXR sont gardés déjà convertis pour l'écran : environ deux fois plus d'images dans la même mémoire, mais changer d'Entrée, de View ou d'Écran recharge les images, et le chargement demande plus de calcul. La pipette lit toujours la valeur source dans le fichier.",
                "Float: EXR images are kept as half-float; changing Input, View or Display is instant. 8-bit: EXR images are kept already converted for the display: about twice as many images in the same memory, but changing Input, View or Display reloads the images, and loading needs more computation. The colour picker always reads the source value from the file."
            ));
        });
        if b8 != app.cache_8bit {
            app.set_cache_8bit(b8);
            app.settings.save();
        }
        let text = tr("Flottant : changements de couleur instantanés. 8 bits : environ deux fois plus d'images dans la même mémoire.");
        note(ui, text, theme::TX3);
    });
    group(ui, false, tr("Lecture"), |ui| {
        row(ui, |ui| {
            if ui.check(&mut app.play.wait_cache, tr("Attendre le cache")).changed() {
                app.settings.set("play/wait_cache", app.play.wait_cache);
                app.settings.save();
            }
            theme::help(ui, &crate::tf!(
                "Coché (par défaut) : toutes les frames sont affichées. Si une frame n'est pas encore chargée, la lecture l'attend, donc rien n'est sauté, mais la lecture peut être plus lente que le temps réel sur des médias lourds ou un réseau lent. Décoché : temps réel. La lecture garde la cadence et saute les frames pas encore chargées ; utile pour juger le rythme et le son, mais certaines frames ne sont pas vues au premier passage.",
                "Checked (default): every frame is shown. When a frame is not loaded yet, playback pauses on it until it is ready, so nothing is skipped, but playback can run slower than real time on heavy media or slow network drives. Unchecked: real time. Playback keeps the frame rate and skips frames that are not loaded yet; useful to check timing and sound, but some frames are not seen during the first pass."
            ));
        });
        note(ui, tr("Coché : aucune frame sautée. Décoché : temps réel."), theme::TX3);
    });
    group(ui, false, tr("Annotations"), |ui| annotation_cache_section(app, w, ui));
}
