//! Browser: project and sub-folder menus, shot / department / version tree, filters, version details.

use super::theme::Tip as _;
use super::*;
use crate::projects::Bookmark;
use crate::scanner::Shot;

// ====================================================================== browser
pub(super) enum Row {
    Shot(String),
    Info(String, Color32),
    Dept(String, String, usize),
    Group(String, String, String, usize),
    Version(String, String, f32),
    Ignored(String, String, usize),
    IgnoredItem(String),
    /// folder of a free sub-folder
    Folder(Folder),
}

/// Folder row of a free sub-folder. Folders that only hold one other folder are shown as one row.
pub(super) struct Folder {
    shot: String,
    /// path below the date: "EXR/ACEScg/v001"
    path: String,
    /// "ACEScg / v001"
    label: String,
    indent: f32,
}

/// One row laid out right to left, `h` high. `ui.with_layout(right_to_left)` alone takes the whole height left
/// in a vertical panel: the row ends up centered in the panel and pushes the tree out of it.
fn rtl_row(ui: &mut egui::Ui, h: f32, add: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(vec2(w, h), egui::Layout::right_to_left(egui::Align::Center), add);
}

pub(super) fn browser(app: &mut App, ui: &mut egui::Ui) {
    if app.projects.list.is_empty() {
        add_project(app, ui);
        return;
    }
    egui::Frame::NONE.inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 4 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        // right to left: the menus share exactly the width left by the button, whatever the font or the scale
        rtl_row(ui, theme::H, |ui| {
            let tip = crate::i18n::tr("Rescanner");
            if icons::Button::new("arrows-clockwise", [28.0, 28.0], 16.0).tip(tip).show(ui).clicked() {
                app.scan_root();
            }
            // the sub-folder doesn't stretch: its names are short
            let w = ui.available_width() - 6.0;
            ui.add_space((w * 0.05).floor());
            folder_menu(app, ui, (w * 0.33).floor());
            let left = ui.available_width();
            project_menu(app, ui, left);
        });
        let hint = filter_hint(&pipeline::current());
        rtl_row(ui, theme::H, |ui| {
            dept_filter_button(app, ui);
            let w = ui.available_width();
            let edit = theme::field(&mut app.browser.filter_text, w).margin(egui::Margin {
                left: 32,
                right: 9,
                top: 4,
                bottom: 4,
            });
            let r = ui.add(edit.hint_text(hint));
            let i = Rect::from_min_size(r.rect.min + vec2(8.0, 0.0), vec2(16.0, r.rect.height()));
            icons::draw_sized(ui.painter(), i, "magnifying-glass", 14.0, theme::TX2);
        });
    });
    // the rows reach 4 points from the edges, and touch each other
    let tree = ui.available_rect_before_wrap().shrink2(vec2(4.0, 0.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(tree), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        tree_and_details(app, ui);
    });
}

/// Row under the mouse.
const ROW_HOVER: Color32 = theme::CARD;
/// Height of a row of the tree.
const ROW_H: f32 = 25.0;

fn tree_and_details(app: &mut App, ui: &mut egui::Ui) {
    bookmarks(app, ui);
    let rows = build_rows(app);
    let details_h = if matches!(app.browser.selected, Some(Selection::Version(..))) { 150.0 } else { 0.0 };
    let tree_h = (ui.available_height() - details_h).max(80.0);
    let row_h = ROW_H;
    let sel_idx = if app.browser.scroll_to_selected {
        rows.iter().position(|r| match (r, &app.browser.selected) {
            (Row::Version(s, k, _), Some(Selection::Version(s2, k2))) => s == s2 && k == k2,
            (Row::Shot(s), Some(Selection::Shot(s2))) => s == s2,
            // a bookmarked folder may be in the middle of a row
            (Row::Folder(f), Some(Selection::Folder(s, p))) => {
                f.shot == *s && (f.path == *p || scanner::in_folder(&f.path, p))
            }
            _ => false,
        })
    } else {
        None
    };
    let mut sa = egui::ScrollArea::vertical().id_salt("tree").max_height(tree_h).auto_shrink([false, false]);
    if let Some(i) = sel_idx {
        sa = sa.vertical_scroll_offset((i as f32 * row_h - tree_h / 3.0).max(0.0));
        app.browser.scroll_to_selected = false;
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
    if let Some(Selection::Version(s, k)) = app.browser.selected.clone() {
        let x = ui.max_rect().x_range().expand(4.0);
        ui.painter().hline(x, ui.cursor().top(), Stroke::new(1.0, theme::LINE));
        ui.add_space(9.0);
        egui::ScrollArea::vertical().id_salt("details").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                details(app, ui, &s, &k)
            });
        });
    }
}

/// Hint of the name filter: "shots" keeps its example, another sub-folder gets its name.
fn filter_hint(pipe: &pipeline::Pipeline) -> String {
    let folder = pipe.name.as_str();
    if pipe.is_free() {
        crate::i18n::tr("Filtrer les dossiers et les médias…").into()
    } else if folder.eq_ignore_ascii_case("shots") {
        crate::i18n::tr("Filtrer les shots… (ex. 20 → 0020, 0120)").into()
    } else {
        crate::tf!("Filtrer « {folder} »…", "Filter “{folder}”…")
    }
}

