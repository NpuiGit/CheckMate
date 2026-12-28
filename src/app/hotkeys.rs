//! Hotkey manager.
//!
//! Actions declare themselves in the file of their topic: an [`Action`] const (identifier, label,
//! default shortcuts, handler) next to the code it drives, listed in that module's `ACTIONS`.
//! [`Hotkeys`] gathers every declaration ([`DECLARED`]), dispatches the keys pressed each frame and
//! gives the text of an action's shortcut to tooltips, menus and the help window, so a shortcut is
//! written in one place only.
//!
//! Adding a shortcut: declare an `Action` in the topic's file and add it to its `ACTIONS`; a module
//! that declares actions for the first time also goes in [`DECLARED`]. The tests check that ids are
//! unique, that no two actions share a shortcut and that every label is translated.

use super::*;
use egui::{Event, Key, KeyboardShortcut, Modifiers};

/// Every declared action, one list per topic. Order: help window and dispatch order within a frame.
const DECLARED: &[&[Action]] = &[
    playback::ACTIONS,
    view::ACTIONS,
    crop_mask::ACTIONS,
    probe::ACTIONS,
    compare::ACTIONS,
    assemble::ACTIONS,
    annot::ACTIONS,
    review::ACTIONS,
    session::ACTIONS,
];

/// Section of the help window an action is listed in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    Playback,
    View,
    Compare,
    Assemble,
    Annotations,
    General,
}

impl Group {
    /// Display order in the help window.
    pub const ALL: [Group; 6] =
        [Group::Playback, Group::View, Group::Compare, Group::Assemble, Group::Annotations, Group::General];

    /// French title (translate with `tr`).
    pub fn title(self) -> &'static str {
        match self {
            Group::Playback => "Lecture",
            Group::View => "Vue",
            Group::Compare => "Comparaison",
            Group::Assemble => "Assemble",
            Group::Annotations => "Annotations",
            Group::General => "Général",
        }
    }
}

/// When an action's shortcut is listened to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    /// Always, even while typing in a text field or with the settings window open.
    Always,
    /// Only when no text field has focus and no settings window / text prompt is open.
    Viewer,
}

/// An action that can be triggered from the keyboard.
#[derive(Clone, Copy)]
pub struct Action {
    /// Stable identifier, `topic.name`: names the action independently of its label
    /// (e.g. to store a custom shortcut).
    pub id: &'static str,
    pub group: Group,
    /// French label for the help window, translated with `tr` (`i18n/en/hotkeys.rs`).
    pub label: &'static str,
    /// Default shortcuts; the first one is shown in tooltips.
    pub keys: &'static [KeyboardShortcut],
    pub scope: Scope,
    pub run: fn(&mut App, &egui::Context),
}

impl Action {
    /// Action listened to in the viewer (the usual case); see [`Action::always`].
    pub const fn new(
        id: &'static str,
        group: Group,
        label: &'static str,
        keys: &'static [KeyboardShortcut],
        run: fn(&mut App, &egui::Context),
    ) -> Self {
        Action { id, group, label, keys, scope: Scope::Viewer, run }
    }

    /// Same action, listened to even while typing or with a window open.
    pub const fn always(self) -> Self {
        Action { scope: Scope::Always, ..self }
    }
}

const fn mods(command: bool, shift: bool, alt: bool) -> Modifiers {
    Modifiers { alt, ctrl: false, shift, mac_cmd: false, command }
}
/// Key alone.
pub const fn plain(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::NONE, k)
}
/// Ctrl + key (Cmd on macOS).
pub const fn ctrl(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(mods(true, false, false), k)
}
/// Ctrl + Shift + key.
pub const fn ctrl_shift(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(mods(true, true, false), k)
}
/// Shift + key.
pub const fn shift(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(mods(false, true, false), k)
}
/// Alt + key.
pub const fn alt(k: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(mods(false, false, true), k)
}

/// Number of modifiers: the most specific shortcuts are matched first.
fn specificity(k: &KeyboardShortcut) -> usize {
    let m = k.modifiers;
    (m.command || m.ctrl || m.mac_cmd) as usize + m.shift as usize + m.alt as usize
}

