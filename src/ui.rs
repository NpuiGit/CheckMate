//! Interface : menus, navigateur, en-tête A/B, barre de comparaison, viewer, barre de lecture, notes.

use crate::annotations::{color_hex, parse_color, Shape};
use crate::app::{App, Mode, Selection, APP_NAME, MODES, OVERLAY_STYLES, VERSION};
use crate::color::config;
use crate::gpu::{DrawParams, SlotDraw, ViewerCallback};
use crate::icons;
use crate::pipeline;
use crate::scanner::{self, SeqKind, Sequence, Status, Version};
use eframe::egui_wgpu;
use egui::{
    pos2, vec2, Align2, Color32, FontFamily, FontId, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};
use std::sync::Arc;

const BG: Color32 = Color32::from_rgb(24, 24, 26);
const OK_C: Color32 = Color32::from_rgb(90, 200, 110);
const WARN_C: Color32 = Color32::from_rgb(255, 170, 40);
const ERR_C: Color32 = Color32::from_rgb(240, 70, 70);
const UNK_C: Color32 = Color32::from_rgb(140, 140, 140);
pub(crate) const A_C: Color32 = Color32::from_rgb(90, 200, 120);
pub(crate) const B_C: Color32 = Color32::from_rgb(80, 150, 230);
const SEP: f32 = 4.0;

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

fn status_color(s: Status) -> Color32 {
    match s {
        Status::Ok => OK_C,
        Status::Warn => WARN_C,
        Status::Error => ERR_C,
        Status::Unknown => UNK_C,
    }
}

// ====================================================================== entrée
pub fn draw(app: &mut App, ui: &mut egui::Ui) {
    app.poll_background();
    if app.restore_pending && !app.shots.is_empty() {
        app.restore_session();
    }
    app.tick();
    drag_out(app, &ui.ctx().clone());
    drag_choice(app, &ui.ctx().clone());
    let errs: Vec<String> = std::mem::take(&mut *app.copy_errors.lock());
    if let Some(e) = errs.into_iter().last() {
        app.warn(e);
    }
    app.update_audio();
    app.refresh_timeline();
    if let Some(t) = app.note_dirty {
        if t.elapsed().as_secs_f32() > 0.8 {
            app.save_note();
        }
    }
    let title = if app.last_title.is_empty() { format!("{APP_NAME} {VERSION}") } else { app.last_title.clone() };
    // n'envoyer le titre que s'il change : chaque commande de fenêtre force une nouvelle image
    let tid = egui::Id::unique("win_title");
    if ui.data(|d| d.get_temp::<String>(tid)).as_deref() != Some(title.as_str()) {
        ui.data_mut(|d| d.insert_temp(tid, title.clone()));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title));
    }
    dropped_files(app, ui);
    // interface prioritaire : les lecteurs du cache ralentissent pendant les clics / touches / molette
    let busy = ui.input(|i| {
        i.pointer.any_down()
            || !i.events.is_empty()
                && i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Key { .. } | egui::Event::MouseWheel { .. } | egui::Event::PointerButton { .. }
                    )
                })
    });
    if busy {
        app.cache.ui_activity();
    }
    shortcuts(app, ui);

    let full = app.viewer_full;
    if !full {
        egui::Panel::top("menu").show(ui, |ui| menu_bar(app, ui));
        egui::Panel::top("header").show(ui, |ui| header(app, ui));
    } else {
        // cadres A / B masqués : pas de zone de dépôt fantôme
        app.a_drop_rect = None;
        app.b_drop_rect = None;
    }
    // géométrie de la fenêtre, mémorisée à la fermeture (pas celle du plein écran)
    let (outer, inner, maxi) =
        ui.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect, i.viewport().maximized.unwrap_or(false)));
    if let (Some(o), Some(r), false) = (outer, inner, full) {
        app.win_geom = Some(([o.min.x, o.min.y], [r.width(), r.height()], maxi));
    }
    // disposition enregistrée aussi en cours de route (toutes les 3 s si elle a changé), pas seulement à la fermeture
    let lid = egui::Id::unique("layout_saved_at");
    let now = ui.input(|i| i.time);
    let last: f64 = ui.data(|d| d.get_temp(lid)).unwrap_or(0.0);
    if now - last > 3.0 && !ui.input(|i| i.pointer.any_down()) {
        ui.data_mut(|d| d.insert_temp(lid, now));
        app.save_layout();
    }
    if app.show_browser && !full {
        let bw = app.browser_w;
        let r = egui::Panel::left("browser")
            .resizable(true)
            .default_size(bw)
            .min_size(220.0)
            .show(ui, |ui| browser(app, ui));
        app.browser_w = r.response.rect.width();
    }
    if app.show_notes && !full {
        let nw = app.notes_w;
        let r = egui::Panel::right("notes")
            .resizable(true)
            .default_size(nw)
            .min_size(180.0)
            .show(ui, |ui| notes_panel(app, ui));
        app.notes_w = r.response.rect.width();
    }
    if !full {
        egui::Panel::bottom("transport").show(ui, |ui| transport(app, ui));
    }
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG)).show(ui, |ui| {
        // boutons de comparaison alignés sur le bord gauche du viewer
        if !full {
            egui::Panel::top("compare")
                .frame(
                    egui::Frame::side_top_panel(&ui.ctx().global_style()).inner_margin(egui::Margin::symmetric(6, 2)),
                )
                .show(ui, |ui| compare_row(app, ui));
        }
        if app.show_annot_bar && !full {
            egui::Panel::right("annot_bar")
                .exact_size(44.0)
                .frame(egui::Frame::NONE.fill(Color32::from_rgb(30, 31, 36)).inner_margin(4.0))
                .show(ui, |ui| annot_bar(app, ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(BG)).show(ui, |ui| viewer(app, ui));
    });
    if full {
        full_exit_button(app, ui.ctx());
    }
    dialogs(app, ui);
    crate::settings_ui::show(app, &ui.ctx().clone());
    crate::export_ui::show(app, &ui.ctx().clone());
    crate::scopes::window(app, &ui.ctx().clone());
    toast(app, ui.ctx());
    if app.playing || app.waiting {
        ui.ctx().request_repaint();
    } else if app.a.is_some() && app.loading {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(30));
    }
}

/// Position de la souris dans la fenêtre pendant un glisser-déposer de fichiers.
/// Sous Windows, la fenêtre ne reçoit pas les mouvements de la souris pendant le glisser : on lit le curseur du système.
fn drop_pos(ctx: &egui::Context) -> Option<Pos2> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut pt = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut pt) } != 0 {
            if let Some(inner) = ctx.input(|i| i.viewport().inner_rect) {
                let ppp = ctx.pixels_per_point();
                return Some(pos2(pt.x as f32 / ppp, pt.y as f32 / ppp) - inner.min.to_vec2());
            }
        }
    }
    ctx.input(|i| i.pointer.latest_pos())
}

fn dropped_files(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    // zone de dépôt « B » : le cadre B de l'en-tête (et le bouton B), seulement si A est chargée
    let b_zone = app.b_drop_rect.filter(|_| app.a.is_some());
    // zone « A » : le cadre A, pour remplacer A en gardant B
    let a_zone = app.a_drop_rect.filter(|_| app.a.is_some());
    let files: Vec<std::path::PathBuf> = ui.input(|i| {
        i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect()
    });
    if !files.is_empty() {
        let pos = drop_pos(&ctx);
        let on_b = files.len() == 1 && b_zone.zip(pos).map(|(z, p)| z.contains(p)).unwrap_or(false);
        let on_a = files.len() == 1 && a_zone.zip(pos).map(|(z, p)| z.contains(p)).unwrap_or(false);
        if on_b {
            app.defer(crate::app::Deferred::OpenDroppedB(files[0].clone()));
        } else if on_a {
            app.defer(crate::app::Deferred::OpenDroppedA(files[0].clone()));
        } else {
            app.defer(crate::app::Deferred::OpenDropped(files));
        }
    }
    // survol pendant le glisser : indication de ce qui va se passer
    let n = ui.input(|i| i.raw.hovered_files.len());
    if n > 0 {
        let r = ctx.content_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop_hint")));
        let pos = drop_pos(&ctx);
        let over_b = n == 1 && b_zone.zip(pos).map(|(z, p)| z.contains(p)).unwrap_or(false);
        let over_a = n == 1 && !over_b && a_zone.zip(pos).map(|(z, p)| z.contains(p)).unwrap_or(false);
        p.rect_filled(r, 0.0, Color32::from_black_alpha(150));
        if let Some(z) = a_zone.filter(|_| n == 1) {
            p.rect(
                z.expand(3.0),
                6.0,
                if over_a { A_C.gamma_multiply(0.55) } else { Color32::from_black_alpha(120) },
                Stroke::new(2.5, A_C),
                egui::StrokeKind::Outside,
            );
            p.text(
                z.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Déposer ici → A"),
                FontId::proportional(16.0),
                Color32::WHITE,
            );
        }
        if let Some(z) = b_zone.filter(|_| n == 1) {
            // cible B visible au-dessus du voile
            p.rect(
                z.expand(3.0),
                6.0,
                if over_b { B_C.gamma_multiply(0.55) } else { Color32::from_black_alpha(120) },
                Stroke::new(2.5, B_C),
                egui::StrokeKind::Outside,
            );
            p.text(
                z.center(),
                Align2::CENTER_CENTER,
                crate::i18n::tr("Déposer ici → B"),
                FontId::proportional(16.0),
                Color32::WHITE,
            );
        }
        if !over_b && !over_a {
            p.rect_stroke(
                r.shrink(12.0),
                8.0,
                Stroke::new(3.0, Color32::from_rgb(30, 123, 242)),
                egui::StrokeKind::Inside,
            );
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
        let t = if over_b {
            crate::i18n::tr("Déposer : le média s'ouvre en B (A reste en place)")
        } else if over_a {
            crate::i18n::tr("Déposer : le média remplace A (B reste en place)")
        } else if n > 1 {
            crate::i18n::tr("Déposer : le 1er média s'ouvre en A, le 2e en B")
        } else {
            crate::i18n::tr("Déposer : média ou dossier d'images → A, dossier projet → navigateur projet")
        };
        p.text(r.center(), Align2::CENTER_CENTER, t, FontId::proportional(20.0), Color32::WHITE);
    }
}

// ====================================================================== plein écran
/// Entre dans le viewer plein écran (fenêtre en plein écran, panneaux et barres masqués) ou en sort.
pub fn set_viewer_full(app: &mut App, ctx: &egui::Context, on: bool) {
    if app.viewer_full == on {
        return;
    }
    app.viewer_full = on;
    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
}

/// En plein écran : bouton de sortie en haut à droite, visible quand la souris approche du haut de l'écran.
fn full_exit_button(app: &mut App, ctx: &egui::Context) {
    let r = ctx.content_rect();
    let near = ctx.input(|i| i.pointer.latest_pos()).map(|p| p.y < r.top() + 60.0 && r.contains(p)).unwrap_or(false);
    if !near {
        return;
    }
    egui::Area::new(egui::Id::unique("full_exit"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(r.right() - 48.0, r.top() + 10.0))
        .show(ctx, |ui| {
            if icons::button(
                ui,
                "full_exit",
                vec2(36.0, 28.0),
                false,
                crate::i18n::tr("Quitter le plein écran (Ctrl+F, Échap)"),
            )
            .clicked()
            {
                set_viewer_full(app, ctx, false);
            }
        });
}

// ====================================================================== raccourcis
fn shortcuts(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let pressed = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
    if pressed(Key::Comma, Modifiers::COMMAND) && app.settings_win.is_none() {
        app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 2));
    }
    if ctx.egui_wants_keyboard_input() || app.text_prompt.is_some() || app.settings_win.is_some() {
        return;
    }
    let none = Modifiers::NONE;
    if pressed(Key::F, Modifiers::COMMAND) {
        let on = !app.viewer_full;
        set_viewer_full(app, &ctx, on);
    }
    if pressed(Key::Space, none) {
        app.toggle_play();
    }
    if pressed(Key::ArrowRight, Modifiers::SHIFT) {
        app.step(10);
    }
    if pressed(Key::ArrowLeft, Modifiers::SHIFT) {
        app.step(-10);
    }
    if pressed(Key::ArrowRight, none) {
        app.step(1);
    }
    if pressed(Key::ArrowLeft, none) {
        app.step(-1);
    }
    if pressed(Key::Home, none) {
        app.stop();
        let lo = app.lo();
        app.set_frame(lo);
    }
    if pressed(Key::End, none) {
        app.stop();
        let hi = app.hi();
        app.set_frame(hi);
    }
    if pressed(Key::X, Modifiers::ALT) {
        app.inp = None;
        app.out = None;
        app.request();
    }
    if pressed(Key::Z, Modifiers::COMMAND) {
        app.undo_shape();
    }
    // Ctrl+C : copier l'image affichée (egui transmet Ctrl+C comme événement « Copy », pas comme touche).
    // Ignoré quand un champ texte a le focus (retour plus haut) : le texte sélectionné est copié normalement.
    let copy = ctx.input_mut(|i| {
        let n = i.events.len();
        i.events.retain(|e| !matches!(e, egui::Event::Copy));
        i.events.len() != n
    }) || pressed(Key::C, Modifiers::COMMAND);
    if copy && app.a.is_some() {
        crate::export::copy_view(app, &ctx);
    }
    for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].into_iter().enumerate() {
        if pressed(k, Modifiers::COMMAND) {
            app.set_mode(MODES[i].0);
        }
    }
    if pressed(Key::I, none) {
        app.inp = Some(app.frame);
        if app.out.map(|o| o < app.frame).unwrap_or(false) {
            app.out = None;
        }
        app.request();
    }
    if pressed(Key::O, none) {
        app.out = Some(app.frame);
        if app.inp.map(|i| i > app.frame).unwrap_or(false) {
            app.inp = None;
        }
        app.request();
    }
    if pressed(Key::P, none) {
        app.probe_on = !app.probe_on;
        app.probe_text.clear();
    }
    if pressed(Key::F, none) {
        app.need_fit = true;
    }
    if pressed(Key::Num1, none) {
        zoom_center(app, 1.0);
    }
    if pressed(Key::Num2, none) {
        zoom_center(app, 2.0);
    }
    if pressed(Key::H, none) {
        // tout -> n° de frame seul -> rien -> tout
        if app.hud && app.hud_info {
            app.hud_info = false;
        } else if app.hud {
            app.hud = false;
        } else {
            app.hud = true;
            app.hud_info = true;
        }
    }
    if pressed(Key::Escape, none) {
        // Échap : d'abord quitter l'outil d'annotation, puis le plein écran
        if app.tool.is_none() && app.draft.is_none() {
            set_viewer_full(app, &ctx, false);
        }
        app.tool = None;
        app.draft = None;
    }
    if pressed(Key::A, none) {
        // A : bascule image (RVB) <-> alpha seul
        // A : RVB -> A -> damier -> RVB
        app.view_chan = match app.view_chan {
            8 => 16,
            16 => 0,
            _ => 8,
        };
    }
    for (k, t) in [(Key::E, "ellipse"), (Key::R, "rect"), (Key::W, "arrow"), (Key::D, "free"), (Key::T, "text")] {
        if pressed(k, none) {
            app.tool = Some(t);
            if t == "rect" || t == "ellipse" || t == "arrow" || t == "text" {
                app.shape_kind = t;
            }
        }
    }
    if pressed(Key::OpenBracket, none) {
        app.jump_annot(-1);
    }
    if pressed(Key::CloseBracket, none) {
        app.jump_annot(1);
    }
    if pressed(Key::ArrowUp, none) {
        app.cycle_b(1);
    }
    if pressed(Key::ArrowDown, none) {
        app.cycle_b(-1);
    }
}

fn zoom_center(app: &mut App, z: f32) {
    // zoom autour du centre de la vue : le centre de l'image affichée reste au centre
    let k = z / app.zoom.max(1e-6);
    app.pan *= k;
    app.zoom = z;
    app.fit_auto = false;
}

// ====================================================================== menus
fn menu_bar(app: &mut App, ui: &mut egui::Ui) {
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
            if ui.button(crate::i18n::tr("Réglages…  (Ctrl+,)")).clicked() {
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
                app.shown = [None, None];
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
            ui.checkbox(&mut app.show_browser, crate::i18n::tr("Navigateur projet"));
            ui.checkbox(&mut app.show_notes, crate::i18n::tr("Notes de review"));
            if ui.checkbox(&mut app.show_annot_bar, crate::i18n::tr("Outils d'annotation")).changed() {
                app.settings.set("view/annot_bar", app.show_annot_bar);
            }
            if ui.checkbox(&mut app.hud, crate::i18n::tr("Infos à l'écran (H)")).changed() && app.hud {
                app.hud_info = true;
            }
        });
        ui.menu_button(crate::i18n::tr("Aide"), |ui| {
            if ui.button(crate::i18n::tr("Raccourcis clavier")).clicked() {
                app.show_help = true;
            }
            if ui.button(crate::tf!("À propos de {APP_NAME}", "About {APP_NAME}")).clicked() {
                app.dialog = Some(crate::app::Dialog {
                    title: APP_NAME.into(),
                    body: crate::tf!("{APP_NAME} {VERSION}\nRevue des sorties par département.\n\nCouleur : {} (ACES 2.0, précalculé)\nRendu : carte graphique (wgpu)\nVidéo : ffmpeg {}", "{APP_NAME} {VERSION}\nReview of department outputs.\n\nColour: {} (ACES 2.0, pre-baked)\nRendering: graphics card (wgpu)\nVideo: ffmpeg {}",
                        config().config_name,
                        if crate::movie::tool("ffmpeg").is_some() { crate::i18n::tr("trouvé") } else { "introuvable" }
                    ),
                });
            }
        });
    });
}

#[cfg(windows)]
fn pick_root(app: &mut App) {
    if let Some(d) = rfd::FileDialog::new().set_title("Dossier projet").pick_folder() {
        app.root_text = d.to_string_lossy().to_string();
        app.scan_root();
    }
}
#[cfg(not(windows))]
fn pick_root(app: &mut App) {
    app.root_prompt = Some(app.root_text.clone());
}
#[cfg(windows)]
fn pick_file(app: &mut App) {
    if let Some(f) = rfd::FileDialog::new()
        .set_title(crate::i18n::tr("Ouvrir une image de séquence ou un QuickTime"))
        .add_filter(
            crate::i18n::tr("Images / vidéos"),
            &["exr", "jpg", "jpeg", "png", "tif", "tiff", "mov", "mp4", "m4v", "avi", "mkv", "mxf"],
        )
        .pick_file()
    {
        app.defer(crate::app::Deferred::OpenFile(f));
    }
}
#[cfg(not(windows))]
fn pick_file(app: &mut App) {
    app.file_prompt = Some(String::new());
}
fn pick_export(app: &mut App) {
    if app.a.is_none() {
        app.warn(crate::i18n::tr("Chargez d'abord une version."));
        return;
    }
    #[cfg(windows)]
    {
        if let Some(d) = rfd::FileDialog::new().set_title("Dossier d'export de la review").pick_folder() {
            crate::export::export_review(app, &d);
        }
    }
    #[cfg(not(windows))]
    {
        app.export_prompt = Some(String::new());
    }
}

// ====================================================================== navigateur
enum Row {
    Shot(String),
    Info(String, Color32),
    Dept(String, String, usize),
    Group(String, String, String, usize),
    Version(String, String, f32),
    Ignored(String, String, usize),
    IgnoredItem(String),
}

