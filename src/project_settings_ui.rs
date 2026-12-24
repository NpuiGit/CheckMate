//! Settings > Projects tab: the projects (name, root, sub-folders and their pipeline settings) and the templates they
//! start from. Everything about projects is managed here; the browser only chooses one.
//!
//! The tab edits a copy (`ProjectTab::edit`), taken by the project on "Apply". Nothing is ever written in the project's
//! folders: a template is saved on this workstation, and shared by exporting it.

use crate::app::App;
use crate::color::config;
use crate::pipeline::{canonical, compile_pattern, DeptDef, FreeTree, Item, Layout, Pipeline, Role};
use crate::projects::templates::{self, Template};
use crate::projects::{clean_path, Project};
use crate::settings_ui::{row, status};
use crate::ui::theme::{self, Controls as _, Tip as _};
use crate::ui::{footer, right};
use egui::{vec2, Color32, RichText};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const ROOT_TOKEN: &str = "(racine)";
/// page of a sub-folder and its open tab, the other tabs, the lines between the parts of the page
const PAGE: Color32 = Color32::from_gray(0x2d);
const TAB: Color32 = Color32::from_gray(0x18);
const PAGE_LINE: Color32 = Color32::from_gray(0x3c);
/// width of the names in front of the settings: project, page of a sub-folder
const NAME_W: f32 = 112.0;
const PAGE_NAME_W: f32 = 164.0;

/// Setting: name of the template preselected for new projects.
const DEFAULT_TEMPLATE: &str = "projects/default_template";

/// Settings a new project starts from.
#[derive(Clone, PartialEq)]
enum Start {
    /// template of the list
    Template(usize),
    /// profile found at the root (`checkmate_pipeline.json` of a former version)
    AtRoot,
    /// copy of another project
    Copy(String),
}

/// "New project" / "Duplicate" window.
struct NewProject {
    name: String,
    /// typed by the user: no longer follows the root's folder name
    named: bool,
    root: String,
    /// template preselected
    default: usize,
    start: Start,
    /// root to look into for a former profile, once the typing stops
    look: Option<(String, Instant)>,
    found: Option<Template>,
    answer: Option<crossbeam_channel::Receiver<(String, Option<Template>)>>,
    error: String,
}

/// Name to type: new template, or template to rename.
enum NamePrompt {
    Save,
    Rename(String),
}

enum Confirm {
    Project,
    /// sub-folder of the project edited
    Folder(usize),
    Template(String),
}

/// Path input outside Windows (no native picker there).
#[cfg_attr(windows, allow(dead_code))]
#[derive(Clone)]
enum PathPrompt {
    Import,
    Export(String),
}

pub struct ProjectTab {
    /// project edited (its id)
    id: Option<String>,
    edit: Project,
    /// former name of each sub-folder (None: added here), to keep its bookmarks when it is renamed
    was: Vec<Option<String>>,
    /// sub-folder shown below, and its settings
    folder: usize,
    pipe: Pipeline,
    dirty: bool,
    templates: Vec<Template>,
    img_ext: String,
    mov_ext: String,
    fmt_order: String,
    plate_groups: String,
    test_shot: String,
    test_name: String,
    /// version in A (path, shot, name): example of the naming test in its sub-folder
    in_a: Option<(PathBuf, String, String)>,
    /// tab being dragged (its place now)
    drag: Option<usize>,
    /// department just added: scrolled to
    show_last: bool,
    msg: String,
    new: Option<NewProject>,
    name_prompt: Option<(NamePrompt, String, String)>,
    confirm: Option<Confirm>,
    path_prompt: Option<(PathPrompt, String)>,
}

fn join(v: &[String]) -> String {
    v.join(", ")
}
fn split(s: &str) -> Vec<String> {
    s.split([',', ';']).map(|x| x.trim().trim_start_matches('.').to_string()).filter(|x| !x.is_empty()).collect()
}

/// Buttons of a dialog, at the right: Cancel, then the action. Returns (action, still open).
fn buttons(ui: &mut egui::Ui, text: &str) -> (bool, bool) {
    let (mut ok, mut keep) = (false, true);
    footer(ui, |ui| {
        right(ui, |ui| {
            ok = theme::primary(ui, "", text).clicked();
            keep = !theme::icon_text(ui, "", crate::i18n::tr("Annuler")).clicked();
        });
    });
    (ok, keep)
}

impl ProjectTab {
    pub fn open(app: &App) -> Self {
        let mut t = ProjectTab {
            id: None,
            edit: Project::default(),
            was: vec![],
            folder: 0,
            pipe: Pipeline::default(),
            dirty: false,
            templates: templates::list(),
            img_ext: String::new(),
            mov_ext: String::new(),
            fmt_order: String::new(),
            plate_groups: String::new(),
            test_shot: String::new(),
            test_name: String::new(),
            in_a: app
                .a
                .as_ref()
                .map(|a| (a.version.path.clone(), a.version.shot.clone(), a.version.name.clone()))
                .filter(|(_, s, _)| !s.is_empty()),
            drag: None,
            show_last: false,
            msg: String::new(),
            new: None,
            name_prompt: None,
            confirm: None,
            path_prompt: None,
        };
        t.select(app, app.projects.active().map(|p| p.id.clone()));
        t
    }

    /// Edits a project, from what is saved.
    fn select(&mut self, app: &App, id: Option<String>) {
        let p = app.projects.list.iter().find(|p| Some(&p.id) == id.as_ref()).or_else(|| app.projects.active());
        self.id = p.map(|p| p.id.clone());
        self.edit = p.cloned().unwrap_or_default();
        self.was = self.edit.folders.iter().map(|f| Some(f.name.clone())).collect();
        let shown = self.edit.folders.iter().position(|f| f.name == self.edit.folder).unwrap_or(0);
        self.show_folder(shown);
        self.dirty = false;
    }

    fn show_folder(&mut self, i: usize) {
        self.folder = i.min(self.edit.folders.len().saturating_sub(1));
        self.pipe = self.edit.folders.get(self.folder).cloned().unwrap_or_default();
        self.load_buffers();
    }

    fn load_buffers(&mut self) {
        self.img_ext = join(&self.pipe.image_ext);
        self.mov_ext = join(&self.pipe.movie_ext);
        self.fmt_order = join(&self.pipe.format_order);
        self.plate_groups = self
            .pipe
            .plate_groups
            .iter()
            .map(|g| if g.is_empty() { ROOT_TOKEN.to_string() } else { g.clone() })
            .collect::<Vec<_>>()
            .join(", ");
        self.load_example();
    }

    /// Example of the naming test: the version in A if it is in this sub-folder, else a name that follows the naming.
    fn load_example(&mut self) {
        let dir = self.pipe.shots_dir(Path::new(&clean_path(&self.edit.root)));
        if let Some((_, shot, name)) = self.in_a.as_ref().filter(|(p, ..)| p.starts_with(&dir)) {
            (self.test_shot, self.test_name) = (shot.clone(), name.clone());
            return;
        }
        self.test_shot = match self.pipe.item() {
            Item::Shot => "shot_0120".into(),
            Item::Asset => "asset_01".into(),
            Item::Other => crate::tf!("nom_01", "name_01"),
        };
        let std = self.pipe.departments.iter().find(|d| d.layout == Layout::Standard && d.pattern.trim().is_empty());
        self.test_name = self
            .pipe
            .version_name
            .replace("{shot}", &self.test_shot)
            .replace("{dept}", std.map_or("dept", |d| d.code()))
            .replace("{branch}", "work")
            .replace("{ver}", "004");
    }

