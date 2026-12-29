//! Projects: a name, a root and a list of sub-folders ("shots", "assets"…), each with its own pipeline settings, plus
//! what CheckMate remembers of each project (sub-folder shown, expanded rows, department filter, bookmarks).
//!
//! All of them are in one file, `%APPDATA%\CheckMate\projects.json`, rewritten (atomically) as soon as something
//! changes. The first launch without that file builds it from the former settings (`migrate.rs`).
//! Templates, the settings used to create projects, are in `templates.rs`.

mod migrate;
pub mod templates;

use crate::pipeline::Pipeline;
use crate::userfile::{self, Disk};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What the browser remembers of a sub-folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub expanded: Vec<String>,
    /// (shot, department)
    pub collapsed_depts: Vec<(String, String)>,
    /// (shot, department, storage sub-folder), or (date, "", folder) in a free sub-folder
    pub collapsed_groups: Vec<(String, String, String)>,
    /// ticked departments, or formats in a free sub-folder (None: all)
    pub depts: Option<Vec<String>>,
    /// departments that existed when the filter was saved: the ones added since arrive ticked
    pub known: Vec<String>,
    pub filter_active: bool,
}

impl View {
    /// (ticked departments, filter active) for the current department list.
    pub fn filter(&self, names: &[String]) -> (Vec<String>, bool) {
        let on: Vec<String> = match &self.depts {
            None => names.to_vec(),
            Some(l) => names.iter().filter(|d| l.contains(d) || !self.known.contains(d)).cloned().collect(),
        };
        let active = self.filter_active && on.len() < names.len();
        (on, active)
    }
}

/// Bookmark on a shot (or an asset), a department or a version; in a free sub-folder, on a date, a folder or a media.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Bookmark {
    /// sub-folder of the project
    pub folder: String,
    pub shot: String,
    /// empty: the shot itself
    pub dept: String,
    /// storage sub-folder of the version (labo: graded, flat…), or folder below the date
    pub group: String,
    /// empty: the department, which plays its latest version
    pub version: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    /// stable identifier (the name can change)
    pub id: String,
    pub name: String,
    pub root: String,
    pub folders: Vec<Pipeline>,
    /// sub-folder shown
    pub folder: String,
    /// per sub-folder name
    pub views: BTreeMap<String, View>,
    pub bookmarks: Vec<Bookmark>,
    /// bookmarked media outside the sub-folders (dropped files): path of a file, of a folder of images, or of a
    /// sequence ("plate.####.exr")
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub media: Vec<String>,
    pub bookmarks_folded: bool,
}

/// A path typed or pasted by the user, without the quotes added by "Copy as path" in Explorer.
pub fn clean_path(s: &str) -> &str {
    s.trim().trim_matches('"').trim()
}