fn browser(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let w = ui.available_width() - 64.0;
        let r = ui.add(
            egui::TextEdit::singleline(&mut app.root_text)
                .desired_width(w)
                .hint_text(r"\\stock-05.mtc.wtf\cg-pub\lexus_sketch"),
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            app.scan_root();
        }
        if ui.button("…").on_hover_text(crate::i18n::tr("Choisir le dossier projet")).clicked() {
            pick_root(app);
        }
        if ui.button("⟳").on_hover_text(crate::i18n::tr("Rescanner")).clicked() {
            app.scan_root();
        }
    });
    ui.horizontal(|ui| {
        // même hauteur que les boutons A / B
        let h: f32 = ui.data(|d| d.get_temp(egui::Id::unique("hdrH"))).unwrap_or(SLOT_H + 7.0);
        let w = ui.available_width() - h - 14.0;
        ui.add(
            egui::TextEdit::singleline(&mut app.filter_text)
                .desired_width(w)
                .min_size(vec2(w, h))
                .align(egui::Align2::LEFT_CENTER)
                .hint_text(crate::i18n::tr("Filtrer les shots… (ex. 20 → 0020, 0120)")),
        );
        dept_filter_button(app, ui);
    });
    ui.add_space(2.0);
    let rows = build_rows(app);
    let details_h = if matches!(app.selected, Some(Selection::Version(..))) { 170.0 } else { 0.0 };
    let tree_h = (ui.available_height() - details_h).max(80.0);
    let row_h = 20.0;
    let sel_idx = if app.scroll_to_selected {
        rows.iter().position(|r| matches!((r, &app.selected), (Row::Version(s, k, _), Some(Selection::Version(s2, k2))) if s == s2 && k == k2))
    } else {
        None
    };
    let mut sa = egui::ScrollArea::vertical().id_salt("tree").max_height(tree_h).auto_shrink([false, false]);
    if let Some(i) = sel_idx {
        sa = sa.vertical_scroll_offset((i as f32 * row_h - tree_h / 3.0).max(0.0));
        app.scroll_to_selected = false;
    }
    let mut actions: Vec<TreeAction> = vec![];
    sa.show_rows(ui, row_h, rows.len(), |ui, range| {
        for i in range {
            tree_row(app, ui, &rows[i], row_h, &mut actions);
        }
    });
    for a in actions {
        apply_tree_action(app, a);
    }
    if let Some(Selection::Version(s, k)) = app.selected.clone() {
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("details")
            .auto_shrink([false, false])
            .show(ui, |ui| details(app, ui, &s, &k));
    }
}

fn dept_filter_button(app: &mut App, ui: &mut egui::Ui) {
    let h: f32 = ui.data(|d| d.get_temp(egui::Id::unique("hdrH"))).unwrap_or(SLOT_H + 7.0);
    let r = icons::button(
        ui,
        "funnel",
        vec2(h + 4.0, h),
        app.filter_active,
        crate::i18n::tr("Filtre par département.\nClic : activer / éteindre ; clic droit : choisir les départements."),
    );
    if r.clicked() {
        app.filter_active = !app.filter_active;
        app.settings.set("filter/active", app.filter_active);
    }
    menu_mark(ui, r.rect);
    // le menu reste ouvert pendant qu'on coche plusieurs départements (fermeture : clic à l'extérieur)
    egui::Popup::context_menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.label(RichText::new(crate::i18n::tr("Départements affichés")).strong());
        ui.separator();
        for d in pipeline::current().dept_names() {
            let mut on = app.dept_filter.contains(&d);
            if ui.checkbox(&mut on, &d).changed() {
                if on {
                    app.dept_filter.insert(d.clone());
                } else {
                    app.dept_filter.remove(&d);
                }
                app.filter_active = true;
                save_filter(app);
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Tout")).clicked() {
                app.dept_filter = pipeline::current().dept_names().into_iter().collect();
                save_filter(app);
            }
            if ui.button(crate::i18n::tr("Aucun")).clicked() {
                app.dept_filter.clear();
                app.filter_active = true;
                save_filter(app);
            }
        });
    });
}

pub fn save_filter(app: &mut App) {
    let names = pipeline::current().dept_names();
    let v = if names.iter().all(|d| app.dept_filter.contains(d)) {
        "__all__".to_string()
    } else {
        names.iter().filter(|d| app.dept_filter.contains(*d)).cloned().collect::<Vec<_>>().join(",")
    };
    app.settings.set("filter/depts", v);
    app.settings.set("filter/known", names.join(","));
    app.settings.set("filter/active", app.filter_active);
    app.settings.save();
}

fn build_rows(app: &App) -> Vec<Row> {
    let mut rows = vec![];
    if app.shots.is_empty() {
        let msg = if app.shots_msg.is_empty() {
            crate::i18n::tr("Choisissez le dossier projet (Fichier > Ouvrir un projet).")
        } else {
            &app.shots_msg
        };
        rows.push(Row::Info(msg.to_string(), UNK_C));
        return rows;
    }
    for s in &app.shots {
        if !scanner::shot_matches(&s.name, &app.filter_text) {
            continue;
        }
        rows.push(Row::Shot(s.name.clone()));
        if !app.expanded.contains(&s.name) {
            continue;
        }
        if !s.scanned {
            rows.push(Row::Info(crate::i18n::tr("    scan en cours…").into(), UNK_C));
            continue;
        }
        if s.departments.is_empty() {
            rows.push(Row::Info(
                crate::i18n::tr("    (aucun département du profil pipeline trouvé dans ce shot)").into(),
                UNK_C,
            ));
        }
        for dn in pipeline::current().dept_names().iter() {
            let Some(d) = s.dept(dn) else { continue };
            if app.filter_active && !app.dept_filter.contains(dn) {
                continue;
            }
            rows.push(Row::Dept(s.name.clone(), d.name.clone(), d.versions.len()));
            if app.collapsed_depts.contains(&(s.name.clone(), d.name.clone())) {
                continue;
            }
            let mut last_group: Option<String> = None;
            for v in &d.versions {
                if !v.group.is_empty() {
                    if last_group.as_deref() != Some(&v.group) {
                        let n = d.versions.iter().filter(|x| x.group == v.group).count();
                        rows.push(Row::Group(s.name.clone(), d.name.clone(), v.group.clone(), n));
                        last_group = Some(v.group.clone());
                    }
                    if app.collapsed_groups.contains(&(s.name.clone(), d.name.clone(), v.group.clone())) {
                        continue;
                    }
                    rows.push(Row::Version(s.name.clone(), v.key(), 48.0));
                } else {
                    rows.push(Row::Version(s.name.clone(), v.key(), 32.0));
                }
            }
            if !d.ignored.is_empty() {
                rows.push(Row::Ignored(s.name.clone(), d.name.clone(), d.ignored.len()));
                if app.expanded_ignored.contains(&(s.name.clone(), d.name.clone())) {
                    for n in &d.ignored {
                        rows.push(Row::IgnoredItem(n.clone()));
                    }
                }
            }
        }
    }
    rows
}

enum TreeAction {
    ToggleShot(String),
    ToggleDept(String, String),
    ToggleGroup(String, String, String),
    ToggleIgnored(String, String),
    Select(Selection),
    LoadA(String, String),
    /// Maj + double-clic : remplace A en gardant B
    LoadAKeepB(String, String),
    LoadB(String, String),
    OpenFolder(std::path::PathBuf),
    Validate(String, String, bool),
    DragOut(String, String, Rect),
}

fn arrow(p: &egui::Painter, c: Pos2, open: bool, col: Color32) {
    let pts = if open {
        vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)]
    } else {
        vec![c + vec2(-2.0, -4.0), c + vec2(3.0, 0.0), c + vec2(-2.0, 4.0)]
    };
    p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
}

fn tree_row(app: &App, ui: &mut egui::Ui, row: &Row, h: f32, actions: &mut Vec<TreeAction>) {
    let sense = if matches!(row, Row::Version(..)) { Sense::click_and_drag() } else { Sense::click() };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), sense);
    let p = ui.painter_at(rect);
    let txt = Color32::from_gray(220);
    let font = FontId::proportional(13.0);
    let y = rect.center().y;
    match row {
        Row::Info(t, c) => {
            p.text(
                pos2(rect.left() + 8.0, y),
                Align2::LEFT_CENTER,
                t.lines().next().unwrap_or(""),
                FontId::proportional(12.0),
                *c,
            );
            if t.contains('\n') {
                resp.on_hover_text(t);
            }
        }
        Row::Shot(name) => {
            let open = app.expanded.contains(name);
            if matches!(&app.selected, Some(Selection::Shot(s)) if s == name) {
                p.rect_filled(rect, 3.0, Color32::from_rgb(40, 60, 90));
            } else if resp.hovered() {
                p.rect_filled(rect, 3.0, Color32::from_rgb(38, 39, 45));
            }
            arrow(&p, pos2(rect.left() + 8.0, y), open, txt);
            p.text(pos2(rect.left() + 18.0, y), Align2::LEFT_CENTER, name, bold(13.0), txt);
            if app.scanning_shots.contains(name) {
                p.text(
                    pos2(rect.right() - 6.0, y),
                    Align2::RIGHT_CENTER,
                    crate::i18n::tr("scan…"),
                    FontId::proportional(11.0),
                    UNK_C,
                );
            }
            if resp.clicked() {
                actions.push(TreeAction::ToggleShot(name.clone()));
                actions.push(TreeAction::Select(Selection::Shot(name.clone())));
            }
        }
        Row::Dept(s, d, n) => {
            let open = !app.collapsed_depts.contains(&(s.clone(), d.clone()));
            if resp.hovered() {
                p.rect_filled(rect, 3.0, Color32::from_rgb(38, 39, 45));
            }
            arrow(&p, pos2(rect.left() + 22.0, y), open, txt);
            p.text(pos2(rect.left() + 32.0, y), Align2::LEFT_CENTER, d, font.clone(), Color32::from_rgb(170, 200, 255));
            p.text(
                pos2(rect.right() - 6.0, y),
                Align2::RIGHT_CENTER,
                crate::tf!("{n} version(s)", "{n} version(s)"),
                FontId::proportional(11.0),
                UNK_C,
            );
            if resp.clicked() {
                actions.push(TreeAction::ToggleDept(s.clone(), d.clone()));
            }
        }
        Row::Group(s, d, g, n) => {
            let open = !app.collapsed_groups.contains(&(s.clone(), d.clone(), g.clone()));
            arrow(&p, pos2(rect.left() + 38.0, y), open, txt);
            p.text(pos2(rect.left() + 48.0, y), Align2::LEFT_CENTER, g, font.clone(), Color32::from_rgb(200, 200, 160));
            p.text(
                pos2(rect.right() - 6.0, y),
                Align2::RIGHT_CENTER,
                crate::tf!("{n} version(s)", "{n} version(s)"),
                FontId::proportional(11.0),
                UNK_C,
            );
            if resp.clicked() {
                actions.push(TreeAction::ToggleGroup(s.clone(), d.clone(), g.clone()));
            }
        }
        Row::Ignored(s, d, n) => {
            let open = app.expanded_ignored.contains(&(s.clone(), d.clone()));
            arrow(&p, pos2(rect.left() + 38.0, y), open, UNK_C);
            p.text(
                pos2(rect.left() + 48.0, y),
                Align2::LEFT_CENTER,
                crate::tf!("hors nomenclature ({n})", "off-naming ({n})"),
                font.clone(),
                Color32::from_gray(120),
            );
            p.text(
                pos2(rect.right() - 6.0, y),
                Align2::RIGHT_CENTER,
                crate::i18n::tr("ignoré"),
                FontId::proportional(11.0),
                Color32::from_gray(110),
            );
            let resp = resp
                .on_hover_text(crate::i18n::tr("Dossiers ignorés (ne respectent pas <shot>-<dept>-<branche>_v###)"));
            if resp.clicked() {
                actions.push(TreeAction::ToggleIgnored(s.clone(), d.clone()));
            }
        }
        Row::IgnoredItem(n) => {
            p.text(
                pos2(rect.left() + 62.0, y),
                Align2::LEFT_CENTER,
                n,
                FontId::proportional(12.0),
                Color32::from_gray(110),
            );
        }
        Row::Version(s, k, indent) => {
            let Some(v) = app.version(s, k) else { return };
            let sel = matches!(&app.selected, Some(Selection::Version(s2, k2)) if s2 == s && k2 == k);
            let in_a = app.a.as_ref().map(|a| a.version.key() == *k).unwrap_or(false);
            let in_b = app.b.as_ref().map(|b| b.version.key() == *k).unwrap_or(false);
            if sel {
                p.rect_filled(rect, 3.0, Color32::from_rgb(40, 60, 90));
            } else if resp.hovered() {
                p.rect_filled(rect, 3.0, Color32::from_rgb(38, 39, 45));
            }
            let x = rect.left() + indent;
            p.circle_filled(pos2(x, y), 4.5, status_color(v.status()));
            let short = if v.group.is_empty() {
                v.short()
            } else {
                v.short().split_once('/').map(|x| x.1.to_string()).unwrap_or(v.short())
            };
            let galley = p.layout_no_wrap(
                short.clone(),
                font.clone(),
                if in_a {
                    A_C
                } else if in_b {
                    B_C
                } else {
                    txt
                },
            );
            let name_w = galley.size().x;
            p.galley(pos2(x + 10.0, y - galley.size().y / 2.0), galley, txt);
            let mut tag_x = x + 14.0 + name_w;
            for (on, t, c) in [(in_a, "A", A_C), (in_b, "B", B_C)] {
                if on {
                    p.text(pos2(tag_x, y), Align2::LEFT_CENTER, t, bold(11.0), c);
                    tag_x += 12.0;
                }
            }
            let (right, col) = version_summary(app, v);
            let right_x = rect.right() - 6.0;
            let avail = right_x - tag_x - 8.0;
            if avail > 30.0 {
                let g = p.layout(right, FontId::proportional(11.0), col, f32::INFINITY);
                let g = if g.size().x > avail {
                    let mut job = egui::text::LayoutJob::simple_singleline(
                        version_summary(app, v).0,
                        FontId::proportional(11.0),
                        col,
                    );
                    job.wrap = egui::text::TextWrapping::truncate_at_width(avail);
                    p.layout_job(job)
                } else {
                    g
                };
                p.galley(pos2(right_x - g.size().x, y - g.size().y / 2.0), g, col);
            }
            if resp.drag_started() && app.drag_out.is_none() {
                actions.push(TreeAction::DragOut(s.clone(), k.clone(), rect));
            }
            let resp = if app.drag_out.is_some() { resp } else { resp.on_hover_text(version_tooltip(app, v)) };
            if resp.double_clicked() {
                let (ctrl, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
                actions.push(if ctrl {
                    TreeAction::LoadB(s.clone(), k.clone())
                } else if shift && app.b.is_some() {
                    TreeAction::LoadAKeepB(s.clone(), k.clone())
                } else {
                    TreeAction::LoadA(s.clone(), k.clone())
                });
            } else if resp.clicked() {
                actions.push(TreeAction::Select(Selection::Version(s.clone(), k.clone())));
            }
            let path = v.path.clone();
            let has_a = app.a.is_some();
            let has_b = app.b.is_some();
            let (validated, warn) = (v.validated, v.status() == Status::Warn);
            resp.context_menu(|ui| {
                if validated {
                    if ui.button(crate::i18n::tr("Annuler la validation (réafficher l'avertissement)")).clicked() {
                        actions.push(TreeAction::Validate(s.clone(), k.clone(), false));
                    }
                    ui.separator();
                } else if warn {
                    if ui
                        .button(RichText::new(crate::i18n::tr("✓ Valider (ignorer l'avertissement)")).color(OK_C))
                        .clicked()
                    {
                        actions.push(TreeAction::Validate(s.clone(), k.clone(), true));
                    }
                    ui.separator();
                }
                if ui.button(crate::i18n::tr("Lire en A")).clicked() {
                    actions.push(TreeAction::LoadA(s.clone(), k.clone()));
                }
                if ui.add_enabled(has_a, egui::Button::new(crate::i18n::tr("Lire en B (Ctrl+double-clic)"))).clicked() {
                    actions.push(TreeAction::LoadB(s.clone(), k.clone()));
                }
                if ui
                    .add_enabled(has_b, egui::Button::new(crate::i18n::tr("Remplacer A, garder B (Maj+double-clic)")))
                    .clicked()
                {
                    actions.push(TreeAction::LoadAKeepB(s.clone(), k.clone()));
                }
                ui.separator();
                if ui.button(crate::i18n::tr("Ouvrir le dossier")).clicked() {
                    actions.push(TreeAction::OpenFolder(path.clone()));
                }
                if ui.button(crate::i18n::tr("Copier le chemin")).clicked() {
                    // chemin du dossier, sans le nom du fichier pour un média isolé
                    let dir = if path.is_file() {
                        path.parent().map(|p| p.to_path_buf()).unwrap_or(path.clone())
                    } else {
                        path.clone()
                    };
                    ui.ctx().copy_text(dir.to_string_lossy().to_string());
                }
            });
        }
    }
}

fn version_summary(app: &App, v: &Version) -> (String, Color32) {
    if !v.scanned {
        return ("…".into(), UNK_C);
    }
    if !v.error.is_empty() {
        return (crate::i18n::tr("erreur lecture").into(), ERR_C);
    }
    let Some(seq) = v.best_sequence("EXR") else { return ("vide".into(), ERR_C) };
    if seq.kind == SeqKind::Movie {
        return ("QuickTime".into(), Color32::from_gray(200));
    }
    let bad = seq.bad_frames().len();
    let others: usize = v
        .sequences
        .iter()
        .filter(|s| s.kind == SeqKind::Images && !Arc::ptr_eq(s, &seq))
        .map(|s| s.bad_frames().len())
        .sum();
    let fmts: Vec<String> = v.sequences.iter().map(|s| s.ext_upper()).collect();
    let mut t = format!("{} {}-{}", fmts.join("+"), seq.first(), seq.last());
    if bad > 0 {
        t += &format!("  ⚠ {bad}");
    }
    if others > 0 {
        t += &crate::tf!("  (+{others} autres séq.)", "  (+{others} other seq.)");
    }
    if v.validated && (bad > 0 || others > 0 || !v.range_warning.is_empty()) {
        t = format!("{} {}-{}  ✓", fmts.join("+"), seq.first(), seq.last());
    } else if !v.range_warning.is_empty() {
        if let Some(p) = app.prev_version(v) {
            if let Some(pr) = p.image_range() {
                t += &crate::tf!("  ⚠ plage ≠ {} ({}-{})", "  ⚠ range ≠ {} ({}-{})", p.short(), pr.0, pr.1);
            }
        }
    }
    let col = match v.status() {
        Status::Warn => WARN_C,
        Status::Error => ERR_C,
        _ => Color32::from_gray(200),
    };
    (t, col)
}

fn version_tooltip(app: &App, v: &Version) -> String {
    let mut t = vec![v.name.clone()];
    if v.nonstandard {
        t.push(crate::i18n::tr("Nomenclature tolérée : « -v### » au lieu de « _v### »").into());
    } else if v.loose {
        t.push(crate::tf!(
            "Nommage libre : version {}{} (sans suffixe _V = v1)",
            "Free naming: version {}{} (no _V suffix = v1)",
            v.number,
            if v.branch.is_empty() {
                String::new()
            } else {
                crate::tf!(", prise « {} »", ", take “{}”", v.branch)
            }
        ));
    }
    for s in &v.sequences {
        t.push(format!("{} : {}", s.label(), s.summary()));
    }
    if !v.range_warning.is_empty() {
        t.push(crate::tf!(
            "Plage différente de la version précédente : {}",
            "Range differs from the previous version: {}",
            v.range_warning
        ));
    }
    if v.validated {
        t.push(crate::i18n::tr("✓ Validée à la main : avertissement ignoré (clic droit pour annuler)").into());
    }
    let _ = app;
    t.push(
        crate::i18n::tr(
            "Double-clic : lire en A · Ctrl+double-clic : lire en B · Maj+double-clic : remplacer A, garder B",
        )
        .into(),
    );
    t.join("\n")
}

