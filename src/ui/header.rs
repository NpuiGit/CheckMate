//! A / B header: slot A on the left, the comparison modes in the middle, slot B mirrored on the right.

use super::theme::Tip as _;
use super::*;

pub(super) const HEADER_H: f32 = 58.0;
/// Side of the big A / B squares.
const TAG: f32 = 32.0;
/// Mode button; the strip holds them with 2 points around and between.
const MODE_W: f32 = 40.0;
/// Room of the line between the modes and the alignment of B.
const STRIP_SEP: f32 = 7.0;
const LINE_H: f32 = 21.0;
/// Room kept for A, its letter included, before the modes are centered on the viewer.
const SLOT_MIN: f32 = 280.0;
/// Gap between two lists of a line.
const ITEM_GAP: f32 = 12.0;

// ====================================================================== A / B header
/// `center`: middle of the viewer, where the comparison modes go.
pub(super) fn header(app: &mut App, ui: &mut egui::Ui, rect: Rect, center: f32) {
    ui.painter().rect_filled(rect, theme::PANEL_R, theme::PANEL);
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let n = MODES.len() as f32;
    // narrow window: the mode buttons give room to the names first
    let mw = if rect.width() < 760.0 { 28.0 } else { MODE_W };
    let w = (n + 1.0) * (mw + 2.0) + 2.0 + STRIP_SEP;
    // but not at the expense of A's names: up to the middle of the header when they lack room
    let least = inner.left() + SLOT_MIN + ITEM_GAP + w / 2.0;
    let cx = center.max(least.min(rect.center().x)).round();
    let strip = Rect::from_center_size(pos2(cx, rect.center().y), vec2(w, theme::H));
    mode_strip(app, ui, strip, mw);
    let a = inner.with_max_x(strip.left() - ITEM_GAP);
    let b = inner.with_min_x(strip.right() + ITEM_GAP);
    // drop zones: each side of the modes, as wide as the panel lets them
    app.layout.a_drop_rect = Some(Rect::from_min_max(rect.min, pos2(strip.left() - 2.0, rect.bottom())));
    app.layout.b_drop_rect = Some(Rect::from_min_max(pos2(strip.right() + 2.0, rect.top()), rect.max));
    tags(app, ui, a, b);
    slot(app, ui, 0, a.with_min_x(a.left() + TAG + ITEM_GAP));
    slot(app, ui, 1, b.with_max_x(b.right() - TAG - ITEM_GAP));
}

