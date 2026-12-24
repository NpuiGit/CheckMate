//! Bookmarks on media that aren't in the project's tree: files dropped on the window, opened from Explorer or from
//! another project. Only their path is kept, in the project (`Project::media`). A media found in one of the project's
//! sub-folders gets a normal bookmark instead (`bookmarks.rs`).

use super::*;
use crate::projects::Bookmark;

/// A bookmark on a given media.
#[derive(Clone, Debug, PartialEq)]
pub enum MediaMark {
    /// element of a sub-folder of the project
    Tree(Bookmark),
    /// path outside of them
    Path(String),
}

/// Is this bookmarked media on the disk? Reads its folder for a sequence.
fn is_there(path: &Path) -> bool {
    if path.exists() {
        return true;
    }
    let name = scanner::file_name(path);
    let (Some(a), Some(z)) = (name.find('#'), name.rfind('#')) else { return false };
    let (prefix, ext, n) = (&name[..a], &name[z + 1..], z + 1 - a);
    let Some(l) = path.parent().and_then(|d| std::fs::read_dir(d).ok()) else { return false };
    l.flatten().any(|e| {
        let e = e.file_name().to_string_lossy().to_string();
        let mid = e.strip_prefix(prefix).and_then(|x| x.strip_suffix(ext));
        mid.is_some_and(|m| m.len() == n && m.bytes().all(|c| c.is_ascii_digit()))
    })
}

/// Bookmark for a file or a folder. `folders`: name and folder of the shots of each sub-folder of the project.
/// None: no media there. Reads the disk.
fn find_mark(folders: &[(String, PathBuf)], path: &Path, prefer: &str) -> Option<MediaMark> {
    let media = media_from_path(path, prefer)?.0.path;
    for (folder, dir) in folders {
        let Some(shot) = media.strip_prefix(dir).ok().and_then(|r| r.components().next()) else { continue };
        let name = shot.as_os_str().to_string_lossy().to_string();
        let mut s = Shot { path: dir.join(&name), name, ..Default::default() };
        if !s.path.is_dir() {
            continue;
        }
        scanner::scan_shot(&mut s);
        let all = s.departments.iter().flat_map(|d| d.versions.iter().map(move |v| (d, v)));
        let best = all.filter(|(_, v)| media.starts_with(&v.path)).max_by_key(|(_, v)| v.path.as_os_str().len());
        if let Some((d, v)) = best {
            return Some(MediaMark::Tree(Bookmark {
                folder: folder.clone(),
                shot: s.name.clone(),
                dept: d.name.clone(),
                group: v.group.clone(),
                version: v.name.clone(),
            }));
        }
    }
    Some(MediaMark::Path(media.to_string_lossy().to_string()))
}

impl App {
    /// Bookmarked media outside the sub-folders of the project shown.
    pub fn bookmarked_media(&self) -> &[String] {
        self.projects.active().map(|p| p.media.as_slice()).unwrap_or_default()
    }

    /// Bookmark of a version of the tree, whatever the sub-folder shown. None: not in this project.
    fn tree_mark(&self, v: &Version) -> Option<Bookmark> {
        let p = self.projects.active()?;
        let dir = self.shot_of(v)?.path.parent()?;
        let f = p.folders.iter().find(|f| f.shots_dir(Path::new(&p.root)) == dir)?;
        Some(Bookmark { folder: f.name.clone(), ..self.bookmark_for(&v.shot, &v.dept, Some(v)) })
    }

    /// The bookmark that is on this media, if any.
    pub fn mark_of(&self, v: &Version) -> Option<MediaMark> {
        let key = scanner::norm_key(&v.path);
        if let Some(m) = self.bookmarked_media().iter().find(|m| scanner::norm_key(Path::new(m)) == key) {
            return Some(MediaMark::Path(m.clone()));
        }
        if !v.shot.is_empty() {
            return self.tree_mark(v).filter(|b| self.bookmarks().contains(b)).map(MediaMark::Tree);
        }
        // opened by hand, from a version that is bookmarked
        let on = |b: &&Bookmark| {
            !b.version.is_empty() && matches!(self.marked(b), Marked::Version(m) if v.path.starts_with(&m.path))
        };
        self.bookmarks().iter().find(on).cloned().map(MediaMark::Tree)
    }

    /// Media of A and B opened by hand and not bookmarked: the browser offers to keep them.
    pub fn dropped_media(&self) -> Vec<(usize, &Version)> {
        let l = [&self.a, &self.b].into_iter().enumerate();
        let mut l: Vec<(usize, &Version)> = l.filter_map(|(i, c)| c.as_ref().map(|c| (i, &c.version))).collect();
        l.retain(|(_, v)| v.shot.is_empty() && self.mark_of(v).is_none());
        l.dedup_by(|b, a| a.1.path == b.1.path);
        l
    }

    /// Adds the media of A (0) or B (1) to the bookmarks, or removes it.
    pub fn toggle_slot_bookmark(&mut self, which: usize) {
        let Some(v) = (if which == 0 { &self.a } else { &self.b }).as_ref().map(|c| c.version.clone()) else { return };
        match self.mark_of(&v) {
            Some(MediaMark::Tree(b)) => self.toggle_bookmark(b),
            Some(MediaMark::Path(p)) => self.remove_media(&p),
            None => match self.tree_mark(&v) {
                Some(b) => self.toggle_bookmark(b),
                None => self.bookmark_media(vec![v.path]),
            },
        }
    }