fn apply_tree_action(app: &mut App, a: TreeAction) {
    match a {
        TreeAction::DragOut(s, k, rect) => {
            if let Some(v) = app.version(&s, &k).cloned() {
                if !v.sequences.is_empty() {
                    let best = v.best_sequence("EXR");
                    let sel = best.and_then(|b| v.sequences.iter().position(|x| Arc::ptr_eq(x, &b))).unwrap_or(0);
                    app.drag_out =
                        Some(crate::app::DragOut { items: v.sequences.clone(), version: v, sel, origin: rect });
                }
            }
        }
        TreeAction::ToggleShot(n) => {
            if app.expanded.contains(&n) {
                app.expanded.remove(&n);
            } else {
                app.expand_shot(&n);
            }
        }
        TreeAction::ToggleDept(s, d) => {
            let k = (s, d);
            if !app.collapsed_depts.remove(&k) {
                app.collapsed_depts.insert(k);
            }
        }
        TreeAction::ToggleGroup(s, d, g) => {
            let k = (s, d, g);
            if !app.collapsed_groups.remove(&k) {
                app.collapsed_groups.insert(k);
            }
        }
        TreeAction::ToggleIgnored(s, d) => {
            let k = (s, d);
            if !app.expanded_ignored.remove(&k) {
                app.expanded_ignored.insert(k);
            }
        }
        TreeAction::Select(s) => app.selected = Some(s),
        TreeAction::LoadA(s, k) => {
            app.selected = Some(Selection::Version(s.clone(), k.clone()));
            if let Some(v) = app.version(&s, &k).cloned() {
                app.defer(crate::app::Deferred::LoadA(v, None, true));
            }
        }
        TreeAction::LoadAKeepB(s, k) => {
            app.selected = Some(Selection::Version(s.clone(), k.clone()));
            if let Some(v) = app.version(&s, &k).cloned() {
                app.defer(crate::app::Deferred::LoadA(v, None, false));
            }
        }
        TreeAction::LoadB(s, k) => {
            if let Some(v) = app.version(&s, &k).cloned() {
                app.defer(crate::app::Deferred::LoadB(v));
            }
        }
        TreeAction::OpenFolder(p) => open_folder(&p),
        TreeAction::Validate(s, k, on) => app.set_validated(&s, &k, on),
    }
}

pub fn open_folder(p: &std::path::Path) {
    // un fichier (média isolé) : on ouvre son dossier dans l'Explorateur avec le fichier sélectionné,
    // jamais le média lui-même dans l'application par défaut
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if p.is_file() {
            let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
        } else {
            let _ = std::process::Command::new("explorer").arg(p).spawn();
        }
    }
    #[cfg(not(windows))]
    {
        let dir = if p.is_file() { p.parent().unwrap_or(p) } else { p };
        let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
    }
}

fn details(app: &mut App, ui: &mut egui::Ui, shot: &str, key: &str) {
    let Some(v) = app.version(shot, key).cloned() else { return };
    ui.label(RichText::new(&v.name).strong());
    ui.label(RichText::new(v.path.to_string_lossy()).small().color(Color32::from_gray(160)));
    if v.nonstandard {
        ui.colored_label(WARN_C, crate::i18n::tr("Séparateur « -v » au lieu de « _v » (toléré)."));
    }
    if !v.scanned {
        ui.label(crate::i18n::tr("scan en cours…"));
    }
    let prange = app
        .shot(shot)
        .and_then(|s| s.plate(Some(&v)))
        .filter(|p| p.scanned)
        .and_then(|p| p.best_sequence("EXR"))
        .filter(|s| s.kind == SeqKind::Images)
        .map(|s| (s.first(), s.last()));
    for s in &v.sequences {
        ui.add_space(4.0);
        ui.label(RichText::new(s.label()).strong());
        ui.label(s.summary());
        if s.kind != SeqKind::Images {
            continue;
        }
        if !s.missing.is_empty() {
            ui.colored_label(ERR_C, crate::tf!("Manquantes : {}", "Missing: {}", scanner::ranges(&s.missing)));
        }
        if !s.empty_files.is_empty() {
            ui.colored_label(
                ERR_C,
                crate::tf!("Vides / tronquées : {}", "Empty / truncated: {}", scanner::ranges(&s.empty_files)),
            );
        }
        if let Some(pr) = prange {
            if v.dept != pipeline::current().plate_dept() && (s.first(), s.last()) != pr {
                ui.colored_label(
                    WARN_C,
                    crate::tf!(
                        "Plage différente de la plate ({}-{})",
                        "Range differs from the plate ({}-{})",
                        pr.0,
                        pr.1
                    ),
                );
            }
        }
        if s.directory != v.path {
            let rel = s
                .directory
                .strip_prefix(&v.path)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| s.directory.to_string_lossy().to_string());
            ui.label(RichText::new(crate::tf!("dossier : {rel}", "folder: {rel}")).small());
        }
    }
    if v.validated {
        ui.colored_label(OK_C, crate::i18n::tr("✓ Validée à la main : avertissement ignoré (clic droit pour annuler)"));
    }
    if !v.range_warning.is_empty() {
        ui.colored_label(
            if v.validated { Color32::from_gray(150) } else { WARN_C },
            crate::tf!(
                "⚠ Plage différente de la version précédente : {}",
                "⚠ Range differs from the previous version: {}",
                v.range_warning
            ),
        );
    }
    if !v.error.is_empty() {
        ui.colored_label(ERR_C, &v.error);
    }
    let (st, n, has_note) = app.store.peek(&v.path);
    if !st.is_empty() || n > 0 || has_note {
        ui.add_space(4.0);
        ui.label(crate::tf!(
            "Review : {} · {} frame(s) annotée(s)",
            "Review: {} · {} annotated frame(s)",
            status_label(&st),
            n
        ));
    }
}

const STATUSES: [(&str, &str); 4] = [("", "—"), ("ok", "OK"), ("retake", "Retake"), ("wait", "En attente")];
fn status_label(s: &str) -> &'static str {
    STATUSES.iter().find(|x| x.0 == s).map(|x| crate::i18n::tr(x.1)).unwrap_or("—")
}

// ====================================================================== glisser vers l'extérieur
/// Libellé d'un média de version : « EXR 1001-1048 (48 images) », « QuickTime nom.mov »…
fn media_label(s: &Sequence) -> String {
    if s.kind == SeqKind::Movie {
        return format!(
            "{} · {}",
            s.ext_upper(),
            s.movie_path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
        );
    }
    crate::tf!("{} {}-{}  ({} images)", "{} {}-{}  ({} images)", s.ext_upper(), s.first(), s.last(), s.frames.len())
}

/// Ce qu'on donne à l'Explorateur pour un média : le fichier du film, ou un dossier au nom de la version avec la séquence.
fn drag_payload(v: &Version, s: &Sequence) -> crate::dragout::Payload {
    if s.kind == SeqKind::Movie {
        return crate::dragout::Payload::Files(vec![s.movie_path.clone()]);
    }
    let n_img = v.sequences.iter().filter(|x| x.kind == SeqKind::Images).count();
    let base = if v.name.is_empty() { s.prefix.trim_end_matches(['.', '_', '-']).to_string() } else { v.name.clone() };
    let folder = if n_img > 1 { format!("{base}_{}", s.ext.trim_start_matches('.').to_lowercase()) } else { base };
    let files = s
        .frames
        .iter()
        .map(|(f, p)| {
            (
                p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                p.clone(),
                s.sizes.get(f).copied(),
            )
        })
        .collect();
    crate::dragout::Payload::Folder { folder, files }
}

/// Suivi du glisser d'une version : étiquette sous la souris, choix du média s'il y en a plusieurs,
/// et passage au glisser-déposer du système quand la souris sort de la fenêtre.
fn drag_out(app: &mut App, ctx: &egui::Context) {
    let Some(d) = app.drag_out.as_mut() else { return };
    let (down, pos, screen, gone) = ctx.input(|i| {
        (i.pointer.primary_down(), i.pointer.latest_pos(), i.content_rect(), i.pointer.hover_pos().is_none())
    });
    if !down || ctx.input(|i| i.key_pressed(Key::Escape)) {
        app.drag_out = None;
        return;
    }
    let Some(pos) = pos else { return };
    // étiquette sous la souris
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drag_out_tag")));
    let txt = if d.items.len() > 1 {
        crate::tf!(
            "⇲ {} — {} médias : choix au lâcher",
            "⇲ {} — {} media: pick on release",
            d.version.short(),
            d.items.len()
        )
    } else {
        crate::tf!("⇲ {} — {}", "⇲ {} — {}", d.version.short(), media_label(&d.items[d.sel]))
    };
    let g = p.layout_no_wrap(txt, FontId::proportional(13.0), Color32::WHITE);
    let r = Rect::from_min_size(pos + vec2(14.0, 10.0), g.size() + vec2(12.0, 6.0));
    p.rect_filled(r, 4.0, Color32::from_black_alpha(200));
    p.galley(r.min + vec2(6.0, 3.0), g, Color32::WHITE);
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    // sortie de la fenêtre : glisser-déposer du système (Explorateur)
    if gone || !screen.shrink(2.0).contains(pos) {
        let d = app.drag_out.take().unwrap();
        // plusieurs médias : le choix se fait après le lâcher (la souris est alors hors de CheckMate)
        let multi = d.items.len() > 1;
        let payload = drag_payload(&d.version, &d.items[d.sel]);
        match crate::dragout::start(payload, multi) {
            Ok(crate::dragout::Outcome::Released(x, y)) => match crate::dragout::target_at(x, y) {
                crate::dragout::Target::Own => log::info!("glisser vers l'extérieur : relâché sur CheckMate"),
                t => {
                    let dest = if let crate::dragout::Target::Folder(p) = t { Some(p) } else { None };
                    log::info!("glisser vers l'extérieur : relâché, choix du média (destination {:?})", dest);
                    app.drag_choice = Some(crate::app::DragChoice { version: d.version, items: d.items, dest });
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            },
            Ok(o) => log::info!(
                "glisser vers l'extérieur : {}",
                if matches!(o, crate::dragout::Outcome::Dropped) { "déposé" } else { "annulé" }
            ),
            Err(e) => log::warn!("glisser vers l'extérieur : {e}"),
        }
        app.fake_release = true;
    }
    ctx.request_repaint();
}

// ====================================================================== en-tête A / B
fn header(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(3.0);
    ui.horizontal_wrapped(|ui| {
        // bouton A : afficher A seule
        let a_on = app.mode == Mode::A || app.b.is_none() || app.mode != Mode::B;
        let ra = ab_button(
            ui,
            "A",
            a_on,
            A_C,
            crate::i18n::tr("Image A (toujours active). Clic : afficher A seule.\nGlisser sur B : copier A dans B."),
        );
        if ra.clicked() {
            app.set_mode(Mode::A);
        }
        let rb = ab_button(
            ui,
            "B",
            app.b_enabled && app.b.is_some(),
            B_C,
            crate::i18n::tr("Activer / désactiver l'image B de comparaison"),
        );
        if rb.clicked() {
            let on = !(app.b_enabled && app.b.is_some());
            if on && app.b.is_none() {
                app.defer(crate::app::Deferred::BOn);
            } else {
                app.b_toggled(on);
            }
        }
        // glisser A sur B : copie du slot A dans B
        if ra.dragged() && app.a.is_some() {
            if let Some(pos) = ui.ctx().pointer_interact_pos() {
                let over = rb.rect.contains(pos);
                if over {
                    ui.painter().rect_stroke(
                        rb.rect.expand(2.0),
                        4.0,
                        Stroke::new(2.0, Color32::WHITE),
                        egui::StrokeKind::Outside,
                    );
                }
                let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drag_a")));
                let r = Rect::from_center_size(pos, ra.rect.size() * 0.8);
                p.rect(r, 4.0, A_C.gamma_multiply(0.6), Stroke::new(1.0, A_C), egui::StrokeKind::Inside);
                p.text(r.center(), Align2::CENTER_CENTER, "A", bold(14.0), Color32::WHITE);
                let tip = if over {
                    crate::i18n::tr("Copier A dans B")
                } else {
                    crate::i18n::tr("Déposer sur B pour copier A dans B")
                };
                p.text(
                    r.right_center() + vec2(8.0, 0.0),
                    Align2::LEFT_CENTER,
                    tip,
                    FontId::proportional(13.0),
                    Color32::WHITE,
                );
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
        }
        if ra.drag_stopped() && app.a.is_some() {
            if let Some(pos) = ui.ctx().pointer_latest_pos() {
                if rb.rect.contains(pos) {
                    app.copy_a_to_b();
                }
            }
        }
        ui.add_space(4.0);
        fit_menus(app, ui);
        let av = wrap_before(ui, "hdrA", 820.0);
        let a_left = ui.cursor().min.x;
        let r = slot_frame(A_C).show(ui, |ui| slot_row(ui, |ui| slot_controls(app, ui, 0)));
        app.a_drop_rect = Some(r.response.rect);
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("hdrH"), r.response.rect.height()));
        remember_width(ui, "hdrA", r.response.rect.width(), av);
        let av = wrap_before_at(ui, "hdrB", 820.0, Some(a_left));
        let r = slot_frame(B_C).show(ui, |ui| slot_row(ui, |ui| slot_controls(app, ui, 1)));
        app.b_drop_rect = Some(r.response.rect);
        remember_width(ui, "hdrB", r.response.rect.width(), av);
    });
    ui.add_space(3.0);
}

/// Largeur des menus Entrée / View de A et B : pleine largeur (texte entier) tant que les deux blocs
/// tiennent sur une ligne ; sinon on les raccourcit juste ce qu'il faut (jusqu'à un minimum).
fn fit_menus(app: &App, ui: &mut egui::Ui) {
    const MIN: [f32; 2] = [90.0, 90.0];
    let font = egui::TextStyle::Button.resolve(ui.style());
    let natural =
        |t: &str| -> f32 { ui.painter().layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x + 34.0 };
    let mut nat = [[0f32; 2]; 2];
    for w in 0..2 {
        let c = if w == 0 { app.a.as_ref() } else { app.b.as_ref() };
        if let Some(c) = c {
            nat[w] = [natural(&c.colorspace).max(MIN[0]), natural(&c.view).max(MIN[1])];
        }
    }
    // largeurs actuelles des menus et des blocs (image précédente)
    let get = |k: &str| -> f32 { ui.data(|d| d.get_temp(egui::Id::unique(k))).unwrap_or(0.0) };
    let cur: [[f32; 2]; 2] =
        [0, 1].map(|w| ui.data(|d| d.get_temp(egui::Id::unique(("menu_w", w)))).unwrap_or([100.0, 110.0]));
    let left = ui.cursor().min.x - ui.max_rect().min.x;
    let avail = ui.max_rect().width() - left - 12.0;
    let blocks = [get("hdrA"), if app.b.is_some() { get("hdrB") } else { 0.0 }];
    let mut used = blocks[0] + blocks[1] + if app.b.is_some() { ui.spacing().item_spacing.x } else { 0.0 };
    let mut slack = 0.0;
    for w in 0..2 {
        if blocks[w] > 0.0 {
            for k in 0..2 {
                used += nat[w][k] - cur[w][k];
                slack += (nat[w][k] - MIN[k]).max(0.0);
            }
        }
    }
    let over = (used - avail).max(0.0);
    let t = if slack > 0.0 { (over / slack).min(1.0) } else { 0.0 };
    for w in 0..2 {
        let m = [0, 1].map(|k| {
            if nat[w][k] > 0.0 {
                (nat[w][k] - (nat[w][k] - MIN[k]).max(0.0) * t).round()
            } else {
                cur[w][k]
            }
        });
        ui.data_mut(|d| d.insert_temp(egui::Id::unique(("menu_w", w)), m));
    }
}

/// Passe à la ligne si le bloc ne tient plus (largeur naturelle mémorisée, sinon estimation).
/// Rend la largeur disponible, pour `remember_width`.
fn wrap_before(ui: &mut egui::Ui, key: &str, guess: f32) -> f32 {
    wrap_before_at(ui, key, guess, None)
}

/// Comme `wrap_before`, mais en passant à la ligne le bloc s'aligne sur l'abscisse `indent`
/// (ex. le bloc B reste sous le bloc A, à droite des boutons A / B).
fn wrap_before_at(ui: &mut egui::Ui, key: &str, guess: f32, indent: Option<f32>) -> f32 {
    let w: f32 = ui.data(|d| d.get_temp(egui::Id::unique(key))).unwrap_or(guess);
    // dans un horizontal_wrapped, available_width() donne la ligne entière : on calcule le reste
    let rest = |ui: &egui::Ui| ui.max_rect().max.x - ui.cursor().min.x;
    if rest(ui) < w + 4.0 && ui.cursor().min.x > ui.max_rect().min.x + 1.0 {
        ui.end_row();
        if let Some(x) = indent {
            let dx = x - ui.cursor().min.x;
            // seulement si le bloc tient encore à cet endroit
            if dx > 0.0 && ui.max_rect().max.x - x >= w.min(ui.max_rect().width() * 0.5) {
                ui.add_space(dx);
            }
        }
    }
    rest(ui)
}
/// Mémorise la largeur naturelle du bloc : si le bloc a été comprimé (il remplit toute la place),
/// on ne garde pas cette largeur réduite.
fn remember_width(ui: &mut egui::Ui, key: &str, w: f32, avail: f32) {
    let id = egui::Id::unique(key);
    let old: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let v = if w + 2.0 < avail { w } else { w.max(old) };
    ui.data_mut(|d| d.insert_temp(id, v));
}

/// Hauteur fixe du contenu des blocs de l'en-tête : les cadres A, B et Écran ont tous la même hauteur.
const SLOT_H: f32 = 24.0;
fn slot_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), SLOT_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_height(SLOT_H);
            ui.set_max_height(SLOT_H);
            add(ui)
        },
    )
    .inner
}

/// Cadre coloré d'un bloc de l'en-tête (A vert, B bleu, écran gris), comme les boutons A / B.
fn slot_frame(col: Color32) -> egui::Frame {
    egui::Frame::NONE.stroke(Stroke::new(1.5, col)).corner_radius(4).inner_margin(egui::Margin::symmetric(6, 2))
}

pub(crate) fn ab_button(ui: &mut egui::Ui, t: &str, on: bool, col: Color32, tip: &str) -> egui::Response {
    // même hauteur que les cadres A / B
    let h: f32 = ui.data(|d| d.get_temp(egui::Id::unique("hdrH"))).unwrap_or(SLOT_H + 7.0);
    let (rect, resp) =
        ui.allocate_exact_size(vec2(h, h), if t == "A" { Sense::click_and_drag() } else { Sense::click() });
    let bg = if on { col.gamma_multiply(0.55) } else { Color32::from_rgb(36, 37, 43) };
    ui.painter().rect(
        rect,
        4.0,
        bg,
        Stroke::new(1.0, if on { col } else { Color32::from_rgb(60, 60, 66) }),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, t, bold(16.0), if on { Color32::WHITE } else { col });
    resp.on_hover_text(tip)
}

