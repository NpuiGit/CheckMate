//! Playback bar, sound and status text.

use super::theme::Tip as _;
use super::*;
use crate::app::{HK_REVERSE, SPEEDS};

/// Row under the timeline.
const ROW_H: f32 = 38.0;
/// Transport buttons, the round play button, gap between two of them.
const BTN: f32 = 30.0;
const PLAY: f32 = 38.0;
const BTN_GAP: f32 = 2.0;
/// Gap between two groups of the row.
const GAP: f32 = 12.0;
/// Panel margins: left and right, bottom, above the timeline's own top.
const PAD_X: f32 = 14.0;
const PAD_BOTTOM: f32 = 8.0;
const PAD_TOP: f32 = 9.0;

/// Height of the playback panel (taller when notes overlap).
pub(super) fn transport_height(app: &App) -> f32 {
    // 3: the timeline already leaves room under its track, out of the 6 points before the row
    let track = if app.asm.on { assemble_timeline::height(app) } else { app.timeline.height() };
    PAD_TOP + track + 3.0 + ROW_H + PAD_BOTTOM
}

// ====================================================================== playback bar
/// `center`: middle of the viewer, where the play button goes.
pub(super) fn transport(app: &mut App, ui: &mut egui::Ui, rect: Rect, center: f32) {
    ui.painter().rect_filled(rect, theme::PANEL_R, theme::PANEL);
    if app.asm.on {
        let track = Rect::from_min_size(
            rect.min + vec2(PAD_X, PAD_TOP),
            vec2(rect.width() - 2.0 * PAD_X, assemble_timeline::height(app)),
        );
        block(ui, "assemble_timeline", track, |ui| assemble_timeline::show(app, ui, track));
        return controls(app, ui, rect, center);
    }
    let track = Rect::from_min_size(
        rect.min + vec2(PAD_X - crate::timeline::SIDE, PAD_TOP),
        vec2(rect.width() - 2.0 * (PAD_X - crate::timeline::SIDE), app.timeline.height()),
    );
    if app.a.is_none() {
        let r = Rect::from_min_size(rect.min + vec2(PAD_X, 16.0), vec2(rect.width() - 2.0 * PAD_X, 30.0));
        ui.painter().rect_filled(r, 0.0, theme::FIELD);
        return controls(app, ui, rect, center);
    }
    let hit =
        ui.scope_builder(egui::UiBuilder::new().id_salt("timeline").max_rect(track), |ui| app.timeline.ui(ui)).inner;
    match hit {
        Some(crate::timeline::Hit::Frame(f)) if f != app.play.frame => app.set_frame(f),
        Some(crate::timeline::Hit::Range { id, frame_in, frame_out, done }) => {
            app.set_note_range(&id, frame_in, frame_out, done);
        }
        Some(crate::timeline::Hit::Note(id, f)) => {
            app.go_to_note(&id, f);
            app.notes.reveal = true;
        }
        Some(
            hit @ (crate::timeline::Hit::CutMove { .. }
            | crate::timeline::Hit::CutAdd(_)
            | crate::timeline::Hit::CutRemove(_)),
        ) => app.scenes_edit(&hit),
        _ => {}
    }
    controls(app, ui, rect, center);
}

