//! Pipeline settings of one sub-folder of a project ("shots", "assets"…): everything that describes its folder tree
//! and how to read versions.
//!
//! The default ("shots" of the built-in template) follows this layout:
//!   <root>/WORK/shots/<shot>/images/<department>/<shot>-<department>-<branch>_v###
//!
//! Projects (several of these) and templates are in `projects/`.

use parking_lot::RwLock;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Layout of the versions in a department folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// one folder per version, named by the naming convention
    Standard,
    /// like Standard, plus storage sub-folders (flat/, graded/…) and free names
    Grouped,
    /// free tree: versioned folders and files (…_v003), sequences, videos
    Free,
}

/// Role of a department in automatic comparisons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    None,
    /// plates (source of the default plate in B)
    Plate,
    /// mattes: plate in B as overlay, Raw input
    Roto,
    /// paint: plate in B as split
    Paint,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeptDef {
    /// display name (and identifier in notes / sessions)
    pub name: String,
    /// folder name on disk (case-insensitive)
    #[serde(default)]
    pub folder: String,
    /// department name in version names ({dept}); empty = folder name
    #[serde(default)]
    pub code: String,
    pub layout: Layout,
    /// QuickTimes placed loose in the folder (free naming) accepted as versions
    #[serde(default)]
    pub loose_movies: bool,
    #[serde(default)]
    pub role: Role,
    /// Default color Input when the metadata says nothing (empty = automatic)
    #[serde(default)]
    pub input: String,
    /// department-specific naming (empty = general naming)
    #[serde(default, deserialize_with = "read_pattern")]
    pub pattern: String,
}

impl DeptDef {
    fn new(name: &str, layout: Layout) -> Self {
        DeptDef {
            name: name.into(),
            folder: name.into(),
            code: String::new(),
            layout,
            loose_movies: false,
            role: Role::None,
            input: String::new(),
            pattern: String::new(),
        }
    }
    pub fn folder(&self) -> &str {
        if self.folder.is_empty() {
            &self.name
        } else {
            &self.folder
        }
    }
    pub fn code(&self) -> &str {
        if self.code.is_empty() {
            self.folder()
        } else {
            &self.code
        }
    }
}

/// Free sub-folder (deliveries: OUT, IN…): folders without any naming, typically dates, holding media at any level.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FreeTree {
    /// false: the sub-folder is organized by departments (what follows is kept, in case it is turned on again)
    pub on: bool,
    /// folder from the project root ("OUT"): each folder in it is a row of the browser
    pub path: String,
    /// latest dates first, from the folder names; otherwise A to Z
    pub recent_first: bool,
    /// levels of folders read below a row
    pub depth: usize,
}

impl Default for FreeTree {
    fn default() -> Self {
        FreeTree { on: false, path: String::new(), recent_first: true, depth: 6 }
    }
}

