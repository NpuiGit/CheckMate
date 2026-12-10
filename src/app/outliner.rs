//! Cryptomatte outliner: state of the window listing the object / material names of the manifest, as a
//! collapsible hierarchy (names split on `/` and `|`), and the selection.

use super::*;
use std::collections::BTreeSet;

/// Past this many names, a new outliner starts folded below its top level.
const FOLD_ABOVE: usize = 300;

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
    /// hierarchy of the listed layer's names: (clip uid, layer) → tree
    tree: Option<((u64, String), Arc<NameTree>)>,
    /// filter matches per node of the tree: (clip uid, layer, filter) → matches
    matches: Option<((u64, String, String), Arc<Vec<bool>>)>,
    /// folded groups: "layer\npath"
    folded: HashSet<String>,
    /// layers whose default folding was applied: (clip uid, layer)
    fold_init: HashSet<(u64, String)>,
    /// selected IDs (float bits) per Cryptomatte layer name: the same objects are selected in A and B
    pub selected: HashMap<String, BTreeSet<u32>>,
    /// how the selection is shown
    pub mode: crate::cryptomatte::LookMode,
    /// images listed: A, B or both (None: A, or B in B mode, like the scopes)
    pub source: Option<OutlinerSource>,
    /// window rectangle (last frame): F there finds the selection instead of fitting the image
    pub rect: Option<egui::Rect>,
    /// F pressed over the window: unfold to the selection and scroll to it (done by the window)
    pub find: bool,
    /// row last clicked without Shift: start of a Shift + click range
    anchor: Option<String>,
    /// row under the pointer (set by the window each frame): highlighted in the viewer
    pub hover: Option<String>,
    /// overlay of the hovered row, per slot: (clip uid, layer, frame, path) → texture
    hover_tex: [Option<((u64, String, i64, String), egui::TextureHandle)>; 2],
}

/// Images the outliner lists (and its selection applies to, on layers other than a Cryptomatte view).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OutlinerSource {
    A,
    B,
    Both,
}

/// How a click changes the selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick {
    /// the clicked IDs become the selection (nothing clicked: clears it)
    Replace,
    /// the clicked ID is added, or removed if it was selected
    Toggle,
    /// the clicked IDs are added (Ctrl + Shift + click on a range)
    Add,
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
        (Pick::Add, id) => sel.extend(id),
        (Pick::Toggle, None) => {}
    }
}

/// Selection state of a row: none, part of a group, all.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowSel {
    None,
    Part,
    All,
}

/// Applies a pick of several IDs (a group): Replace selects them; Toggle removes them if all are selected,
/// adds them otherwise.
pub fn apply_pick_many(sel: &mut BTreeSet<u32>, ids: &[u32], how: Pick) {
    match how {
        Pick::Replace => {
            sel.clear();
            sel.extend(ids);
        }
        Pick::Toggle if ids.iter().all(|b| sel.contains(b)) => {
            for b in ids {
                sel.remove(b);
            }
        }
        Pick::Toggle | Pick::Add => sel.extend(ids),
    }
}

/// One visible row of the outliner: a group (path segment) or an object, or both (an object whose name is also a
/// path prefix of others).
pub struct OutlinerRow {
    pub depth: usize,
    /// segment(s) shown
    pub label: String,
    /// full manifest name (object) or path (group)
    pub name: String,
    /// path key (folding)
    pub path: String,
    /// object ID (None: group only)
    pub id: Option<f32>,
    /// has children
    pub group: bool,
    pub folded: bool,
    /// objects in the subtree (itself included)
    pub count: usize,
    pub selected: RowSel,
    /// coverage under the color picker, summed over the subtree (None: not under it)
    pub picked: Option<f32>,
}

/// A node of the name hierarchy.
pub struct TreeNode {
    pub label: String,
    pub path: String,
    pub depth: usize,
    pub children: Vec<usize>,
    /// object of this exact name: (ID bits, manifest name)
    pub id: Option<(u32, String)>,
    /// the subtree's IDs are `NameTree::leaf_ids[lo..hi]`
    pub lo: usize,
    pub hi: usize,
}