/// Comparison modes: A, B, side by side, wipe, difference, overlay; then the alignment of B, common to all of them.
/// A click on the current mode opens its settings; a right-click, those of any mode.
fn mode_strip(app: &mut App, ui: &mut egui::Ui, strip: Rect, w: f32) {
    ui.painter().rect_filled(strip, theme::R, theme::FIELD);
    let (has_a, has_b) = (app.a.is_some(), app.b.is_some());
    // window under its button, when there is still something to set
    let open = panel(ui).filter(|p| has_a && has_b && (*p == Panel::Align || has_settings(app.cmp.mode)));
    if open != panel(ui) {
        set_panel(ui, open);
    }
    let mut open_at = None;
    for (i, (m, key, label)) in MODES.iter().enumerate() {
        let min = strip.min + vec2(2.0 + i as f32 * (w + 2.0), 2.0);
        let r = Rect::from_min_size(min, vec2(w, strip.height() - 4.0));
        let enabled = has_a && (*m == Mode::A || has_b);
        let on = enabled && app.cmp.mode == *m;
        let resp =
            ui.interact(r, ui.scope_id().with(("mode", i)), if enabled { Sense::click() } else { Sense::hover() });
        let (bg, fg) = match (on, enabled && resp.hovered(), enabled) {
            (true, ..) => (theme::ON, theme::ON_FG),
            (_, true, _) => (theme::HOVER, Color32::WHITE),
            (.., true) => (Color32::TRANSPARENT, theme::TX2),
            _ => (Color32::TRANSPARENT, Color32::from_gray(0x5c)),
        };
        ui.painter().rect_filled(r, theme::R - 1.0, bg);
        match *key {
            "A" | "B" => icons::draw_letter(ui.painter(), r, key, 14.0, fg),
            k => icons::draw_sized(ui.painter(), r, k, 17.0, fg),
        }
        let settings = on && has_settings(*m);
        let mut tip = app.hotkeys.tip(crate::i18n::tr(label), &HK_MODES[i]);
        if enabled && has_settings(*m) {
            tip += "\n";
            tip += crate::i18n::tr(if on {
                "Clic ou clic droit : réglages du mode"
            } else {
                "Clic droit : réglages du mode"
            });
        }
        if settings {
            menu_corner(ui, r, fg);
            if open == Some(Panel::Mode) {
                (open_at, tip) = (Some(r), String::new());
            }
        }
        let resp = resp.tip(tip);
        if settings && (resp.clicked() || resp.secondary_clicked()) {
            toggle_panel(ui, Panel::Mode);
        } else if resp.clicked() {
            app.set_mode(*m);
        } else if resp.secondary_clicked() && has_settings(*m) {
            // another mode: shown with its settings
            app.set_mode(*m);
            set_panel(ui, Some(Panel::Mode));
        }
    }
    let r = Rect::from_min_size(pos2(strip.right() - 2.0 - w, strip.top() + 2.0), vec2(w, strip.height() - 4.0));
    let x = r.left() - 1.0 - STRIP_SEP / 2.0;
    ui.painter().vline(x.round() + 0.5, strip.y_range().shrink(6.0), Stroke::new(1.0, theme::WIN_LINE));
    align_button(app, ui, r, has_a && has_b, open == Some(Panel::Align));
    if open == Some(Panel::Align) {
        open_at = Some(r);
    }
    if let Some(r) = open_at {
        show_panel(app, ui, r, strip.bottom() + 7.0);
    }
}

/// Small triangle of the buttons that open something.
fn menu_corner(ui: &egui::Ui, r: Rect, fg: Color32) {
    let (x, y) = (r.right() - 3.0, r.top() + 3.0);
    let tri = vec![pos2(x - 4.0, y), pos2(x, y), pos2(x, y + 4.0)];
    ui.painter().add(egui::Shape::convex_polygon(tri, fg.gamma_multiply(0.75), Stroke::NONE));
}

/// Alignment of B: its offset in B's color once there is one.
fn align_button(app: &App, ui: &mut egui::Ui, r: Rect, enabled: bool, open: bool) {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(r, ui.scope_id().with("align_b"), sense);
    let n = app.cmp.b_offset_user;
    let hot = enabled && (open || resp.hovered());
    if hot {
        ui.painter().rect_filled(r, theme::R - 1.0, theme::HOVER);
    }
    let fg = match (enabled, n != 0, hot) {
        (false, ..) => Color32::from_gray(0x5c),
        (_, true, _) => theme::B,
        (.., true) => Color32::WHITE,
        _ => theme::TX2,
    };
    if n == 0 || !enabled {
        icons::draw_sized(ui.painter(), r, "align-left", 17.0, fg);
    } else {
        let lay = |size: f32| ui.painter().layout_no_wrap(signed(n), bold(size), fg);
        let (g, room) = (lay(12.5), r.width() - 6.0);
        let g = if g.size().x > room { lay((12.5 * room / g.size().x).max(7.0)) } else { g };
        ui.painter().galley(r.center() - g.size() / 2.0, g, fg);
    }
    menu_corner(ui, r, fg);
    let mut tip = String::new();
    if !open {
        tip = crate::tf!("Calage de B : décalage {}", "Alignment of B: offset {}", signed(n));
        if app.cmp.align_starts {
            tip += crate::i18n::tr(", débuts alignés");
        }
    }
    let resp = resp.tip(tip);
    if resp.clicked() || resp.secondary_clicked() {
        toggle_panel(ui, Panel::Align);
    }
}

