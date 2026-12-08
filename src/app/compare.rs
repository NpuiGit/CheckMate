//! Comparaison A / B : choix de B, modes, wipe, superposition.

use super::*;

/// Comparaison A / B : mode, wipe, superposition, différence, décalage de B.
pub struct Compare {
    pub b_enabled: bool,
    pub mode: Mode,
    pub ov_style: usize,
    pub matte_channels: [bool; 4],
    /// source du matte en superposition : 0 auto, 1 A, 2 B (remis en auto au changement de média)
    pub matte_src: u8,
    /// mode de comparaison quitté quand B a disparu (chargement raté…), rétabli au prochain B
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
    /// B proposée quand on active B : plate pour roto/paint, sinon version précédente.
    pub(super) fn default_b(&self, v: &Version) -> Option<Version> {
        let shot = self.shot(&v.shot)?;
        let plate = shot.plate(Some(v)).cloned();
        if matches!(role(&v.dept), Role::Roto | Role::Paint)
            && plate.as_ref().map(|p| p.key() != v.key()).unwrap_or(false)
        {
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
        let plate = self.shot(&v.shot).and_then(|s| s.plate(Some(v)).cloned());
        if role(&v.dept) == Role::Roto && plate.is_some() {
            self.set_b(plate.as_ref(), None);
            self.cmp.ov_style = 0;
            self.set_mode(Mode::Overlay);
        } else if role(&v.dept) == Role::Paint && plate.is_some() {
            self.set_b(plate.as_ref(), None);
            self.set_mode(Mode::Wipe);
        } else {
            self.set_b(None, None);
            self.set_mode(Mode::A);
        }
    }

    pub fn set_b(&mut self, v: Option<&Version>, seq: Option<Arc<Sequence>>) {
        self.cmp.matte_src = 0;
        log::info!("B : {}", v.map(|v| v.name.clone()).unwrap_or_else(|| "(aucune)".into()));
        if let Some(b) = self.b.take() {
            self.cache.drop_clip(b.shared.uid);
        }
        self.view.shown[1] = None;
        if let Some(v) = v {
            if let Some(mut clip) = self.make_clip(v, seq) {
                self.setup_color(&mut clip);
                let still = clip.shared.is_still() || self.a.as_ref().map(|a| a.shared.is_still()).unwrap_or(false);
                if still
                    || clip.kind == FileKind::Movie
                    || self.a.as_ref().map(|a| a.kind == FileKind::Movie).unwrap_or(false)
                {
                    self.cmp.align_starts = true;
                }
                self.b = Some(clip);
            }
        }
        self.fit_range();
        let off = self.b_offset();
        self.timeline.missing_b =
            self.b.as_ref().map(|b| b.shared.bad_frames().into_iter().map(|f| f - off).collect()).unwrap_or_default();
        self.cmp.b_enabled = self.b.is_some() || (v.is_some() && self.cmp.b_enabled);
        if self.b.is_none() {
            self.cmp.b_enabled = v.is_some() && self.cmp.b_enabled;
            if self.cmp.mode != Mode::A {
                // mode de comparaison mis de côté : il revient dès qu'un B est rechargé
                if !matches!(self.cmp.mode, Mode::B) {
                    self.cmp.restore = Some(self.cmp.mode);
                }
                self.cmp.mode = Mode::A;
            }
        }
        self.request();
    }

    pub fn b_toggled(&mut self, on: bool) {
        if on {
            self.cmp.b_enabled = true;
            if self.b.is_none() {
                if let Some(a) = &self.a {
                    let va = a.version.clone();
                    if let Some(cand) = self.default_b(&va) {
                        self.set_b(Some(&cand), None);
                        self.center_wipe();
                        let m = if role(&va.dept) == Role::Roto { Mode::Overlay } else { self.cmp_mode_for_new_b() };
                        self.set_mode(m);
                    }
                }
            }
        } else {
            self.set_b(None, None);
            self.cmp.b_enabled = false;
        }
    }

    /// Mode à prendre quand un B arrive alors qu'on affiche A ou B seule : le mode de comparaison
    /// que le remplacement de B a dû quitter (ex. Différence), sinon Split.
    pub(super) fn cmp_mode_for_new_b(&mut self) -> Mode {
        self.cmp.restore.take().filter(|m| !matches!(m, Mode::A | Mode::B)).unwrap_or(Mode::Wipe)
    }

    pub fn read_in_b(&mut self, v: &Version) {
        let before = self.cmp.mode;
        self.set_b(Some(v), None);
        self.cmp.b_enabled = self.b.is_some();
        if self.b.is_some() && role(&v.dept) == Role::Roto {
            self.set_mode(Mode::Overlay);
        } else if self.b.is_some() && matches!(self.cmp.mode, Mode::A | Mode::B) {
            // garder le mode de comparaison en cours (Différence, Superposition…) : seul A / B seule passe en Split
            let m = if matches!(before, Mode::A | Mode::B) { self.cmp_mode_for_new_b() } else { before };
            self.center_wipe();
            self.set_mode(m);
        }
    }

    pub fn center_wipe(&mut self) {
        self.cmp.wipe_pos = None;
        self.cmp.wipe_angle = 90.0;
    }

    /// La roto peut être en A (plate en B) ou en B (plate en A) : le matte vient du slot qui porte la roto.
    pub fn matte_from_b(&self) -> bool {
        match self.cmp.matte_src {
            1 => return false,
            2 => return true,
            _ => {}
        }
        // AOV de données (masque embarqué) d'un seul côté : c'est lui le matte
        let is_aov = |c: &ClipState| c.layer.as_deref().map(|l| l != readers::CONTACT).unwrap_or(false);
        let la = self.a.as_ref().map(is_aov).unwrap_or(false);
        let lb = self.b.as_ref().map(is_aov).unwrap_or(false);
        if la != lb {
            return lb;
        }
        let va = self.a.as_ref().map(|c| &c.version);
        let vb = self.b.as_ref().map(|c| &c.version);
        if va.map(|v| role(&v.dept) == Role::Roto).unwrap_or(false) {
            return false;
        }
        let plate = pipeline::current().plate_dept();
        vb.map(|vb| role(&vb.dept) == Role::Roto || (va.map(|v| v.dept == plate).unwrap_or(false) && vb.dept != plate))
            .unwrap_or(false)
    }

    /// Versions du shot de A (département de A, puis labo, puis les autres) : (libellé, version).
    pub fn version_items(&self) -> Vec<(String, Version)> {
        let Some(a) = &self.a else { return vec![] };
        let Some(shot) = self.shot(&a.version.shot) else { return vec![] };
        let pipe = pipeline::current();
        let plate = pipe.plate_dept();
        let names = pipe.dept_names();
        let mut order: Vec<&str> = vec![a.version.dept.as_str(), plate.as_str()];
        for d in names.iter() {
            if !order.contains(&d.as_str()) {
                order.push(d);
            }
        }
        let mut out = vec![];
        for dn in order {
            // seulement les départements cochés dans le filtre du navigateur (le département de A reste listé)
            if self.browser.filter_active && !self.browser.dept_filter.contains(dn) && dn != a.version.dept {
                continue;
            }
            if let Some(d) = shot.dept(dn) {
                for v in &d.versions {
                    out.push((format!("{} · {}", dn, v.short()), v.clone()));
                }
            }
        }
        out
    }

    pub fn cycle_b(&mut self, d: i64) {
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

    /// Copie le contenu du slot A dans B (même version, même séquence, mêmes réglages de couleur, AOV et pixel ratio).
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
