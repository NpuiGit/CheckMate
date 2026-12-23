//! Settings window: General, Cache (size, 8-bit, annotations folder), Project (projects and
//! templates; drawn by `project_settings_ui`), A-B bar (menus of the slot headers, Cryptomatte; drawn by `ui::slot_bar`) and Annotation (clipboard copies,
//! review export).

use crate::app::App;
use crate::color::config;
use crate::project_settings_ui::ProjectTab;
use egui::{Color32, RichText};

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

/// Draws the window; returns false when it's closed.
pub fn show(app: &mut App, ctx: &egui::Context) {
    let Some(mut w) = app.settings_win.take() else { return };
    // system window: movable anywhere, fixed size when opened, resizable by the user
    let win = crate::ui::OsWindow::new(
        "settings_window",
        crate::i18n::tr("Réglages"),
        egui::vec2(1060.0, 700.0),
        egui::vec2(560.0, 360.0),
    );
    let open = win.show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut w.tab, 2, RichText::new(crate::i18n::tr("Général")).strong());
            ui.selectable_value(&mut w.tab, 0, RichText::new("Cache").strong());
            ui.selectable_value(&mut w.tab, 1, RichText::new(crate::i18n::tr("Projets")).strong());
            ui.selectable_value(&mut w.tab, 4, RichText::new(crate::i18n::tr("Barre A-B")).strong());
            ui.selectable_value(&mut w.tab, 3, RichText::new(crate::i18n::tr("Annotation")).strong());
        });
        ui.separator();
        // the content always fills the window: switching tabs doesn't resize it
        let avail = ui.available_size();
        ui.allocate_ui(avail, |ui| {
            ui.set_min_size(avail);
            match w.tab {
                0 => {
                    egui::ScrollArea::vertical()
                        .id_salt("cache_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| cache_tab(app, &mut w, ui));
                }
                1 => w.project.show(app, ui),
                4 => {
                    egui::ScrollArea::vertical()
                        .id_salt("slot_bar_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| crate::ui::slot_bar::settings_tab(app, ui));
                }
                3 => {
                    egui::ScrollArea::vertical()
                        .id_salt("annot_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| annotation_tab(app, ui));
                }
                _ => {
                    egui::ScrollArea::vertical()
                        .id_salt("gen_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| general_tab(app, ui));
                }
            }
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

/// Setting label in a grid: aligned with the top of the block, on the setting's first line.
pub fn grid_label(ui: &mut egui::Ui, t: &str) {
    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.add_space(3.0);
        ui.add(egui::Label::new(t).extend());
    });
}

fn general_tab(app: &mut App, ui: &mut egui::Ui) {
    egui::Grid::new("general_grid").num_columns(2).spacing([16.0, 22.0]).show(ui, |ui| {
        grid_label(ui, crate::i18n::tr("Langue"));
        let cur = crate::i18n::lang();
        let cur_name = crate::i18n::LANGS.iter().find(|l| l.0 == cur).map(|l| l.1).unwrap_or("Français");
        let mut pick = None;
        egui::ComboBox::from_id_salt("lang").selected_text(cur_name).width(160.0).show_ui(ui, |ui| {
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
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Écran"));
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let cur = app.display.clone();
                let mut new = None;
                egui::ComboBox::from_id_salt("display_setting").selected_text(&cur).width(220.0).show_ui(ui, |ui| {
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
                ui.label(RichText::new(crate::i18n::tr("Display (type d'écran), commun à A et B")).color(egui::Color32::from_gray(185)));
            });
            let mut on = app.settings.get_bool(crate::VSYNC_KEY, true);
            if ui.checkbox(&mut on, crate::i18n::tr("Synchronisation verticale (VSync)")).changed() {
                app.settings.set(crate::VSYNC_KEY, on);
                app.settings.save();
            }
            ui.label(
                RichText::new(crate::i18n::tr(
                    "Coché (par défaut) : images sans déchirure. Décoché : l'interface et le trait à main levée réagissent plus vite, mais l'image peut se déchirer pendant la lecture. Pris en compte au prochain lancement.",
                ))
                .color(egui::Color32::from_gray(185)),
            );
            let mut on = app.settings.get_bool(crate::app::RECENTER_KEY, false);
            if ui.checkbox(&mut on, crate::i18n::tr("Recentrer l'image en dézoomant")).changed() {
                app.settings.set(crate::app::RECENTER_KEY, on);
                app.settings.save();
            }
            ui.label(
                RichText::new(crate::i18n::tr(
                    "Coché : en dézoomant, l'image revient vers le centre, sans jamais glisser plus vite qu'elle ne rétrécit, et y arrive quand elle tient dans la fenêtre. Décoché (par défaut) : le dézoom suit la souris. Le zoom avant suit toujours la souris.",
                ))
                .color(egui::Color32::from_gray(185)),
            );
        });
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Config couleur"));
        ui.vertical(|ui| color_config(app, ui));
        ui.end_row();
        if crate::shell_menu::SUPPORTED {
            grid_label(ui, crate::i18n::tr("Explorateur"));
            ui.vertical(|ui| {
                shell_menu_section(app, ui);
                ui.add_space(8.0);
                file_assoc_section(app, ui);
            });
            ui.end_row();
        }
        crate::updater_ui::settings_section(app, ui);
    });
}

/// "Open with CheckMate" in Explorer's right-click menu (Windows): same keys as the installer component.
fn shell_menu_section(app: &mut App, ui: &mut egui::Ui) {
    let st = crate::shell_menu::status();
    let mut on = st.on;
    if ui.checkbox(&mut on, crate::i18n::tr("« Ouvrir avec CheckMate » dans le menu clic droit")).changed() {
        if let Err(e) = crate::shell_menu::set(on) {
            app.warn(crate::tf!("Menu clic droit non modifié :\n{}", "Right-click menu not changed:\n{}", e));
        }
    }
    let gray = egui::Color32::from_gray(185);
    ui.label(
        RichText::new(crate::i18n::tr(
            "Sur les médias (EXR, MOV…) et les dossiers, pour vous seul (sans droits administrateur) ;\n\
             ne change pas le programme qui ouvre les fichiers. Sous Windows 11 : « Afficher d'autres options ».",
        ))
        .color(gray),
    );
    if let Some(exe) = st.other_exe {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(crate::tf!(
                    "Le menu ouvre un autre CheckMate : {}",
                    "The menu opens another CheckMate: {}",
                    exe
                ))
                .color(gray),
            );
            if ui.button(crate::i18n::tr("Utiliser celui-ci")).clicked() {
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
    let gray = egui::Color32::from_gray(185);
    let mut on = st.reg.on;
    if ui.checkbox(&mut on, crate::i18n::tr("Proposer CheckMate pour ouvrir les .mov et .mp4")).changed() {
        if let Err(e) = crate::file_assoc::set(on) {
            app.warn(crate::tf!("Association non modifiée :\n{}", "Association not changed:\n{}", e));
        }
    }
    ui.label(
        RichText::new(crate::i18n::tr(
            "Décoché (par défaut) : les .mov et .mp4 s'ouvrent avec votre lecteur habituel. Coché : CheckMate \
             apparaît dans « Ouvrir avec » et dans les applications par défaut de Windows, qui demande de \
             confirmer le choix.",
        ))
        .color(gray),
    );
    if !st.reg.on {
        return;
    }
    ui.horizontal(|ui| {
        if ui
            .button(crate::i18n::tr("Ouvrir les applications par défaut de Windows…"))
            .on_hover_text(crate::i18n::tr("Choisir CheckMate pour les .mov et .mp4"))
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
        ui.label(RichText::new(t).color(gray));
    });
    if let Some(exe) = st.reg.other_exe {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(crate::tf!(
                    "Les fichiers s'ouvrent dans un autre CheckMate : {}",
                    "Files open in another CheckMate: {}",
                    exe
                ))
                .color(gray),
            );
            if ui.button(crate::i18n::tr("Utiliser celui-ci")).clicked() {
                if let Err(e) = crate::file_assoc::set(true) {
                    app.warn(crate::tf!("Association non modifiée :\n{}", "Association not changed:\n{}", e));
                }
            }
        });
    }
}

/// Cryptomatte setting (A-B bar tab): raw layers in the AOV menu.
pub(crate) fn cryptomatte_section(app: &mut App, ui: &mut egui::Ui) {
    ui.vertical(|ui| {
            let mut on = app.settings.get_bool(crate::cryptomatte::SHOW_RAW_KEY, false);
            if ui.checkbox(&mut on, crate::i18n::tr("Afficher les calques bruts dans le menu AOV")).changed() {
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
            ui.label(
                RichText::new(crate::i18n::tr(
                    "Décoché (par défaut) : seules les vues calculées (CryptoObject, CryptoMaterial…) sont proposées ; les calques qui les composent (CryptoObject00, CryptoObject01…) sont masqués, dans le menu AOV comme dans la ContactSheet.",
                ))
                .color(egui::Color32::from_gray(185)),
            );
    });
}

/// Annotation tab: clipboard copies and review export.
fn annotation_tab(app: &mut App, ui: &mut egui::Ui) {
    egui::Grid::new("annotation_grid").num_columns(2).spacing([16.0, 22.0]).show(ui, |ui| {
        grid_label(ui, crate::i18n::tr("Copie presse-papiers"));
        clipboard_section(app, ui);
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Export de la review"));
        review_export_section(app, ui);
        ui.end_row();
    });
}

/// Notes folder: open it in Explorer, or clear it (after confirmation, see `clear_confirm`).
fn annotation_cache_section(app: &mut App, w: &mut SettingsWin, ui: &mut egui::Ui) {
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Ouvrir le dossier de cache des annotations")).clicked() {
                let dir = app.store.dir().to_path_buf();
                let _ = std::fs::create_dir_all(&dir);
                crate::ui::open_folder(&dir);
            }
            if ui.button(crate::i18n::tr("Vider le cache des annotations…")).clicked() {
                w.annot_msg.clear();
                w.clear_plan = Some(plan_clear(app, w.keep_open));
            }
        });
        if !w.annot_msg.is_empty() {
            ui.label(RichText::new(&w.annot_msg).color(Color32::from_rgb(120, 200, 120)));
        }
        ui.label(RichText::new(app.store.dir().display().to_string()).monospace().color(Color32::from_gray(185)));
        ui.label(
            RichText::new(crate::i18n::tr(
                "Les notes de review (commentaires, dessins, note générale), leurs images de référence et les encoches de la détection des plans sont enregistrées sur ce poste, dans ce dossier : un fichier par média, les images dans « attachments ». Rien n'est écrit sur le serveur du projet.\nCe cache contient les notes elles-mêmes : le vider les supprime définitivement, pour tous les médias, encoches de plans comprises. Les notes de la version ouverte dans A peuvent être gardées. Pour garder une trace d'une review, exportez-la d'abord en PDF.",
            ))
            .color(Color32::from_gray(185)),
        );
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
    egui::Window::new(crate::ui::win_title(crate::i18n::tr("Vider le cache des annotations")))
        .id(egui::Id::unique("clear_annotations_confirm"))
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_width(620.0);
            if let Some(name) = &open_name {
                let label = crate::tf!(
                    "Garder les notes de la version ouverte ({name})",
                    "Keep the notes of the open version ({name})"
                );
                if ui.checkbox(&mut w.keep_open, label).changed() {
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
                ui.label(
                    RichText::new(crate::i18n::tr(
                        "Les fichiers ne passent pas par la corbeille : cette action est irréversible.",
                    ))
                    .color(Color32::from_rgb(240, 170, 60)),
                );
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let del = egui::Button::new(RichText::new(crate::i18n::tr("Supprimer")).color(Color32::WHITE))
                    .fill(Color32::from_rgb(170, 50, 45));
                if ui.add_enabled(!empty, del).clicked() {
                    ok = true;
                }
                if ui.button(crate::i18n::tr("Annuler")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }
            });
        });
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
    let grey = Color32::from_gray(185);
    let ocio = crate::color::ocio_version();
    let chosen = Source::from_settings(&app.settings);
    let mut key = chosen.key();
    ui.radio_value(&mut key, "builtin", crate::i18n::tr("Intégrée à OpenColorIO : ACES studio (ACES 2.0)"));
    {
        ui.horizontal(|ui| {
            ui.radio_value(&mut key, "env", crate::i18n::tr("Variable d'environnement OCIO"));
            let env = std::env::var("OCIO").unwrap_or_default();
            let txt = if env.trim().is_empty() { crate::i18n::tr("(non définie)").to_string() } else { env };
            ui.label(RichText::new(txt).color(grey));
        });
        ui.horizontal(|ui| {
            ui.radio_value(&mut key, "file", crate::i18n::tr("Fichier .ocio"));
            let mut path = app.settings.get_str(SETTING_FILE, "");
            let edit = egui::TextEdit::singleline(&mut path)
                .desired_width(420.0)
                .hint_text(crate::i18n::tr("chemin du fichier config.ocio, ou ocio://studio-config-latest"));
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
    }
    if key != chosen.key() {
        app.settings.set(SETTING_SOURCE, key);
        app.settings.save();
    }
    // status: current config, error, change waiting for the next launch
    let st = crate::color::status();
    let cfg = config();
    let now = crate::tf!(
        "En cours : {} ({}) · OpenColorIO {ocio}",
        "In use: {} ({}) · OpenColorIO {ocio}",
        cfg.config_name,
        st.path
    );
    ui.label(RichText::new(now).color(grey));
    if let Some(e) = &st.error {
        ui.label(
            RichText::new(crate::tf!(
                "⚠ Config OCIO non chargée, config intégrée utilisée : {e}",
                "⚠ OCIO config not loaded, built-in config used: {e}"
            ))
            .color(Color32::from_rgb(235, 110, 90)),
        );
    }
    if Source::from_settings(&app.settings) != st.source {
        ui.label(
            RichText::new(crate::i18n::tr("Pris en compte au prochain lancement de CheckMate."))
                .color(Color32::from_rgb(240, 190, 80)),
        );
    }
}

#[cfg(windows)]
fn pick_ocio_file(ui: &mut egui::Ui) -> Option<String> {
    if !ui.button(crate::i18n::tr("Parcourir…")).clicked() {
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
    ui.vertical(|ui| {
        let mut o = ReviewExport::from_settings(&app.settings);
        let before = o;
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Format des images"));
            ui.radio_value(&mut o.png, false, "JPEG");
            ui.radio_value(&mut o.png, true, "PNG");
            ui.add_enabled(
                !o.png,
                egui::Slider::new(&mut o.jpeg_quality, 50..=100).text(crate::i18n::tr("qualité")),
            );
        });
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Fond des pages"));
            ui.radio_value(&mut o.dark, false, crate::i18n::tr("Clair"));
            ui.radio_value(&mut o.dark, true, crate::i18n::tr("Sombre"));
        });
        ui.checkbox(&mut o.images, crate::i18n::tr("Exporter aussi les images à côté du PDF"));
        ui.checkbox(&mut o.crop_mask, crate::i18n::tr("Appliquer le masque de recadrage aux captures (s'il est affiché)"));
        if o != before {
            o.save(&mut app.settings);
            app.settings.save();
        }
        let txt = if crate::i18n::en() {
            "Export review writes an A4 PDF: a summary page, then one page per note (capture with its drawings, frames, \
             timecode, comment, reference images), on light or dark pages. Captures are JPEG (light) or PNG \
             (lossless, heavier)."
        } else {
            "L'export de la review écrit un PDF A4 : une page de sommaire, puis une page par note (capture avec ses \
             dessins, frames, timecode, commentaire, images de référence), sur fond clair ou sombre. Les captures sont \
             en JPEG (léger) ou PNG (sans perte, plus lourd)."
        };
        ui.label(RichText::new(txt).color(egui::Color32::from_gray(185)));
    });
}