/// Row under the timeline.
fn controls(app: &mut App, ui: &mut egui::Ui, rect: Rect, center: f32) {
    let row = Rect::from_min_max(
        pos2(rect.left() + PAD_X, rect.bottom() - PAD_BOTTOM - ROW_H),
        pos2(rect.right() - PAD_X, rect.bottom() - PAD_BOTTOM),
    );
    if !app.has_media() {
        return buttons(app, ui, pos2(center.round(), row.center().y), false);
    }
    // left: frame rate, in / out range, scene detection
    let group = |ui: &mut egui::Ui, id: &str, r: Rect, layout: egui::Layout, add: &mut dyn FnMut(&mut egui::Ui)| {
        let b = egui::UiBuilder::new().id_salt(id).max_rect(r).layout(layout.with_cross_align(egui::Align::Center));
        ui.scope_builder(b, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            add(ui)
        })
        .response
        .rect
    };
    let left = group(ui, "left", row, egui::Layout::left_to_right(egui::Align::Center), &mut |ui| {
        fps_field(app, ui);
        speed_field(app, ui);
        range_fields(app, ui);
        if !app.asm.on {
            scenes_button(app, ui);
        }
    });
    // middle: the buttons, centered under the picture unless the left group needs the room; the frame right against them
    let half = (4.0 * (BTN + BTN_GAP) + PLAY) / 2.0;
    let (first, last) = app.pos_range();
    let digits = first.to_string().len().max(last.to_string().len()).max(3) as f32;
    // Assemble: the position in the edit, in timecode with the TC button
    let tc = app.asm.on && app.view.show_tc;
    let frame_w = if tc { 104.0 } else { digits * 8.3 + 28.0 };
    let cx = center.max(left.right() + GAP + frame_w + GAP + half).round();
    let fr = Rect::from_center_size(pos2(cx - half - GAP - frame_w / 2.0, row.center().y), vec2(frame_w, theme::H));
    ui.scope_builder(egui::UiBuilder::new().id_salt("frame").max_rect(fr), |ui| {
        ui.style_mut().text_styles.insert(egui::TextStyle::Button, bold(13.0));
        let mut f = app.pos();
        let mut field = egui::DragValue::new(&mut f).speed(0.3);
        let fps = app.fps();
        if tc {
            field = field
                .custom_formatter(move |v, _| assemble_timeline::timecode(v as i64, fps))
                .custom_parser(move |s| assemble_timeline::parse_timecode(s, fps).map(|v| v as f64))
                .update_while_editing(false);
        }
        let r = theme::num(ui, frame_w, field);
        if r.tip(crate::i18n::tr("Numéro de frame")).changed() {
            app.set_pos(f);
        }
    });
    buttons(app, ui, pos2(cx, row.center().y), true);
    let lp = Rect::from_center_size(pos2(cx + half + GAP + BTN / 2.0, row.center().y), vec2(BTN, BTN));
    ui.scope_builder(egui::UiBuilder::new().id_salt("loop").max_rect(lp), |ui| loop_mode_menu(app, ui));
    // right: sound, then cache and memory
    let right = Rect::from_min_max(pos2(lp.right() + GAP, row.top()), row.max);
    group(ui, "right", right, egui::Layout::right_to_left(egui::Align::Center), &mut |ui| {
        // low on room: the volume slider goes first, then the end of the cache text; the sound button stays
        let keep = audio_slots(app).map_or(0.0, |both| 40.0 + if both { 56.0 } else { 0.0 });
        status(app, ui, ui.available_width() - keep);
        ui.add_space(2.0);
        audio_controls(app, ui);
    });
}

/// First, previous, play, next, last; centered on `c`.
fn buttons(app: &mut App, ui: &mut egui::Ui, c: Pos2, enabled: bool) {
    let mut x = c.x - (4.0 * (BTN + BTN_GAP) + PLAY) / 2.0;
    let reverse = crate::i18n::tr("Clic droit : inverser le sens de lecture");
    let play_tip =
        format!("{}\n{}", crate::i18n::tr("Lecture / pause (Espace)"), app.hotkeys.tip(reverse, &HK_REVERSE));
    let kinds = [
        ("first", crate::i18n::tr("Première frame (Début)")),
        ("stepb", crate::i18n::tr("Frame précédente (←)")),
        (
            match (app.play.playing, app.play.reverse) {
                (true, _) => "pause",
                (false, false) => "play",
                (false, true) => "play_reverse",
            },
            play_tip.as_str(),
        ),
        ("stepf", crate::i18n::tr("Frame suivante (→)")),
        ("last", crate::i18n::tr("Dernière frame (Fin)")),
    ];
    for (i, (kind, tip)) in kinds.into_iter().enumerate() {
        let w = if i == 2 { PLAY } else { BTN };
        let r = Rect::from_min_size(pos2(x, c.y - w / 2.0), vec2(w, w));
        x += w + BTN_GAP;
        let sense = if enabled { Sense::click() } else { Sense::hover() };
        let resp = ui.interact(r, ui.scope_id().with(("transport", i)), sense);
        let dim = if enabled { 1.0 } else { 0.4 };
        let hot = enabled && resp.hovered();
        if i == 2 {
            let bg = if hot { Color32::WHITE } else { theme::PRIM.gamma_multiply(dim) };
            ui.painter().circle_filled(r.center(), PLAY / 2.0, bg);
            icons::draw_sized(ui.painter(), r, kind, 18.0, theme::PRIM_FG);
        } else {
            if hot {
                ui.painter().rect_filled(r, theme::R, theme::HOVER);
            }
            let fg = if hot { Color32::WHITE } else { theme::TX.gamma_multiply(dim) };
            icons::draw_sized(ui.painter(), r, kind, 17.0, fg);
        }
        let resp = resp.tip(tip);
        if i == 2 && resp.secondary_clicked() {
            app.toggle_direction();
        }
        if !resp.clicked() {
            continue;
        }
        match i {
            0 => {
                app.stop();
                let lo = app.lo();
                app.set_pos(lo);
            }
            1 => app.step(-1),
            2 => app.toggle_play(),
            3 => app.step(1),
            _ => {
                app.stop();
                let hi = app.hi();
                app.set_pos(hi);
            }
        }
    }
}