/// No project yet: "+ Add a project" in the middle of the browser, which opens the settings.
fn add_project(app: &mut App, ui: &mut egui::Ui) {
    const SIDE: f32 = 46.0;
    let area = ui.available_rect_before_wrap();
    let r = ui.allocate_rect(area, Sense::hover()).rect;
    let zone = Rect::from_center_size(r.center(), vec2((r.width() - 8.0).min(180.0), SIDE + 34.0));
    let resp = ui.interact(zone, egui::Id::unique("add_project"), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let (bg, fg) = if resp.hovered() { (theme::HOVER, Color32::WHITE) } else { (theme::RAISE, theme::TX) };
    let sq = Rect::from_center_size(pos2(zone.center().x, zone.top() + SIDE / 2.0), vec2(SIDE, SIDE));
    let p = ui.painter_at(r);
    p.rect_filled(sq, theme::WIN_R, bg);
    icons::draw_sized(&p, sq, "plus", 24.0, fg);
    p.text(
        pos2(zone.center().x, zone.bottom() - 12.0),
        Align2::CENTER_CENTER,
        crate::i18n::tr("Ajouter un projet"),
        FontId::proportional(14.0),
        fg,
    );
    if resp.clicked() {
        app.settings_win = Some(crate::settings_ui::SettingsWin::new_project(app));
    }
}

/// Menu of the projects: it only chooses, everything else is in Settings > Projects.
fn project_menu(app: &mut App, ui: &mut egui::Ui, w: f32) {
    let Some(cur) = app.projects.active() else { return };
    let (cur_id, name, root) = (cur.id.clone(), cur.name.clone(), cur.root.clone());
    let mut pick = None;
    let r = theme::combo("project").selected_text(name).width(w).truncate().show_ui(ui, |ui| {
        app.check_reachable();
        for p in &app.projects.list {
            let off = app.browser.reachable.get(&p.id) == Some(&false);
            let text = if off {
                RichText::new(crate::tf!("{} (injoignable)", "{} (unreachable)", p.name)).color(theme::TX3)
            } else {
                RichText::new(&p.name)
            };
            if ui.selectable_label(p.id == cur_id, text).tip(&p.root).clicked() {
                pick = Some(p.id.clone());
            }
        }
    });
    r.response.tip(root);
    if let Some(id) = pick {
        app.show_project(&id);
    }
}

/// Menu of the project's sub-folders (shots, assets…).
fn folder_menu(app: &mut App, ui: &mut egui::Ui, w: f32) {
    let Some(p) = app.projects.active() else { return };
    let cur = p.active().map(|f| f.name.clone()).unwrap_or_default();
    let mut pick = None;
    let r = theme::combo("project_folder").selected_text(&cur).width(w).truncate().show_ui(ui, |ui| {
        for f in &p.folders {
            if ui.selectable_label(f.name == cur, &f.name).clicked() {
                pick = Some(f.name.clone());
            }
        }
    });
    if let Some(d) = p.shots_dir(&cur) {
        r.response.tip(d.to_string_lossy());
    }
    if let Some(f) = pick {
        app.show_folder(&f);
    }
}

/// Star after the name of a row: yellow on a bookmarked element, outlined on the row under the mouse.
fn star(
    ui: &mut egui::Ui,
    row: &egui::Response,
    x: f32,
    on: bool,
    bookmark: impl FnOnce() -> Bookmark,
    actions: &mut Vec<TreeAction>,
) -> f32 {
    const SIDE: f32 = 12.0;
    if !on && !row.contains_pointer() {
        return x;
    }
    let r = Rect::from_center_size(pos2(x + SIDE / 2.0, row.rect.center().y), vec2(SIDE, SIDE));
    if r.right() > row.rect.right() {
        return x;
    }
    let resp = ui.interact(r.expand(2.0), row.id.with("star"), Sense::click());
    let (kind, col) = match (on, resp.hovered()) {
        (true, _) => ("star-fill", STAR_C),
        (false, true) => ("star", STAR_C),
        (false, false) => ("star", theme::TX3),
    };
    icons::draw(&ui.painter_at(row.rect), r, kind, col);
    if resp.tip(bookmark_label(on)).clicked() {
        actions.push(TreeAction::Bookmark(bookmark()));
    }
    x + SIDE + 4.0
}

fn star_icon(on: bool) -> &'static str {
    if on {
        "star-fill"
    } else {
        "star"
    }
}

/// Menu entry greyed out unless `on`; true when clicked.
fn item_if(ui: &mut egui::Ui, on: bool, text: &str) -> bool {
    ui.add_enabled_ui(on, |ui| theme::item(ui, "", text, "").clicked()).inner
}

pub(super) fn bookmark_label(on: bool) -> &'static str {
    if on {
        crate::i18n::tr("Retirer des bookmarks")
    } else {
        crate::i18n::tr("Ajouter aux bookmarks")
    }
}

pub(super) fn dept_filter_button(app: &mut App, ui: &mut egui::Ui) {
    let pipe = pipeline::current();
    let free = pipe.is_free();
    let tip = if free {
        crate::i18n::tr("Filtre par format.\nClic : activer / éteindre ; clic droit : choisir les formats.")
    } else {
        crate::i18n::tr("Filtre par département.\nClic : activer / éteindre ; clic droit : choisir les départements.")
    };
    let on = app.browser.filter_active;
    let r = icons::Button::new("funnel", [28.0, 28.0], 16.0).on(on).menu(true).tip(tip).show(ui);
    if r.clicked() {
        app.browser.filter_active = !app.browser.filter_active;
        save_filter(app);
    }
    // the menu stays open while ticking several departments (close: click outside)
    egui::Popup::context_menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let title =
            if free { crate::i18n::tr("Formats affichés") } else { crate::i18n::tr("Départements affichés") };
        theme::menu(ui, 200.0);
        theme::heading(ui, None, title);
        for d in pipe.filter_names() {
            let on = app.browser.dept_filter.contains(&d);
            if theme::item_check(ui, on, if free { format_label(&d) } else { &d }, "").clicked() {
                if on {
                    app.browser.dept_filter.remove(&d);
                } else {
                    app.browser.dept_filter.insert(d.clone());
                }
                app.browser.filter_active = true;
                save_filter(app);
            }
        }
        theme::menu_line(ui);
        if theme::item(ui, "", crate::i18n::tr("Tout"), "").clicked() {
            app.browser.dept_filter = pipe.filter_names().into_iter().collect();
            save_filter(app);
        }
        if theme::item(ui, "", crate::i18n::tr("Aucun"), "").clicked() {
            app.browser.dept_filter.clear();
            app.browser.filter_active = true;
            save_filter(app);
        }
    });
}

/// Format of the filter of a free sub-folder (`pipeline::FORMATS`).
fn format_label(f: &str) -> &'static str {
    match f {
        "exr" => crate::i18n::tr("Séquences EXR"),
        "images" => crate::i18n::tr("Autres images"),
        "mov" => "MOV",
        "mp4" => "MP4",
        _ => crate::i18n::tr("Autres vidéos"),
    }
}

pub fn save_filter(app: &mut App) {
    app.store_view();
    app.projects.save();
}

pub(super) fn build_rows(app: &App) -> Vec<Row> {
    let mut rows = vec![];
    if app.browser.shots.is_empty() {
        rows.push(Row::Info(app.browser.shots_msg.clone(), UNK_C));
        return rows;
    }
    let pipe = pipeline::current();
    if pipe.is_free() {
        app.browser.shots.iter().for_each(|s| free_rows(app, s, &mut rows));
        return rows;
    }
    for s in &app.browser.shots {
        if !scanner::shot_matches(&s.name, &app.browser.filter_text) {
            continue;
        }
        rows.push(Row::Shot(s.name.clone()));
        if !app.browser.expanded.contains(&s.name) {
            continue;
        }
        if !s.scanned {
            rows.push(Row::Info(crate::i18n::tr("    scan en cours…").into(), UNK_C));
            continue;
        }
        if s.departments.is_empty() {
            rows.push(Row::Info(crate::i18n::tr("    (aucun des départements du projet trouvé ici)").into(), UNK_C));
        }
        for dn in pipe.dept_names().iter() {
            let Some(d) = s.dept(dn) else { continue };
            if app.browser.filter_active && !app.browser.dept_filter.contains(dn) {
                continue;
            }
            rows.push(Row::Dept(s.name.clone(), d.name.clone(), d.versions.len()));
            if app.browser.collapsed_depts.contains(&(s.name.clone(), d.name.clone())) {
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
                    if app.browser.collapsed_groups.contains(&(s.name.clone(), d.name.clone(), v.group.clone())) {
                        continue;
                    }
                    rows.push(Row::Version(s.name.clone(), v.key(), 58.0));
                } else {
                    rows.push(Row::Version(s.name.clone(), v.key(), 42.0));
                }
            }
            if !d.ignored.is_empty() {
                rows.push(Row::Ignored(s.name.clone(), d.name.clone(), d.ignored.len()));
                if app.browser.expanded_ignored.contains(&(s.name.clone(), d.name.clone())) {
                    for n in &d.ignored {
                        rows.push(Row::IgnoredItem(n.clone()));
                    }
                }
            }
        }
    }
    rows
}