fn slot_controls(app: &mut App, ui: &mut egui::Ui, which: usize) {
    let col = if which == 0 { A_C } else { B_C };
    let tag = if which == 0 { "A" } else { "B" };
    let (has, label) = {
        let c = if which == 0 { app.a.as_ref() } else { app.b.as_ref() };
        (
            c.is_some(),
            c.map(|c| {
                if c.version.shot.is_empty() {
                    c.version.name.clone()
                } else {
                    format!("{} · {}", c.version.dept, c.version.short())
                }
            })
            .unwrap_or_else(|| crate::i18n::tr("(aucune)").into()),
        )
    };
    ui.label(RichText::new(tag).color(col).strong());
    // version
    let items = app.version_items();
    let cur_key = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }).map(|c| c.version.key());
    let mut pick: Option<Option<Version>> = None;
    let tip = if which == 0 {
        crate::i18n::tr("Version lue en A (même shot). Double-clic dans le navigateur pour changer de shot.")
    } else {
        crate::i18n::tr("Version B de comparaison (version précédente, plate…). ↑/↓ pour changer.")
    };
    ui.add_enabled_ui(app.a.is_some(), |ui| {
        egui::ComboBox::from_id_salt(("ver", which))
            .selected_text(label)
            .width(160.0)
            .truncate()
            .show_ui(ui, |ui| {
                if which == 1 && ui.selectable_label(cur_key.is_none(), crate::i18n::tr("(aucune)")).clicked() {
                    pick = Some(None);
                }
                for (l, v) in &items {
                    if which == 1 && Some(v.key()) == app.a.as_ref().map(|a| a.version.key()) {
                        continue;
                    }
                    if ui.selectable_label(Some(v.key()) == cur_key, l).clicked() {
                        pick = Some(Some(v.clone()));
                    }
                }
            })
            .response
            .on_hover_text(tip);
    });
    if let Some(p) = pick {
        if which == 0 {
            if let Some(v) = p {
                app.selected = Some(Selection::Version(v.shot.clone(), v.key()));
                app.scroll_to_selected = true;
                app.defer(crate::app::Deferred::LoadA(v, None, true));
            }
        } else {
            app.defer(crate::app::Deferred::BChanged(p));
        }
        return;
    }
    if !has {
        return;
    }
    // séquence (EXR / JPG…)
    let (seqs, cur_seq) = {
        let c = if which == 0 { app.a.as_ref().unwrap() } else { app.b.as_ref().unwrap() };
        (c.version.sequences.clone(), c.seq.clone())
    };
    if seqs.len() > 1 {
        let mut ns = None;
        egui::ComboBox::from_id_salt(("seq", which))
            .selected_text(cur_seq.ext_upper())
            .width(60.0)
            .show_ui(ui, |ui| {
                for s in &seqs {
                    if ui
                        .selectable_label(Arc::ptr_eq(s, &cur_seq), format!("{} {}", s.ext_upper(), s.label()))
                        .clicked()
                    {
                        ns = Some(s.clone());
                    }
                }
            })
            .response
            .on_hover_text(crate::i18n::tr("Séquence lue (ex. EXR ou JPG pour le compositing)"));
        if let Some(s) = ns {
            let v = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }).unwrap().version.clone();
            if which == 0 {
                app.defer(crate::app::Deferred::SeqA(v, s));
            } else {
                app.defer(crate::app::Deferred::SeqB(v, s));
            }
            return;
        }
    }
    // AOV
    let (layers, cur_layer, is_exr) = {
        let c = if which == 0 { app.a.as_ref().unwrap() } else { app.b.as_ref().unwrap() };
        (c.layers.clone(), c.layer.clone(), c.seq.ext.eq_ignore_ascii_case(".exr"))
    };
    if is_exr {
        let mut nl: Option<Option<String>> = None;
        ui.add_enabled_ui(layers.len() > 1, |ui| {
            ui.label(crate::i18n::tr("AOV :"));
            egui::ComboBox::from_id_salt(("aov", which))
                .selected_text(crate::readers::layer_label(cur_layer.as_deref().unwrap_or("")))
                .width(70.0)
                .show_ui(ui, |ui| {
                    let cs = Some(crate::readers::CONTACT.to_string());
                    if ui
                        .selectable_label(cur_layer == cs, "ContactSheet")
                        .on_hover_text(crate::i18n::tr("Mosaïque de tous les AOV de l'EXR, avec leur nom"))
                        .clicked()
                    {
                        nl = Some(cs);
                    }
                    ui.separator();
                    for (i, l) in layers.iter().enumerate() {
                        let val = if i == 0 { None } else { Some(l.clone()) };
                        if ui
                            .selectable_label(val == cur_layer, if l.is_empty() { "RGBA" } else { l.as_str() })
                            .clicked()
                        {
                            nl = Some(val);
                        }
                    }
                })
                .response
                .on_hover_text(if layers.len() > 1 {
                    crate::i18n::tr("AOV / calque de l'EXR à afficher")
                } else {
                    crate::i18n::tr("Un seul calque dans cet EXR")
                });
        });
        if let Some(l) = nl {
            app.change_aov(which, l);
        }
    }
    // pixel aspect ratio (anamorphique)
    par_menu(app, ui, which);
    // Entrée / View
    let (cs, auto, why, view) = {
        let c = if which == 0 { app.a.as_ref().unwrap() } else { app.b.as_ref().unwrap() };
        (c.colorspace.clone(), c.colorspace_auto.clone(), c.reason.clone(), c.view.clone())
    };
    ui.label(crate::i18n::tr("Entrée :"));
    let mut ncs = None;
    let mw: [f32; 2] = ui.data(|d| d.get_temp(egui::Id::unique(("menu_w", which)))).unwrap_or([100.0, 110.0]);
    narrow(ui, mw[0], |ui| {
        egui::ComboBox::from_id_salt(("cs", which))
            .selected_text(&cs)
            .width(mw[0])
            .truncate()
            .height(500.0)
            .show_ui(ui, |ui| {
                for n in config().colorspace_names() {
                    let mut t = RichText::new(&n);
                    if n == auto {
                        t = t.strong();
                    }
                    if ui.selectable_label(n == cs, t).clicked() {
                        ncs = Some(n);
                    }
                }
            })
            .response
            .on_hover_text(crate::tf!(
                "{cs}\nDétecté automatiquement : {auto}\n({why})",
                "{cs}\nDetected automatically: {auto}\n({why})"
            ));
    });
    if let Some(n) = ncs {
        app.change_colorspace(which, n);
    }
    ui.label(crate::i18n::tr("View :"));
    let mut nv = None;
    narrow(ui, mw[1], |ui| {
        egui::ComboBox::from_id_salt(("view", which))
            .selected_text(&view)
            .width(mw[1])
            .truncate()
            .show_ui(ui, |ui| {
                for n in config().views(&app.display) {
                    if ui.selectable_label(n == view, &n).clicked() {
                        nv = Some(n);
                    }
                }
            })
            .response
            .on_hover_text(&view);
    });
    if let Some(n) = nv {
        app.change_view(which, n);
    }
}

/// Menu de largeur fixe : le texte trop long est tronqué au lieu d'élargir la barre.
fn narrow<R>(ui: &mut egui::Ui, w: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(w, SLOT_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_max_width(w);
        add(ui)
    })
    .inner
}

// ====================================================================== comparaison
fn compare_row(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        let has_b = app.b.is_some();
        // canaux affichés (sur A et B) : menu RVB / R / V / B / A / damier (valeurs de P.view_chan)
        let chans: [(u8, &str, &str); 6] = [
            (0, crate::i18n::tr("RVB"), crate::i18n::tr("RVB")),
            (1, "R", "R"),
            (2, crate::i18n::tr("V"), crate::i18n::tr("V")),
            (4, "B", "B"),
            (8, "A", "A"),
            (16, crate::i18n::tr("Damier"), crate::i18n::tr("Damier pour visualiser A")),
        ];
        let cur = chans.iter().find(|c| c.0 == app.view_chan).copied().unwrap_or(chans[0]);
        let col = |v: u8| match v {
            1 => Color32::from_rgb(255, 90, 90),
            2 => Color32::from_rgb(90, 220, 90),
            4 => Color32::from_rgb(100, 150, 255),
            _ => Color32::from_gray(230),
        };
        ui.scope(|ui| {
            ui.spacing_mut().interact_size.y = 24.0;
            egui::ComboBox::from_id_salt("view_chan")
                .width(74.0)
                .height(400.0)
                .selected_text(RichText::new(cur.1).strong().color(col(cur.0)))
                .show_ui(ui, |ui| {
                    for (v, _, long) in chans {
                        if ui.selectable_label(app.view_chan == v, RichText::new(long).strong().color(col(v))).clicked() {
                            app.view_chan = v;
                        }
                    }
                })
                .response
                .on_hover_text(crate::i18n::tr("Canaux affichés sur A et B. Un seul canal : en niveaux de gris.\nDamier : l'image RVB sur un damier pour voir la transparence (alpha).\nTouche A : RVB → A → damier."));
        });
        ui.add_space(22.0);
        for (i, (m, key, label)) in MODES.iter().enumerate() {
            let kind = match key {
                &"A" => "A",
                &"B" => "B",
                k => k,
            };
            let enabled = *m == Mode::A || has_b;
            let r = ui.add_enabled_ui(enabled, |ui| icons::button(ui, kind, vec2(40.0, 24.0), app.mode == *m, &format!("{} (Ctrl+{})", crate::i18n::tr(label), i + 1))).inner;
            if r.clicked() {
                app.set_mode(*m);
            }
        }
        ui.add_space(10.0);
        match app.mode {
            Mode::Overlay => {
                let mut st = app.ov_style;
                egui::ComboBox::from_id_salt("ovstyle").selected_text(crate::i18n::tr(OVERLAY_STYLES[st])).width(180.0).show_ui(ui, |ui| {
                    for (i, s) in OVERLAY_STYLES.iter().enumerate() {
                        ui.selectable_value(&mut st, i, crate::i18n::tr(s));
                    }
                })
                .response
                .on_hover_text(crate::i18n::tr("Rendu de la superposition (roto sur plate…)"));
                app.ov_style = st;
                if st != 5 {
                    ui.label(crate::i18n::tr("Matte :"));
                    // slot qui porte le matte (auto : roto, ou AOV de masque d'un seul côté)
                    let from_b = app.matte_from_b();
                    for (w, l, c) in [(1u8, "A", A_C), (2u8, "B", B_C)] {
                        let on = (w == 2) == from_b;
                        let r = ui.add(egui::Button::selectable(on, RichText::new(l).color(if on { Color32::WHITE } else { c }).strong()).min_size(vec2(22.0, 20.0)));
                        if r.on_hover_text(crate::tf!(
                            "Prendre le matte dans le slot {l} (masque, roto, AOV) et le poser sur l'autre image.\nAuto : roto, ou AOV de masque chargée d'un seul côté.",
                            "Take the matte from slot {l} (mask, roto, AOV) and lay it over the other image.\nAuto: roto, or a mask AOV loaded on one side only."
                        )).clicked() {
                            app.matte_src = if app.matte_src == w { 0 } else { w };
                        }
                    }
                    ui.add_space(6.0);
                    let mut changed = false;
                    for (i, (l, c)) in [("R", Color32::from_rgb(255, 90, 90)), (if crate::i18n::en() { "G" } else { "V" }, Color32::from_rgb(90, 220, 90)), ("B", Color32::from_rgb(100, 150, 255)), ("A", Color32::from_gray(230))].into_iter().enumerate() {
                        let on = app.matte_channels[i];
                        let r = ui.add(egui::Button::selectable(on, RichText::new(l).color(if on { Color32::WHITE } else { c }).strong()).min_size(vec2(22.0, 20.0)));
                        if r.on_hover_text(crate::tf!("Utiliser le canal {l} du matte.\nAucun coché : alpha s'il varie, sinon rouge.", "Use the matte's {l} channel.\nNone checked: alpha if it varies, otherwise red.")).clicked() {
                            app.matte_channels[i] = !on;
                            changed = true;
                        }
                    }
                    if changed {
                        let s: String = (0..4).filter(|i| app.matte_channels[*i]).map(|i| i.to_string()).collect();
                        app.settings.set("overlay/channels", s);
                    }
                }
                if st == 0 || st == 1 || st == 5 {
                    ui.add(egui::Slider::new(&mut app.opacity, 0.0..=1.0).show_value(false)).on_hover_text(crate::i18n::tr("Opacité de la superposition"));
                }
                if st <= 2 {
                    ui.color_edit_button_srgba(&mut app.tint).on_hover_text(crate::i18n::tr("Couleur du matte"));
                }
            }
            Mode::Diff => {
                ui.label(crate::i18n::tr("Gain :"));
                ui.add(egui::DragValue::new(&mut app.diff_gain).range(1.0..=100.0).speed(0.1));
            }
            Mode::Wipe
                if icons::button(ui, "center", vec2(28.0, 24.0), false, crate::i18n::tr("Remet la ligne de split au centre, verticale"))
                    .clicked() =>
            {
                app.center_wipe();
            }
            _ => {}
        }
        if has_b {
            ui.add_space(10.0);
            if ui.checkbox(&mut app.align_starts, crate::i18n::tr("Aligner les débuts")).on_hover_text(crate::i18n::tr("Décoché : A et B sont alignés par numéro de frame.\nCoché : la première frame de B est calée sur la première de A.")).changed() {
                app.request();
            }
            ui.label(crate::i18n::tr("Décalage B :"));
            if ui.add(egui::DragValue::new(&mut app.b_offset_user).range(-100000..=100000)).changed() {
                app.request();
            }
        }
        // plein écran, calé à droite de la barre
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icons::button(ui, "full", vec2(32.0, 24.0), false, crate::i18n::tr("Viewer en plein écran (Ctrl+F)")).clicked() {
                let ctx = ui.ctx().clone();
                set_viewer_full(app, &ctx, true);
            }
        });
    });
    ui.add_space(2.0);
}

// ====================================================================== barre de lecture
fn transport(app: &mut App, ui: &mut egui::Ui) {
    if let Some(f) = app.timeline.ui(ui) {
        if f != app.frame {
            app.set_frame(f);
        }
    }
    ui.horizontal(|ui| {
        let s = vec2(30.0, 24.0);
        if icons::button(ui, "first", s, false, crate::i18n::tr("Première frame (Début)")).clicked() {
            app.stop();
            let lo = app.lo();
            app.set_frame(lo);
        }
        if icons::button(ui, "stepb", s, false, crate::i18n::tr("Frame précédente (←)")).clicked() {
            app.step(-1);
        }
        if icons::button(
            ui,
            if app.playing { "pause" } else { "play" },
            vec2(38.0, 24.0),
            app.playing,
            crate::i18n::tr("Lecture / pause (Espace)"),
        )
        .clicked()
        {
            app.toggle_play();
        }
        if icons::button(ui, "stepf", s, false, crate::i18n::tr("Frame suivante (→)")).clicked() {
            app.step(1);
        }
        if icons::button(ui, "last", s, false, crate::i18n::tr("Dernière frame (Fin)")).clicked() {
            app.stop();
            let hi = app.hi();
            app.set_frame(hi);
        }
        let mut f = app.frame;
        if ui.add(egui::DragValue::new(&mut f).speed(0.3)).on_hover_text(crate::i18n::tr("Numéro de frame")).changed()
        {
            app.set_frame(f);
        }
        ui.label("fps");
        let r = ui.add(egui::TextEdit::singleline(&mut app.fps_text).desired_width(50.0));
        if r.changed() {
            app.play_clock = std::time::Instant::now();
            app.play_shown = 0;
        }
        egui::ComboBox::from_id_salt("fps_presets").selected_text("").width(14.0).show_ui(ui, |ui| {
            for v in ["23.976", "24", "25", "30", "50", "60"] {
                if ui.selectable_label(app.fps_text == v, v).clicked() {
                    app.fps_text = v.into();
                    app.settings.set("fps", v);
                }
            }
        });
        let modes = [crate::i18n::tr("Pas de boucle"), crate::i18n::tr("Boucle"), crate::i18n::tr("Ping-pong")];
        let mut lm = app.loop_mode as usize;
        egui::ComboBox::from_id_salt("loop_mode")
            .selected_text(modes[lm.min(2)])
            .width(110.0)
            .show_ui(ui, |ui| {
                for (i, m) in modes.iter().enumerate() {
                    ui.selectable_value(&mut lm, i, *m);
                }
            })
            .response
            .on_hover_text(crate::i18n::tr(
                "Mode de lecture : s'arrêter à la fin, reprendre au début, ou aller-retour",
            ));
        if lm as u8 != app.loop_mode {
            app.loop_mode = lm as u8;
            app.play_dir = 1;
            app.settings.set("play/loop_mode", lm as i64);
        }
        audio_controls(app, ui);
        if app.inp.is_some() || app.out.is_some() {
            ui.label(
                RichText::new(format!("in {} · out {}", app.lo(), app.hi())).color(Color32::from_rgb(150, 150, 220)),
            )
            .on_hover_text(crate::i18n::tr("Points d'entrée / sortie (I / O, Alt+X pour effacer)"));
            if ui.small_button("✕").on_hover_text(crate::i18n::tr("Effacer in / out (Alt+X)")).clicked() {
                app.inp = None;
                app.out = None;
                app.request();
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // cache + mémoire toujours entiers et tout à droite ; le reste est tronqué si la place manque
            let (left, right, tip) = status_text(app);
            ui.add(egui::Label::new(right)).on_hover_text(tip.clone());
            if !left.is_empty() {
                ui.add(egui::Label::new(format!("{left}  ·")).truncate()).on_hover_text(if tip.is_empty() {
                    left.clone()
                } else {
                    format!("{left}\n\n{tip}")
                });
            }
        });
    });
}

/// Son : marche / arrêt, piste A ou B, volume (seulement si un média chargé a du son).
fn audio_controls(app: &mut App, ui: &mut egui::Ui) {
    let has = |c: Option<&crate::app::ClipState>| {
        c.and_then(|c| c.shared.movie.as_ref()).map(|m| m.audio.is_some()).unwrap_or(false)
    };
    let (ha, hb) = (has(app.a.as_ref()), has(app.b.as_ref()) && app.b_active());
    if !ha && !hb {
        return;
    }
    ui.separator();
    let mut tip = crate::i18n::tr("Son du média : clic pour couper / remettre").to_string();
    if !app.audio.ok {
        tip += crate::i18n::tr("\n⚠ Aucune sortie son disponible");
    }
    if let Some(w) = app.audio_clip() {
        let c = if w == 0 { app.a.as_ref() } else { app.b.as_ref() };
        if let Some(m) = c.and_then(|c| c.shared.movie.as_ref()) {
            if (app.fps() - m.fps).abs() >= 0.01 {
                tip += &crate::tf!(
                    "\n⚠ Son coupé : la lecture n'est pas à la cadence du film ({:.3} fps)",
                    "\n⚠ Sound off: playback is not at the movie's rate ({:.3} fps)",
                    m.fps
                );
            }
        }
    }
    let h = ui.spacing().interact_size.y;
    if crate::icons::button(
        ui,
        if app.audio_on { "speaker" } else { "speaker_off" },
        egui::vec2(h + 12.0, h + 4.0),
        false,
        &tip,
    )
    .clicked()
    {
        app.audio_on = !app.audio_on;
        app.settings.set("audio/on", app.audio_on);
    }
    if ha && hb {
        let cur = if app.audio_src == 2 { "B" } else { "A" };
        egui::ComboBox::from_id_salt("audio_src")
            .selected_text(cur)
            .width(34.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.audio_src, 1, "A");
                ui.selectable_value(&mut app.audio_src, 2, "B");
            })
            .response
            .on_hover_text(crate::i18n::tr("Piste son jouée : celle de A ou celle de B"));
    } else {
        app.audio_src = if hb && !ha { 2 } else { 1 };
    }
    let r = ui
        .add(egui::Slider::new(&mut app.volume, 0.0..=1.0).show_value(false))
        .on_hover_text(crate::i18n::tr("Volume"));
    if r.drag_stopped() || r.lost_focus() {
        app.settings.set("audio/volume", app.volume as f64);
    }
    ui.separator();
}

