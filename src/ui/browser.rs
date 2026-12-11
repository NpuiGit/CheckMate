//! Browser: shot / department / version tree, filters, version details.

use super::*;

// ====================================================================== browser
pub(super) enum Row {
    Shot(String),
    Info(String, Color32),
    Dept(String, String, usize),
    Group(String, String, String, usize),
    Version(String, String, f32),
    Ignored(String, String, usize),
    IgnoredItem(String),
}

/// One row laid out right to left, `h` high. `ui.with_layout(right_to_left)` alone takes the whole height left
/// in a vertical panel: the row ends up centered in the panel and pushes the tree out of it.
fn rtl_row(ui: &mut egui::Ui, h: f32, add: impl FnOnce(&mut egui::Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(vec2(w, h), egui::Layout::right_to_left(egui::Align::Center), add);
}

pub(super) fn browser(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(4.0);
    // buttons laid out first, from the right: the text field takes exactly the width left, whatever the font,
    // spacing or scale (a guessed width made the panel grow by itself at each frame when the buttons were wider)
    let row_h = ui.spacing().interact_size.y;
    rtl_row(ui, row_h, |ui| {
        if ui.button("⟳").on_hover_text(crate::i18n::tr("Rescanner")).clicked() {
            app.scan_root();
        }
        if ui.button("…").on_hover_text(crate::i18n::tr("Choisir le dossier projet")).clicked() {
            pick_root(app);
        }
        let r = ui.add(
            egui::TextEdit::singleline(&mut app.browser.root_text)
                .desired_width(ui.available_width())
                .hint_text(r"\\serveur\projets\mon_projet"),
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            app.scan_root();
        }
    });
    // same height as the A / B buttons
    let h: f32 = ui.data(|d| d.get_temp(egui::Id::unique("hdrH"))).unwrap_or(SLOT_H + 7.0);
    rtl_row(ui, h, |ui| {
        dept_filter_button(app, ui);
        let w = ui.available_width();
        ui.add(
            egui::TextEdit::singleline(&mut app.browser.filter_text)
                .desired_width(w)
                .min_size(vec2(w, h))
                .align(egui::Align2::LEFT_CENTER)
                .hint_text(crate::i18n::tr("Filtrer les shots… (ex. 20 → 0020, 0120)")),
        );
    });
    ui.add_space(2.0);
    let rows = build_rows(app);
    let details_h = if matches!(app.browser.selected, Some(Selection::Version(..))) { 170.0 } else { 0.0 };
    let tree_h = (ui.available_height() - details_h).max(80.0);
    let row_h = 20.0;
    let sel_idx = if app.browser.scroll_to_selected {
        rows.iter().position(|r| matches!((r, &app.browser.selected), (Row::Version(s, k, _), Some(Selection::Version(s2, k2))) if s == s2 && k == k2))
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
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("details")
            .auto_shrink([false, false])
            .show(ui, |ui| details(app, ui, &s, &k));
    }
}

pub(super) fn dept_filter_button(app: &mut App, ui: &mut egui::Ui) {
    let h: f32 = ui.data(|d| d.get_temp(egui::Id::unique("hdrH"))).unwrap_or(SLOT_H + 7.0);
    let r = icons::button(
        ui,
        "funnel",
        vec2(h + 4.0, h),
        app.browser.filter_active,
        crate::i18n::tr("Filtre par département.\nClic : activer / éteindre ; clic droit : choisir les départements."),
    );
    if r.clicked() {
        app.browser.filter_active = !app.browser.filter_active;
        app.settings.set("filter/active", app.browser.filter_active);
    }
    menu_mark(ui, r.rect);
    // the menu stays open while ticking several departments (close: click outside)
    egui::Popup::context_menu(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        ui.label(RichText::new(crate::i18n::tr("Départements affichés")).strong());
        ui.separator();
        for d in pipeline::current().dept_names() {
            let mut on = app.browser.dept_filter.contains(&d);
            if ui.checkbox(&mut on, &d).changed() {
                if on {
                    app.browser.dept_filter.insert(d.clone());
                } else {
                    app.browser.dept_filter.remove(&d);
                }
                app.browser.filter_active = true;
                save_filter(app);
            }
        }
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::tr("Tout")).clicked() {
                app.browser.dept_filter = pipeline::current().dept_names().into_iter().collect();
                save_filter(app);
            }
            if ui.button(crate::i18n::tr("Aucun")).clicked() {
                app.browser.dept_filter.clear();
                app.browser.filter_active = true;
                save_filter(app);
            }
        });
    });
}

