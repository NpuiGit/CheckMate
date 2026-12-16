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
//!
//! The user can rebind shortcuts (Settings > Shortcuts, `ui/shortcuts.rs`): only the actions whose
//! shortcuts differ from the defaults are saved, under [`SETTINGS_KEY`], keyed by the action's id, so
//! the defaults of later versions still apply to the others.

use super::*;
use egui::{Event, Key, KeyboardShortcut, Modifiers};

/// Every declared action, one list per topic. Order: help window and dispatch order within a frame.
const DECLARED: &[&[Action]] = &[
    playback::ACTIONS,
    view::ACTIONS,
    probe::ACTIONS,
    compare::ACTIONS,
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
    Annotations,
    General,
}

impl Group {
    /// Display order in the help window.
    pub const ALL: [Group; 5] = [Group::Playback, Group::View, Group::Compare, Group::Annotations, Group::General];

    /// French title (translate with `tr`).
    pub fn title(self) -> &'static str {
        match self {
            Group::Playback => "Lecture",
            Group::View => "Vue",
            Group::Compare => "Comparaison",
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

/// Settings key of the custom shortcuts: `{ action id: ["Ctrl+Shift+C", …] }` (overrides only;
/// an empty list leaves the action without a shortcut).
pub const SETTINGS_KEY: &str = "hotkeys";

/// Same shortcut with Ctrl / Cmd written the way the declarations write it (`command` alone): the
/// modifiers egui reports for a key press set `ctrl` and `command` together on Windows.
pub fn normalize(k: KeyboardShortcut) -> KeyboardShortcut {
    let m = k.modifiers;
    KeyboardShortcut::new(mods(m.command || m.ctrl || m.mac_cmd, m.shift, m.alt), k.logical_key)
}

/// Language-independent text of a shortcut, as stored in the settings: `Ctrl+Alt+Shift+Comma`.
pub fn shortcut_id(k: &KeyboardShortcut) -> String {
    let m = k.modifiers;
    let mut s = String::new();
    if m.command || m.ctrl || m.mac_cmd {
        s += "Ctrl+";
    }
    if m.alt {
        s += "Alt+";
    }
    if m.shift {
        s += "Shift+";
    }
    s + k.logical_key.name()
}

/// Reads a [`shortcut_id`] text back (`None` if it isn't one).
pub fn parse_shortcut(s: &str) -> Option<KeyboardShortcut> {
    let mut parts: Vec<&str> = s.split('+').map(str::trim).collect();
    let key = Key::from_name(parts.pop()?)?;
    let (mut c, mut sh, mut a) = (false, false, false);
    for p in parts {
        match p.to_ascii_lowercase().as_str() {
            "ctrl" | "cmd" | "command" => c = true,
            "shift" => sh = true,
            "alt" => a = true,
            _ => return None,
        }
    }
    Some(KeyboardShortcut::new(mods(c, sh, a), key))
}

/// Why a shortcut can't be given to an action (French, translate with `tr`), `None` if it can.
pub fn refusal(a: &Action, k: &KeyboardShortcut) -> Option<&'static str> {
    let m = k.modifiers;
    let ctrl_or_alt = m.command || m.ctrl || m.mac_cmd || m.alt;
    match k.logical_key {
        // the clipboard keys arrive as Copy / Cut / Paste events, not as keys
        Key::Copy | Key::Cut | Key::Paste => Some("Touche réservée au presse-papiers"),
        Key::Escape if !ctrl_or_alt => Some("Échap seule ferme les fenêtres et annule : choisissez une autre touche"),
        _ if a.scope == Scope::Always && !ctrl_or_alt => {
            Some("Ce raccourci reste actif pendant la saisie : il faut Ctrl ou Alt")
        }
        _ => None,
    }
}

/// The hotkey manager: current shortcut of each declared action, and dispatch.
pub struct Hotkeys {
    actions: Vec<Action>,
    /// current shortcuts, parallel to `actions` (the defaults, or the user's)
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
        let mut hk = Hotkeys { actions, bindings, by_id, order: vec![] };
        hk.rebuild();
        hk
    }

    /// Recomputes the dispatch order after a change of the bindings.
    fn rebuild(&mut self) {
        let mut order: Vec<_> =
            self.bindings.iter().enumerate().flat_map(|(i, ks)| ks.iter().map(move |k| (*k, i))).collect();
        order.sort_by_key(|(k, _)| std::cmp::Reverse(specificity(k)));
        self.order = order;
    }

    /// The defaults, with the custom shortcuts saved in the settings on top. An unknown id or a text
    /// that isn't a shortcut is ignored; a custom shortcut takes its key from an action that still
    /// had it by default (e.g. a default added by a later version).
    pub fn load(settings: &crate::settings::Settings) -> Self {
        let mut hk = Self::default();
        if let Some(map) = settings.get_value(SETTINGS_KEY).and_then(|v| v.as_object()) {
            hk.apply_overrides(map);
        }
        hk
    }