/// Frame rate: typed, or chosen in the list of usual ones.
fn fps_field(app: &mut App, ui: &mut egui::Ui) {
    let differ = app.fps_mismatch();
    let edit = |ui: &mut egui::Ui| {
        if differ.is_some() {
            ui.visuals_mut().override_text_color = Some(WARN_C);
        }
        theme::unit_text(ui, &mut app.play.fps_text)
    };
    let (r, arrow) = theme::unit(ui, 34.0, "fps", edit, true);
    let tip = crate::i18n::tr("Images par seconde — clic droit : cadence inscrite dans le média (25 s'il n'en a pas)");
    let tip = match differ {
        Some((a, b)) => crate::tf!(
            "Cadences différentes — A : {a}, B : {b}. B est lu image par image avec A.\n{tip}",
            "Different frame rates — A: {a}, B: {b}. B plays frame by frame along with A.\n{tip}"
        ),
        None => tip.to_string(),
    };
    let r = r.tip(tip);
    let reset = r.secondary_clicked();
    if reset {
        app.play.fps_text = app.media_fps().unwrap_or_else(|| "25".into());
        app.settings.set("fps", app.play.fps_text.clone());
        r.surrender_focus();
    }
    if reset || r.changed() {
        app.play.clock = std::time::Instant::now();
        app.play.shown = 0;
    }
    let Some(arrow) = arrow else { return };
    egui::Popup::menu(&arrow).align(egui::RectAlign::TOP_END).show(|ui| {
        theme::menu(ui, 96.0);
        for v in ["23.976", "24", "25", "30", "50", "60"] {
            if theme::item_check(ui, app.play.fps_text == v, v, "").clicked() {
                app.play.fps_text = v.into();
                app.settings.set("fps", v);
            }
        }
    });
}

/// Playback speed, in % of the frame rate: typed or dragged.
fn speed_field(app: &mut App, ui: &mut egui::Ui) {
    let mut v = app.play.speed;
    let parse = |s: &str| s.replace(',', ".").trim().trim_end_matches('%').trim_end().parse().ok();
    let field = egui::DragValue::new(&mut v).speed(1.0).range(SPEEDS).max_decimals(2).custom_parser(parse);
    let field = field.update_while_editing(false);
    let (r, _) = theme::unit(ui, 38.0, "%", |ui| theme::bare(ui, field), false);
    let tip = crate::i18n::tr(
        "Vitesse de lecture, de 1 à 1000 % : cliquer pour taper une valeur, glisser pour la changer, clic droit pour revenir à 100 %. Le son est coupé hors de 100 %.",
    );
    let r = r.tip(tip);
    let (dropped, pass) = (egui::Id::unique("speed_dropped"), ui.ctx().cumulative_pass_nr());
    if r.secondary_clicked() {
        // a value being typed is dropped: the field gives it once it has lost the focus, on the next frame
        ui.data_mut(|d| d.insert_temp(dropped, pass));
        r.surrender_focus();
        app.set_speed(100.0);
    } else if r.changed() && ui.data(|d| d.get_temp::<u64>(dropped)).is_none_or(|p| pass > p + 2) {
        // dragged: whole values
        app.set_speed(if r.dragged() { v.round() } else { v });
    }
}