pub fn save_filter(app: &mut App) {
    let names = pipeline::current().dept_names();
    let v = if names.iter().all(|d| app.browser.dept_filter.contains(d)) {
        "__all__".to_string()
    } else {
        names.iter().filter(|d| app.browser.dept_filter.contains(*d)).cloned().collect::<Vec<_>>().join(",")
    };
    app.settings.set("filter/depts", v);
    app.settings.set("filter/known", names.join(","));
    app.settings.set("filter/active", app.browser.filter_active);
    app.settings.save();
}

pub(super) fn build_rows(app: &App) -> Vec<Row> {
    let mut rows = vec![];
    if app.browser.shots.is_empty() {
        let msg = if app.browser.shots_msg.is_empty() {
            crate::i18n::tr("Choisissez le dossier projet (Fichier > Ouvrir un projet).")
        } else {
            &app.browser.shots_msg
        };
        rows.push(Row::Info(msg.to_string(), UNK_C));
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
            rows.push(Row::Info(
                crate::i18n::tr("    (aucun département du profil pipeline trouvé dans ce shot)").into(),
                UNK_C,
            ));
        }
        for dn in pipeline::current().dept_names().iter() {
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
                    rows.push(Row::Version(s.name.clone(), v.key(), 48.0));
                } else {
                    rows.push(Row::Version(s.name.clone(), v.key(), 32.0));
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

pub(super) enum TreeAction {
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
    DragOut(String, String, Rect),
}

pub(super) fn arrow(p: &egui::Painter, c: Pos2, open: bool, col: Color32) {
    let pts = if open {
        vec![c + vec2(-4.0, -2.0), c + vec2(4.0, -2.0), c + vec2(0.0, 3.0)]
    } else {
        vec![c + vec2(-2.0, -4.0), c + vec2(3.0, 0.0), c + vec2(-2.0, 4.0)]
    };
    p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
}

pub(super) fn tree_row(app: &App, ui: &mut egui::Ui, row: &Row, h: f32, actions: &mut Vec<TreeAction>) {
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
            let open = app.browser.expanded.contains(name);
            if matches!(&app.browser.selected, Some(Selection::Shot(s)) if s == name) {
                p.rect_filled(rect, 3.0, Color32::from_rgb(40, 60, 90));
            } else if resp.hovered() {
                p.rect_filled(rect, 3.0, Color32::from_rgb(38, 39, 45));
            }
            arrow(&p, pos2(rect.left() + 8.0, y), open, txt);
            p.text(pos2(rect.left() + 18.0, y), Align2::LEFT_CENTER, name, bold(13.0), txt);
            if app.browser.scanning_shots.contains(name) {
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
            let open = !app.browser.collapsed_depts.contains(&(s.clone(), d.clone()));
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
            let open = !app.browser.collapsed_groups.contains(&(s.clone(), d.clone(), g.clone()));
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
            let open = app.browser.expanded_ignored.contains(&(s.clone(), d.clone()));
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
            let sel = matches!(&app.browser.selected, Some(Selection::Version(s2, k2)) if s2 == s && k2 == k);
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
            if resp.drag_started() && app.dragout.current.is_none() {
                actions.push(TreeAction::DragOut(s.clone(), k.clone(), rect));
            }
            let resp = if app.dragout.current.is_some() { resp } else { resp.on_hover_text(version_tooltip(app, v)) };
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
                    // folder path, without the file name for a single media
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

pub(super) fn version_summary(app: &App, v: &Version) -> (String, Color32) {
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

pub(super) fn version_tooltip(app: &App, v: &Version) -> String {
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
        TreeAction::Select(s) => app.browser.selected = Some(s),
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
        TreeAction::OpenFolder(p) => open_folder(&p),
        TreeAction::Validate(s, k, on) => app.set_validated(&s, &k, on),
    }
}

pub fn open_folder(p: &std::path::Path) {
    // a file (single media): open its folder in Explorer with the file selected,
    // never the media itself in the default application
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

pub(super) fn details(app: &mut App, ui: &mut egui::Ui, shot: &str, key: &str) {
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
    let (n, has_note) = app.store.peek(&v.path);
    if n > 0 || has_note {
        ui.add_space(4.0);
        ui.label(crate::tf!("Review : {} note(s)", "Review: {} note(s)", n));
    }
}
