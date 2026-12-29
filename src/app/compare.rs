//! A / B comparison: B choice, modes, wipe, overlay.

use super::*;

/// A / B comparison: mode, wipe, overlay, difference, B offset.
pub struct Compare {
    pub b_enabled: bool,
    pub mode: Mode,
    pub ov_style: usize,
    pub matte_channels: [bool; 4],
    /// matte source in overlay: 0 auto, 1 A, 2 B (reset to auto on media change)
    pub matte_src: u8,
    /// comparison mode left when B disappeared (failed load…), restored on the next B
    pub restore: Option<Mode>,
    pub opacity: f32,
    pub tint: egui::Color32,
    pub diff_gain: f32,
    pub align_starts: bool,
    pub b_offset_user: i64,
    pub wipe_pos: Option<[f32; 2]>,
    pub wipe_angle: f32,
}

impl App {
    /// B offered when B is enabled: plate for roto/paint, otherwise the previous version.
    pub(super) fn default_b(&self, v: &Version) -> Option<Version> {
        let shot = self.shot_of(v)?;
        let plate = shot.plate(Some(v)).cloned();
        if matches!(role(v), Role::Roto | Role::Paint) && plate.as_ref().map(|p| p.key() != v.key()).unwrap_or(false) {
            return plate;
        }
        let d = shot.dept(&v.dept);
        let vs: Vec<&Version> =
            d.map(|d| d.versions.iter().filter(|x| x.key() != v.key()).collect()).unwrap_or_default();
        let mut older: Vec<&Version> =
            vs.iter().filter(|x| x.number < v.number && x.branch == v.branch).copied().collect();
        if older.is_empty() {
            older = vs.iter().filter(|x| x.number < v.number).copied().collect();
        }
        if older.is_empty() {
            older = vs.clone();
        }
        if let Some(o) = older.first() {
            return Some((*o).clone());
        }
        plate.filter(|p| p.key() != v.key())
    }

    pub(super) fn auto_pair(&mut self, v: &Version) {
        let plate = self.shot_of(v).and_then(|s| s.plate(Some(v)).cloned());
        if role(v) == Role::Roto && plate.is_some() {
            self.set_b(plate.as_ref(), None);
            self.cmp.ov_style = 0;
            self.set_mode(Mode::Overlay);
        } else if role(v) == Role::Paint && plate.is_some() {
            self.set_b(plate.as_ref(), None);
            self.set_mode(Mode::Wipe);
        } else {
            self.set_b(None, None);
            self.set_mode(Mode::A);
        }
    }

    pub fn set_b(&mut self, v: Option<&Version>, seq: Option<Arc<Sequence>>) {
        // no B in an edit
        if self.asm.on {
            return;
        }
        self.cmp.matte_src = 0;
        log::info!("B : {}", v.map(|v| v.name.clone()).unwrap_or_else(|| "(aucune)".into()));
        let shared = self.ab_shared();
        if let Some(b) = self.b.take().filter(|_| !shared) {
            self.cache.drop_clip(b.shared.uid);
        }
        self.view.shown[1] = None;
        if let Some(v) = v {
            if let Some(mut clip) = self.make_clip(v, seq, 1) {
                self.setup_color(&mut clip);
                let still = clip.shared.is_still() || self.a.as_ref().map(|a| a.shared.is_still()).unwrap_or(false);
                if still
                    || clip.kind == FileKind::Movie
                    || self.a.as_ref().map(|a| a.kind == FileKind::Movie).unwrap_or(false)
                {
                    self.cmp.align_starts = true;
                }
                self.b = Some(clip);
                self.reset_speed();
                // A sets the frame rate, B only when A has none
                if let [None, Some(fps)] = self.slot_fps() {
                    self.play.fps_text = fps.to_string();
                }
            }
        }
        // sound of the replaced B: stop its decode and free its track
        self.prune_audio();
        self.fit_range();
        let off = self.b_offset();
        self.timeline.missing_b =
            self.b.as_ref().map(|b| b.shared.bad_frames().into_iter().map(|f| f - off).collect()).unwrap_or_default();
        self.cmp.b_enabled = self.b.is_some() || (v.is_some() && self.cmp.b_enabled);
        if self.b.is_none() {
            self.cmp.b_enabled = v.is_some() && self.cmp.b_enabled;
            if self.cmp.mode != Mode::A {
                // comparison mode set aside: it comes back as soon as a B is reloaded
                if !matches!(self.cmp.mode, Mode::B) {
                    self.cmp.restore = Some(self.cmp.mode);
                }
                self.cmp.mode = Mode::A;
            }
        }
        self.request();
    }

