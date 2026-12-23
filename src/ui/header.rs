//! A / B header: slot blocks (media, input, view, display).

use super::*;

// ====================================================================== A / B header
pub(super) fn header(app: &mut App, ui: &mut egui::Ui) {
    ui.add_space(3.0);
    ui.horizontal_wrapped(|ui| {
        // A button: show A alone
        let a_on = app.cmp.mode == Mode::A || app.b.is_none() || app.cmp.mode != Mode::B;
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
            app.cmp.b_enabled && app.b.is_some(),
            B_C,
            crate::i18n::tr("Activer / désactiver l'image B de comparaison"),
        );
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
        app.layout.a_drop_rect = Some(r.response.rect);
        ui.data_mut(|d| d.insert_temp(egui::Id::unique("hdrH"), r.response.rect.height()));
        remember_width(ui, "hdrA", r.response.rect.width(), av);
        let av = wrap_before_at(ui, "hdrB", 820.0, Some(a_left));
        let r = slot_frame(B_C).show(ui, |ui| slot_row(ui, |ui| slot_controls(app, ui, 1)));
        app.layout.b_drop_rect = Some(r.response.rect);
        remember_width(ui, "hdrB", r.response.rect.width(), av);
    });
    ui.add_space(3.0);
}

/// Width of A and B's Input / View menus: full width (whole text) as long as both blocks
/// fit on one line; otherwise they're shortened just as needed (down to a minimum).
pub(super) fn fit_menus(app: &App, ui: &mut egui::Ui) {
    const MIN: [f32; 2] = [90.0, 90.0];
    let font = egui::TextStyle::Button.resolve(ui.style());
    let natural =
        |t: &str| -> f32 { ui.painter().layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE).size().x + 34.0 };
    // hidden menus (Settings > A-B bar) take no room
    let shown = [SlotMenu::Input, SlotMenu::View].map(|m| app.slot_menu_shown(m));
    let mut nat = [[0f32; 2]; 2];
    for w in 0..2 {
        let c = if w == 0 { app.a.as_ref() } else { app.b.as_ref() };
        if let Some(c) = c {
            nat[w] = [natural(&c.colorspace).max(MIN[0]), natural(&c.view).max(MIN[1])];
        }
    }
    // current widths of the menus and blocks (previous frame)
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
            for k in (0..2).filter(|&k| shown[k]) {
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

/// Wraps if the block no longer fits (remembered natural width, otherwise an estimate).
/// Returns the available width, for `remember_width`.
pub(super) fn wrap_before(ui: &mut egui::Ui, key: &str, guess: f32) -> f32 {
    wrap_before_at(ui, key, guess, None)
}

/// Like `wrap_before`, but when wrapping the block aligns with the `indent` x position
/// (e.g. the B block stays under the A block, right of the A / B buttons).
pub(super) fn wrap_before_at(ui: &mut egui::Ui, key: &str, guess: f32, indent: Option<f32>) -> f32 {
    let w: f32 = ui.data(|d| d.get_temp(egui::Id::unique(key))).unwrap_or(guess);
    // in a horizontal_wrapped, available_width() gives the whole line: compute the remainder
    let rest = |ui: &egui::Ui| ui.max_rect().max.x - ui.cursor().min.x;
    if rest(ui) < w + 4.0 && ui.cursor().min.x > ui.max_rect().min.x + 1.0 {
        ui.end_row();
        if let Some(x) = indent {
            let dx = x - ui.cursor().min.x;
            // only if the block still fits at this place
            if dx > 0.0 && ui.max_rect().max.x - x >= w.min(ui.max_rect().width() * 0.5) {
                ui.add_space(dx);
            }
        }
    }
    rest(ui)
}
/// Remembers the block's natural width: if the block was squeezed (it fills all the room),
/// that reduced width isn't kept.
pub(super) fn remember_width(ui: &mut egui::Ui, key: &str, w: f32, avail: f32) {
    let id = egui::Id::unique(key);
    let old: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let v = if w + 2.0 < avail { w } else { w.max(old) };
    ui.data_mut(|d| d.insert_temp(id, v));
}

/// Fixed content height of the header blocks: the A, B and Display frames all have the same height.
pub(super) const SLOT_H: f32 = 24.0;
pub(super) fn slot_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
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

/// Colored frame of a header block (A green, B blue, display grey), like the A / B buttons.
pub(super) fn slot_frame(col: Color32) -> egui::Frame {
    egui::Frame::NONE.stroke(Stroke::new(1.5, col)).corner_radius(4).inner_margin(egui::Margin::symmetric(6, 2))
}

pub(crate) fn ab_button(ui: &mut egui::Ui, t: &str, on: bool, col: Color32, tip: &str) -> egui::Response {
    // same height as the A / B frames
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

pub(super) fn slot_controls(app: &mut App, ui: &mut egui::Ui, which: usize) {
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
    // optional menus (Settings > A-B bar), in `SlotMenu::ALL` order
    let [show_seq, show_aov, show_par, show_input, show_view] = SlotMenu::ALL.map(|m| app.slot_menu_shown(m));
    // version
    let items = app.version_items();
    let cur_key = (if which == 0 { app.a.as_ref() } else { app.b.as_ref() }).map(|c| c.version.key());
    let mut pick: Option<Option<Version>> = None;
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
    let a_key = app.a.as_ref().map(|a| a.version.key());
    // entries the menu would list: B offers "(aucune)" + the versions other than A's
    let n_ver = if which == 0 { items.len() } else { 1 + items.iter().filter(|(_, v)| Some(v.key()) != a_key).count() };
    let ver_combo =
        || egui::ComboBox::from_id_salt(("ver", which)).selected_text(label.clone()).width(160.0).truncate();
    ui.add_enabled_ui(app.a.is_some(), |ui| {
        if n_ver <= 1 {
            static_menu(ui, label.clone(), |ui| ver_combo().show_ui(ui, |_| {}).response).on_hover_text(&tip);
            return;
        }
        ver_combo()
            .show_ui(ui, |ui| {
                if which == 1 && ui.selectable_label(cur_key.is_none(), crate::i18n::tr("(aucune)")).clicked() {
                    pick = Some(None);
                }
                for (l, v) in &items {
                    if which == 1 && Some(v.key()) == a_key {
                        continue;
                    }
                    if ui.selectable_label(Some(v.key()) == cur_key, l).clicked() {
                        pick = Some(Some(v.clone()));
                    }
                }
            })
            .response
            .on_hover_text(&tip);
    });
    if let Some(p) = pick {
        if which == 0 {
            if let Some(v) = p {
                // A can come from another project or sub-folder than the one shown
                if app.shot(&v.shot).is_some_and(|s| v.path.starts_with(&s.path)) {
                    app.browser.selected = Some(Selection::Version(v.shot.clone(), v.key()));
                    app.browser.scroll_to_selected = true;
                }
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
    // sequence (EXR / JPG…)
    let (seqs, cur_seq) = {
        let c = if which == 0 { app.a.as_ref().unwrap() } else { app.b.as_ref().unwrap() };
        (c.version.sequences.clone(), c.seq.clone())
    };
    if seqs.len() > 1 && show_seq {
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
    let show_raw = app.settings.get_bool(crate::cryptomatte::SHOW_RAW_KEY, false);
    let (layers, cur_layer, is_exr) = {
        let c = if which == 0 { app.a.as_ref().unwrap() } else { app.b.as_ref().unwrap() };
        let mut layers = c.layers.clone();
        // the layers making up a Cryptomatte are hidden behind its computed view (Settings > A-B bar)
        if !c.crypto.is_empty() && !show_raw {
            let names: Vec<&str> = c.crypto.iter().map(|i| i.name.as_str()).collect();
            let cur = c.layer.as_deref();
            layers = layers
                .into_iter()
                .enumerate()
                .filter(|(i, l)| *i == 0 || cur == Some(l) || !crate::cryptomatte::is_raw_layer(l, &names))
                .map(|(_, l)| l)
                .collect();
        }
        (layers, c.layer.clone(), c.seq.ext.eq_ignore_ascii_case(".exr"))
    };
    if is_exr && show_aov {
        let mut nl: Option<Option<String>> = None;
        ui.label(crate::i18n::tr("AOV :"));
        let aov_text = layer_text(cur_layer.as_deref().unwrap_or(""));
        let aov_combo = || egui::ComboBox::from_id_salt(("aov", which)).selected_text(aov_text.clone()).width(70.0);
        if layers.len() <= 1 {
            static_menu(ui, aov_text.clone(), |ui| aov_combo().show_ui(ui, |_| {}).response)
                .on_hover_text(crate::i18n::tr("Un seul calque dans cet EXR"));
        } else {
            aov_combo()
                .show_ui(ui, |ui| {
                    let cs = Some(crate::readers::contact_id(show_raw).to_string());
                    if ui
                        .selectable_label(cur_layer.as_deref().is_some_and(crate::readers::is_contact), "ContactSheet")
                        .on_hover_text(crate::i18n::tr("Mosaïque de tous les AOV de l'EXR, avec leur nom"))
                        .clicked()
                    {
                        nl = Some(cs);
                    }
                    ui.separator();
                    for (i, l) in layers.iter().enumerate() {
                        let val = if i == 0 { None } else { Some(l.clone()) };
                        let mut r = ui.selectable_label(val == cur_layer, layer_text(l));
                        if crate::cryptomatte::layer_name(l).is_some() {
                            r = r.on_hover_text(crate::i18n::tr(
                                "Cryptomatte : un ID par couleur, mélangées selon leur couverture",
                            ));
                        }
                        if r.clicked() {
                            nl = Some(val);
                        }
                    }
                })
                .response
                .on_hover_text(crate::i18n::tr("AOV / calque de l'EXR à afficher"));
        }
        if let Some(l) = nl {
            app.change_aov(which, l);
        }
    }
    // pixel aspect ratio (anamorphic)
    if show_par {
        par_menu(app, ui, which);
    }
    // Input / View
    let (cs, auto, why, view) = {
        let c = if which == 0 { app.a.as_ref().unwrap() } else { app.b.as_ref().unwrap() };
        (c.colorspace.clone(), c.colorspace_auto.clone(), c.reason.clone(), c.view.clone())
    };
    let mw: [f32; 2] = ui.data(|d| d.get_temp(egui::Id::unique(("menu_w", which)))).unwrap_or([100.0, 110.0]);
    if show_input {
        input_menu(app, ui, which, mw[0], (cs, auto, why));
    }
    if show_view {
        view_menu(app, ui, which, mw[1], view);
    }
}

/// Input colorspace menu of a slot (`menu_w`: width given by `fit_menus`).
fn input_menu(app: &mut App, ui: &mut egui::Ui, which: usize, menu_w: f32, (cs, auto, why): (String, String, String)) {
    ui.label(crate::i18n::tr("Entrée :"));
    let mut ncs = None;
    let cs_tip =
        crate::tf!("{cs}\nDétecté automatiquement : {auto}\n({why})", "{cs}\nDetected automatically: {auto}\n({why})");
    let n_cs = config().colorspace_count();
    narrow(ui, menu_w, |ui| {
        let combo = || egui::ComboBox::from_id_salt(("cs", which)).selected_text(&cs).width(menu_w).truncate();
        if n_cs <= 1 {
            static_menu(ui, cs.as_str(), |ui| combo().show_ui(ui, |_| {}).response).on_hover_text(&cs_tip);
            return;
        }
        combo()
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
            .on_hover_text(&cs_tip);
    });
    if let Some(n) = ncs {
        app.change_colorspace(which, n);
    }
}

/// View menu of a slot (`menu_w`: width given by `fit_menus`).
fn view_menu(app: &mut App, ui: &mut egui::Ui, which: usize, menu_w: f32, view: String) {
    ui.label(crate::i18n::tr("View :"));
    let mut nv = None;
    let n_view = config().view_count(&app.display);
    narrow(ui, menu_w, |ui| {
        let combo = || egui::ComboBox::from_id_salt(("view", which)).selected_text(&view).width(menu_w).truncate();
        if n_view <= 1 {
            static_menu(ui, view.as_str(), |ui| combo().show_ui(ui, |_| {}).response).on_hover_text(&view);
            return;
        }
        combo()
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

/// Menu with a single entry: the current value as plain text, no ▼ and no popup. `combo` draws the real
/// menu invisible (disabled, so it can't open) to take its exact size: neighbouring controls don't move
/// when a menu switches between the two states. The returned response carries the hover tooltip.
pub(super) fn static_menu(
    ui: &mut egui::Ui,
    text: impl Into<egui::WidgetText>,
    combo: impl FnOnce(&mut egui::Ui) -> egui::Response,
) -> egui::Response {
    let hidden = ui.scope_builder(egui::UiBuilder::new().invisible(), combo).inner;
    let rect = hidden.rect;
    let pad = ui.spacing().button_padding.x;
    // same text slot as the combo: the space of its arrow stays empty
    let wrap = (rect.width() - 2.0 * pad - ui.spacing().icon_width - ui.spacing().icon_spacing).max(0.0);
    let galley = text.into().into_galley(ui, Some(egui::TextWrapMode::Truncate), wrap, egui::TextStyle::Button);
    let pos = egui::pos2(rect.left() + pad, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(pos, galley, ui.visuals().widgets.inactive.text_color());
    ui.interact(rect, hidden.id.with("static_menu"), egui::Sense::hover())
}

/// Fixed-width menu: overly long text is truncated instead of widening the bar.
pub(super) fn narrow<R>(ui: &mut egui::Ui, w: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(w, SLOT_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_max_width(w);
        add(ui)
    })
    .inner
}

/// Name of a layer in the AOV menu: the Cryptomatte views marked and tinted, apart from the raw layers.
fn layer_text(l: &str) -> RichText {
    let t = RichText::new(crate::readers::layer_label(l));
    if crate::cryptomatte::layer_name(l).is_some() {
        t.color(Color32::from_rgb(190, 165, 255))
    } else {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo() -> egui::ComboBox<'static> {
        egui::ComboBox::from_id_salt("m").selected_text("RGBA").width(70.0)
    }

    /// Draws `add` in a row, hovers then clicks the centre of what it returns; gives its rect and
    /// whether a popup is open afterwards.
    fn click(add: &dyn Fn(&mut egui::Ui) -> egui::Response) -> (egui::Rect, bool) {
        let ctx = egui::Context::default();
        let frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput { events, ..Default::default() };
            let mut rect = egui::Rect::NOTHING;
            let mut out = ctx.run_ui(input, |ui| {
                ui.horizontal(|ui| rect = add(ui).rect);
            });
            out.textures_delta.clear(); // no GPU to upload to
            rect
        };
        let rect = frame(vec![]);
        let at = rect.center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        for events in [vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)], vec![]] {
            frame(events);
        }
        (rect, egui::Popup::is_any_open(&ctx))
    }

    #[test]
    fn static_menu_keeps_the_combo_size_and_never_opens() {
        let (real, real_open) = click(&|ui| combo().show_ui(ui, |ui| ui.label("x")).response);
        let (label, label_open) = click(&|ui| static_menu(ui, "RGBA", |ui| combo().show_ui(ui, |_| {}).response));
        assert!(real_open, "the click reaches the real menu");
        assert!(!label_open, "a click on the label opens nothing");
        assert_eq!(real, label, "the label takes the combo's exact place");
    }
}
