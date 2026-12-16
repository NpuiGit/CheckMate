//! Settings window: General, Cache (size, 8-bit, annotations folder), Pipeline (folder tree / naming profiles),
//! A-B bar (menus of the slot headers, Cryptomatte; drawn by `ui::slot_bar`), Annotation (clipboard copies,
//! review export) and Shortcuts (keyboard shortcuts; drawn by `ui::shortcuts`).

use crate::app::App;
use crate::color::config;
use crate::pipeline::{self, compile_pattern, DeptDef, Layout, Pipeline, Role, BUILTIN_NAME, PROJECT_FILE};
use egui::{Color32, RichText};
use std::path::PathBuf;

const ROOT_TOKEN: &str = "(racine)";

pub struct SettingsWin {
    pub tab: usize,
    profiles: Vec<Pipeline>,
    sel: usize,
    edit: Pipeline,
    dirty: bool,
    img_ext: String,
    mov_ext: String,
    fmt_order: String,
    plate_groups: String,
    test_shot: String,
    test_name: String,
    msg: String,
    /// path input (outside Windows): 0 import, 1 export
    path_prompt: Option<(u8, String)>,
    cache_mb: u64,
    /// "clear the annotations" confirmation: what would be deleted
    clear_plan: Option<crate::annotations::ClearPlan>,
    /// keep the notes of the version in A when clearing (checked by default)
    keep_open: bool,
    /// result of the last clearing, under the buttons
    annot_msg: String,
    /// Shortcuts tab
    pub shortcuts: crate::ui::shortcuts::ShortcutsTab,
}

fn join(v: &[String]) -> String {
    v.join(", ")
}
fn split(s: &str) -> Vec<String> {
    s.split([',', ';']).map(|x| x.trim().trim_start_matches('.').to_string()).filter(|x| !x.is_empty()).collect()
}

impl SettingsWin {
    pub fn open(app: &App, tab: usize) -> Self {
        let profiles = pipeline::list_profiles();
        let cur = pipeline::current();
        let sel = profiles.iter().position(|p| p.name == cur.name).unwrap_or(0);
        let mut w = SettingsWin {
            tab,
            profiles,
            sel,
            edit: Pipeline::default(),
            dirty: false,
            img_ext: String::new(),
            mov_ext: String::new(),
            fmt_order: String::new(),
            plate_groups: String::new(),
            test_shot: app
                .a
                .as_ref()
                .map(|a| a.version.shot.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "shot_0120".into()),
            test_name: String::new(),
            msg: String::new(),
            path_prompt: None,
            cache_mb: app.cache.budget_mb(),
            clear_plan: None,
            keep_open: true,
            annot_msg: String::new(),
            shortcuts: Default::default(),
        };
        // the project profile (file at the root) isn't in the list: add it so it shows
        if (cur.name != w.profiles[sel].name || *cur != w.profiles[sel]) && !w.profiles.contains(&*cur) {
            w.profiles.push((*cur).clone());
            w.sel = w.profiles.len() - 1;
        }
        w.select(w.sel);
        w
    }

    fn select(&mut self, i: usize) {
        self.sel = i.min(self.profiles.len().saturating_sub(1));
        self.edit = self.profiles[self.sel].clone();
        self.load_buffers();
        self.dirty = false;
    }

    fn load_buffers(&mut self) {
        self.img_ext = join(&self.edit.image_ext);
        self.mov_ext = join(&self.edit.movie_ext);
        self.fmt_order = join(&self.edit.format_order);
        self.plate_groups = self
            .edit
            .plate_groups
            .iter()
            .map(|g| if g.is_empty() { ROOT_TOKEN.to_string() } else { g.clone() })
            .collect::<Vec<_>>()
            .join(", ");
        if self.test_name.is_empty() {
            self.test_name = format!("{}-compositing-work_v004", self.test_shot);
        }
    }

