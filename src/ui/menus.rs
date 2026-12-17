//! Menu bar and file / folder pickers.

use super::*;

// ====================================================================== menus
pub(super) fn menu_bar(app: &mut App, ui: &mut egui::Ui) {
    egui::MenuBar::new().ui(ui, |ui| {
        ui.menu_button(crate::i18n::tr("Fichier"), |ui| {
            if ui.button(crate::i18n::tr("Ouvrir un projet…")).clicked() {
                pick_root(app);
            }
            if ui.button(crate::i18n::tr("Ouvrir une séquence / un QuickTime hors projet…")).clicked() {
                pick_file(app);
            }
            ui.separator();
            if ui.button(crate::i18n::tr("Exporter la review…")).clicked() {
                pick_export(app);
            }
            ui.separator();
            if ui.button(app.hotkeys.tip(crate::i18n::tr("Réglages…"), &HK_SETTINGS)).clicked() {
                app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 2));
            }
            if ui.button(crate::i18n::tr("Pipeline du projet…")).on_hover_text(crate::i18n::tr("Arborescence, départements, nomenclature des versions")).clicked() {
                app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 1));
            }
            ui.separator();
            if ui.button(crate::i18n::tr("Quitter")).clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        });
        ui.menu_button("Cache", |ui| {
            if ui.button(crate::i18n::tr("Taille du cache…")).clicked() {
                app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 0));
            }
            if ui.button(crate::i18n::tr("Vider le cache")).clicked() {
                app.cache.clear();
                app.view.shown = [None, None];
                app.request();
            }
            let mut b8 = app.cache_8bit;
            if ui
                .checkbox(&mut b8, crate::i18n::tr("Cache 8 bits (moins de mémoire)"))
                .on_hover_text(crate::i18n::tr("Images EXR gardées en 8 bits déjà converties pour l'écran : environ deux fois moins de mémoire.\nChanger d'Entrée, de View ou d'Écran recharge alors les images ; le chargement demande plus de calcul.\nLa pipette continue de lire la valeur source dans le fichier."))
                .changed()
            {
                app.set_cache_8bit(b8);
            }
            ui.separator();
            if ui.button(crate::i18n::tr("Diagnostic de vitesse (réseau / décodage)…")).clicked() {
                app.speed_diagnostic();
            }
        });
        ui.menu_button(crate::i18n::tr("Affichage"), |ui| {
            ui.checkbox(&mut app.layout.show_browser, crate::i18n::tr("Navigateur projet"));
            ui.checkbox(&mut app.layout.show_notes, crate::i18n::tr("Notes de review"));
            if ui.checkbox(&mut app.layout.show_annot_bar, crate::i18n::tr("Outils")).changed() {
                app.settings.set("view/annot_bar", app.layout.show_annot_bar);
            }
            let tip = app.hotkeys.tip(crate::i18n::tr("Infos à l'écran"), &HK_HUD);
            if ui.checkbox(&mut app.view.hud, tip).changed() && app.view.hud {
                app.view.hud_info = true;
            }
        });
        ui.menu_button(crate::i18n::tr("Aide"), |ui| {
            if ui.button(crate::i18n::tr("Raccourcis clavier")).clicked() {
                app.show_help = true;
            }
            #[cfg(feature = "online")]
            if ui.button(crate::i18n::tr("Rechercher une mise à jour…")).clicked() {
                crate::updater_ui::check_from_menu(app, &ui.ctx().clone());
            }
            #[cfg(feature = "online")]
            if ui.button(crate::i18n::tr("Builds de dev…")).on_hover_text(crate::i18n::tr("Essayer la version d'une PR en cours, à côté de la version installée")).clicked() {
                crate::dev_builds_ui::open(app, &ui.ctx().clone());
            }
            if ui.button(crate::tf!("À propos de {APP_NAME}", "About {APP_NAME}")).clicked() {
                app.dialog = Some(crate::app::Dialog {
                    title: APP_NAME.into(),
                    body: crate::tf!("{APP_NAME} {}\nRevue des sorties par département.\n\nCouleur : {} (ACES 2.0, précalculé)\nRendu : carte graphique (wgpu)\nVidéo : ffmpeg {}", "{APP_NAME} {}\nReview of department outputs.\n\nColour: {} (ACES 2.0, pre-baked)\nRendering: graphics card (wgpu)\nVideo: ffmpeg {}",
                        crate::version_label(),
                        config().config_name,
                        if crate::movie::tool("ffmpeg").is_some() { crate::i18n::tr("trouvé") } else { "introuvable" }
                    ),
                });
            }
        });
        #[cfg(feature = "online")]
        crate::updater_ui::menu_bar_button(app, ui);
    });
}

#[cfg(windows)]
pub(super) fn pick_root(app: &mut App) {
    if let Some(d) = rfd::FileDialog::new().set_title("Dossier projet").pick_folder() {
        app.browser.root_text = d.to_string_lossy().to_string();
        app.scan_root();
    }
}
#[cfg(not(windows))]
pub(super) fn pick_root(app: &mut App) {
    app.root_prompt = Some(app.browser.root_text.clone());
}
#[cfg(windows)]
pub(super) fn pick_file(app: &mut App) {
    if let Some(f) = rfd::FileDialog::new()
        .set_title(crate::i18n::tr("Ouvrir une image de séquence ou un QuickTime"))
        .add_filter(
            crate::i18n::tr("Images / vidéos"),
            &["exr", "hdr", "jpg", "jpeg", "png", "tif", "tiff", "webp", "mov", "mp4", "m4v", "avi", "mkv", "mxf"],
        )
        .pick_file()
    {
        app.defer(crate::app::Deferred::OpenFile(f));
    }
}
#[cfg(not(windows))]
pub(super) fn pick_file(app: &mut App) {
    app.file_prompt = Some(String::new());
}
pub(super) fn pick_export(app: &mut App) {
    if app.a.is_none() {
        app.warn(crate::i18n::tr("Chargez d'abord une version."));
        return;
    }
    #[cfg(windows)]
    {
        if let Some(d) =
            rfd::FileDialog::new().set_title(crate::i18n::tr("Dossier d'export de la review")).pick_folder()
        {
            app.export_review(&d);
        }
    }
    #[cfg(not(windows))]
    {
        app.export_prompt = Some(String::new());
    }
}
