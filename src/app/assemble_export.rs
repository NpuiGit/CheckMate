//! The edit described for its export (`export_ui::Plan`): its shots, their media, their drawings and the view, as they
//! are now. Changing the edit afterwards doesn't change it.

use super::*;
use crate::edit::Item;
use crate::export_ui::{Drawings, Plan, PlanClip, PlanOptions, PlanShot};

/// Drawings of notes, with the frames they are shown on.
fn drawings(notes: &[crate::annotations::Note]) -> Drawings {
    let drawn = notes.iter().filter(|n| !n.shapes.is_empty());
    drawn.map(|n| (n.frame_in, n.frame_out, n.shapes.clone())).collect()
}

/// What is burnt in about a shot: "sh_0010 · compositing · v012 · EXR"; for a file, its name.
fn shot_tag(i: &Item) -> String {
    let s = &i.source;
    if s.shot.is_empty() {
        let name = shot_name(s);
        // the name of a file has its extension already
        let has = Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case(&i.format));
        return if has { name.to_string() } else { format!("{name} · {}", i.format) };
    }
    let version = if s.number > 0 { format!("v{:03}", s.number) } else { s.name.clone() };
    let parts = [s.shot.clone(), s.dept.clone(), version, i.format.clone()];
    parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · ")
}

impl App {
    /// What the frames `lo..=hi` of the edit show.
    pub fn asm_plan(&mut self, lo: i64, hi: i64, o: PlanOptions) -> Plan {
        let parts = self.asm.edit.parts(lo, hi);
        let base = self.asm.base_size();
        let aspect = self.crop.aspect();
        let mut shots = HashMap::new();
        for id in parts.iter().filter_map(|p| p.id) {
            let Some(item) = self.asm.edit.get(id).filter(|_| !shots.contains_key(&id)).cloned() else { continue };
            let shapes = if o.annotations { drawings(&self.store.notes(&item.source.path).notes) } else { vec![] };
            let clip = self.asm_clip(id);
            let place = clip.map_or([0.0, 0.0, 1.0], |c| self.crop_place_of(c));
            let clip = clip.map(|c| PlanClip {
                shared: c.shared.clone(),
                layer: c.layer.clone(),
                transform: c.transform.clone(),
                par: c.par(),
            });
            let (name, tag) = (shot_name(&item.source).to_string(), shot_tag(&item));
            shots.insert(id, PlanShot { item, name, tag, clip, crop: crop_rect(base, aspect, place), shapes });
        }
        let key = self.asm_notes_key();
        Plan {
            parts,
            shots,
            base,
            grade: self.grade_for(0).filter(|_| o.grade),
            crop: self.crop.on.then_some((o.crop, self.crop.opacity, self.crop.color)),
            crop_free: crop_rect(base, aspect, [0.0, 0.0, 1.0]),
            shapes: if o.annotations { drawings(&self.store.notes(&key).notes) } else { vec![] },
            fps: o.fps,
            names: o.names,
            timecode: o.timecode,
        }
    }

    /// Where the image shown at the edit frame `pos` is; None in a hole, or for a media that can't be read.
    pub fn asm_source(&self, pos: i64) -> Option<FrameSource> {
        let i = self.asm.edit.at(pos)?;
        let c = self.asm_clip(i.id)?;
        Some(self.frame_source(c, c.shared.map(i.source_at(pos))))
    }

    /// Something is drawn in the edit: on it, or on the version of one of its shots.
    pub fn asm_has_shapes(&mut self) -> bool {
        let key = self.asm_notes_key();
        self.store.notes(&key).has_shapes()
            || self.asm.edit.items.iter().any(|i| self.store.notes(&i.source.path).has_shapes())
    }

    /// Size of the picture of each shot whose media is known, in square pixels.
    fn asm_sizes(&self) -> Vec<(u32, u32)> {
        let size = |i: &Item| {
            let c = self.asm_clip(i.id)?;
            let (w, h) = (*c.shared.size.lock())?;
            Some(((w as f32 * c.par()).round().max(1.0) as u32, h))
        };
        self.asm.edit.items.iter().filter_map(size).collect()
    }
    /// Most frequent size of the shots (the largest of those as frequent), and whether they all have it.
    pub fn asm_frequent_size(&self) -> ((u32, u32), bool) {
        let l = self.asm_sizes();
        let count = |s: &(u32, u32)| l.iter().filter(|x| *x == s).count();
        let best = l.iter().max_by_key(|s| (count(s), s.0 as u64 * s.1 as u64)).copied();
        let (bw, bh) = self.asm.base_size();
        let best = best.unwrap_or((bw.round() as u32, bh.round() as u32));
        (best, l.iter().all(|s| *s == best))
    }

    /// Shots whose media can't be read at all, in the order of the edit: black in the export.
    pub fn asm_unreadable(&self) -> Vec<String> {
        let bad = |i: &&Item| match self.asm_clip(i.id) {
            Some(c) => c.shared.movie_error().is_some(),
            None => self.asm.failed.contains_key(&i.id),
        };
        let mut l: Vec<String> =
            self.asm.edit.items.iter().filter(bad).map(|i| shot_name(&i.source).to_string()).collect();
        l.dedup();
        l
    }
}