    /// "New project" window, with the default template.
    pub fn start_new(&mut self, app: &App) {
        let default = default_template(app, &self.templates);
        self.new = Some(NewProject {
            name: String::new(),
            named: false,
            root: String::new(),
            default,
            start: Start::Template(default),
            look: None,
            found: None,
            answer: None,
            error: String::new(),
        });
    }

    pub fn show(&mut self, app: &mut App, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        ui.spacing_mut().item_spacing.y = 8.0;
        self.project_row(app, ui);
        if self.id.is_none() {
            ui.add_space(12.0);
            ui.label(tr("Aucun projet pour l'instant. « Nouveau… » demande son nom et le chemin de son dossier."));
            return;
        }
        row(ui, |ui| {
            theme::name(ui, tr("Racine du projet"), NAME_W);
            // room for the folder picker
            let w = (ui.available_width() - if cfg!(windows) { 38.0 } else { 0.0 }).max(160.0);
            self.dirty |= root_field(ui, &mut self.edit.root, w);
        });
        row(ui, |ui| self.template_row(app, ui));
        ui.add_space(8.0);
        let mut changed = false;
        // room for the last row of buttons
        let bottom = ui.max_rect().bottom() - 56.0;
        ui.scope(|ui| {
            // the tabs touch the page
            ui.spacing_mut().item_spacing.y = 0.0;
            self.folder_tabs(ui);
            egui::Frame::new()
                .fill(PAGE)
                .corner_radius(egui::CornerRadius { nw: 0, ne: 6, sw: 6, se: 6 })
                .inner_margin(egui::Margin { left: 14, right: 14, top: 12, bottom: 10 })
                .show(ui, |ui| {
                    theme::lift(ui);
                    ui.spacing_mut().item_spacing = vec2(10.0, 7.0);
                    let h = (bottom - ui.cursor().top() - 10.0).max(80.0);
                    egui::ScrollArea::vertical()
                        .id_salt(("folder_page", self.folder))
                        .max_height(h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            changed |= general_section(self, ui);
                            page_line(ui);
                            if !self.pipe.is_free() {
                                changed |= dept_section(self, ui);
                                page_line(ui);
                            }
                            changed |= formats_section(self, ui);
                        });
                });
        });
        if changed {
            self.edit.folders[self.folder] = self.pipe.clone();
            self.dirty = true;
        }
        let last = egui::Rect::from_min_max(egui::pos2(ui.max_rect().left(), bottom + 24.0), ui.max_rect().max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(last), |ui| {
            ui.horizontal(|ui| self.apply_row(app, ui));
        });
    }

    /// What was just done or prevents saving, Cancel and Apply.
    fn apply_row(&mut self, app: &mut App, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        right(ui, |ui| {
            ui.add_enabled_ui(self.dirty, |ui| {
                let apply = theme::primary(ui, "", tr("Appliquer"));
                if apply.tip(tr("Enregistre le projet et le relit")).clicked() {
                    self.apply(app);
                }
                if theme::ghost(ui, "", tr("Annuler les modifications")).clicked() {
                    let id = self.id.clone();
                    self.select(app, id);
                    self.msg.clear();
                }
            });
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                if self.dirty {
                    ui.colored_label(theme::WARN, tr("modifications non appliquées"));
                }
                if !self.msg.is_empty() {
                    ui.add(egui::Label::new(RichText::new(&self.msg).color(theme::TX2)).truncate()).tip(&self.msg);
                }
            });
        });
    }

    /// Project edited, new, duplicate, delete, name. Choosing another one is locked while changes aren't applied (they
    /// would be lost).
    fn project_row(&mut self, app: &mut App, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        row(ui, |ui| {
            let some = self.id.is_some();
            theme::name(ui, tr("Projet"), NAME_W);
            ui.add_enabled_ui(!self.dirty, |ui| {
                if some {
                    let mut pick = None;
                    theme::combo("project_edit").selected_text(&self.edit.name).width(190.0).truncate().show_ui(
                        ui,
                        |ui| {
                            for p in &app.projects.list {
                                let on = Some(&p.id) == self.id.as_ref();
                                if ui.selectable_label(on, &p.name).tip(&p.root).clicked() {
                                    pick = Some(p.id.clone());
                                }
                            }
                        },
                    );
                    if let Some(id) = pick {
                        self.select(app, Some(id));
                        self.msg.clear();
                    }
                }
                if theme::icon_text(ui, "plus", tr("Nouveau…")).tip(tr("Nouveau projet")).clicked() {
                    self.start_new(app);
                }
                if !some {
                    return;
                }
                let copy = theme::icon_text(ui, "", tr("Dupliquer…"));
                if copy
                    .tip(tr("Crée un projet avec les mêmes réglages : il ne reste que le nom et la racine à donner"))
                    .clicked()
                {
                    self.start_new(app);
                    if let (Some(n), Some(id)) = (&mut self.new, &self.id) {
                        n.start = Start::Copy(id.clone());
                    }
                }
                let delete = theme::icon_text(ui, "", tr("Supprimer"));
                if delete
                    .tip(tr("Retire le projet de la liste de CheckMate. Ses fichiers ne sont pas touchés."))
                    .clicked()
                {
                    self.confirm = Some(Confirm::Project);
                }
            });
            if some {
                right(ui, |ui| {
                    let w = (ui.available_width() - 50.0).clamp(120.0, 240.0);
                    self.dirty |= ui.add(theme::field(&mut self.edit.name, w)).changed();
                    theme::dim(ui, tr("Nom"));
                });
            }
        });
    }

    fn template_row(&mut self, app: &mut App, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        theme::name(ui, tr("Modèle"), NAME_W);
        if theme::icon_text(ui, "", tr("Enregistrer comme modèle…")).clicked() {
            match self.problem(None) {
                Some(e) => self.msg = e,
                None => {
                    self.name_prompt = Some((NamePrompt::Save, self.edit.name.clone(), String::new()));
                }
            }
        }
        let button = theme::icon_text(ui, "stack", &crate::tf!("Modèles…", "Templates…"));
        egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.template_list(app, ui));
        let save = tr("Garde sur ce poste les réglages de tous les sous-dossiers, sans le nom ni la racine, pour créer d'autres projets. Rien n'est écrit dans le projet.");
        let ai = tr(AI_TIP);
        theme::help(ui, &format!("{save}\n\n{ai}"));
    }

    /// The templates, one per row, with everything that can be done with them.
    fn template_list(&mut self, app: &mut App, ui: &mut egui::Ui) {
        let default = default_template(app, &self.templates);
        let mut done = false;
        egui::Grid::new("templates").num_columns(6).spacing([8.0, 6.0]).show(ui, |ui| {
            for i in 0..self.templates.len() {
                let t = self.templates[i].clone();
                let builtin = templates::is_builtin_name(&t.name);
                let tip = crate::i18n::tr("Modèle proposé d'abord dans « Nouveau projet… »");
                if ui.dot(i == default, "").tip(tip).clicked() {
                    app.settings.set(DEFAULT_TEMPLATE, t.name.clone());
                    app.settings.save();
                }
                ui.horizontal(|ui| {
                    let folders = t.folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ");
                    theme::title(ui, t.name.as_str()).tip(folders);
                    if i == default {
                        theme::hint(ui, crate::i18n::tr("par défaut"));
                    }
                    if builtin {
                        theme::hint(ui, crate::i18n::tr("fourni, lecture seule"));
                    }
                });
                let r = theme::icon_text(ui, "", crate::i18n::tr("Appliquer"));
                let tip = crate::i18n::tr("Remplace les sous-dossiers de ce projet par ceux du modèle");
                if r.tip(tip).clicked() {
                    self.use_template(&t);
                    done = true;
                }
                if theme::icon_text(ui, "", crate::i18n::tr("Exporter…")).clicked() {
                    self.export(&t);
                    done = true;
                }
                if !builtin {
                    if theme::icon_text(ui, "", crate::i18n::tr("Renommer…")).clicked() {
                        let p = NamePrompt::Rename(t.name.clone());
                        self.name_prompt = Some((p, t.name.clone(), String::new()));
                        done = true;
                    }
                    if theme::icon_text(ui, "trash", crate::i18n::tr("Supprimer")).clicked() {
                        self.confirm = Some(Confirm::Template(t.name.clone()));
                        done = true;
                    }
                }
                ui.end_row();
            }
        });
        ui.separator();
        if theme::icon_text(ui, "", crate::i18n::tr("Importer…"))
            .tip(crate::i18n::tr("Charger un modèle (.json) reçu d'un autre poste ou d'un autre studio"))
            .clicked()
        {
            self.import();
            done = true;
        }
        if done {
            ui.close();
        }
    }

    /// One tab per sub-folder of the project, in the order of the browser's menu: click to edit, drag to move, "✕" to
    /// remove, "+" to add. The one shown has the color of the page and touches it.
    fn folder_tabs(&mut self, ui: &mut egui::Ui) {
        const H: f32 = 32.0;
        let tr = crate::i18n::tr;
        let n = self.edit.folders.len();
        let (mut pick, mut copy, mut remove, mut free) = (None, None, None, false);
        let mut rects = Vec::with_capacity(n);
        let mut dragged = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = H;
            for (i, f) in self.edit.folders.iter().enumerate() {
                let on = i == self.folder;
                let name = if f.name.trim().is_empty() { "?" } else { f.name.trim() };
                let (col, font) = if on {
                    (theme::TX, crate::ui::bold(13.0))
                } else {
                    (theme::TX2, egui::FontId::proportional(13.0))
                };
                let text = ui.painter().layout_no_wrap(name.to_string(), font, col);
                // the last sub-folder stays: no "✕"
                let cross = if n > 1 { 34.0 } else { 14.0 };
                let (rect, _) = ui.allocate_exact_size(vec2(text.size().x + 14.0 + cross, H), egui::Sense::hover());
                let r = ui
                    .interact(rect, ui.scope_id().with(("folder_tab", i)), egui::Sense::click_and_drag())
                    .tip(tr("Glisser pour changer l'ordre dans le menu du navigateur"));
                let fill = match (on, r.hovered()) {
                    (true, _) => PAGE,
                    (_, true) => theme::CARD,
                    _ => TAB,
                };
                let round = egui::CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 };
                ui.painter().rect_filled(rect, round, fill);
                let y = rect.center().y - text.size().y / 2.0;
                ui.painter().galley(egui::pos2(rect.left() + 14.0, y), text, col);
                if r.clicked() || r.drag_started() {
                    pick = Some(i);
                }
                if r.dragged() {
                    dragged = r.interact_pointer_pos().map(|p| p.x);
                }
                if n > 1 {
                    let c = egui::pos2(rect.right() - 16.0, rect.center().y);
                    let area = egui::Rect::from_center_size(c, egui::Vec2::splat(20.0));
                    let x = ui
                        .interact(area, ui.scope_id().with(("folder_close", i)), egui::Sense::click())
                        .tip(tr("Retirer ce sous-dossier du projet"));
                    if x.hovered() {
                        ui.painter().rect_filled(area, 4.0, Color32::from_gray(0x44));
                    }
                    let fg = if x.hovered() { Color32::WHITE } else { col };
                    crate::icons::draw_sized(ui.painter(), area, "x", 12.0, fg);
                    if x.clicked() {
                        remove = Some(i);
                    }
                }
                rects.push(rect);
            }
            let add = crate::icons::Button::new("plus", vec2(28.0, 28.0), 14.0).show(ui);
            let add = add.tip(tr("Ajouter un sous-dossier"));
            egui::Popup::menu(&add).show(|ui| {
                theme::menu(ui, 230.0);
                theme::heading(ui, None, tr("Nouveau sous-dossier, avec les réglages de :"));
                for (i, f) in self.edit.folders.iter().enumerate() {
                    if theme::item(ui, "", &f.name, "").clicked() {
                        copy = Some(i);
                    }
                }
                theme::menu_line(ui);
                let entry = theme::item(ui, "", tr("Libre, sans nomenclature (ex. OUT, IN)"), "");
                free = entry.tip(tr(FREE_TIP)).clicked();
            });
        });
        if let Some(i) = remove {
            self.confirm = Some(Confirm::Folder(i));
        } else if let Some(i) = pick {
            if i != self.folder {
                self.show_folder(i);
            }
        }
        // the tabs change places under the pointer: the dragged one is followed, not the one the drag started on
        match (dragged, self.drag) {
            (Some(x), Some(i)) => self.drag_folder(i, x, &rects),
            (Some(_), None) => self.drag = Some(self.folder),
            _ => self.drag = None,
        }
        if let Some(i) = copy {
            self.add_folder(i);
        }
        if free {
            let name = self.free_name("OUT");
            let p = Pipeline::free_from(&self.edit.folders[0], &name);
            self.push_folder(p);
        }
    }

    /// Tab `i` dragged at `x`: it changes places with its neighbor once past that one's middle.
    fn drag_folder(&mut self, i: usize, x: f32, rects: &[egui::Rect]) {
        if i >= rects.len() {
            return;
        }
        let j = if i > 0 && x < rects[i - 1].center().x {
            i - 1
        } else if i + 1 < rects.len() && x > rects[i + 1].center().x {
            i + 1
        } else {
            return;
        };
        self.edit.folders.swap(i, j);
        self.was.swap(i, j);
        self.drag = Some(j);
        self.show_folder(j);
        self.dirty = true;
    }

    fn remove_folder(&mut self, i: usize) {
        if self.edit.folders.len() < 2 || i >= self.edit.folders.len() {
            return;
        }
        self.edit.folders.remove(i);
        self.was.remove(i);
        let shown = if i < self.folder { self.folder - 1 } else { self.folder };
        self.show_folder(shown);
        self.dirty = true;
    }

    /// New sub-folder with the settings of the sub-folder `from`; its path follows its name until it is applied.
    fn add_folder(&mut self, from: usize) {
        let mut p = self.edit.folders[from].clone();
        let name = self.free_name(crate::i18n::tr("nouveau"));
        if p.is_free() {
            self.push_folder(Pipeline { free: FreeTree { path: name.clone(), ..p.free.clone() }, name, ..p });
            return;
        }
        let last = p.shots_dir(Path::new("")).file_name().map(|n| n.to_string_lossy().to_string());
        if let Some(l) = last {
            p.tree = rename_shots_dir(&p.tree, &l, &name);
        }
        p.name = name;
        self.push_folder(p);
    }

    /// `base`, or `base2`… if a sub-folder already has this name.
    fn free_name(&self, base: &str) -> String {
        let taken = |n: &str| self.edit.folders.iter().any(|f| f.name == n);
        let next = (2..).map(|k| format!("{base}{k}")).find(|n| !taken(n));
        Some(base.to_string()).filter(|n| !taken(n)).or(next).unwrap_or_default()
    }

    fn push_folder(&mut self, p: Pipeline) {
        self.edit.folders.push(p);
        self.was.push(None);
        self.show_folder(self.edit.folders.len() - 1);
        self.dirty = true;
        self.msg =
            crate::i18n::tr("Sous-dossier ajouté : donnez son nom et son chemin, puis cliquez Appliquer.").into();
    }

    fn use_template(&mut self, t: &Template) {
        let old = std::mem::take(&mut self.was);
        // a sub-folder of the same name keeps its bookmarks
        self.was = t.folders.iter().map(|f| old.iter().flatten().find(|w| **w == f.name).cloned()).collect();
        self.edit.folders = t.folders.clone();
        self.show_folder(0);
        self.dirty = true;
        self.msg = crate::i18n::tr("Modèle repris : cliquez Appliquer pour l'utiliser.").into();
    }

    /// What prevents the project from being saved. `app`: also checks the name against the other projects.
    fn problem(&self, app: Option<&App>) -> Option<String> {
        if self.edit.name.trim().is_empty() {
            return Some(crate::i18n::tr("Donnez un nom au projet.").into());
        }
        if clean_path(&self.edit.root).is_empty() {
            return Some(crate::i18n::tr("Donnez le chemin de la racine du projet.").into());
        }
        if app.is_some_and(|a| name_taken(a, &self.edit.name, self.id.as_deref())) {
            return Some(crate::i18n::tr("Un autre projet porte déjà ce nom.").into());
        }
        for (i, f) in self.edit.folders.iter().enumerate() {
            if let Some(e) = validate(f) {
                return Some(format!("{} : {e}", f.name));
            }
            if self.edit.folders[..i].iter().any(|x| x.name == f.name) {
                return Some(crate::i18n::tr("Deux sous-dossiers portent le même nom.").into());
            }
        }
        None
    }

    fn apply(&mut self, app: &mut App) {
        for f in &mut self.edit.folders {
            f.name = f.name.trim().into();
        }
        if let Some(e) = self.problem(Some(app)) {
            self.msg = e;
            return;
        }
        let Some(id) = self.id.clone() else { return };
        let shown = app.projects.active().is_some_and(|p| p.id == id);
        app.store_view();
        if let Some(p) = app.projects.list.iter_mut().find(|p| p.id == id) {
            p.apply(&self.edit, &self.was);
        }
        if shown {
            app.projects_changed();
        } else {
            app.projects_edited();
        }
        let folder = self.folder;
        self.select(app, Some(id));
        self.show_folder(folder);
        self.msg = crate::i18n::tr("Projet enregistré.").into();
    }

    // ------------------------------------------------ dialogs
    pub fn dialogs(&mut self, app: &mut App, ctx: &egui::Context) {
        self.new_window(app, ctx);
        self.name_window(app, ctx);
        self.confirm_window(app, ctx);
        self.path_window(ctx);
    }

    fn new_window(&mut self, app: &mut App, ctx: &egui::Context) {
        let Some(mut n) = self.new.take() else { return };
        n.look_at_root(ctx);
        let copy = match &n.start {
            Start::Copy(id) => app.projects.list.iter().find(|p| p.id == *id).cloned(),
            _ => None,
        };
        let title = match &copy {
            Some(p) => crate::tf!("Dupliquer « {} »", "Duplicate “{}”", p.name),
            None => crate::i18n::tr("Nouveau projet").to_string(),
        };
        let (mut ok, mut keep) = (false, true);
        let tr = crate::i18n::tr;
        const W: f32 = 130.0;
        let open = dialog(ctx, &title, 640.0, |ui| {
            row(ui, |ui| {
                theme::name(ui, tr("Racine du projet"), W);
                if root_field(ui, &mut n.root, 420.0) {
                    n.root_changed();
                }
            });
            row(ui, |ui| {
                ui.add_space(W + ui.spacing().item_spacing.x);
                theme::hint(ui, tr("le dossier du projet, celui qui contient WORK"));
            });
            row(ui, |ui| {
                theme::name(ui, tr("Nom"), W);
                n.named |= ui.add(theme::field(&mut n.name, 260.0)).changed();
            });
            if copy.is_none() {
                let found = n
                    .found
                    .as_ref()
                    .map(|t| crate::tf!("« {} » (trouvé à la racine)", "“{}” (found at the root)", t.name));
                let text = match (&n.start, &found) {
                    (Start::Template(i), _) => self.templates[*i].name.clone(),
                    (_, Some(f)) => f.clone(),
                    _ => String::new(),
                };
                row(ui, |ui| {
                    theme::name(ui, tr("Modèle"), W);
                    theme::combo("new_template").selected_text(text).width(260.0).show_ui(ui, |ui| {
                        for (i, t) in self.templates.iter().enumerate() {
                            ui.selectable_value(&mut n.start, Start::Template(i), &t.name);
                        }
                        if let Some(f) = &found {
                            ui.selectable_value(&mut n.start, Start::AtRoot, f);
                        }
                    });
                });
                if found.is_some() && n.start != Start::AtRoot {
                    theme::hint(ui, tr("Des réglages CheckMate existent à la racine de ce projet : ils sont proposés dans ce menu."));
                }
            }
            if !n.error.is_empty() {
                ui.colored_label(theme::RED, &n.error);
            }
            (ok, keep) = buttons(ui, tr("Créer le projet"));
        });
        keep &= open;
        if ok {
            n.error = if clean_path(&n.root).is_empty() {
                crate::i18n::tr("Donnez le chemin de la racine du projet.").into()
            } else if n.name.trim().is_empty() {
                crate::i18n::tr("Donnez un nom au projet.").into()
            } else if name_taken(app, &n.name, None) {
                crate::i18n::tr("Un autre projet porte déjà ce nom.").into()
            } else {
                String::new()
            };
            if n.error.is_empty() {
                let p = match (&copy, &n.start, &n.found) {
                    (Some(p), ..) => p.duplicate(&n.name, &n.root),
                    (_, Start::AtRoot, Some(t)) => Project::new(&n.name, &n.root, t.folders.clone()),
                    (_, Start::Template(i), _) => Project::new(&n.name, &n.root, self.templates[*i].folders.clone()),
                    _ => Project::new(&n.name, &n.root, templates::builtin().folders),
                };
                let id = p.id.clone();
                app.store_view();
                app.projects.add(p);
                app.projects_changed();
                self.select(app, Some(id));
                self.msg = crate::i18n::tr("Projet créé : il est ouvert dans le navigateur.").into();
                return;
            }
        }
        if keep {
            self.new = Some(n);
        }
    }

    fn name_window(&mut self, app: &mut App, ctx: &egui::Context) {
        let Some((what, mut name, mut error)) = self.name_prompt.take() else { return };
        let title = match &what {
            NamePrompt::Save => crate::i18n::tr("Enregistrer comme modèle").to_string(),
            NamePrompt::Rename(old) => crate::tf!("Renommer « {old} »", "Rename “{old}”"),
        };
        let same = |t: &&Template| t.name.to_lowercase() == name.trim().to_lowercase();
        let exists = self.templates.iter().find(same).cloned();
        let (mut ok, mut keep) = (false, true);
        let mut typed = name.clone();
        let open = dialog(ctx, &title, 400.0, |ui| {
            let r = ui.add(theme::field(&mut typed, ui.available_width()));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if matches!(what, NamePrompt::Save) {
                let replaced = exists.as_ref().is_some_and(|t| !templates::is_builtin_name(&t.name));
                let text = if replaced {
                    crate::i18n::tr("Ce modèle existe : il sera remplacé. Les projets déjà créés ne changent pas.")
                } else {
                    crate::i18n::tr("Garde tous les sous-dossiers du projet, sur ce poste.")
                };
                theme::hint(ui, text);
            }
            if !error.is_empty() {
                ui.colored_label(theme::RED, &error);
            }
            (ok, keep) = buttons(ui, "OK");
            ok |= enter;
        });
        keep &= open;
        name = typed;
        if ok {
            let n = name.trim().to_string();
            let done = if n.is_empty() {
                Err(crate::i18n::tr("Donnez un nom au modèle.").to_string())
            } else if templates::is_builtin_name(&n) {
                Err(crate::i18n::tr("Ce nom est celui du modèle fourni avec CheckMate : choisissez-en un autre.")
                    .into())
            } else {
                match &what {
                    NamePrompt::Save => {
                        let t = Template { name: n.clone(), folders: self.edit.folders.clone(), file: None };
                        templates::save(&t, exists.as_ref())
                    }
                    NamePrompt::Rename(old) => {
                        if exists.as_ref().is_some_and(|t| t.name != *old) {
                            Err(crate::i18n::tr("Un autre modèle porte déjà ce nom.").into())
                        } else {
                            match self.templates.iter().find(|t| t.name == *old) {
                                Some(t) => templates::save(&Template { name: n.clone(), ..t.clone() }, Some(t)),
                                None => Ok(()),
                            }
                        }
                    }
                }
            };
            match done {
                Ok(()) => {
                    // a renamed template stays the default one
                    if matches!(&what, NamePrompt::Rename(old) if app.settings.get_str(DEFAULT_TEMPLATE, "") == *old) {
                        app.settings.set(DEFAULT_TEMPLATE, n.clone());
                        app.settings.save();
                    }
                    self.templates = templates::list();
                    self.msg = crate::tf!("Modèle « {n} » enregistré.", "Template “{n}” saved.");
                    return;
                }
                Err(e) => error = e,
            }
        }
        if keep {
            self.name_prompt = Some((what, name, error));
        }
    }

    fn confirm_window(&mut self, app: &mut App, ctx: &egui::Context) {
        let Some(c) = self.confirm.take() else { return };
        let text = match &c {
            Confirm::Project => crate::tf!(
                "Retirer le projet « {} » de CheckMate ?\n\nSes réglages et ses bookmarks seront perdus. Ses fichiers ne sont pas touchés.",
                "Remove the project “{}” from CheckMate?\n\nIts settings and bookmarks will be lost. Its files are left untouched.",
                self.edit.name
            ),
            Confirm::Folder(i) => crate::tf!(
                "Retirer « {} » du projet ?\n\nSes réglages et ses bookmarks seront perdus quand vous cliquerez Appliquer. Ses fichiers ne sont pas touchés.",
                "Remove “{}” from the project?\n\nIts settings and bookmarks will be lost when you click Apply. Its files are left untouched.",
                self.edit.folders.get(*i).map(|f| f.name.as_str()).unwrap_or_default()
            ),
            Confirm::Template(n) => crate::tf!(
                "Supprimer le modèle « {n} » ?\n\nLes projets créés avec ce modèle ne changent pas.",
                "Delete the template “{n}”?\n\nProjects created from it don't change."
            ),
        };
        let (mut ok, mut keep) = (false, true);
        let verb = crate::i18n::tr(if matches!(c, Confirm::Template(_)) { "Supprimer" } else { "Retirer" });
        let open = dialog(ctx, verb, 420.0, |ui| {
            ui.label(text);
            footer(ui, |ui| {
                right(ui, |ui| {
                    ok = theme::danger(ui, verb).clicked();
                    keep = !theme::icon_text(ui, "", crate::i18n::tr("Annuler")).clicked();
                });
            });
        });
        keep &= open;
        if !ok {
            if keep {
                self.confirm = Some(c);
            }
            return;
        }
        match c {
            Confirm::Project => {
                let Some(id) = self.id.clone() else { return };
                let shown = app.projects.active().is_some_and(|p| p.id == id);
                app.store_view();
                app.projects.list.retain(|p| p.id != id);
                if shown {
                    app.projects_changed();
                } else {
                    app.projects_edited();
                }
                self.select(app, None);
                self.msg = crate::i18n::tr("Projet retiré.").into();
            }
            Confirm::Folder(i) => self.remove_folder(i),
            Confirm::Template(n) => {
                let done = self.templates.iter().find(|t| t.name == n).map(templates::delete).unwrap_or(Ok(()));
                self.msg = match done {
                    Ok(()) => crate::i18n::tr("Modèle supprimé.").into(),
                    Err(e) => crate::tf!("Impossible de supprimer : {e}", "Cannot delete: {e}"),
                };
                self.templates = templates::list();
            }
        }
    }

    // ------------------------------------------------ import / export
    fn import_from(&mut self, path: &Path) {
        let mut t = match templates::read_file(path) {
            Ok(t) => t,
            Err(e) => {
                self.msg = crate::tf!("Import impossible : {e}", "Cannot import: {e}");
                return;
            }
        };
        if templates::is_builtin_name(&t.name) {
            t.name = crate::i18n::tr("Modèle importé").into();
        }
        // never over a template of the same name
        let base = t.name.clone();
        let mut k = 2;
        while self.templates.iter().any(|x| x.name.to_lowercase() == t.name.to_lowercase()) {
            t.name = format!("{base} {k}");
            k += 1;
        }
        self.msg = match templates::save(&t, None) {
            Ok(()) => crate::tf!(
                "Modèle « {} » importé : il est proposé dans « Nouveau projet… » et dans « Modèles ».",
                "Template “{}” imported: it is offered in “New project…” and in “Templates”.",
                t.name
            ),
            Err(e) => crate::tf!("Import impossible : {e}", "Cannot import: {e}"),
        };
        self.templates = templates::list();
    }

    fn export_to(&mut self, name: &str, path: &Path) {
        let Some(t) = self.templates.iter().find(|t| t.name == name) else { return };
        let path = if path.extension().is_none() { path.with_extension("json") } else { path.to_path_buf() };
        self.msg = match templates::write_file(t, &path) {
            Ok(()) => crate::tf!("Modèle exporté : {}", "Template exported: {}", path.display()),
            Err(e) => crate::tf!("Export impossible : {e}", "Cannot export: {e}"),
        };
    }

    #[cfg(windows)]
    fn import(&mut self) {
        if let Some(f) = rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Importer un modèle (.json)"))
            .add_filter(crate::i18n::tr("Modèle CheckMate"), &["json"])
            .pick_file()
        {
            self.import_from(&f);
        }
    }
    #[cfg(not(windows))]
    fn import(&mut self) {
        self.path_prompt = Some((PathPrompt::Import, String::new()));
    }
    #[cfg(windows)]
    fn export(&mut self, t: &Template) {
        let file = templates::file_in(Path::new(""), &t.name).to_string_lossy().to_string();
        if let Some(f) = rfd::FileDialog::new()
            .set_title(crate::i18n::tr("Exporter le modèle (.json)"))
            .set_file_name(file)
            .add_filter(crate::i18n::tr("Modèle CheckMate"), &["json"])
            .save_file()
        {
            self.export_to(&t.name, &f);
        }
    }
    #[cfg(not(windows))]
    fn export(&mut self, t: &Template) {
        self.path_prompt = Some((PathPrompt::Export(t.name.clone()), String::new()));
    }

    /// Path input outside Windows.
    fn path_window(&mut self, ctx: &egui::Context) {
        let Some((kind, mut text)) = self.path_prompt.take() else { return };
        let (mut ok, mut keep) = (false, true);
        let title = match &kind {
            PathPrompt::Import => crate::i18n::tr("Importer un modèle (.json)"),
            PathPrompt::Export(_) => crate::i18n::tr("Exporter le modèle (.json)"),
        };
        let open = dialog(ctx, title, 460.0, |ui| {
            let r = ui.add(theme::field(&mut text, ui.available_width()));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            (ok, keep) = buttons(ui, "OK");
            ok |= enter;
        });
        keep &= open;
        if ok {
            let p = PathBuf::from(clean_path(&text));
            match &kind {
                PathPrompt::Import => self.import_from(&p),
                PathPrompt::Export(name) => self.export_to(name, &p),
            }
        } else if keep {
            self.path_prompt = Some((kind, text));
        }
    }
}