    fn builtin(&self) -> bool {
        self.edit.name == BUILTIN_NAME && self.profiles[self.sel].name == BUILTIN_NAME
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
            ui.selectable_value(&mut w.tab, 1, RichText::new("Pipeline").strong());
            ui.selectable_value(&mut w.tab, 4, RichText::new(crate::i18n::tr("Barre A-B")).strong());
            ui.selectable_value(&mut w.tab, 3, RichText::new(crate::i18n::tr("Annotation")).strong());
            ui.selectable_value(&mut w.tab, 5, RichText::new(crate::i18n::tr("Raccourcis")).strong());
        });
        if w.tab != 5 {
            w.shortcuts.recording = None;
        }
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
                1 => pipeline_tab(app, &mut w, ui),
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
                5 => {
                    egui::ScrollArea::vertical()
                        .id_salt("shortcuts_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| crate::ui::shortcuts::settings_tab(app, &mut w.shortcuts, ui));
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
        path_prompt(app, &mut w, &ctx);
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

fn pipeline_tab(app: &mut App, w: &mut SettingsWin, ui: &mut egui::Ui) {
    ai_tip(ui);
    // ------------------------------------------------ profile
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::tr("Profil :"));
        let mut pick = None;
        egui::ComboBox::from_id_salt("pipe_profile").selected_text(&w.profiles[w.sel].name).width(220.0).show_ui(
            ui,
            |ui| {
                for (i, p) in w.profiles.iter().enumerate() {
                    if ui.selectable_label(i == w.sel, &p.name).clicked() {
                        pick = Some(i);
                    }
                }
            },
        );
        if let Some(i) = pick {
            w.select(i);
            w.msg.clear();
        }
        if ui
            .button(crate::i18n::tr("Dupliquer"))
            .on_hover_text(crate::i18n::tr("Crée un profil modifiable à partir de celui-ci"))
            .clicked()
        {
            let mut p = w.edit.clone();
            let base = if p.name == BUILTIN_NAME {
                crate::i18n::tr("Mon studio").to_string()
            } else {
                crate::tf!("{} (copie)", "{} (copy)", p.name)
            };
            let mut name = base.clone();
            let mut k = 2;
            while w.profiles.iter().any(|x| x.name == name) {
                name = format!("{base} {k}");
                k += 1;
            }
            p.name = name;
            w.profiles.push(p);
            let i = w.profiles.len() - 1;
            w.select(i);
            w.dirty = true;
            w.msg = crate::i18n::tr("Profil dupliqué : modifiez-le puis cliquez Appliquer.").into();
        }
        if ui.add_enabled(!w.builtin(), egui::Button::new(crate::i18n::tr("Supprimer"))).clicked() {
            pipeline::delete_profile(&w.profiles[w.sel].name);
            w.profiles.remove(w.sel);
            w.select(0);
            w.msg = crate::i18n::tr("Profil supprimé.").into();
        }
        if ui
            .button(crate::i18n::tr("Importer…"))
            .on_hover_text(crate::i18n::tr("Charger un profil (.json) reçu d'un autre poste ou d'un autre studio"))
            .clicked()
        {
            import_profile(w);
        }
        if ui
            .button(crate::i18n::tr("Exporter…"))
            .on_hover_text(crate::i18n::tr("Enregistrer ce profil dans un fichier .json à partager"))
            .clicked()
        {
            export_profile(w);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(crate::tf!("En service pour ce projet : {}", "In use for this project: {}", app.pipe_source))
                .color(egui::Color32::from_gray(185)),
        );
    });
    let root = PathBuf::from(app.browser.root_text.trim().trim_matches('"'));
    ui.horizontal_wrapped(|ui| {
        let has_root = !root.as_os_str().is_empty() && root.is_dir();
        if ui
            .add_enabled(has_root, egui::Button::new(crate::i18n::tr("Enregistrer dans le projet")))
            .on_hover_text(crate::tf!("Écrit {PROJECT_FILE} à la racine du projet : tous les postes qui ouvrent ce projet utiliseront ce profil.", "Writes {PROJECT_FILE} at the project root: every workstation that opens this project will use this profile."))
            .clicked()
        {
            match pipeline::write_file(&w.edit, &root.join(PROJECT_FILE)) {
                Ok(()) => {
                    w.msg = crate::tf!("Profil enregistré dans {}", "Profile saved in {}", root.join(PROJECT_FILE).display());
                    app.scan_root();
                }
                Err(e) => w.msg = crate::tf!("Impossible d'écrire le fichier : {e}", "Cannot write the file: {e}"),
            }
        }
        if let Some((f, _)) = pipeline::project_profile(&root) {
            if ui.button(crate::i18n::tr("Retirer le profil du projet")).on_hover_text(crate::tf!("Supprime {}", "Deletes {}", f.display())).clicked() {
                match std::fs::remove_file(&f) {
                    Ok(()) => {
                        w.msg = crate::i18n::tr("Fichier de profil retiré du projet.").into();
                        app.scan_root();
                    }
                    Err(e) => w.msg = crate::tf!("Impossible de supprimer : {e}", "Cannot delete: {e}"),
                }
            }
        }
    });
    if w.builtin() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Profil par défaut : modifiable. En cas de mauvaise manipulation, on peut revenir à la configuration d'origine.")).color(Color32::from_gray(185)));
            let is_default = w.edit == pipeline::Pipeline::default();
            if ui
                .add_enabled(!is_default, egui::Button::new(crate::i18n::tr("Restaurer la configuration par défaut")))
                .on_hover_text(crate::i18n::tr("Remet le profil par défaut tel qu'il est livré avec CheckMate (cliquez ensuite Appliquer)"))
                .clicked()
            {
                w.edit = pipeline::Pipeline::default();
                w.load_buffers();
                w.dirty = true;
                w.msg = crate::i18n::tr("Configuration par défaut rétablie : cliquez Appliquer pour l'utiliser.").into();
            }
        });
    }
    ui.separator();

    let editable = true;
    let mut changed = false;
    egui::ScrollArea::vertical().max_height(ui.available_height() - 40.0).auto_shrink([false, false]).show(ui, |ui| {
        ui.add_enabled_ui(editable, |ui| {
            changed |= general_section(w, ui);
            ui.add_space(6.0);
            changed |= dept_section(w, ui);
            ui.add_space(6.0);
            changed |= formats_section(w, ui);
        });
        ui.add_space(6.0);
        test_section(w, ui);
    });
    if changed {
        w.dirty = true;
    }
    ui.separator();
    ui.horizontal(|ui| {
        let apply = ui.add(egui::Button::new(RichText::new(crate::i18n::tr("Appliquer")).strong())).on_hover_text(crate::i18n::tr("Enregistre le profil, l'utilise et relit le projet"));
        if apply.clicked() {
            if let Some(e) = validate(&w.edit) {
                w.msg = e;
            } else {
                if w.builtin() && w.edit == pipeline::Pipeline::default() {
                    // original default profile: CheckMate's own copy, refreshed by its updates
                    if let Err(e) = pipeline::save_builtin_default() {
                        w.msg = crate::tf!("Enregistrement impossible : {e}", "Cannot save: {e}");
                        return;
                    }
                } else {
                    if let Err(e) = pipeline::save_profile(&w.edit) {
                        w.msg = crate::tf!("Enregistrement impossible : {e}", "Cannot save: {e}");
                        return;
                    }
                    // rename: the old file goes away
                    let old = w.profiles[w.sel].name.clone();
                    if old != w.edit.name && old != BUILTIN_NAME {
                        pipeline::delete_profile(&old);
                    }
                }
                w.profiles[w.sel] = w.edit.clone();
                w.dirty = false;
                app.settings.set("pipeline/active", w.edit.name.clone());
                app.settings.save();
                app.scan_root();
                w.msg = if pipeline::current().name != w.edit.name {
                    crate::tf!("Enregistré. Ce projet garde son propre profil ({PROJECT_FILE}) ; le profil « {} » sert aux autres projets.", "Saved. This project keeps its own profile ({PROJECT_FILE}); profile “{}” is used for other projects.", w.edit.name)
                } else {
                    crate::i18n::tr("Profil appliqué, projet relu.").into()
                };
            }
        }
        if ui.add_enabled(w.dirty, egui::Button::new(crate::i18n::tr("Annuler les modifications"))).clicked() {
            let i = w.sel;
            w.select(i);
            w.msg.clear();
        }
        if w.dirty {
            ui.colored_label(Color32::from_rgb(230, 180, 80), crate::i18n::tr("modifications non appliquées"));
        }
        if !w.msg.is_empty() {
            ui.label(&w.msg);
        }
    });
}