/// Clipboard copies (Ctrl+C, Ctrl+Shift+C): weight limit and longest side.
fn clipboard_section(app: &mut App, ui: &mut egui::Ui) {
    use crate::app::clipboard::{DEFAULT_MB, MAX_MB, MIN_MB, SIDES};
    ui.vertical(|ui| {
        let mut changed = false;
        ui.horizontal(|ui| {
            let mut on = app.settings.get_bool("copy/limit", true);
            if ui.checkbox(&mut on, crate::i18n::tr("Poids maximum")).changed() {
                app.settings.set("copy/limit", on);
                changed = true;
            }
            let mut mb = app.settings.get_f64("copy/max_mb", DEFAULT_MB);
            let r = ui.add_enabled(
                on,
                egui::DragValue::new(&mut mb).range(MIN_MB..=MAX_MB).speed(0.1).max_decimals(1).suffix(crate::i18n::tr(" Mo")),
            );
            if r.changed() {
                app.settings.set("copy/max_mb", mb);
                changed = true;
            }
        });
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Taille maximum"));
            let cur = app.settings.get_i64("copy/max_side", 0);
            let label = |s: i64| {
                if s == 0 {
                    crate::i18n::tr("Originale").to_string()
                } else {
                    crate::tf!("{s} px (plus grand côté)", "{s} px (longest side)")
                }
            };
            egui::ComboBox::from_id_salt("copy_max_side").selected_text(label(cur)).width(180.0).show_ui(ui, |ui| {
                for s in SIDES {
                    if ui.selectable_label(s == cur, label(s)).clicked() {
                        app.settings.set("copy/max_side", s);
                        changed = true;
                    }
                }
            });
        });
        if changed {
            app.settings.save();
        }
        let txt = if crate::i18n::en() {
            "Ctrl+C and Ctrl+Shift+C put an 8-bit PNG in the clipboard (lossless: its weight depends on the size and the grain).\n\
             An image over the maximum weight is shrunk until it fits: 5 MB by default, so it can be pasted into Discord.\n\
             The maximum size shrinks every copy to that longest side first."
        } else {
            "Ctrl+C et Ctrl+Maj+C mettent une image PNG 8 bits dans le presse-papiers (sans perte : son poids dépend de la taille et du grain).\n\
             Une image plus lourde que le poids maximum est réduite jusqu'à passer : 5 Mo par défaut, pour pouvoir la coller dans Discord.\n\
             La taille maximum réduit d'abord toute copie à ce plus grand côté."
        };
        ui.label(RichText::new(txt).color(egui::Color32::from_gray(185)));
    });
}

