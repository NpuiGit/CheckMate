//! Bookmarks of a project: a shot (or an asset), a department (always its latest version) or a version.
//! They are saved with the project (`projects`); the shots they need are read in the background and kept in
//! `BrowserState::kept`, whatever the sub-folder shown.

use super::*;
use crate::projects::Bookmark;

/// Element to show in the tree, once its shot is read.
#[derive(Clone, Debug)]
pub struct Reveal {
    pub shot: String,
    /// empty: the shot itself
    pub dept: String,
    /// folder of a free sub-folder, below the shot (a date)
    pub group: String,
    /// key of the version to select (None: the shot, or the latest version of the department)
    pub key: Option<String>,
    /// false: leave the filters as they are, even if they hide the element
    pub unfilter: bool,
}

/// What a bookmark points to.
pub enum Marked<'a> {
    /// not read yet
    Reading,
    /// no longer on the disk (or unreachable)
    Missing,
    Shot,
    Version(&'a Version),
}

/// Latest version of a department: the default plate for the plates, the most recent one in a free tree, the
/// highest number otherwise.
fn latest<'a>(shot: &'a Shot, dept: &str) -> Option<&'a Version> {
    let pipe = pipeline::of(&shot.path);
    if pipe.role(dept) == Role::Plate {
        return shot.plate(None);
    }
    let l = &shot.dept(dept)?.versions;
    if pipe.dept(dept).is_some_and(|d| d.layout == pipeline::Layout::Free) {
        return l.iter().max_by(|a, b| a.mtime.total_cmp(&b.mtime));
    }
    l.first()
}

impl App {
    pub fn bookmarks(&self) -> &[Bookmark] {
        self.projects.active().map(|p| p.bookmarks.as_slice()).unwrap_or_default()
    }

    pub fn is_bookmarked(&self, shot: &str, dept: &str, v: Option<&Version>) -> bool {
        let Some(p) = self.projects.active() else { return false };
        let (group, version) = v.map(|v| (v.group.as_str(), v.name.as_str())).unwrap_or_default();
        p.bookmarks.iter().any(|b| {
            b.shot == shot && b.dept == dept && b.version == version && b.group == group && b.folder == p.folder
        })
    }

    /// Bookmark of an element of the tree.
    pub fn bookmark_for(&self, shot: &str, dept: &str, v: Option<&Version>) -> Bookmark {
        Bookmark {
            folder: self.projects.active().and_then(|p| p.active()).map(|f| f.name.clone()).unwrap_or_default(),
            shot: shot.into(),
            dept: dept.into(),
            group: v.map(|v| v.group.clone()).unwrap_or_default(),
            version: v.map(|v| v.name.clone()).unwrap_or_default(),
        }
    }

    /// Bookmark of a folder of a free sub-folder.
    pub fn bookmark_folder(&self, shot: &str, group: &str) -> Bookmark {
        Bookmark { group: group.into(), ..self.bookmark_for(shot, "", None) }
    }

    /// Adds a bookmark, or removes it if it is there.
    pub fn toggle_bookmark(&mut self, b: Bookmark) {
        let Some(p) = self.projects.active_mut() else { return };
        if let Some(i) = p.bookmarks.iter().position(|x| *x == b) {
            p.bookmarks.remove(i);
        } else {
            // same order as the sub-folders, then by name: the list doesn't jump around
            let rank = |b: &Bookmark, p: &crate::projects::Project| {
                let f = p.folders.iter().position(|f| f.name == b.folder);
                (f, b.shot.to_lowercase(), b.dept.to_lowercase(), b.group.to_lowercase(), b.version.to_lowercase())
            };
            p.bookmarks.push(b);
            let mut l = std::mem::take(&mut p.bookmarks);
            l.sort_by_cached_key(|b| rank(b, p));
            p.bookmarks = l;
        }
        self.projects.save();
        self.scan_bookmarks(false);
    }

    /// Folders of the bookmarked shots, each once.
    pub(super) fn bookmark_paths(&self) -> Vec<PathBuf> {
        let mut l: Vec<PathBuf> = self.bookmarks().iter().filter_map(|b| self.bookmark_path(b)).collect();
        l.sort();
        l.dedup();
        l
    }

    fn bookmark_path(&self, b: &Bookmark) -> Option<PathBuf> {
        self.projects.active()?.shots_dir(&b.folder).map(|d| d.join(&b.shot))
    }

    /// Shot read from this folder, in the tree or kept.
    pub(super) fn shot_at(&self, path: &Path) -> Option<&Shot> {
        let all = || self.browser.shots.iter().chain(&self.browser.kept).filter(|s| s.path == path);
        all().find(|s| s.scanned).or_else(|| all().next())
    }