impl NewProject {
    /// The name follows the root's folder until it is typed; a former profile is looked for there.
    fn root_changed(&mut self) {
        let root = clean_path(&self.root).to_string();
        if !self.named {
            let dir = Pipeline::default().project_root(Path::new(&root));
            self.name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        }
        self.found = None;
        if self.start == Start::AtRoot {
            self.start = Start::Template(self.default);
        }
        self.look = Some((root, Instant::now()));
    }

    /// In the background: the root is often on a server.
    fn look_at_root(&mut self, ctx: &egui::Context) {
        const PAUSE: Duration = Duration::from_millis(500);
        if let Some((root, at)) = &self.look {
            if at.elapsed() < PAUSE {
                ctx.request_repaint_after(PAUSE);
            } else {
                let (tx, rx) = crossbeam_channel::bounded(1);
                let (root, ctx) = (root.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let t = templates::at_root(Path::new(&root));
                    let _ = tx.send((root, t));
                    ctx.request_repaint();
                });
                self.answer = Some(rx);
                self.look = None;
            }
        }
        if let Some((root, t)) = self.answer.as_ref().and_then(|a| a.try_recv().ok()) {
            self.answer = None;
            if root == clean_path(&self.root) {
                self.found = t;
            }
        }
    }
}

/// Place in the list of the template preselected for new projects.
fn default_template(app: &App, list: &[Template]) -> usize {
    templates::default_index(list, &app.settings.get_str(DEFAULT_TEMPLATE, ""))
}