/// Text of a shortcut in the interface language, e.g. `Ctrl+Maj+C`, `Espace`, `←`.
pub fn shortcut_text(k: &KeyboardShortcut) -> String {
    let m = k.modifiers;
    let mut s = String::new();
    if m.command || m.ctrl || m.mac_cmd {
        s += "Ctrl+";
    }
    if m.alt {
        s += "Alt+";
    }
    if m.shift {
        s += crate::i18n::tr("Maj");
        s += "+";
    }
    s += match k.logical_key {
        Key::Space => crate::i18n::tr("Espace"),
        Key::Escape => crate::i18n::tr("Échap"),
        Key::Home => crate::i18n::tr("Début"),
        Key::End => crate::i18n::tr("Fin"),
        Key::ArrowLeft => "←",
        Key::ArrowRight => "→",
        Key::ArrowUp => "↑",
        Key::ArrowDown => "↓",
        other => other.symbol_or_name(),
    };
    s
}

/// The hotkey manager: current shortcut of each declared action, and dispatch.
pub struct Hotkeys {
    actions: Vec<Action>,
    /// current shortcuts, parallel to `actions` (the defaults for now)
    bindings: Vec<Vec<KeyboardShortcut>>,
    by_id: HashMap<&'static str, usize>,
    /// (shortcut, action index), most specific first: Ctrl+Shift+C is tried before Ctrl+C,
    /// Shift+→ before → (egui ignores extra Shift / Alt when matching)
    order: Vec<(KeyboardShortcut, usize)>,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self::from_actions(DECLARED.iter().flat_map(|l| l.iter().copied()).collect())
    }
}

impl Hotkeys {
    fn from_actions(actions: Vec<Action>) -> Self {
        let bindings: Vec<_> = actions.iter().map(|a| a.keys.to_vec()).collect();
        let by_id = actions.iter().enumerate().map(|(i, a)| (a.id, i)).collect();
        let mut order: Vec<_> =
            bindings.iter().enumerate().flat_map(|(i, ks)| ks.iter().map(move |k| (*k, i))).collect();
        order.sort_by_key(|(k, _)| std::cmp::Reverse(specificity(k)));
        Hotkeys { actions, bindings, by_id, order }
    }

    /// Every action, in declaration order.
    pub fn actions(&self) -> &[Action] {
        &self.actions
    }

    /// Current shortcuts of an action (empty if it has none or wasn't declared).
    pub fn keys(&self, a: &Action) -> &[KeyboardShortcut] {
        self.by_id.get(a.id).map(|&i| self.bindings[i].as_slice()).unwrap_or(&[])
    }

    /// Text of an action's shortcuts, e.g. `Ctrl+Z`, `F` (several: separated by ` / `; none: empty).
    pub fn text(&self, a: &Action) -> String {
        self.keys(a).iter().map(shortcut_text).collect::<Vec<_>>().join(" / ")
    }

    /// `label (shortcut)`, or the label alone if the action has no shortcut.
    pub fn tip(&self, label: &str, a: &Action) -> String {
        match self.text(a) {
            k if k.is_empty() => label.to_string(),
            k => format!("{label} ({k})"),
        }
    }

    /// Removes from the input the shortcuts of `scope` actions pressed this frame (so no widget also
    /// handles them) and returns the actions, in declaration order.
    pub fn take_pressed(&self, ctx: &egui::Context, scope: Scope) -> Vec<Action> {
        let mut hit = vec![false; self.actions.len()];
        ctx.input_mut(|i| {
            if scope == Scope::Viewer {
                // egui turns Ctrl+C into a Copy event, not a key: give it back as a key (no text field has
                // focus in this scope, the copy is ours); with Shift held it becomes Ctrl+Shift+C
                let m = i.modifiers | Modifiers::COMMAND;
                for e in i.events.iter_mut() {
                    if matches!(e, Event::Copy) {
                        *e = Event::Key { key: Key::C, physical_key: None, pressed: true, repeat: false, modifiers: m };
                    }
                }
            }
            for (k, idx) in &self.order {
                if self.actions[*idx].scope == scope && i.consume_shortcut(k) {
                    hit[*idx] = true;
                }
            }
        });
        self.actions.iter().zip(hit).filter(|(_, h)| *h).map(|(a, _)| *a).collect()
    }

