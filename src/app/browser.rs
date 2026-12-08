//! Navigateur : scan de la racine, shots, versions, validation manuelle, filtre des départements.

use super::*;

/// Filtre des départements lu dans les réglages : (départements cochés, filtre actif).
/// Premier lancement : tous les départements sont cochés. Un département apparu depuis le dernier
/// enregistrement du filtre (ex. « edit_cut ») arrive coché lui aussi.
pub(super) fn filter_from_settings(settings: &Settings, depts: &[String]) -> (HashSet<String>, bool) {
    let saved = settings.get_str("filter/depts", "__all__");
    let mut set: HashSet<String> = if saved == "__all__" {
        depts.iter().cloned().collect()
    } else {
        saved.split(',').filter(|s| depts.iter().any(|d| d == s)).map(String::from).collect()
    };
    if saved != "__all__" {
        // réglages d'avant « filter/known » : seuls les départements ajoutés depuis sont nouveaux
        let known = settings.get_str("filter/known", "");
        let new = |d: &String| {
            if known.is_empty() {
                pipeline::ADDED_DEPTS.contains(&d.as_str())
            } else {
                !known.split(',').any(|k| k == d)
            }
        };
        set.extend(depts.iter().filter(|d| new(d)).cloned());
    }
    let active = settings.get_bool("filter/active", false);
    (set.clone(), active && set.len() < depts.len())
}

#[derive(Clone, PartialEq)]
pub enum Selection {
    Shot(String),
    Version(String, String),
}

/// Navigateur : racine, shots, arbre déplié, sélection, filtres.
pub struct BrowserState {
    pub root_text: String,
    pub shots: Vec<Shot>,
    pub shots_msg: String,
    pub expanded: HashSet<String>,
    pub collapsed_depts: HashSet<(String, String)>,
    pub collapsed_groups: HashSet<(String, String, String)>,
    pub expanded_ignored: HashSet<(String, String)>,
    pub scanning_shots: HashSet<String>,
    pub selected: Option<Selection>,
    pub scroll_to_selected: bool,
    pub filter_text: String,
    pub dept_filter: HashSet<String>,
    pub filter_active: bool,
    /// n° du dernier scan de la racine (les résultats d'un scan plus ancien sont ignorés)
    pub scan_gen: u64,
    pub scan_keep_expanded: HashSet<String>,
}

impl App {
    // ============================================================ navigateur
    pub fn shot(&self, name: &str) -> Option<&Shot> {
        self.browser.shots.iter().find(|s| s.name == name)
    }
    pub fn shot_mut(&mut self, name: &str) -> Option<&mut Shot> {
        self.browser.shots.iter_mut().find(|s| s.name == name)
    }
    pub fn version(&self, shot: &str, key: &str) -> Option<&Version> {
        self.shot(shot)?.find_version(key)
    }

    /// Choisit le profil pipeline : fichier posé à la racine du projet, sinon profil choisi dans les réglages.
    pub fn select_pipeline(&mut self, root: &Path) {
        let named = || {
            let saved = self.settings.get_str("pipeline/active", pipeline::BUILTIN_NAME);
            let name = pipeline::current_profile_name(&saved);
            pipeline::list_profiles().into_iter().find(|p| p.name == name).unwrap_or_default()
        };
        let (p, src) = match pipeline::project_profile(root) {
            Some((f, Ok(p))) => {
                let n = p.name.clone();
                (p, crate::tf!("« {n} » (fichier du projet {})", "“{n}” (project file {})", f.display()))
            }
            Some((f, Err(e))) => {
                log::warn!("{} : {e}", f.display());
                let p = named();
                let n = p.name.clone();
                (
                    p,
                    crate::tf!(
                        "« {n} » — le fichier du projet {} est illisible : {e}",
                        "“{n}” — the project file {} is unreadable: {e}",
                        f.display()
                    ),
                )
            }
            None => {
                let p = named();
                let n = p.name.clone();
                (p, crate::tf!("« {n} » (réglages de ce poste)", "“{n}” (this workstation's settings)"))
            }
        };
        pipeline::set_current(p);
        self.pipe_source = src;
        // filtre des départements : relu pour la liste de départements du profil
        let depts = pipeline::current().dept_names();
        let (f, active) = filter_from_settings(&self.settings, &depts);
        self.browser.dept_filter = f;
        self.browser.filter_active =
            active || (self.browser.filter_active && self.browser.dept_filter.len() < depts.len());
    }