/// Big A / B squares: filled when the slot holds a media, outlined otherwise.
fn tags(app: &mut App, ui: &mut egui::Ui, a: Rect, b: Rect) {
    let square = |ui: &mut egui::Ui, x: f32, which: usize, on: bool, sense: Sense| {
        let r = Rect::from_center_size(pos2(x, a.center().y), vec2(TAG, TAG));
        let resp = ui.interact(r, ui.scope_id().with(("slot_tag", which)), sense);
        let col = theme::slot_color(which);
        let (bg, fg) = if on { (col, Color32::from_gray(0x10)) } else { (theme::RAISE, col) };
        ui.painter().rect_filled(r, theme::R, bg);
        if !on {
            ui.painter().rect_stroke(r, theme::R, Stroke::new(1.5, col), egui::StrokeKind::Inside);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, theme::R, Color32::from_white_alpha(30));
        }
        icons::draw_letter(ui.painter(), r, theme::slot_name(which), 18.0, fg);
        resp
    };
    let ra = square(ui, a.left() + TAG / 2.0, 0, app.a.is_some(), Sense::click_and_drag());
    let rb = square(ui, b.right() - TAG / 2.0, 1, app.b.is_some(), Sense::click());
    let ra = ra
        .tip(crate::i18n::tr("Image A (toujours active). Clic : afficher A seule.\nGlisser sur B : copier A dans B."));
    let rb = rb.tip(crate::i18n::tr("Activer / désactiver l'image B de comparaison"));
    if ra.clicked() {
        app.set_mode(Mode::A);
    }
    if rb.clicked() {
        let on = !(app.cmp.b_enabled && app.b.is_some());
        if on && app.b.is_none() {
            app.defer(crate::app::Deferred::BOn);
        } else {
            app.b_toggled(on);
        }
    }
    // drag A onto B: copies slot A into B
    if ra.dragged() && app.a.is_some() {
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            let over = rb.rect.contains(pos);
            if over {
                let edge = Stroke::new(2.0, Color32::WHITE);
                ui.painter().rect_stroke(rb.rect.expand(2.0), theme::R, edge, egui::StrokeKind::Outside);
            }
            let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("drag_a")));
            let r = Rect::from_center_size(pos, vec2(26.0, 26.0));
            theme::paint_tag(&p, r, 0);
            let tip = if over {
                crate::i18n::tr("Copier A dans B")
            } else {
                crate::i18n::tr("Déposer sur B pour copier A dans B")
            };
            // to the left of the pointer: B is at the right end of the window
            let at = r.left_center() - vec2(8.0, 0.0);
            p.text(at, Align2::RIGHT_CENTER, tip, FontId::proportional(13.0), Color32::WHITE);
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
}

// ====================================================================== slots
#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Version,
    Seq,
    Aov,
    Input,
    View,
    Par,
}

/// One list of a slot: its current value as text, an arrow when there is something to choose.
struct Item {
    what: What,
    text: String,
    color: Color32,
    strong: bool,
    menu: bool,
    tip: String,
}

impl Item {
    fn new(what: What, text: impl Into<String>, menu: bool, tip: impl Into<String>) -> Self {
        Self { what, text: text.into(), color: theme::TX2, strong: false, menu, tip: tip.into() }
    }
    fn font(&self) -> FontId {
        if self.strong {
            bold(13.0)
        } else {
            FontId::proportional(13.0)
        }
    }
    /// Room beside the text: the arrow and its margins.
    fn tail(&self) -> f32 {
        if self.menu {
            20.0
        } else {
            3.0
        }
    }
}

/// Shortens the widest entries first until the line fits in `avail`; none goes under `min`.
fn fit_line(w: &mut [f32], avail: f32, min: f32) {
    loop {
        let over = w.iter().sum::<f32>() - avail;
        let Some(max) = w.iter().copied().reduce(f32::max) else { return };
        if over <= 0.5 || max <= min {
            return;
        }
        let widest = w.iter().filter(|x| **x >= max - 0.01).count() as f32;
        let next = w.iter().copied().filter(|x| *x < max - 0.01).fold(min, f32::max);
        let to = next.max(max - over / widest);
        for x in w.iter_mut().filter(|x| **x >= max - 0.01) {
            *x = to;
        }
    }
}