    pub fn remove_media(&mut self, path: &str) {
        let Some(p) = self.projects.active_mut() else { return };
        p.media.retain(|m| m != path);
        self.projects.save();
    }

    /// Bookmarks files or folders, in the project shown. They are read in the background.
    pub fn bookmark_media(&mut self, paths: Vec<PathBuf>) {
        let Some(p) = self.projects.active() else { return };
        let root = p.root_path();
        let folders: Vec<_> = p.folders.iter().map(|f| (f.name.clone(), f.shots_dir(&root))).collect();
        let (id, prefer) = (p.id.clone(), self.settings.get_str("prefer", "EXR"));
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let (mut marks, mut bad) = (vec![], vec![]);
            for path in paths {
                match find_mark(&folders, &path, &prefer) {
                    // several frames of the same sequence: one bookmark
                    Some(m) if marks.contains(&m) => {}
                    Some(m) => marks.push(m),
                    None => bad.push(path),
                }
            }
            let _ = tx.send(BgMsg::MediaFound(id, marks, bad));
            ctx.request_repaint();
        });
    }

    pub(super) fn on_media_found(&mut self, id: &str, marks: Vec<MediaMark>, bad: Vec<PathBuf>) {
        let n = marks.len();
        // the project can have changed or gone in the meantime
        if let Some(p) = self.projects.list.iter_mut().find(|p| p.id == id) {
            for m in marks {
                match m {
                    MediaMark::Tree(b) => p.add_bookmark(b),
                    MediaMark::Path(path) => {
                        self.browser.media_there.insert(path.clone(), true);
                        if !p.media.contains(&path) {
                            p.media.push(path);
                            p.media.sort_by_cached_key(|m| scanner::file_name(Path::new(m)).to_lowercase());
                        }
                    }
                }
            }
            self.projects.save();
            self.scan_bookmarks(false);
            if n > 0 {
                self.toast = Some((crate::i18n::tr("Ajouté aux bookmarks").into(), Instant::now()));
            }
        }
        if !bad.is_empty() {
            let l: Vec<String> = bad.iter().map(|p| p.display().to_string()).collect();
            self.warn(crate::tf!("Rien de lisible dans :\n{}", "Nothing readable in:\n{}", l.join("\n")));
        }
    }

    /// Checks in the background that the bookmarked media are on the disk: all of them (`again`), or the ones not
    /// checked yet.
    pub(super) fn check_media(&mut self, again: bool) {
        let mut l = self.bookmarked_media().to_vec();
        l.retain(|m| again || !self.browser.media_there.contains_key(m));
        if l.is_empty() {
            return;
        }
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            for m in l {
                let there = is_there(Path::new(&m));
                let _ = tx.send(BgMsg::MediaChecked(m, there));
                ctx.request_repaint();
            }
        });
    }

    pub(super) fn on_media_checked(&mut self, path: String, there: bool) {
        self.browser.media_there.insert(path, there);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequences_are_found_by_their_path() {
        let dir = std::env::temp_dir().join(format!("checkmate_media_marks_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img = image::RgbImage::new(4, 2);
        for f in [1001, 1002, 1003] {
            img.save(dir.join(format!("plate.{f}.png"))).unwrap();
        }
        let Some(MediaMark::Path(p)) = find_mark(&[], &dir.join("plate.1002.png"), "EXR") else { panic!() };
        assert_eq!(p, dir.join("plate.####.png").to_string_lossy());
        assert!(is_there(Path::new(&p)));
        assert!(!is_there(&dir.join("plate.#####.png")) && !is_there(&dir.join("other.####.png")));
        // and opened again from that path
        let (v, seq) = media_from_path(Path::new(&p), "EXR").unwrap();
        assert_eq!((v.path, seq.frames.len()), (PathBuf::from(&p), 3));
        assert_eq!(find_mark(&[], &dir.join("gone.mov"), "EXR"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn media_of_the_project_get_a_normal_bookmark() {
        let root = std::env::temp_dir().join(format!("checkmate_media_tree_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let ver = root.join("WORK/shots/sh_0010/images/compositing/sh_0010-compositing-work_v002");
        std::fs::create_dir_all(&ver).unwrap();
        let img = image::RgbImage::new(4, 2);
        for f in [1001, 1002] {
            img.save(ver.join(format!("sh_0010-compositing-work_v002.{f}.png"))).unwrap();
        }
        let folders = [("shots".to_string(), root.join("WORK/shots"))];
        for path in [ver.clone(), ver.join("sh_0010-compositing-work_v002.1001.png")] {
            let Some(MediaMark::Tree(b)) = find_mark(&folders, &path, "EXR") else { panic!("{path:?}") };
            assert_eq!((b.folder.as_str(), b.shot.as_str(), b.dept.as_str()), ("shots", "sh_0010", "compositing"));
            assert_eq!(b.version, "sh_0010-compositing-work_v002");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
