//! Menu bar and file / folder pickers.

use super::theme::Tip as _;
use super::*;

// ====================================================================== menus
pub(super) fn menu_bar(app: &mut App, ui: &mut egui::Ui) {
    use crate::i18n::tr;
    let r = ui.max_rect();
    let b = egui::UiBuilder::new().id_salt("menus").max_rect(r.with_min_x(r.left() + 4.0));
    let b = b.layout(egui::Layout::left_to_right(egui::Align::Center));
    ui.scope_builder(b, |ui| {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.spacing_mut().interact_size.y = 22.0;
            ui.spacing_mut().button_padding = vec2(8.0, 2.0);
            ui.menu_button(tr("Fichier"), |ui| file_menu(app, ui));
            ui.menu_button("Cache", |ui| cache_menu(app, ui));
            ui.menu_button(tr("Affichage"), |ui| view_menu_bar(app, ui));
            ui.menu_button(tr("Aide"), |ui| help_menu(app, ui));
            ui.add_space(8.0);
            crate::updater_ui::menu_bar_button(app, ui);
        });
    });
    assemble::workspace_menu(app, ui, r);
}

fn file_menu(app: &mut App, ui: &mut egui::Ui) {
    use crate::i18n::tr;
    theme::menu(ui, 290.0);
    let tip = tr("Ajouter un projet, régler ses sous-dossiers, ses départements et la nomenclature des versions");
    if theme::item(ui, "folder", tr("Projets…"), "").tip(tip).clicked() {
        app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 1));
    }
    if theme::item(ui, "folder-open", tr("Ouvrir une séquence / un QuickTime hors projet…"), "").clicked() {
        pick_file(app);
    }
    theme::menu_line(ui);
    if theme::item(ui, "export", tr("Exporter la review…"), "").clicked() {
        pick_export(app);
    }
    theme::menu_line(ui);
    if theme::item(ui, "gear", tr("Réglages…"), &app.hotkeys.text(&HK_SETTINGS)).clicked() {
        app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 2));
    }
    theme::menu_line(ui);
    if theme::item(ui, "", tr("Quitter"), "").clicked() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

fn cache_menu(app: &mut App, ui: &mut egui::Ui) {
    use crate::i18n::tr;
    theme::menu(ui, 270.0);
    if theme::item(ui, "database", tr("Taille du cache…"), "").clicked() {
        app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 0));
    }
    if theme::item(ui, "trash", tr("Vider le cache"), "").clicked() {
        app.cache.clear();
        app.view.shown = [None, None];
        app.request();
    }
    let tip = tr("Images EXR gardées en 8 bits déjà converties pour l'écran : environ deux fois moins de mémoire.\nChanger d'Entrée, de View ou d'Écran recharge alors les images ; le chargement demande plus de calcul.\nLa pipette continue de lire la valeur source dans le fichier.");
    if theme::item_check(ui, app.cache_8bit, tr("Cache 8 bits (moins de mémoire)"), "").tip(tip).clicked() {
        app.set_cache_8bit(!app.cache_8bit);
    }
    theme::menu_line(ui);
    if theme::item(ui, "", tr("Diagnostic de vitesse (réseau / décodage)…"), "").clicked() {
        app.speed_diagnostic();
    }
}

fn view_menu_bar(app: &mut App, ui: &mut egui::Ui) {
    use crate::i18n::tr;
    theme::menu(ui, 218.0);
    let l = &mut app.layout;
    if theme::item_check(ui, l.show_browser, tr("Navigateur projet"), "").clicked() {
        l.show_browser = !l.show_browser;
    }
    if theme::item_check(ui, l.show_notes, tr("Notes de review"), "").clicked() {
        l.show_notes = !l.show_notes;
    }
    if theme::item_check(ui, l.show_annot_bar, tr("Outils"), "").clicked() {
        l.show_annot_bar = !l.show_annot_bar;
        app.settings.set("view/annot_bar", app.layout.show_annot_bar);
    }
    if theme::item_check(ui, app.view.hud, tr("Infos à l'écran"), &app.hotkeys.text(&HK_HUD)).clicked() {
        app.view.hud = !app.view.hud;
        if app.view.hud {
            app.view.hud_info = true;
        }
    }
    // tools hidden: their full screen and channels buttons are found here
    if !app.layout.show_annot_bar {
        theme::menu_line(ui);
        if theme::item(ui, "full", tr("Viewer en plein écran"), &app.hotkeys.text(&HK_FULL_VIEWER)).clicked() {
            app.set_viewer_full(&ui.ctx().clone(), true);
        }
        theme::heading(ui, None, tr("Canaux affichés"));
        channel_items(app, ui);
    }
}

fn help_menu(app: &mut App, ui: &mut egui::Ui) {
    use crate::i18n::tr;
    theme::menu(ui, 240.0);
    if theme::item(ui, "keyboard", tr("Raccourcis clavier"), "").clicked() {
        app.show_help = true;
    }
    if theme::item(ui, "download-simple", tr("Rechercher une mise à jour…"), "").clicked() {
        crate::updater_ui::check_from_menu(app, &ui.ctx().clone());
    }
    let tip = tr("Essayer la version d'une PR en cours, à côté de la version installée");
    if theme::item(ui, "git-branch", tr("Builds de dev…"), "").tip(tip).clicked() {
        crate::dev_builds_ui::open(app, &ui.ctx().clone());
    }
    if theme::item(ui, "info", &crate::tf!("À propos de {APP_NAME}", "About {APP_NAME}"), "").clicked() {
        app.dialog = Some(crate::app::Dialog {
            title: APP_NAME.into(),
            body: crate::tf!("{APP_NAME} {}\nRevue des sorties par département.\n\nCouleur : {} (ACES 2.0, précalculé)\nRendu : carte graphique (wgpu)\nVidéo : ffmpeg {}", "{APP_NAME} {}\nReview of department outputs.\n\nColour: {} (ACES 2.0, pre-baked)\nRendering: graphics card (wgpu)\nVideo: ffmpeg {}",
                crate::dev_builds_ui::version_label(),
                config().config_name,
                if crate::movie::tool("ffmpeg").is_some() { crate::i18n::tr("trouvé") } else { "introuvable" }
            ),
        });
    }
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