impl FreeTree {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Media kinds of the format filter of a free sub-folder.
pub const FORMATS: [&str; 5] = ["exr", "images", "mov", "mp4", "videos"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pipeline {
    /// name of the sub-folder in the browser's second menu
    pub name: String,
    /// path of a department from the project root, with {shot} and {dept}. {shot} is the shot, the asset…: it is
    /// shown as "{asset}" in the assets (`shown`), and read under any of its names (`canonical`)
    #[serde(deserialize_with = "read_pattern")]
    pub tree: String,
    /// naming of version folders: {shot} {dept} {branch} {ver}
    #[serde(deserialize_with = "read_pattern")]
    pub version_name: String,
    /// sub-folder depth read in a version (e.g. v003/jpg/ = 1)
    pub version_depth: usize,
    pub departments: Vec<DeptDef>,
    /// preference order of plate sub-folders ("" = images placed at the department root)
    pub plate_groups: Vec<String>,
    pub image_ext: Vec<String>,
    pub movie_ext: Vec<String>,
    /// preferred format when a version contains several sequences
    pub format_order: Vec<String>,
    /// without departments nor naming: `tree`, `version_name` and `departments` are then ignored
    #[serde(default, skip_serializing_if = "FreeTree::is_default")]
    pub free: FreeTree,
}

/// Departments of the shots that assets don't have.
const NOT_IN_ASSETS: [&str; 4] = ["edit_cut", "labo", "paint", "roto"];

impl Default for Pipeline {
    fn default() -> Self {
        let mut labo = DeptDef::new("labo", Layout::Grouped);
        labo.role = Role::Plate;
        let mut roto = DeptDef::new("roto", Layout::Grouped);
        roto.role = Role::Roto;
        roto.input = "Raw".into();
        let mut paint = DeptDef::new("paint", Layout::Grouped);
        paint.role = Role::Paint;
        let mut motion = DeptDef::new("motion", Layout::Standard);
        motion.loose_movies = true;
        Pipeline {
            name: "shots".into(),
            tree: "WORK/shots/{shot}/images/{dept}".into(),
            version_name: "{shot}-{dept}-{branch}_v{ver}".into(),
            version_depth: 2,
            departments: vec![
                DeptDef::new("animation", Layout::Standard),
                DeptDef::new("compositing", Layout::Standard),
                // edit: free tree, every sub-folder is read
                DeptDef::new("edit_cut", Layout::Free),
                DeptDef::new("flame", Layout::Standard),
                DeptDef::new("fx", Layout::Standard),
                DeptDef::new("ia", Layout::Free),
                labo,
                DeptDef::new("lighting", Layout::Standard),
                motion,
                paint,
                roto,
            ],
            plate_groups: vec!["graded".into(), "".into(), "flat".into(), "graded_proxy".into(), "flat_proxy".into()],
            image_ext: ["exr", "jpg", "jpeg", "png", "tif", "tiff", "hdr", "webp"].map(String::from).to_vec(),
            movie_ext: ["mov", "mp4", "m4v", "avi", "mkv", "mxf"].map(String::from).to_vec(),
            format_order: ["exr", "hdr", "jpg", "png", "tif", "webp"].map(String::from).to_vec(),
            free: FreeTree::default(),
        }
    }
}

/// Naming compiled for a shot and a department.
pub struct VersionRx {
    rx: Regex,
    /// separator expected before "v" (another separator is accepted but flagged)
    sep: Option<char>,
}

pub struct VersionMatch {
    pub branch: String,
    pub number: i64,
    pub nonstandard: bool,
}

impl VersionRx {
    pub fn captures(&self, name: &str) -> Option<VersionMatch> {
        let m = self.rx.captures(name)?;
        let branch = m.name("branch").map(|x| x.as_str().to_string()).unwrap_or_default();
        let number = m.name("ver").and_then(|x| x.as_str().parse().ok()).unwrap_or(0);
        let nonstandard = match (self.sep, m.name("sep")) {
            (Some(s), Some(x)) => !x.as_str().starts_with(s),
            _ => false,
        };
        Some(VersionMatch { branch, number, nonstandard })
    }
}

/// What a sub-folder holds one folder of: decides the words of the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Shot,
    Asset,
    Other,
}

/// Other names of `{shot}` in the paths and namings shown or typed.
const SHOT_ALIASES: [&str; 3] = ["{asset}", "{nom}", "{name}"];

/// Path or naming as it is stored: `{asset}`, `{nom}`… are `{shot}`.
pub fn canonical(s: &str) -> String {
    SHOT_ALIASES.iter().fold(s.to_string(), |s, a| s.replace(a, "{shot}"))
}

fn read_pattern<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(canonical(&String::deserialize(d)?))
}

