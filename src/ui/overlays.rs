//! Info, metadata and color correction windows opened from the toolbar.

use super::theme::Tip as _;
use super::*;

/// Widths of a two-column list (names, values) no wider than `max` with its spacing: that of its longest texts, so
/// that the window ends where the lines end. `heads`: titles above the list.
fn list_widths<'a>(ui: &egui::Ui, max: f32, heads: f32, rows: impl Iterator<Item = (&'a str, &'a str)>) -> (f32, f32) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let width = |t: &str| ui.painter().layout_no_wrap(t.into(), font.clone(), theme::TX).size().x.ceil();
    let (mut l, mut v) = (0f32, 0f32);
    for (name, val) in rows {
        (l, v) = (l.max(width(name)), v.max(width(val)));
    }
    (l, v.max(heads - l - LIST_GAP).max(l).min(max - l - LIST_GAP))
}
const LIST_GAP: f32 = 14.0;

/// Value of a list, as wide as its column.
fn list_value(ui: &mut egui::Ui, w: f32, val: &str) {
    ui.horizontal(|ui| {
        ui.set_width(w);
        ui.add(egui::Label::new(val).wrap());
    });
}

/// Full metadata window (same style as the general info).
pub(super) fn meta_overlay(app: &mut App, ctx: &egui::Context, btn: Rect) {
    let slots: Vec<usize> = [0usize, 1]
        .into_iter()
        .filter(|w| if *w == 0 { app.a.is_some() } else { app.b.is_some() && app.b_active() })
        .collect();
    let data: Vec<(usize, Option<(std::path::PathBuf, Arc<Vec<(String, String)>>)>)> =
        slots.iter().map(|&w| (w, app.slot_metadata(w))).collect();
    // fixed height (≈ 80 % of the window): with lots of metadata, the scroll bar stays usable.
    // Anchored at the top: an anchor centered on the button let egui shrink the area to 2-3 lines.
    let scr = ctx.content_rect();
    let h = (scr.height() * 0.8 - 70.0).clamp(160.0, 1400.0);
    let top = (btn.center().y - h / 2.0 - 12.0).clamp(scr.top() + 8.0, (scr.bottom() - h - 32.0).max(scr.top() + 8.0));
    egui::Area::new(egui::Id::unique("media_meta"))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(pos2(btn.left() - 6.0, top))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(12).show(ui, |ui| {
                ui.set_max_width(640.0);
                if data.is_empty() {
                    ui.label(crate::i18n::tr("Aucun média chargé"));
                    return;
                }
                let name =
                    |p: &std::path::Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let title = |t: String| RichText::new(t).color(Color32::WHITE).strong();
                let head = |p: &std::path::Path| {
                    let g = egui::WidgetText::from(title(name(p)));
                    g.into_galley(ui, None, f32::INFINITY, egui::TextStyle::Body).size().x + 28.0
                };
                let heads = data.iter().flat_map(|d| &d.1).map(|d| head(&d.0)).fold(0.0, f32::max);
                let rows = data.iter().flat_map(|d| &d.1).flat_map(|d| d.1.iter());
                let (lw, vw) = list_widths(ui, 640.0, heads, rows.map(|(l, v)| (l.as_str(), v.as_str())));
                ui.set_max_width(lw + LIST_GAP + vw);
                egui::ScrollArea::vertical().max_height(h).min_scrolled_height(h).show(ui, |ui| {
                    for (k, (w, d)) in data.iter().enumerate() {
                        if k > 0 {
                            ui.add_space(6.0);
                            ui.separator();
                        }
                        let Some((path, list)) = d else { continue };
                        ui.horizontal(|ui| {
                            theme::tag(ui, *w, 18.0);
                            ui.label(title(name(path)));
                        });
                        if list.is_empty() {
                            ui.label(RichText::new(crate::i18n::tr("Aucune métadonnée lisible")).color(theme::TX3));
                            continue;
                        }
                        egui::Grid::new(("meta_grid", *w))
                            .num_columns(2)
                            .min_col_width(lw)
                            .spacing([LIST_GAP, 3.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for (l, val) in list.iter() {
                                    ui.label(RichText::new(l).color(theme::TX3));
                                    list_value(ui, vw, val);
                                    ui.end_row();
                                }
                            });
                    }
                });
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

/// Info lines of a media: (label, value).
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

/// Info window: transparent black background, attached left of the button.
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
        egui::Frame::popup(ui.style()).inner_margin(12).show(ui, |ui| {
            ui.set_max_width(520.0);
            if slots.is_empty() {
                ui.label(crate::i18n::tr("Aucun média chargé"));
                return;
            }
            let infos: Vec<_> = slots.iter().map(|w| (*w, media_info(app, *w))).collect();
            let rows = infos.iter().flat_map(|i| &i.1).map(|(l, v)| (*l, v.as_str()));
            let (lw, vw) = list_widths(ui, 520.0, 0.0, rows);
            ui.set_max_width(lw + LIST_GAP + vw);
            for (k, (w, info)) in infos.iter().enumerate() {
                if k > 0 {
                    ui.add_space(6.0);
                    ui.separator();
                }
                theme::tag(ui, *w, 18.0);
                egui::Grid::new(("info_grid", *w)).num_columns(2).min_col_width(lw).spacing([LIST_GAP, 3.0]).show(
                    ui,
                    |ui| {
                        for (l, val) in info {
                            ui.label(RichText::new(*l).color(theme::TX3));
                            list_value(ui, vw, val);
                            ui.end_row();
                        }
                    },
                );
            }
        });
    });
}
/// Colors offered for annotations (5 rows of 7).
const ANNOT_PALETTE: [u32; 35] = [
    0x000000, 0xFFFFFF, 0xD1D3D4, 0xA7A9AC, 0x808285, 0x58595B, 0x303133, //
    0xB31564, 0xE61B1B, 0xFF5500, 0xFFAA00, 0xFFCE00, 0xFFE600, 0xD4F500, //
    0xA2E61B, 0x26E600, 0x008055, 0x00E6B8, 0x00AACC, 0x004DE6, 0x3D00B8, //
    0x6600CC, 0x600080, 0xE600AC, 0xF7D7C4, 0xBB9167, 0x8E562E, 0x613D30, //
    0xFF80FF, 0xFF8A8A, 0xFFC680, 0xFFFF80, 0x80FF9E, 0x80D4FF, 0xB8B0FF,
];