/// Name and settings of a slot, on two lines; B is aligned to the right.
pub(super) fn slot(app: &mut App, ui: &mut egui::Ui, which: usize, area: Rect) {
    let lines = slot_items(app, which);
    let y0 = area.center().y - LINE_H - 0.5;
    for (l, items) in lines.iter().enumerate() {
        let gaps = ITEM_GAP * items.len().saturating_sub(1) as f32;
        let galleys = items.iter().map(|it| {
            let g = ui.painter().layout_no_wrap(it.text.clone(), it.font(), it.color);
            g.size().x + it.tail()
        });
        let mut w: Vec<f32> = galleys.collect();
        fit_line(&mut w, area.width() - gaps, 44.0);
        let total = w.iter().sum::<f32>() + gaps;
        let mut x = if which == 0 { area.left() } else { area.right() - total };
        for (it, w) in items.iter().zip(w) {
            let r = Rect::from_min_size(pos2(x, y0 + l as f32 * (LINE_H + 1.0)), vec2(w, LINE_H));
            x += w + ITEM_GAP;
            slot_item(app, ui, which, it, r);
        }
    }
    if (if which == 0 { &app.a } else { &app.b }).is_none() {
        let long = if which == 0 {
            crate::i18n::tr("Déposer un média ici, ou le choisir à gauche")
        } else {
            crate::i18n::tr("Déposer un média ici pour comparer")
        };
        // the longest hint that fits
        let font = FontId::proportional(13.0);
        let fits = |t: &str| ui.painter().layout_no_wrap(t.into(), font.clone(), theme::TX3).size().x <= area.width();
        let texts = [long, crate::i18n::tr("Déposer un média ici"), crate::i18n::tr("Déposer ici")];
        let text = texts.into_iter().find(|t| fits(t)).unwrap_or_default();
        let (x, align) =
            if which == 0 { (area.left(), Align2::LEFT_CENTER) } else { (area.right(), Align2::RIGHT_CENTER) };
        let p = ui.painter_at(area);
        p.text(pos2(x, y0 + LINE_H * 1.5 + 1.0), align, text, font, theme::TX3);
    }
}

fn slot_item(app: &mut App, ui: &mut egui::Ui, which: usize, it: &Item, r: Rect) {
    let sense = if it.menu { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(r, ui.scope_id().with(("slot_item", which, it.what as u8)), sense);
    let hot = it.menu && resp.hovered();
    let mut job = egui::text::LayoutJob::simple_singleline(it.text.clone(), it.font(), it.color);
    job.wrap = egui::text::TextWrapping::truncate_at_width((r.width() - it.tail()).max(10.0));
    let g = ui.painter().layout_job(job);
    let col = if hot { Color32::WHITE } else { it.color };
    ui.painter().galley_with_override_text_color(pos2(r.left(), r.center().y - g.size().y / 2.0), g, col);
    if it.menu {
        let a = Rect::from_center_size(pos2(r.right() - 8.5, r.center().y), vec2(11.0, 11.0));
        icons::draw(ui.painter(), a, "caret-down", if hot { Color32::WHITE } else { theme::TX2 });
    }
    let resp = if it.tip.is_empty() { resp } else { resp.tip(&it.tip) };
    if !it.menu {
        return;
    }
    let align = if which == 0 { egui::RectAlign::BOTTOM_START } else { egui::RectAlign::BOTTOM_END };
    egui::Popup::menu(&resp).align(align).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        egui::ScrollArea::vertical().max_height(520.0).show(ui, |ui| match it.what {
            What::Version => version_menu(app, ui, which),
            What::Seq => seq_menu(app, ui, which),
            What::Aov => aov_menu(app, ui, which),
            What::Input => input_menu(app, ui, which),
            What::View => view_menu(app, ui, which),
            What::Par => par_menu(app, ui, which),
        });
    });
}

