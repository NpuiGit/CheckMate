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
use crate::settings_ui::grid_label;
use egui::{Color32, RichText};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const ROOT_TOKEN: &str = "(racine)";
const HINT: Color32 = Color32::from_gray(185);
/// page of a sub-folder, and the edge of its tabs and sections
const PAGE: Color32 = Color32::from_rgb(43, 44, 50);
const EDGE: Color32 = Color32::from_rgb(74, 76, 85);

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

fn hint(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).color(HINT).size(11.5));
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
        self.project_row(app, ui);
        if self.id.is_none() {
            ui.add_space(20.0);
            ui.label(crate::i18n::tr(
                "Aucun projet pour l'instant. « Nouveau projet… » demande son nom et le chemin de son dossier.",
            ));
            return;
        }
        ui.add_space(4.0);
        egui::Grid::new("project_grid").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
            grid_label(ui, crate::i18n::tr("Nom"));
            ui.horizontal(|ui| {
                self.dirty |= ui.add(egui::TextEdit::singleline(&mut self.edit.name).desired_width(240.0)).changed();
                ui.add_space(8.0);
                ui.label(crate::i18n::tr("Racine du projet"));
                // room for the folder picker
                let w = (ui.available_width() - if cfg!(windows) { 40.0 } else { 8.0 }).max(160.0);
                self.dirty |= root_field(ui, &mut self.edit.root, w);
            });
            ui.end_row();
            grid_label(ui, crate::i18n::tr("Modèle"));
            ui.horizontal(|ui| self.template_row(app, ui));
            ui.end_row();
        });
        ui.add_space(4.0);
        let mut changed = false;
        ui.scope(|ui| {
            let gap = ui.spacing().item_spacing;
            // the tabs touch the page
            ui.spacing_mut().item_spacing.y = 0.0;
            let tab = self.folder_tabs(ui);
            let page = egui::Frame::new()
                .fill(PAGE)
                .stroke(egui::Stroke::new(1.0, EDGE))
                .corner_radius(egui::CornerRadius { nw: 0, ne: 5, sw: 5, se: 5 })
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = gap;
                    let h = ui.available_height() - 38.0;
                    egui::ScrollArea::vertical()
                        .id_salt(("folder_page", self.folder))
                        .max_height(h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            section(ui, |ui| changed |= general_section(self, ui));
                            if !self.pipe.is_free() {
                                ui.add_space(4.0);
                                section(ui, |ui| changed |= dept_section(self, ui));
                            }
                            ui.add_space(4.0);
                            section(ui, |ui| changed |= formats_section(self, ui));
                        });
                });
            // the tab shown opens onto the page
            if let Some(t) = tab {
                let y = page.response.rect.top();
                let r = egui::Rect::from_x_y_ranges(t.left() + 1.0..=t.right() - 1.0, y - 1.0..=y + 1.5);
                ui.painter().rect_filled(r, 0.0, PAGE);
            }
        });
        if changed {
            self.edit.folders[self.folder] = self.pipe.clone();
            self.dirty = true;
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let apply = egui::Button::new(RichText::new(crate::i18n::tr("Appliquer")).strong());
            if ui
                .add_enabled(self.dirty, apply)
                .on_hover_text(crate::i18n::tr("Enregistre le projet et le relit"))
                .clicked()
            {
                self.apply(app);
            }
            let cancel = egui::Button::new(crate::i18n::tr("Annuler les modifications"));
            if ui.add_enabled(self.dirty, cancel).clicked() {
                let id = self.id.clone();
                self.select(app, id);
                self.msg.clear();
            }
            if self.dirty {
                ui.colored_label(Color32::from_rgb(230, 180, 80), crate::i18n::tr("modifications non appliquées"));
            }
            if !self.msg.is_empty() {
                ui.label(&self.msg);
            }
        });
    }

    /// Project edited, new, duplicate, delete. Locked while changes aren't applied (they would be lost).
    fn project_row(&mut self, app: &mut App, ui: &mut egui::Ui) {
        ui.add_enabled_ui(!self.dirty, |ui| {
            ui.horizontal_wrapped(|ui| {
                let some = self.id.is_some();
                if some {
                    ui.label(RichText::new(crate::i18n::tr("Projet :")).strong());
                    let mut pick = None;
                    egui::ComboBox::from_id_salt("project_edit")
                        .selected_text(&self.edit.name)
                        .width(240.0)
                        .truncate()
                        .show_ui(ui, |ui| {
                            for p in &app.projects.list {
                                let on = Some(&p.id) == self.id.as_ref();
                                if ui.selectable_label(on, &p.name).on_hover_text(&p.root).clicked() {
                                    pick = Some(p.id.clone());
                                }
                            }
                        });
                    if let Some(id) = pick {
                        self.select(app, Some(id));
                        self.msg.clear();
                    }
                }
                if ui.button(crate::i18n::tr("Nouveau projet…")).clicked() {
                    self.start_new(app);
                }
                if !some {
                    return;
                }
                if ui
                    .button(crate::i18n::tr("Dupliquer…"))
                    .on_hover_text(crate::i18n::tr(
                        "Crée un projet avec les mêmes réglages : il ne reste que le nom et la racine à donner",
                    ))
                    .clicked()
                {
                    self.start_new(app);
                    if let (Some(n), Some(id)) = (&mut self.new, &self.id) {
                        n.start = Start::Copy(id.clone());
                    }
                }
                if ui
                    .button(crate::i18n::tr("Supprimer"))
                    .on_hover_text(crate::i18n::tr(
                        "Retire le projet de la liste de CheckMate. Ses fichiers ne sont pas touchés.",
                    ))
                    .clicked()
                {
                    self.confirm = Some(Confirm::Project);
                }
            });
        });
    }

    fn template_row(&mut self, app: &mut App, ui: &mut egui::Ui) {
        if ui
            .button(crate::i18n::tr("Enregistrer comme modèle…"))
            .on_hover_text(crate::i18n::tr(
                "Garde sur ce poste les réglages de tous les sous-dossiers, sans le nom ni la racine, pour créer d'autres projets. Rien n'est écrit dans le projet.",
            ))
            .clicked()
        {
            match self.problem(None) {
                Some(e) => self.msg = e,
                None => {
                    self.name_prompt = Some((NamePrompt::Save, self.edit.name.clone(), String::new()));
                }
            }
        }
        let button = ui.button(crate::tf!("Modèles…", "Templates…"));
        egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.template_list(app, ui));
        ai_tip(ui);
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
                if ui.radio(i == default, "").on_hover_text(tip).clicked() {
                    app.settings.set(DEFAULT_TEMPLATE, t.name.clone());
                    app.settings.save();
                }
                ui.horizontal(|ui| {
                    let folders = t.folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ");
                    ui.strong(&t.name).on_hover_text(folders);
                    if i == default {
                        hint(ui, crate::i18n::tr("par défaut"));
                    }
                    if builtin {
                        hint(ui, crate::i18n::tr("fourni, lecture seule"))
                    }
                });
                let r = ui.button(crate::i18n::tr("Appliquer"));
                let tip = crate::i18n::tr("Remplace les sous-dossiers de ce projet par ceux du modèle");
                if r.on_hover_text(tip).clicked() {
                    self.use_template(&t);
                    done = true;
                }
                if ui.button(crate::i18n::tr("Exporter…")).clicked() {
                    self.export(&t);
                    done = true;
                }
                if !builtin {
                    if ui.button(crate::i18n::tr("Renommer…")).clicked() {
                        let p = NamePrompt::Rename(t.name.clone());
                        self.name_prompt = Some((p, t.name.clone(), String::new()));
                        done = true;
                    }
                    let red = RichText::new(crate::i18n::tr("Supprimer")).color(Color32::from_rgb(255, 138, 128));
                    if ui.button(red).clicked() {
                        self.confirm = Some(Confirm::Template(t.name.clone()));
                        done = true;
                    }
                }
                ui.end_row();
            }
        });
        ui.separator();
        if ui
            .button(crate::i18n::tr("Importer…"))
            .on_hover_text(crate::i18n::tr("Charger un modèle (.json) reçu d'un autre poste ou d'un autre studio"))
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
    /// remove, "+" to add. Returns the place of the tab shown.
    fn folder_tabs(&mut self, ui: &mut egui::Ui) -> Option<egui::Rect> {
        const H: f32 = 28.0;
        let n = self.edit.folders.len();
        let (mut pick, mut copy, mut remove, mut free) = (None, None, None, false);
        let mut rects = Vec::with_capacity(n);
        let mut dragged = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            for (i, f) in self.edit.folders.iter().enumerate() {
                let on = i == self.folder;
                let name = if f.name.trim().is_empty() { "?" } else { f.name.trim() };
                let col = if on { Color32::WHITE } else { Color32::from_gray(175) };
                let font = egui::TextStyle::Button.resolve(ui.style());
                let text = ui.painter().layout_no_wrap(name.to_string(), font, col);
                // the last sub-folder stays: no "✕"
                let cross = if n > 1 { 24.0 } else { 0.0 };
                let size = egui::vec2(text.size().x + 26.0 + cross, H);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let r = ui
                    .interact(rect, ui.scope_id().with(("folder_tab", i)), egui::Sense::click_and_drag())
                    .on_hover_text(crate::i18n::tr("Glisser pour changer l'ordre dans le menu du navigateur"));
                let fill = match (on, r.hovered()) {
                    (true, _) => PAGE,
                    (_, true) => Color32::from_rgb(38, 39, 45),
                    _ => Color32::from_rgb(27, 28, 32),
                };
                let round = egui::CornerRadius { nw: 5, ne: 5, sw: 0, se: 0 };
                let edge = egui::Stroke::new(1.0, EDGE);
                ui.painter().rect(rect, round, fill, edge, egui::StrokeKind::Inside);
                if on {
                    let x = rect.x_range().shrink(4.0);
                    ui.painter().hline(x, rect.top() + 1.0, egui::Stroke::new(2.0, ui.visuals().selection.bg_fill));
                }
                let y = rect.center().y - text.size().y / 2.0;
                ui.painter().galley(egui::pos2(rect.left() + 13.0, y), text, col);
                if r.clicked() {
                    pick = Some(i);
                }
                if r.drag_started() {
                    pick = Some(i);
                }
                if r.dragged() {
                    dragged = r.interact_pointer_pos().map(|p| p.x);
                }
                if n > 1 {
                    let c = egui::pos2(rect.right() - 17.0, rect.center().y);
                    let area = egui::Rect::from_center_size(c, egui::Vec2::splat(18.0));
                    let x = ui
                        .interact(area, ui.scope_id().with(("folder_close", i)), egui::Sense::click())
                        .on_hover_text(crate::i18n::tr("Retirer ce sous-dossier du projet"));
                    if x.hovered() {
                        ui.painter().rect_filled(area, 3.0, Color32::from_gray(70));
                    }
                    let col = Color32::from_gray(if x.hovered() { 255 } else { 180 });
                    let s = egui::Stroke::new(1.3, col);
                    let d = 3.5;
                    ui.painter().line_segment([c + egui::vec2(-d, -d), c + egui::vec2(d, d)], s);
                    ui.painter().line_segment([c + egui::vec2(-d, d), c + egui::vec2(d, -d)], s);
                    if x.clicked() {
                        remove = Some(i);
                    }
                }
                rects.push(rect);
            }
            ui.menu_button(RichText::new("+").size(16.0), |ui| {
                ui.label(RichText::new(crate::i18n::tr("Nouveau sous-dossier, avec les réglages de :")).color(HINT));
                for (i, f) in self.edit.folders.iter().enumerate() {
                    if ui.button(&f.name).clicked() {
                        copy = Some(i);
                    }
                }
                ui.separator();
                free = ui
                    .button(crate::i18n::tr("Libre, sans nomenclature (ex. OUT, IN)"))
                    .on_hover_text(crate::i18n::tr(FREE_TIP))
                    .clicked();
            })
            .response
            .on_hover_text(crate::i18n::tr("Ajouter un sous-dossier"));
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
        rects.get(self.folder).copied()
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
        dialog(ctx, &title, |ui| {
            ui.set_min_width(580.0);
            egui::Grid::new("new_project").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                grid_label(ui, crate::i18n::tr("Racine du projet"));
                ui.vertical(|ui| {
                    if ui.horizontal(|ui| root_field(ui, &mut n.root, 420.0)).inner {
                        n.root_changed();
                    }
                    hint(ui, crate::i18n::tr("le dossier du projet, celui qui contient WORK"));
                });
                ui.end_row();
                grid_label(ui, crate::i18n::tr("Nom"));
                n.named |= ui.add(egui::TextEdit::singleline(&mut n.name).desired_width(260.0)).changed();
                ui.end_row();
                if copy.is_none() {
                    grid_label(ui, crate::i18n::tr("Modèle"));
                    ui.vertical(|ui| {
                        let found = n.found.as_ref().map(|t| {
                            crate::tf!("« {} » (trouvé à la racine)", "“{}” (found at the root)", t.name)
                        });
                        let text = match (&n.start, &found) {
                            (Start::Template(i), _) => self.templates[*i].name.clone(),
                            (_, Some(f)) => f.clone(),
                            _ => String::new(),
                        };
                        egui::ComboBox::from_id_salt("new_template").selected_text(text).width(260.0).show_ui(
                            ui,
                            |ui| {
                                for (i, t) in self.templates.iter().enumerate() {
                                    ui.selectable_value(&mut n.start, Start::Template(i), &t.name);
                                }
                                if let Some(f) = &found {
                                    ui.selectable_value(&mut n.start, Start::AtRoot, f);
                                }
                            },
                        );
                        if found.is_some() && n.start != Start::AtRoot {
                            hint(ui, crate::i18n::tr("Des réglages CheckMate existent à la racine de ce projet : ils sont proposés dans ce menu."));
                        }
                    });
                    ui.end_row();
                }
            });
            if !n.error.is_empty() {
                ui.colored_label(Color32::from_rgb(235, 90, 80), &n.error);
            }
            ui.horizontal(|ui| {
                ok = ui.button(RichText::new(crate::i18n::tr("Créer le projet")).strong()).clicked();
                keep = !ui.button(crate::i18n::tr("Annuler")).clicked();
            });
        });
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
        dialog(ctx, &title, |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut typed).desired_width(320.0));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if matches!(what, NamePrompt::Save) {
                if exists.as_ref().is_some_and(|t| !templates::is_builtin_name(&t.name)) {
                    hint(
                        ui,
                        crate::i18n::tr("Ce modèle existe : il sera remplacé. Les projets déjà créés ne changent pas."),
                    );
                } else {
                    hint(ui, crate::i18n::tr("Garde tous les sous-dossiers du projet, sur ce poste."));
                }
            }
            if !error.is_empty() {
                ui.colored_label(Color32::from_rgb(235, 90, 80), &error);
            }
            ui.horizontal(|ui| {
                ok = ui.button("OK").clicked() || enter;
                keep = !ui.button(crate::i18n::tr("Annuler")).clicked();
            });
        });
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
        dialog(ctx, verb, |ui| {
            ui.label(text);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ok = ui.button(verb).clicked();
                keep = !ui.button(crate::i18n::tr("Annuler")).clicked();
            });
        });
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
        dialog(ctx, title, |ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(420.0));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                ok = ui.button("OK").clicked() || enter;
                keep = !ui.button(crate::i18n::tr("Annuler")).clicked();
            });
        });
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