/// Rows of a date of a free sub-folder: its media, then its folders and what they hold.
fn free_rows(app: &App, s: &Shot, rows: &mut Vec<Row>) {
    let b = &app.browser;
    let dept = s.departments.first();
    // the text is searched in the date, then in the folders and media already read
    let all = scanner::free_matches(&s.name, &b.filter_text);
    let shown: Vec<&Version> = dept
        .iter()
        .flat_map(|d| &d.versions)
        .filter(|v| !b.filter_active || b.dept_filter.contains(v.format()))
        .filter(|v| all || scanner::free_matches(&v.short(), &b.filter_text))
        .collect();
    if !all && shown.is_empty() {
        return;
    }
    rows.push(Row::Shot(s.name.clone()));
    if !b.expanded.contains(&s.name) {
        return;
    }
    if !s.scanned {
        rows.push(Row::Info(crate::i18n::tr("    scan en cours…").into(), UNK_C));
        return;
    }
    if !s.error.is_empty() {
        rows.push(Row::Info(format!("    {}\n{}", crate::i18n::tr("erreur lecture"), s.error), ERR_C));
    }
    let Some(d) = dept else { return };
    if shown.is_empty() && !d.versions.is_empty() {
        rows.push(Row::Info(crate::i18n::tr("    (tout est masqué par le filtre)").into(), UNK_C));
    }
    folder_rows(app, &s.name, &shown, "", 0, rows);
    if !d.ignored.is_empty() {
        rows.push(Row::Ignored(s.name.clone(), String::new(), d.ignored.len()));
        if b.expanded_ignored.contains(&(s.name.clone(), String::new())) {
            rows.extend(d.ignored.iter().map(|n| Row::IgnoredItem(n.clone())));
        }
    }
}

/// Rows of the folder `at`, `level` rows below the date. `l`: everything it holds, in the order of the tree (its
/// own media first, each folder in one piece).
fn folder_rows(app: &App, shot: &str, l: &[&Version], at: &str, level: usize, rows: &mut Vec<Row>) {
    const STEP: f32 = 14.0;
    let indent = level as f32 * STEP;
    let own = l.iter().take_while(|v| v.group == at).count();
    rows.extend(l[..own].iter().map(|v| Row::Version(shot.into(), v.key(), 42.0 + indent)));
    // first folder of `group` below `at`
    fn child<'a>(group: &'a str, at: &str) -> &'a str {
        let from = if at.is_empty() { 0 } else { at.len() + 1 };
        let end = group[from..].find('/').map_or(group.len(), |i| from + i);
        &group[..end]
    }
    let mut l = &l[own..];
    while let Some(v) = l.first() {
        let mut path = child(&v.group, at);
        let n = l.iter().take_while(|x| child(&x.group, at) == path).count();
        let (inside, rest) = l.split_at(n);
        // same first and last folder, and no media of its own: nothing else in it
        while v.group != path && child(&inside[n - 1].group, path) == child(&v.group, path) {
            path = child(&v.group, path);
        }
        let from = if at.is_empty() { 0 } else { at.len() + 1 };
        rows.push(Row::Folder(Folder {
            shot: shot.into(),
            path: path.into(),
            label: path[from..].replace('/', " / "),
            indent,
        }));
        let folded = app.browser.collapsed_groups.contains(&(shot.to_string(), String::new(), path.to_string()));
        // what the text filter found is shown
        if !folded || !app.browser.filter_text.trim().is_empty() {
            folder_rows(app, shot, inside, path, level + 1, rows);
        }
        l = rest;
    }
}

/// "Bookmarks" section above the tree, for every sub-folder of the project; nothing when there are none.
fn bookmarks(app: &mut App, ui: &mut egui::Ui) {
    /// more bookmarks than that scroll
    const MAX_ROWS: usize = 8;
    let Some(p) = app.projects.active() else { return };
    let (n, open) = (p.bookmarks.len() + p.media.len(), !p.bookmarks_folded);
    let tree = p.bookmarks.len();
    let dropped = app.dropped_media().len();
    if n == 0 && dropped == 0 {
        return;
    }
    let h = ROW_H;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let paint = ui.painter_at(rect);
    let y = rect.center().y;
    if resp.hovered() {
        paint.rect_filled(rect, 4.0, ROW_HOVER);
    }
    arrow(&paint, pos2(rect.left() + 9.0, y), open, theme::TX2);
    let at = pos2(rect.left() + 21.0, y);
    paint.text(at, Align2::LEFT_CENTER, "Bookmarks", bold(13.0), theme::TX);
    let at = pos2(rect.right() - 6.0, y);
    if n > 0 {
        paint.text(at, Align2::RIGHT_CENTER, n.to_string(), FontId::proportional(11.5), UNK_C);
    }
    let mut actions = vec![];
    if open {
        let gap = ui.spacing().item_spacing.y;
        egui::ScrollArea::vertical()
            .id_salt("bookmarks")
            .max_height(MAX_ROWS as f32 * (h + gap))
            .auto_shrink([false, true])
            .show_rows(ui, h, n, |ui, range| {
                for i in range {
                    if let Some(b) = app.bookmarks().get(i) {
                        bookmark_row(app, ui, b, h, &mut actions);
                    } else if let Some(m) = app.bookmarked_media().get(i - tree) {
                        media_row(app, ui, m, None, h, &mut actions);
                    }
                }
            });
    }
    // dropped media not kept yet: shown even when the section is folded, until another media replaces them
    for (which, v) in app.dropped_media() {
        media_row(app, ui, &v.path.to_string_lossy(), Some(which), h, &mut actions);
    }
    ui.add_space(8.0);
    if resp.clicked() {
        if let Some(p) = app.projects.active_mut() {
            p.bookmarks_folded = open;
        }
        app.projects.save();
    }
    for a in actions {
        apply_tree_action(app, a);
    }
}

