//! Right-hand toolbar (annotation, color picker, info…) and its menus.

use super::theme::Tip as _;
use super::*;

// ====================================================================== annotation bar
/// Long press (0.4 s) or right-click on a button: opens its menu.
/// Returns (normal click to handle, menu open).
pub(super) fn hold_menu(ui: &egui::Ui, resp: &egui::Response, id: &str) -> (bool, bool) {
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

/// Menu next to a right-hand toolbar button (icon + label). Returns the chosen item.
pub(super) fn popup_menu(ui: &egui::Ui, id: &str, btn: Rect, items: &[(&str, &str)], cur: usize) -> Option<usize> {
    let k_open = egui::Id::unique((id, "open"));
    let mut pick = None;
    let resp = egui::Area::new(egui::Id::unique((id, "area")))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(pos2(btn.left() - 6.0, btn.top()))
        .constrain(true)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                theme::menu(ui, 120.0);
                for (i, (icon, label)) in items.iter().enumerate() {
                    if theme::item_on(ui, icon, label, "", i == cur).clicked() {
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

/// Separator line between two groups of a block.
pub(super) fn bar_sep(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(20.0, 13.0), Sense::hover());
    ui.painter().rect_filled(Rect::from_center_size(r.center(), vec2(20.0, 1.0)), 0.0, theme::ROW_LINE);
}

/// Width of a block of tools, gap between the two blocks.
const BLOCK_W: f32 = 42.0;
/// Heights of the two blocks for buttons of side `s`: annotation tools, then analysis and output.
fn block_heights(s: f32) -> [f32; 2] {
    [70.0 + 8.0 * s, 34.0 + 9.0 * s]
}

/// Height of the block above them: full screen and channels, one above the other, or one per column.
fn top_height(s: f32, side: bool) -> f32 {
    12.0 + if side { s } else { 2.0 * s + 1.0 }
}

/// Tools column for an area `h` high: the blocks one above the other, or side by side when they don't fit; the
/// buttons shrink on very low windows. Returns (column width, blocks side by side, button side).
pub(super) fn tools_layout(h: f32) -> (f32, bool, f32) {
    const SIDE: f32 = 34.0;
    let [a, b] = block_heights(SIDE);
    if top_height(SIDE, false) + a + b + 2.0 * theme::GAP <= h {
        return (BLOCK_W, false, SIDE);
    }
    // room left by the top block, itself 12 points and a button high
    let h = h - 12.0 - theme::GAP;
    let s = ((h - 70.0) / 9.0).min((h - 34.0) / 10.0).floor().clamp(22.0, SIDE);
    (2.0 * BLOCK_W + theme::GAP, true, s)
}

/// Tools right of the viewer, in `area` (sized by [`tools_layout`]).
pub(super) fn tools(app: &mut App, ui: &mut egui::Ui, area: Rect) {
    let (_, side, s) = tools_layout(area.height());
    let col = |x: f32, y0: f32, y1: f32| Rect::from_min_max(pos2(x, y0), pos2(x + BLOCK_W, y1));
    let (x, y) = (area.left(), area.top());
    let x2 = if side { x + BLOCK_W + theme::GAP } else { x };
    let y1 = y + top_height(s, side);
    let y2 = y1 + theme::GAP;
    // the last block of each column goes down to the playback bar
    let ya = if side { area.bottom() } else { y2 + block_heights(s)[0] };
    let yb = if side { y2 } else { ya + theme::GAP };
    let (s, loaded) = (vec2(s, s), app.a.is_some());
    tool_block(ui, "top", col(x, y, y1), |ui| {
        full_button(app, ui, s);
        if !side {
            channels_button(app, ui, s);
        }
    });
    if side {
        tool_block(ui, "top2", col(x2, y, y1), |ui| channels_button(app, ui, s));
    }
    tool_block(ui, "annot", col(x, y2, ya), |ui| annot_tools(app, ui, s, loaded));
    tool_block(ui, "analysis", col(x2, yb, area.bottom()), |ui| analysis_tools(app, ui, s, loaded));
}

fn tool_block(ui: &mut egui::Ui, id: &str, r: Rect, add: impl FnOnce(&mut egui::Ui)) {
    ui.painter().rect_filled(r, theme::PANEL_R, theme::PANEL);
    let b = egui::UiBuilder::new()
        .id_salt(("tools", id))
        .max_rect(r.shrink2(vec2(0.0, 6.0)))
        .layout(egui::Layout::top_down(egui::Align::Center));
    ui.scope_builder(b, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
        add(ui);
    });
}

fn annot_tools(app: &mut App, ui: &mut egui::Ui, s: Vec2, loaded: bool) {
    let tip = app.hotkeys.tip(crate::i18n::tr("Naviguer"), &HK_LEAVE);
    if icons::button(ui, "hand", s, app.annot.tool.is_none(), &tip).clicked() {
        app.annot.tool = None;
    }
    if !loaded {
        ui.disable();
    }
    // tool button tip: label and shortcut, both from the tool's action
    let tool_tip = |t: &str| tool_hotkey(t).map(|a| app.hotkeys.tip(crate::i18n::tr(a.label), a)).unwrap_or_default();
    let free_tip = tool_tip("free");
    let erase_tip = tool_tip("erase");
    for (k, tip) in [("free", free_tip.as_str()), ("shape", ""), ("erase", erase_tip.as_str())] {
        if k == "shape" {
            // square / ellipse / arrow / text in a single button: long press (or right-click) to choose
            let sk = app.annot.shape_kind;
            let tips = ["rect", "ellipse", "arrow", "text"].map(|t| (t, tool_tip(t)));
            let items = tips.each_ref().map(|(t, tip)| (*t, tip.as_str()));
            let cur = items.iter().position(|it| it.0 == sk).unwrap_or(0);
            let all = items.map(|it| it.1).join(", ");
            let tip = crate::tf!(
                "{} — maintenir le clic (ou clic droit) pour choisir {}",
                "{} — hold the click (or right-click) to choose {}",
                items[cur].1,
                all
            );
            let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("shape_menu", "open")))).unwrap_or(false);
            let r = tool(sk, s).on(app.annot.tool == Some(sk)).menu(true).tip(if busy { "" } else { &tip }).show(ui);
            let (clicked, open) = hold_menu(ui, &r, "shape_menu");
            if clicked {
                app.annot.tool = Some(sk);
            }
            if open {
                if let Some(i) = popup_menu(ui, "shape_menu", r.rect, &items, cur) {
                    app.annot.shape_kind = items[i].0;
                    app.annot.tool = Some(items[i].0);
                    app.settings.set("view/shape", items[i].0);
                }
            }
            continue;
        }
        if icons::button(ui, k, s, app.annot.tool == Some(k), tip).clicked() {
            app.annot.tool = Some(k);
        }
    }
    color_palette_button(app, ui, vec2(s.x, s.y - 6.0));
    ui.scope(|ui| {
        // plain text until pointed at
        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        ui.visuals_mut().widgets.inactive.fg_stroke.color = theme::TX2;
        ui.spacing_mut().button_padding = Vec2::ZERO;
        ui.spacing_mut().interact_size = vec2(s.x, 22.0);
        let dv = egui::DragValue::new(&mut app.annot.pen_width).range(1.0..=30.0).speed(0.1).max_decimals(0);
        ui.add_sized(vec2(s.x, 22.0), dv.suffix(" px")).tip(crate::i18n::tr("Épaisseur du trait"));
    });
    bar_sep(ui);
    // the crossed-out eye tells they are hidden: nothing lit when they show, as usual
    let eye = if app.annot.show { "eye" } else { "eye-slash" };
    if icons::button(ui, eye, s, !app.annot.show, crate::i18n::tr("Afficher / masquer les annotations")).clicked() {
        app.annot.show = !app.annot.show;
    }
    let tip = app.hotkeys.tip(crate::i18n::tr(HK_UNDO.label), &HK_UNDO);
    if icons::button(ui, "undo", s, false, &tip).clicked() {
        app.undo_shape();
    }
    let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("trash_menu", "open")))).unwrap_or(false);
    let tip = crate::i18n::tr("Effacer les annotations de cette frame — maintenir le clic (ou clic droit) pour effacer toutes les annotations");
    let r = tool("trash", s).menu(true).tip(if busy { "" } else { tip }).show(ui);
    let (clicked, open) = hold_menu(ui, &r, "trash_menu");
    if clicked {
        app.clear_shapes();
    }
    if open {
        let items = [
            ("trash", crate::i18n::tr("Effacer cette frame")),
            ("trash_all", crate::i18n::tr("Effacer toutes les annotations")),
        ];
        if let Some(i) = popup_menu(ui, "trash_menu", r.rect, &items, usize::MAX) {
            if i == 0 {
                app.clear_shapes();
            } else {
                app.annot.confirm_clear_all = true;
            }
        }
    }
    if app.annot.confirm_clear_all {
        confirm_clear_all(app, ui.ctx(), r.rect);
    }
    // previous / next on one row
    let (row, _) = ui.allocate_exact_size(vec2(38.0, 19.0), Sense::hover());
    for (i, (d, icon, tip)) in [
        (-1i64, "prev", crate::i18n::tr("Frame annotée précédente ([)")),
        (1, "next", crate::i18n::tr("Frame annotée suivante (])")),
    ]
    .into_iter()
    .enumerate()
    {
        let half = Rect::from_min_size(row.min + vec2(i as f32 * 19.0, 0.0), vec2(19.0, 19.0));
        if ui.put(half, icons::Button::new(icon, half.size(), 13.0).tip(tip)).clicked() {
            app.jump_annot(d);
        }
    }
}