fn status_text(app: &App) -> (String, String, String) {
    if app.a.is_none() {
        return (String::new(), String::new(), String::new());
    }
    let used = app.cache.used_bytes() as f64 / (1u64 << 30) as f64;
    let tot = app.cache.budget_mb() as f64 / 1024.0;
    let n = app.timeline.cached.len();
    // la mémoire reste toujours tout à droite : les infos variables (chargement, fps, manquantes) viennent avant
    let mut parts: Vec<String> = Vec::new();
    let mut tip = String::new();
    if let Some(tp) = app.cache.throughput() {
        parts.push(crate::tf!("chargement {:.1} img/s, {:.0} Mo/s", "loading {:.1} img/s, {:.0} MB/s", tp.0, tp.1));
        tip = crate::tf!("Moyenne sur 3 s : lecture + décodage {:.0} ms/image\n({} lecteurs en parallèle). Détail : Cache > Diagnostic de vitesse.", "3 s average: read + decode {:.0} ms/image\n({} parallel readers). Details: Cache > Speed diagnostic.", tp.2, app.cache.n_workers);
    }
    if app.playing {
        parts.push(format!("{:.1} fps{}", app.real_fps, if app.waiting { crate::i18n::tr("  (attente)") } else { "" }));
    }
    let miss = app.a.as_ref().unwrap().shared.bad_frames();
    if !miss.is_empty() {
        parts.push(crate::tf!("⚠ {} manquante(s)", "⚠ {} missing", miss.len()));
    }
    let right = crate::tf!(
        "cache {n}/{}  ·  {used:.1}/{tot:.0} Go",
        "cache {n}/{}  ·  {used:.1}/{tot:.0} GB",
        app.last - app.first + 1
    );
    (parts.join("  ·  "), right, tip)
}

// ====================================================================== barre d'annotation
/// Petit triangle en haut à droite d'un bouton : un menu est disponible (appui long / clic droit).
fn menu_mark(ui: &egui::Ui, r: Rect) {
    let (x, y) = (r.right() - 3.0, r.top() + 3.0);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![pos2(x - 6.0, y), pos2(x, y), pos2(x, y + 6.0)],
        Color32::from_gray(200),
        Stroke::NONE,
    ));
}

/// Appui long (0,4 s) ou clic droit sur un bouton : ouvre son menu.
/// Renvoie (clic normal à traiter, menu ouvert).
fn hold_menu(ui: &egui::Ui, resp: &egui::Response, id: &str) -> (bool, bool) {
    let (k_start, k_open, k_skip) =
        (egui::Id::unique((id, "start")), egui::Id::unique((id, "open")), egui::Id::unique((id, "skip")));
    let now = ui.input(|i| i.time);
    let mut open: bool = ui.data(|d| d.get_temp(k_open)).unwrap_or(false);
    let mut skip: bool = ui.data(|d| d.get_temp(k_skip)).unwrap_or(false);
    if resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
        let start: f64 = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(k_start, || now));
        if !open && now - start > 0.4 {
            open = true;
            skip = true;
        }
        ui.ctx().request_repaint();
    } else {
        ui.data_mut(|d| d.remove::<f64>(k_start));
    }
    if resp.secondary_clicked() {
        open = !open;
    }
    let mut clicked = resp.clicked();
    if clicked && skip {
        clicked = false;
    }
    if !resp.is_pointer_button_down_on() {
        skip = false;
    }
    if clicked {
        open = false;
    }
    ui.data_mut(|d| {
        d.insert_temp(k_open, open);
        d.insert_temp(k_skip, skip);
    });
    (clicked, open)
}

/// Menu à côté d'un bouton de la barre de droite (icône + libellé). Renvoie l'élément choisi.
fn popup_menu(ui: &egui::Ui, id: &str, btn: Rect, items: &[(&str, &str)], cur: usize) -> Option<usize> {
    let k_open = egui::Id::unique((id, "open"));
    let mut pick = None;
    let resp = egui::Area::new(egui::Id::unique((id, "area")))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(pos2(btn.left() - 6.0, btn.top()))
        .constrain(true)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                let w = items
                    .iter()
                    .map(|(_, l)| {
                        ui.painter().layout_no_wrap(l.to_string(), FontId::proportional(14.0), Color32::WHITE).size().x
                    })
                    .fold(0.0, f32::max)
                    + 44.0;
                for (i, (icon, label)) in items.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(w.max(120.0), 28.0), Sense::click());
                    let bg = if i == cur {
                        Color32::from_rgb(30, 123, 242)
                    } else if resp.hovered() {
                        Color32::from_gray(60)
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(r, 4.0, bg);
                    icons::draw(
                        ui.painter(),
                        Rect::from_min_size(r.min + vec2(4.0, 4.0), vec2(20.0, 20.0)),
                        icon,
                        icons::FG,
                    );
                    ui.painter().text(
                        pos2(r.left() + 32.0, r.center().y),
                        Align2::LEFT_CENTER,
                        *label,
                        FontId::proportional(14.0),
                        Color32::WHITE,
                    );
                    if resp.clicked() {
                        pick = Some(i);
                    }
                }
            });
        })
        .response;
    let outside = ui.input(|i| i.pointer.any_pressed())
        && !resp.contains_pointer()
        && !btn.contains(ui.input(|i| i.pointer.interact_pos()).unwrap_or_default());
    if pick.is_some() || outside || ui.input(|i| i.key_pressed(Key::Escape)) {
        ui.data_mut(|d| d.insert_temp(k_open, false));
    }
    pick
}

/// Fenêtre des métadonnées complètes (même style que les infos générales).
fn meta_overlay(app: &mut App, ctx: &egui::Context, btn: Rect) {
    let slots: Vec<usize> = [0usize, 1]
        .into_iter()
        .filter(|w| if *w == 0 { app.a.is_some() } else { app.b.is_some() && app.b_active() })
        .collect();
    let data: Vec<(usize, Option<(std::path::PathBuf, Arc<Vec<(String, String)>>)>)> =
        slots.iter().map(|&w| (w, app.slot_metadata(w))).collect();
    // hauteur fixe (≈ 80 % de la fenêtre) : avec beaucoup de métadonnées, l'ascenseur reste lisible.
    // Ancré par le haut : un ancrage centré sur le bouton laissait egui réduire la zone à 2-3 lignes.
    let scr = ctx.content_rect();
    let h = (scr.height() * 0.8 - 70.0).clamp(160.0, 1400.0);
    let top = (btn.center().y - h / 2.0 - 12.0).clamp(scr.top() + 8.0, (scr.bottom() - h - 32.0).max(scr.top() + 8.0));
    egui::Area::new(egui::Id::unique("media_meta"))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(pos2(btn.left() - 6.0, top))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(Color32::from_black_alpha(215))
                .corner_radius(6)
                .stroke(Stroke::new(1.0, Color32::from_gray(70)))
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_max_width(640.0);
                    if data.is_empty() {
                        ui.label(crate::i18n::tr("Aucun média chargé"));
                        return;
                    }
                    egui::ScrollArea::vertical().max_height(h).min_scrolled_height(h).show(ui, |ui| {
                        for (k, (w, d)) in data.iter().enumerate() {
                            if k > 0 {
                                ui.add_space(6.0);
                                ui.separator();
                            }
                            let (tag, col) = if *w == 0 { ("A", A_C) } else { ("B", B_C) };
                            let Some((path, list)) = d else { continue };
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(tag).color(col).strong().size(15.0));
                                ui.label(
                                    RichText::new(
                                        path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                                    )
                                    .color(Color32::WHITE)
                                    .strong(),
                                );
                            });
                            if list.is_empty() {
                                ui.label(
                                    RichText::new(crate::i18n::tr("Aucune métadonnée lisible"))
                                        .color(Color32::from_gray(160)),
                                );
                                continue;
                            }
                            egui::Grid::new(("meta_grid", *w)).num_columns(2).spacing([14.0, 3.0]).striped(true).show(
                                ui,
                                |ui| {
                                    for (l, val) in list.iter() {
                                        ui.label(RichText::new(l).color(Color32::from_gray(170)));
                                        ui.add(egui::Label::new(RichText::new(val).color(Color32::WHITE)).wrap());
                                        ui.end_row();
                                    }
                                },
                            );
                        }
                    });
                });
        });
}

/// Couleurs proposées pour les annotations (5 lignes de 6).
const ANNOT_PALETTE: [u32; 30] = [
    0x000000, 0xFFFFFF, 0xD1D3D4, 0xA7A9AC, 0x808285, 0x58595B, //
    0xB31564, 0xE61B1B, 0xFF5500, 0xFFAA00, 0xFFCE00, 0xFFE600, //
    0xA2E61B, 0x26E600, 0x008055, 0x00AACC, 0x004DE6, 0x3D00B8, //
    0x6600CC, 0x600080, 0xF7D7C4, 0xBB9167, 0x8E562E, 0x613D30, //
    0xFF80FF, 0xFFC680, 0xFFFF80, 0x80FF9E, 0x80D4FF, 0xB8B0FF,
];

fn rgb_hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Pastille de couleur des annotations : un clic ouvre une palette de couleurs prédéfinies.
fn color_palette_button(app: &mut App, ui: &mut egui::Ui) {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 18.0), Sense::click());
    let resp = resp.on_hover_text(crate::i18n::tr("Couleur des annotations"));
    ui.painter().rect(rect, 3.0, app.annot_color, Stroke::new(1.0, Color32::from_gray(90)), egui::StrokeKind::Inside);
    egui::Popup::menu(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::RectAlign::LEFT_START)
        .show(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Couleurs")).color(Color32::WHITE).strong());
            ui.add_space(4.0);
            let cell = 26.0;
            for row in ANNOT_PALETTE.chunks(6) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for &v in row {
                        let c = rgb_hex(v);
                        let (r, resp) = ui.allocate_exact_size(vec2(cell, cell), Sense::click());
                        let cur = app.annot_color == c;
                        let stroke = if cur {
                            Stroke::new(2.0, Color32::WHITE)
                        } else if resp.hovered() {
                            Stroke::new(1.5, Color32::from_gray(200))
                        } else {
                            Stroke::new(1.0, Color32::from_gray(70))
                        };
                        ui.painter().rect(r, 2.0, c, stroke, egui::StrokeKind::Inside);
                        if resp.clicked() {
                            app.annot_color = c;
                            ui.close();
                        }
                    }
                });
            }
        });
}

/// Confirmation de « Effacer toutes les annotations » (menu de la corbeille).
fn confirm_clear_all(app: &mut App, ctx: &egui::Context, btn: Rect) {
    let n = app.notes_path().map(|p| app.store.notes(&p).frames.len()).unwrap_or(0);
    egui::Area::new(egui::Id::unique("confirm_clear_all"))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_CENTER)
        .fixed_pos(pos2(btn.left() - 6.0, btn.center().y))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(10).show(ui, |ui| {
                ui.label(
                    RichText::new(crate::tf!(
                        "Effacer les annotations des {n} frames annotées de cette version ?",
                        "Delete the annotations of the {n} annotated frames of this version?"
                    ))
                    .color(Color32::WHITE),
                );
                ui.label(
                    RichText::new(crate::i18n::tr("La note et le statut de la version sont gardés."))
                        .color(Color32::from_gray(170)),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(n > 0, egui::Button::new(crate::i18n::tr("Effacer tout"))).clicked() {
                        app.clear_all_shapes();
                        app.confirm_clear_all = false;
                    }
                    if ui.button(crate::i18n::tr("Annuler")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        app.confirm_clear_all = false;
                    }
                });
            });
        });
}

/// Fenêtre de correction couleur (même style que les infos générales), à gauche du bouton.
fn cc_overlay(app: &mut App, ctx: &egui::Context, btn: Rect) {
    egui::Area::new(egui::Id::unique("color_correction"))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_CENTER)
        .fixed_pos(pos2(btn.left() - 6.0, btn.center().y))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(Color32::from_black_alpha(215))
                .corner_radius(6)
                .stroke(Stroke::new(1.0, Color32::from_gray(70)))
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_width(330.0);
                    ui.label(RichText::new(crate::i18n::tr("Correction couleur")).color(Color32::WHITE).strong());
                    ui.add_space(4.0);
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(crate::i18n::tr("Appliquer à")).color(Color32::from_gray(170)));
                        for (w, tag, col) in [(0usize, "A", A_C), (1, "B", B_C)] {
                            changed |=
                                ui.checkbox(&mut app.cc_slots[w], RichText::new(tag).color(col).strong()).changed();
                        }
                    });
                    ui.add_space(4.0);
                    let g = &mut app.cc;
                    let def = crate::color::Grade::default();
                    egui::Grid::new("cc_grid").num_columns(3).spacing([10.0, 6.0]).show(ui, |ui| {
                        let rows: [(&str, &mut f32, f32, std::ops::RangeInclusive<f32>); 6] = [
                            (crate::i18n::tr("Saturation"), &mut g.saturation, def.saturation, 0.0..=3.0),
                            (crate::i18n::tr("Contraste"), &mut g.contrast, def.contrast, 0.25..=3.0),
                            (crate::i18n::tr("Gamma"), &mut g.gamma, def.gamma, 0.2..=4.0),
                            (crate::i18n::tr("Gain"), &mut g.gain, def.gain, 0.0..=8.0),
                            (crate::i18n::tr("Offset"), &mut g.offset, def.offset, -0.5..=0.5),
                            (crate::i18n::tr("Teinte (vert ↔ magenta)"), &mut g.tint, def.tint, -1.0..=1.0),
                        ];
                        for (label, v, d, range) in rows {
                            ui.label(RichText::new(label).color(Color32::from_gray(200)));
                            changed |= ui
                                .add(egui::Slider::new(v, range).max_decimals(3).clamping(egui::SliderClamping::Never))
                                .changed();
                            // petit bouton : remet cette ligne seule à sa valeur par défaut
                            let tip = crate::tf!("Réinitialiser {} ({})", "Reset {} ({})", label.to_lowercase(), d);
                            let r = ui
                                .add_enabled_ui(*v != d, |ui| icons::button(ui, "reset", vec2(20.0, 20.0), false, &tip))
                                .inner;
                            if r.clicked() {
                                *v = d;
                                changed = true;
                            }
                            ui.end_row();
                        }
                    });
                    ui.add_space(6.0);
                    let neutral = app.cc.is_identity();
                    if ui
                        .add_enabled(!neutral, egui::Button::new(crate::i18n::tr("Réinitialiser tout")))
                        .on_hover_text(crate::i18n::tr("Remet toutes les valeurs par défaut"))
                        .clicked()
                    {
                        app.cc = crate::color::Grade::default();
                        changed = true;
                    }
                    if changed {
                        app.save_cc();
                    }
                });
        });
}

/// Ligne de séparation entre deux groupes de la barre d'outils.
fn bar_sep(ui: &mut egui::Ui) {
    ui.add_space(6.0);
    let (r, _) = ui.allocate_exact_size(vec2(30.0, 2.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.5, Color32::from_gray(95)));
    ui.add_space(6.0);
}

fn annot_bar(app: &mut App, ui: &mut egui::Ui) {
    let s = vec2(34.0, 30.0);
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        if icons::button(ui, "hand", s, app.tool.is_none(), crate::i18n::tr("Naviguer (Échap)")).clicked() {
            app.tool = None;
        }
        for (k, tip) in [("free", crate::i18n::tr("Main levée (D)")), ("shape", "")] {
            if k == "shape" {
                // carré / ellipse / flèche / texte dans un seul bouton : appui long (ou clic droit) pour choisir
                let sk = app.shape_kind;
                let items = [("rect", crate::i18n::tr("Rectangle (R)")), ("ellipse", crate::i18n::tr("Ellipse (E)")), ("arrow", crate::i18n::tr("Flèche (W)")), ("text", crate::i18n::tr("Texte (T)"))];
                let cur = items.iter().position(|it| it.0 == sk).unwrap_or(0);
                let tip = crate::tf!("{} — maintenir le clic (ou clic droit) pour choisir Rectangle (R), Ellipse (E), Flèche (W) ou Texte (T)", "{} — hold the click (or right-click) to choose Rectangle (R), Ellipse (E), Arrow (W) or Text (T)", items[cur].1);
                let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("shape_menu", "open")))).unwrap_or(false);
                let r = icons::button(ui, sk, s, app.tool == Some(sk), if busy { "" } else { &tip });
                menu_mark(ui, r.rect);
                let (clicked, open) = hold_menu(ui, &r, "shape_menu");
                if clicked {
                    app.tool = Some(sk);
                }
                if open {
                    if let Some(i) = popup_menu(ui, "shape_menu", r.rect, &items, cur) {
                        app.shape_kind = items[i].0;
                        app.tool = Some(items[i].0);
                        app.settings.set("view/shape", items[i].0);
                    }
                }
                continue;
            }
            if icons::button(ui, k, s, app.tool == Some(k), tip).clicked() {
                app.tool = Some(k);
            }
        }
        ui.add_space(6.0);
        color_palette_button(app, ui);
        ui.add(egui::DragValue::new(&mut app.pen_width).range(1.0..=30.0).speed(0.1).max_decimals(0)).on_hover_text(crate::i18n::tr("Épaisseur du trait"));
        bar_sep(ui);
        if icons::button(ui, "eye", s, app.show_annotations, crate::i18n::tr("Afficher / masquer les annotations")).clicked() {
            app.show_annotations = !app.show_annotations;
        }
        if icons::button(ui, "undo", s, false, crate::i18n::tr("Annuler la dernière annotation (Ctrl+Z)")).clicked() {
            app.undo_shape();
        }
        let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("trash_menu", "open")))).unwrap_or(false);
        let tip = crate::i18n::tr("Effacer les annotations de cette frame — maintenir le clic (ou clic droit) pour effacer toutes les annotations");
        let r = icons::button(ui, "trash", s, false, if busy { "" } else { tip });
        menu_mark(ui, r.rect);
        let (clicked, open) = hold_menu(ui, &r, "trash_menu");
        if clicked {
            app.clear_shapes();
        }
        if open {
            let items = [("trash", crate::i18n::tr("Effacer cette frame")), ("trash_all", crate::i18n::tr("Effacer toutes les annotations"))];
            if let Some(i) = popup_menu(ui, "trash_menu", r.rect, &items, usize::MAX) {
                if i == 0 {
                    app.clear_shapes();
                } else {
                    app.confirm_clear_all = true;
                }
            }
        }
        if app.confirm_clear_all {
            confirm_clear_all(app, ui.ctx(), r.rect);
        }
        ui.add_space(6.0);
        // précédente / suivante sur une ligne : deux demi-boutons dans la largeur des autres
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let half = vec2((s.x - 2.0) / 2.0, s.y);
            for (d, tip) in [(-1i64, crate::i18n::tr("Frame annotée précédente ([)")), (1, crate::i18n::tr("Frame annotée suivante (])"))] {
                // bouton sans icône, triangle dessiné à la taille des autres icônes (pas réduit à la demi-largeur)
                let r = icons::button(ui, "", half, false, tip);
                let c = r.rect.center();
                let (w, h) = (-6.5 * d as f32, 9.5);
                let pts = vec![pos2(c.x - w / 2.0, c.y), pos2(c.x + w / 2.0, c.y - h / 2.0), pos2(c.x + w / 2.0, c.y + h / 2.0)];
                ui.painter().add(egui::Shape::convex_polygon(pts, icons::FG, Stroke::NONE));
                if r.clicked() {
                    app.jump_annot(d);
                }
            }
        });
        bar_sep(ui);
        let tip = crate::i18n::tr("Correction couleur : saturation, contraste, gamma, gain, offset, teinte sur A, B ou les deux. Bouton éteint : les réglages sont gardés mais pas appliqués");
        let r = icons::button(ui, "grade", s, app.cc_on, tip);
        if r.clicked() {
            app.cc_on = !app.cc_on;
        }
        if app.cc_on {
            cc_overlay(app, ui.ctx(), r.rect);
        }
        if icons::button(ui, "probe", s, app.probe_on, crate::i18n::tr("Pipette : valeurs du pixel sous la souris (P)")).clicked() {
            app.probe_on = !app.probe_on;
            app.probe_text.clear();
        }
        let open = app.scopes_win.is_some();
        let tip = crate::i18n::tr("Scopes : parade RVB, waveform, vecteurscope, histogramme de l'image affichée");
        if icons::button(ui, "scope", s, open, tip).clicked() {
            app.scopes_win = if open { None } else { Some(crate::scopes::ScopesWin::open(app)) };
        }
        let tip = if app.zebra_style == 1 {
            crate::i18n::tr("Zébras : bandes animées sur les zones dont la valeur dépasse 1 — clic droit pour choisir zébras ou aplat de couleur")
        } else {
            crate::i18n::tr("Zébras : aplat fuchsia sur les zones dont la valeur dépasse 1 — clic droit pour choisir zébras ou aplat de couleur")
        };
        let r = icons::button(ui, "zebra", s, app.zebra_on, tip);
        if r.clicked() {
            app.zebra_on = !app.zebra_on;
        }
        menu_mark(ui, r.rect);
        r.context_menu(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Type de zébras")).color(Color32::from_gray(170)));
            let mut z = app.zebra_style;
            ui.radio_value(&mut z, 1, crate::i18n::tr("Zébras animés"));
            ui.radio_value(&mut z, 2, crate::i18n::tr("Aplat de couleur (fuchsia)"));
            if z != app.zebra_style {
                app.zebra_style = z;
                app.zebra_on = true;
                app.settings.set("view/zebra_style", z as i64);
                ui.close();
            }
        });
        let tip = if app.info_kind == 0 { crate::i18n::tr("Infos générales sur le ou les médias — maintenir le clic pour choisir Infos générales ou Métadonnées") } else { crate::i18n::tr("Métadonnées du ou des médias — maintenir le clic pour choisir Infos générales ou Métadonnées") };
        let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("info_menu", "open")))).unwrap_or(false);
        let r = icons::button(ui, "info", s, app.info_open, if busy { "" } else { tip });
        menu_mark(ui, r.rect);
        let (clicked, open) = hold_menu(ui, &r, "info_menu");
        if clicked {
            app.info_open = !app.info_open;
        }
        if open {
            let items = [("info", crate::i18n::tr("Infos générales")), ("meta", crate::i18n::tr("Métadonnées"))];
            if let Some(i) = popup_menu(ui, "info_menu", r.rect, &items, app.info_kind as usize) {
                app.info_kind = i as u8;
                app.info_open = true;
                app.settings.set("view/info_kind", i as i64);
            }
        }
        if app.info_open && !open {
            if app.info_kind == 0 {
                info_overlay(app, ui.ctx(), r.rect);
            } else {
                meta_overlay(app, ui.ctx(), r.rect);
            }
        }
        let tip = crate::i18n::tr("Timecode HH:MM:SS:FF à la place du n° de frame (celui du média s'il existe, sinon 00:00:00:00 au début du shot)");
        let r = icons::button(ui, "tc", s, app.show_tc, tip);
        if r.clicked() {
            app.show_tc = !app.show_tc;
            app.settings.set("view/tc", app.show_tc);
        }
        menu_mark(ui, r.rect);
        r.context_menu(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Départ du timecode")).color(Color32::from_gray(170)));
            let mut z = app.tc_zero;
            ui.radio_value(&mut z, false, crate::i18n::tr("Timecode du média (métadonnées)"));
            ui.radio_value(&mut z, true, crate::i18n::tr("Depuis 00:00:00:00 (début du shot)"));
            if z != app.tc_zero {
                app.tc_zero = z;
                app.show_tc = true;
                app.settings.set("view/tc_zero", z);
                app.settings.set("view/tc", true);
                ui.close();
            }
        });
        bar_sep(ui);
        let tip = crate::i18n::tr("Copier l'image affichée dans le presse-papiers (avec annotations et n° de frame, en tenant compte du mode de comparaison) — Ctrl+C");
        if icons::button(ui, "copy", s, false, tip).clicked() {
            crate::export::copy_view(app, &ui.ctx().clone());
        }
        let open = app.export_win.is_some();
        let tip = crate::i18n::tr("Exporter une vidéo (MP4 / ProRes) : source, taille, cadence, plage, son…");
        if icons::button(ui, "export", s, open, tip).clicked() {
            if open {
                app.export_win = None;
            } else {
                app.export_win = Some(crate::export_ui::ExportWin::open(app));
            }
        }
    });
}

