//! Settings of a shot of the edit, opened by a double-click on it: time (slip, speed) and picture (position, scale).

use super::theme::Tip as _;
use super::*;
use crate::app::shot_name;
use crate::edit::{Item, SCALES, SPEEDS};
use crate::i18n::tr;

pub(super) fn window(app: &mut App, ctx: &egui::Context) {
    let Some(it) = app.asm.window.filter(|_| app.asm.on).and_then(|id| app.asm.edit.get(id)).cloned() else { return };
    let title = shot_name(&it.source).to_string();
    if app.asm.window_ask {
        // the timeline places it at the next frame
        return ctx.request_repaint();
    }
    let win = OsWindow::new("assemble_shot", &title, vec2(330.0, 253.0), vec2(330.0, 200.0))
        .fit()
        .over(app.asm.window_at)
        .icon("sliders-horizontal");
    if !win.show(ctx, |ui| body(app, ui, &it)) {
        app.asm.window = None;
    }
}

/// One line: name, fields, a word on the value, and what puts it back.
fn row(ui: &mut egui::Ui, name: &str, changed: bool, note: &str, fields: impl FnOnce(&mut egui::Ui)) -> bool {
    ui.horizontal(|ui| {
        ui.set_height(theme::H);
        theme::name(ui, name, 70.0);
        fields(ui);
        theme::hint(ui, note);
        let mut reset = false;
        right(ui, |ui| {
            if changed {
                let b = icons::Button::new("reset", vec2(22.0, 22.0), 14.0).tip(tr("Revenir à la valeur par défaut"));
                reset = b.show(ui).clicked();
            }
        });
        reset
    })
    .inner
}

fn body(app: &mut App, ui: &mut egui::Ui, it: &Item) {
    let mut new = it.clone();
    // a field dragged or typed: the edit follows, in one step to undo
    let mut held = false;
    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
    let mut field = |ui: &mut egui::Ui, w: f32, v: egui::DragValue<'_>, tip: &str| {
        let r = theme::num(ui, w, v.clamp_existing_to_range(false).update_while_editing(false));
        held |= r.dragged();
        r.tip(tip);
    };
    theme::dim(ui, app.asm_clip(it.id).map(|c| c.label()).unwrap_or_else(|| it.source.name.clone()));
    ui.add_space(4.0);
    theme::title(ui, tr("Transform"));
    let pos = row(ui, "Position", it.pos != [0.0; 2], "", |ui| {
        for (i, tip) in [(0, "Vers la droite, en pixels du montage"), (1, "Vers le bas, en pixels du montage")] {
            field(ui, 64.0, egui::DragValue::new(&mut new.pos[i]).speed(1.0).max_decimals(1), tr(tip));
        }
    });
    let scale = row(ui, tr("Échelle"), it.scale != 100.0, "", |ui| {
        let v = egui::DragValue::new(&mut new.scale).range(SCALES).speed(0.2).max_decimals(1).suffix(" %");
        field(ui, 80.0, v, tr("100 % : aussi grand que possible dans l'image du montage"));
    });
    ui.add_space(6.0);
    theme::title(ui, tr("Temps"));
    let (before, after) = it.handles();
    let note = crate::tf!("{before} avant, {after} après", "{before} before, {after} after");
    let slip = row(ui, "Slip", it.slip != 0, &note, |ui| {
        let (lo, hi) = (it.first - it.cut_in, it.last - it.cut_out);
        let v = egui::DragValue::new(&mut new.slip).range(lo.min(0)..=hi.max(0)).speed(0.2);
        field(ui, 64.0, v, tr("Montre d'autres images du média, à la même place et pour la même durée"));
    });
    let n = it.len();
    let note = crate::tf!("dure {n} images", "lasts {n} frames");
    let speed = row(ui, tr("Vitesse"), it.speed != 100.0, &note, |ui| {
        let v = egui::DragValue::new(&mut new.speed)
            .range(-SPEEDS.end()..=*SPEEDS.end())
            .speed(0.5)
            .max_decimals(2)
            .suffix(" %");
        let tip = "Le shot garde son début et change de durée ; les autres ne bougent pas.\nValeur négative : il se lit à l'envers (-100 %)";
        field(ui, 80.0, v, tr(tip));
    });
    let d = Item::default();
    if slip {
        new.slip = d.slip;
    }
    if speed {
        new.speed = d.speed;
    }
    if pos {
        new.pos = d.pos;
    }
    if scale {
        new.scale = d.scale;
    }
    let id = it.id;
    let set = move |e: &mut crate::edit::Edit| {
        e.set_speed(id, new.speed);
        if let Some(i) = e.get_mut(id) {
            i.set_slip(new.slip);
            (i.pos, i.scale) = (new.pos, new.scale);
        }
    };
    if held {
        if app.asm.drag.is_none() {
            app.asm_drag_start(crate::app::Dragged::Settings(id), 0.0, (0.0, 0.0));
        }
        app.asm_drag_to(set, |_| None);
    } else if app.asm.drag.as_ref().is_some_and(|d| d.what == crate::app::Dragged::Settings(id)) {
        app.asm_drag_to(set, |_| None);
        app.asm_drag_end();
    } else if new != *it {
        app.asm_edit(set);
    }
}