/// Small window centered in the settings.
fn dialog(ctx: &egui::Context, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    let win = egui::Window::new(crate::ui::win_title(title))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]);
    crate::ui::show_win(ctx, win, add);
}

/// Root path, with the folder picker on Windows. True if changed.
fn root_field(ui: &mut egui::Ui, root: &mut String, w: f32) -> bool {
    #[allow(unused_mut)]
    let mut c =
        ui.add(egui::TextEdit::singleline(root).desired_width(w).hint_text(r"\\serveur\projets\mon_projet")).changed();
    #[cfg(windows)]
    if ui.button("…").on_hover_text(crate::i18n::tr("Choisir le dossier projet")).clicked() {
        if let Some(d) = rfd::FileDialog::new().set_title(crate::i18n::tr("Choisir le dossier projet")).pick_folder() {
            *root = d.to_string_lossy().to_string();
            c = true;
        }
    }
    c
}

/// "?" at the right of the "Template" row: a bubble on how to have an AI write a template.
fn ai_tip(ui: &mut egui::Ui) {
    let side = ui.spacing().interact_size.y;
    let (rect, r) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click());
    let col = if r.hovered() { Color32::WHITE } else { crate::timeline::NOTE_BAR };
    ui.painter().circle_stroke(rect.center(), side / 2.0 - 2.0, egui::Stroke::new(1.5, col));
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "?", egui::FontId::proportional(13.0), col);
    let r = r.on_hover_text(crate::i18n::tr("Astuce : faire écrire un modèle par une IA"));
    egui::Popup::menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        // a menu justifies its texts
        ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.set_width(440.0);
        ui.label(RichText::new(crate::i18n::tr("Astuce")).color(crate::timeline::NOTE_BAR));
        ui.label(RichText::new(crate::i18n::tr(
            "Le plus simple pour adapter CheckMate à votre pipeline : dans « Modèles », exportez un modèle en fichier \
             .json, puis donnez ce fichier à une IA (Claude, ChatGPT…) en lui montrant l'arborescence de votre projet. \
             Vous pouvez coller quelques chemins réels de versions, joindre des captures d'écran de vos dossiers, ou \
             carrément lui donner accès à vos dossiers pour qu'elle les analyse. Elle vous générera un modèle adapté, à \
             charger avec « Modèles > Importer… », une bonne première base que vous pourrez ajuster au besoin.",
        )).color(Color32::from_gray(210)));
        });
    });
}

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

