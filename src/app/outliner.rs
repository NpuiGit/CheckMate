//! Cryptomatte outliner: state of the window listing the object / material names of the manifest.

use super::*;
use std::collections::BTreeSet;

/// Cryptomatte outliner window (names of the manifest, filter).
#[derive(Default)]
pub struct Outliner {
    pub open: bool,
    /// filter typed by the user (case-insensitive, several words must all match)
    pub filter: String,
    /// Cryptomatte layer listed (`CryptoObject`…); follows the viewer when it shows a Cryptomatte view
    pub layer: String,
    /// Cryptomatte view last seen in the viewer: the outliner follows it when it changes
    followed: Option<String>,
    /// sorted names of the listed layer: (clip uid, layer) → (ID bits, name)
    sorted: Option<((u64, String), Arc<Vec<(u32, String)>>)>,
    /// selected IDs (float bits) per Cryptomatte layer name: the same objects are selected in A and B
    pub selected: HashMap<String, BTreeSet<u32>>,
    /// how the selection is shown
    pub mode: crate::cryptomatte::LookMode,
}

/// How a click changes the selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    /// the clicked IDs become the selection (nothing clicked: clears it)
    Replace,
    /// the clicked ID is added, or removed if it was selected
    Toggle,
}

/// Applies a pick of `id` (None: background) to a selection.
pub fn apply_pick(sel: &mut BTreeSet<u32>, id: Option<u32>, how: Pick) {
    match (how, id) {
        (Pick::Replace, id) => {
            sel.clear();
            sel.extend(id);
        }
        (Pick::Toggle, Some(id)) => {
            if !sel.remove(&id) {
                sel.insert(id);
            }
        }
        (Pick::Toggle, None) => {}
    }
}

/// One entry of the outliner list.
pub struct OutlinerRow {
    pub id: f32,
    pub name: String,
    pub selected: bool,
    /// coverage under the color picker (None: not under it)
    pub picked: Option<f32>,
}

/// Names matching a filter: every word of the filter appears in the name (case-insensitive).
pub fn outliner_match(name: &str, filter: &str) -> bool {
    let n = name.to_lowercase();
    filter.split_whitespace().all(|w| n.contains(&w.to_lowercase()))
}

impl App {
    pub fn toggle_outliner(&mut self) {
        self.outliner.open = !self.outliner.open;
    }

    /// Slot the outliner describes: A, or B in B mode (like the scopes).
    pub fn outliner_slot(&self) -> usize {
        if self.cmp.mode == Mode::B && self.b.is_some() {
            1
        } else {
            0
        }
    }

    /// Cryptomatte layers of the outliner's slot, and the one listed (following the viewer's AOV when it's one).
    pub fn outliner_layers(&mut self) -> (Vec<String>, Option<String>) {
        let which = self.outliner_slot();
        let Some(c) = (if which == 0 { self.a.as_ref() } else { self.b.as_ref() }) else { return (vec![], None) };
        let names: Vec<String> = c.crypto.iter().map(|i| i.name.clone()).collect();
        let shown = c.layer.as_deref().and_then(crate::cryptomatte::layer_name).map(String::from);
        if shown != self.outliner.followed {
            if let Some(s) = &shown {
                self.outliner.layer = s.clone();
            }
            self.outliner.followed = shown;
        }
        let cur = names.iter().find(|n| **n == self.outliner.layer).or(names.first()).cloned();
        (names, cur)
    }

    /// Rows of the listed layer, filtered, sorted by name; with the IDs under the color picker.
    /// Returns (rows, total number of names in the manifest).
    pub fn outliner_rows(&mut self, layer: &str) -> (Vec<OutlinerRow>, usize) {
        let which = self.outliner_slot();
        let Some(c) = (if which == 0 { self.a.as_ref() } else { self.b.as_ref() }) else { return (vec![], 0) };
        let Some(info) = c.crypto.iter().find(|i| i.name == layer) else { return (vec![], 0) };
        let key = (c.shared.uid, layer.to_string());
        let sorted = match &self.outliner.sorted {
            Some((k, v)) if *k == key => v.clone(),
            _ => {
                let mut v: Vec<(u32, String)> = info.names.iter().map(|(b, n)| (*b, n.clone())).collect();
                v.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(&b.0)));
                let v = Arc::new(v);
                self.outliner.sorted = Some((key, v.clone()));
                v
            }
        };
        let picked = self.outliner_picked(which, layer);
        let sel = self.outliner.selected.get(layer);
        let rows = sorted
            .iter()
            .filter(|(_, n)| outliner_match(n, &self.outliner.filter))
            .map(|(b, n)| OutlinerRow {
                id: f32::from_bits(*b),
                name: n.clone(),
                selected: sel.is_some_and(|s| s.contains(b)),
                picked: picked.iter().find(|(id, _)| id.to_bits() == *b).map(|(_, c)| *c),
            })
            .collect();
        (rows, sorted.len())
    }

    /// (ID, coverage) under the color picker on `which`, when it shows the Cryptomatte view `layer`.
    fn outliner_picked(&self, which: usize, layer: &str) -> Vec<(f32, f32)> {
        if !self.probe.on {
            return vec![];
        }
        let Some(c) = (if which == 0 { self.a.as_ref() } else { self.b.as_ref() }) else { return vec![] };
        if c.layer.as_deref().and_then(crate::cryptomatte::layer_name) != Some(layer) {
            return vec![];
        }
        let Some(&(x, y, _)) = self.probe.last.iter().find(|p| p.2 == which) else { return vec![] };
        if x < 0.0 || y < 0.0 {
            return vec![];
        }
        let frame = self.play.frame + if which == 1 { self.b_offset() } else { 0 };
        match self.probe.crypto.get(&(c.shared.uid, layer.to_string(), frame)) {
            Some(Some(m)) => m.at(x as u32, y as u32),
            _ => vec![],
        }
    }
}