/// General infos or metadata; also without media (it says so).
fn info_button(app: &mut App, ui: &mut egui::Ui, s: Vec2) {
    let tip = if app.meta.kind == 0 {
        crate::i18n::tr(
            "Infos générales sur le ou les médias — maintenir le clic pour choisir Infos générales ou Métadonnées",
        )
    } else {
        crate::i18n::tr("Métadonnées du ou des médias — maintenir le clic pour choisir Infos générales ou Métadonnées")
    };
    let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("info_menu", "open")))).unwrap_or(false);
    let r = tool("info", s).on(app.meta.open).menu(true).tip(if busy { "" } else { tip }).show(ui);
    let (clicked, open) = hold_menu(ui, &r, "info_menu");
    if clicked {
        app.meta.open = !app.meta.open;
    }
    if open {
        let items = [("info", crate::i18n::tr("Infos générales")), ("meta", crate::i18n::tr("Métadonnées"))];
        if let Some(i) = popup_menu(ui, "info_menu", r.rect, &items, app.meta.kind as usize) {
            app.meta.kind = i as u8;
            app.meta.open = true;
            app.settings.set("view/info_kind", i as i64);
        }
    }
    if app.meta.open && !open {
        if app.meta.kind == 0 {
            info_overlay(app, ui.ctx(), r.rect);
        } else {
            meta_overlay(app, ui.ctx(), r.rect);
        }
    }
}