fn bookmark_row(app: &App, ui: &mut egui::Ui, b: &Bookmark, h: f32, actions: &mut Vec<TreeAction>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let p = ui.painter_at(rect);
    let y = rect.center().y;
    if resp.contains_pointer() {
        p.rect_filled(rect, 4.0, ROW_HOVER);
    }
    let state = app.marked(b);
    let missing = matches!(state, Marked::Missing);
    let grey = Color32::from_gray(0x78);
    let star = Rect::from_center_size(pos2(rect.left() + 24.0, y), vec2(13.0, 13.0));
    let sr = ui.interact(star.expand(2.0), resp.id.with("star"), Sense::click());
    icons::draw(&p, star, "star-fill", if missing { grey } else { STAR_C });
    if sr.tip(bookmark_label(true)).clicked() {
        actions.push(TreeAction::Bookmark(b.clone()));
    }
    let r = p.text(
        pos2(rect.left() + 39.0, y),
        Align2::LEFT_CENTER,
        &b.shot,
        FontId::proportional(13.0),
        if missing { grey } else { theme::TX },
    );
    let small = FontId::proportional(11.5);
    let folder = p.text(pos2(rect.right() - 6.0, y), Align2::RIGHT_CENTER, &b.folder, small.clone(), UNK_C);
    let version = match &state {
        Marked::Version(v) => Some(*v),
        _ => None,
    };
    let what = match (version, b.version.is_empty()) {
        // a department plays its latest version: shown
        (Some(v), true) => format!("{} → {}", b.dept, v.short()),
        (Some(v), false) => format!("{} {}", b.dept, v.short()).trim().to_string(),
        (None, _) => [&b.dept, &b.group, &b.version].map(|x| x.as_str()).join(" ").trim().to_string(),
    };
    let what = if missing { format!("{what} {}", crate::i18n::tr("introuvable")).trim().to_string() } else { what };
    let avail = folder.left() - r.right() - 16.0;
    if avail > 20.0 && !what.is_empty() {
        let mut job = egui::text::LayoutJob::simple_singleline(what.clone(), small, if missing { grey } else { UNK_C });
        job.wrap = egui::text::TextWrapping::truncate_at_width(avail);
        let g = p.layout_job(job);
        p.galley(pos2(r.right() + 8.0, y - g.size().y / 2.0), g, UNK_C);
    }
    let resp = resp.tip(format!(
        "{} {what}\n{}",
        b.shot,
        crate::i18n::tr(
            "Clic : montrer dans l'arborescence · Double-clic : lire en A (un département lit sa dernière version)"
        )
    ));
    let vk = version.map(|v| (v.shot.clone(), v.key()));
    if resp.double_clicked() {
        if let Some((s, k)) = vk.clone() {
            let (ctrl, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
            actions.push(if ctrl {
                TreeAction::LoadB(s, k)
            } else if shift && app.b.is_some() {
                TreeAction::LoadAKeepB(s, k)
            } else {
                TreeAction::LoadA(s, k)
            });
        }
    } else if resp.clicked() {
        actions.push(TreeAction::OpenBookmark(b.clone()));
    }
    resp.context_menu(|ui| {
        theme::menu(ui, 230.0);
        if let Some((s, k)) = &vk {
            if theme::item(ui, "", crate::i18n::tr("Lire en A"), "").clicked() {
                actions.push(TreeAction::LoadA(s.clone(), k.clone()));
            }
            if item_if(ui, app.a.is_some(), crate::i18n::tr("Lire en B (Ctrl+double-clic)")) {
                actions.push(TreeAction::LoadB(s.clone(), k.clone()));
            }
            theme::menu_line(ui);
        }
        if theme::item(ui, star_icon(true), bookmark_label(true), "").clicked() {
            actions.push(TreeAction::Bookmark(b.clone()));
        }
    });
}

/// Media outside the tree: a bookmarked one, or the one dropped in A (0) or B (1), which a click on its star keeps.
fn media_row(app: &App, ui: &mut egui::Ui, path: &str, dropped: Option<usize>, h: f32, actions: &mut Vec<TreeAction>) {
    let file = std::path::PathBuf::from(path);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let p = ui.painter_at(rect);
    let y = rect.center().y;
    if dropped.is_some() {
        p.rect_filled(rect, 4.0, theme::SEL);
    } else if resp.contains_pointer() {
        p.rect_filled(rect, 4.0, ROW_HOVER);
    }
    let missing = app.browser.media_there.get(path) == Some(&false);
    let grey = Color32::from_gray(0x78);
    let star = Rect::from_center_size(pos2(rect.left() + 24.0, y), vec2(13.0, 13.0));
    let sr = ui.interact(star.expand(2.0), resp.id.with("star"), Sense::click());
    let tip = if dropped.is_some() {
        icons::draw(&p, star, "star", STAR_C);
        crate::i18n::tr("Garder dans les bookmarks")
    } else {
        icons::draw(&p, star, "star-fill", if missing { grey } else { STAR_C });
        bookmark_label(true)
    };
    let toggle = || match dropped {
        Some(which) => TreeAction::KeepDropped(which),
        None => TreeAction::RemoveMedia(path.to_string()),
    };
    if sr.tip(tip).clicked() {
        actions.push(toggle());
    }
    // the label goes first: the name is cut, not it
    let small = FontId::proportional(11.5);
    let label = if dropped.is_some() { crate::i18n::tr("déposé") } else { crate::i18n::tr("externe") };
    let label = p.text(pos2(rect.right() - 6.0, y), Align2::RIGHT_CENTER, label, small.clone(), UNK_C);
    let is_slot = |c: &Option<crate::app::ClipState>| c.as_ref().is_some_and(|c| c.version.path == file);
    let (in_a, in_b) = (is_slot(&app.a), is_slot(&app.b));
    let col = if missing { grey } else { theme::TX };
    let ext = scanner::ext_of(path).to_uppercase();
    let name = scanner::file_name(&file);
    let stem = match ext.len() {
        0 => name.as_str(),
        n => name[..name.len() - n - 1].trim_end_matches('#').trim_end_matches(['.', '_']),
    };
    let left = rect.left() + 39.0;
    let mut job = egui::text::LayoutJob::simple_singleline(
        if stem.is_empty() { &name } else { stem }.into(),
        FontId::proportional(13.0),
        col,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width((label.left() - left - 8.0).max(10.0));
    let g = p.layout_job(job);
    let mut x = left + g.size().x + 6.0;
    p.galley(pos2(left, y - g.size().y / 2.0), g, col);
    for (which, on) in [in_a, in_b].into_iter().enumerate() {
        if on && x + 20.0 < label.left() {
            theme::paint_tag(&p, Rect::from_center_size(pos2(x + 8.0, y), vec2(14.0, 14.0)), which);
            x += 20.0;
        }
    }
    let what = if missing { crate::i18n::tr("introuvable").to_string() } else { ext };
    let g = p.layout_no_wrap(what, small, if missing { grey } else { UNK_C });
    if x + g.size().x + 8.0 < label.left() {
        p.galley(pos2(x, y - g.size().y / 2.0), g, UNK_C);
    }
    let resp = resp.tip(format!(
        "{}\n{}",
        shown_path(&file),
        crate::i18n::tr("Double-clic : lire en A · Ctrl+double-clic : lire en B")
    ));
    if resp.double_clicked() {
        let (ctrl, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
        let slot = if ctrl {
            MediaSlot::B
        } else if shift && app.b.is_some() {
            MediaSlot::KeepB
        } else {
            MediaSlot::A
        };
        actions.push(TreeAction::OpenMedia(file.clone(), slot));
    }
    resp.context_menu(|ui| {
        theme::menu(ui, 230.0);
        if theme::item(ui, "", crate::i18n::tr("Lire en A"), "").clicked() {
            actions.push(TreeAction::OpenMedia(file.clone(), MediaSlot::A));
        }
        if item_if(ui, app.a.is_some(), crate::i18n::tr("Lire en B (Ctrl+double-clic)")) {
            actions.push(TreeAction::OpenMedia(file.clone(), MediaSlot::B));
        }
        theme::menu_line(ui);
        if theme::item(ui, star_icon(dropped.is_none()), bookmark_label(dropped.is_none()), "").clicked() {
            actions.push(toggle());
        }
        theme::menu_line(ui);
        path_entries(ui, &file, actions);
    });
}

/// "Open folder" and "Copy path" of a media.
fn path_entries(ui: &mut egui::Ui, path: &std::path::Path, actions: &mut Vec<TreeAction>) {
    if theme::item(ui, "folder-open", crate::i18n::tr("Ouvrir le dossier"), "").clicked() {
        actions.push(TreeAction::OpenFolder(path.to_path_buf()));
    }
    if theme::item(ui, "copy", crate::i18n::tr("Copier le chemin"), "").clicked() {
        // folder path, without the file name for a single media
        ui.ctx().copy_text(shown_path(folder_of(path)));
    }
}

/// Where a bookmarked media opens.
pub(super) enum MediaSlot {
    A,
    B,
    /// in A, B kept
    KeepB,
}

pub(super) enum TreeAction {
    OpenMedia(std::path::PathBuf, MediaSlot),
    /// bookmarks the media dropped in A (0) or B (1)
    KeepDropped(usize),
    /// removes the bookmark of a media outside the tree
    RemoveMedia(String),
    ToggleShot(String),
    ToggleDept(String, String),
    ToggleGroup(String, String, String),
    ToggleIgnored(String, String),
    Select(Selection),
    LoadA(String, String),
    /// Shift + double-click: replaces A and keeps B
    LoadAKeepB(String, String),
    LoadB(String, String),
    OpenFolder(std::path::PathBuf),
    Validate(String, String, bool),
    /// adds or removes a bookmark
    Bookmark(Bookmark),
    /// shows a bookmark in the tree
    OpenBookmark(Bookmark),
    DragOut(String, String, Rect),
    /// something to do in the edit (Assemble)
    Edit(assemble::Do),
}

pub(super) const STAR_C: Color32 = theme::AMBER;

pub(super) fn arrow(p: &egui::Painter, c: Pos2, open: bool, col: Color32) {
    let kind = if open { "caret-down" } else { "caret-right" };
    icons::draw(p, Rect::from_center_size(c, vec2(10.0, 10.0)), kind, col);
}

/// Mark of what is in the edit.
fn in_edit(p: &egui::Painter, x: f32, y: f32) {
    icons::draw(p, Rect::from_center_size(pos2(x + 7.0, y), vec2(14.0, 14.0)), "film-strip", theme::TX2);
}

/// Entries for a shot already in the edit.
fn edit_entries(ui: &mut egui::Ui, id: u64, actions: &mut Vec<TreeAction>) {
    use assemble::Do;
    let tr = crate::i18n::tr;
    if theme::item(ui, "", tr("Aller au shot dans la timeline"), "").clicked() {
        actions.push(TreeAction::Edit(Do::GoTo(id)));
    }
    if theme::item(ui, "sliders-horizontal", tr("Réglages du shot…"), "").clicked() {
        actions.push(TreeAction::Edit(Do::Settings(id)));
    }
    if theme::item(ui, "trash", tr("Retirer du montage"), "").clicked() {
        actions.push(TreeAction::Edit(Do::Remove(id)));
    }
    theme::menu_line(ui);
}

pub(super) fn tree_row(app: &App, ui: &mut egui::Ui, row: &Row, h: f32, actions: &mut Vec<TreeAction>) {
    let drags = matches!(row, Row::Version(..)) || (app.asm.on && matches!(row, Row::Shot(_)));
    let sense = if drags { Sense::click_and_drag() } else { Sense::click() };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), sense);
    let p = ui.painter_at(rect);
    let txt = theme::TX;
    let font = FontId::proportional(13.0);
    let y = rect.center().y;
    match row {
        Row::Info(t, c) => {
            p.text(
                pos2(rect.left() + 9.0, y),
                Align2::LEFT_CENTER,
                t.lines().next().unwrap_or(""),
                FontId::proportional(12.0),
                *c,
            );
            if t.contains('\n') {
                resp.tip(t);
            }
        }
        Row::Shot(name) => {
            let open = app.browser.expanded.contains(name);
            let picked = app.asm.on && app.asm.picked.contains(name);
            if picked || matches!(&app.browser.selected, Some(Selection::Shot(s)) if s == name) {
                p.rect_filled(rect, 4.0, theme::SEL);
            } else if resp.hovered() {
                p.rect_filled(rect, 4.0, ROW_HOVER);
            }
            arrow(&p, pos2(rect.left() + 9.0, y), open, theme::TX2);
            let r = p.text(pos2(rect.left() + 21.0, y), Align2::LEFT_CENTER, name, bold(13.0), txt);
            let on = app.is_bookmarked(name, "", None);
            let mark = || app.bookmark_for(name, "", None);
            let mut x = r.right() + 6.0;
            let placed = app.shot(name).filter(|_| app.asm.on).and_then(|s| app.asm_find_shot(s));
            if placed.is_some() {
                in_edit(&p, x, y);
                x += 20.0;
            }
            star(ui, &resp, x, on, mark, actions);
            let right = if app.browser.scanning_shots.contains(name) {
                crate::i18n::tr("scan…").to_string()
            } else {
                media_count(app, name)
            };
            p.text(pos2(rect.right() - 6.0, y), Align2::RIGHT_CENTER, right, FontId::proportional(11.5), UNK_C);
            let mods = ui.input(|i| i.modifiers);
            if app.asm.on && resp.drag_started() {
                actions.push(TreeAction::Edit(assemble::Do::Drag(name.clone())));
            }
            if app.asm.on && resp.clicked() && (mods.command || mods.shift) {
                actions.push(TreeAction::Edit(assemble::Do::Pick(name.clone(), mods.shift)));
            } else if resp.clicked() {
                actions.push(TreeAction::ToggleShot(name.clone()));
                actions.push(TreeAction::Select(Selection::Shot(name.clone())));
            }
            resp.context_menu(|ui| {
                theme::menu(ui, 230.0);
                if app.asm.on {
                    if let Some(id) = placed {
                        edit_entries(ui, id, actions);
                    }
                    if let Some(place) = assemble::insert_entries(app, ui, placed.is_some()) {
                        let l = if picked { app.asm.picked.iter().cloned().collect() } else { vec![name.clone()] };
                        actions.push(TreeAction::Edit(assemble::Do::Shots(l, place)));
                    }
                    theme::menu_line(ui);
                }
                if theme::item(ui, star_icon(on), bookmark_label(on), "").clicked() {
                    actions.push(TreeAction::Bookmark(mark()));
                }
            });
        }
        Row::Dept(s, d, n) => {
            let open = !app.browser.collapsed_depts.contains(&(s.clone(), d.clone()));
            if resp.hovered() {
                p.rect_filled(rect, 4.0, ROW_HOVER);
            }
            arrow(&p, pos2(rect.left() + 23.0, y), open, theme::TX2);
            let at = pos2(rect.left() + 35.0, y);
            let r = p.text(at, Align2::LEFT_CENTER, d, font.clone(), theme::TX2);
            let on = app.is_bookmarked(s, d, None);
            let mark = || app.bookmark_for(s, d, None);
            star(ui, &resp, r.right() + 6.0, on, mark, actions);
            p.text(pos2(rect.right() - 6.0, y), Align2::RIGHT_CENTER, n.to_string(), FontId::proportional(11.5), UNK_C);
            if resp.clicked() {
                actions.push(TreeAction::ToggleDept(s.clone(), d.clone()));
            }
            resp.context_menu(|ui| {
                theme::menu(ui, 230.0);
                if theme::item(ui, star_icon(on), bookmark_label(on), "").clicked() {
                    actions.push(TreeAction::Bookmark(mark()));
                }
            });
        }
        Row::Group(s, d, g, n) => {
            let open = !app.browser.collapsed_groups.contains(&(s.clone(), d.clone(), g.clone()));
            arrow(&p, pos2(rect.left() + 39.0, y), open, theme::TX2);
            p.text(pos2(rect.left() + 51.0, y), Align2::LEFT_CENTER, g, font.clone(), theme::TX2);
            p.text(pos2(rect.right() - 6.0, y), Align2::RIGHT_CENTER, n.to_string(), FontId::proportional(11.5), UNK_C);
            if resp.clicked() {
                actions.push(TreeAction::ToggleGroup(s.clone(), d.clone(), g.clone()));
            }
        }
        Row::Folder(f) => {
            let k = (f.shot.clone(), String::new(), f.path.clone());
            let open = !app.browser.collapsed_groups.contains(&k);
            if matches!(&app.browser.selected, Some(Selection::Folder(s, g)) if *s == f.shot && (*g == f.path || scanner::in_folder(&f.path, g)))
            {
                p.rect_filled(rect, 4.0, theme::SEL);
            } else if resp.hovered() {
                p.rect_filled(rect, 4.0, ROW_HOVER);
            }
            let x = rect.left() + 23.0 + f.indent;
            arrow(&p, pos2(x, y), open, theme::TX2);
            let at = pos2(x + 12.0, y);
            let r = p.text(at, Align2::LEFT_CENTER, &f.label, font.clone(), theme::TX2);
            let mark = || app.bookmark_folder(&f.shot, &f.path);
            let on = app.bookmarks().contains(&mark());
            star(ui, &resp, r.right() + 6.0, on, mark, actions);
            if resp.clicked() {
                actions.push(TreeAction::ToggleGroup(k.0, k.1, k.2));
            }
            resp.context_menu(|ui| {
                theme::menu(ui, 230.0);
                if theme::item(ui, star_icon(on), bookmark_label(on), "").clicked() {
                    actions.push(TreeAction::Bookmark(mark()));
                }
                theme::menu_line(ui);
                let Some(dir) = app.shot(&f.shot).map(|s| s.path.join(&f.path)) else { return };
                if theme::item(ui, "folder-open", crate::i18n::tr("Ouvrir le dossier"), "").clicked() {
                    actions.push(TreeAction::OpenFolder(dir.clone()));
                }
                if theme::item(ui, "copy", crate::i18n::tr("Copier le chemin"), "").clicked() {
                    ui.ctx().copy_text(shown_path(&dir));
                }
            });
        }
        Row::Ignored(s, d, n) => {
            // free sub-folder: only what is below the levels read
            let deep = d.is_empty();
            let open = app.browser.expanded_ignored.contains(&(s.clone(), d.clone()));
            arrow(&p, pos2(rect.left() + 39.0, y), open, UNK_C);
            p.text(
                pos2(rect.left() + 51.0, y),
                Align2::LEFT_CENTER,
                if deep {
                    crate::tf!("trop profond ({n})", "too deep ({n})")
                } else {
                    crate::tf!("hors nomenclature ({n})", "off-naming ({n})")
                },
                font.clone(),
                Color32::from_gray(0x78),
            );
            p.text(
                pos2(rect.right() - 6.0, y),
                Align2::RIGHT_CENTER,
                crate::i18n::tr("ignoré"),
                FontId::proportional(11.5),
                Color32::from_gray(0x78),
            );
            let resp = resp.tip(if deep {
                crate::i18n::tr("Dossiers non lus : augmentez « Niveaux lus » dans Réglages > Projets")
            } else {
                crate::i18n::tr("Dossiers ignorés (ne respectent pas <shot>-<dept>-<branche>_v###)")
            });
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
                Color32::from_gray(0x78),
            );
        }
        Row::Version(s, k, indent) => {
            let Some(v) = app.version(s, k) else { return };
            let sel = matches!(&app.browser.selected, Some(Selection::Version(s2, k2)) if s2 == s && k2 == k);
            let in_a = app.a.as_ref().map(|a| a.version.key() == *k).unwrap_or(false);
            let in_b = app.b.as_ref().map(|b| b.version.key() == *k).unwrap_or(false);
            if sel {
                p.rect_filled(rect, 4.0, theme::SEL);
            } else if resp.hovered() {
                p.rect_filled(rect, 4.0, ROW_HOVER);
            }
            let x = rect.left() + indent;
            let warn = v.status() == Status::Warn;
            if warn {
                let r = Rect::from_center_size(pos2(x, y), vec2(13.0, 13.0));
                icons::draw(&p, r, "warning-fill", WARN_C);
            } else {
                p.circle_filled(pos2(x, y), 3.5, status_color(v.status()));
            }
            let short = if v.in_free_tree() {
                v.stem().to_string()
            } else if v.group.is_empty() {
                v.short()
            } else {
                v.short().split_once('/').map(|x| x.1.to_string()).unwrap_or(v.short())
            };
            let galley = p.layout_no_wrap(short, font.clone(), if warn { WARN_C } else { txt });
            let name_w = galley.size().x;
            p.galley(pos2(x + 14.0, y - galley.size().y / 2.0), galley, txt);
            let mut tag_x = x + 20.0 + name_w;
            if app.asm.on && app.asm_find_version(k).is_some() {
                in_edit(&p, tag_x, y);
                tag_x += 20.0;
            }
            for (which, on) in [in_a, in_b].into_iter().enumerate() {
                if on && !app.asm.on {
                    theme::paint_tag(&p, Rect::from_center_size(pos2(tag_x + 7.0, y), vec2(14.0, 14.0)), which);
                    tag_x += 19.0;
                }
            }
            let on = app.is_bookmarked(s, &v.dept, Some(v));
            let mark = || app.bookmark_for(s, &v.dept, Some(v));
            tag_x = star(ui, &resp, tag_x, on, mark, actions);
            let right_x = rect.right() - 6.0;
            let avail = right_x - tag_x - 8.0;
            if avail > 30.0 {
                let mut job = version_summary(app, v);
                job.wrap = egui::text::TextWrapping::truncate_at_width(avail);
                let g = p.layout_job(job);
                p.galley(pos2(right_x - g.size().x, y - g.size().y / 2.0), g, theme::TX3);
            }
            if resp.drag_started() && app.dragout.current.is_none() {
                actions.push(TreeAction::DragOut(s.clone(), k.clone(), rect));
            }
            let resp = if app.dragout.current.is_some() { resp } else { resp.tip(version_tooltip(app, v)) };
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
            let validated = v.validated;
            resp.context_menu(|ui| {
                theme::menu(ui, 230.0);
                if validated {
                    if theme::item(ui, "", crate::i18n::tr("Annuler la validation (réafficher l'avertissement)"), "")
                        .clicked()
                    {
                        actions.push(TreeAction::Validate(s.clone(), k.clone(), false));
                    }
                    theme::menu_line(ui);
                } else if warn {
                    if theme::item(ui, "check-bold", crate::i18n::tr("Valider (ignorer l'avertissement)"), "").clicked()
                    {
                        actions.push(TreeAction::Validate(s.clone(), k.clone(), true));
                    }
                    theme::menu_line(ui);
                }
                if app.asm.on {
                    let edit = |d| TreeAction::Edit(d);
                    let t = crate::i18n::tr("Utiliser cette version dans le montage");
                    if theme::item(ui, "", t, "").clicked() {
                        actions.push(edit(assemble::Do::Use(s.clone(), k.clone())));
                    }
                    if let Some(place) = assemble::insert_entries(app, ui, false) {
                        actions.push(edit(assemble::Do::Version(s.clone(), k.clone(), place)));
                    }
                    theme::menu_line(ui);
                    for (b, t) in [(false, "Ouvrir dans Compare, en A"), (true, "Ouvrir dans Compare, en B")] {
                        if theme::item(ui, "", crate::i18n::tr(t), "").clicked() {
                            actions.push(edit(assemble::Do::Compare(s.clone(), k.clone(), b)));
                        }
                    }
                } else if theme::item(ui, "", crate::i18n::tr("Lire en A"), "").clicked() {
                    actions.push(TreeAction::LoadA(s.clone(), k.clone()));
                }
                if !app.asm.on && item_if(ui, has_a, crate::i18n::tr("Lire en B (Ctrl+double-clic)")) {
                    actions.push(TreeAction::LoadB(s.clone(), k.clone()));
                }
                if !app.asm.on && item_if(ui, has_b, crate::i18n::tr("Remplacer A, garder B (Maj+double-clic)")) {
                    actions.push(TreeAction::LoadAKeepB(s.clone(), k.clone()));
                }
                theme::menu_line(ui);
                if theme::item(ui, star_icon(on), bookmark_label(on), "").clicked() {
                    actions.push(TreeAction::Bookmark(mark()));
                }
                theme::menu_line(ui);
                path_entries(ui, &path, actions);
            });
        }
    }
}

