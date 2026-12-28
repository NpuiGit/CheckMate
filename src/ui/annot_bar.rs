//! Annotation block of the right-hand toolbar: drawing tools, stroke and the "…" menu.

use super::*;
use crate::i18n::tr;

/// Height of the block for buttons of side `s`.
pub(super) fn height(s: f32) -> f32 {
    11.0 + 6.0 * s
}

pub(super) fn show(app: &mut App, ui: &mut egui::Ui, s: Vec2, loaded: bool) {
    let tip = app.hotkeys.tip(tr("Naviguer"), &HK_LEAVE);
    if icons::button(ui, "hand", s, app.annot.tool.is_none(), &tip).clicked() {
        app.annot.tool = None;
    }
    if !loaded {
        ui.disable();
    }
    // tool button tip: label and shortcut, both from the tool's action
    let tool_tip = |t: &str| tool_hotkey(t).map(|a| app.hotkeys.tip(tr(a.label), a)).unwrap_or_default();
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
    stroke_button(app, ui, vec2(s.x, s.y - 6.0));
    more_button(app, ui, s);
}

/// Everything used less often; lit while the annotations are hidden.
fn more_button(app: &mut App, ui: &mut egui::Ui, s: Vec2) {
    let hidden = !app.annot.show;
    let tip = if hidden {
        tr("Annotations masquées : les afficher, ou autres actions")
    } else {
        tr("Autres actions sur les annotations")
    };
    let r = tool("dots-three-bold", s).on(hidden).tip(tip).show(ui);
    let keys = [&HK_UNDO, &HK_PREV_ANNOTATED, &HK_NEXT_ANNOTATED].map(|a| app.hotkeys.text(a));
    egui::Popup::menu(&r).align(egui::RectAlign::LEFT_START).gap(8.0).show(|ui| {
        theme::menu(ui, 230.0);
        if theme::item(ui, "undo", tr(HK_UNDO.label), &keys[0]).clicked() {
            app.undo_shape();
        }
        let (icon, text) =
            if hidden { ("eye", tr("Afficher les annotations")) } else { ("eye-slash", tr("Masquer les annotations")) };
        if theme::item(ui, icon, text, "").clicked() {
            app.annot.show = hidden;
        }
        theme::menu_line(ui);
        if theme::item(ui, "prev", tr(HK_PREV_ANNOTATED.label), &keys[1]).clicked() {
            app.jump_annot(-1);
        }
        if theme::item(ui, "next", tr(HK_NEXT_ANNOTATED.label), &keys[2]).clicked() {
            app.jump_annot(1);
        }
        theme::menu_line(ui);
        if theme::item(ui, "trash", tr("Effacer les annotations de cette frame"), "").clicked() {
            app.clear_shapes();
        }
        if theme::item(ui, "trash_all", tr("Effacer toutes les annotations"), "").clicked() {
            app.annot.confirm_clear_all = true;
        }
    });
    if app.annot.confirm_clear_all {
        confirm_clear_all(app, ui.ctx(), r.rect);
    }
}