/// Correction, picker and scopes, zebras, crop mask, infos, Cryptomatte, timecode; then copy and export.
fn analysis_tools(app: &mut App, ui: &mut egui::Ui, s: Vec2, loaded: bool) {
    ui.add_enabled_ui(loaded, |ui| {
        color_tools::cc_button(app, ui, s);
        probe_button(app, ui, s);
        let tip = if app.view.zebra_style == 1 {
            crate::i18n::tr("Zébras : bandes animées là où l'image est écrêtée aux bornes de son colorspace d'entrée, blanches sur les hautes lumières, cyan sur les noirs — clic droit pour choisir zébras ou aplats de couleur")
        } else {
            crate::i18n::tr("Zébras : aplat fuchsia là où les hautes lumières sont écrêtées aux bornes du colorspace d'entrée, cyan sur les noirs écrêtés — clic droit pour choisir zébras ou aplats de couleur")
        };
        let r = tool("zebra", s).on(app.view.zebra_on).menu(true).tip(tip).show(ui);
        if r.clicked() {
            app.view.zebra_on = !app.view.zebra_on;
        }
        options_menu(&r, |ui| {
            theme::heading(ui, None, crate::i18n::tr("Type de zébras"));
            let mut z = app.view.zebra_style;
            for (v, l) in [
                (1, crate::i18n::tr("Zébras animés")),
                (2, crate::i18n::tr("Aplats de couleur (fuchsia / cyan)")),
            ] {
                if theme::item_check(ui, z == v, l, "").clicked() {
                    z = v;
                }
            }
            if z != app.view.zebra_style {
                app.view.zebra_style = z;
                app.view.zebra_on = true;
                app.settings.set("view/zebra_style", z as i64);
            }
            theme::menu_line(ui);
            theme::heading(ui, None, crate::i18n::tr("Zones marquées"));
            if theme::item_check(ui, app.view.zebra_high, crate::i18n::tr("Hautes lumières écrêtées"), "").clicked() {
                app.view.zebra_high = !app.view.zebra_high;
                app.view.zebra_on = true;
                app.settings.set("view/zebra_high", app.view.zebra_high);
            }
            if theme::item_check(ui, app.view.zebra_low, crate::i18n::tr("Noirs écrêtés"), "").clicked() {
                app.view.zebra_low = !app.view.zebra_low;
                app.view.zebra_on = true;
                app.settings.set("view/zebra_low", app.view.zebra_low);
            }
        });
        crop_mask_button(app, ui, s);
    });
    info_button(app, ui, s);
    ui.add_enabled_ui(loaded, |ui| {
        let has_crypto = [app.a.as_ref(), app.b.as_ref()].iter().flatten().any(|c| !c.crypto.is_empty());
        let tip = if has_crypto {
            crate::i18n::tr("Cryptomatte : liste des objets et matériaux de l'image, avec filtre")
        } else {
            crate::i18n::tr("Cryptomatte : pas de calque Cryptomatte dans A ou B")
        };
        let open = app.outliner.open;
        if ui.add_enabled_ui(has_crypto || open, |ui| icons::button(ui, "outliner", s, open, tip)).inner.clicked() {
            app.toggle_outliner();
        }
        let tip = crate::i18n::tr("Timecode HH:MM:SS:FF à la place du n° de frame (celui du média s'il existe, sinon 00:00:00:00 au début du shot)");
        let r = tool("tc", s).on(app.view.show_tc).menu(true).tip(tip).show(ui);
        if r.clicked() {
            app.view.show_tc = !app.view.show_tc;
            app.settings.set("view/tc", app.view.show_tc);
        }
        options_menu(&r, |ui| {
            theme::heading(ui, None, crate::i18n::tr("Départ du timecode"));
            let mut z = app.play.tc_zero;
            for (v, l) in [
                (false, crate::i18n::tr("Timecode du média (métadonnées)")),
                (true, crate::i18n::tr("Depuis 00:00:00:00 (début du shot)")),
            ] {
                if theme::item_check(ui, z == v, l, "").clicked() {
                    z = v;
                }
            }
            if z != app.play.tc_zero {
                app.play.tc_zero = z;
                app.view.show_tc = true;
                app.settings.set("view/tc_zero", z);
                app.settings.set("view/tc", true);
                ui.close();
            }
        });
        bar_sep(ui);
        // copy: viewport as displayed or image at 100 %; hold / right-click to choose
        let (k_view, k_full) = (app.hotkeys.text(&HK_COPY_VIEWPORT), app.hotkeys.text(&HK_COPY_FULL));
        let labels = [
            app.hotkeys.tip(crate::i18n::tr("Copier le viewport"), &HK_COPY_VIEWPORT),
            app.hotkeys.tip(crate::i18n::tr("Copier l'image à 100 %"), &HK_COPY_FULL),
        ];
        let items = [("copy", labels[0].as_str()), ("copy_full", labels[1].as_str())];
        let cur = app.view.copy_full as usize;
        let tip = if app.view.copy_full {
            crate::tf!("Copier l'image affichée à 100 %, entière, sans tenir compte du zoom (annotations, n° de frame, mode de comparaison) — {}. Maintenir le clic (ou clic droit) pour copier le viewport", "Copy the displayed image at 100 %, whole, whatever the zoom (annotations, frame number, comparison mode) — {}. Hold the click (or right-click) to copy the viewport", k_full)
        } else {
            crate::tf!("Copier le viewport tel qu'affiché, zoom compris — {}. Maintenir le clic (ou clic droit) pour copier l'image à 100 %", "Copy the viewport as displayed, zoom included — {}. Hold the click (or right-click) to copy the image at 100 %", k_view)
        };
        let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("copy_menu", "open")))).unwrap_or(false);
        let r = tool(items[cur].0, s).menu(true).tip(if busy { "" } else { &tip }).show(ui);
        let (clicked, open) = hold_menu(ui, &r, "copy_menu");
        let mut run = clicked.then_some(app.view.copy_full);
        if open {
            if let Some(i) = popup_menu(ui, "copy_menu", r.rect, &items, cur) {
                app.view.copy_full = i == 1;
                app.settings.set("view/copy_full", app.view.copy_full);
                run = Some(app.view.copy_full);
            }
        }
        match run {
            Some(true) => app.copy_view(&ui.ctx().clone()),
            Some(false) => app.copy_viewport(&ui.ctx().clone()),
            None => {}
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

/// Button of the tools column; its icon follows the button on low windows.
fn tool(kind: &str, s: Vec2) -> icons::Button<'_> {
    icons::Button::new(kind, s, if s.y >= 32.0 { 20.0 } else { (s.y * 0.66).round() })
}