fn human_size(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.2} Go", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} Mo", b / 1e6)
    } else {
        format!("{:.0} Ko", b / 1e3)
    }
}

/// Lignes d'infos d'un média : (libellé, valeur).
fn media_info(app: &App, which: usize) -> Vec<(&'static str, String)> {
    use crate::i18n::tr;
    let Some(c) = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }) else { return vec![] };
    let mut v: Vec<(&'static str, String)> = vec![];
    let seq = &c.seq;
    let movie = c.shared.movie.as_ref();
    v.push((tr("Nom"), seq.label()));
    let dir = if seq.kind == SeqKind::Movie {
        seq.movie_path.parent().map(|p| p.to_path_buf()).unwrap_or_default()
    } else {
        seq.directory.clone()
    };
    v.push((tr("Dossier"), dir.to_string_lossy().to_string()));
    let size =
        app.shown[which].as_ref().map(|f| (f.w, f.h)).or(*c.shared.size.lock()).or(movie.map(|m| (m.width, m.height)));
    if let Some((w, h)) = size {
        let par = c.par();
        let mut t = format!("{w} × {h}");
        if (par - 1.0).abs() > 1e-3 {
            t += &crate::tf!(
                "  ·  pixel ratio {par:.3} → {:.0} × {h}",
                "  ·  pixel ratio {par:.3} → {:.0} × {h}",
                w as f32 * par
            );
        }
        v.push((tr("Résolution"), t));
    }
    let fps = movie.map(|m| m.fps).unwrap_or_else(|| app.fps());
    let n = if let Some(m) = movie {
        c.shared.movie_count.load(std::sync::atomic::Ordering::Relaxed).max(m.count) as i64
    } else {
        seq.frames.len() as i64
    };
    if let Some(m) = movie {
        let mut codec = m.codec.clone();
        if !m.profile.is_empty() {
            codec += &format!(" ({})", m.profile);
        }
        v.push((tr("Codec"), codec));
        v.push((
            tr("Format pixel"),
            format!(
                "{}{}",
                m.pix_fmt,
                if m.color_space.is_empty() { String::new() } else { format!("  ·  {}", m.color_space) }
            ),
        ));
        v.push((tr("Cadence"), format!("{:.3} fps", m.fps)));
        v.push((tr("Frames"), n.to_string()));
        let dur = if m.duration > 0.0 { m.duration } else { n as f64 / fps };
        v.push((tr("Durée"), format!("{:.2} s", dur)));
        if m.bit_rate > 0 {
            v.push((tr("Débit"), format!("{:.1} Mb/s", m.bit_rate as f64 / 1e6)));
        }
        if m.file_size > 0 {
            v.push((tr("Taille"), human_size(m.file_size)));
        }
        match &m.audio {
            Some(a) => {
                let mut t = format!(
                    "{}  ·  {} Hz  ·  {} {}",
                    a.codec,
                    a.sample_rate,
                    a.channels,
                    if crate::i18n::en() { "ch." } else { "canaux" }
                );
                if !a.layout.is_empty() {
                    t += &format!(" ({})", a.layout);
                }
                if a.bit_rate > 0 {
                    t += &format!("  ·  {} kb/s", a.bit_rate / 1000);
                }
                if a.duration > 0.0 {
                    t += &format!("  ·  {:.2} s", a.duration);
                }
                v.push((tr("Son"), t));
                let st = match app.audio_tracks.get(&c.shared.uid) {
                    Some(Some(_)) => tr("piste chargée"),
                    Some(None) => tr("chargement…"),
                    None => tr("pas encore chargée"),
                };
                v.push(("", st.to_string()));
            }
            None => v.push((tr("Son"), tr("aucun").to_string())),
        }
    } else {
        v.push((
            tr("Format"),
            format!(
                "{}{}",
                seq.ext_upper(),
                if c.layers.len() > 1 {
                    crate::tf!("  ·  {} calques (AOV)", "  ·  {} layers (AOV)", c.layers.len())
                } else {
                    String::new()
                }
            ),
        ));
        if let Some(f) = app.shown[which].as_ref() {
            let d = match &f.pixels {
                crate::readers::Pixels::F16(_) => tr("demi-flottant (half)"),
                crate::readers::Pixels::Rgb16(_) => tr("demi-flottant (half), RGB"),
                crate::readers::Pixels::U8(_) => tr("8 bits"),
                crate::readers::Pixels::Yuv(_) => "YUV 8 bits",
            };
            v.push((tr("En mémoire"), d.to_string()));
        }
        v.push((tr("Frames"), format!("{n}  ({} - {})", seq.first(), seq.last())));
        let miss = seq.bad_frames().len();
        if miss > 0 {
            v.push((tr("Manquantes"), miss.to_string()));
        }
        v.push((tr("Durée"), crate::tf!("{:.2} s à {} fps", "{:.2} s at {} fps", n as f64 / fps, fps)));
        let total: u64 = seq.sizes.values().sum();
        if total > 0 {
            v.push((tr("Taille"), human_size(total)));
        }
        v.push((tr("Son"), tr("aucun").to_string()));
    }
    v.push((tr("Entrée"), c.colorspace.clone()));
    v
}

/// Fenêtre d'infos : fond noir transparent, collée à gauche du bouton.
fn info_overlay(app: &mut App, ctx: &egui::Context, btn: Rect) {
    let slots: Vec<usize> = [0usize, 1]
        .into_iter()
        .filter(|w| if *w == 0 { app.a.is_some() } else { app.b.is_some() && app.b_active() })
        .collect();
    let area = egui::Area::new(egui::Id::unique("media_info"))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_CENTER)
        .fixed_pos(pos2(btn.left() - 6.0, btn.center().y))
        .constrain(true);
    area.show(ctx, |ui| {
        egui::Frame::NONE
            .fill(Color32::from_black_alpha(215))
            .corner_radius(6)
            .stroke(Stroke::new(1.0, Color32::from_gray(70)))
            .inner_margin(12)
            .show(ui, |ui| {
                ui.set_max_width(520.0);
                if slots.is_empty() {
                    ui.label(crate::i18n::tr("Aucun média chargé"));
                    return;
                }
                for (k, w) in slots.iter().enumerate() {
                    if k > 0 {
                        ui.add_space(6.0);
                        ui.separator();
                    }
                    let (tag, col) = if *w == 0 { ("A", A_C) } else { ("B", B_C) };
                    ui.label(RichText::new(tag).color(col).strong().size(15.0));
                    egui::Grid::new(("info_grid", *w)).num_columns(2).spacing([14.0, 3.0]).show(ui, |ui| {
                        for (l, val) in media_info(app, *w) {
                            ui.label(RichText::new(l).color(Color32::from_gray(160)));
                            ui.add(egui::Label::new(RichText::new(val).color(Color32::WHITE)).wrap());
                            ui.end_row();
                        }
                    });
                }
            });
    });
}

// ====================================================================== notes
fn notes_panel(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.label(RichText::new(crate::i18n::tr("Notes de review")).strong());
    let Some(path) = app.notes_path() else {
        ui.label("—");
        return;
    };
    let title = app.a.as_ref().map(|a| a.version.name.clone()).unwrap_or_default();
    ui.label(RichText::new(title).color(A_C));
    let status = app.store.notes(&path).status.clone();
    ui.horizontal(|ui| {
        ui.label(crate::i18n::tr("Statut :"));
        let mut ns = None;
        egui::ComboBox::from_id_salt("status").selected_text(status_label(&status)).show_ui(ui, |ui| {
            for (k, l) in STATUSES {
                if ui.selectable_label(k == status, crate::i18n::tr(l)).clicked() {
                    ns = Some(k);
                }
            }
        });
        if let Some(k) = ns {
            let n = app.store.notes(&path);
            n.status = k.to_string();
            n.save();
        }
    });
    let r = ui.add(
        egui::TextEdit::multiline(&mut app.note_text)
            .desired_rows(6)
            .desired_width(f32::INFINITY)
            .hint_text(crate::i18n::tr("Remarques générales sur cette version…")),
    );
    if r.changed() {
        app.note_dirty = Some(std::time::Instant::now());
    }
    if r.lost_focus() {
        app.save_note();
    }
    ui.add_space(4.0);
    ui.label(crate::i18n::tr("Frames annotées :"));
    let frames: Vec<(i64, String)> = {
        let n = app.store.notes(&path);
        n.frames
            .iter()
            .map(|(f, shapes)| {
                let texts: Vec<String> =
                    shapes.iter().filter(|s| s.kind == "text").filter_map(|s| s.text.clone()).collect();
                (
                    *f,
                    if texts.is_empty() {
                        crate::tf!("{} forme(s)", "{} shape(s)", shapes.len())
                    } else {
                        texts.join("; ")
                    },
                )
            })
            .collect()
    };
    let list_h = (ui.available_height() - 36.0).max(60.0);
    egui::ScrollArea::vertical().id_salt("annlist").max_height(list_h).auto_shrink([false, true]).show(ui, |ui| {
        for (f, t) in frames {
            if ui.selectable_label(f == app.frame, format!("{f} : {t}")).clicked() {
                app.stop();
                app.set_frame(f);
            }
        }
    });
    if ui.button(crate::i18n::tr("Exporter la review (PNG + notes)…")).clicked() {
        pick_export(app);
    }
}

// ====================================================================== viewer
fn content_size(app: &App) -> Vec2 {
    // espace d'affichage : A désanamorphosée (largeur × pixel aspect ratio)
    let (w, h) = app.base_size();
    vec2(w, h)
}

fn viewports(rect: Rect, mode: Mode) -> Vec<Rect> {
    if mode == Mode::Side {
        let half = (rect.width() - SEP) / 2.0;
        vec![
            Rect::from_min_size(rect.min, vec2(half, rect.height())),
            Rect::from_min_size(rect.min + vec2(half + SEP, 0.0), vec2(half, rect.height())),
        ]
    } else {
        vec![rect]
    }
}

fn to_screen(app: &App, vp: Rect, c: Vec2, p: [f32; 2]) -> Pos2 {
    vp.center() + app.pan + (vec2(p[0], p[1]) - c / 2.0) * app.zoom
}
fn to_image(app: &App, vp: Rect, c: Vec2, s: Pos2) -> [f32; 2] {
    let v = (s - vp.center() - app.pan) / app.zoom + c / 2.0;
    [v.x, v.y]
}

fn fit(app: &mut App, vp: Rect, c: Vec2) {
    app.zoom = ((vp.width() - 20.0) / c.x).min((vp.height() - 20.0) / c.y).max(0.01);
    app.pan = Vec2::ZERO;
    app.need_fit = false;
    app.fit_auto = true;
    app.fit_vp = vp.size();
}

fn set_zoom(app: &mut App, vp: Rect, c: Vec2, z: f32, anchor: Pos2) {
    app.fit_auto = false;
    let z = z.clamp(0.02, 64.0);
    let before = to_image(app, vp, c, anchor);
    app.zoom = z;
    let after = to_screen(app, vp, c, before);
    app.pan += anchor - after;
}

fn wipe_dir(app: &App) -> (Vec2, Vec2) {
    let a = app.wipe_angle.to_radians();
    let d = vec2(a.cos(), a.sin());
    (d, vec2(-d.y, d.x))
}