/// "Tip" box at the top of the Pipeline tab: let an AI write the profile.
fn ai_tip(ui: &mut egui::Ui) {
    // title in the note bars' yellow; grey frame, as wide as the note bars are tall
    const TIP: Color32 = crate::timeline::NOTE_BAR;
    ui.add_space(2.0);
    egui::Frame::NONE
        .stroke(egui::Stroke::new(crate::timeline::BAR_H, Color32::from_gray(90)))
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(crate::i18n::tr("Astuce")).color(TIP));
            ui.label(
                RichText::new(crate::i18n::tr(
                    "Le plus simple pour adapter CheckMate à votre pipeline : cliquez sur Exporter… pour enregistrer ce \
                 profil en fichier .json, puis donnez ce fichier à une IA (Claude, ChatGPT…) en lui montrant \
                 l'arborescence de votre projet. Vous pouvez coller quelques chemins réels de versions, joindre des \
                 captures d'écran de vos dossiers, ou carrément lui donner accès à vos dossiers pour qu'elle les analyse. \
                 Elle vous générera un profil adapté, à charger avec Importer…, une bonne première base que vous \
                 pourrez ajuster au besoin.",
                ))
                .color(Color32::from_gray(200)),
            );
        });
    ui.add_space(6.0);
}

fn validate(p: &Pipeline) -> Option<String> {
    if p.name.trim().is_empty() {
        return Some(crate::i18n::tr("Donnez un nom au profil.").into());
    }
    if !(p.tree.contains("{shot}") && p.tree.contains("{dept}")) {
        return Some(crate::i18n::tr("Le chemin d'un département doit contenir {shot} et {dept}.").into());
    }
    if !p.version_name.contains("{ver}") {
        return Some(crate::i18n::tr("La nomenclature des versions doit contenir {ver}.").into());
    }
    if p.departments.iter().any(|d| d.name.trim().is_empty()) {
        return Some(crate::i18n::tr("Chaque département doit avoir un nom.").into());
    }
    let mut names: Vec<&str> = p.departments.iter().map(|d| d.name.as_str()).collect();
    names.sort();
    names.dedup();
    if names.len() != p.departments.len() {
        return Some(crate::i18n::tr("Deux départements portent le même nom.").into());
    }
    None
}