fn new_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("{t:x}-{:x}-{:x}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

impl Project {
    /// New project. A root inside the project (…/WORK/shots) is brought back to the project's folder.
    pub fn new(name: &str, root: &str, folders: Vec<Pipeline>) -> Self {
        let root = clean_path(root);
        let root = match folders.first() {
            Some(f) => f.project_root(Path::new(root)).to_string_lossy().to_string(),
            None => root.to_string(),
        };
        let folder = folders.first().map(|f| f.name.clone()).unwrap_or_default();
        Project { id: new_id(), name: name.trim().into(), root, folders, folder, ..Default::default() }
    }

    /// Same sub-folders and settings for another root; bookmarks and what the browser remembers stay behind.
    pub fn duplicate(&self, name: &str, root: &str) -> Self {
        Project::new(name, root, self.folders.clone())
    }

    /// Adds a bookmark, once. Same order as the sub-folders, then by name: the list doesn't jump around.
    pub fn add_bookmark(&mut self, b: Bookmark) {
        if self.bookmarks.contains(&b) {
            return;
        }
        self.bookmarks.push(b);
        let mut l = std::mem::take(&mut self.bookmarks);
        l.sort_by_cached_key(|b| {
            let f = self.folders.iter().position(|f| f.name == b.folder);
            (f, b.shot.to_lowercase(), b.dept.to_lowercase(), b.group.to_lowercase(), b.version.to_lowercase())
        });
        self.bookmarks = l;
    }

    /// Settings of the sub-folder shown (the first one if it no longer exists).
    pub fn active(&self) -> Option<&Pipeline> {
        self.folder_named(&self.folder).or_else(|| self.folders.first())
    }
    pub fn folder_named(&self, name: &str) -> Option<&Pipeline> {
        self.folders.iter().find(|f| f.name == name)
    }
    pub fn root_path(&self) -> PathBuf {
        PathBuf::from(&self.root)
    }
    /// Folder of the shots of a sub-folder.
    pub fn shots_dir(&self, folder: &str) -> Option<PathBuf> {
        self.folder_named(folder).map(|f| f.shots_dir(Path::new(&self.root)))
    }

    /// Takes the settings (name, root, sub-folders) edited in the settings window. `was[i]`: former name of the
    /// sub-folder `i`, so that a renamed one keeps its bookmarks and view.
    pub fn apply(&mut self, edited: &Project, was: &[Option<String>]) {
        self.name = edited.name.trim().into();
        self.folders = edited.folders.clone();
        let root = Path::new(clean_path(&edited.root));
        self.root = self.folders.first().map_or(root.into(), |f| f.project_root(root)).to_string_lossy().into();
        let new_name = |old: &str| {
            self.folders.iter().zip(was).find(|(_, w)| w.as_deref() == Some(old)).map(|(f, _)| f.name.clone())
        };
        self.views =
            std::mem::take(&mut self.views).into_iter().filter_map(|(k, v)| new_name(&k).map(|n| (n, v))).collect();
        self.bookmarks = std::mem::take(&mut self.bookmarks)
            .into_iter()
            .filter_map(|b| new_name(&b.folder).map(|folder| Bookmark { folder, ..b }))
            .collect();
        self.folder =
            new_name(&self.folder).or_else(|| self.folders.first().map(|f| f.name.clone())).unwrap_or_default();
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    #[serde(default)]
    active: String,
    #[serde(default)]
    projects: Vec<Project>,
}

/// All the user's projects.
#[derive(Default)]
pub struct Store {
    pub list: Vec<Project>,
    /// id of the project shown
    active: String,
    /// None: nothing is written (benchmarks, tests, or a file that can't be read right now)
    path: Option<PathBuf>,
    /// this window's projects as last read or written: what differs from them was changed here
    saved: String,
}

const FILE_VERSION: u32 = 1;

/// Text of `theirs` with the changes from `base` to `mine` (None: unexpected content).
fn merged(base: &str, mine: &str, theirs: &str) -> Option<String> {
    let v = |s: &str| serde_json::from_str::<serde_json::Value>(s).ok();
    let out = userfile::merge(&v(base).unwrap_or_default(), &v(mine)?, &v(theirs)?);
    let text = serde_json::to_string_pretty(&out).ok()?;
    serde_json::from_str::<File>(&text).is_ok().then_some(text)
}

impl Store {
    /// The user's projects, and a message to show if the file couldn't be read.
    pub fn load(settings: &crate::settings::Settings) -> (Self, Option<String>) {
        let dir = crate::annotations::data_dir();
        let path = dir.join("projects.json");
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::from_text(path, text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut s = migrate::from_settings(settings, &dir.join("pipelines"));
                s.path = Some(path);
                s.save();
                (s, None)
            }
            // locked, access refused…: the projects are still there, never write over them
            Err(e) => (
                Store::default(),
                Some(crate::tf!(
                    "Impossible de lire la liste des projets :\n{}\n{e}\n\nElle n'est pas modifiée. Relancez CheckMate pour réessayer.",
                    "Cannot read the project list:\n{}\n{e}\n\nIt is left untouched. Restart CheckMate to try again.",
                    path.display()
                )),
            ),
        }
    }

    fn from_text(path: PathBuf, text: String) -> (Self, Option<String>) {
        match serde_json::from_str::<File>(&text) {
            // written by a later CheckMate: shown, but not rewritten (it would lose what this version ignores)
            Ok(f) if f.version > FILE_VERSION => (
                Store { list: f.projects, active: f.active, path: None, saved: text },
                Some(crate::i18n::tr("La liste des projets vient d'une version plus récente de CheckMate : les changements faits ici ne seront pas gardés.").into()),
            ),
            Ok(f) => (Store { list: f.projects, active: f.active, path: Some(path), saved: text }, None),
            Err(e) => {
                // never replaced by an empty list: set aside first
                let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
                let aside = path.with_file_name(format!("projects.illisible-{stamp}.json"));
                let moved = std::fs::rename(&path, &aside).is_ok();
                log::warn!("projects: {} unreadable: {e}", path.display());
                let msg = crate::tf!(
                    "La liste des projets est illisible :\n{e}\n\nLe fichier est gardé ici :\n{}",
                    "The project list is unreadable:\n{e}\n\nThe file is kept here:\n{}",
                    if moved { &aside } else { &path }.display()
                );
                (Store { path: moved.then_some(path), ..Default::default() }, Some(msg))
            }
        }
    }

    /// Projects in memory only, never written: the benchmarks' one (`root`), or none.
    pub fn transient(root: Option<&str>) -> Self {
        let mut s = Store::default();
        if let Some(r) = root {
            s.add(Project::new("perf", r, templates::builtin().folders));
        }
        s
    }

    /// Writes the file if something changed here, over what another window may have saved since. The projects shown
    /// in this window stay as they are until the next launch.
    pub fn save(&mut self) {
        let Some(path) = &self.path else { return };
        let f = File { version: FILE_VERSION, active: self.active.clone(), projects: self.list.clone() };
        let Ok(text) = serde_json::to_string_pretty(&f) else { return };
        if text == self.saved {
            return;
        }
        let _lock = userfile::lock(path);
        let out = match userfile::read(path) {
            Disk::Text(t) if t != self.saved => match serde_json::from_str::<File>(&t) {
                // saved by a later CheckMate meanwhile: no longer written here
                Ok(f) if f.version > FILE_VERSION => {
                    log::warn!("projects: {} comes from a later version, not written", path.display());
                    self.path = None;
                    return;
                }
                Ok(_) => merged(&self.saved, &text, &t).unwrap_or_else(|| text.clone()),
                Err(_) => match userfile::set_aside(path) {
                    Ok(_) => text.clone(),
                    Err(e) => return log::warn!("projects: not written: {e}"),
                },
            },
            // `saved` stays as it is: tried again at the next save
            Disk::Unreadable(e) => return log::warn!("projects: not written: {e}"),
            _ => text.clone(),
        };
        match userfile::write(path, &out) {
            Ok(()) => self.saved = text,
            Err(e) => log::warn!("projects: {} not written: {e}", path.display()),
        }
    }

    pub fn active_index(&self) -> Option<usize> {
        self.list.iter().position(|p| p.id == self.active).or(if self.list.is_empty() { None } else { Some(0) })
    }
    pub fn active(&self) -> Option<&Project> {
        self.active_index().map(|i| &self.list[i])
    }
    pub fn active_mut(&mut self) -> Option<&mut Project> {
        self.active_index().map(|i| &mut self.list[i])
    }
    pub fn set_active(&mut self, id: &str) {
        self.active = id.into();
    }
    /// Adds a project and makes it the active one.
    pub fn add(&mut self, p: Project) {
        self.active = p.id.clone();
        self.list.push(p);
    }

    /// Folder of the shots of every sub-folder, with its settings; the active project first.
    pub fn places(&self) -> Vec<(PathBuf, Arc<Pipeline>)> {
        let act = self.active().map(|p| p.id.clone()).unwrap_or_default();
        let mut l: Vec<&Project> = self.list.iter().filter(|p| !p.root.is_empty()).collect();
        l.sort_by_key(|p| p.id != act);
        l.iter()
            .flat_map(|p| p.folders.iter().map(|f| (f.shots_dir(Path::new(&p.root)), Arc::new(f.clone()))))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("checkmate_projects_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample() -> Project {
        let mut p = Project::new("demo", "/srv/demo", templates::builtin().folders);
        p.bookmarks = vec![
            Bookmark { folder: "shots".into(), shot: "0010".into(), ..Default::default() },
            Bookmark { folder: "assets".into(), shot: "ballon".into(), dept: "fx".into(), ..Default::default() },
        ];
        p.media = vec!["/srv/refs/ref_client.mov".into()];
        p.views.insert("assets".into(), View { expanded: vec!["ballon".into()], ..Default::default() });
        p.folder = "assets".into();
        p
    }

    #[test]
    fn everything_comes_back_at_the_next_launch() {
        let path = temp_dir("roundtrip").join("projects.json");
        let mut s = Store { path: Some(path.clone()), ..Default::default() };
        s.add(sample());
        s.add(Project::new("other", "//server/offline", templates::builtin().folders));
        let first = s.list[0].id.clone();
        s.set_active(&first);
        s.save();
        let (back, msg) = Store::from_text(path.clone(), std::fs::read_to_string(&path).unwrap());
        assert!(msg.is_none());
        assert_eq!(back.list, s.list);
        assert_eq!(back.active().unwrap().name, "demo");
        assert_eq!(back.active().unwrap().active().unwrap().name, "assets");
    }

    #[test]
    fn unreadable_file_is_kept_aside() {
        let dir = temp_dir("unreadable");
        let path = dir.join("projects.json");
        std::fs::write(&path, "{ broken").unwrap();
        let (mut s, msg) = Store::from_text(path.clone(), "{ broken".into());
        assert!(msg.is_some() && s.list.is_empty());
        s.add(sample());
        s.save();
        let kept: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("projects.illisible"))
            .collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read_to_string(kept[0].path()).unwrap(), "{ broken");
    }

    #[test]
    fn file_of_a_later_version_is_not_rewritten() {
        let path = temp_dir("later").join("projects.json");
        let text = r#"{"version": 99, "projects": []}"#;
        std::fs::write(&path, text).unwrap();
        let (mut s, msg) = Store::from_text(path.clone(), text.into());
        assert!(msg.is_some());
        s.add(sample());
        s.save();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn two_windows_keep_each_other_s_projects() {
        let path = temp_dir("two").join("projects.json");
        let mut a = Store { path: Some(path.clone()), ..Default::default() };
        a.add(sample());
        a.save();
        let open = || Store::from_text(path.clone(), std::fs::read_to_string(&path).unwrap()).0;
        let mut b = open();
        b.add(Project::new("window b", "/srv/b", templates::builtin().folders));
        b.list[0].add_bookmark(Bookmark { folder: "shots".into(), shot: "0030".into(), ..Default::default() });
        b.save();
        a.add(Project::new("window a", "/srv/a", templates::builtin().folders));
        a.list[0].media.push("/srv/refs/other.mov".into());
        a.save();
        let s = open();
        assert_eq!(s.list.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["demo", "window b", "window a"]);
        assert_eq!((s.list[0].bookmarks.len(), s.list[0].media.len()), (3, 2));
        // a project deleted in one window doesn't come back from the other
        a.list.retain(|p| p.name != "demo");
        a.save();
        b.set_active("");
        b.save();
        assert_eq!(open().list.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["window b", "window a"]);
    }

    #[test]
    fn renamed_and_removed_folders() {
        let mut p = sample();
        let mut e = p.clone();
        e.folders.remove(0);
        e.folders[0].name = "props".into();
        p.apply(&e, &[Some("assets".into())]);
        assert_eq!(p.folder, "props");
        assert_eq!(p.bookmarks.len(), 1);
        assert_eq!(p.bookmarks[0].folder, "props");
        assert_eq!(p.views["props"].expanded, ["ballon"]);
        assert_eq!(p.media, ["/srv/refs/ref_client.mov"]);
    }

    #[test]
    fn duplicate_only_keeps_the_settings() {
        let p = sample();
        let d = p.duplicate("copy", "\"/srv/other/WORK/shots\"");
        assert_ne!(d.id, p.id);
        assert_eq!((d.name.as_str(), d.root.as_str()), ("copy", "/srv/other"));
        assert_eq!(d.folders, p.folders);
        assert!(d.bookmarks.is_empty() && d.media.is_empty() && d.views.is_empty());
    }

    #[test]
    fn filter_ticks_new_departments() {
        let names: Vec<String> = ["comp", "fx", "roto"].map(String::from).to_vec();
        let mut v = View::default();
        assert_eq!(v.filter(&names), (names.clone(), false));
        v = View {
            depts: Some(vec!["comp".into()]),
            known: vec!["comp".into(), "fx".into()],
            filter_active: true,
            ..Default::default()
        };
        assert_eq!(v.filter(&names), (vec!["comp".to_string(), "roto".into()], true));
    }
}