fn name_taken(app: &App, name: &str, but: Option<&str>) -> bool {
    let name = name.trim().to_lowercase();
    app.projects.list.iter().any(|p| Some(p.id.as_str()) != but && p.name.trim().to_lowercase() == name)
}

/// Small window centered in the settings. False once closed.
fn dialog(ctx: &egui::Context, title: &str, w: f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    crate::ui::inner_dialog(ctx, "project", title, w, add)
}

/// Root path, with the folder picker on Windows. True if changed.
fn root_field(ui: &mut egui::Ui, root: &mut String, w: f32) -> bool {
    #[allow(unused_mut)]
    let mut c = ui.add(theme::field(root, w).hint_text(r"\\serveur\projets\mon_projet")).changed();
    #[cfg(windows)]
    {
        let pick = crate::icons::Button::new("folder-open", vec2(28.0, 28.0), 16.0).bg(theme::RAISE).show(ui);
        if pick.tip(crate::i18n::tr("Choisir le dossier projet")).clicked() {
            let picker = rfd::FileDialog::new().set_title(crate::i18n::tr("Choisir le dossier projet"));
            if let Some(d) = picker.pick_folder() {
                *root = d.to_string_lossy().to_string();
                c = true;
            }
        }
    }
    c
}

/// How to have an AI write a template, in the help of the "Template" row.
const AI_TIP: &str = "Astuce : le plus simple pour adapter CheckMate à votre pipeline : dans « Modèles », exportez un modèle en fichier .json, puis donnez ce fichier à une IA (Claude, ChatGPT…) en lui montrant l'arborescence de votre projet. Vous pouvez coller quelques chemins réels de versions, joindre des captures d'écran de vos dossiers, ou carrément lui donner accès à vos dossiers pour qu'elle les analyse. Elle vous générera un modèle adapté, à charger avec « Modèles > Importer… », une bonne première base que vous pourrez ajuster au besoin.";