fn viewer(app: &mut App, ui: &mut egui::Ui) {
    let rect = ui.available_rect_before_wrap();
    let resp = ui.allocate_rect(rect, Sense::click_and_drag());
    app.viewer_size = rect.size();
    let painter = ui.painter_at(rect);
    if app.a.is_none() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            crate::i18n::tr("Double-cliquez une version dans le navigateur\n(Ctrl+double-clic : charger en B)"),
            FontId::proportional(16.0),
            Color32::from_gray(150),
        );
        return;
    }
    // images de la frame courante
    let f = app.frame;
    let (ia, ma) = app.image_for(0, f);
    let b_frame = f + app.b_offset();
    let (ib, mb) = if app.b.is_some() { app.image_for(1, b_frame) } else { (None, None) };
    app.loading = (ia.is_none() && ma.is_none()) || (app.b_active() && ib.is_none() && mb.is_none());
    if ia.is_some() || ma.is_some() {
        app.shown[0] = ia;
    }
    if app.b.is_some() && (ib.is_some() || mb.is_some()) {
        app.shown[1] = ib;
    }
    if app.b.is_none() {
        app.shown[1] = None;
    }
    app.missing = [ma, mb];
    if app.shown[0].is_none() && app.missing[0].is_none() && !app.loading {
        app.shown[0] = None;
    }
    let c = content_size(app);
    let vps = viewports(rect, app.mode);
    if app.fit_auto && app.fit_vp != vps[0].size() {
        app.need_fit = true;
    }
    if app.need_fit
        && (app.shown[0].is_some()
            || app.missing[0].is_some()
            || app.a.as_ref().map(|a| a.shared.size.lock().is_some()).unwrap_or(false))
    {
        fit(app, vps[0], c);
    }
    let wipe_c = app.wipe_pos.unwrap_or([c.x / 2.0, c.y / 2.0]);
    let vp_at = |pos: Pos2| -> (usize, Rect) {
        for (i, v) in vps.iter().enumerate() {
            if v.contains(pos) {
                return (i, *v);
            }
        }
        (0, vps[0])
    };
    // ---------------------------------------------------------------- souris
    let ctx = ui.ctx().clone();
    if resp.hovered() {
        let (scroll, zd, hover) = ctx.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta(), i.pointer.hover_pos()));
        if let Some(hp) = hover {
            let (_, vp) = vp_at(hp);
            if scroll.abs() > 0.0 {
                let k = (1.0f32 + 0.0030 * scroll).clamp(0.5, 2.0);
                set_zoom(app, vp, c, app.zoom * k, hp);
            } else if (zd - 1.0).abs() > 1e-4 {
                set_zoom(app, vp, c, app.zoom * zd, hp);
            }
        }
    }
    let (pointer, mods, middle_down, primary_pressed) =
        ctx.input(|i| (i.pointer.interact_pos(), i.modifiers, i.pointer.middle_down(), i.pointer.primary_pressed()));
    if resp.drag_started() {
        let pos = ctx.input(|i| i.pointer.press_origin()).or(pointer).unwrap_or(rect.center());
        let (_, vp) = vp_at(pos);
        if middle_down || mods.alt || !resp.dragged_by(egui::PointerButton::Primary) {
            app.drag = Some("pan");
        } else if let Some(t) = app.tool {
            if t != "text" {
                let ip = to_image(app, vp, c, pos);
                app.draft = Some(Shape {
                    kind: t.into(),
                    pts: vec![ip, ip],
                    color: color_hex(app.annot_color),
                    width: app.pen_width,
                    text: None,
                    size: None,
                });
                app.drag = Some("draw");
            }
        } else if app.mode == Mode::Wipe {
            let cs = to_screen(app, vp, c, wipe_c);
            let (d, _) = wipe_dir(app);
            let handle = cs - d * 90.0;
            let v = pos - cs;
            let dist = (v.x * -d.y + v.y * d.x).abs();
            if (pos - handle).length() < 14.0 {
                app.drag = Some("wipe_rot");
            } else if dist < 12.0 || (pos - cs).length() < 16.0 {
                app.drag = Some("wipe_move");
            } else {
                app.drag = Some("pan");
            }
        } else {
            app.drag = Some("pan");
        }
    }
    if resp.dragged() {
        let delta = resp.drag_delta();
        if let Some(pos) = pointer {
            let (_, vp) = vp_at(pos);
            match app.drag {
                Some("pan") => {
                    app.pan += delta;
                    app.fit_auto = false;
                }
                Some("draw") => {
                    let ip = to_image(app, vp, c, pos);
                    if let Some(d) = app.draft.as_mut() {
                        if d.kind == "free" {
                            d.pts.push(ip);
                        } else if let Some(l) = d.pts.last_mut() {
                            *l = ip;
                        }
                    }
                }
                Some("wipe_move") => app.wipe_pos = Some(to_image(app, vp, c, pos)),
                Some("wipe_rot") => {
                    let cs = to_screen(app, vp, c, wipe_c);
                    let v = cs - pos;
                    let mut ang = v.y.atan2(v.x).to_degrees();
                    if mods.shift {
                        ang = (ang / 15.0).round() * 15.0;
                    }
                    app.wipe_angle = ang;
                }
                _ => {}
            }
        }
    }
    if resp.drag_stopped() {
        if app.drag == Some("draw") {
            if let Some(mut d) = app.draft.take() {
                let (p0, p1) = (d.pts[0], *d.pts.last().unwrap());
                let big = (p0[0] - p1[0]).abs() + (p0[1] - p1[1]).abs() > 2.0 / app.zoom.max(1e-3);
                if big || (d.kind == "free" && d.pts.len() > 3) {
                    if d.kind == "free" && d.pts.len() > 400 {
                        let step = d.pts.len() / 400;
                        d.pts = d.pts.iter().step_by(step.max(1)).copied().collect();
                    }
                    app.add_shape(d);
                }
            }
        }
        app.drag = None;
    }
    if resp.clicked() && app.tool == Some("text") {
        if let Some(pos) = pointer {
            let (_, vp) = vp_at(pos);
            app.text_prompt = Some((to_image(app, vp, c, pos), String::new()));
        }
    }
    if resp.double_clicked() && app.tool.is_none() {
        app.need_fit = true;
    }
    let _ = primary_pressed;
    if app.mode == Mode::Wipe && app.tool.is_none() {
        if let Some(hp) = resp.hover_pos() {
            let cs = to_screen(app, vps[0], c, wipe_c);
            let (d, _) = wipe_dir(app);
            if (hp - (cs - d * 90.0)).length() < 14.0 {
                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
            }
        }
    }
    if app.tool.is_some() && resp.hovered() {
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    }
    // pipette
    if app.probe_on {
        if let Some(hp) = resp.hover_pos() {
            let (vi, vp) = vp_at(hp);
            let ip = to_image(app, vp, c, hp);
            let mut which = 0;
            if app.mode == Mode::B {
                which = 1;
            } else if app.mode == Mode::Side {
                which = vi;
            } else if app.mode == Mode::Wipe && app.shown[1].is_some() {
                let (_, n) = wipe_dir(app);
                which = if (ip[0] - wipe_c[0]) * n.x + (ip[1] - wipe_c[1]) * n.y > 0.0 { 0 } else { 1 };
            }
            // coordonnées d'affichage -> pixels du fichier (place du slot, pixel aspect ratio)
            let to_file = |which: usize| -> Option<(f32, f32, usize)> {
                let f = app.shown[which].as_ref()?;
                let r = app.slot_rect(which);
                Some(((ip[0] - r[0]) * f.w as f32 / r[2], (ip[1] - r[1]) * f.h as f32 / r[3], which))
            };
            // superposition / différence : A et B sont au même endroit, on donne les deux
            let both = matches!(app.mode, Mode::Overlay | Mode::Diff) && app.shown[1].is_some();
            let pts: Vec<(f32, f32, usize)> = if both {
                [0, 1].into_iter().filter_map(to_file).collect()
            } else {
                to_file(which).into_iter().collect()
            };
            app.loupe = pts.first().map(|p| (hp, p.0, p.1, p.2));
            if pts.is_empty() {
                app.probe_text.clear();
            } else {
                app.update_probes(pts);
            }
            ctx.set_cursor_icon(egui::CursorIcon::None);
        } else {
            app.loupe = None;
            if !app.probe_text.is_empty() {
                app.probe_text.clear();
                app.probe_last.clear();
            }
        }
    } else {
        app.loupe = None;
    }
    // ---------------------------------------------------------------- rendu GPU
    let ppp = ctx.pixels_per_point();
    let tr = |which: usize| -> Arc<crate::color::ColorTransform> {
        let cl = if which == 0 { app.a.as_ref() } else { app.b.as_ref() };
        // cache 8 bits : image déjà convertie, le GPU l'affiche telle quelle
        let baked = app.shown[which].as_ref().map(|f| f.baked).unwrap_or(false);
        cl.filter(|_| !baked)
            .map(|c| c.transform.clone())
            .unwrap_or_else(|| Arc::new(crate::color::ColorTransform::passthrough()))
    };
    let slot = |which: usize| SlotDraw {
        frame: app.shown[which].clone(),
        missing: app.missing[which].is_some(),
        color: tr(which),
        rect: app.slot_rect(which),
        grade: app.grade_for(which),
    };
    let zebra = if app.zebra_on { app.zebra_style as u32 } else { 0 };
    if zebra == 1 {
        // zébras animés : environ 30 images/s
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
    let time = (ctx.input(|i| i.time) % 3600.0) as f32;
    let mode_code = |m: Mode| match m {
        Mode::A => 0u32,
        Mode::B => 1,
        Mode::Side => 0,
        Mode::Wipe => 2,
        Mode::Diff => 3,
        Mode::Overlay => 4,
    };
    let scale = app.zoom * ppp;
    let outline = app.mode == Mode::Overlay && (app.ov_style == 1 || app.ov_style == 2);
    let taps = ((1.0 / scale).ceil() as u32).clamp(1, if outline { 2 } else { 4 });
    let (_, n) = wipe_dir(app);
    let mask = (0..4).filter(|i| app.matte_channels[*i]).fold(0u32, |m, i| m | (1 << i));
    let tint = [app.tint.r() as f32 / 255.0, app.tint.g() as f32 / 255.0, app.tint.b() as f32 / 255.0];
    for (i, vp) in vps.iter().enumerate() {
        let mode = if app.mode == Mode::Side {
            if i == 0 {
                0
            } else {
                1
            }
        } else {
            mode_code(app.mode)
        };
        let mode = if app.b.is_none() { 0 } else { mode };
        let origin = ((vp.center() - vp.min + app.pan) - c / 2.0 * app.zoom) * ppp;
        let p = DrawParams {
            mode,
            ov_style: app.ov_style as u32,
            matte_mask: mask,
            matte_from_b: app.matte_from_b(),
            nearest: scale >= 1.5,
            taps,
            view_chan: app.view_chan as u32,
            base_size: [c.x, c.y],
            wipe_c,
            wipe_n: [n.x, n.y],
            diff_gain: app.diff_gain,
            opacity: app.opacity,
            tint,
            bg: [BG.r() as f32 / 255.0, BG.g() as f32 / 255.0, BG.b() as f32 / 255.0],
            img_origin: [origin.x, origin.y],
            scale,
            zebra,
            time,
        };
        let cb = ViewerCallback { index: i, rect_px: [vp.min.x * ppp, vp.min.y * ppp], a: slot(0), b: slot(1), p };
        painter.add(egui_wgpu::Callback::new_paint_callback(*vp, cb));
    }
    // ---------------------------------------------------------------- superpositions
    let shapes: Vec<Shape> = if app.show_annotations {
        let mut v = app.notes_path().map(|p| app.store.notes(&p).shapes(f).to_vec()).unwrap_or_default();
        if let Some(d) = &app.draft {
            v.push(d.clone());
        }
        v
    } else {
        vec![]
    };
    for (i, vp) in vps.iter().enumerate() {
        let p = painter.with_clip_rect(*vp);
        let img_rect = Rect::from_min_max(to_screen(app, *vp, c, [0.0, 0.0]), to_screen(app, *vp, c, [c.x, c.y]));
        let which_missing: Option<String> = if app.mode == Mode::Side {
            app.missing[i].clone()
        } else {
            match app.mode {
                Mode::B => app.missing[1].clone(),
                Mode::Wipe => app.missing[0]
                    .clone()
                    .map(|m| format!("A : {m}"))
                    .or_else(|| app.missing[1].clone().map(|m| format!("B : {m}"))),
                _ => app.missing[0].clone(),
            }
        };
        if let Some(m) = which_missing {
            p.text(
                img_rect.center(),
                Align2::CENTER_CENTER,
                m,
                bold((img_rect.height() / 14.0).clamp(12.0, 48.0)),
                Color32::from_rgb(255, 80, 80),
            );
        } else if matches!(app.mode, Mode::Diff | Mode::Overlay) {
            if let Some(m) = &app.missing[1] {
                let h = (img_rect.height() / 25.0).max(12.0);
                let r = Rect::from_min_size(img_rect.min, vec2(img_rect.width(), h * 2.0));
                p.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(120, 0, 0, 200));
                p.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    format!("B : {}", m.replace('\n', " ")),
                    bold(h),
                    Color32::from_rgb(255, 200, 200),
                );
            }
        }
        // noms des AOV sur la mosaïque ContactSheet
        let is_cs = |w: usize| {
            let c = if w == 0 { app.a.as_ref() } else { app.b.as_ref() };
            c.map(|c| c.layer.as_deref() == Some(crate::readers::CONTACT)).unwrap_or(false)
        };
        let label_slot = match app.mode {
            Mode::Side => Some(i).filter(|&w| is_cs(w)),
            Mode::B => Some(1).filter(|&w| is_cs(w)),
            Mode::A => Some(0).filter(|&w| is_cs(w)),
            _ => [0, 1].into_iter().find(|&w| is_cs(w) && (w == 0 || app.b_active())),
        };
        if let Some(w) = label_slot {
            contact_labels(app, &p, w, |q| to_screen(app, *vp, c, q));
        }
        if i == 0 || app.mode != Mode::Side {
            draw_shapes(&p, &shapes, |q| to_screen(app, *vp, c, q), 1.0);
        }
        if app.mode == Mode::Side {
            let r = Rect::from_min_size(pos2(vp.right() - 34.0, vp.bottom() - 30.0), vec2(26.0, 22.0));
            p.rect_filled(r, 0.0, Color32::from_black_alpha(160));
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                if i == 0 { "A" } else { "B" },
                bold(14.0),
                if i == 0 { A_C } else { B_C },
            );
        }
    }
    if app.mode == Mode::Side && vps.len() > 1 {
        let sep = Rect::from_min_max(pos2(vps[0].right(), rect.top()), pos2(vps[1].left(), rect.bottom()));
        painter.rect_filled(sep, 0.0, Color32::from_gray(10));
        painter.vline(sep.center().x, rect.y_range(), Stroke::new(1.0, Color32::from_rgb(90, 90, 95)));
    }
    if app.mode == Mode::Wipe && app.b.is_some() {
        let cs = to_screen(app, vps[0], c, wipe_c);
        let (d, n) = wipe_dir(app);
        painter.line_segment([cs - d * 4000.0, cs + d * 4000.0], Stroke::new(1.5, Color32::from_white_alpha(220)));
        painter.circle_filled(cs, 6.0, Color32::from_white_alpha(200));
        painter.circle_filled(cs - d * 90.0, 7.0, Color32::from_rgba_unmultiplied(255, 200, 0, 230));
        painter.text(cs + n * 40.0 + d * 30.0, Align2::CENTER_CENTER, "A", bold(12.0), Color32::WHITE);
        painter.text(cs - n * 40.0 + d * 30.0, Align2::CENTER_CENTER, "B", bold(12.0), Color32::WHITE);
    }
    hud(app, &painter, rect);
    if app.probe_on {
        draw_loupe(app, &painter, rect);
    }
}

/// Nom de chaque AOV en haut à gauche de sa vignette (même grille que `readers::contact_f32`).
fn contact_labels(app: &App, p: &egui::Painter, which: usize, map: impl Fn([f32; 2]) -> Pos2) {
    let Some(c) = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }) else { return };
    let n = c.layers.len();
    if n == 0 {
        return;
    }
    let (cols, rows) = crate::readers::contact_grid(n);
    let r = app.slot_rect(which);
    let (fw, fh) = app.shown[which].as_ref().map(|f| (f.w as f32, f.h as f32)).unwrap_or((r[2], r[3]));
    let (tw, th) = ((fw / cols as f32).floor().max(1.0) * r[2] / fw, (fh / rows as f32).floor().max(1.0) * r[3] / fh);
    for (k, l) in c.layers.iter().enumerate() {
        let (x, y) = (r[0] + (k % cols) as f32 * tw, r[1] + (k / cols) as f32 * th);
        let a = map([x, y]);
        let b = map([x + tw, y + th]);
        let tile = Rect::from_min_max(a, b);
        let size = (tile.width() / 12.0).clamp(9.0, 14.0);
        let tp = p.with_clip_rect(tile.intersect(p.clip_rect()));
        let g =
            tp.layout_no_wrap(crate::readers::layer_label(l).to_string(), FontId::proportional(size), Color32::WHITE);
        let bg = Rect::from_min_size(tile.min, g.size() + vec2(8.0, 4.0));
        tp.rect_filled(bg, 0.0, Color32::from_black_alpha(170));
        tp.galley(tile.min + vec2(4.0, 2.0), g, Color32::WHITE);
        tp.rect_stroke(tile, 0.0, Stroke::new(1.0, Color32::from_white_alpha(40)), egui::StrokeKind::Inside);
    }
}

/// Nombre de pixels du fichier visibles sur le diamètre de la loupe (impair : pixel visé au centre).
const LOUPE_N: usize = 17;
const LOUPE_R: f32 = 75.0;

/// Loupe de la pipette : cercle grossi autour du pointeur, valeurs du pixel en dessous.
fn draw_loupe(app: &mut App, p: &egui::Painter, rect: Rect) {
    let Some((pos, x, y, which)) = app.loupe else { return };
    let Some(img) = app.shown[which].clone() else { return };
    let cl = if which == 0 { app.a.as_ref() } else { app.b.as_ref() };
    let Some(cl) = cl else { return };
    let cfg = config();
    let n = LOUPE_N as i64;
    let (cx, cy) = (x.floor() as i64, y.floor() as i64);
    let mut pix = Vec::with_capacity(LOUPE_N * LOUPE_N);
    for j in 0..n {
        for i in 0..n {
            let (sx, sy) = (cx + i - n / 2, cy + j - n / 2);
            if sx < 0 || sy < 0 || sx >= img.w as i64 || sy >= img.h as i64 {
                pix.push(Color32::from_gray(28));
                continue;
            }
            let v = img.pixel(sx as u32, sy as u32);
            let d = if img.baked { [v[0], v[1], v[2]] } else { cfg.apply(&cl.transform, [v[0], v[1], v[2]]) };
            let q = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
            pix.push(Color32::from_rgb(q(d[0]), q(d[1]), q(d[2])));
        }
    }
    let ci = egui::ColorImage::new([LOUPE_N, LOUPE_N], pix);
    match &mut app.loupe_tex {
        Some(t) => t.set(ci, egui::TextureOptions::NEAREST),
        None => app.loupe_tex = Some(p.ctx().load_texture("loupe", ci, egui::TextureOptions::NEAREST)),
    }
    let tex = app.loupe_tex.as_ref().unwrap().id();
    // disque texturé (éventail de triangles)
    let r = LOUPE_R;
    let mut mesh = egui::Mesh::with_texture(tex);
    mesh.vertices.push(egui::epaint::Vertex { pos, uv: pos2(0.5, 0.5), color: Color32::WHITE });
    let seg = 72u32;
    for k in 0..=seg {
        let t = k as f32 / seg as f32 * std::f32::consts::TAU;
        let d = vec2(t.cos(), t.sin());
        mesh.vertices.push(egui::epaint::Vertex {
            pos: pos + d * r,
            uv: pos2(0.5 + d.x * 0.5, 0.5 + d.y * 0.5),
            color: Color32::WHITE,
        });
        if k > 0 {
            mesh.indices.extend_from_slice(&[0, k, k + 1]);
        }
    }
    p.add(egui::Shape::mesh(mesh));
    p.circle_stroke(pos, r, Stroke::new(3.0, Color32::from_black_alpha(200)));
    p.circle_stroke(pos, r, Stroke::new(1.5, Color32::WHITE));
    // pixel visé
    let cell = 2.0 * r / LOUPE_N as f32;
    let cr = Rect::from_center_size(pos, vec2(cell, cell));
    p.rect_stroke(cr, 0.0, Stroke::new(2.0, Color32::BLACK), egui::StrokeKind::Outside);
    p.rect_stroke(cr, 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Outside);
    // valeurs sous le cercle (au-dessus si on est en bas de l'écran)
    if app.probe_text.is_empty() {
        return;
    }
    let g = p.layout_no_wrap(app.probe_text.clone(), FontId::monospace(12.0), Color32::WHITE);
    let size = g.size() + vec2(14.0, 10.0);
    let mut top = pos.y + r + 8.0;
    if top + size.y > rect.bottom() - 4.0 {
        top = pos.y - r - 8.0 - size.y;
    }
    let left = (pos.x - size.x / 2.0).clamp(rect.left() + 4.0, (rect.right() - size.x - 4.0).max(rect.left() + 4.0));
    let br = Rect::from_min_size(pos2(left, top), size);
    p.rect_filled(br, 4.0, Color32::from_black_alpha(190));
    p.galley(br.min + vec2(7.0, 5.0), g, Color32::WHITE);
}

/// Dessine les annotations ; `map` convertit les coordonnées image en écran ; `k` = échelle des épaisseurs.
pub fn draw_shapes(p: &egui::Painter, shapes: &[Shape], map: impl Fn([f32; 2]) -> Pos2, k: f32) {
    for s in shapes {
        let col = parse_color(&s.color);
        let w = s.width * k;
        let st = Stroke::new(w, col);
        let pts: Vec<Pos2> = s.pts.iter().map(|q| map(*q)).collect();
        match s.kind.as_str() {
            "ellipse" | "rect" if pts.len() >= 2 => {
                let r = Rect::from_two_pos(pts[0], *pts.last().unwrap());
                if s.kind == "rect" {
                    p.rect_stroke(r, 0.0, st, egui::StrokeKind::Middle);
                } else {
                    let n = 96;
                    let e: Vec<Pos2> = (0..n)
                        .map(|i| {
                            let t = i as f32 / n as f32 * std::f32::consts::TAU;
                            pos2(r.center().x + r.width() / 2.0 * t.cos(), r.center().y + r.height() / 2.0 * t.sin())
                        })
                        .collect();
                    p.add(egui::Shape::closed_line(e, st));
                }
            }
            "arrow" if pts.len() >= 2 => {
                let (a, b) = (pts[0], *pts.last().unwrap());
                p.line_segment([a, b], st);
                let ang = (b.y - a.y).atan2(b.x - a.x);
                let l = (12.0 * k).max(w * 4.0);
                let h1 = pos2(b.x - l * (ang - 0.45).cos(), b.y - l * (ang - 0.45).sin());
                let h2 = pos2(b.x - l * (ang + 0.45).cos(), b.y - l * (ang + 0.45).sin());
                p.add(egui::Shape::convex_polygon(vec![b, h1, h2], col, Stroke::new(w * 0.5, col)));
            }
            "free" if pts.len() >= 2 => {
                p.add(egui::Shape::line(pts, st));
            }
            "text" if !pts.is_empty() => {
                let size = (s.size.unwrap_or(22.0) * k).max(6.0);
                let t = s.text.clone().unwrap_or_default();
                let font = bold(size);
                let o = (size / 12.0).max(1.0);
                for (dx, dy) in [(-o, 0.0), (o, 0.0), (0.0, -o), (0.0, o), (-o, -o), (o, o), (-o, o), (o, -o)] {
                    p.text(
                        pts[0] + vec2(dx, dy),
                        Align2::LEFT_BOTTOM,
                        &t,
                        font.clone(),
                        Color32::from_black_alpha(200),
                    );
                }
                p.text(pts[0], Align2::LEFT_BOTTOM, &t, font, col);
            }
            _ => {}
        }
    }
}

fn hud_box(
    p: &egui::Painter,
    pos: Pos2,
    text: &str,
    font: FontId,
    col: Color32,
    bg: Color32,
    h: f32,
    align_right: bool,
) -> f32 {
    let g = p.layout_no_wrap(text.to_string(), font, col);
    let w = g.size().x + 14.0;
    let x = if align_right { pos.x - w } else { pos.x };
    p.rect_filled(Rect::from_min_size(pos2(x, pos.y), vec2(w, h)), 0.0, bg);
    p.galley(pos2(x + 7.0, pos.y + (h - g.size().y) / 2.0), g, col);
    w
}