    pub(super) fn update_shots_msg(&mut self, root: &str) {
        if self.browser.shots.is_empty() {
            let tree = pipeline::current().tree.replace('/', "\\");
            self.browser.shots_msg = crate::tf!("Aucun shot trouvé dans\n{root}\n\nAttendu (profil pipeline) : <racine>\\{tree}\n\nRéglages > Pipeline pour adapter l'arborescence.", "No shot found in\n{root}\n\nExpected (pipeline profile): <root>\\{tree}\n\nSettings > Pipeline to adapt the folder tree.");
        } else {
            self.browser.shots_msg = crate::tf!("{} shots dans {}.\nDépliez un shot pour voir les sorties par département ; double-cliquez une version pour la lire.", "{} shots in {}.\nExpand a shot to see outputs by department; double-click a version to play it.", self.browser.shots.len(), root);
        }
    }

    /// Textes calculés (messages, provenance du profil) refaits après un changement de langue.
    pub fn refresh_texts(&mut self) {
        let root = self.browser.root_text.trim().trim_matches('"').to_string();
        self.select_pipeline(Path::new(&root));
        if !root.is_empty() {
            self.update_shots_msg(&root);
        }
    }

    pub fn scan_root(&mut self) {
        let root = self.browser.root_text.trim().trim_matches('"').to_string();
        if root.is_empty() {
            return;
        }
        self.select_pipeline(Path::new(&root));
        self.settings.set("root", root.clone());
        // la liste des shots se lit en tâche de fond : l'interface ne gèle pas sur un serveur lent
        if self.browser.scan_gen == 0 || !self.browser.shots.is_empty() {
            self.browser.scan_keep_expanded = self.browser.expanded.clone();
        }
        self.browser.scan_gen += 1;
        self.prep_cache.clear();
        self.media_cache.clear();
        self.meta.cache.clear();
        self.browser.shots.clear();
        self.browser.scanning_shots.clear();
        self.browser.shots_msg = crate::tf!("Lecture des shots de\n{root}…", "Reading shots in\n{root}…");
        let (gen, tx, ctx) = (self.browser.scan_gen, self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let shots = scanner::scan_shot_list(Path::new(&root));
            let _ = tx.send(BgMsg::ShotList(gen, shots));
            ctx.request_repaint();
        });
    }

    pub(super) fn on_shot_list(&mut self, gen: u64, shots: Vec<Shot>) {
        if gen != self.browser.scan_gen {
            return;
        }
        let root = self.browser.root_text.trim().trim_matches('"').to_string();
        self.browser.shots = shots;
        self.browser.scanning_shots.clear();
        self.update_shots_msg(&root);
        self.browser.expanded.clear();
        for name in std::mem::take(&mut self.browser.scan_keep_expanded) {
            if self.shot(&name).is_some() {
                self.expand_shot(&name);
            }
        }
    }

    pub fn expand_shot(&mut self, name: &str) {
        self.browser.expanded.insert(name.to_string());
        let Some(s) = self.shot(name) else { return };
        if s.scanned || self.browser.scanning_shots.contains(name) {
            return;
        }
        let mut shot = s.clone();
        self.browser.scanning_shots.insert(name.to_string());
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            scanner::scan_shot(&mut shot);
            let _ = tx.send(BgMsg::ShotScanned(shot.name.clone(), shot));
            ctx.request_repaint();
        });
    }

    pub(super) fn on_shot_scanned(&mut self, name: String, shot: Shot) {
        self.browser.scanning_shots.remove(&name);
        let Some(slot) = self.shot_mut(&name) else { return };
        *slot = shot;
        let mut to_scan = vec![];
        for d in &slot.departments {
            for v in &d.versions {
                if !v.scanned {
                    to_scan.push((v.key(), v.path.clone()));
                }
            }
        }
        let keys: Vec<String> =
            slot.departments.iter().flat_map(|d| d.versions.iter().filter(|v| v.scanned).map(|v| v.key())).collect();
        for k in keys {
            self.after_version_scanned(&name, &k);
        }
        // scan des versions en tâche de fond (6 à la fois)
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let shot_name = name.clone();
        let depth = pipeline::current().version_depth;
        std::thread::spawn(move || {
            use rayon::prelude::*;
            let pool = rayon::ThreadPoolBuilder::new().num_threads(6).build().unwrap();
            pool.install(|| {
                to_scan.par_iter().for_each(|(k, p)| {
                    let r = scanner::scan_version_path(p, depth);
                    let _ = tx.send(BgMsg::VersionScanned(shot_name.clone(), k.clone(), r));
                    ctx.request_repaint();
                });
            });
        });
    }

    /// (version précédente, suivante) du même département, même sous-dossier et même branche.
    pub(super) fn dept_neighbours(shot: &Shot, v: &Version) -> (Option<Version>, Option<Version>) {
        let Some(d) = shot.dept(&v.dept) else { return (None, None) };
        if v.is_loose_movie {
            return (None, None);
        }
        let same: Vec<&Version> = d
            .versions
            .iter()
            .filter(|x| x.group == v.group && x.branch.to_lowercase() == v.branch.to_lowercase() && !x.is_loose_movie)
            .collect();
        let older = same.iter().filter(|x| x.number < v.number).max_by_key(|x| x.number).map(|x| (*x).clone());
        let newer = same.iter().filter(|x| x.number > v.number).min_by_key(|x| x.number).map(|x| (*x).clone());
        (older, newer)
    }

    pub fn prev_version(&self, v: &Version) -> Option<Version> {
        self.shot(&v.shot).and_then(|s| Self::dept_neighbours(s, v).0)
    }

    // ============================================================ validation manuelle
    pub(super) fn validated_list(&self) -> Vec<String> {
        self.settings
            .get_value("validated_versions")
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect()
    }
    pub fn is_validated(&self, path: &std::path::Path) -> bool {
        let k = path.to_string_lossy().to_string();
        self.validated_list().contains(&k)
    }
    /// Valide (vert, avertissement ignoré) ou dé-valide une version ; mémorisé entre deux lancements.
    pub fn set_validated(&mut self, shot: &str, key: &str, on: bool) {
        let Some(path) = self.shot(shot).and_then(|s| s.find_version(key)).map(|v| v.path.clone()) else { return };
        let k = path.to_string_lossy().to_string();
        let mut list = self.validated_list();
        list.retain(|x| x != &k);
        if on {
            list.push(k);
        }
        self.settings.set(
            "validated_versions",
            serde_json::Value::Array(list.into_iter().map(serde_json::Value::String).collect()),
        );
        self.settings.save();
        if let Some(v) = self.shot_mut(shot).and_then(|s| s.find_version_mut(key)) {
            v.validated = on;
        }
        for c in [self.a.as_mut(), self.b.as_mut()].into_iter().flatten() {
            if c.version.path == path {
                c.version.validated = on;
            }
        }
    }

    /// Compare la plage de frames avec la version précédente uniquement. Retourne true si changé.
    pub(super) fn check_range(&mut self, shot: &str, key: &str) -> bool {
        let Some(s) = self.shot(shot) else { return false };
        let Some(v) = s.find_version(key) else { return false };
        let (prev, _) = Self::dept_neighbours(s, v);
        let mut warn = String::new();
        if let Some(p) = prev {
            if v.scanned && p.scanned {
                if let (Some(r), Some(pr)) = (v.image_range(), p.image_range()) {
                    if r != pr {
                        warn = crate::tf!(
                            "{}-{} au lieu de {}-{} ({})",
                            "{}-{} instead of {}-{} ({})",
                            r.0,
                            r.1,
                            pr.0,
                            pr.1,
                            p.short()
                        );
                    }
                }
            }
        }
        let validated = self.is_validated(&v.path);
        let v = self.shot_mut(shot).unwrap().find_version_mut(key).unwrap();
        let changed = v.range_warning != warn;
        v.range_warning = warn;
        v.validated = validated;
        changed
    }

    pub(super) fn after_version_scanned(&mut self, shot: &str, key: &str) {
        self.check_range(shot, key);
        let next = self.shot(shot).and_then(|s| s.find_version(key).map(|v| Self::dept_neighbours(s, v).1)).flatten();
        if let Some(n) = next {
            if n.scanned && self.check_range(shot, &n.key()) {
                self.after_version_scanned(shot, &n.key());
            }
        }
    }

    pub fn ensure_scanned(&mut self, shot: &str, key: &str) {
        let Some(v) = self.version(shot, key) else { return };
        if v.scanned {
            return;
        }
        let r = scanner::scan_version_path(&v.path.clone(), pipeline::current().version_depth);
        if let Some(v) = self.shot_mut(shot).and_then(|s| s.find_version_mut(key)) {
            scanner::apply_scan(v, r);
        }
        self.after_version_scanned(shot, key);
    }
}
