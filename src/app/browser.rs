//! Browser: project and sub-folder shown, shots, versions, manual validation, department filter.

use super::*;

#[derive(Clone, PartialEq)]
pub enum Selection {
    Shot(String),
    Version(String, String),
    /// folder of a free sub-folder: (date, path below it)
    Folder(String, String),
}

/// What the listing of a sub-folder found on the disk.
#[derive(Clone, Copy, PartialEq)]
pub enum Listed {
    /// the root of the project doesn't answer
    NoRoot,
    /// the root is there, not the folder
    NoFolder,
    Read,
}

/// Browser: shots of the project's sub-folder, expanded tree, selection, filters.
pub struct BrowserState {
    pub shots: Vec<Shot>,
    /// shots needed outside the tree, whatever the project and sub-folder shown: those of A and B, and the
    /// bookmarked ones
    pub kept: Vec<Shot>,
    pub shots_msg: String,
    /// result of the last listing, for the message
    pub listed: Listed,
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
    /// number of the last root scan (results of an older scan are ignored)
    pub scan_gen: u64,
    /// bookmarked shots whose folder wasn't found
    pub gone: HashSet<PathBuf>,
    /// bookmarked media outside the sub-folders → it is on the disk (absent: not checked yet)
    pub media_there: HashMap<String, bool>,
    /// the shot list is being read
    pub listing: bool,
    /// element to show in the tree as soon as it is read
    pub reveal: Option<Reveal>,
    /// project id → its root answered (checked in the background when the project menu opens)
    pub reachable: HashMap<String, bool>,
    pub reach_checked: Option<Instant>,
}

impl App {
    // ============================================================ browser
    /// Shot of the tree.
    pub fn shot(&self, name: &str) -> Option<&Shot> {
        self.browser.shots.iter().find(|s| s.name == name)
    }
    /// Shot a version belongs to, even if the browser shows another project or sub-folder.
    pub fn shot_of(&self, v: &Version) -> Option<&Shot> {
        if v.shot.is_empty() {
            return None;
        }
        let all = || {
            self.browser
                .shots
                .iter()
                .chain(&self.browser.kept)
                .filter(|s| s.name == v.shot && v.path.starts_with(&s.path))
        };
        // just after a rescan, the one of the tree isn't read yet
        all().find(|s| s.scanned).or_else(|| all().next())
    }
    /// Version from its shot and its key (which is its path: the same shot name in two projects isn't a problem).
    pub fn version(&self, shot: &str, key: &str) -> Option<&Version> {
        let all = self.browser.shots.iter().chain(&self.browser.kept);
        all.filter(|s| s.name == shot).find_map(|s| s.find_version(key))
    }
    /// Applies a change to a version, in the tree and in the kept shots.
    pub(super) fn edit_version(&mut self, shot: &str, key: &str, mut f: impl FnMut(&mut Version)) {
        let all = self.browser.shots.iter_mut().chain(&mut self.browser.kept);
        all.filter(|s| s.name == shot).filter_map(|s| s.find_version_mut(key)).for_each(&mut f);
    }

    // ============================================================ project and sub-folder shown
    /// Shows another project, on its last sub-folder.
    pub fn show_project(&mut self, id: &str) {
        if self.projects.active().is_some_and(|p| p.id == id) {
            return;
        }
        self.store_view();
        self.projects.set_active(id);
        self.projects_changed();
    }

    /// Shows another sub-folder of the project.
    pub fn show_folder(&mut self, folder: &str) {
        let Some(p) = self.projects.active() else { return };
        if p.active().is_some_and(|f| f.name == folder) {
            return;
        }
        self.store_view();
        if let Some(p) = self.projects.active_mut() {
            p.folder = folder.into();
        }
        self.projects_changed();
    }

    /// The projects, their settings or the one shown have changed: saves them, then reads the sub-folder shown.
    /// A and B stay loaded.
    pub fn projects_changed(&mut self) {
        self.projects.save();
        self.use_projects();
        self.browser.reveal = None;
        self.browser.selected = None;
        self.browser.filter_text.clear();
        self.browser.expanded_ignored.clear();
        self.scan_root();
    }