/// Tree with the folder of the shots renamed: "WORK/shots/{shot}/…" → "WORK/<new>/{shot}/…".
fn rename_shots_dir(tree: &str, old: &str, new: &str) -> String {
    for sep in ['/', '\\'] {
        let from = format!("{old}{sep}{{shot}}");
        if let Some(i) = tree.find(&from) {
            if i == 0 || tree[..i].ends_with(['/', '\\']) {
                return format!("{}{new}{}", &tree[..i], &tree[i + old.len()..]);
            }
        }
    }
    tree.into()
}

fn validate(p: &Pipeline) -> Option<String> {
    if p.name.trim().is_empty() {
        return Some(crate::i18n::tr("Donnez un nom au sous-dossier.").into());
    }
    if p.is_free() {
        let empty = p.free.path.split(['/', '\\']).all(|s| s.trim().is_empty());
        return empty.then(|| crate::i18n::tr("Donnez le chemin du sous-dossier.").into());
    }
    if !(p.tree.contains("{shot}") && p.tree.contains("{dept}")) {
        let (t, d) = (p.token(), "{dept}");
        return Some(crate::tf!(
            "Le chemin d'un département doit contenir {t} et {d}.",
            "The department path must contain {t} and {d}."
        ));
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

/// Line between two parts of a sub-folder's page.
fn page_line(ui: &mut egui::Ui) {
    let gap = ui.spacing().item_spacing.y;
    ui.add_space(14.0 - gap);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, egui::Stroke::new(1.0, PAGE_LINE));
    ui.add_space(10.0 - gap);
}

fn page_name(ui: &mut egui::Ui, t: &str) {
    theme::name(ui, t, PAGE_NAME_W);
}

/// One-line field for paths and namings.
fn mono_field(text: &mut String, w: f32) -> egui::TextEdit<'_> {
    theme::field(text, w).font(egui::TextStyle::Monospace)
}

