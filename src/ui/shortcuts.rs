//! Keyboard shortcuts: dispatch of the actions declared to the hotkey manager (`app/hotkeys.rs`), and
//! the Shortcuts tab of the settings, where they are rebound.

use super::*;
use crate::app::{normalize, refusal, shortcut_text, Action, Group, Hotkeys, Scope};
use egui::{Event, Key, KeyboardShortcut, Modifiers};

// ====================================================================== shortcuts
pub(super) fn shortcuts(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    // a shortcut being recorded in the settings mustn't also run its action
    if app.settings_win.as_ref().is_some_and(|w| w.shortcuts.recording.is_some()) {
        return;
    }
    Hotkeys::dispatch(app, &ctx, Scope::Always);
    if ctx.egui_wants_keyboard_input() || app.annot.text_prompt.is_some() || app.settings_win.is_some() {
        return;
    }
    Hotkeys::dispatch(app, &ctx, Scope::Viewer);
}

// ====================================================================== settings tab
/// State of the Shortcuts tab of the settings.
#[derive(Default)]
pub struct ShortcutsTab {
    filter: String,
    /// shortcut being recorded: the action and the shortcut it replaces (`None`: one more)
    pub recording: Option<(Action, Option<KeyboardShortcut>)>,
    /// recorded shortcut already given to another action: waits for swap or cancel
    conflict: Option<Conflict>,
    /// why the last recorded shortcut was refused
    msg: String,
    /// "reset all" asks for confirmation
    confirm_reset: bool,
}

struct Conflict {
    action: Action,
    replaced: Option<KeyboardShortcut>,
    key: KeyboardShortcut,
    other: Action,
}

enum Captured {
    Cancel,
    Key(KeyboardShortcut),
}

/// Takes the keys pressed this frame out of the input (so no widget also handles them) and returns
/// the first one: Esc alone cancels; the clipboard events stand for Ctrl+C / X / V, as in dispatch.
fn capture(ctx: &egui::Context) -> Option<Captured> {
    ctx.input_mut(|i| {
        let mods = i.modifiers;
        let mut got = None;
        i.events.retain(|e| {
            let k = match e {
                Event::Key { key, pressed: true, repeat: false, modifiers, .. } => Some((*key, *modifiers)),
                Event::Copy => Some((Key::C, mods | Modifiers::COMMAND)),
                Event::Cut => Some((Key::X, mods | Modifiers::COMMAND)),
                Event::Paste(_) => Some((Key::V, mods | Modifiers::COMMAND)),
                Event::Key { .. } | Event::Text(_) => None,
                _ => return true,
            };
            if let (Some((key, m)), None) = (k, &got) {
                got = Some(if key == Key::Escape && m.is_none() {
                    Captured::Cancel
                } else {
                    Captured::Key(normalize(KeyboardShortcut::new(m, key)))
                });
            }
            false
        });
        got
    })
}

/// `keys` with `old` replaced by `new` (`old` `None`: `new` added at the end).
fn replaced(
    keys: &[KeyboardShortcut],
    old: Option<KeyboardShortcut>,
    new: Option<KeyboardShortcut>,
) -> Vec<KeyboardShortcut> {
    let mut v: Vec<_> = keys.to_vec();
    match (old.and_then(|o| v.iter().position(|k| *k == o)), new) {
        (Some(p), Some(n)) => v[p] = n,
        (Some(p), None) => {
            v.remove(p);
        }
        (None, Some(n)) => v.push(n),
        (None, None) => {}
    }
    v
}

impl ShortcutsTab {
    /// Applies a recorded shortcut, or keeps it waiting if another action has it.
    fn recorded(&mut self, app: &mut App, action: Action, old: Option<KeyboardShortcut>, key: KeyboardShortcut) {
        if let Some(why) = refusal(&action, &key) {
            self.msg = format!("{} : {}", shortcut_text(&key), crate::i18n::tr(why));
            return;
        }
        match app.hotkeys.owner(&key) {
            Some(o) if o.id == action.id => {}
            Some(other) => self.conflict = Some(Conflict { action, replaced: old, key, other }),
            None => set(app, &action, replaced(app.hotkeys.keys(&action), old, Some(key))),
        }
    }