    /// A project other than the one shown has changed.
    pub fn projects_edited(&mut self) {
        self.projects.save();
        pipeline::set_places(self.projects.places());
    }

    /// Settings of every sub-folder, those of the one shown, and what the browser remembers of it.
    pub(super) fn use_projects(&mut self) {
        pipeline::set_places(self.projects.places());
        let act = self.projects.active();
        let pipe = act.and_then(|p| p.active()).cloned().unwrap_or_default();
        let view = act.and_then(|p| p.views.get(&pipe.name)).cloned().unwrap_or_default();
        let (depts, active) = view.filter(&pipe.filter_names());
        self.browser.dept_filter = depts.into_iter().collect();
        self.browser.filter_active = active;
        self.browser.expanded = view.expanded.into_iter().collect();
        self.browser.collapsed_depts = view.collapsed_depts.into_iter().collect();
        self.browser.collapsed_groups = view.collapsed_groups.into_iter().collect();
        pipeline::set_current(pipe);
    }

    /// Notes in the project what the browser shows of its sub-folder (written by `Store::save`).
    pub fn store_view(&mut self) {
        let Some(p) = self.projects.active_mut() else { return };
        let Some(f) = p.active() else { return };
        let (folder, names) = (f.name.clone(), f.filter_names());
        let b = &self.browser;
        let mut expanded: Vec<String> = b.expanded.iter().cloned().collect();
        expanded.sort();
        let mut collapsed_depts: Vec<_> = b.collapsed_depts.iter().cloned().collect();
        collapsed_depts.sort();
        let mut collapsed_groups: Vec<_> = b.collapsed_groups.iter().cloned().collect();
        collapsed_groups.sort();
        let all = names.iter().all(|d| b.dept_filter.contains(d));
        let depts = (!all).then(|| names.iter().filter(|d| b.dept_filter.contains(*d)).cloned().collect());
        let view = crate::projects::View {
            expanded,
            collapsed_depts,
            collapsed_groups,
            depts,
            known: names,
            filter_active: b.filter_active,
        };
        p.folder = folder.clone();
        p.views.insert(folder, view);
    }

    pub(super) fn update_shots_msg(&mut self, listed: Listed) {
        let Some(p) = self.projects.active() else {
            self.browser.shots_msg.clear();
            return;
        };
        let pipe = p.active().cloned().unwrap_or_default();
        let dir = pipe.shots_dir(&p.root_path()).display().to_string();
        self.browser.shots_msg = if !self.browser.shots.is_empty() {
            crate::tf!("{} éléments dans {}.\nDépliez un élément pour voir les sorties par département ; double-cliquez une version pour la lire.", "{} items in {}.\nExpand an item to see outputs by department; double-click a version to play it.", self.browser.shots.len(), dir)
        } else if listed == Listed::NoRoot {
            crate::tf!("Projet injoignable\n{}\n\nVérifiez l'accès au serveur, puis rescannez (⟳). Le chemin du projet se change dans Réglages > Projets.", "Project unreachable\n{}\n\nCheck the access to the server, then rescan (⟳). The project path can be changed in Settings > Projects.", p.root)
        } else if listed == Listed::NoFolder && pipe.is_free() {
            crate::tf!("Pas de dossier « {} » dans ce projet\n{dir}\n\nIl s'affichera ici dès qu'il existera (⟳). CheckMate ne crée aucun dossier.", "No “{}” folder in this project\n{dir}\n\nIt will show here as soon as it exists (⟳). CheckMate creates no folder.", pipe.name)
        } else {
            let tree = if pipe.is_free() {
                format!("{}\\{}", pipe.free.path.trim_matches(['/', '\\']), crate::i18n::tr("<un dossier par envoi>"))
            } else {
                pipe.shown(&pipe.tree)
            };
            let tree = tree.replace('/', "\\");
            crate::tf!("Rien trouvé dans « {} »\n{dir}\n\nAttendu : <racine>\\{tree}\n\nRéglages > Projets pour adapter l'arborescence.", "Nothing found in “{}”\n{dir}\n\nExpected: <root>\\{tree}\n\nSettings > Projects to adapt the folder tree.", pipe.name)
        };
    }