/// Framed part of a sub-folder's page.
fn section(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(ui.visuals().panel_fill)
        .stroke(egui::Stroke::new(1.0, EDGE))
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
}

fn title(ui: &mut egui::Ui, t: &str) {
    ui.label(RichText::new(t).strong().color(Color32::WHITE));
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
    let mut c = false;
    let free = w.pipe.is_free();
    title(ui, if free { crate::i18n::tr("Dossiers") } else { crate::i18n::tr("Dossiers et versions") });
    let mono = |s: &mut String, ui: &mut egui::Ui| {
        ui.add(egui::TextEdit::singleline(s).desired_width(360.0).font(egui::TextStyle::Monospace)).changed()
    };
    egui::Grid::new("pipe_general").num_columns(2).spacing([16.0, 6.0]).show(ui, |ui| {
        grid_label(ui, crate::i18n::tr("Nom du sous-dossier"));
        ui.horizontal(|ui| {
            let old = w.pipe.clone();
            if ui.add(egui::TextEdit::singleline(&mut w.pipe.name).desired_width(180.0)).changed() {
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
            ui.label(crate::i18n::tr("Organisation"));
            c |= organization_menu(&mut w.pipe, ui);
        });
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Niveaux lus"));
        ui.horizontal(|ui| {
            // same setting, not counted from the same folder: each organization keeps its own value
            let (depth, max, from) = if free {
                (&mut w.pipe.free.depth, 12, crate::i18n::tr("sous-dossiers lus dans chaque dossier (date…)"))
            } else {
                let from = crate::i18n::tr("sous-dossiers lus dans une version, ex. 1 pour lire v003/jpg/");
                (&mut w.pipe.version_depth, 4, from)
            };
            c |= ui.add(egui::DragValue::new(depth).range(0..=max)).changed();
            hint(ui, from);
        });
        ui.end_row();
        if free {
            c |= free_rows(&mut w.pipe.free, ui, mono);
            return;
        }
        let names = w.pipe.clone();
        grid_label(ui, crate::i18n::tr("Chemin d'un département"));
        ui.horizontal(|ui| {
            c |= pattern_field(ui, &names, &mut w.pipe.tree, mono);
            let (t, d) = (names.token(), "{dept}");
            hint(
                ui,
                &crate::tf!("depuis la racine du projet, avec {t} et {d}", "from the project root, with {t} and {d}"),
            );
        });
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Nom des versions"));
        ui.horizontal(|ui| {
            c |= pattern_field(ui, &names, &mut w.pipe.version_name, mono);
            hint(ui, crate::i18n::tr("« _v{ver} » accepte aussi « -v » (signalé en orange)"));
        });
        ui.end_row();
    });
    if !free {
        ui.separator();
        test_row(w, ui);
    }
    c
}

const FREE_TIP: &str = "Des dossiers sans nomenclature, comme des dates, avec des médias à n'importe quel niveau";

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
    let (name, tip) = entry(was);
    let menu = egui::ComboBox::from_id_salt("organization").selected_text(name).width(170.0).show_ui(ui, |ui| {
        for v in [false, true] {
            let (name, tip) = entry(v);
            ui.selectable_value(&mut p.free.on, v, name).on_hover_text(tip);
        }
    });
    menu.response.on_hover_text(tip);
    if p.free.on && p.free.path.is_empty() {
        // same folder as with the departments
        let by_dept = Pipeline { free: FreeTree::default(), ..p.clone() };
        p.free.path = by_dept.shots_dir(Path::new("")).to_string_lossy().replace('\\', "/");
    }
    p.free.on != was
}