    /// The conflicting action gets the replaced shortcut (when it can take it), the action gets the new one.
    fn swap(app: &mut App, c: &Conflict) {
        let give_back = c.replaced.filter(|r| refusal(&c.other, r).is_none());
        let other = replaced(app.hotkeys.keys(&c.other), Some(c.key), give_back);
        let mine = replaced(app.hotkeys.keys(&c.action), c.replaced, Some(c.key));
        set(app, &c.action, mine);
        set(app, &c.other, other);
    }
}

/// New shortcuts of an action, saved at once.
fn set(app: &mut App, a: &Action, keys: Vec<KeyboardShortcut>) {
    app.hotkeys.set_keys(a, &keys);
    app.hotkeys.save(&mut app.settings);
    app.settings.save();
}

fn tr(s: &'static str) -> &'static str {
    crate::i18n::tr(s)
}

/// Settings > Shortcuts.
pub(crate) fn settings_tab(app: &mut App, t: &mut ShortcutsTab, ui: &mut egui::Ui) {
    if let Some((action, old)) = t.recording {
        match capture(ui.ctx()) {
            Some(Captured::Cancel) => t.recording = None,
            Some(Captured::Key(k)) => {
                t.recording = None;
                t.recorded(app, action, old, k);
            }
            None => {}
        }
    }
    let dim = Color32::from_gray(185);
    ui.label(
        RichText::new(tr(
            "Cliquez un raccourci puis appuyez sur la nouvelle combinaison (Échap annule). + en ajoute un, ✕ le retire. Les raccourcis modifiés sont en jaune.",
        ))
        .color(dim),
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label("🔍");
        ui.add(egui::TextEdit::singleline(&mut t.filter).hint_text(tr("Rechercher")).desired_width(240.0));
        ui.add_space(16.0);
        if t.confirm_reset {
            ui.label(tr("Rétablir tous les raccourcis par défaut ?"));
            if ui.button(tr("Rétablir")).clicked() {
                app.hotkeys.reset_all();
                app.hotkeys.save(&mut app.settings);
                app.settings.save();
                t.confirm_reset = false;
            }
            if ui.button(tr("Annuler")).clicked() {
                t.confirm_reset = false;
            }
        } else if ui.add_enabled(app.hotkeys.any_custom(), egui::Button::new(tr("Tout rétablir par défaut"))).clicked()
        {
            t.confirm_reset = true;
        }
    });
    if let Some(c) = &t.conflict {
        let mut done = false;
        ui.add_space(6.0);
        egui::Frame::group(ui.style()).fill(Color32::from_rgb(70, 55, 20)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "{} {} « {} ».",
                    shortcut_text(&c.key),
                    tr("est déjà utilisé par"),
                    tr(c.other.label)
                ));
                let swap = if c.replaced.is_some_and(|r| refusal(&c.other, &r).is_none()) {
                    "Échanger"
                } else {
                    "Réattribuer"
                };
                if ui.button(tr(swap)).clicked() {
                    ShortcutsTab::swap(app, c);
                    done = true;
                }
                if ui.button(tr("Annuler")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    done = true;
                }
            });
        });
        if done {
            t.conflict = None;
        }
    }
    if !t.msg.is_empty() {
        ui.add_space(6.0);
        ui.colored_label(Color32::from_rgb(230, 160, 90), &t.msg);
    }
    ui.add_space(8.0);
    let filter = t.filter.trim().to_lowercase();
    let busy = t.conflict.is_some();
    for g in Group::ALL {
        let actions: Vec<Action> = app
            .hotkeys
            .actions()
            .iter()
            .filter(|a| a.group == g)
            .filter(|a| {
                filter.is_empty()
                    || tr(a.label).to_lowercase().contains(&filter)
                    || app.hotkeys.text(a).to_lowercase().contains(&filter)
            })
            .copied()
            .collect();
        if actions.is_empty() {
            continue;
        }
        ui.add_space(6.0);
        ui.label(RichText::new(tr(g.title())).strong().size(15.0));
        egui::Grid::new(("shortcuts_grid", g.title())).num_columns(3).spacing([16.0, 6.0]).striped(true).show(
            ui,
            |ui| {
                for a in actions {
                    action_row(app, t, ui, a, busy);
                    ui.end_row();
                }
            },
        );
    }
}