    /// What a bookmark points to right now.
    pub fn marked(&self, b: &Bookmark) -> Marked<'_> {
        let Some(path) = self.bookmark_path(b) else { return Marked::Missing };
        let Some(s) = self.shot_at(&path) else { return Marked::Reading };
        if !s.scanned {
            return Marked::Reading;
        }
        if b.dept.is_empty() && b.version.is_empty() {
            let there = b.group.is_empty() || s.departments.iter().any(|d| d.has_folder(&b.group));
            return if self.browser.gone.contains(&path) || !there { Marked::Missing } else { Marked::Shot };
        }
        let v = if b.version.is_empty() {
            latest(s, &b.dept)
        } else {
            s.dept(&b.dept).and_then(|d| d.versions.iter().find(|v| v.name == b.version && v.group == b.group))
        };
        v.map(Marked::Version).unwrap_or(Marked::Missing)
    }

    /// Reads the bookmarked shots in the background: all of them (`again`), or the ones not known yet.
    pub(super) fn scan_bookmarks(&mut self, again: bool) {
        let mut paths = self.bookmark_paths();
        paths.retain(|p| again || !self.shot_at(p).is_some_and(|s| s.scanned));
        if paths.is_empty() {
            return;
        }
        let (gen, tx, ctx) = (self.browser.scan_gen, self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            for path in paths {
                let name = scanner::file_name(&path);
                let exists = path.is_dir();
                let mut s = Shot { name, path, scanned: true, ..Default::default() };
                if exists {
                    scanner::scan_shot(&mut s);
                }
                let _ = tx.send(BgMsg::Kept(gen, s, exists));
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn on_kept(&mut self, gen: u64, s: Shot, exists: bool) {
        if gen != self.browser.scan_gen {
            return;
        }
        if exists {
            self.browser.gone.remove(&s.path);
        } else {
            self.browser.gone.insert(s.path.clone());
        }
        self.browser.kept.retain(|k| k.path != s.path);
        self.browser.kept.push(s);
    }

    /// Shows a bookmark in the tree (in its sub-folder) and selects it.
    pub fn open_bookmark(&mut self, b: &Bookmark) {
        let key = match self.marked(b) {
            Marked::Version(v) if !b.version.is_empty() => Some(v.key()),
            Marked::Missing => return,
            _ => None,
        };
        self.show_folder(&b.folder);
        self.browser.reveal = Some(Reveal {
            shot: b.shot.clone(),
            dept: b.dept.clone(),
            group: if b.version.is_empty() { b.group.clone() } else { String::new() },
            key,
            unfilter: true,
        });
        self.apply_reveal();
    }

    /// Expands the tree down to the element to show and selects it; waits if it isn't read yet.
    pub(super) fn apply_reveal(&mut self) {
        let Some(r) = self.browser.reveal.clone() else { return };
        if self.browser.listing {
            return;
        }
        let Some(s) = self.shot(&r.shot) else {
            self.browser.reveal = None;
            return;
        };
        let scanned = s.scanned;
        let free = pipeline::current().is_free();
        if r.unfilter && (free || !scanner::shot_matches(&r.shot, &self.browser.filter_text)) {
            self.browser.filter_text.clear();
        }
        self.expand_shot(&r.shot);
        if r.dept.is_empty() && r.group.is_empty() && r.key.is_none() {
            self.browser.selected = Some(Selection::Shot(r.shot));
        } else {
            if !scanned {
                return;
            }
            let s = self.shot(&r.shot);
            let v = s.and_then(|s| match &r.key {
                Some(k) => s.find_version(k),
                None if r.dept.is_empty() => None,
                None => latest(s, &r.dept),
            });
            // in a free sub-folder the filter ticks formats
            let ticks = v.filter(|_| free).map(|v| v.format()).unwrap_or(&r.dept);
            let hidden = !ticks.is_empty() && !self.browser.dept_filter.contains(ticks);
            let v = v.map(|v| (v.key(), v.group.clone()));
            if r.unfilter && self.browser.filter_active && (hidden || (free && !r.group.is_empty())) {
                self.browser.filter_active = false;
            }
            self.browser.collapsed_depts.remove(&(r.shot.clone(), r.dept.clone()));
            let group = v.as_ref().map_or(&r.group, |v| &v.1).clone();
            // a folder is shown when none of those above it is folded
            self.browser.collapsed_groups.retain(|(s, d, g)| {
                !(*s == r.shot && *d == r.dept && (*g == group || (free && scanner::in_folder(&group, g))))
            });
            self.browser.selected = Some(match v {
                Some((key, _)) => Selection::Version(r.shot, key),
                None if !r.group.is_empty() => Selection::Folder(r.shot, r.group),
                None => Selection::Shot(r.shot),
            });
        }
        self.browser.reveal = None;
        self.browser.scroll_to_selected = true;
    }
}