/// Hierarchy of manifest names, split on `/` and `|`; chains of groups with a single subgroup are merged
/// (`root/geo`). Node 0 is the invisible root.
pub struct NameTree {
    pub nodes: Vec<TreeNode>,
    /// object IDs in display order (depth first): each subtree is a contiguous range
    pub leaf_ids: Vec<u32>,
    /// ID → position in `leaf_ids`
    pos: HashMap<u32, usize>,
}

impl NameTree {
    pub fn build(names: &HashMap<u32, String>) -> NameTree {
        let node = |label: &str, path: String| TreeNode {
            label: label.to_string(),
            path,
            depth: 0,
            children: vec![],
            id: None,
            lo: 0,
            hi: 0,
        };
        let mut nodes = vec![node("", String::new())];
        let mut index: HashMap<(usize, String), usize> = HashMap::new();
        let mut sorted: Vec<(&u32, &String)> = names.iter().collect();
        sorted.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()).then(a.0.cmp(b.0)));
        for (&bits, name) in sorted {
            let mut segs: Vec<&str> = name.split(['/', '|']).filter(|s| !s.is_empty()).collect();
            if segs.is_empty() {
                segs.push(name.as_str());
            }
            let (mut cur, mut path) = (0usize, String::new());
            for seg in segs {
                path.push('/');
                path.push_str(seg);
                cur = match index.get(&(cur, seg.to_string())) {
                    Some(&n) => n,
                    None => {
                        nodes.push(node(seg, path.clone()));
                        let n = nodes.len() - 1;
                        nodes[cur].children.push(n);
                        index.insert((cur, seg.to_string()), n);
                        n
                    }
                };
            }
            if nodes[cur].id.is_some() {
                // same path spelt differently ("a/b", "a|b"): a sibling of its own
                let parent = nodes.iter().position(|n| n.children.contains(&cur)).unwrap_or(0);
                let label = nodes[cur].label.clone();
                nodes.push(node(&label, format!("{path}#{bits:08x}")));
                let n = nodes.len() - 1;
                nodes[parent].children.push(n);
                cur = n;
            }
            nodes[cur].id = Some((bits, name.clone()));
        }
        // merge chains of groups: a group without its own ID whose only child is a group
        let mut stack = vec![0usize];
        while let Some(n) = stack.pop() {
            for k in 0..nodes[n].children.len() {
                let c = nodes[n].children[k];
                loop {
                    let only = match nodes[c].children.as_slice() {
                        [o] if nodes[c].id.is_none() && !nodes[*o].children.is_empty() => *o,
                        _ => break,
                    };
                    let (label, path, children, id) = {
                        let o = &mut nodes[only];
                        (o.label.clone(), o.path.clone(), std::mem::take(&mut o.children), o.id.take())
                    };
                    let cn = &mut nodes[c];
                    cn.label = format!("{}/{label}", cn.label);
                    cn.path = path;
                    cn.children = children;
                    cn.id = id;
                }
                stack.push(c);
            }
        }
        // children sorted by label, then depth and ID ranges, depth first
        for n in 0..nodes.len() {
            let mut ch = std::mem::take(&mut nodes[n].children);
            ch.sort_by(|a, b| nodes[*a].label.to_lowercase().cmp(&nodes[*b].label.to_lowercase()));
            nodes[n].children = ch;
        }
        let mut leaf_ids = vec![];
        fn walk(nodes: &mut [TreeNode], n: usize, depth: usize, leaf_ids: &mut Vec<u32>) {
            nodes[n].depth = depth;
            nodes[n].lo = leaf_ids.len();
            if let Some((b, _)) = &nodes[n].id {
                leaf_ids.push(*b);
            }
            for c in nodes[n].children.clone() {
                walk(nodes, c, depth + 1, leaf_ids);
            }
            nodes[n].hi = leaf_ids.len();
        }
        walk(&mut nodes, 0, 0, &mut leaf_ids);
        let pos = leaf_ids.iter().enumerate().map(|(i, b)| (*b, i)).collect();
        NameTree { nodes, leaf_ids, pos }
    }

    /// Per node: an object of its subtree matches the filter (all true without filter).
    pub fn matches(&self, filter: &str) -> Vec<bool> {
        let mut m = vec![false; self.nodes.len()];
        fn walk(t: &NameTree, n: usize, filter: &str, m: &mut [bool]) -> bool {
            let mut any = t.nodes[n].id.as_ref().is_some_and(|(_, name)| outliner_match(name, filter));
            for &c in &t.nodes[n].children {
                any |= walk(t, c, filter, m);
            }
            m[n] = any;
            any
        }
        walk(self, 0, filter, &mut m);
        m
    }

    /// Visible nodes, in display order: groups folded hide their subtree; with a filter, only the branches with
    /// matches, all unfolded.
    pub fn visible(&self, is_folded: impl Fn(&str) -> bool, matches: Option<&[bool]>) -> Vec<usize> {
        let mut out = vec![];
        let mut stack: Vec<usize> = self.nodes[0].children.iter().rev().copied().collect();
        while let Some(n) = stack.pop() {
            if matches.is_some_and(|m| !m[n]) {
                continue;
            }
            out.push(n);
            if matches.is_some() || !is_folded(&self.nodes[n].path) {
                stack.extend(self.nodes[n].children.iter().rev());
            }
        }
        out
    }

    /// IDs of a node's subtree.
    pub fn ids(&self, n: usize) -> &[u32] {
        &self.leaf_ids[self.nodes[n].lo..self.nodes[n].hi]
    }

    /// Node holding an ID in its subtree.
    fn holds(&self, n: usize, bits: u32) -> bool {
        self.pos.get(&bits).is_some_and(|&p| p >= self.nodes[n].lo && p < self.nodes[n].hi)
    }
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

    /// Lists another Cryptomatte layer in the outliner; when the viewer shows a Cryptomatte view, it switches to
    /// that layer's view too (the two menus are linked).
    pub fn outliner_set_layer(&mut self, layer: String) {
        for which in self.outliner_slots() {
            let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
            let Some(c) = c else { continue };
            let shows_crypto = c.layer.as_deref().and_then(crate::cryptomatte::layer_name).is_some();
            if shows_crypto && c.crypto.iter().any(|i| i.name == layer) {
                self.change_aov(which, Some(crate::cryptomatte::layer_id(&layer)));
                self.outliner.followed = Some(layer.clone());
            }
        }
        self.outliner.layer = layer;
        self.sync_crypto_looks();
    }

    /// Images the outliner can list: (source, available), A, B and both.
    pub fn outliner_sources(&self) -> [(OutlinerSource, bool); 3] {
        let has = |c: Option<&ClipState>| c.is_some_and(|c| !c.crypto.is_empty());
        let (a, b) = (has(self.a.as_ref()), has(self.b.as_ref()));
        [(OutlinerSource::A, a), (OutlinerSource::B, b), (OutlinerSource::Both, a && b)]
    }

    /// Source shown: the one chosen, or A (B in B mode).
    pub fn outliner_source(&self) -> OutlinerSource {
        self.outliner.source.unwrap_or(if self.cmp.mode == Mode::B && self.b.is_some() {
            OutlinerSource::B
        } else {
            OutlinerSource::A
        })
    }

    /// Slots the outliner lists, those with Cryptomatte layers first.
    pub fn outliner_slots(&self) -> Vec<usize> {
        let v: &[usize] = match self.outliner_source() {
            OutlinerSource::A => &[0],
            OutlinerSource::B => &[1],
            OutlinerSource::Both => &[0, 1],
        };
        v.iter().copied().filter(|&w| if w == 0 { self.a.is_some() } else { self.b.is_some() }).collect()
    }

    /// Cryptomatte layer whose selection applies to slot `which`: the view it shows, or else, while the outliner
    /// is open, the layer the outliner lists (its selection then shows on the displayed layer, the beauty…).
    pub fn crypto_active(&self, which: usize) -> Option<String> {
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() }?;
        if let Some(n) = c.layer.as_deref().and_then(crate::cryptomatte::layer_name) {
            return Some(n.to_string());
        }
        if !self.outliner.open
            || c.layer.as_deref().is_some_and(crate::readers::is_contact)
            || !self.outliner_slots().contains(&which)
        {
            return None;
        }
        let i = c.crypto.iter().find(|i| i.name == self.outliner.layer).or(c.crypto.first())?;
        Some(i.name.clone())
    }

    /// IDs of a frame of a Cryptomatte layer (picker, clicks, hover), re-read in the background, one file at a
    /// time: None while they're being read (the request is made here).
    pub fn crypto_map(&mut self, which: usize, name: &str, frame: i64) -> Option<Arc<crate::cryptomatte::IdMap>> {
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
        let c = c.filter(|c| c.seq.kind == SeqKind::Images && c.seq.frames.contains_key(&frame))?;
        let key = (c.shared.uid, name.to_string(), frame);
        match self.probe.crypto.get(&key) {
            Some(m) => m.clone(),
            None if self.probe.busy => None,
            None => {
                self.probe.busy = true;
                self.probe.crypto.insert(key.clone(), None);
                let path = c.seq.frames[&frame].clone();
                let tx = self.tx.clone();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let r = std::panic::catch_unwind(|| crate::cryptomatte::read_id_map(&path, &key.1))
                        .ok()
                        .and_then(|r| r.ok())
                        .map(Arc::new);
                    let _ = tx.send(BgMsg::ProbeCrypto(key, r));
                    ctx.request_repaint();
                });
                None
            }
        }
    }

    /// Overlays of the outliner row under the pointer, for the viewer: (slot, texture), one per listed slot. The
    /// IDs of the frame are requested when missing; an overlay is rebuilt only when the row, the frame or the layer
    /// change.
    pub fn outliner_hover_overlays(&mut self, ctx: &egui::Context) -> Vec<(usize, egui::TextureHandle)> {
        let path = self.outliner.hover.clone().filter(|_| self.outliner.open);
        let Some(path) = path else {
            self.outliner.hover_tex = [None, None];
            return vec![];
        };
        let slots = self.outliner_slots();
        let mut out = vec![];
        for which in 0..2 {
            let tex = if slots.contains(&which) { self.hover_overlay(ctx, which, &path) } else { None };
            if tex.is_none() {
                self.outliner.hover_tex[which] = None;
            }
            out.extend(tex.map(|t| (which, t)));
        }
        out
    }

    fn hover_overlay(&mut self, ctx: &egui::Context, which: usize, path: &str) -> Option<egui::TextureHandle> {
        let layer = self.crypto_active(which)?;
        let frame = self.play.frame + if which == 1 { self.b_offset() } else { 0 };
        let uid = (if which == 0 { self.a.as_ref() } else { self.b.as_ref() })?.shared.uid;
        let key = (uid, layer.clone(), frame, path.to_string());
        if let Some((k, t)) = &self.outliner.hover_tex[which] {
            if *k == key {
                return Some(t.clone());
            }
        }
        let map = self.crypto_map(which, &layer, frame)?;
        let (tree, _) = self.outliner_tree(&layer)?;
        let n = tree.nodes.iter().position(|n| n.path == path)?;
        // one texel per image pixel (only beyond the GPU's texture limit is it reduced)
        let max = ctx.input(|i| i.max_texture_side) as u32;
        let (w, h, px) = map.overlay(|b| tree.holds(n, b), [255, 190, 40], max);
        if w == 0 {
            return None;
        }
        let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px);
        let tex = ctx.load_texture(format!("crypto_hover_{which}"), img, egui::TextureOptions::NEAREST);
        self.outliner.hover_tex[which] = Some((key, tex.clone()));
        Some(tex)
    }

    /// Click on row `i` of the visible rows: plain click selects it, Ctrl + click adds or removes it, Shift + click
    /// selects the range from the last clicked row (Ctrl + Shift: adds the range).
    pub fn outliner_click(&mut self, layer: &str, rows: &[OutlinerRow], i: usize, shift: bool, ctrl: bool) {
        let Some((t, _)) = self.outliner_tree(layer) else { return };
        let node = |r: &OutlinerRow| t.nodes.iter().position(|n| n.path == r.path);
        let anchor = self.outliner.anchor.as_ref().and_then(|a| rows.iter().position(|r| r.path == *a));
        let sel = self.outliner.selected.entry(layer.to_string()).or_default();
        match (shift, anchor) {
            (true, Some(a)) => {
                let (lo, hi) = (a.min(i), a.max(i));
                let ids: Vec<u32> = rows[lo..=hi].iter().filter_map(node).flat_map(|n| t.ids(n).to_vec()).collect();
                apply_pick_many(sel, &ids, if ctrl { Pick::Add } else { Pick::Replace });
            }
            _ => {
                let Some(n) = node(&rows[i]) else { return };
                apply_pick_many(sel, t.ids(n), if ctrl || shift { Pick::Toggle } else { Pick::Replace });
                self.outliner.anchor = Some(rows[i].path.clone());
            }
        }
        self.sync_crypto_looks();
    }

    /// Cryptomatte layers of the listed slots, and the one listed (following the viewer's AOV when it's one).
    pub fn outliner_layers(&mut self) -> (Vec<String>, Option<String>) {
        let mut names: Vec<String> = vec![];
        let mut shown = None;
        for which in self.outliner_slots() {
            let Some(c) = (if which == 0 { self.a.as_ref() } else { self.b.as_ref() }) else { continue };
            for i in c.crypto.iter() {
                if !names.contains(&i.name) {
                    names.push(i.name.clone());
                }
            }
            if shown.is_none() {
                shown = c.layer.as_deref().and_then(crate::cryptomatte::layer_name).map(String::from);
            }
        }
        if shown != self.outliner.followed {
            if let Some(s) = &shown {
                self.outliner.layer = s.clone();
            }
            self.outliner.followed = shown;
        }
        let cur = names.iter().find(|n| **n == self.outliner.layer).or(names.first()).cloned();
        (names, cur)
    }

    /// Manifest names of a layer over the listed slots (A + B: both manifests), with a key of the clips.
    fn outliner_names(&self, layer: &str) -> Option<(u64, HashMap<u32, String>)> {
        let mut key = 0u64;
        let mut names: Option<HashMap<u32, String>> = None;
        for which in self.outliner_slots() {
            let Some(c) = (if which == 0 { self.a.as_ref() } else { self.b.as_ref() }) else { continue };
            let Some(info) = c.crypto.iter().find(|i| i.name == layer) else { continue };
            key = key.rotate_left(21) ^ c.shared.uid;
            match &mut names {
                None => names = Some(info.names.clone()),
                Some(n) => n.extend(info.names.iter().map(|(k, v)| (*k, v.clone()))),
            }
        }
        names.map(|n| (key, n))
    }

    /// Name hierarchy of a layer of the listed slots (built once per clip(s) and layer).
    fn outliner_tree(&mut self, layer: &str) -> Option<(Arc<NameTree>, (u64, String))> {
        let uids: u64 = self
            .outliner_slots()
            .iter()
            .filter_map(|&w| if w == 0 { self.a.as_ref() } else { self.b.as_ref() })
            .filter(|c| c.crypto.iter().any(|i| i.name == layer))
            .fold(0, |k, c| k.rotate_left(21) ^ c.shared.uid);
        let key = (uids, layer.to_string());
        if let Some((k, t)) = &self.outliner.tree {
            if *k == key {
                return Some((t.clone(), key));
            }
        }
        let (_, names) = self.outliner_names(layer)?;
        let t = Arc::new(NameTree::build(&names));
        // a big manifest starts folded below its top level
        if self.outliner.fold_init.insert(key.clone()) && t.leaf_ids.len() > FOLD_ABOVE {
            for n in t.nodes.iter().filter(|n| n.depth >= 2 && !n.children.is_empty()) {
                self.outliner.folded.insert(format!("{layer}\n{}", n.path));
            }
        }
        self.outliner.tree = Some((key.clone(), t.clone()));
        Some((t, key))
    }

    /// Visible rows of the listed layer (hierarchy, folding, filter), with the selection and the IDs under the
    /// color picker. Returns (rows, number of names, number matching the filter).
    pub fn outliner_rows(&mut self, layer: &str) -> (Vec<OutlinerRow>, usize, usize) {
        let Some((tree, key)) = self.outliner_tree(layer) else { return (vec![], 0, 0) };
        let filter = self.outliner.filter.trim().to_string();
        let matches = if filter.is_empty() {
            None
        } else {
            let mk = (key.0, key.1.clone(), filter.clone());
            match &self.outliner.matches {
                Some((k, m)) if *k == mk => Some(m.clone()),
                _ => {
                    let m = Arc::new(tree.matches(&filter));
                    self.outliner.matches = Some((mk, m.clone()));
                    Some(m)
                }
            }
        };
        let n_match = match &matches {
            Some(_) => {
                tree.nodes.iter().filter(|n| n.id.as_ref().is_some_and(|(_, nm)| outliner_match(nm, &filter))).count()
            }
            None => tree.leaf_ids.len(),
        };
        let folded = &self.outliner.folded;
        let is_folded = |path: &str| folded.contains(&format!("{layer}\n{path}"));
        let vis = tree.visible(is_folded, matches.as_deref().map(|m| m.as_slice()));
        let picked: Vec<(f32, f32)> =
            self.outliner_slots().into_iter().flat_map(|w| self.outliner_picked(w, layer)).collect();
        let empty = BTreeSet::new();
        let sel = self.outliner.selected.get(layer).unwrap_or(&empty);
        let rows = vis
            .into_iter()
            .map(|n| {
                let nd = &tree.nodes[n];
                let ids = tree.ids(n);
                let k = ids.iter().filter(|b| sel.contains(b)).count();
                let cov: f32 = picked.iter().filter(|(id, _)| tree.holds(n, id.to_bits())).map(|(_, c)| c).sum();
                OutlinerRow {
                    depth: nd.depth.saturating_sub(1),
                    label: nd.label.clone(),
                    name: nd.id.as_ref().map(|(_, nm)| nm.clone()).unwrap_or_else(|| nd.path.clone()),
                    path: nd.path.clone(),
                    id: nd.id.as_ref().map(|(b, _)| f32::from_bits(*b)),
                    group: !nd.children.is_empty(),
                    folded: matches.is_none() && is_folded(&nd.path),
                    count: ids.len(),
                    selected: if k == 0 {
                        RowSel::None
                    } else if k == ids.len() {
                        RowSel::All
                    } else {
                        RowSel::Part
                    },
                    picked: (cov > 0.0).then_some(cov),
                }
            })
            .collect();
        (rows, tree.leaf_ids.len(), n_match)
    }

    /// Unfolds the groups holding selected objects (F in the outliner), so that they are all listed.
    pub fn outliner_unfold_selected(&mut self, layer: &str) {
        let Some(sel) = self.outliner.selected.get(layer).filter(|s| !s.is_empty()).cloned() else { return };
        let Some((t, _)) = self.outliner_tree(layer) else { return };
        for n in t.nodes.iter().enumerate().filter(|(_, n)| !n.children.is_empty()).map(|(i, _)| i) {
            if sel.iter().any(|b| t.holds(n, *b)) {
                self.outliner.folded.remove(&format!("{layer}\n{}", t.nodes[n].path));
            }
        }
    }

    /// Folds or unfolds a group of the outliner; `all`: its sub-groups too, to the same state.
    pub fn outliner_fold(&mut self, layer: &str, path: &str, all: bool) {
        let k = format!("{layer}\n{path}");
        let fold = !self.outliner.folded.remove(&k);
        if fold {
            self.outliner.folded.insert(k);
        }
        if !all {
            return;
        }
        let Some((t, _)) = self.outliner_tree(layer) else { return };
        let Some(n) = t.nodes.iter().position(|n| n.path == path) else { return };
        let mut stack = t.nodes[n].children.clone();
        while let Some(c) = stack.pop() {
            if t.nodes[c].children.is_empty() {
                continue;
            }
            let k = format!("{layer}\n{}", t.nodes[c].path);
            if fold {
                self.outliner.folded.insert(k);
            } else {
                self.outliner.folded.remove(&k);
            }
            stack.extend(t.nodes[c].children.iter().copied());
        }
    }

    /// (ID, coverage) under the color picker on `which`, when its selection comes from `layer`.
    fn outliner_picked(&self, which: usize, layer: &str) -> Vec<(f32, f32)> {
        if !self.probe.on || self.crypto_active(which).as_deref() != Some(layer) {
            return vec![];
        }
        let Some(c) = (if which == 0 { self.a.as_ref() } else { self.b.as_ref() }) else { return vec![] };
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
    /// pointed slot with a Cryptomatte selection (its view, or another layer while the outliner is open; IDs
    /// re-read for the picker, nothing while they're loading).
    pub fn crypto_click(&mut self, pts: &[(f32, f32, usize)], how: Pick) {
        for &(x, y, which) in pts {
            let Some(name) = self.crypto_active(which) else { continue };
            let frame = self.play.frame + if which == 1 { self.b_offset() } else { 0 };
            let Some(m) = self.crypto_map(which, &name, frame) else { return };
            if m.w == 0 {
                return;
            }
            let id =
                if x < 0.0 || y < 0.0 { None } else { m.at(x as u32, y as u32).first().map(|(id, _)| id.to_bits()) };
            self.crypto_pick(&name, id, how);
            return;
        }
    }

    /// Puts the Cryptomatte selection of each slot into its cache variant (only when it changed:
    /// a new look re-decodes the frames in the background, the previous image stays shown meanwhile).
    pub fn sync_crypto_looks(&mut self) {
        let mode = self.outliner.mode;
        let mut changed = false;
        for which in 0..2 {
            let active = self.crypto_active(which);
            let sel = &self.outliner.selected;
            let c = if which == 0 { self.a.as_mut() } else { self.b.as_mut() };
            let Some(c) = c else { continue };
            let look = active.and_then(|n| {
                let s = sel.get(&n).filter(|s| !s.is_empty())?;
                Some(crate::cryptomatte::Look::new(mode, &n, s.iter().copied()))
            });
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
        let names = self.outliner_names(layer).map(|(_, n)| n);
        let names = names.as_ref();
        let Some(sel) = self.outliner.selected.get(layer) else { return String::new() };
        let mut v: Vec<String> =
            sel.iter().map(|b| names.and_then(|n| n.get(b)).cloned().unwrap_or_else(|| format!("<{b:08x}>"))).collect();
        v.sort_by_key(|n| n.to_lowercase());
        v.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_pick, apply_pick_many, outliner_match, NameTree, Pick};
    use std::collections::{BTreeSet, HashMap};

    fn tree(names: &[&str]) -> NameTree {
        let m: HashMap<u32, String> = names.iter().enumerate().map(|(i, n)| (i as u32 + 1, n.to_string())).collect();
        NameTree::build(&m)
    }

    /// Visible rows as "depth:label".
    fn shown(t: &NameTree, folded: &[&str], filter: &str) -> Vec<String> {
        let m = t.matches(filter);
        let m = (!filter.is_empty()).then_some(m.as_slice());
        t.visible(|p| folded.contains(&p), m)
            .into_iter()
            .map(|n| format!("{}:{}", t.nodes[n].depth - 1, t.nodes[n].label))
            .collect()
    }

    #[test]
    fn hierarchy() {
        let t = tree(&[
            "/root/geo/ball",
            "/root/geo/crate_01",
            "/root/set/ground",
            "/root/set",
            "wood",
            "/a/b/c/x",
            "/a/b/c/y",
        ]);
        assert_eq!(
            shown(&t, &[], ""),
            ["0:a/b/c", "1:x", "1:y", "0:root", "1:geo", "2:ball", "2:crate_01", "1:set", "2:ground", "0:wood"]
        );
        // "/root/set" is an object and a group: its row stands for both
        let set = t.nodes.iter().position(|n| n.path == "/root/set").unwrap();
        assert_eq!(t.nodes[set].id.as_ref().map(|i| i.1.as_str()), Some("/root/set"));
        assert_eq!(t.ids(set).len(), 2);
        assert_eq!(t.ids(0).len(), 7);
        // folding hides the subtree
        assert_eq!(shown(&t, &["/root/geo", "/a/b/c"], "")[..4], ["0:a/b/c", "0:root", "1:geo", "1:set"]);
        // filter: branches with matches, unfolded
        assert_eq!(shown(&t, &["/root"], "crate"), ["0:root", "1:geo", "2:crate_01"]);
        assert!(shown(&t, &[], "nothing").is_empty());
    }

    #[test]
    fn group_picks() {
        let mut s: BTreeSet<u32> = [9].into();
        apply_pick_many(&mut s, &[1, 2], Pick::Toggle);
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [1, 2, 9]);
        apply_pick_many(&mut s, &[1, 2], Pick::Toggle);
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [9]);
        apply_pick_many(&mut s, &[1, 9], Pick::Toggle);
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [1, 9]);
        apply_pick_many(&mut s, &[3, 4], Pick::Replace);
        assert_eq!(s.iter().copied().collect::<Vec<_>>(), [3, 4]);
    }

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