fn general_section(w: &mut SettingsWin, ui: &mut egui::Ui) -> bool {
    let mut c = false;
    ui.label(RichText::new(crate::i18n::tr("Arborescence et nomenclature")).strong());
    egui::Grid::new("pipe_general").num_columns(2).spacing([16.0, 16.0]).show(ui, |ui| {
        grid_label(ui, crate::i18n::tr("Nom du profil"));
        // the default profile keeps its name (otherwise it would no longer be recognized)
        let lock = w.profiles[w.sel].name == BUILTIN_NAME;
        c |= ui.add_enabled(!lock, egui::TextEdit::singleline(&mut w.edit.name).desired_width(260.0)).changed();
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Chemin d'un département"));
        ui.vertical(|ui| {
            c |= ui.add(egui::TextEdit::singleline(&mut w.edit.tree).desired_width(420.0).font(egui::TextStyle::Monospace)).changed();
            ui.label(RichText::new(crate::i18n::tr("depuis la racine du projet, avec {shot} et {dept} (dossier du département). Ex. WORK/shots/{shot}/images/{dept}")).color(egui::Color32::from_gray(185)).size(11.5));
        });
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Nom des versions"));
        ui.vertical(|ui| {
            c |= ui.add(egui::TextEdit::singleline(&mut w.edit.version_name).desired_width(420.0).font(egui::TextStyle::Monospace)).changed();
            ui.label(RichText::new(crate::i18n::tr("{shot} {dept} {branch} {ver}. « _v{ver} » accepte aussi « -v » (signalé en orange). Ex. {shot}-{dept}-{branch}_v{ver}")).color(egui::Color32::from_gray(185)).size(11.5));
        });
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Sous-dossiers lus dans une version"));
        ui.horizontal(|ui| {
            c |= ui.add(egui::DragValue::new(&mut w.edit.version_depth).range(0..=4)).changed();
            ui.label(RichText::new(crate::i18n::tr("ex. 1 pour lire v003/jpg/")).color(egui::Color32::from_gray(185)).size(11.5));
        });
        ui.end_row();
    });
    c
}