/// In and out points, shown once a range is set (keys I and O): two numbers to type or drag, and a cross to clear.
fn range_fields(app: &mut App, ui: &mut egui::Ui) {
    let (inp, outp) = app.points();
    if inp.is_none() && outp.is_none() {
        return;
    }
    let (first, last) = app.pos_range();
    let frame = egui::Frame::NONE.fill(theme::RAISE).corner_radius(theme::R as u8);
    frame.inner_margin(egui::Margin { left: 9, right: 3, top: 0, bottom: 0 }).show(ui, |ui| {
        ui.set_height(theme::H);
        ui.spacing_mut().item_spacing.x = 5.0;
        for out in [false, true] {
            let (label, point, all, key) =
                if out { ("Out", outp, last, &HK_SET_OUT) } else { ("In", inp, first, &HK_SET_IN) };
            if out {
                ui.add_space(4.0);
            }
            theme::hint(ui, label);
            let mut f = point.unwrap_or(all);
            let r = ui
                .scope(|ui| {
                    let w = &mut ui.visuals_mut().widgets;
                    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
                    w.inactive.fg_stroke.color = if point.is_some() { theme::TX } else { theme::TX3 };
                    ui.spacing_mut().button_padding.x = 1.0;
                    ui.spacing_mut().interact_size = vec2(10.0, 22.0);
                    // emptied: no point on this side
                    let parse =
                        move |s: &str| if s.trim().is_empty() { Some(all as f64) } else { s.trim().parse().ok() };
                    ui.add(egui::DragValue::new(&mut f).speed(0.3).custom_parser(parse).update_while_editing(false))
                })
                .inner;
            let tip = if out {
                crate::i18n::tr(
                    "Point de sortie : cliquer pour taper un numéro, glisser pour le changer, vider pour l'enlever",
                )
            } else {
                crate::i18n::tr(
                    "Point d'entrée : cliquer pour taper un numéro, glisser pour le changer, vider pour l'enlever",
                )
            };
            let r = r.tip(app.hotkeys.tip(tip, key));
            if r.changed() {
                if r.dragged() {
                    // stopped by the other point; typed, it replaces it
                    f = if out { f.max(app.lo()) } else { f.min(app.hi()) };
                }
                app.edit_range(out, f);
            }
        }
        let tip = app.hotkeys.tip(crate::i18n::tr("Effacer in / out"), &HK_CLEAR_IN_OUT);
        if icons::Button::new("x", [22.0, 22.0], 12.0).tip(&tip).show(ui).clicked() {
            app.clear_in_out();
        }
    });
}

/// Playback mode (no loop, loop, ping-pong): an icon button showing the current mode; a click opens the list.
fn loop_mode_menu(app: &mut App, ui: &mut egui::Ui) {
    const ICONS: [&str; 3] = ["loop_once", "loop", "pingpong"];
    let names = [
        crate::i18n::tr("Pas de boucle : s'arrêter à la fin"),
        crate::i18n::tr("Boucle : reprendre au début"),
        crate::i18n::tr("Ping-pong : aller-retour"),
    ];
    let cur = (app.play.loop_mode as usize).min(2);
    let tip = crate::i18n::tr("Mode de lecture : s'arrêter à la fin, reprendre au début, ou aller-retour");
    let resp = icons::Button::new(ICONS[cur], [BTN, BTN], 17.0).menu(true).tip(tip).show(ui);
    let mut pick = None;
    egui::Popup::menu(&resp).align(egui::RectAlign::TOP_START).show(|ui| {
        theme::menu(ui, 200.0);
        for (i, kind) in ICONS.iter().enumerate() {
            if theme::item_on(ui, kind, names[i], "", i == cur).clicked() {
                pick = Some(i);
            }
        }
    });
    if let Some(lm) = pick.filter(|&lm| lm != cur) {
        app.play.loop_mode = lm as u8;
        app.play.dir = app.play.start_dir();
        app.settings.set("play/loop_mode", lm as i64);
    }
}

/// Media with a sound track that can be heard: A, B.
fn has_sound(app: &App) -> (bool, bool) {
    let has = |c: Option<&crate::app::ClipState>| {
        c.and_then(|c| c.shared.movie.as_ref()).map(|m| m.audio.is_some()).unwrap_or(false)
    };
    (has(app.a.as_ref()), has(app.b.as_ref()) && app.b_active())
}

/// Sound controls shown: with the A / B choice (`true`), or for a single track.
fn audio_slots(app: &App) -> Option<bool> {
    let (a, b) = has_sound(app);
    (a || b).then_some(a && b)
}