/// Right-click menu that stays open while options are ticked.
fn options_menu(r: &egui::Response, add: impl FnOnce(&mut egui::Ui)) {
    beside(r).show(|ui| {
        theme::menu(ui, 230.0);
        add(ui)
    });
}

/// Right-click menu of a tool, on the left of its button: over the image, not over the notes.
pub(super) fn beside(r: &egui::Response) -> egui::Popup<'_> {
    egui::Popup::context_menu(r)
        .anchor(r.rect)
        .align(egui::RectAlign::LEFT_START)
        .gap(8.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
}

/// Color picker and scopes in a single button: a click toggles the function shown, right-click or long press chooses it.
fn probe_button(app: &mut App, ui: &mut egui::Ui, s: Vec2) {
    let scopes = app.probe.button_scopes;
    let scopes_open = app.scopes_win.is_some();
    let (icon, on, tip) = if scopes {
        let tip = crate::i18n::tr("Scopes : parade RVB, waveform, vecteurscope, histogramme de l'image affichée — clic droit (ou maintenir le clic) pour choisir Pipette ou Scopes");
        ("scope", scopes_open, tip.to_string())
    } else {
        let tip = crate::i18n::tr("Pipette : valeurs du pixel sous la souris — clic droit (ou maintenir le clic) pour choisir Pipette ou Scopes");
        ("probe", app.probe.on, app.hotkeys.tip(tip, &HK_PROBE))
    };
    let busy = ui.data(|d| d.get_temp::<bool>(egui::Id::unique(("probe_menu", "open")))).unwrap_or(false);
    let r = tool(icon, s).on(on).menu(true).tip(if busy { "" } else { &tip }).show(ui);
    let (clicked, open) = hold_menu(ui, &r, "probe_menu");
    if clicked {
        if !scopes {
            app.toggle_probe();
        } else if scopes_open {
            app.scopes_win = None;
        } else {
            app.scopes_win = Some(crate::scopes::ScopesWin::open(app));
        }
    }
    if open {
        let items = [("probe", crate::i18n::tr("Pipette")), ("scope", crate::i18n::tr("Scopes"))];
        // choosing turns the function on; the other one is left as it is
        match popup_menu(ui, "probe_menu", r.rect, &items, scopes as usize) {
            Some(0) => {
                app.probe.button_scopes = false;
                if !app.probe.on {
                    app.toggle_probe();
                }
            }
            Some(_) => {
                app.probe.button_scopes = true;
                if app.scopes_win.is_none() {
                    app.scopes_win = Some(crate::scopes::ScopesWin::open(app));
                }
            }
            None => {}
        }
    }
}