fn layout_label(l: Layout) -> &'static str {
    match l {
        Layout::Standard => "Standard",
        Layout::Grouped => crate::i18n::tr("Avec sous-dossiers"),
        Layout::Free => crate::i18n::tr("Libre"),
    }
}
fn role_label(r: Role) -> &'static str {
    match r {
        Role::None => "—",
        Role::Plate => "Plate",
        Role::Roto => "Roto (matte)",
        Role::Paint => "Paint",
    }
}

fn dept_section(w: &mut SettingsWin, ui: &mut egui::Ui) -> bool {
    let mut c = false;
    ui.label(RichText::new(crate::i18n::tr("Départements")).strong());
    ui.label(
        RichText::new(
            if crate::i18n::en() {
                "Order = display order. Layout: Standard (one folder per version), With sub-folders (flat/, graded/… storage and free names), \
                 Free (versioned folders and files in bulk). Role: the plate is offered in B for roto (overlay) and paint (split)."
            } else {
                "Ordre = ordre d'affichage. Organisation : Standard (un dossier par version), Avec sous-dossiers (rangement flat/, graded/… et noms libres), \
                 Libre (dossiers et fichiers versionnés en vrac). Rôle : la plate est proposée en B pour la roto (superposition) et la paint (split)."
            },
        )
        .color(egui::Color32::from_gray(185))
        .size(11.5),
    );
    let mut action: Option<(usize, i32)> = None;
    let cs_names = config().colorspace_names();
    egui::ScrollArea::horizontal().id_salt("dept_hscroll").show(ui, |ui| {
        egui::Grid::new("pipe_depts").num_columns(9).striped(true).spacing([8.0, 4.0]).show(ui, |ui| {
            for h in [
                crate::i18n::tr("Nom"),
                crate::i18n::tr("Dossier"),
                crate::i18n::tr("Code dans le nom"),
                crate::i18n::tr("Organisation"),
                crate::i18n::tr("Rôle"),
                crate::i18n::tr("Entrée par défaut"),
                crate::i18n::tr("Vidéos en vrac"),
                crate::i18n::tr("Nomenclature propre"),
                "",
            ] {
                ui.label(RichText::new(h).small().strong());
            }
            ui.end_row();
            let n = w.edit.departments.len();
            for (i, d) in w.edit.departments.iter_mut().enumerate() {
                let h = ui.spacing().interact_size.y;
                c |= ui.add_sized([100.0, h], egui::TextEdit::singleline(&mut d.name)).changed();
                let hint = d.name.clone();
                c |= ui.add_sized([100.0, h], egui::TextEdit::singleline(&mut d.folder).hint_text(hint)).changed();
                let hint = d.folder().to_string();
                c |= ui
                    .add_sized([100.0, h], egui::TextEdit::singleline(&mut d.code).hint_text(hint))
                    .on_hover_text(crate::i18n::tr("{dept} dans le nom des versions ; vide = nom du dossier"))
                    .changed();
                egui::ComboBox::from_id_salt(("lay", i)).selected_text(layout_label(d.layout)).width(130.0).show_ui(
                    ui,
                    |ui| {
                        for l in [Layout::Standard, Layout::Grouped, Layout::Free] {
                            c |= ui.selectable_value(&mut d.layout, l, layout_label(l)).changed();
                        }
                    },
                );
                egui::ComboBox::from_id_salt(("role", i)).selected_text(role_label(d.role)).width(100.0).show_ui(
                    ui,
                    |ui| {
                        for r in [Role::None, Role::Plate, Role::Roto, Role::Paint] {
                            c |= ui.selectable_value(&mut d.role, r, role_label(r)).changed();
                        }
                    },
                );
                let cur = if d.input.is_empty() { crate::i18n::tr("automatique").to_string() } else { d.input.clone() };
                egui::ComboBox::from_id_salt(("inp", i)).selected_text(cur).width(140.0).show_ui(ui, |ui| {
                    c |= ui.selectable_value(&mut d.input, String::new(), crate::i18n::tr("automatique")).changed();
                    for n in cs_names.iter() {
                        c |= ui.selectable_value(&mut d.input, n.clone(), n).changed();
                    }
                });
                c |= ui
                    .checkbox(&mut d.loose_movies, "")
                    .on_hover_text(crate::i18n::tr(
                        "QuickTime posés directement dans le dossier, nommage libre (ex. motion)",
                    ))
                    .changed();
                c |= ui
                    .add_sized(
                        [210.0, h],
                        egui::TextEdit::singleline(&mut d.pattern)
                            .hint_text(crate::i18n::tr("(nomenclature générale)"))
                            .font(egui::TextStyle::Monospace),
                    )
                    .changed();
                ui.horizontal(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new("↑").small()).clicked() {
                        action = Some((i, -1));
                    }
                    if ui.add_enabled(i + 1 < n, egui::Button::new("↓").small()).clicked() {
                        action = Some((i, 1));
                    }
                    if ui.button("✕").on_hover_text(crate::i18n::tr("Retirer ce département")).clicked() {
                        action = Some((i, 0));
                    }
                });
                ui.end_row();
            }
        });
    });
    if let Some((i, a)) = action {
        match a {
            0 => {
                w.edit.departments.remove(i);
            }
            -1 => w.edit.departments.swap(i, i - 1),
            _ => w.edit.departments.swap(i, i + 1),
        }
        c = true;
    }
    if ui.button(crate::i18n::tr("+ Ajouter un département")).clicked() {
        let mut k = w.edit.departments.len() + 1;
        let mut name = "nouveau".to_string();
        while w.edit.departments.iter().any(|d| d.name == name) {
            name = format!("nouveau{k}");
            k += 1;
        }
        w.edit.departments.push(DeptDef {
            name: name.clone(),
            folder: name,
            code: String::new(),
            layout: Layout::Standard,
            loose_movies: false,
            role: Role::None,
            input: String::new(),
            pattern: String::new(),
        });
        c = true;
    }
    c
}

