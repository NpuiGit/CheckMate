//! Fenêtres d'infos, de métadonnées et de correction couleur ouvertes depuis la barre d'outils.

use super::*;

/// Fenêtre des métadonnées complètes (même style que les infos générales).
pub(super) fn meta_overlay(app: &mut App, ctx: &egui::Context, btn: Rect) {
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

/// Fenêtre de correction couleur (même style que les infos générales), à gauche du bouton.
pub(super) fn cc_overlay(app: &mut App, ctx: &egui::Context, btn: Rect) {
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
                                ui.checkbox(&mut app.cc.slots[w], RichText::new(tag).color(col).strong()).changed();
                        }
                    });
                    ui.add_space(4.0);
                    let g = &mut app.cc.grade;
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
                    let neutral = app.cc.grade.is_identity();
                    if ui
                        .add_enabled(!neutral, egui::Button::new(crate::i18n::tr("Réinitialiser tout")))
                        .on_hover_text(crate::i18n::tr("Remet toutes les valeurs par défaut"))
                        .clicked()
                    {
                        app.cc.grade = crate::color::Grade::default();
                        changed = true;
                    }
                    if changed {
                        app.save_cc();
                    }
                });
        });
}

pub(super) fn human_size(b: u64) -> String {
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
pub(super) fn media_info(app: &App, which: usize) -> Vec<(&'static str, String)> {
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
    let size = app.view.shown[which]
        .as_ref()
        .map(|f| (f.w, f.h))
        .or(*c.shared.size.lock())
        .or(movie.map(|m| (m.width, m.height)));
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
                let st = match app.audio.tracks.get(&c.shared.uid) {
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
        if let Some(f) = app.view.shown[which].as_ref() {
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
pub(super) fn info_overlay(app: &mut App, ctx: &egui::Context, btn: Rect) {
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
pub(super) fn color_palette_button(app: &mut App, ui: &mut egui::Ui) {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 18.0), Sense::click());
    let resp = resp.on_hover_text(crate::i18n::tr("Couleur des annotations"));
    ui.painter().rect(rect, 3.0, app.annot.color, Stroke::new(1.0, Color32::from_gray(90)), egui::StrokeKind::Inside);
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
                        let cur = app.annot.color == c;
                        let stroke = if cur {
                            Stroke::new(2.0, Color32::WHITE)
                        } else if resp.hovered() {
                            Stroke::new(1.5, Color32::from_gray(200))
                        } else {
                            Stroke::new(1.0, Color32::from_gray(70))
                        };
                        ui.painter().rect(r, 2.0, c, stroke, egui::StrokeKind::Inside);
                        if resp.clicked() {
                            app.annot.color = c;
                            ui.close();
                        }
                    }
                });
            }
        });
}

/// Confirmation de « Effacer toutes les annotations » (menu de la corbeille).
pub(super) fn confirm_clear_all(app: &mut App, ctx: &egui::Context, btn: Rect) {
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
                        app.annot.confirm_clear_all = false;
                    }
                    if ui.button(crate::i18n::tr("Annuler")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        app.annot.confirm_clear_all = false;
                    }
                });
            });
        });
}