/// Path or naming, typed with the name `{shot}` has in this sub-folder. True if changed.
fn pattern_field(
    ui: &mut egui::Ui,
    pipe: &Pipeline,
    value: &mut String,
    edit: impl FnOnce(&mut String, &mut egui::Ui) -> bool,
) -> bool {
    let mut s = pipe.shown(value);
    let c = edit(&mut s, ui);
    if c {
        *value = canonical(&s);
    }
    c
}

/// Where the versions are and how they are named, with the test of the naming.
fn general_section(w: &mut ProjectTab, ui: &mut egui::Ui) -> bool {
    let tr = crate::i18n::tr;
    let mut c = false;
    let free = w.pipe.is_free();
    ui.horizontal(|ui| {
        theme::title(ui, if free { tr("Dossiers") } else { tr("Dossiers et versions") });
        let n = &w.pipe.name;
        theme::hint(ui, crate::tf!("propres au sous-dossier « {n} »", "specific to the sub-folder “{n}”"));
    });
    row(ui, |ui| {
        page_name(ui, tr("Nom du sous-dossier"));
        let old = w.pipe.clone();
        if ui.add(theme::field(&mut w.pipe.name, 180.0)).changed() {
            // a sub-folder just added is usually named like its folder
            if w.was[w.folder].is_none() {
                if w.pipe.free.path == old.name {
                    w.pipe.free.path = w.pipe.name.clone();
                }
                w.pipe.tree = rename_shots_dir(&w.pipe.tree, &old.name, &w.pipe.name);
            }
            if w.pipe.item() != old.item() {
                w.load_example();
            }
            c = true;
        }
        ui.add_space(8.0);
        theme::dim(ui, tr("Organisation"));
        c |= organization_menu(&mut w.pipe, ui);
        ui.add_space(8.0);
        theme::dim(ui, tr("Niveaux lus"));
        // same setting, not counted from the same folder: each organization keeps its own value
        let (depth, max, from) = if free {
            (&mut w.pipe.free.depth, 12, tr("Sous-dossiers lus dans chaque dossier (date…)."))
        } else {
            (&mut w.pipe.version_depth, 4, tr("Sous-dossiers lus dans une version, ex. 1 pour lire v003/jpg/."))
        };
        c |= theme::num(ui, 40.0, egui::DragValue::new(depth).range(0..=max)).changed();
        theme::help(ui, from);
    });
    if free {
        return c | free_rows(&mut w.pipe.free, ui);
    }
    let names = w.pipe.clone();
    row(ui, |ui| {
        page_name(ui, tr("Chemin d'un département"));
        c |= pattern_field(ui, &names, &mut w.pipe.tree, |s, ui| ui.add(mono_field(s, 330.0)).changed());
        let (t, d) = (names.token(), "{dept}");
        theme::help(
            ui,
            &crate::tf!("Depuis la racine du projet, avec {t} et {d}.", "From the project root, with {t} and {d}."),
        );
    });
    row(ui, |ui| {
        page_name(ui, tr("Nom des versions"));
        c |= pattern_field(ui, &names, &mut w.pipe.version_name, |s, ui| ui.add(mono_field(s, 330.0)).changed());
        theme::help(ui, tr("« _v{ver} » accepte aussi « -v » (signalé en orange)."));
    });
    test_row(w, ui);
    c
}