fn formats_section(w: &mut SettingsWin, ui: &mut egui::Ui) -> bool {
    let mut c = false;
    ui.label(RichText::new(crate::i18n::tr("Plates et formats")).strong());
    egui::Grid::new("pipe_formats").num_columns(2).spacing([16.0, 16.0]).show(ui, |ui| {
        grid_label(ui, crate::i18n::tr("Plate par défaut : ordre des sous-dossiers"));
        ui.vertical(|ui| {
            if ui.add(egui::TextEdit::singleline(&mut w.plate_groups).desired_width(420.0)).changed() {
                w.edit.plate_groups = w.plate_groups.split([',', ';']).map(|x| x.trim()).filter(|x| !x.is_empty()).map(|x| if x == ROOT_TOKEN { String::new() } else { x.to_string() }).collect();
                c = true;
            }
            ui.label(RichText::new(crate::tf!("dans le département de rôle Plate ; {ROOT_TOKEN} = versions rangées directement dans le département", "in the department with the Plate role; {ROOT_TOKEN} = versions stored directly in the department")).color(egui::Color32::from_gray(185)).size(11.5));
        });
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Extensions d'images"));
        if ui.add(egui::TextEdit::singleline(&mut w.img_ext).desired_width(420.0)).changed() {
            w.edit.image_ext = split(&w.img_ext);
            c = true;
        }
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Extensions de vidéos"));
        if ui.add(egui::TextEdit::singleline(&mut w.mov_ext).desired_width(420.0)).changed() {
            w.edit.movie_ext = split(&w.mov_ext);
            c = true;
        }
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Format préféré (si plusieurs)"));
        if ui.add(egui::TextEdit::singleline(&mut w.fmt_order).desired_width(420.0)).changed() {
            w.edit.format_order = split(&w.fmt_order);
            c = true;
        }
        ui.end_row();
    });
    c
}

fn test_section(w: &mut SettingsWin, ui: &mut egui::Ui) {
    ui.label(RichText::new(crate::i18n::tr("Tester la nomenclature")).strong());
    ui.horizontal_wrapped(|ui| {
        ui.label(crate::i18n::tr("Shot :"));
        ui.add(egui::TextEdit::singleline(&mut w.test_shot).desired_width(160.0));
        ui.label(crate::i18n::tr("Dossier de version :"));
        ui.add(egui::TextEdit::singleline(&mut w.test_name).desired_width(300.0));
    });
    let name = w.test_name.trim();
    if name.is_empty() {
        return;
    }
    let mut hits = vec![];
    for d in w.edit.departments.iter().filter(|d| d.layout != Layout::Free) {
        let pat = if d.pattern.trim().is_empty() { &w.edit.version_name } else { &d.pattern };
        if let Some(m) = compile_pattern(pat, &w.test_shot, d.code()).captures(name) {
            hits.push(crate::tf!(
                "{} : branche « {} », version {}{}",
                "{}: branch “{}”, version {}{}",
                d.name,
                m.branch,
                m.number,
                if m.nonstandard { crate::i18n::tr(" (séparateur non standard)") } else { "" }
            ));
        }
    }
    if hits.is_empty() {
        ui.colored_label(Color32::from_rgb(235, 90, 80), crate::i18n::tr("✘ ne correspond à aucun département (version hors nomenclature, ignorée sauf dans les départements avec sous-dossiers / libres)"));
    } else {
        for h in hits {
            ui.colored_label(Color32::from_rgb(80, 200, 120), format!("✔ {h}"));
        }
    }
}