    pub fn b_toggled(&mut self, on: bool) {
        if self.asm.on {
            return;
        }
        if on {
            self.cmp.b_enabled = true;
            if self.b.is_none() {
                if let Some(a) = &self.a {
                    let va = a.version.clone();
                    if let Some(cand) = self.default_b(&va) {
                        self.set_b(Some(&cand), None);
                        self.center_wipe();
                        let m = if role(&va) == Role::Roto { Mode::Overlay } else { self.cmp_mode_for_new_b() };
                        self.set_mode(m);
                    }
                }
            }
        } else {
            self.set_b(None, None);
            self.cmp.b_enabled = false;
        }
    }

    /// Mode to use when a B arrives while A or B alone is shown: the comparison mode
    /// that replacing B had to leave (e.g. Difference), otherwise Split.
    pub(super) fn cmp_mode_for_new_b(&mut self) -> Mode {
        self.cmp.restore.take().filter(|m| !matches!(m, Mode::A | Mode::B)).unwrap_or(Mode::Wipe)
    }

    pub fn read_in_b(&mut self, v: &Version) {
        let before = self.cmp.mode;
        self.set_b(Some(v), None);
        self.cmp.b_enabled = self.b.is_some();
        if self.b.is_some() && role(v) == Role::Roto {
            self.set_mode(Mode::Overlay);
        } else if self.b.is_some() && matches!(self.cmp.mode, Mode::A | Mode::B) {
            // keep the current comparison mode (Difference, Overlay…): only A / B alone switches to Split
            let m = if matches!(before, Mode::A | Mode::B) { self.cmp_mode_for_new_b() } else { before };
            self.center_wipe();
            self.set_mode(m);
        }
    }

    pub fn center_wipe(&mut self) {
        self.cmp.wipe_pos = None;
        self.cmp.wipe_angle = 90.0;
    }

    /// The roto can be in A (plate in B) or in B (plate in A): the matte comes from the slot holding the roto.
    pub fn matte_from_b(&self) -> bool {
        match self.cmp.matte_src {
            1 => return false,
            2 => return true,
            _ => {}
        }
        // data AOV (embedded matte) on one side only: that's the matte
        // a Cryptomatte view is a matte only once a selection is shown as one (matte, isolated)
        let is_aov = |c: &ClipState| {
            c.layer.as_deref().is_some_and(|l| {
                use crate::cryptomatte::LookMode;
                match crate::cryptomatte::layer_name(l) {
                    Some(_) => c.var().crypto.is_some_and(|k| matches!(k.mode, LookMode::Matte | LookMode::Isolate)),
                    None => !readers::is_contact(l),
                }
            })
        };
        let la = self.a.as_ref().map(is_aov).unwrap_or(false);
        let lb = self.b.as_ref().map(is_aov).unwrap_or(false);
        if la != lb {
            return lb;
        }
        let va = self.a.as_ref().map(|c| &c.version);
        let vb = self.b.as_ref().map(|c| &c.version);
        if va.map(|v| role(v) == Role::Roto).unwrap_or(false) {
            return false;
        }
        vb.map(|vb| role(vb) == Role::Roto || (va.is_some_and(|v| role(v) == Role::Plate) && role(vb) != Role::Plate))
            .unwrap_or(false)
    }

    /// Versions of A's shot (A's department, then labo, then the others): (label, version).
    pub fn version_items(&self) -> Vec<(String, Version)> {
        // the menu of a free sub-folder shows the folders, the header only the name
        let label = |v: &Version| if v.in_free_tree() { v.short() } else { v.label() };
        self.versions_beside_a().into_iter().map(|v| (label(v), v.clone())).collect()
    }

    /// Same, not copied: read at every interface frame, and a shot can have a thousand of them.
    pub fn versions_beside_a(&self) -> Vec<&Version> {
        let Some(a) = &self.a else { return vec![] };
        let Some(shot) = self.shot_of(&a.version) else { return vec![] };
        let pipe = pipeline::of(&shot.path);
        // the filter is the one of the sub-folder shown, A can come from another one
        let filter = self.browser.filter_active && self.browser.shots.iter().any(|s| s.path == shot.path);
        let plate = pipe.plate_dept();
        let names = pipe.dept_names();
        let mut order: Vec<&str> = vec![a.version.dept.as_str()];
        for d in std::iter::once(&plate).chain(&names) {
            if !order.contains(&d.as_str()) {
                order.push(d);
            }
        }
        let mut out = vec![];
        for dn in order {
            // only departments ticked in the browser filter (A's department stays listed)
            if filter && !self.browser.dept_filter.contains(dn) && dn != a.version.dept {
                continue;
            }
            if let Some(d) = shot.dept(dn) {
                out.extend(&d.versions);
            }
        }
        out
    }