/// "3 media", at the end of the row of a date (once read).
fn media_count(app: &App, name: &str) -> String {
    let Some(s) = app.shot(name).filter(|s| s.scanned && s.error.is_empty()) else { return String::new() };
    match s.departments.as_slice() {
        [d] if d.name.is_empty() => match d.versions.len() {
            0 => crate::i18n::tr("vide").into(),
            1 => crate::i18n::tr("1 média").into(),
            n => crate::tf!("{n} médias", "{n} media"),
        },
        _ => String::new(),
    }
}

/// Folder of a version: itself, or the one holding its files (single media, sequence of a free tree).
pub(super) fn folder_of(p: &std::path::Path) -> &std::path::Path {
    if p.is_dir() {
        p
    } else {
        p.parent().unwrap_or(p)
    }
}

/// Path as Explorer writes it (the tree's sub-folders are joined with "/").
pub(super) fn shown_path(p: &std::path::Path) -> String {
    p.components().collect::<std::path::PathBuf>().to_string_lossy().to_string()
}

/// End of a version's row: warnings, then its formats and its range.
pub(super) fn version_summary(app: &App, v: &Version) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob { break_on_newline: false, ..Default::default() };
    let mut add = |t: &str, col: Color32| {
        let lead = if job.text.is_empty() { 0.0 } else { 9.0 };
        job.append(t, lead, egui::TextFormat::simple(FontId::proportional(11.5), col));
    };
    if !v.scanned {
        add("…", UNK_C);
        return job;
    }
    if !v.error.is_empty() {
        add(crate::i18n::tr("erreur lecture"), ERR_C);
        return job;
    }
    let Some(seq) = v.best_sequence("EXR") else {
        add(crate::i18n::tr("vide"), ERR_C);
        return job;
    };
    if seq.kind == SeqKind::Movie {
        add(&seq.ext_upper(), UNK_C);
        return job;
    }
    if v.in_free_tree() && seq.frames.len() == 1 && !seq.has_bad() {
        add(&seq.ext_upper(), UNK_C);
        return job;
    }
    let bad = seq.bad_frames().len();
    let others: usize = v
        .sequences
        .iter()
        .filter(|s| s.kind == SeqKind::Images && !Arc::ptr_eq(s, &seq))
        .map(|s| s.bad_frames().len())
        .sum();
    let col = if v.status() == Status::Error { ERR_C } else { WARN_C };
    let mut warned = true;
    if v.validated && (bad > 0 || others > 0 || !v.range_warning.is_empty()) {
        add("✓", OK_C);
    } else if bad > 0 || others > 0 {
        if bad > 0 {
            let pl = if bad > 1 { "s" } else { "" };
            add(&crate::tf!("{bad} manquante{pl}", "{bad} missing"), col);
        }
        if others > 0 {
            add(&crate::tf!("+{others} autres séq.", "+{others} other seq."), col);
        }
    } else if let Some((p, r)) = (!v.range_warning.is_empty())
        .then(|| app.prev_version(v))
        .flatten()
        .and_then(|p| p.image_range().map(|r| (p, r)))
    {
        add(&crate::tf!("plage ≠ {} ({}-{})", "range ≠ {} ({}-{})", p.short(), r.0, r.1), col);
    } else {
        warned = false;
    }
    // the format, how many others the version holds (all named in the tooltip); left out beside a warning
    if !warned {
        let n = v.sequences.len() - 1;
        let more = if n > 0 { format!(" +{n}") } else { String::new() };
        add(&format!("{}{more}", seq.ext_upper()), UNK_C);
    }
    add(&format!("{}-{}", seq.first(), seq.last()), UNK_C);
    job
}