impl Pipeline {
    pub fn item(&self) -> Item {
        match self.name.trim().to_lowercase().as_str() {
            "shot" | "shots" => Item::Shot,
            "asset" | "assets" => Item::Asset,
            _ => Item::Other,
        }
    }
    /// Name of `{shot}` in this sub-folder.
    pub fn token(&self) -> &'static str {
        match self.item() {
            Item::Shot => "{shot}",
            Item::Asset => "{asset}",
            Item::Other if crate::i18n::en() => "{name}",
            Item::Other => "{nom}",
        }
    }
    /// Path or naming as shown in this sub-folder (`canonical` is the way back).
    pub fn shown(&self, s: &str) -> String {
        s.replace("{shot}", self.token())
    }
    /// Default settings of the assets: those of the shots `shots`, in `WORK/assets`, without the departments that
    /// only exist for shots.
    pub fn assets_from(shots: &Pipeline) -> Pipeline {
        let mut p = shots.clone();
        p.name = "assets".into();
        p.tree = p.tree.replacen("shots", "assets", 1);
        p.departments.retain(|d| !NOT_IN_ASSETS.contains(&d.folder().to_lowercase().as_str()));
        p
    }
    /// New free sub-folder, on the folder of the same name.
    pub fn free_from(shots: &Pipeline, name: &str) -> Pipeline {
        Pipeline {
            name: name.into(),
            // in case it is organized by departments later
            tree: format!("{name}/{{shot}}/{{dept}}"),
            free: FreeTree { on: true, path: name.into(), ..Default::default() },
            ..shots.clone()
        }
    }
    pub fn is_free(&self) -> bool {
        self.free.on
    }
    /// Departments read (none in a free sub-folder).
    pub fn depts(&self) -> &[DeptDef] {
        if self.is_free() {
            &[]
        } else {
            &self.departments
        }
    }
    pub fn dept(&self, name: &str) -> Option<&DeptDef> {
        self.depts().iter().find(|d| d.name == name)
    }
    pub fn dept_names(&self) -> Vec<String> {
        self.depts().iter().map(|d| d.name.clone()).collect()
    }
    /// What the browser's filter ticks: the departments, or the formats of a free sub-folder.
    pub fn filter_names(&self) -> Vec<String> {
        if self.is_free() {
            FORMATS.map(String::from).to_vec()
        } else {
            self.dept_names()
        }
    }
    /// plates department (first department with the "plate" role)
    pub fn plate_dept(&self) -> String {
        self.depts().iter().find(|d| d.role == Role::Plate).map(|d| d.name.clone()).unwrap_or_default()
    }
    pub fn role(&self, dept: &str) -> Role {
        self.dept(dept).map(|d| d.role).unwrap_or_default()
    }
    pub fn is_image_ext(&self, e: &str) -> bool {
        self.image_ext.iter().any(|x| x.eq_ignore_ascii_case(e))
    }
    pub fn is_movie_ext(&self, e: &str) -> bool {
        self.movie_ext.iter().any(|x| x.eq_ignore_ascii_case(e))
    }
    pub fn format_rank(&self, ext: &str) -> usize {
        let e = ext.trim_start_matches('.').to_lowercase();
        let e = match e.as_str() {
            "jpeg" => "jpg".to_string(),
            "tiff" => "tif".to_string(),
            _ => e,
        };
        self.format_order.iter().position(|x| x.trim_start_matches('.').eq_ignore_ascii_case(&e)).unwrap_or(99)
    }
    pub fn group_rank(&self, group: &str) -> usize {
        let g = group.to_lowercase();
        self.plate_groups.iter().position(|x| x.to_lowercase() == g).unwrap_or(self.plate_groups.len())
    }

    fn tree_parts(&self) -> (Vec<String>, Vec<String>) {
        if self.is_free() {
            let parts = self.free.path.split(['/', '\\']).map(str::trim).filter(|s| !s.is_empty());
            return (parts.map(String::from).collect(), vec![]);
        }
        // "WORK/shots/{shot}/images/{dept}" -> (["WORK","shots"], ["images"])
        let parts: Vec<&str> = self.tree.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
        let si = parts.iter().position(|p| *p == "{shot}");
        let di = parts.iter().position(|p| *p == "{dept}");
        match (si, di) {
            (Some(s), Some(d)) if d > s => (
                parts[..s].iter().map(|x| x.to_string()).collect(),
                parts[s + 1..d].iter().map(|x| x.to_string()).collect(),
            ),
            _ => (vec!["WORK".into(), "shots".into()], vec!["images".into()]),
        }
    }

    /// Folder of the shots (or assets…) in a project.
    pub fn shots_dir(&self, root: &Path) -> PathBuf {
        let mut c = root.to_path_buf();
        c.extend(self.tree_parts().0);
        c
    }

    /// Project root from a path that may point inside it: `…/project/WORK/shots` or `…/project/WORK` → `…/project`.
    /// Decided on the names only (the server may be offline).
    pub fn project_root(&self, path: &Path) -> PathBuf {
        let (pre, _) = self.tree_parts();
        let parts: Vec<String> = path.iter().map(|x| x.to_string_lossy().to_lowercase()).collect();
        for k in (1..=pre.len()).rev() {
            let head: Vec<String> = pre[..k].iter().map(|x| x.to_lowercase()).collect();
            if parts.len() > k && parts.ends_with(&head) {
                return path.ancestors().nth(k).unwrap_or(path).to_path_buf();
            }
        }
        path.to_path_buf()
    }

    /// Folder containing a shot's departments.
    pub fn depts_dir(&self, shot_path: &Path) -> PathBuf {
        let (_, mid) = self.tree_parts();
        let mut c = shot_path.to_path_buf();
        for p in mid {
            c.push(p);
        }
        c
    }

    /// Naming of a department's versions for a shot.
    pub fn version_rx(&self, shot: &str, dept: &DeptDef) -> VersionRx {
        let pat = if dept.pattern.trim().is_empty() { self.version_name.as_str() } else { dept.pattern.as_str() };
        compile_pattern(pat, shot, dept.code())
    }
}