    fn apply_overrides(&mut self, map: &serde_json::Map<String, serde_json::Value>) {
        let mut custom = vec![false; self.actions.len()];
        for (id, v) in map {
            let (Some(&i), Some(list)) = (self.by_id.get(id.as_str()), v.as_array()) else { continue };
            let mut keys: Vec<KeyboardShortcut> = vec![];
            for k in list.iter().filter_map(|t| t.as_str()).filter_map(parse_shortcut) {
                let k = normalize(k);
                let taken = self.bindings.iter().enumerate().any(|(j, ks)| j != i && custom[j] && ks.contains(&k));
                if !keys.contains(&k) && !taken && refusal(&self.actions[i], &k).is_none() {
                    keys.push(k);
                }
            }
            for (j, ks) in self.bindings.iter_mut().enumerate() {
                if j != i && !custom[j] {
                    ks.retain(|k| !keys.contains(k));
                }
            }
            self.bindings[i] = keys;
            custom[i] = true;
        }
        self.rebuild();
    }

    /// Writes the actions whose shortcuts differ from the defaults to the settings.
    pub fn save(&self, settings: &mut crate::settings::Settings) {
        let map: serde_json::Map<String, serde_json::Value> = self
            .actions
            .iter()
            .zip(&self.bindings)
            .filter(|(a, ks)| a.keys != ks.as_slice())
            .map(|(a, ks)| (a.id.to_string(), ks.iter().map(shortcut_id).collect::<Vec<_>>().into()))
            .collect();
        if map.is_empty() {
            settings.remove(SETTINGS_KEY);
        } else {
            settings.set(SETTINGS_KEY, serde_json::Value::Object(map));
        }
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

    /// The action's shortcuts differ from its defaults.
    pub fn is_custom(&self, a: &Action) -> bool {
        self.keys(a) != a.keys
    }

    /// Some action has shortcuts that differ from its defaults.
    pub fn any_custom(&self) -> bool {
        self.actions.iter().zip(&self.bindings).any(|(a, ks)| a.keys != ks.as_slice())
    }

    /// The action the shortcut is given to, if any.
    pub fn owner(&self, k: &KeyboardShortcut) -> Option<Action> {
        let k = normalize(*k);
        self.order.iter().find(|(s, _)| *s == k).map(|(_, i)| self.actions[*i])
    }

    /// Gives `keys` to the action; a shortcut also given to another action is taken from it, so
    /// two actions never share one (the caller asks the user first).
    pub fn set_keys(&mut self, a: &Action, keys: &[KeyboardShortcut]) {
        let Some(&i) = self.by_id.get(a.id) else { return };
        let mut new: Vec<KeyboardShortcut> = vec![];
        for k in keys.iter().copied().map(normalize) {
            if !new.contains(&k) {
                new.push(k);
            }
        }
        for (j, ks) in self.bindings.iter_mut().enumerate() {
            if j != i {
                ks.retain(|k| !new.contains(k));
            }
        }
        self.bindings[i] = new;
        self.rebuild();
    }

    /// Gives the action its default shortcuts back (taken from the actions that had them).
    pub fn reset(&mut self, a: &Action) {
        self.set_keys(a, a.keys);
    }

    /// Every action back to its default shortcuts.
    pub fn reset_all(&mut self) {
        self.bindings = self.actions.iter().map(|a| a.keys.to_vec()).collect();
        self.rebuild();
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
                // egui turns Ctrl+C / X / V into Copy / Cut / Paste events, not keys: give them back as keys
                // (no text field has focus in this scope, the clipboard is ours); with Shift held Ctrl+C
                // becomes Ctrl+Shift+C
                let m = i.modifiers | Modifiers::COMMAND;
                for e in i.events.iter_mut() {
                    let key = match e {
                        Event::Copy => Key::C,
                        Event::Cut => Key::X,
                        Event::Paste(_) => Key::V,
                        _ => continue,
                    };
                    *e = Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: m };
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
    pub(crate) fn conflicts(&self) -> Vec<(String, Vec<&'static str>)> {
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

    fn settings_with(json: &str) -> (crate::settings::Settings, std::path::PathBuf) {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("checkmate-hotkeys-{}-{n}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("settings.json");
        std::fs::write(&path, json).unwrap();
        (crate::settings::Settings::load_from(path), dir)
    }

    #[test]
    fn shortcut_ids_round_trip() {
        for k in Hotkeys::default().order.iter().map(|(k, _)| *k) {
            assert_eq!(parse_shortcut(&shortcut_id(&k)), Some(k), "{}", shortcut_id(&k));
        }
        assert_eq!(shortcut_id(&ctrl_shift(Key::C)), "Ctrl+Shift+C");
        assert_eq!(shortcut_id(&ctrl(Key::Comma)), "Ctrl+Comma");
        assert_eq!(
            parse_shortcut("ctrl+alt+Left"),
            Some(KeyboardShortcut::new(mods(true, false, true), Key::ArrowLeft))
        );
        assert_eq!(parse_shortcut("Hyper+K"), None);
        assert_eq!(parse_shortcut("Ctrl+"), None);
        assert_eq!(parse_shortcut("NotAKey"), None);
    }

    #[test]
    fn normalize_merges_ctrl_and_command() {
        let win = KeyboardShortcut::new(Modifiers { ctrl: true, command: true, ..Modifiers::NONE }, Key::Z);
        assert_eq!(normalize(win), ctrl(Key::Z));
        assert_eq!(Hotkeys::default().owner(&win).map(|a| a.id), Some(annot::HK_UNDO.id));
    }

    #[test]
    fn set_keys_takes_the_shortcut_from_its_owner() {
        let mut hk = Hotkeys::default();
        hk.set_keys(&view::HK_FIT, &[plain(Key::Space), plain(Key::G)]);
        assert_eq!(hk.text(&view::HK_FIT), "Espace / G");
        assert_eq!(hk.text(&playback::HK_PLAY_PAUSE), "");
        assert_eq!(hk.owner(&plain(Key::F)).map(|a| a.id), None);
        assert!(hk.conflicts().is_empty());
        assert!(hk.is_custom(&view::HK_FIT) && hk.is_custom(&playback::HK_PLAY_PAUSE));
        hk.reset(&playback::HK_PLAY_PAUSE);
        assert_eq!(hk.text(&view::HK_FIT), "G");
        assert_eq!(hk.text(&playback::HK_PLAY_PAUSE), "Espace");
        hk.reset_all();
        assert!(!hk.any_custom());
        assert_eq!(hk.order.len(), Hotkeys::default().order.len());
    }

    #[test]
    fn only_overrides_are_saved_and_loaded_back() {
        let (mut st, dir) = settings_with("{\"root\": \"x\"}");
        let mut hk = Hotkeys::default();
        hk.save(&mut st);
        assert!(st.get_value(SETTINGS_KEY).is_none());
        hk.set_keys(&annot::HK_UNDO, &[ctrl_shift(Key::Z), plain(Key::U)]);
        hk.set_keys(&view::HK_HUD, &[]);
        hk.save(&mut st);
        let saved = st.get_value(SETTINGS_KEY).unwrap().as_object().unwrap().clone();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved["annot.undo"], serde_json::json!(["Ctrl+Shift+Z", "U"]));
        assert_eq!(saved["view.hud"], serde_json::json!([]));
        st.save();
        let back = Hotkeys::load(&crate::settings::Settings::load_from(dir.join("settings.json")));
        assert_eq!(back.text(&annot::HK_UNDO), "Ctrl+Maj+Z / U");
        assert_eq!(back.text(&view::HK_HUD), "");
        assert_eq!(back.text(&annot::HK_TOOL_FREE), "D");
        hk.reset_all();
        hk.save(&mut st);
        assert!(st.get_value(SETTINGS_KEY).is_none());
        assert_eq!(st.get_str("root", ""), "x");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn bad_overrides_are_ignored() {
        let (st, dir) = settings_with(
            r#"{"hotkeys": {"nope.action": ["K"], "annot.undo": ["Hyper+Q", "Ctrl+Y", 3],
                "view.fit": "F", "general.settings": ["S"], "annot.redo_like": [],
                "view.zoom_100": ["Escape", "Ctrl+Y"]}}"#,
        );
        let hk = Hotkeys::load(&st);
        assert_eq!(hk.text(&annot::HK_UNDO), "Ctrl+Y");
        // not a list: default kept
        assert_eq!(hk.text(&view::HK_FIT), "F");
        // always active: a key alone is refused
        assert_eq!(hk.text(&session::HK_SETTINGS), "");
        // Esc alone refused, Ctrl+Y already taken by another custom binding
        assert_eq!(hk.text(&view::HK_ZOOM_100), "");
        assert!(hk.conflicts().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn custom_shortcut_wins_over_a_default() {
        // e.g. a later version gives P to a new action: the user's P stays theirs
        let (st, dir) = settings_with(r#"{"hotkeys": {"view.fit": ["P"]}}"#);
        let hk = Hotkeys::load(&st);
        assert_eq!(hk.text(&view::HK_FIT), "P");
        assert_eq!(hk.text(&probe::HK_PROBE), "");
        assert!(hk.conflicts().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn refusals() {
        assert!(refusal(&view::HK_FIT, &plain(Key::Escape)).is_some());
        assert!(refusal(&view::HK_FIT, &ctrl(Key::Escape)).is_none());
        assert!(refusal(&view::HK_FIT, &plain(Key::Enter)).is_none());
        assert!(refusal(&session::HK_SETTINGS, &plain(Key::S)).is_some());
        assert!(refusal(&session::HK_SETTINGS, &alt(Key::S)).is_none());
        // the defaults pass their own rules
        for a in Hotkeys::default().actions() {
            for k in a.keys.iter().filter(|k| k.logical_key != Key::Escape) {
                assert!(refusal(a, k).is_none(), "{} {}", a.id, shortcut_id(k));
            }
        }
    }
}