/// Lists of a slot, line by line; those hidden in Settings > A-B bar are left out.
fn slot_items(app: &App, which: usize) -> [Vec<Item>; 2] {
    let c = if which == 0 { app.a.as_ref() } else { app.b.as_ref() };
    let versions = app.versions_beside_a();
    let a_key = app.a.as_ref().map(|a| a.version.key());
    // does the menu offer a choice? B's lists "(aucune)" + the versions other than A's
    let choice = if which == 0 { versions.len() > 1 } else { versions.iter().any(|v| Some(v.key()) != a_key) };
    let tip = if which == 0 {
        crate::i18n::tr("Version lue en A (même shot). Double-clic dans le navigateur pour changer de shot.")
            .to_string()
    } else {
        let (up, down) = (app.hotkeys.text(&HK_NEXT_B), app.hotkeys.text(&HK_PREV_B));
        crate::tf!(
            "Version B de comparaison (version précédente, plate…). {}/{} pour changer.",
            "Comparison version B (previous version, plate…). {}/{} to change.",
            up,
            down
        )
    };
    let Some(c) = c else {
        return [vec![Item::new(What::Version, crate::i18n::tr("(aucune)"), app.a.is_some() && choice, tip)], vec![]];
    };
    let [show_seq, show_aov, show_par, show_input, show_view] = SlotMenu::ALL.map(|m| app.slot_menu_shown(m));
    let ver = Item::new(What::Version, c.version.label(), choice, tip);
    let (mut one, mut two) = (vec![Item { color: theme::TX, strong: true, ..ver }], vec![]);
    // sequence (EXR / JPG…): a movie has a single one, already named by its version
    if c.version.sequences.len() > 1 && show_seq {
        let tip = crate::i18n::tr("Séquence lue (ex. EXR ou JPG pour le compositing)");
        one.push(Item::new(What::Seq, c.seq.ext_upper(), true, tip));
    }
    if c.seq.ext.eq_ignore_ascii_case(".exr") && show_aov {
        let cur = c.layer.as_deref().unwrap_or("");
        let many = aov_layers(app, which).len() > 1;
        let tip = if many {
            crate::i18n::tr("AOV / calque de l'EXR à afficher")
        } else {
            crate::i18n::tr("Un seul calque dans cet EXR")
        };
        let it = Item::new(What::Aov, crate::readers::layer_label(cur), many, tip);
        let color = if crate::cryptomatte::layer_name(cur).is_some() { CRYPTO_C } else { it.color };
        one.push(Item { color, ..it });
    }
    if show_input {
        let (cs, auto, why) = (&c.colorspace, &c.colorspace_auto, &c.reason);
        let tip = crate::tf!(
            "Entrée : {cs}\nDétecté automatiquement : {auto}\n({why})",
            "Input: {cs}\nDetected automatically: {auto}\n({why})"
        );
        two.push(Item::new(What::Input, cs, config().colorspace_count() > 1, tip));
    }
    if show_view {
        let many = config().view_count(&app.display) > 1;
        two.push(Item::new(What::View, &c.view, many, crate::tf!("View : {}", "View: {}", c.view)));
    }
    if show_par {
        two.push(par_item(c));
    }
    [one, two]
}

/// Cryptomatte views in the AOV list, apart from the raw layers.
const CRYPTO_C: Color32 = Color32::from_rgb(0xc3, 0xb1, 0xf0);

/// Layers offered in a slot's AOV list; those making up a Cryptomatte are hidden behind its computed view unless
/// asked (Settings > A-B bar).
fn aov_layers(app: &App, which: usize) -> Vec<String> {
    let Some(c) = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }) else { return vec![] };
    if c.crypto.is_empty() || app.settings.get_bool(crate::cryptomatte::SHOW_RAW_KEY, false) {
        return c.layers.clone();
    }
    let names: Vec<&str> = c.crypto.iter().map(|i| i.name.as_str()).collect();
    let layers = c.layers.iter().enumerate();
    layers
        .filter(|(i, l)| *i == 0 || c.layer.as_ref() == Some(l) || !crate::cryptomatte::is_raw_layer(l, &names))
        .map(|(_, l)| l.clone())
        .collect()
}