    /// Computed texts redone after a language change.
    pub fn refresh_texts(&mut self) {
        if !self.browser.listing {
            self.update_shots_msg(self.browser.listed);
        }
    }

    /// Reads the shots of the sub-folder shown, and again the bookmarked ones.
    pub fn scan_root(&mut self) {
        // the shots of A and B, for their version menus, the default B…; the bookmarked ones until they are read again
        let mut kept: Vec<Shot> = vec![];
        let ab = [&self.a, &self.b].into_iter().flatten().map(|c| &c.version);
        let ab = ab.chain(self.asm_versions()).filter_map(|v| self.shot_of(v));
        let marked = self.bookmark_paths();
        for s in ab.chain(marked.iter().filter_map(|p| self.shot_at(p))) {
            if s.scanned && !kept.iter().any(|k| k.path == s.path) {
                kept.push(s.clone());
            }
        }
        self.browser.kept = kept;
        self.browser.scan_gen += 1;
        self.prep_cache.clear();
        self.media_cache.clear();
        self.meta.cache.clear();
        self.browser.shots.clear();
        self.browser.scanning_shots.clear();
        self.browser.listing = false;
        let Some(p) = self.projects.active() else {
            self.browser.shots_msg.clear();
            return;
        };
        let (id, root) = (p.id.clone(), p.root_path());
        let pipe = pipeline::current();
        let dir = pipe.shots_dir(&root);
        self.browser.listing = true;
        self.browser.shots_msg = crate::tf!("Lecture de\n{}…", "Reading\n{}…", dir.display());
        // read in the background: the interface doesn't freeze on a slow server
        let (gen, tx, ctx) = (self.browser.scan_gen, self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let shots = scanner::scan_shot_list(&dir, &pipe);
            let listed = if !shots.is_empty() || dir.is_dir() {
                Listed::Read
            } else if root.is_dir() {
                Listed::NoFolder
            } else {
                Listed::NoRoot
            };
            let _ = tx.send(BgMsg::Reachable(id, listed != Listed::NoRoot));
            let _ = tx.send(BgMsg::ShotList(gen, shots, listed));
            ctx.request_repaint();
        });
        self.scan_bookmarks(true);
        self.check_media(true);
    }

    pub(super) fn on_shot_list(&mut self, gen: u64, shots: Vec<Shot>, listed: Listed) {
        if gen != self.browser.scan_gen {
            return;
        }
        self.browser.shots = shots;
        self.browser.listing = false;
        self.browser.scanning_shots.clear();
        self.browser.listed = listed;
        self.update_shots_msg(listed);
        // nothing read (server down): the expanded rows are kept for the next time
        if !self.browser.shots.is_empty() {
            let names: HashSet<&str> = self.browser.shots.iter().map(|s| s.name.as_str()).collect();
            self.browser.expanded.retain(|n| names.contains(n.as_str()));
        }
        for name in self.browser.expanded.clone() {
            self.expand_shot(&name);
        }
        // shots of A and B: read again without being expanded
        let ab: Vec<PathBuf> = [&self.a, &self.b].into_iter().flatten().map(|c| c.version.path.clone()).collect();
        let again: Vec<String> = self
            .browser
            .shots
            .iter()
            .filter(|s| ab.iter().any(|p| p.starts_with(&s.path)))
            .map(|s| s.name.clone())
            .collect();
        for name in again {
            self.scan_shot_bg(&name);
        }
        self.apply_reveal();
    }

    /// Checks in the background that the roots of the projects answer (project menu opened).
    pub fn check_reachable(&mut self) {
        if self.browser.reach_checked.is_some_and(|t| t.elapsed().as_secs() < 10) {
            return;
        }
        self.browser.reach_checked = Some(Instant::now());
        for p in &self.projects.list {
            // one thread each: a server that is down can take long to answer
            let (id, root, tx, ctx) = (p.id.clone(), p.root_path(), self.tx.clone(), self.ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(BgMsg::Reachable(id, root.is_dir()));
                ctx.request_repaint();
            });
        }
    }

    pub fn expand_shot(&mut self, name: &str) {
        self.browser.expanded.insert(name.to_string());
        self.scan_shot_bg(name);
    }

    /// Reads a shot of the tree in the background, once.
    pub(super) fn scan_shot_bg(&mut self, name: &str) {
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
        // the browser may have moved to another project or sub-folder since
        let Some(slot) = self.browser.shots.iter_mut().find(|s| s.path == shot.path) else { return };
        self.browser.scanning_shots.remove(&name);
        self.browser.kept.retain(|k| k.path != shot.path);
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
        // version scan in the background (6 at a time)
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let shot_name = name.clone();
        std::thread::spawn(move || {
            use rayon::prelude::*;
            let pool = rayon::ThreadPoolBuilder::new().num_threads(6).build().unwrap();
            pool.install(|| {
                to_scan.par_iter().for_each(|(k, p)| {
                    let r = scanner::scan_version(p);
                    let _ = tx.send(BgMsg::VersionScanned(shot_name.clone(), k.clone(), r));
                    ctx.request_repaint();
                });
            });
        });
        self.apply_reveal();
    }

    /// (previous, next) version of the same department, same sub-folder and same branch.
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
        self.shot_of(v).and_then(|s| Self::dept_neighbours(s, v).0)
    }

    // ============================================================ manual validation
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
    /// Validates (green, warning ignored) or un-validates a version; remembered between launches.
    pub fn set_validated(&mut self, shot: &str, key: &str, on: bool) {
        let Some(path) = self.version(shot, key).map(|v| v.path.clone()) else { return };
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
        self.edit_version(shot, key, |v| v.validated = on);
        for c in [self.a.as_mut(), self.b.as_mut()].into_iter().flatten() {
            if c.version.path == path {
                c.version.validated = on;
            }
        }
    }

    /// Compares the frame range with the previous version only. Returns true if changed.
    pub(super) fn check_range(&mut self, shot: &str, key: &str) -> bool {
        let Some(v) = self.version(shot, key) else { return false };
        let Some(s) = self.shot_of(v) else { return false };
        // no naming, no expected range: only the missing frames are flagged
        let prev = if v.in_free_tree() { None } else { Self::dept_neighbours(s, v).0 };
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
        let mut changed = false;
        self.edit_version(shot, key, |v| {
            changed |= v.range_warning != warn;
            v.range_warning = warn.clone();
            v.validated = validated;
        });
        changed
    }

    pub(super) fn after_version_scanned(&mut self, shot: &str, key: &str) {
        self.check_range(shot, key);
        let next = self.version(shot, key).and_then(|v| Self::dept_neighbours(self.shot_of(v)?, v).1);
        if let Some(n) = next {
            if n.scanned && self.check_range(shot, &n.key()) {
                self.after_version_scanned(shot, &n.key());
            }
        }
    }

    /// Result of a version scan, unless the version was read meanwhile.
    pub(super) fn apply_version_scan(&mut self, shot: &str, key: &str, r: VersionScan) {
        self.edit_version(shot, key, |v| {
            if !v.scanned {
                let r = VersionScan { sequences: r.sequences.clone(), error: r.error.clone() };
                scanner::apply_scan(v, r);
            }
        });
    }

    pub fn ensure_scanned(&mut self, shot: &str, key: &str) {
        let Some(v) = self.version(shot, key) else { return };
        if v.scanned {
            return;
        }
        let r = scanner::scan_version(&v.path);
        self.apply_version_scan(shot, key, r);
        self.after_version_scanned(shot, key);
    }
}