/// Crop mask button: click shows / hides it, right-click chooses the ratio, the darkness and recenters the frame.
fn crop_mask_button(app: &mut App, ui: &mut egui::Ui, s: Vec2) {
    // side by side, A and B aren't at the same place: no mask, its setting is kept for the other modes
    if app.cmp.mode == Mode::Side {
        let off = ui.add_enabled_ui(false, |ui| tool("crop_mask", s).menu(true).show(ui)).inner;
        off.tip_disabled(crate::i18n::tr("Pas de masque en côte à côte"));
        return;
    }
    let label = app.crop.label();
    let tip = app.hotkeys.tip(
        &crate::tf!(
            "Masque de recadrage ({}) : aperçu du plan recadré à un autre format — clic droit pour choisir le ratio, la couleur et l'opacité. Maj + glisser dans l'image déplace le cadre, Maj + molette le zoome, Maj + double-clic le recentre",
            "Crop mask ({}): preview of the shot reframed to another format — right-click to choose the ratio, the colour and the opacity. Shift + drag in the image moves the frame, Shift + wheel zooms it, Shift + double-click recenters it",
            label
        ),
        &crate::app::HK_CROP,
    );
    let r = tool("crop_mask", s).on(app.crop.on).menu(true).tip(&tip).show(ui);
    if r.clicked() {
        app.crop.on = !app.crop.on;
    }
    // stays open while choosing (swatches, color picker, sliders): closes on a click outside or Escape
    beside(&r).show(|ui| {
        const W: f32 = 264.0;
        ui.set_width(W);
        ui.spacing_mut().item_spacing = vec2(5.0, 8.0);
        theme::title(ui, crate::i18n::tr("Masque de recadrage"));
        let mut pick = None;
        // ratios in two rows of four, the free one last
        let free = (crate::app::CROP_CUSTOM, crate::i18n::tr("Libre"));
        let all: Vec<(usize, &str)> =
            crate::app::CROP_RATIOS.iter().enumerate().map(|(i, r)| (i, r.0)).chain([free]).collect();
        for row in all.chunks(4) {
            ui.horizontal(|ui| {
                for &(i, l) in row {
                    let (r, resp) = ui.allocate_exact_size(vec2((W - 15.0) / 4.0, theme::H), Sense::click());
                    let (bg, fg) = match (app.crop.ratio == i, resp.hovered()) {
                        (true, _) => (theme::ON, theme::ON_FG),
                        (_, true) => (theme::HOVER, Color32::WHITE),
                        _ => (theme::RAISE, theme::TX),
                    };
                    ui.painter().rect_filled(r, theme::R, bg);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, l, FontId::proportional(13.0), fg);
                    if resp.clicked() {
                        pick = Some(i);
                    }
                }
            });
        }
        if app.crop.ratio == crate::app::CROP_CUSTOM {
            ui.horizontal(|ui| {
                theme::name(ui, crate::i18n::tr("Ratio libre"), 80.0);
                let [mut w, mut h] = app.crop.custom;
                let dv = |v| egui::DragValue::new(v).range(0.1..=100.0).speed(0.05).max_decimals(2);
                let a = theme::num(ui, 56.0, dv(&mut w));
                ui.label(":");
                let b = theme::num(ui, 56.0, dv(&mut h));
                if a.changed() || b.changed() {
                    app.crop_set_custom(w, h);
                    pick = Some(crate::app::CROP_CUSTOM);
                }
            });
        }
        if let Some(i) = pick {
            app.crop_set_ratio(i);
        }
        // color: preset swatches, then the custom color on the right; a click on it shows a picker under the row
        // (drawn in the menu: a separate popup would close it)
        let k_pick = egui::Id::unique("crop_color_picker_open");
        let mut picking: bool = ui.data(|d| d.get_temp(k_pick)).unwrap_or(false);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            theme::name(ui, crate::i18n::tr("Couleur"), 54.0);
            let swatch = |ui: &mut egui::Ui, c: [u8; 3], cur: bool| {
                let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                ui.painter().rect_filled(r, 4.0, Color32::from_rgb(c[0], c[1], c[2]));
                let edge = if cur {
                    Color32::WHITE
                } else if resp.hovered() {
                    Color32::from_gray(160)
                } else {
                    Color32::from_gray(80)
                };
                ui.painter().rect_stroke(
                    r,
                    3.0,
                    Stroke::new(if cur { 2.0 } else { 1.0 }, edge),
                    egui::StrokeKind::Outside,
                );
                (r, resp)
            };
            for c in CROP_SWATCHES {
                if swatch(ui, c, app.crop.color == c && !picking).1.clicked() {
                    app.crop_set_color(c);
                    app.crop.on = true;
                    picking = false;
                }
            }
            // custom color: its own swatch with a small "+" corner
            let custom = app.crop.custom_color;
            let is_cur = picking || (app.crop.color == custom && !CROP_SWATCHES.contains(&custom));
            let (r, resp) = swatch(ui, custom, is_cur);
            let lum = custom[0] as u32 * 3 + custom[1] as u32 * 6 + custom[2] as u32;
            let ink = if lum > 1280 { Color32::BLACK } else { Color32::WHITE };
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "+", FontId::proportional(13.0), ink);
            if resp.tip(crate::i18n::tr("Couleur personnalisée")).clicked() {
                picking = !picking;
                app.crop_set_color(custom);
                app.crop.on = true;
            }
        });
        if picking {
            let [r, g, b] = app.crop.custom_color;
            let mut c = Color32::from_rgb(r, g, b);
            if egui::widgets::color_picker::color_picker_color32(ui, &mut c, egui::widgets::color_picker::Alpha::Opaque)
            {
                app.crop_set_custom_color([c.r(), c.g(), c.b()]);
                app.crop.on = true;
            }
        }
        ui.data_mut(|d| d.insert_temp(k_pick, picking));
        let row = |ui: &mut egui::Ui, name: &str, v: &mut f32, lo: f32, hi: f32, def: f32| -> bool {
            ui.horizontal(|ui| {
                theme::name(ui, name, 60.0);
                let a = theme::slider(ui, v, lo..=hi, 130.0, Some(def)).changed();
                let dv = egui::DragValue::new(v).range(lo..=hi).suffix(" %").max_decimals(0);
                a | theme::num(ui, 58.0, dv).changed()
            })
            .inner
        };
        let mut pct = (app.crop.opacity * 100.0).round();
        if row(ui, crate::i18n::tr("Opacité"), &mut pct, 0.0, 100.0, 50.0) {
            app.crop_set_opacity(pct / 100.0);
            app.crop.on = true;
        }
        let mut z = (app.crop.zoom() * 100.0).round();
        if row(ui, crate::i18n::tr("Zoom"), &mut z, 100.0, crate::app::CROP_ZOOM_MAX * 100.0, 100.0) {
            app.crop_set_zoom(z / 100.0);
            app.crop.on = true;
        }
        if theme::wide(ui, "full_exit", crate::i18n::tr("Recentrer le cadre")).clicked() {
            app.crop_recenter();
        }
        ui.label(
            RichText::new(crate::i18n::tr(
                "Maj + glisser : déplacer le cadre\nMaj + molette : zoomer le cadre\nMaj + double-clic : recentrer",
            ))
            .color(theme::TX3)
            .size(12.0),
        );
    });
}