// ------------------------------------------------ import / export

fn add_imported(w: &mut SettingsWin, path: &std::path::Path) {
    match pipeline::read_file(path) {
        Ok(mut p) => {
            if pipeline::current_profile_name(&p.name) == BUILTIN_NAME {
                p.name = crate::i18n::tr("Profil importé").into();
            }
            match pipeline::save_profile(&p) {
                Ok(_) => {
                    if let Some(i) = w.profiles.iter().position(|x| x.name == p.name) {
                        w.profiles[i] = p;
                        w.select(i);
                    } else {
                        w.profiles.push(p);
                        let i = w.profiles.len() - 1;
                        w.select(i);
                    }
                    w.msg = crate::i18n::tr("Profil importé : cliquez Appliquer pour l'utiliser.").into();
                }
                Err(e) => w.msg = crate::tf!("Import impossible : {e}", "Cannot import: {e}"),
            }
        }
        Err(e) => w.msg = e,
    }
}

fn do_export(w: &mut SettingsWin, path: &std::path::Path) {
    let path = if path.extension().is_none() { path.with_extension("json") } else { path.to_path_buf() };
    w.msg = match pipeline::write_file(&w.edit, &path) {
        Ok(()) => crate::tf!("Profil exporté : {}", "Profile exported: {}", path.display()),
        Err(e) => crate::tf!("Export impossible : {e}", "Cannot export: {e}"),
    };
}

#[cfg(windows)]
fn import_profile(w: &mut SettingsWin) {
    if let Some(f) = rfd::FileDialog::new()
        .set_title(crate::i18n::tr("Importer un profil pipeline"))
        .add_filter(crate::i18n::tr("Profil CheckMate"), &["json"])
        .pick_file()
    {
        add_imported(w, &f);
    }
}
#[cfg(not(windows))]
fn import_profile(w: &mut SettingsWin) {
    w.path_prompt = Some((0, String::new()));
}
#[cfg(windows)]
fn export_profile(w: &mut SettingsWin) {
    let name = format!("{}.json", w.edit.name.replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_"));
    if let Some(f) = rfd::FileDialog::new()
        .set_title(crate::i18n::tr("Exporter le profil pipeline"))
        .set_file_name(name)
        .add_filter(crate::i18n::tr("Profil CheckMate"), &["json"])
        .save_file()
    {
        do_export(w, &f);
    }
}
#[cfg(not(windows))]
fn export_profile(w: &mut SettingsWin) {
    w.path_prompt = Some((1, String::new()));
}

fn path_prompt(_app: &mut App, w: &mut SettingsWin, ctx: &egui::Context) {
    let Some((kind, mut text)) = w.path_prompt.take() else { return };
    let mut keep = true;
    let mut ok = false;
    let win = egui::Window::new(crate::ui::win_title(if kind == 0 {
        crate::i18n::tr("Importer un profil (.json)")
    } else {
        crate::i18n::tr("Exporter le profil (.json)")
    }))
    .collapsible(false)
    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]);
    crate::ui::show_win(ctx, win, |ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(420.0));
        let enter = (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            ok = ui.button("OK").clicked() || enter;
            if ui.button(crate::i18n::tr("Annuler")).clicked() {
                keep = false;
            }
        });
    });
    if ok {
        let p = PathBuf::from(text.trim().trim_matches('"'));
        if kind == 0 {
            add_imported(w, &p);
        } else {
            do_export(w, &p);
        }
    } else if keep {
        w.path_prompt = Some((kind, text));
    }
}
