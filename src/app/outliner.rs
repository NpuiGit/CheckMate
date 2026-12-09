//! Cryptomatte outliner: state of the window listing the object / material names of the manifest.

use super::*;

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
}

/// One entry of the outliner list.
pub struct OutlinerRow {
    pub id: f32,
    pub name: String,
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
        let rows = sorted
            .iter()
            .filter(|(_, n)| outliner_match(n, &self.outliner.filter))
            .map(|(b, n)| OutlinerRow {
                id: f32::from_bits(*b),
                name: n.clone(),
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

#[cfg(test)]
mod tests {
    use super::outliner_match;

    #[test]
    fn filter_words() {
        assert!(outliner_match("/root/geo/Chair_01", ""));
        assert!(outliner_match("/root/geo/Chair_01", "chair"));
        assert!(outliner_match("/root/geo/Chair_01", "GEO chair"));
        assert!(!outliner_match("/root/geo/Chair_01", "chair table"));
    }
}