    /// Runs the actions of `scope` whose shortcut was pressed this frame.
    pub fn dispatch(app: &mut App, ctx: &egui::Context, scope: Scope) {
        for a in app.hotkeys.take_pressed(ctx, scope) {
            (a.run)(app, ctx);
        }
    }

    /// Shortcuts given to several actions: (shortcut text, ids).
    #[cfg(test)]
    fn conflicts(&self) -> Vec<(String, Vec<&'static str>)> {
        let mut seen: Vec<(KeyboardShortcut, Vec<&'static str>)> = vec![];
        for (k, i) in &self.order {
            match seen.iter_mut().find(|(s, _)| s == k) {
                Some((_, ids)) => ids.push(self.actions[*i].id),
                None => seen.push((*k, vec![self.actions[*i].id])),
            }
        }
        seen.into_iter().filter(|(_, ids)| ids.len() > 1).map(|(k, ids)| (shortcut_text(&k), ids)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        let hk = Hotkeys::default();
        let mut ids: Vec<_> = hk.actions().iter().map(|a| a.id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n, "identifiant d'action en double");
    }

    #[test]
    fn no_shortcut_conflicts() {
        assert_eq!(Hotkeys::default().conflicts(), vec![]);
    }

    /// Labels and group titles go through `tr` via a variable: the i18n test doesn't see them.
    #[test]
    fn labels_are_translated() {
        let hk = Hotkeys::default();
        let mut missing: Vec<&str> = hk.actions().iter().map(|a| a.label).collect();
        missing.extend(Group::ALL.iter().map(|g| g.title()));
        missing.retain(|s| !crate::i18n::has_translation(s));
        assert!(missing.is_empty(), "libellés sans traduction anglaise : {missing:?}");
    }

    #[test]
    fn every_action_is_in_a_listed_group() {
        let hk = Hotkeys::default();
        assert!(hk.actions().iter().all(|a| Group::ALL.contains(&a.group)));
    }

    #[test]
    fn specific_shortcuts_are_tried_first() {
        let hk = Hotkeys::default();
        let pos = |k: KeyboardShortcut| hk.order.iter().position(|(s, _)| *s == k).unwrap();
        assert!(pos(ctrl_shift(Key::C)) < pos(ctrl(Key::C)));
        assert!(pos(shift(Key::ArrowRight)) < pos(plain(Key::ArrowRight)));
        assert!(pos(ctrl(Key::Num1)) < pos(plain(Key::Num1)));
    }

    #[test]
    fn text_and_tip() {
        let hk = Hotkeys::default();
        // French: the default interface language (tests don't switch it)
        assert_eq!(hk.text(&annot::HK_UNDO), "Ctrl+Z");
        assert_eq!(hk.text(&review::HK_COPY_FULL), "Ctrl+Maj+C");
        assert_eq!(hk.text(&playback::HK_BACK_10), "Maj+←");
        assert_eq!(hk.text(&playback::HK_CLEAR_IN_OUT), "Alt+X");
        assert_eq!(hk.tip("Lecture", &playback::HK_PLAY_PAUSE), "Lecture (Espace)");
        assert_eq!(hk.text(&session::HK_SETTINGS), "Ctrl+,");
    }

    #[test]
    fn copy_event_triggers_copy_actions() {
        let hk = Hotkeys::default();
        let ctx = egui::Context::default();
        let run = |mut events: Vec<Event>, modifiers: Modifiers| {
            let mut ids = vec![];
            events.insert(0, Event::ModifiersChanged(modifiers));
            let input = egui::RawInput { events, ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                ids = hk.take_pressed(ui.ctx(), Scope::Viewer).iter().map(|a| a.id).collect();
            });
            out.textures_delta.clear();
            ids
        };
        assert_eq!(run(vec![Event::Copy], Modifiers::COMMAND), vec![review::HK_COPY_VIEWPORT.id]);
        assert_eq!(run(vec![Event::Copy], Modifiers::COMMAND | Modifiers::SHIFT), vec![review::HK_COPY_FULL.id]);
        let right = |modifiers| Event::Key {
            key: Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        assert_eq!(run(vec![right(Modifiers::SHIFT)], Modifiers::SHIFT), vec![playback::HK_FORWARD_10.id]);
        assert_eq!(run(vec![right(Modifiers::NONE)], Modifiers::NONE), vec![playback::HK_NEXT_FRAME.id]);
    }
}
