//! Playback bar, sound and status text.

use super::*;

// ====================================================================== playback bar
pub(super) fn transport(app: &mut App, ui: &mut egui::Ui) {
    match app.timeline.ui(ui) {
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
            if app.play.playing { "pause" } else { "play" },
            vec2(38.0, 24.0),
            app.play.playing,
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
        ui.label("fps");
        let r = ui.add(egui::TextEdit::singleline(&mut app.play.fps_text).desired_width(50.0));
        if r.changed() {
            app.play.clock = std::time::Instant::now();
            app.play.shown = 0;
        }
        egui::ComboBox::from_id_salt("fps_presets").selected_text("").width(14.0).show_ui(ui, |ui| {
            for v in ["23.976", "24", "25", "30", "50", "60"] {
                if ui.selectable_label(app.play.fps_text == v, v).clicked() {
                    app.play.fps_text = v.into();
                    app.settings.set("fps", v);
                }
            }
        });
        let mut f = app.play.frame;
        if ui.add(egui::DragValue::new(&mut f).speed(0.3)).on_hover_text(crate::i18n::tr("Numéro de frame")).changed()
        {
            app.set_frame(f);
        }
        range_fields(app, ui);
        loop_mode_menu(app, ui);
        scenes_button(app, ui);
        audio_controls(app, ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // cache + memory always whole and on the far right; the rest is truncated if room runs out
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

/// In and out points: two fields, always there (the first and last frames in grey without a point), and "✕" to clear.
fn range_fields(app: &mut App, ui: &mut egui::Ui) {
    const RANGE_C: Color32 = Color32::from_rgb(150, 150, 220);
    let set = app.play.inp.is_some() || app.play.out.is_some();
    let grey = Color32::from_gray(125);
    let edge = if set { RANGE_C } else { Color32::from_gray(65) };
    let frame =
        egui::Frame::NONE.stroke(Stroke::new(1.0, edge)).corner_radius(4).inner_margin(egui::Margin::symmetric(6, 1));
    let (first, last) = (app.play.first, app.play.last);
    let loaded = app.a.is_some();
    frame.show(ui, |ui| {
        ui.add_enabled_ui(loaded, |ui| {
            for out in [false, true] {
                let (label, point, all, key) = if out {
                    ("Out", app.play.out, last, &HK_SET_OUT)
                } else {
                    ("In", app.play.inp, first, &HK_SET_IN)
                };
                ui.label(RichText::new(label).small().color(if point.is_some() { RANGE_C } else { grey }));
                let mut f = point.unwrap_or(all);
                let r = ui
                    .scope(|ui| {
                        if point.is_none() {
                            ui.visuals_mut().widgets.inactive.fg_stroke.color = grey;
                        }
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
                let r = r.on_hover_text(app.hotkeys.tip(tip, key));
                if r.changed() {
                    if r.dragged() {
                        // stopped by the other point; typed, it replaces it
                        f = if out { f.max(app.lo()) } else { f.min(app.hi()) };
                    }
                    app.edit_range(out, f);
                }
            }
            let tip = app.hotkeys.tip(crate::i18n::tr("Effacer in / out"), &HK_CLEAR_IN_OUT);
            if ui.add_enabled(set, egui::Button::new("✕").small()).on_hover_text(tip).clicked() {
                app.clear_in_out();
            }
        });
    });
}

/// Playback mode (no loop, loop, ping-pong): an icon button showing the current mode; a click opens the three
/// icons stacked, as a menu.
fn loop_mode_menu(app: &mut App, ui: &mut egui::Ui) {
    const ICONS: [&str; 3] = ["loop_once", "loop", "pingpong"];
    let tips = [
        crate::i18n::tr("Pas de boucle : s'arrêter à la fin"),
        crate::i18n::tr("Boucle : reprendre au début"),
        crate::i18n::tr("Ping-pong : aller-retour"),
    ];
    let cur = (app.play.loop_mode as usize).min(2);
    let s = vec2(30.0, 24.0);
    let resp = icons::button(
        ui,
        ICONS[cur],
        s,
        false,
        crate::i18n::tr("Mode de lecture : s'arrêter à la fin, reprendre au début, ou aller-retour"),
    );
    let mut pick = None;
    egui::Popup::menu(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::RectAlign::TOP_START)
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for (i, kind) in ICONS.iter().enumerate() {
                if icons::button(ui, kind, s, i == cur, tips[i]).clicked() {
                    pick = Some(i);
                    ui.close();
                }
            }
        });
    if let Some(lm) = pick.filter(|&lm| lm != cur) {
        app.play.loop_mode = lm as u8;
        app.play.dir = 1;
        app.settings.set("play/loop_mode", lm as i64);
    }
}

/// Sound: on / off, A or B track, volume (only if a loaded media has sound).
pub(super) fn audio_controls(app: &mut App, ui: &mut egui::Ui) {
    let has = |c: Option<&crate::app::ClipState>| {
        c.and_then(|c| c.shared.movie.as_ref()).map(|m| m.audio.is_some()).unwrap_or(false)
    };
    let (ha, hb) = (has(app.a.as_ref()), has(app.b.as_ref()) && app.b_active());
    if !ha && !hb {
        return;
    }
    ui.separator();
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
    let h = ui.spacing().interact_size.y;
    if crate::icons::button(
        ui,
        if app.audio.on { "speaker" } else { "speaker_off" },
        egui::vec2(h + 12.0, h + 4.0),
        false,
        &tip,
    )
    .clicked()
    {
        app.audio.on = !app.audio.on;
        app.settings.set("audio/on", app.audio.on);
    }
    if ha && hb {
        let cur = if app.audio.src == 2 { "B" } else { "A" };
        egui::ComboBox::from_id_salt("audio_src")
            .selected_text(cur)
            .width(34.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.audio.src, 1, "A");
                ui.selectable_value(&mut app.audio.src, 2, "B");
            })
            .response
            .on_hover_text(crate::i18n::tr("Piste son jouée : celle de A ou celle de B"));
    } else {
        app.audio.src = if hb && !ha { 2 } else { 1 };
    }
    let r = ui
        .add(egui::Slider::new(&mut app.audio.volume, 0.0..=1.0).show_value(false))
        .on_hover_text(crate::i18n::tr("Volume"));
    if r.drag_stopped() || r.lost_focus() {
        app.settings.set("audio/volume", app.audio.volume as f64);
    }
    ui.separator();
}

pub(super) fn status_text(app: &App) -> (String, String, String) {
    if app.a.is_none() {
        return (String::new(), String::new(), String::new());
    }
    let used = app.cache.used_bytes() as f64 / (1u64 << 30) as f64;
    let tot = app.cache.budget_mb() as f64 / 1024.0;
    let n = app.timeline.cached_count;
    // memory always stays on the far right: variable info (loading, fps, missing) comes before
    let mut parts: Vec<String> = Vec::new();
    let mut tip = String::new();
    if let Some(tp) = app.cache.throughput() {
        parts.push(crate::tf!("chargement {:.1} img/s, {:.0} Mo/s", "loading {:.1} img/s, {:.0} MB/s", tp.0, tp.1));
        tip = crate::tf!("Moyenne sur 3 s : lecture + décodage {:.0} ms/image\n({} lecteurs en parallèle). Détail : Cache > Diagnostic de vitesse.", "3 s average: read + decode {:.0} ms/image\n({} parallel readers). Details: Cache > Speed diagnostic.", tp.2, app.cache.n_workers);
    }
    if app.play.playing {
        parts.push(format!(
            "{:.1} fps{}",
            app.play.real_fps,
            if app.play.waiting { crate::i18n::tr("  (attente)") } else { "" }
        ));
    }
    // cache held below its size: the machine lacks memory (or the sound tracks take part of it)
    let limit = app.cache.limit_bytes() as f64 / (1u64 << 30) as f64;
    if limit < tot * 0.95 {
        parts.push(crate::tf!(
            "cache limité à {limit:.1} Go (mémoire de la machine, son)",
            "cache limited to {limit:.1} GB (machine memory, sound)"
        ));
    }
    let miss = app.a.as_ref().unwrap().shared.bad_frames();
    if !miss.is_empty() {
        parts.push(crate::tf!("⚠ {} manquante(s)", "⚠ {} missing", miss.len()));
    }
    let right = crate::tf!(
        "cache {n}/{}  ·  {used:.1}/{tot:.0} Go",
        "cache {n}/{}  ·  {used:.1}/{tot:.0} GB",
        app.play.last - app.play.first + 1
    );
    (parts.join("  ·  "), right, tip)
}