pub(super) fn version_tooltip(app: &App, v: &Version) -> String {
    let mut t = vec![v.name.clone()];
    if v.nonstandard {
        t.push(crate::i18n::tr("Nomenclature tolérée : « -v### » au lieu de « _v### »").into());
    } else if v.loose && !v.in_free_tree() {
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

pub(super) fn apply_tree_action(app: &mut App, a: TreeAction) {
    match a {
        TreeAction::DragOut(s, k, rect) => {
            if let Some(v) = app.version(&s, &k).cloned() {
                if !v.sequences.is_empty() {
                    let best = v.best_sequence("EXR");
                    let sel = best.and_then(|b| v.sequences.iter().position(|x| Arc::ptr_eq(x, &b))).unwrap_or(0);
                    app.dragout.current =
                        Some(crate::app::DragOut { items: v.sequences.clone(), version: v, sel, origin: rect });
                }
            }
        }
        TreeAction::ToggleShot(n) => {
            if app.browser.expanded.contains(&n) {
                app.browser.expanded.remove(&n);
            } else {
                app.expand_shot(&n);
            }
        }
        TreeAction::ToggleDept(s, d) => {
            let k = (s, d);
            if !app.browser.collapsed_depts.remove(&k) {
                app.browser.collapsed_depts.insert(k);
            }
        }
        TreeAction::ToggleGroup(s, d, g) => {
            let k = (s, d, g);
            if !app.browser.collapsed_groups.remove(&k) {
                app.browser.collapsed_groups.insert(k);
            }
        }
        TreeAction::ToggleIgnored(s, d) => {
            let k = (s, d);
            if !app.browser.expanded_ignored.remove(&k) {
                app.browser.expanded_ignored.insert(k);
            }
        }
        TreeAction::Select(s) => {
            app.browser.selected = Some(s);
            app.asm.picked.clear();
        }
        TreeAction::LoadA(s, k) => {
            app.browser.selected = Some(Selection::Version(s.clone(), k.clone()));
            if let Some(v) = app.version(&s, &k).cloned() {
                app.defer(crate::app::Deferred::LoadA(v, None, true));
            }
        }
        TreeAction::LoadAKeepB(s, k) => {
            app.browser.selected = Some(Selection::Version(s.clone(), k.clone()));
            if let Some(v) = app.version(&s, &k).cloned() {
                app.defer(crate::app::Deferred::LoadA(v, None, false));
            }
        }
        TreeAction::LoadB(s, k) => {
            if let Some(v) = app.version(&s, &k).cloned() {
                app.defer(crate::app::Deferred::LoadB(v));
            }
        }
        TreeAction::OpenMedia(p, slot) => app.defer(match slot {
            MediaSlot::A => crate::app::Deferred::OpenDropped(vec![p]),
            MediaSlot::B => crate::app::Deferred::OpenDroppedB(p),
            MediaSlot::KeepB => crate::app::Deferred::OpenDroppedA(p),
        }),
        TreeAction::KeepDropped(which) => app.toggle_slot_bookmark(which),
        TreeAction::RemoveMedia(p) => app.remove_media(&p),
        TreeAction::OpenFolder(p) => open_folder(&p),
        TreeAction::Validate(s, k, on) => app.set_validated(&s, &k, on),
        TreeAction::Bookmark(b) => app.toggle_bookmark(b),
        TreeAction::OpenBookmark(b) => app.open_bookmark(&b),
        TreeAction::Edit(d) => assemble::apply(app, d),
    }
}

pub fn open_folder(p: &std::path::Path) {
    // a file (single media): open its folder in Explorer with the file selected,
    // never the media itself in the default application
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // a sequence of a free tree isn't a path on the disk: its folder
        let p = if p.exists() { p } else { folder_of(p) };
        // Explorer opens another folder when it gets a "/"
        let p = &p.components().collect::<std::path::PathBuf>();
        if p.is_file() {
            let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
        } else {
            let _ = std::process::Command::new("explorer").arg(p).spawn();
        }
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(folder_of(p)).spawn();
    }
}

pub(super) fn details(app: &mut App, ui: &mut egui::Ui, shot: &str, key: &str) {
    let Some(v) = app.version(shot, key).cloned() else { return };
    theme::title(ui, &v.name);
    ui.label(RichText::new(shown_path(&v.path)).size(11.0).color(theme::TX3));
    if v.nonstandard {
        ui.colored_label(WARN_C, crate::i18n::tr("Séparateur « -v » au lieu de « _v » (toléré)."));
    }
    if !v.scanned {
        ui.label(crate::i18n::tr("scan en cours…"));
    }
    let plate_dept = pipeline::of(&v.path).plate_dept();
    let prange = app
        .shot_of(&v)
        .and_then(|s| s.plate(Some(&v)))
        .filter(|p| p.scanned)
        .and_then(|p| p.best_sequence("EXR"))
        .filter(|s| s.kind == SeqKind::Images)
        .map(|s| (s.first(), s.last()));
    for s in &v.sequences {
        ui.add_space(4.0);
        ui.add_space(3.0);
        ui.label(s.label());
        ui.label(RichText::new(s.summary()).size(12.0).color(if s.has_bad() { WARN_C } else { theme::TX3 }));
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
            if v.dept != plate_dept && (s.first(), s.last()) != pr {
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
        if s.directory != v.path && !v.in_free_tree() {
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
            if v.validated { theme::TX3 } else { WARN_C },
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
    let (n, has_note) = app.store.peek(&v.path);
    if n > 0 || has_note {
        ui.add_space(4.0);
        ui.label(crate::tf!("Review : {} note(s)", "Review: {} note(s)", n));
    }
}