fn rgb_hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Stroke of the annotations: a click on the color swatch opens a palette of preset colors and the width.
pub(super) fn stroke_button(app: &mut App, ui: &mut egui::Ui, size: Vec2) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.tip(crate::i18n::tr("Couleur et épaisseur du trait"));
    if resp.hovered() {
        ui.painter().rect_filled(rect, theme::R, theme::HOVER);
    }
    let swatch = Rect::from_center_size(rect.center(), vec2(20.0, 14.0));
    let edge = Stroke::new(1.0, Color32::from_white_alpha(50));
    ui.painter().rect(swatch, 3.0, app.annot.color, edge, egui::StrokeKind::Inside);
    egui::Popup::menu(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::RectAlign::LEFT_START)
        .show(|ui| {
            theme::title(ui, crate::i18n::tr("Couleurs"));
            ui.spacing_mut().item_spacing.y = 4.0;
            let cell = 26.0;
            for row in ANNOT_PALETTE.chunks(7) {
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
                        ui.painter().rect(r, 4.0, c, stroke, egui::StrokeKind::Inside);
                        if resp.clicked() {
                            app.annot.color = c;
                            ui.close();
                        }
                    }
                });
            }
            ui.add_space(2.0);
            // one row as wide as the palette: its field ends under the last column
            let row = 7.0 * cell + 6.0 * 4.0;
            ui.allocate_ui_with_layout(vec2(row, 26.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let v = egui::DragValue::new(&mut app.annot.pen_width).range(1.0..=30.0).speed(0.1).max_decimals(0);
                theme::num(ui, 50.0, v.suffix(" px"));
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    theme::dim(ui, crate::i18n::tr("Épaisseur"));
                    let w = ui.available_width();
                    theme::slider(ui, &mut app.annot.pen_width, 1.0..=30.0, w, None);
                });
            });
        });
}

/// "Delete all annotations" confirmation (trash menu).
pub(super) fn confirm_clear_all(app: &mut App, ctx: &egui::Context, btn: Rect) {
    let n = app.notes_count();
    let (question, kept) = if app.asm.on {
        (
            crate::tf!("Effacer les {n} note(s) du montage ?", "Delete the {n} note(s) of the edit?"),
            crate::i18n::tr(
                "Celles des shots sont aussi effacées dans Compare.\nLa note générale du montage est gardée.",
            ),
        )
    } else {
        (
            crate::tf!("Effacer les {n} note(s) de cette version ?", "Delete the {n} note(s) of this version?"),
            crate::i18n::tr("La note générale de la version est gardée."),
        )
    };
    egui::Area::new(egui::Id::unique("confirm_clear_all"))
        .order(egui::Order::Foreground)
        .pivot(Align2::RIGHT_CENTER)
        .fixed_pos(pos2(btn.left() - 6.0, btn.center().y))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(10).show(ui, |ui| {
                ui.label(RichText::new(question).color(Color32::WHITE));
                ui.label(RichText::new(kept).color(theme::TX3));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled_ui(n > 0, |ui| theme::danger(ui, crate::i18n::tr("Effacer tout"))).inner.clicked()
                    {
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