/// Path and order of a free sub-folder.
fn free_rows(f: &mut FreeTree, ui: &mut egui::Ui, mono: impl Fn(&mut String, &mut egui::Ui) -> bool) -> bool {
    let mut c = false;
    grid_label(ui, crate::i18n::tr("Chemin"));
    ui.horizontal(|ui| {
        c |= mono(&mut f.path, ui);
        hint(ui, crate::i18n::tr("depuis la racine du projet ; chaque dossier dedans devient une ligne"));
    });
    ui.end_row();
    grid_label(ui, crate::i18n::tr("Ordre"));
    ui.horizontal(|ui| {
        let label = |recent: bool| {
            if recent {
                crate::i18n::tr("Dates récentes en haut")
            } else {
                crate::i18n::tr("De A à Z")
            }
        };
        egui::ComboBox::from_id_salt("free_order").selected_text(label(f.recent_first)).width(200.0).show_ui(
            ui,
            |ui| {
                for v in [true, false] {
                    c |= ui.selectable_value(&mut f.recent_first, v, label(v)).changed();
                }
            },
        );
        hint(ui, crate::i18n::tr("d'après le nom des dossiers"));
    });
    ui.end_row();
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

fn dept_section(w: &mut ProjectTab, ui: &mut egui::Ui) -> bool {
    let mut c = false;
    ui.horizontal(|ui| {
        title(ui, crate::i18n::tr("Départements"));
        hint(
            ui,
            &crate::tf!(
                "{} départements, dans l'ordre du navigateur",
                "{} departments, in the browser's order",
                w.pipe.departments.len()
            ),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(crate::i18n::tr("+ Ajouter un département")).clicked() {
                add_dept(w);
                c = true;
            }
        });
    });
    let mut action: Option<(usize, i32)> = None;
    let names = w.pipe.clone();
    let show_last = std::mem::take(&mut w.show_last);
    let cs_names = config().colorspace_names();
    egui::ScrollArea::horizontal().id_salt("dept_hscroll").show(ui, |ui| {
        egui::Grid::new("pipe_depts").num_columns(9).striped(true).spacing([6.0, 4.0]).show(ui, |ui| {
            for (h, tip) in [
                (crate::i18n::tr("Nom"), ""),
                (crate::i18n::tr("Dossier"), ""),
                (crate::i18n::tr("Code dans le nom"), crate::i18n::tr("{dept} dans le nom des versions ; vide = nom du dossier")),
                (crate::i18n::tr("Organisation"), crate::i18n::tr("Standard : un dossier par version. Avec sous-dossiers : rangement flat/, graded/… et noms libres. Libre : dossiers et fichiers versionnés en vrac.")),
                (crate::i18n::tr("Rôle"), crate::i18n::tr("La plate est proposée en B pour la roto (superposition) et la paint (split)")),
                (crate::i18n::tr("Entrée par défaut"), ""),
                (crate::i18n::tr("Vidéos en vrac"), crate::i18n::tr("QuickTime posés directement dans le dossier, nommage libre (ex. motion)")),
                (crate::i18n::tr("Nomenclature propre"), ""),
                ("", ""),
            ] {
                let r = ui.label(RichText::new(h).small().strong());
                if !tip.is_empty() {
                    r.on_hover_text(tip);
                }
            }
            ui.end_row();
            let n = w.pipe.departments.len();
            for (i, d) in w.pipe.departments.iter_mut().enumerate() {
                let h = ui.spacing().interact_size.y;
                c |= ui.add_sized([94.0, h], egui::TextEdit::singleline(&mut d.name)).changed();
                let hint = d.name.clone();
                c |= ui.add_sized([94.0, h], egui::TextEdit::singleline(&mut d.folder).hint_text(hint)).changed();
                let hint = d.folder().to_string();
                c |= ui
                    .add_sized([94.0, h], egui::TextEdit::singleline(&mut d.code).hint_text(hint))
                    .on_hover_text(crate::i18n::tr("{dept} dans le nom des versions ; vide = nom du dossier"))
                    .changed();
                egui::ComboBox::from_id_salt(("lay", i)).selected_text(layout_label(d.layout)).width(136.0).show_ui(
                    ui,
                    |ui| {
                        for l in [Layout::Standard, Layout::Grouped, Layout::Free] {
                            c |= ui.selectable_value(&mut d.layout, l, layout_label(l)).changed();
                        }
                    },
                );
                egui::ComboBox::from_id_salt(("role", i)).selected_text(role_label(d.role)).width(76.0).show_ui(
                    ui,
                    |ui| {
                        for r in [Role::None, Role::Plate, Role::Roto, Role::Paint] {
                            c |= ui.selectable_value(&mut d.role, r, role_label(r)).changed();
                        }
                    },
                );
                let cur = if d.input.is_empty() { crate::i18n::tr("automatique").to_string() } else { d.input.clone() };
                egui::ComboBox::from_id_salt(("inp", i)).selected_text(cur).width(124.0).truncate().show_ui(ui, |ui| {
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
                c |= pattern_field(ui, &names, &mut d.pattern, |s, ui| {
                    let edit = egui::TextEdit::singleline(s)
                        .hint_text(crate::i18n::tr("(générale)"))
                        .font(egui::TextStyle::Monospace);
                    ui.add_sized([132.0, h], edit).changed()
                });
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
                    if show_last && i + 1 == n {
                        ui.scroll_to_cursor(None);
                    }
                });
                ui.end_row();
            }
        });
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

fn formats_section(w: &mut ProjectTab, ui: &mut egui::Ui) -> bool {
    let mut c = false;
    let name = if w.pipe.is_free() { "Formats" } else { crate::i18n::tr("Plates et formats") };
    let head = RichText::new(name).strong().color(Color32::WHITE);
    egui::CollapsingHeader::new(head).id_salt("pipe_formats").show(ui, |ui| c = formats_grid(w, ui));
    c
}

fn formats_grid(w: &mut ProjectTab, ui: &mut egui::Ui) -> bool {
    let mut c = false;
    egui::Grid::new("pipe_formats").num_columns(2).spacing([16.0, 16.0]).show(ui, |ui| {
        let free = w.pipe.is_free();
        if !free {
        grid_label(ui, crate::i18n::tr("Plate par défaut : ordre des sous-dossiers"));
        ui.vertical(|ui| {
            if ui.add(egui::TextEdit::singleline(&mut w.plate_groups).desired_width(420.0)).changed() {
                w.pipe.plate_groups = w.plate_groups.split([',', ';']).map(|x| x.trim()).filter(|x| !x.is_empty()).map(|x| if x == ROOT_TOKEN { String::new() } else { x.to_string() }).collect();
                c = true;
            }
            ui.label(RichText::new(crate::tf!("dans le département de rôle Plate ; {ROOT_TOKEN} = versions rangées directement dans le département", "in the department with the Plate role; {ROOT_TOKEN} = versions stored directly in the department")).color(egui::Color32::from_gray(185)).size(11.5));
        });
        ui.end_row();
        }
        grid_label(ui, crate::i18n::tr("Extensions d'images"));
        if ui.add(egui::TextEdit::singleline(&mut w.img_ext).desired_width(420.0)).changed() {
            w.pipe.image_ext = split(&w.img_ext);
            c = true;
        }
        ui.end_row();
        grid_label(ui, crate::i18n::tr("Extensions de vidéos"));
        if ui.add(egui::TextEdit::singleline(&mut w.mov_ext).desired_width(420.0)).changed() {
            w.pipe.movie_ext = split(&w.mov_ext);
            c = true;
        }
        ui.end_row();
        if free {
            return;
        }
        grid_label(ui, crate::i18n::tr("Format préféré (si plusieurs)"));
        if ui.add(egui::TextEdit::singleline(&mut w.fmt_order).desired_width(420.0)).changed() {
            w.pipe.format_order = split(&w.fmt_order);
            c = true;
        }
        ui.end_row();
    });
    c
}

/// Test of the naming: what CheckMate reads in the name of a version folder.
fn test_row(w: &mut ProjectTab, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        title(ui, crate::i18n::tr("Tester un nom"));
        ui.add_space(6.0);
        ui.label(match w.pipe.item() {
            Item::Shot => crate::i18n::tr("Shot :"),
            Item::Asset => crate::i18n::tr("Asset :"),
            Item::Other => crate::i18n::tr("Nom :"),
        });
        ui.add(egui::TextEdit::singleline(&mut w.test_shot).desired_width(125.0));
        ui.label(crate::i18n::tr("Version :"));
        ui.add(egui::TextEdit::singleline(&mut w.test_name).desired_width(290.0));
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