    pub fn cycle_b(&mut self, d: i64) {
        if self.asm.on {
            return self.asm_jump(-d);
        }
        let Some(a) = &self.a else { return };
        let akey = a.version.key();
        let items: Vec<Version> = self.version_items().into_iter().map(|x| x.1).filter(|v| v.key() != akey).collect();
        if items.is_empty() {
            return;
        }
        let cur = self.b.as_ref().and_then(|b| items.iter().position(|v| v.key() == b.version.key()));
        let n = items.len() as i64;
        let i = match cur {
            Some(i) => (i as i64 + d).rem_euclid(n),
            None => {
                if d > 0 {
                    0
                } else {
                    n - 1
                }
            }
        };
        let v = items[i as usize].clone();
        self.defer(Deferred::BChanged(Some(v)));
    }

    pub fn b_changed(&mut self, v: Option<&Version>) {
        let before = self.cmp.mode;
        self.set_b(v, None);
        if self.b.is_some() {
            self.cmp.b_enabled = true;
            self.center_wipe();
            if matches!(self.cmp.mode, Mode::A | Mode::B) {
                let m = if matches!(before, Mode::A | Mode::B) { self.cmp_mode_for_new_b() } else { before };
                self.set_mode(m);
            }
        }
    }

    /// Copies slot A's contents to B (same version, same sequence, same color settings, AOV and pixel ratio).
    pub fn copy_a_to_b(&mut self) {
        let Some(a) = &self.a else { return };
        let (v, seq, layer, cs, view, par) =
            (a.version.clone(), a.seq.clone(), a.layer.clone(), a.colorspace.clone(), a.view.clone(), a.par_over);
        self.cmp.b_enabled = true;
        self.set_b(Some(&v), Some(seq));
        let mut b = self.b.take();
        if let Some(c) = b.as_mut() {
            c.layer = layer;
            c.colorspace = cs;
            c.view = view;
            c.par_over = par;
            self.apply_color(c);
        }
        self.b = b;
        self.view.shown[1] = None;
        if self.cmp.mode == Mode::A {
            self.set_mode(Mode::Wipe);
            self.center_wipe();
        }
        self.after_color();
        self.request();
    }

    pub fn set_mode(&mut self, m: Mode) {
        log::info!("mode {:?}", m);
        let m = if self.b.is_none() { Mode::A } else { m };
        if self.b.is_some() {
            self.cmp.restore = None;
        }
        if m == Mode::Wipe && self.cmp.mode != Mode::Wipe {
            self.center_wipe();
        }
        if (m == Mode::Side) != (self.cmp.mode == Mode::Side) {
            self.view.need_fit = true;
        }
        self.cmp.mode = m;
        self.request();
    }
}

// ====================================================================== hotkeys
use egui::Key;

/// Comparison modes, in `MODES` order (Ctrl+1…6); label: that of `MODES`.
pub const HK_MODES: [Action; 6] = [
    Action::new("compare.mode_a", Group::Compare, MODES[0].2, &[ctrl(Key::Num1)], |app, _| app.set_mode(MODES[0].0)),
    Action::new("compare.mode_b", Group::Compare, MODES[1].2, &[ctrl(Key::Num2)], |app, _| app.set_mode(MODES[1].0)),
    Action::new("compare.mode_side", Group::Compare, MODES[2].2, &[ctrl(Key::Num3)], |app, _| app.set_mode(MODES[2].0)),
    Action::new("compare.mode_wipe", Group::Compare, MODES[3].2, &[ctrl(Key::Num4)], |app, _| app.set_mode(MODES[3].0)),
    Action::new("compare.mode_diff", Group::Compare, MODES[4].2, &[ctrl(Key::Num5)], |app, _| app.set_mode(MODES[4].0)),
    Action::new("compare.mode_overlay", Group::Compare, MODES[5].2, &[ctrl(Key::Num6)], |app, _| {
        app.set_mode(MODES[5].0)
    }),
];
pub const HK_NEXT_B: Action =
    Action::new("compare.next_b", Group::Compare, "Version B suivante", &[plain(Key::ArrowUp)], |app, _| {
        app.cycle_b(1)
    });
pub const HK_PREV_B: Action =
    Action::new("compare.prev_b", Group::Compare, "Version B précédente", &[plain(Key::ArrowDown)], |app, _| {
        app.cycle_b(-1)
    });

pub(super) const ACTIONS: &[Action] =
    &[HK_MODES[0], HK_MODES[1], HK_MODES[2], HK_MODES[3], HK_MODES[4], HK_MODES[5], HK_NEXT_B, HK_PREV_B];