const FREE_TIP: &str = "Des dossiers sans nomenclature, comme des dates, avec des médias à n'importe quel niveau";
const ORGANIZATION_TIP: &str = "Par départements : un dossier par shot ou asset, avec des départements et des versions nommées. Libre : des dossiers sans nomenclature, comme des dates, avec des médias à n'importe quel niveau.";

/// By departments or free, with what each one means on hover. True if changed.
fn organization_menu(p: &mut Pipeline, ui: &mut egui::Ui) -> bool {
    let entry = |free: bool| {
        if free {
            (crate::i18n::tr("Libre"), crate::i18n::tr(FREE_TIP))
        } else {
            let tip = crate::i18n::tr("Un dossier par shot ou asset, avec des départements et des versions nommées");
            (crate::i18n::tr("Par départements"), tip)
        }
    };
    let was = p.free.on;
    let name = entry(was).0;
    theme::combo("organization").selected_text(name).width(160.0).show_ui(ui, |ui| {
        for v in [false, true] {
            let (name, tip) = entry(v);
            ui.selectable_value(&mut p.free.on, v, name).tip(tip);
        }
    });
    theme::help(ui, crate::i18n::tr(ORGANIZATION_TIP));
    if p.free.on && p.free.path.is_empty() {
        // same folder as with the departments
        let by_dept = Pipeline { free: FreeTree::default(), ..p.clone() };
        p.free.path = by_dept.shots_dir(Path::new("")).to_string_lossy().replace('\\', "/");
    }
    p.free.on != was
}

/// Path and order of a free sub-folder.
fn free_rows(f: &mut FreeTree, ui: &mut egui::Ui) -> bool {
    let tr = crate::i18n::tr;
    let mut c = false;
    row(ui, |ui| {
        page_name(ui, tr("Chemin"));
        c |= ui.add(mono_field(&mut f.path, 330.0)).changed();
        theme::help(ui, tr("Depuis la racine du projet ; chaque dossier dedans devient une ligne."));
    });
    row(ui, |ui| {
        page_name(ui, tr("Ordre"));
        let label = |recent: bool| if recent { tr("Dates récentes en haut") } else { tr("De A à Z") };
        theme::combo("free_order").selected_text(label(f.recent_first)).width(200.0).show_ui(ui, |ui| {
            for v in [true, false] {
                c |= ui.selectable_value(&mut f.recent_first, v, label(v)).changed();
            }
        });
        theme::hint(ui, tr("d'après le nom des dossiers"));
    });
    c
}

fn layout_label(l: Layout) -> &'static str {
    match l {
        Layout::Standard => "Standard",
        Layout::Grouped => crate::i18n::tr("Sous-dossiers"),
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

/// Shares of the width taken by the columns of the departments, and what the buttons at the end take.
const COLS: [f32; 8] = [1.0, 1.0, 0.95, 1.3, 0.9, 1.15, 0.55, 0.95];
const ACTIONS_W: f32 = 74.0;

fn dept_section(w: &mut ProjectTab, ui: &mut egui::Ui) -> bool {
    let tr = crate::i18n::tr;
    let mut c = false;
    ui.horizontal(|ui| {
        theme::title(ui, tr("Départements"));
        let (n, f) = (w.pipe.departments.len(), &w.pipe.name);
        theme::hint(
            ui,
            crate::tf!("{n} dans « {f} », dans l'ordre du navigateur", "{n} in “{f}”, in the browser's order"),
        );
        right(ui, |ui| {
            if theme::icon_text(ui, "plus", tr("Ajouter un département")).clicked() {
                add_dept(w);
                c = true;
            }
        });
    });
    let mut action: Option<(usize, i32)> = None;
    let names = w.pipe.clone();
    let show_last = std::mem::take(&mut w.show_last);
    let cs_names = config().colorspace_names();
    const GAP: f32 = 8.0;
    let room = ui.available_width() - 8.0 * GAP - ACTIONS_W;
    // narrow window: the columns keep a usable width, the table scrolls sideways
    let unit = room.max(640.0) / COLS.iter().sum::<f32>();
    let col = |i: usize| COLS[i] * unit;
    egui::ScrollArea::horizontal().id_salt("dept_hscroll").show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(GAP, 4.0);
        ui.horizontal(|ui| {
            for (i, (h, tip)) in [
                (tr("Nom"), ""),
                (tr("Dossier"), ""),
                (tr("Code"), tr("{dept} dans le nom des versions ; vide = nom du dossier")),
                (tr("Organisation"), tr("Standard : un dossier par version. Avec sous-dossiers : rangement flat/, graded/… et noms libres. Libre : dossiers et fichiers versionnés en vrac.")),
                (tr("Rôle"), tr("La plate est proposée en B pour la roto (superposition) et la paint (split)")),
                (tr("Entrée par défaut"), ""),
                (tr("Vrac"), tr("QuickTime posés directement dans le dossier, nommage libre (ex. motion)")),
                (tr("Nomenclature"), ""),
            ]
            .into_iter()
            .enumerate()
            {
                cell(ui, col(i), 24.0, |ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    ui.add(egui::Label::new(RichText::new(h).small().weak()).extend());
                    if !tip.is_empty() {
                        theme::help(ui, tip);
                    }
                });
            }
        });
        let n = w.pipe.departments.len();
        for (i, d) in w.pipe.departments.iter_mut().enumerate() {
            let line = ui.horizontal(|ui| {
                c |= ui.add(theme::field(&mut d.name, col(0))).changed();
                let same = d.name.clone();
                c |= ui.add(theme::field(&mut d.folder, col(1)).hint_text(same)).changed();
                let same = d.folder().to_string();
                c |= ui.add(theme::field(&mut d.code, col(2)).hint_text(same)).changed();
                let list = |id: &str, k: usize| theme::combo((id, i)).width(col(k)).truncate();
                cell(ui, col(3), theme::H, |ui| {
                    list("lay", 3).selected_text(layout_label(d.layout)).show_ui(ui, |ui| {
                        for l in [Layout::Standard, Layout::Grouped, Layout::Free] {
                            c |= ui.selectable_value(&mut d.layout, l, layout_label(l)).changed();
                        }
                    });
                });
                cell(ui, col(4), theme::H, |ui| {
                    list("role", 4).selected_text(role_label(d.role)).show_ui(ui, |ui| {
                        for r in [Role::None, Role::Plate, Role::Roto, Role::Paint] {
                            c |= ui.selectable_value(&mut d.role, r, role_label(r)).changed();
                        }
                    });
                });
                let cur = if d.input.is_empty() { tr("automatique").to_string() } else { d.input.clone() };
                cell(ui, col(5), theme::H, |ui| {
                    list("inp", 5).selected_text(cur).show_ui(ui, |ui| {
                        c |= ui.selectable_value(&mut d.input, String::new(), tr("automatique")).changed();
                        for n in cs_names.iter() {
                            c |= ui.selectable_value(&mut d.input, n.clone(), n).changed();
                        }
                    });
                });
                cell(ui, col(6), theme::H, |ui| {
                    c |= ui
                        .check(&mut d.loose_movies, "")
                        .tip(tr("QuickTime posés directement dans le dossier, nommage libre (ex. motion)"))
                        .changed();
                });
                c |= pattern_field(ui, &names, &mut d.pattern, |s, ui| {
                    ui.add(mono_field(s, col(7)).hint_text(tr("générale"))).changed()
                });
                ui.spacing_mut().item_spacing.x = 1.0;
                let button = |ui: &mut egui::Ui, icon: &str, tip: &str, on: bool| {
                    let b = crate::icons::Button::new(icon, vec2(24.0, 24.0), 13.0).fg(theme::TX2).tip(tip);
                    ui.add_enabled_ui(on, |ui| b.show(ui)).inner.clicked()
                };
                if button(ui, "arrow-up", tr("Monter"), i > 0) {
                    action = Some((i, -1));
                }
                if button(ui, "arrow-down", tr("Descendre"), i + 1 < n) {
                    action = Some((i, 1));
                }
                if button(ui, "x", tr("Retirer ce département"), true) {
                    action = Some((i, 0));
                }
            });
            if show_last && i + 1 == n {
                line.response.scroll_to_me(None);
            }
        }
    });
    if let Some((i, a)) = action {
        match a {
            0 => {
                w.pipe.departments.remove(i);
            }
            -1 => w.pipe.departments.swap(i, i - 1),
            _ => w.pipe.departments.swap(i, i + 1),
        }
        c = true;
    }
    c
}