fn version_menu(app: &mut App, ui: &mut egui::Ui, which: usize) {
    theme::menu(ui, 300.0);
    let cur = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }).map(|c| c.version.key());
    let a_key = app.a.as_ref().map(|a| a.version.key());
    let mut pick: Option<Option<Version>> = None;
    if which == 1 {
        if theme::item_check(ui, cur.is_none(), crate::i18n::tr("(aucune)"), "").clicked() {
            pick = Some(None);
        }
        theme::menu_line(ui);
    }
    let mut dept = String::new();
    for (l, v) in app.version_items() {
        // grouped by department, as in the browser
        let grouped = !v.dept.is_empty() && !v.in_free_tree();
        if grouped && v.dept != dept {
            dept = v.dept.clone();
            theme::heading(ui, None, &dept);
        }
        let name = if grouped { v.short() } else { l };
        let formats = match v.sequences.as_slice() {
            [] => String::new(),
            [s] => s.ext_upper(),
            [s, rest @ ..] => format!("{} +{}", s.ext_upper(), rest.len()),
        };
        if which == 1 && Some(v.key()) == a_key {
            // the version in A stays in the list, but can't be compared with itself
            let r = ui.add_enabled_ui(false, |ui| theme::item(ui, "", &name, "")).inner.rect;
            let t = Rect::from_center_size(pos2(r.right() - 17.0, r.center().y), vec2(14.0, 14.0));
            theme::paint_tag(ui.painter(), t, 0);
        } else if theme::item_check(ui, Some(v.key()) == cur, &name, &formats).clicked() {
            pick = Some(Some(v));
        }
    }
    let Some(p) = pick else { return };
    ui.close();
    if which == 1 {
        app.defer(crate::app::Deferred::BChanged(p));
    } else if let Some(v) = p {
        // A can come from another project or sub-folder than the one shown
        if app.shot(&v.shot).is_some_and(|s| v.path.starts_with(&s.path)) {
            app.browser.selected = Some(Selection::Version(v.shot.clone(), v.key()));
            app.browser.scroll_to_selected = true;
        }
        app.defer(crate::app::Deferred::LoadA(v, None, true));
    }
}

fn seq_menu(app: &mut App, ui: &mut egui::Ui, which: usize) {
    theme::menu(ui, 260.0);
    let Some(c) = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }) else { return };
    let (v, cur) = (c.version.clone(), c.seq.clone());
    for s in &v.sequences {
        if theme::item_check(ui, Arc::ptr_eq(s, &cur), &s.label(), &s.ext_upper()).clicked() {
            ui.close();
            app.defer(if which == 0 {
                crate::app::Deferred::SeqA(v.clone(), s.clone())
            } else {
                crate::app::Deferred::SeqB(v.clone(), s.clone())
            });
        }
    }
}

fn aov_menu(app: &mut App, ui: &mut egui::Ui, which: usize) {
    theme::menu(ui, 200.0);
    let Some(cur) = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }).map(|c| c.layer.clone()) else { return };
    let show_raw = app.settings.get_bool(crate::cryptomatte::SHOW_RAW_KEY, false);
    let mut pick: Option<Option<String>> = None;
    let on = cur.as_deref().is_some_and(crate::readers::is_contact);
    let r = theme::item_check(ui, on, "ContactSheet", "");
    if r.tip(crate::i18n::tr("Mosaïque de tous les AOV de l'EXR, avec leur nom")).clicked() {
        pick = Some(Some(crate::readers::contact_id(show_raw).to_string()));
    }
    theme::menu_line(ui);
    for (i, l) in aov_layers(app, which).into_iter().enumerate() {
        let val = (i > 0).then(|| l.clone());
        let mut r = theme::item_check(ui, val == cur, &crate::readers::layer_label(&l), "");
        if crate::cryptomatte::layer_name(&l).is_some() {
            r = r.tip(crate::i18n::tr("Cryptomatte : un ID par couleur, mélangées selon leur couverture"));
        }
        if r.clicked() {
            pick = Some(val);
        }
    }
    if let Some(l) = pick {
        ui.close();
        app.change_aov(which, l);
    }
}