/// « · PAR 2 » dans le HUD quand les pixels ne sont pas carrés.
fn par_suffix(c: Option<&crate::app::ClipState>) -> String {
    match c.map(|c| c.par()) {
        Some(p) if (p - 1.0).abs() > 1e-3 => format!(" · Pxl {}", fmt_par(p)),
        _ => String::new(),
    }
}
fn fmt_par(p: f32) -> String {
    let s = format!("{:.3}", p);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}
/// Valeurs anamorphiques courantes proposées dans le menu PAR.
const PAR_PRESETS: [f32; 6] = [1.0, 1.25, 1.33, 1.5, 1.8, 2.0];

fn par_menu(app: &mut App, ui: &mut egui::Ui, which: usize) {
    let (auto, over) = {
        let c = if which == 0 { app.a.as_ref().unwrap() } else { app.b.as_ref().unwrap() };
        (c.par_auto, c.par_over)
    };
    let cur = over.unwrap_or(auto);
    let mut text = RichText::new(fmt_par(cur));
    if over.is_some() {
        text = text.color(Color32::from_rgb(255, 170, 60));
    }
    ui.label(crate::i18n::tr("Pxl :"));
    let mut pick: Option<Option<f32>> = None;
    let id = egui::Id::unique(("par_custom", which));
    egui::ComboBox::from_id_salt(("par", which))
        .selected_text(text)
        .width(44.0)
        .height(400.0)
        .show_ui(ui, |ui| {
            ui.label(RichText::new("pixel ratio").small().weak());
            if ui.selectable_label(over.is_none(), crate::tf!("Auto ({})", "Auto ({})", fmt_par(auto))).clicked() {
                pick = Some(None);
            }
            ui.separator();
            for p in PAR_PRESETS {
                if ui.selectable_label(over.map(|o| (o - p).abs() < 1e-3).unwrap_or(false), fmt_par(p)).clicked() {
                    pick = Some(Some(p));
                }
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Autre :"));
                let mut v: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(cur);
                let r = ui.add(egui::DragValue::new(&mut v).range(0.1..=10.0).speed(0.01).fixed_decimals(3));
                ui.data_mut(|d| d.insert_temp(id, v));
                if (r.lost_focus() || r.drag_stopped() || ui.button("OK").clicked()) && (v - cur).abs() > 1e-4 {
                    pick = Some(Some(v));
                }
            });
        })
        .response
        .on_hover_text(crate::tf!(
        "Pixel aspect ratio (anamorphique : 2, 1.8…)\nMétadonnées : {}{}\nLe choix forcé est mémorisé pour ce média.",
        "Pixel aspect ratio (anamorphic: 2, 1.8…)\nMetadata: {}{}\nA forced value is remembered for this media.",
        fmt_par(auto),
        if over.is_some() { if crate::i18n::en() { "  ·  forced" } else { "  ·  forcé" } } else { "" }
    ));
    if let Some(p) = pick {
        ui.data_mut(|d| d.remove::<f32>(id));
        app.set_par(which, p);
    }
}

fn hud(app: &App, p: &egui::Painter, rect: Rect) {
    if !app.hud {
        return;
    }
    let Some(a) = &app.a else { return };
    let f = app.frame;
    let bg = Color32::from_black_alpha(150);
    let x0 = rect.left() + 8.0;
    let y0 = rect.top() + 8.0;
    let big = if app.show_tc { app.timecode(f) } else { format!("{f}") };
    let fw = hud_box(p, pos2(x0, y0), &big, bold(22.0), Color32::WHITE, bg, 30.0, false).max(120.0);
    // frames manquantes
    let bad: Vec<i64> = a.shared.bad_frames().into_iter().filter(|b| *b >= app.first && *b <= app.last).collect();
    let mut miss = String::new();
    if !bad.is_empty() {
        let pl = if bad.len() > 1 { "s" } else { "" };
        miss = crate::tf!(
            "{} manquante{pl} / illisible{pl} : {}",
            "{} missing / unreadable: {}",
            bad.len(),
            scanner::ranges(&bad)
        );
    }
    let other: Vec<_> = a
        .version
        .sequences
        .iter()
        .filter(|s| s.kind == SeqKind::Images && !Arc::ptr_eq(s, &a.seq) && s.has_bad())
        .collect();
    if !other.is_empty() {
        let nb: usize = other.iter().map(|s| s.bad_frames().len()).sum();
        miss += &crate::tf!(
            "{}+{nb} dans {} autre{} séq.",
            "{}+{nb} in {} other{} seq.",
            if miss.is_empty() { crate::i18n::tr("Séquence lue complète   ·   ") } else { "   ·   " },
            other.len(),
            if other.len() > 1 { "s" } else { "" }
        );
    }
    // lignes de droite
    let res = |which: usize| -> String {
        let c = if which == 0 { app.a.as_ref() } else { app.b.as_ref() };
        if let Some(fr) = &app.shown[which] {
            return format!("{}×{}{}", fr.w, fr.h, par_suffix(c));
        }
        c.and_then(|c| *c.shared.size.lock())
            .map(|(w, h)| format!("{w}×{h}{}", par_suffix(c)))
            .unwrap_or_else(|| "…".into())
    };
    let mut right = vec![];
    if app.hud_info {
        right.push(format!("A : {}   ·   {}", res(0), a.label()));
    }
    if let Some(b) = app.b.as_ref().filter(|_| app.hud_info) {
        if app.mode != Mode::A {
            right.push(format!("B : {}   ·   {}", res(1), b.label()));
        }
    }
    let small = FontId::proportional(12.0);
    let right_w = right
        .iter()
        .map(|s| p.layout_no_wrap(s.clone(), small.clone(), Color32::WHITE).size().x + 24.0)
        .fold(0.0, f32::max)
        .min(rect.width() * 0.45);
    if !miss.is_empty() {
        let xm = x0 + fw + 6.0;
        let maxw = (rect.right() - xm - right_w - 20.0).max(100.0);
        let mut job = egui::text::LayoutJob::simple_singleline(miss, bold(15.0), WARN_C);
        job.wrap = egui::text::TextWrapping::truncate_at_width(maxw);
        let g = p.layout_job(job);
        p.rect_filled(Rect::from_min_size(pos2(xm, y0), vec2(g.size().x + 14.0, 30.0)), 0.0, bg);
        p.galley(pos2(xm + 7.0, y0 + (30.0 - g.size().y) / 2.0), g, WARN_C);
    }
    let n = f - app.first + 1;
    let tot = app.last - app.first + 1;
    let mut sub = format!("{n} / {tot}");
    if app.b.is_some() && app.b_offset() != 0 {
        sub += &format!(
            "   ·   B : {}",
            app.b.as_ref().map(|b| b.shared.map(f + app.b_offset())).unwrap_or(f + app.b_offset())
        );
    }
    if app.loading {
        sub += crate::i18n::tr("   ·   chargement…");
    }
    if app.playing && app.waiting {
        sub += crate::i18n::tr("   ·   attente du cache");
    }
    let mut y = y0 + 36.0;
    hud_box(p, pos2(x0, y), &sub, small.clone(), Color32::WHITE, Color32::from_black_alpha(140), 18.0, false);
    y += 20.0;
    if !a.version.range_warning.is_empty() && !a.version.validated {
        hud_box(
            p,
            pos2(x0, y),
            &crate::tf!("⚠ Plage ≠ version précédente : {}", "⚠ Range ≠ previous version: {}", a.version.range_warning),
            bold(13.0),
            WARN_C,
            bg,
            20.0,
            false,
        );
    }
    for (i, s) in right.iter().enumerate() {
        let mut job = egui::text::LayoutJob::simple_singleline(s.clone(), small.clone(), Color32::WHITE);
        job.wrap = egui::text::TextWrapping::truncate_at_width((rect.width() * 0.45 - 24.0).max(150.0));
        let g = p.layout_job(job);
        let w = g.size().x + 12.0;
        let r = Rect::from_min_size(pos2(rect.right() - w - 8.0, y0 + i as f32 * 20.0), vec2(w, 18.0));
        p.rect_filled(r, 0.0, Color32::from_black_alpha(140));
        p.galley(pos2(r.left() + 6.0, r.top() + (18.0 - g.size().y) / 2.0), g, Color32::WHITE);
    }
    let yb = rect.bottom() - 26.0;
    hud_box(
        p,
        pos2(x0, yb),
        &format!("{:.0} %", app.zoom * 100.0),
        small,
        Color32::WHITE,
        Color32::from_black_alpha(140),
        18.0,
        false,
    );
}

// ====================================================================== fenêtres
fn dialogs(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if let Some(d) = &app.dialog {
        let (title, body) = (d.title.clone(), d.body.clone());
        let mut close = false;
        egui::Window::new(title).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(
            &ctx,
            |ui| {
                ui.set_max_width(560.0);
                ui.label(body);
                ui.add_space(6.0);
                if ui.button("  OK  ").clicked()
                    || ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Escape))
                {
                    close = true;
                }
            },
        );
        if close {
            app.dialog = None;
        }
    }
    if app.cache_dialog.is_some() {
        let mut close = false;
        let mut ok = false;
        egui::Window::new("Cache").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(
            &ctx,
            |ui| {
                ui.label(crate::tf!(
                    "Taille du cache en Mo (RAM totale : {} Mo)",
                    "Cache size in MB (total RAM: {} MB)",
                    crate::cache::total_ram_mb()
                ));
                ui.add(egui::DragValue::new(&mut app.cache_mb_edit).range(512..=1_000_000).speed(64.0));
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ok = true;
                    }
                    if ui.button(crate::i18n::tr("Annuler")).clicked() {
                        close = true;
                    }
                });
            },
        );
        if ok {
            app.cache.set_budget_mb(app.cache_mb_edit);
            app.settings.set("cache_mb", app.cache_mb_edit as i64);
            app.settings.save();
            close = true;
        }
        if close {
            app.cache_dialog = None;
        }
    }
    if let Some((pt, mut text)) = app.text_prompt.take() {
        let mut keep = true;
        let mut ok = false;
        egui::Window::new("Annotation")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(&ctx, |ui| {
                ui.label(crate::i18n::tr("Texte :"));
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(300.0));
                if text.is_empty() && !r.has_focus() {
                    r.request_focus();
                }
                if (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter)) {
                    ok = true;
                }
                ui.horizontal(|ui| {
                    if ui.button("OK").clicked() {
                        ok = true;
                    }
                    if ui.button(crate::i18n::tr("Annuler")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        keep = false;
                    }
                });
            });
        if ok {
            if !text.trim().is_empty() {
                app.add_shape(Shape {
                    kind: "text".into(),
                    pts: vec![pt],
                    color: color_hex(app.annot_color),
                    width: app.pen_width,
                    text: Some(text.clone()),
                    size: Some(22.0),
                });
            }
        } else if keep {
            app.text_prompt = Some((pt, text));
        }
    }
    // saisies de chemins (hors Windows : pas de sélecteur natif)
    for kind in 0..3 {
        let slot = match kind {
            0 => &mut app.root_prompt,
            1 => &mut app.file_prompt,
            _ => &mut app.export_prompt,
        };
        let Some(mut text) = slot.take() else { continue };
        let title = [
            crate::i18n::tr("Dossier projet"),
            crate::i18n::tr("Ouvrir une image / un QuickTime"),
            crate::i18n::tr("Dossier d'export de la review"),
        ][kind];
        let mut keep = true;
        let mut ok = false;
        egui::Window::new(title).collapsible(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(&ctx, |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(420.0));
            if text.is_empty() && !r.has_focus() {
                r.request_focus();
            }
            let enter = (r.has_focus() || r.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter));
            ui.horizontal(|ui| {
                ok = ui.button("OK").clicked() || enter;
                if ui.button(crate::i18n::tr("Annuler")).clicked() {
                    keep = false;
                }
            });
        });
        if ok {
            let p = std::path::PathBuf::from(text.trim().trim_matches('"'));
            match kind {
                0 => {
                    app.root_text = p.to_string_lossy().to_string();
                    app.scan_root();
                }
                1 => app.defer(crate::app::Deferred::OpenFile(p)),
                _ => crate::export::export_review(app, &p),
            }
        } else if keep {
            *match kind {
                0 => &mut app.root_prompt,
                1 => &mut app.file_prompt,
                _ => &mut app.export_prompt,
            } = Some(text);
        }
    }
    if app.show_help {
        let mut open = true;
        // déplaçable et redimensionnable ; position/taille retenues par egui
        let c = ctx.content_rect().center();
        let win = egui::Window::new(win_title(crate::i18n::tr("Raccourcis clavier")))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .movable(true)
            .default_pos(c - vec2(330.0, 290.0))
            .default_size(vec2(660.0, 580.0))
            .min_size(vec2(320.0, 200.0));
        show_win(&ctx, win, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("help").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                for (k, t) in [
                    (crate::i18n::tr("Espace"), crate::i18n::tr("lecture / pause")),
                    (crate::i18n::tr("← →  (Maj : ×10)"), crate::i18n::tr("frame précédente / suivante")),
                    (crate::i18n::tr("Début / Fin"), crate::i18n::tr("première / dernière frame")),
                    ("I / O,  Alt+X", crate::i18n::tr("point d'entrée / sortie de la boucle, effacer")),
                    (crate::i18n::tr("Molette"), crate::i18n::tr("zoom sous le curseur")),
                    (crate::i18n::tr("Clic milieu / Alt+clic"), crate::i18n::tr("déplacer l'image")),
                    (crate::i18n::tr("F, double-clic"), crate::i18n::tr("adapter à la fenêtre")),
                    (crate::i18n::tr("Double-clic / Ctrl+double-clic"), crate::i18n::tr("charger la version en A / en B (navigateur)")),
                    (crate::i18n::tr("Maj+double-clic"), crate::i18n::tr("remplacer A en gardant B (navigateur)")),
                    ("1 / 2", "zoom 100 % / 200 %"),
                    ("Ctrl+1…6", crate::i18n::tr("A, B, côte à côte, split, différence, superposition")),
                    ("↑ / ↓", crate::i18n::tr("version B suivante / précédente")),
                    ("Split", crate::i18n::tr("glisser la ligne pour la déplacer, la poignée jaune pour la tourner (Maj : pas de 15°)")),
                    ("E R W D T", crate::i18n::tr("ellipse, rectangle, flèche, main levée, texte — Échap : naviguer")),
                    ("A", crate::i18n::tr("alterner RVB → A → damier pour visualiser A")),
                    ("Ctrl+Z", crate::i18n::tr("annuler la dernière annotation")),
                    ("Ctrl+C", crate::i18n::tr("copier l'image affichée dans le presse-papiers")),
                    ("[ / ]", crate::i18n::tr("frame annotée précédente / suivante")),
                    ("P", crate::i18n::tr("pipette (valeurs du pixel)")),
                    ("H", crate::i18n::tr("masquer les infos à l'écran")),
                    ("Ctrl+F", crate::i18n::tr("viewer en plein écran (Échap : en sortir)")),
                    (crate::i18n::tr("Clic long"), crate::i18n::tr("(ou clic droit) sur une icône avec une encoche en haut à droite : ouvre un menu avec des options supplémentaires")),
                    (crate::i18n::tr("Glisser-déposer"), crate::i18n::tr("depuis l'Explorateur : sur le viewer remplace tout, sur le cadre A remplace A, sur le cadre B charge en B")),
                ] {
                    ui.label(RichText::new(k).strong());
                    ui.add(egui::Label::new(t).wrap());
                    ui.end_row();
                }
            });
            });
        });
        app.show_help = open;
    }
}

/// Message bref en bas du viewer (ex. « Image copiée »).
fn toast(app: &mut App, ctx: &egui::Context) {
    let Some((t, at)) = &app.toast else { return };
    let el = at.elapsed().as_secs_f32();
    if el > 2.2 {
        app.toast = None;
        return;
    }
    let a = (2.2 - el).min(0.4) / 0.4;
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("toast")));
    let c = ctx.content_rect();
    let font = FontId::proportional(15.0);
    let g = p.layout_no_wrap(t.clone(), font, Color32::WHITE.gamma_multiply(a));
    let r =
        egui::Rect::from_center_size(egui::pos2(c.center().x, c.bottom() - 150.0), g.size() + egui::vec2(28.0, 16.0));
    p.rect_filled(r, 8.0, Color32::from_rgba_unmultiplied(20, 110, 60, (230.0 * a) as u8));
    p.galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
    ctx.request_repaint();
}

/// Fond du bandeau de titre des fenêtres flottantes (plus sombre que le corps).
pub const WIN_TITLE_BG: Color32 = Color32::from_rgb(22, 23, 27);

/// Titre de fenêtre flottante : texte clair, en gras.
pub fn win_title(t: &str) -> RichText {
    RichText::new(t).color(Color32::from_gray(242)).strong()
}

/// Affiche une fenêtre flottante avec un bandeau de titre sombre et lisible.
/// egui peint le bandeau de la fenêtre active avec `widgets.open.weak_bg_fill` : on le remplace
/// le temps du titre, puis on remet la couleur d'origine pour le contenu (menus déroulants ouverts).
pub fn show_win<R>(
    ctx: &egui::Context,
    w: egui::Window<'_>,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<egui::InnerResponse<Option<R>>> {
    let style = ctx.global_style();
    let orig = style.visuals.widgets.open.weak_bg_fill;
    let frame = egui::Frame::window(&style).fill(WIN_TITLE_BG);
    ctx.global_style_mut(|s| s.visuals.widgets.open.weak_bg_fill = WIN_TITLE_BG);
    let r = w.title_frame(frame).show(ctx, |ui| {
        ui.style_mut().visuals.widgets.open.weak_bg_fill = orig;
        add(ui)
    });
    ctx.global_style_mut(|s| s.visuals.widgets.open.weak_bg_fill = orig);
    r
}

/// Choix du média après un glisser vers l'Explorateur (version à plusieurs médias), puis copie.
pub fn drag_choice(app: &mut App, ctx: &egui::Context) {
    let Some(c) = app.drag_choice.take() else { return };
    let mut keep = true;
    let mut pick: Option<usize> = None;
    let win = egui::Window::new(win_title(crate::i18n::tr("Média à copier")))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0]);
    show_win(ctx, win, |ui| {
        ui.label(RichText::new(c.version.name.clone()).strong());
        match &c.dest {
            Some(d) => ui.label(crate::tf!("Vers : {}", "To: {}", d.display())),
            None => ui.colored_label(
                WARN_C,
                crate::i18n::tr("Dossier de dépôt non trouvé : choisissez le dossier après le média."),
            ),
        };
        ui.add_space(6.0);
        for (i, s) in c.items.iter().enumerate() {
            if ui.add(egui::Button::new(media_label(s)).min_size(vec2(320.0, 28.0))).clicked() {
                pick = Some(i);
            }
        }
        ui.add_space(6.0);
        if ui.button(crate::i18n::tr("Annuler")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
            keep = false;
        }
    });
    if let Some(i) = pick {
        #[cfg_attr(not(windows), allow(clippy::unnecessary_lazy_evaluations))]
        let dest = c.dest.clone().or_else(|| {
            #[cfg(windows)]
            {
                rfd::FileDialog::new().set_title(crate::i18n::tr("Dossier où copier le média")).pick_folder()
            }
            #[cfg(not(windows))]
            {
                None
            }
        });
        if let Some(dest) = dest {
            let payload = drag_payload(&c.version, &c.items[i]);
            let label = media_label(&c.items[i]);
            log::info!("copie de {label} vers {}", dest.display());
            app.toast = Some((
                crate::tf!("Copie de {label} vers {}…", "Copying {label} to {}…", dest.display()),
                std::time::Instant::now(),
            ));
            let ctx2 = ctx.clone();
            let errs = app.copy_errors.clone();
            crate::dragout::copy_to(payload, dest, move |r| {
                if let Err(e) = r {
                    log::warn!("copie : {e}");
                    errs.lock().push(e);
                }
                ctx2.request_repaint();
            });
        }
        return;
    }
    if keep {
        app.drag_choice = Some(c);
    }
}