impl App {
    /// Selection of a Cryptomatte layer changed by a pick.
    pub fn crypto_pick(&mut self, layer: &str, id: Option<u32>, how: Pick) {
        let sel = self.outliner.selected.entry(layer.to_string()).or_default();
        apply_pick(sel, id, how);
        self.sync_crypto_looks();
    }

    pub fn crypto_clear(&mut self, layer: &str) {
        self.outliner.selected.remove(layer);
        self.sync_crypto_looks();
    }

    pub fn set_crypto_mode(&mut self, mode: crate::cryptomatte::LookMode) {
        self.outliner.mode = mode;
        self.sync_crypto_looks();
    }

    /// Click in the viewer with the color picker: picks the ID covering the most of the pixel, on the first
    /// pointed slot showing a Cryptomatte view (IDs re-read for the picker; nothing while they're loading).
    pub fn crypto_click(&mut self, pts: &[(f32, f32, usize)], how: Pick) {
        for &(x, y, which) in pts {
            let Some(c) = (if which == 0 { self.a.as_ref() } else { self.b.as_ref() }) else { continue };
            let Some(name) = c.layer.as_deref().and_then(crate::cryptomatte::layer_name).map(String::from) else {
                continue;
            };
            let frame = self.play.frame + if which == 1 { self.b_offset() } else { 0 };
            let Some(Some(m)) = self.probe.crypto.get(&(c.shared.uid, name.clone(), frame)) else { return };
            if m.w == 0 {
                return;
            }
            let id =
                if x < 0.0 || y < 0.0 { None } else { m.at(x as u32, y as u32).first().map(|(id, _)| id.to_bits()) };
            self.crypto_pick(&name, id, how);
            return;
        }
    }

    /// Puts the selection of each slot's Cryptomatte view into its cache variant (only when it changed:
    /// a new look re-decodes the frames in the background, the previous image stays shown meanwhile).
    pub fn sync_crypto_looks(&mut self) {
        let mode = self.outliner.mode;
        let mut changed = false;
        for which in 0..2 {
            let sel = &self.outliner.selected;
            let c = if which == 0 { self.a.as_mut() } else { self.b.as_mut() };
            let Some(c) = c else { continue };
            let look = c
                .layer
                .as_deref()
                .and_then(crate::cryptomatte::layer_name)
                .and_then(|n| sel.get(n))
                .filter(|s| !s.is_empty())
                .map(|s| crate::cryptomatte::Look::new(mode, s.iter().copied()));
            if c.crypto_look.as_deref() != look.as_ref() {
                c.crypto_look = look.map(Arc::new);
                changed = true;
            }
        }
        // new variant: current frame first, then the range (like a color change)
        if changed {
            self.after_color();
        }
    }

    /// Names of the selection of a layer (manifest order: sorted), for the clipboard: the Nuke Cryptomatte
    /// matte list format, `name1, name2`; unknown IDs as `<hex>`.
    pub fn crypto_selection_text(&self, layer: &str) -> String {
        let which = self.outliner_slot();
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
        let names = c.and_then(|c| c.crypto.iter().find(|i| i.name == layer)).map(|i| &i.names);
        let Some(sel) = self.outliner.selected.get(layer) else { return String::new() };
        let mut v: Vec<String> =
            sel.iter().map(|b| names.and_then(|n| n.get(b)).cloned().unwrap_or_else(|| format!("<{b:08x}>"))).collect();
        v.sort_by_key(|n| n.to_lowercase());
        v.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_pick, outliner_match, Pick};
    use std::collections::BTreeSet;

    #[test]
    fn picks() {
        let mut s = BTreeSet::new();
        apply_pick(&mut s, Some(1), Pick::Replace);
        apply_pick(&mut s, Some(2), Pick::Toggle);
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [1, 2]);
        apply_pick(&mut s, Some(1), Pick::Toggle);
        apply_pick(&mut s, None, Pick::Toggle);
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [2]);
        apply_pick(&mut s, Some(3), Pick::Replace);
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [3]);
        apply_pick(&mut s, None, Pick::Replace);
        assert!(s.is_empty());
    }

    #[test]
    fn filter_words() {
        assert!(outliner_match("/root/geo/Chair_01", ""));
        assert!(outliner_match("/root/geo/Chair_01", "chair"));
        assert!(outliner_match("/root/geo/Chair_01", "GEO chair"));
        assert!(!outliner_match("/root/geo/Chair_01", "chair table"));
    }
}