/// Input colorspaces; the one detected from the file is marked "auto".
fn input_menu(app: &mut App, ui: &mut egui::Ui, which: usize) {
    theme::menu(ui, 280.0);
    let Some(c) = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }) else { return };
    let (cs, auto) = (c.colorspace.clone(), c.colorspace_auto.clone());
    for n in config().colorspace_names() {
        if theme::item_check(ui, n == cs, &n, if n == auto { "auto" } else { "" }).clicked() {
            ui.close();
            app.change_colorspace(which, n);
        }
    }
}

fn view_menu(app: &mut App, ui: &mut egui::Ui, which: usize) {
    theme::menu(ui, 280.0);
    let Some(view) = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }).map(|c| c.view.clone()) else { return };
    for n in config().views(&app.display) {
        if theme::item_check(ui, n == view, &n, "").clicked() {
            ui.close();
            app.change_view(which, n);
        }
    }
}

/// "Pxl 1.5" when the pixels aren't square by themselves or by choice.
fn par_item(c: &crate::app::ClipState) -> Item {
    let (auto, over) = (c.par_auto, c.par_over);
    let tip = crate::tf!(
        "Pixel aspect ratio (anamorphique : 2, 1.8…)\nMétadonnées : {}{}\nLe choix forcé est mémorisé pour ce média.",
        "Pixel aspect ratio (anamorphic: 2, 1.8…)\nMetadata: {}{}\nA forced value is remembered for this media.",
        fmt_par(auto),
        match (over.is_some(), crate::i18n::en()) {
            (true, true) => "  ·  forced",
            (true, false) => "  ·  forcé",
            _ => "",
        }
    );
    let it = Item::new(What::Par, format!("Pxl {}", fmt_par(over.unwrap_or(auto))), true, tip);
    let color = if over.is_some() { theme::WARN } else { it.color };
    Item { color, ..it }
}

fn par_menu(app: &mut App, ui: &mut egui::Ui, which: usize) {
    theme::menu(ui, 180.0);
    let Some(c) = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }) else { return };
    let (auto, over) = (c.par_auto, c.par_over);
    let cur = over.unwrap_or(auto);
    let mut pick: Option<Option<f32>> = None;
    let id = egui::Id::unique(("par_custom", which));
    theme::heading(ui, None, "Pixel ratio");
    if theme::item_check(ui, over.is_none(), &format!("Auto ({})", fmt_par(auto)), "").clicked() {
        pick = Some(None);
    }
    theme::menu_line(ui);
    for p in PAR_PRESETS {
        if theme::item_check(ui, over.is_some_and(|o| (o - p).abs() < 1e-3), &fmt_par(p), "").clicked() {
            pick = Some(Some(p));
        }
    }
    theme::menu_line(ui);
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        theme::dim(ui, crate::i18n::tr("Autre"));
        let mut v: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(cur);
        let dv = egui::DragValue::new(&mut v).range(0.1..=10.0).speed(0.01).fixed_decimals(3);
        let r = theme::num(ui, 60.0, dv);
        ui.data_mut(|d| d.insert_temp(id, v));
        let ok = ui.button("OK").clicked();
        if (r.lost_focus() || r.drag_stopped() || ok) && (v - cur).abs() > 1e-4 {
            pick = Some(Some(v));
        }
    });
    if let Some(p) = pick {
        ui.close();
        ui.data_mut(|d| d.remove::<f32>(id));
        app.set_par(which, p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widest_entries_give_their_room_first() {
        let mut w = [300.0, 40.0, 60.0];
        fit_line(&mut w, 500.0, 44.0);
        assert_eq!(w, [300.0, 40.0, 60.0], "it fits: nothing changes");
        fit_line(&mut w, 200.0, 44.0);
        assert_eq!(w, [100.0, 40.0, 60.0]);
        let mut w = [300.0, 200.0, 60.0];
        fit_line(&mut w, 260.0, 44.0);
        assert!((w[0] - 100.0).abs() < 0.1 && (w[1] - 100.0).abs() < 0.1 && w[2] == 60.0, "{w:?}");
        let mut w = [300.0, 200.0];
        fit_line(&mut w, 10.0, 44.0);
        assert_eq!(w, [44.0, 44.0], "never under the minimum");
    }
}