fn cache_tab(app: &mut App, w: &mut SettingsWin, ui: &mut egui::Ui) {
    egui::Grid::new("cache_grid").num_columns(2).spacing([16.0, 22.0]).show(ui, |ui| {
        grid_label(ui, crate::i18n::tr("Taille du cache"));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut w.cache_mb).range(512..=1_000_000).speed(64.0).suffix(crate::i18n::tr(" Mo")));
            ui.label(RichText::new(crate::tf!("(RAM totale : {} Mo)", "(total RAM: {} MB)", crate::cache::total_ram_mb())).color(egui::Color32::from_gray(185)));
            if ui.button(crate::i18n::tr("Appliquer")).clicked() {
                app.cache.set_budget_mb(w.cache_mb);
                app.settings.set("cache_mb", w.cache_mb as i64);
                app.settings.save();
            }
        });
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Précision du cache"));
        ui.vertical(|ui| {
            let mut b8 = app.cache_8bit;
            ui.horizontal(|ui| {
                if ui.radio(!b8, crate::i18n::tr("Flottant (par défaut)")).clicked() {
                    b8 = false;
                }
                if ui.radio(b8, crate::i18n::tr("8 bits (moins de mémoire)")).clicked() {
                    b8 = true;
                }
            });
            if b8 != app.cache_8bit {
                app.set_cache_8bit(b8);
                app.settings.save();
            }
            let txt = if crate::i18n::en() {
                "Float: EXR images are kept as half-float; changing Input, View or Display is instant.\n\
                 8-bit: EXR images are kept already converted for the display: about twice as many images in the same memory,\n\
                 but changing Input, View or Display reloads the images, and loading needs more computation.\n\
                 The colour picker always reads the source value from the file."
            } else {
                "Flottant : les EXR sont gardés en demi-flottant ; changer d'Entrée, de View ou d'Écran est instantané.\n\
                 8 bits : les EXR sont gardés déjà convertis pour l'écran : environ deux fois plus d'images dans la même mémoire,\n\
                 mais changer d'Entrée, de View ou d'Écran recharge les images, et le chargement demande plus de calcul.\n\
                 La pipette lit toujours la valeur source dans le fichier."
            };
            ui.label(RichText::new(txt).color(egui::Color32::from_gray(185)));
        });
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Lecture"));
        ui.vertical(|ui| {
            if ui.checkbox(&mut app.play.wait_cache, crate::i18n::tr("Attendre le cache")).changed() {
                app.settings.set("play/wait_cache", app.play.wait_cache);
                app.settings.save();
            }
            let txt = if crate::i18n::en() {
                "Checked (default): every frame is shown. When a frame is not loaded yet, playback pauses on it until it is ready,\n\
                 so nothing is skipped, but playback can run slower than real time on heavy media or slow network drives.\n\
                 Unchecked: real time. Playback keeps the frame rate and skips frames that are not loaded yet;\n\
                 useful to check timing and sound, but some frames are not seen during the first pass."
            } else {
                "Coché (par défaut) : toutes les frames sont affichées. Si une frame n'est pas encore chargée, la lecture l'attend,\n\
                 donc rien n'est sauté, mais la lecture peut être plus lente que le temps réel sur des médias lourds ou un réseau lent.\n\
                 Décoché : temps réel. La lecture garde la cadence et saute les frames pas encore chargées ;\n\
                 utile pour juger le rythme et le son, mais certaines frames ne sont pas vues au premier passage."
            };
            ui.label(RichText::new(txt).color(egui::Color32::from_gray(185)));
        });
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Annotations"));
        annotation_cache_section(app, w, ui);
        ui.end_row();
    });
}