/// {shot} {dept} {branch} {ver} -> regular expression. The separator right before "v{ver}" accepts _ or - (flagged if different).
pub fn compile_pattern(pat: &str, shot: &str, dept: &str) -> VersionRx {
    let mut rx = String::from("(?i)^");
    let mut sep = None;
    let mut rest = pat;
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("{shot}") {
            rx += &regex::escape(shot);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("{dept}") {
            rx += &regex::escape(dept);
            rest = r;
        } else if let Some(r) = rest.strip_prefix("{branch}") {
            rx += "(?P<branch>.+?)";
            rest = r;
        } else if let Some(r) = rest.strip_prefix("{ver}") {
            rx += r"(?P<ver>\d+)";
            rest = r;
        } else {
            let c = rest.chars().next().unwrap();
            let r = &rest[c.len_utf8()..];
            // "_v{ver}" or "-v{ver}": flexible separator
            if (c == '_' || c == '-') && (r.starts_with("v{ver}") || r.starts_with("V{ver}")) && sep.is_none() {
                rx += "(?P<sep>[_-])";
                sep = Some(c);
            } else {
                rx += &regex::escape(&c.to_string());
            }
            rest = r;
        }
    }
    rx += "$";
    let rx = Regex::new(&rx).unwrap_or_else(|_| Regex::new("^$^").unwrap());
    VersionRx { rx, sep }
}

// ------------------------------------------------------------------ active sub-folder

fn slot() -> &'static RwLock<Arc<Pipeline>> {
    static P: OnceLock<RwLock<Arc<Pipeline>>> = OnceLock::new();
    P.get_or_init(|| RwLock::new(Arc::new(Pipeline::default())))
}

/// Folder of the shots → its settings, for every sub-folder of every project.
type Places = Vec<(PathBuf, Arc<Pipeline>)>;

fn places() -> &'static RwLock<Places> {
    static P: OnceLock<RwLock<Places>> = OnceLock::new();
    P.get_or_init(Default::default)
}

/// Settings of the sub-folder shown in the browser.
pub fn current() -> Arc<Pipeline> {
    slot().read().clone()
}

pub fn set_current(p: Pipeline) {
    *slot().write() = Arc::new(p);
}

pub fn set_places(p: Places) {
    *places().write() = p;
}

/// Settings that apply to a media: those of the sub-folder it is in, which isn't always the one shown in the browser
/// (A and B stay loaded when another project or sub-folder is chosen).
pub fn of(path: &Path) -> Arc<Pipeline> {
    find(&places().read(), path).unwrap_or_else(current)
}

/// Is this media in a sub-folder of one of the projects?
pub fn in_a_project(path: &Path) -> bool {
    find(&places().read(), path).is_some()
}