/// Mask color swatches: black, dark grey, mid grey, white, then a few saturated colors easy to tell from the image.
const CROP_SWATCHES: [[u8; 3]; 7] =
    [[0, 0, 0], [40, 40, 40], [128, 128, 128], [255, 255, 255], [255, 40, 60], [30, 123, 242], [0, 200, 90]];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::perf::headless::Headless;
    use egui::PointerButton::{Primary, Secondary};

    /// One frame with only the color picker / scopes button: its rectangle.
    fn frame(h: &mut Headless, t: f64, events: Vec<egui::Event>) -> Rect {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
            time: Some(t),
            events,
            ..Default::default()
        };
        let btn = Rect::from_min_size(pos2(600.0, 100.0), vec2(34.0, 30.0));
        let mut out = h.ctx.run_ui(input, |ui| {
            ui.scope_builder(egui::UiBuilder::new().max_rect(btn), |ui| probe_button(&mut h.app, ui, btn.size()));
        });
        out.textures_delta.clear();
        btn
    }

    /// Press at `p`, release `hold` seconds later.
    fn press(h: &mut Headless, t: &mut f64, p: egui::Pos2, button: egui::PointerButton, hold: f64) {
        let ev = |pressed| egui::Event::PointerButton { pos: p, button, pressed, modifiers: Default::default() };
        *t += 1.0;
        frame(h, *t, vec![egui::Event::PointerMoved(p)]);
        frame(h, *t + 0.02, vec![ev(true)]);
        frame(h, *t + 0.02 + hold, vec![]);
        frame(h, *t + 0.04 + hold, vec![ev(false)]);
        frame(h, *t + 0.06 + hold, vec![]);
        *t += hold;
    }

    #[test]
    fn one_button_for_the_picker_and_the_scopes() {
        let mut h = Headless::new(None);
        let btn = frame(&mut h, 0.0, vec![]);
        let mut t = 0.0;
        let c = btn.center();
        // menu rows, left of the button
        let row = |i: f32| pos2(btn.left() - 40.0, btn.top() + 20.0 + i * 30.0);
        let state = |h: &Headless| (h.app.probe.button_scopes, h.app.probe.on, h.app.scopes_win.is_some());

        assert_eq!(state(&h), (false, false, false), "color picker at launch");
        press(&mut h, &mut t, c, Primary, 0.02);
        assert_eq!(state(&h), (false, true, false), "click: picker on");
        press(&mut h, &mut t, c, Secondary, 0.02);
        assert_eq!(state(&h), (false, true, false), "right-click only opens the menu");
        press(&mut h, &mut t, row(1.0), Primary, 0.02);
        assert_eq!(state(&h), (true, true, true), "Scopes chosen: window opened, picker left on");
        press(&mut h, &mut t, c, Primary, 0.02);
        assert_eq!(state(&h), (true, true, false), "click: scopes closed");
        press(&mut h, &mut t, c, Primary, 0.02);
        assert_eq!(state(&h), (true, true, true), "click: scopes opened");
        press(&mut h, &mut t, c, Primary, 0.6);
        assert_eq!(state(&h), (true, true, true), "long press only opens the menu");
        press(&mut h, &mut t, row(0.0), Primary, 0.02);
        assert_eq!(state(&h), (false, true, true), "Pipette chosen: still on, scopes left open");
    }

    /// The shortcut acts on the picker whatever the button shows, and brings its icon back when it turns it on.
    #[test]
    fn picker_shortcut_brings_the_picker_back() {
        let mut h = Headless::new(None);
        h.app.probe.button_scopes = true;
        (HK_PROBE.run)(&mut h.app, &h.ctx);
        assert!(h.app.probe.on && !h.app.probe.button_scopes);
        h.app.probe.button_scopes = true;
        (HK_PROBE.run)(&mut h.app, &h.ctx);
        assert!(!h.app.probe.on && h.app.probe.button_scopes, "turning it off leaves the button alone");
    }

    /// Every block fits in the height of the viewer, in one column or two.
    #[test]
    fn tools_fit_the_height() {
        for h in (290..1400).step_by(10).map(|h| h as f32) {
            let (w, side, s) = tools_layout(h);
            let [a, b] = block_heights(s);
            let used = top_height(s, side) + theme::GAP + if side { a.max(b) } else { a + theme::GAP + b };
            assert!(used <= h, "{used} in {h}");
            assert_eq!(w > BLOCK_W, side);
        }
        assert!(tools_layout(709.0).1 && !tools_layout(800.0).1);
    }
}