/// Sound: A or B track, on / off, volume (only if a loaded media has sound). Laid out from the right.
fn audio_controls(app: &mut App, ui: &mut egui::Ui) {
    let (ha, hb) = has_sound(app);
    if !ha && !hb {
        return;
    }
    let mut tip = crate::i18n::tr("Son du média : clic pour couper / remettre").to_string();
    if !app.audio.out.ok {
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
    ui.spacing_mut().item_spacing.x = 6.0;
    // low on room: a shorter volume slider, then none
    let w = ui.available_width() - if ha && hb { 100.0 } else { 44.0 };
    if w >= 30.0 {
        let r = theme::slider(ui, &mut app.audio.volume, 0.0..=1.0, w.min(84.0), None);
        let r = r.tip(crate::i18n::tr("Volume"));
        if r.drag_stopped() || r.clicked() {
            app.settings.set("audio/volume", app.audio.volume as f64);
        }
    }
    let kind = if app.audio.on { "speaker" } else { "speaker_off" };
    if icons::Button::new(kind, [28.0, 28.0], 17.0).tip(&tip).show(ui).clicked() {
        app.audio.on = !app.audio.on;
        app.settings.set("audio/on", app.audio.on);
    }
    if ha && hb {
        let cur = if app.audio.src == 2 { "B" } else { "A" };
        ui.spacing_mut().interact_size.y = 24.0;
        ui.spacing_mut().button_padding = vec2(9.0, 2.0);
        theme::combo("audio_src")
            .selected_text(cur)
            .width(50.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.audio.src, 1, "A");
                ui.selectable_value(&mut app.audio.src, 2, "B");
            })
            .response
            .tip(crate::i18n::tr("Piste son jouée : celle de A ou celle de B"));
    } else {
        app.audio.src = if hb && !ha { 2 } else { 1 };
    }
}

/// Cache and memory at the far right; loading speed, real frame rate and missing frames on a smaller line below.
fn status(app: &App, ui: &mut egui::Ui, room: f32) {
    // nothing readable would be left of the text
    if room < 50.0 {
        return;
    }
    let (extra, main, tip) = status_text(app);
    let line = |ui: &egui::Ui, t: &str, size: f32, w: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(t.into(), FontId::proportional(size), theme::TX3);
        job.wrap = egui::text::TextWrapping::truncate_at_width(w);
        ui.painter().layout_job(job)
    };
    let g = line(ui, &main, 13.0, room);
    let gy = g.size().y;
    if extra.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(g.size().x, ROW_H), Sense::hover());
        ui.painter().galley(pos2(r.left(), r.center().y - gy / 2.0), g, theme::TX3);
        return;
    }
    let e = line(ui, &extra, 11.5, room.min(270.0));
    // by steps: the sound controls beside don't follow every digit
    let w = ((g.size().x.max(e.size().x) / 24.0).ceil() * 24.0).min(room);
    let (r, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::hover());
    let y = r.center().y - (gy + e.size().y) / 2.0;
    ui.painter().galley(pos2(r.right() - g.size().x, y), g, theme::TX3);
    ui.painter().galley(pos2(r.right() - e.size().x, y + gy), e, theme::TX3);
    let tip = [extra, tip].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
    resp.tip(tip);
}

pub(super) fn status_text(app: &App) -> (String, String, String) {
    if !app.has_media() {
        return (String::new(), String::new(), String::new());
    }
    let used = app.cache.used_bytes() as f64 / (1u64 << 30) as f64;
    let tot = app.cache.budget_mb() as f64 / 1024.0;
    let n = if app.asm.on { app.asm.cached_count } else { app.timeline.cached_count };
    // memory always stays on the far right: variable info (loading, missing) comes before
    let mut parts: Vec<String> = Vec::new();
    let mut tip = String::new();
    if let Some(tp) = app.cache.throughput() {
        parts.push(crate::tf!("chargement {:.1} img/s, {:.0} Mo/s", "loading {:.1} img/s, {:.0} MB/s", tp.0, tp.1));
        tip = crate::tf!("Moyenne sur 3 s : lecture + décodage {:.0} ms/image\n({} lecteurs en parallèle). Détail : Cache > Diagnostic de vitesse.", "3 s average: read + decode {:.0} ms/image\n({} parallel readers). Details: Cache > Speed diagnostic.", tp.2, app.cache.n_workers);
    }
    // cache held below its size: the machine lacks memory (or the sound tracks take part of it)
    let limit = app.cache.limit_bytes() as f64 / (1u64 << 30) as f64;
    if limit < tot * 0.95 {
        parts.push(crate::tf!(
            "cache limité à {limit:.1} Go (mémoire de la machine, son)",
            "cache limited to {limit:.1} GB (machine memory, sound)"
        ));
    }
    let miss = app.a.as_ref().map(|a| a.shared.bad_frames()).unwrap_or_default();
    if !miss.is_empty() {
        parts.push(crate::tf!("⚠ {} manquante(s)", "⚠ {} missing", miss.len()));
    }
    let (first, last) = app.pos_range();
    let right =
        crate::tf!("cache {n}/{} · {used:.1}/{tot:.0} Go", "cache {n}/{} · {used:.1}/{tot:.0} GB", last - first + 1);
    (parts.join(" · "), right, tip)
}