/// The deepest folder containing `path`; the first one for the same folder.
fn find(l: &[(PathBuf, Arc<Pipeline>)], path: &Path) -> Option<Arc<Pipeline>> {
    let mut best: Option<&(PathBuf, Arc<Pipeline>)> = None;
    for x in l.iter().filter(|(d, _)| path.starts_with(d)) {
        if best.is_none_or(|b| x.0.as_os_str().len() > b.0.as_os_str().len()) {
            best = Some(x);
        }
    }
    best.map(|b| b.1.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_item_has_the_name_of_its_sub_folder() {
        let shots = Pipeline::default();
        let assets = Pipeline::assets_from(&shots);
        let other = Pipeline { name: "library".into(), ..shots.clone() };
        assert_eq!(shots.shown(&shots.tree), "WORK/shots/{shot}/images/{dept}");
        assert_eq!(assets.shown(&assets.tree), "WORK/assets/{asset}/images/{dept}");
        for p in [&shots, &assets, &other] {
            assert_eq!(canonical(&p.shown(&p.tree)), p.tree);
            assert_eq!(canonical(&p.shown(&p.version_name)), p.version_name);
        }
        // a template written by hand (or by an AI) can use the name shown
        let text = serde_json::to_string(&assets).unwrap().replace("{shot}", "{asset}");
        assert_eq!(serde_json::from_str::<Pipeline>(&text).unwrap(), assets);
    }

    #[test]
    fn pattern() {
        let p = Pipeline::default();
        let d = p.dept("compositing").unwrap();
        let rx = p.version_rx("demo_intro_0020", d);
        let m = rx.captures("demo_intro_0020-compositing-work_v004").unwrap();
        assert_eq!((m.branch.as_str(), m.number, m.nonstandard), ("work", 4, false));
        let m = rx.captures("demo_intro_0020-compositing-work-v003").unwrap();
        assert!(m.nonstandard);
        assert!(rx.captures("demo_intro_0020_compositing_v002_test").is_none());
        let rx = compile_pattern("{shot}_{dept}_v{ver}", "sh010", "comp");
        let m = rx.captures("SH010_comp_v012").unwrap();
        assert_eq!(m.number, 12);
        let s = serde_json::to_string(&p).unwrap();
        let back: Pipeline = serde_json::from_str(&s).unwrap();
        assert_eq!(back, p);
        assert_eq!(p.shots_dir(Path::new("/x/proj")), PathBuf::from("/x/proj/WORK/shots"));
        assert_eq!(p.depts_dir(Path::new("/s/sh1")), PathBuf::from("/s/sh1/images"));
    }

    #[test]
    fn assets_have_their_own_folder_and_departments() {
        let a = Pipeline::assets_from(&Pipeline::default());
        assert_eq!(a.shots_dir(Path::new("/p")), PathBuf::from("/p/WORK/assets"));
        assert_eq!(a.dept_names(), ["animation", "compositing", "flame", "fx", "ia", "lighting", "motion"]);
    }

    #[test]
    fn free_folder_has_no_departments() {
        let p = Pipeline::free_from(&Pipeline::default(), "OUT");
        assert_eq!(p.shots_dir(Path::new("/p")), PathBuf::from("/p/OUT"));
        assert!(p.dept_names().is_empty() && p.plate_dept().is_empty() && p.dept("roto").is_none());
        assert_eq!(p.filter_names(), FORMATS);
        let text = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Pipeline>(&text).unwrap(), p);
        // nothing new in the file of a sub-folder organized by departments
        assert!(!serde_json::to_string(&Pipeline::default()).unwrap().contains("\"free\":{"));
    }

    #[test]
    fn project_root_from_a_path_inside() {
        let p = Pipeline::default();
        for x in ["/srv/film", "/srv/film/WORK", "/srv/film/work/shots"] {
            assert_eq!(p.project_root(Path::new(x)), PathBuf::from("/srv/film"));
        }
        // another folder named like a part of the tree isn't cut
        assert_eq!(p.project_root(Path::new("/srv/shots")), PathBuf::from("/srv/shots"));
    }

    #[test]
    fn settings_follow_the_media() {
        let shots = Arc::new(Pipeline::default());
        let assets = Arc::new(Pipeline::assets_from(&shots));
        let l = vec![("/of/WORK/shots".into(), shots), ("/of/WORK/assets".into(), assets)];
        assert_eq!(find(&l, Path::new("/of/WORK/assets/ballon/images/fx/x")).unwrap().name, "assets");
        assert_eq!(find(&l, Path::new("/of/WORK/shots/0010/images/roto/x")).unwrap().role("roto"), Role::Roto);
        assert!(find(&l, Path::new("/elsewhere/plate.mov")).is_none());
    }
}