/// Part of a row, `w` wide whatever it holds.
fn cell(ui: &mut egui::Ui, w: f32, h: f32, add: impl FnOnce(&mut egui::Ui)) {
    let (r, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    add(&mut ui.new_child(egui::UiBuilder::new().max_rect(r).layout(layout)));
}

fn add_dept(w: &mut ProjectTab) {
    let mut k = w.pipe.departments.len() + 1;
    let base = crate::i18n::tr("nouveau");
    let mut name = base.to_string();
    while w.pipe.departments.iter().any(|d| d.name == name) {
        name = format!("{base}{k}");
        k += 1;
    }
    w.pipe.departments.push(DeptDef {
        name: name.clone(),
        folder: name,
        code: String::new(),
        layout: Layout::Standard,
        loose_movies: false,
        role: Role::None,
        input: String::new(),
        pattern: String::new(),
    });
    w.show_last = true;
}

/// Plates and formats, folded until its title is clicked.
fn formats_section(w: &mut ProjectTab, ui: &mut egui::Ui) -> bool {
    let tr = crate::i18n::tr;
    let free = w.pipe.is_free();
    let id = egui::Id::unique("pipe_formats_open");
    let mut open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let head = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (r, _) = ui.allocate_exact_size(vec2(12.0, 24.0), egui::Sense::hover());
        let icon = if open { "caret-down" } else { "caret-right" };
        crate::icons::draw_sized(ui.painter(), r, icon, 12.0, theme::TX);
        theme::title(ui, if free { "Formats" } else { tr("Plates et formats") });
        let what = if free { tr("extensions") } else { tr("ordre des plates, extensions, format préféré") };
        theme::hint(ui, what);
    });
    let resp = ui.interact(head.response.rect, id, egui::Sense::click());
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    open && formats_grid(w, ui)
}

fn formats_grid(w: &mut ProjectTab, ui: &mut egui::Ui) -> bool {
    let tr = crate::i18n::tr;
    let mut c = false;
    let free = w.pipe.is_free();
    let line = |ui: &mut egui::Ui, name: &str, text: &mut String, tip: &str| {
        row(ui, |ui| {
            theme::name(ui, name, 280.0);
            let changed = ui.add(theme::field(text, 420.0)).changed();
            if !tip.is_empty() {
                theme::help(ui, tip);
            }
            changed
        })
    };
    if !free {
        let tip = crate::tf!(
            "Dans le département de rôle Plate ; {ROOT_TOKEN} = versions rangées directement dans le département.",
            "In the department with the Plate role; {ROOT_TOKEN} = versions stored directly in the department."
        );
        if line(ui, tr("Plate par défaut : ordre des sous-dossiers"), &mut w.plate_groups, &tip) {
            let groups = w.plate_groups.split([',', ';']).map(|x| x.trim()).filter(|x| !x.is_empty());
            w.pipe.plate_groups = groups.map(|x| if x == ROOT_TOKEN { "" } else { x }.to_string()).collect();
            c = true;
        }
    }
    if line(ui, tr("Extensions d'images"), &mut w.img_ext, "") {
        w.pipe.image_ext = split(&w.img_ext);
        c = true;
    }
    if line(ui, tr("Extensions de vidéos"), &mut w.mov_ext, "") {
        w.pipe.movie_ext = split(&w.mov_ext);
        c = true;
    }
    if !free && line(ui, tr("Format préféré (si plusieurs)"), &mut w.fmt_order, "") {
        w.pipe.format_order = split(&w.fmt_order);
        c = true;
    }
    c
}

/// Test of the naming: what CheckMate reads in the name of a version folder of this shot.
fn test_row(w: &mut ProjectTab, ui: &mut egui::Ui) {
    let tr = crate::i18n::tr;
    row(ui, |ui| {
        page_name(ui, tr("Tester un nom"));
        let item = match w.pipe.item() {
            Item::Shot => tr("Nom du shot"),
            Item::Asset => tr("Nom de l'asset"),
            Item::Other => tr("Nom"),
        };
        ui.add(theme::field(&mut w.test_shot, 110.0)).tip(item);
        ui.add(theme::field(&mut w.test_name, 210.0)).tip(tr("Nom du dossier de version"));
        test_result(w, ui);
    });
}

fn test_result(w: &ProjectTab, ui: &mut egui::Ui) {
    let name = w.test_name.trim();
    if name.is_empty() {
        return;
    }
    let mut hits = vec![];
    for d in w.pipe.departments.iter().filter(|d| d.layout != Layout::Free) {
        let pat = if d.pattern.trim().is_empty() { &w.pipe.version_name } else { &d.pattern };
        if let Some(m) = compile_pattern(pat, &w.test_shot, d.code()).captures(name) {
            hits.push(crate::tf!(
                "{}, « {} », version {}{}",
                "{}, “{}”, version {}{}",
                d.name,
                m.branch,
                m.number,
                if m.nonstandard { crate::i18n::tr(" (séparateur non standard)") } else { "" }
            ));
        }
    }
    if hits.is_empty() {
        status(ui, "warning", theme::WARN, crate::i18n::tr("ne correspond à aucun département"));
        theme::help(
            ui,
            crate::i18n::tr(
                "Version hors nomenclature, ignorée sauf dans les départements avec sous-dossiers / libres.",
            ),
        );
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(15.0, 20.0), egui::Sense::hover());
    crate::icons::draw_sized(ui.painter(), r, "check-circle-fill", 15.0, theme::A);
    let text = hits.join(" · ");
    ui.add(egui::Label::new(RichText::new(&text).color(theme::A)).truncate()).tip(&text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_folder_path_follows_its_name() {
        let t = "WORK/shots/{shot}/images/{dept}";
        assert_eq!(rename_shots_dir(t, "shots", "lib"), "WORK/lib/{shot}/images/{dept}");
        assert_eq!(rename_shots_dir(r"WORK\shots\{shot}\{dept}", "shots", "lib"), r"WORK\lib\{shot}\{dept}");
        assert_eq!(rename_shots_dir("WORK/myshots/{shot}/{dept}", "shots", "lib"), "WORK/myshots/{shot}/{dept}");
    }
}