fn action_row(app: &mut App, t: &mut ShortcutsTab, ui: &mut egui::Ui, a: Action, busy: bool) {
    let custom = app.hotkeys.is_custom(&a);
    let label = RichText::new(tr(a.label));
    ui.add_sized(
        [340.0, 20.0],
        egui::Label::new(if custom { label.color(Color32::from_rgb(235, 200, 90)) } else { label }).truncate(),
    );
    let keys = app.hotkeys.keys(&a).to_vec();
    let recording = t.recording;
    let rec = |old: Option<KeyboardShortcut>| recording.is_some_and(|(r, o)| r.id == a.id && o == old);
    let waiting = RichText::new(tr("Appuyez sur une touche…")).color(Color32::from_rgb(120, 190, 255));
    ui.horizontal(|ui| {
        for k in &keys {
            let text = if rec(Some(*k)) { waiting.clone() } else { RichText::new(shortcut_text(k)).monospace() };
            if ui.add_enabled(!busy, egui::Button::new(text)).on_hover_text(tr("Cliquez pour changer")).clicked() {
                t.msg.clear();
                t.recording = Some((a, Some(*k)));
            }
            if ui
                .add_enabled(!busy, egui::Button::new("✕").small().frame(false))
                .on_hover_text(tr("Retirer ce raccourci"))
                .clicked()
            {
                t.recording = None;
                set(app, &a, replaced(&keys, Some(*k), None));
            }
        }
        if rec(None) {
            ui.add_enabled(!busy, egui::Button::new(waiting.clone()));
        } else if ui.add_enabled(!busy, egui::Button::new("+")).on_hover_text(tr("Ajouter un raccourci")).clicked() {
            t.msg.clear();
            t.recording = Some((a, None));
        }
    });
    if ui
        .add_enabled(custom && !busy, egui::Button::new("↺").small())
        .on_hover_text(tr("Rétablir le raccourci par défaut"))
        .clicked()
    {
        t.recording = None;
        app.hotkeys.reset(&a);
        app.hotkeys.save(&mut app.settings);
        app.settings.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{ctrl, ctrl_shift, plain};

    fn captured(events: Vec<Event>, modifiers: Modifiers) -> Option<Result<KeyboardShortcut, ()>> {
        let ctx = egui::Context::default();
        let mut got = None;
        let mut events = events;
        events.insert(0, Event::ModifiersChanged(modifiers));
        let mut out = ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            got = capture(ui.ctx()).map(|c| match c {
                Captured::Key(k) => Ok(k),
                Captured::Cancel => Err(()),
            });
        });
        out.textures_delta.clear();
        got
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn capture_keys() {
        assert_eq!(captured(vec![], Modifiers::NONE), None);
        assert_eq!(captured(vec![key(Key::Escape, Modifiers::NONE)], Modifiers::NONE), Some(Err(())));
        assert_eq!(captured(vec![key(Key::J, Modifiers::NONE)], Modifiers::NONE), Some(Ok(plain(Key::J))));
        // Windows: Ctrl sets ctrl and command
        let win_ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        assert_eq!(captured(vec![key(Key::Z, win_ctrl)], win_ctrl), Some(Ok(ctrl(Key::Z))));
        assert_eq!(captured(vec![Event::Copy], win_ctrl | Modifiers::SHIFT), Some(Ok(ctrl_shift(Key::C))));
        assert_eq!(captured(vec![Event::Paste("x".into())], win_ctrl), Some(Ok(ctrl(Key::V))));
        // repeats and releases don't count
        let release =
            Event::Key { key: Key::K, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE };
        assert_eq!(captured(vec![release], Modifiers::NONE), None);
    }

    #[test]
    fn replaced_keys() {
        let ks = [plain(Key::A), plain(Key::B)];
        assert_eq!(replaced(&ks, Some(plain(Key::A)), Some(plain(Key::C))), vec![plain(Key::C), plain(Key::B)]);
        assert_eq!(replaced(&ks, Some(plain(Key::B)), None), vec![plain(Key::A)]);
        assert_eq!(replaced(&ks, None, Some(plain(Key::C))), vec![plain(Key::A), plain(Key::B), plain(Key::C)]);
    }
}
