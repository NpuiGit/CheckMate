//! Pipeline profile: everything that describes a project's folder tree and how to read versions.
//!
//! The default profile ("CheckMate") follows this layout:
//!   <root>/WORK/shots/<shot>/images/<department>/<shot>-<department>-<branch>_v###
//!
//! Profiles are JSON files (%APPDATA%\CheckMate\pipelines\*.json) that can be exported / imported.
//! A `checkmate_pipeline.json` file at a project root applies to that project first.

use parking_lot::RwLock;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

pub const BUILTIN_NAME: &str = "CheckMate";
/// Former names of the default profile: a profile saved under one of them is picked up as `BUILTIN_NAME`.
const LEGACY_BUILTIN_NAMES: [&str; 1] = ["MTC"];

/// Up-to-date profile name: a former name of the default profile (e.g. in settings) becomes `BUILTIN_NAME`.
pub fn current_profile_name(name: &str) -> &str {
    if LEGACY_BUILTIN_NAMES.contains(&name) {
        BUILTIN_NAME
    } else {
        name
    }
}
pub const PROJECT_FILE: &str = "checkmate_pipeline.json";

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
    #[serde(default)]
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pipeline {
    pub name: String,
    /// path of a department from the project root, with {shot} and {dept}
    pub tree: String,
    /// naming of version folders: {shot} {dept} {branch} {ver}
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
}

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
            name: BUILTIN_NAME.into(),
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

impl Pipeline {
    pub fn dept(&self, name: &str) -> Option<&DeptDef> {
        self.departments.iter().find(|d| d.name == name)
    }
    pub fn dept_names(&self) -> Vec<String> {
        self.departments.iter().map(|d| d.name.clone()).collect()
    }
    /// plates department (first department with the "plate" role)
    pub fn plate_dept(&self) -> String {
        self.departments.iter().find(|d| d.role == Role::Plate).map(|d| d.name.clone()).unwrap_or_default()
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

    /// Shots folder. The root can be the project, an intermediate folder (WORK) or the shots folder itself.
    pub fn shots_dir(&self, root: &Path) -> PathBuf {
        let (pre, _) = self.tree_parts();
        for i in 0..=pre.len() {
            let mut c = root.to_path_buf();
            for p in &pre[i..] {
                c.push(p);
            }
            if i < pre.len() && c.is_dir() {
                return c;
            }
        }
        if let Some(last) = pre.last() {
            if root.file_name().map(|n| n.to_string_lossy().eq_ignore_ascii_case(last)).unwrap_or(false) {
                return root.to_path_buf();
            }
        }
        if pre.is_empty() {
            return root.to_path_buf();
        }
        let mut c = root.to_path_buf();
        for p in &pre {
            c.push(p);
        }
        c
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

// ------------------------------------------------------------------ active profile

fn slot() -> &'static RwLock<Arc<Pipeline>> {
    static P: OnceLock<RwLock<Arc<Pipeline>>> = OnceLock::new();
    P.get_or_init(|| RwLock::new(Arc::new(Pipeline::default())))
}

/// Profile in use (read by the scan, including in background threads).
pub fn current() -> Arc<Pipeline> {
    slot().read().clone()
}

pub fn set_current(p: Pipeline) {
    log::info!("profil pipeline : {}", p.name);
    *slot().write() = Arc::new(p);
}

pub fn profiles_dir() -> PathBuf {
    crate::annotations::data_dir().join("pipelines")
}

fn safe_file_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || " -_().".contains(c) { c } else { '_' }).collect();
    let s = s.trim().to_string();
    if s.is_empty() {
        "profil".into()
    } else {
        s
    }
}

pub fn read_file(path: &Path) -> Result<Pipeline, String> {
    let t = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut p: Pipeline = serde_json::from_str(&t).map_err(|e| format!("fichier de profil invalide : {e}"))?;
    if p.name.trim().is_empty() {
        p.name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Profil".into());
    }
    Ok(p)
}

pub fn write_file(p: &Pipeline, path: &Path) -> Result<(), String> {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let t = serde_json::to_string_pretty(p).map_err(|e| e.to_string())?;
    std::fs::write(path, t).map_err(|e| e.to_string())
}

/// Default profile, with the user's changes if they saved any.
/// A department added to the default profile later (e.g. "edit_cut") is added only once to the already
/// saved default profile; a marker file avoids adding it back if the user deleted it afterwards.
pub fn builtin_profile() -> Pipeline {
    migrate_legacy_builtin(&profiles_dir());
    ensure_builtin_file(&profiles_dir());
    let path = profiles_dir().join(format!("{}.json", safe_file_name(BUILTIN_NAME)));
    match read_file(&path) {
        Ok(mut p) if p.name == BUILTIN_NAME => {
            if add_new_depts(&mut p, &profiles_dir()) {
                let _ = write_file(&p, &path);
            }
            p
        }
        _ => Pipeline::default(),
    }
}

/// Copy of the default profile file as CheckMate last wrote it: while `CheckMate.json` is byte-identical to
/// it, the user hasn't changed the profile and a newer CheckMate may refresh it.
const BUILTIN_MARK: &str = ".CheckMate.default";

fn builtin_path(dir: &Path) -> PathBuf {
    dir.join(format!("{}.json", safe_file_name(BUILTIN_NAME)))
}

/// Writes the default profile as CheckMate's own copy (file + marker), e.g. after Apply on the unchanged
/// default profile.
pub fn save_builtin_default() -> Result<(), String> {
    write_builtin_default(&profiles_dir())
}

fn write_builtin_default(dir: &Path) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&Pipeline::default()).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(builtin_path(dir), &text).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(BUILTIN_MARK), &text).map_err(|e| e.to_string())
}

/// The default profile is a file in `pipelines\` from the first launch on, so it can be seen, copied and shared.
/// - no `CheckMate.json` (fresh install, or an install that never changed it): written;
/// - `CheckMate.json` still as CheckMate wrote it (same bytes as the marker) and older than this version's
///   default: refreshed, so CheckMate's later changes to the default profile still reach unchanged installs;
/// - anything else (changed by the user, or saved before the marker existed): never touched, later additions
///   only arrive through `ADDED_DEPTS` / `ADDED_EXT`.
fn ensure_builtin_file(dir: &Path) {
    let path = builtin_path(dir);
    let refresh = match std::fs::read(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(_) => false,
        Ok(cur) => {
            let ours = std::fs::read(dir.join(BUILTIN_MARK)).is_ok_and(|m| m == cur);
            ours && serde_json::to_string_pretty(&Pipeline::default()).is_ok_and(|t| t.as_bytes() != cur)
        }
    };
    if refresh {
        match write_builtin_default(dir) {
            Ok(()) => log::info!("profil « {BUILTIN_NAME} » écrit dans {}", path.display()),
            Err(e) => log::warn!("profil « {BUILTIN_NAME} » non écrit ({}) : {e}", path.display()),
        }
    }
}

/// Migrating a default profile saved under a former name (e.g. `MTC.json`): it is rewritten as
/// `BUILTIN_NAME`, with the user's changes, and the old file is deleted.
/// Nothing changes if a profile already exists under the new name.
fn migrate_legacy_builtin(dir: &Path) {
    let new_path = dir.join(format!("{}.json", safe_file_name(BUILTIN_NAME)));
    if new_path.exists() {
        return;
    }
    for old in LEGACY_BUILTIN_NAMES {
        let old_path = dir.join(format!("{}.json", safe_file_name(old)));
        match read_file(&old_path) {
            Ok(mut p) if p.name == old => {
                p.name = BUILTIN_NAME.into();
                if write_file(&p, &new_path).is_ok() {
                    let _ = std::fs::remove_file(&old_path);
                    log::info!("profil « {old} » repris sous le nom « {BUILTIN_NAME} »");
                }
                return;
            }
            _ => {}
        }
    }
}

/// Departments that appeared in the default profile after its first version.
pub const ADDED_DEPTS: [&str; 1] = ["edit_cut"];
/// Image extensions that appeared in the default profile after its first version.
const ADDED_EXT: [&str; 2] = ["hdr", "webp"];

fn add_new_depts(p: &mut Pipeline, dir: &Path) -> bool {
    let mut changed = false;
    let def = Pipeline::default();
    for e in ADDED_EXT {
        let marker = dir.join(format!(".ajout_ext_{e}"));
        if marker.exists() {
            continue;
        }
        let _ = std::fs::write(&marker, "");
        if !p.image_ext.iter().any(|x| x.eq_ignore_ascii_case(e)) {
            p.image_ext.push(e.into());
            changed = true;
        }
    }
    for name in ADDED_DEPTS {
        let marker = dir.join(format!(".ajout_{name}"));
        if marker.exists() {
            continue;
        }
        let _ = std::fs::write(&marker, "");
        if p.departments.iter().any(|d| d.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        if let Some(d) = def.departments.iter().find(|d| d.name == name) {
            p.departments.push(d.clone());
            p.departments.sort_by_key(|d| d.name.to_lowercase());
            changed = true;
        }
    }
    changed
}

/// Saved profiles (the default profile first).
pub fn list_profiles() -> Vec<Pipeline> {
    let mut out = vec![builtin_profile()];
    let mut files: Vec<PathBuf> = std::fs::read_dir(profiles_dir())
        .map(|r| {
            r.flatten().map(|e| e.path()).filter(|p| p.extension().map(|e| e == "json").unwrap_or(false)).collect()
        })
        .unwrap_or_default();
    files.sort();
    for f in files {
        match read_file(&f) {
            Ok(p) if current_profile_name(&p.name) != BUILTIN_NAME => out.push(p),
            Ok(_) => {}
            Err(e) => log::warn!("profil {} ignoré : {e}", f.display()),
        }
    }
    out
}

pub fn save_profile(p: &Pipeline) -> Result<PathBuf, String> {
    let path = profiles_dir().join(format!("{}.json", safe_file_name(&p.name)));
    write_file(p, &path)?;
    Ok(path)
}

pub fn delete_profile(name: &str) {
    let _ = std::fs::remove_file(profiles_dir().join(format!("{}.json", safe_file_name(name))));
}

/// Profile placed at the project root (takes priority), if any.
pub fn project_profile(root: &Path) -> Option<(PathBuf, Result<Pipeline, String>)> {
    if root.as_os_str().is_empty() {
        return None;
    }
    let mut dir = Some(root);
    // the chosen root can be WORK or WORK/shots: go up two levels at most
    for _ in 0..3 {
        let d = dir?;
        let f = d.join(PROJECT_FILE);
        if f.is_file() {
            return Some((f.clone(), read_file(&f)));
        }
        dir = d.parent();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_builtin_name() {
        assert_eq!(current_profile_name("MTC"), BUILTIN_NAME);
        assert_eq!(current_profile_name("Studio B"), "Studio B");
    }

    #[test]
    fn migrate_legacy_builtin_profile() {
        let dir = std::env::temp_dir().join(format!("checkmate_migrate_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut old = Pipeline { name: "MTC".into(), ..Pipeline::default() };
        old.version_depth = 3;
        write_file(&old, &dir.join("MTC.json")).unwrap();
        migrate_legacy_builtin(&dir);
        assert!(!dir.join("MTC.json").exists());
        let p = read_file(&dir.join(format!("{BUILTIN_NAME}.json"))).unwrap();
        assert_eq!((p.name.as_str(), p.version_depth), (BUILTIN_NAME, 3));
        // already migrated: a new MTC.json (e.g. import) doesn't replace the profile in place
        write_file(&old, &dir.join("MTC.json")).unwrap();
        migrate_legacy_builtin(&dir);
        assert!(dir.join("MTC.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("checkmate_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn fresh_install_writes_the_default_profile() {
        let dir = temp_dir("fresh_builtin");
        ensure_builtin_file(&dir);
        let p = read_file(&builtin_path(&dir)).unwrap();
        assert_eq!(p, Pipeline::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn changed_profiles_are_never_overwritten() {
        let dir = temp_dir("keep_builtin");
        // a default profile changed by the user, saved before the marker existed
        let mine = Pipeline { version_depth: 3, ..Pipeline::default() };
        write_file(&mine, &builtin_path(&dir)).unwrap();
        write_file(&Pipeline { name: "Studio B".into(), ..Pipeline::default() }, &dir.join("Studio B.json")).unwrap();
        let before = std::fs::read(builtin_path(&dir)).unwrap();
        let other = std::fs::read(dir.join("Studio B.json")).unwrap();
        ensure_builtin_file(&dir);
        assert_eq!(std::fs::read(builtin_path(&dir)).unwrap(), before);
        // written by CheckMate, then changed by the user: the marker no longer matches
        write_builtin_default(&dir).unwrap();
        write_file(&mine, &builtin_path(&dir)).unwrap();
        let before = std::fs::read(builtin_path(&dir)).unwrap();
        ensure_builtin_file(&dir);
        assert_eq!(std::fs::read(builtin_path(&dir)).unwrap(), before);
        assert_eq!(std::fs::read(dir.join("Studio B.json")).unwrap(), other);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn untouched_default_profile_follows_updates() {
        let dir = temp_dir("refresh_builtin");
        // an older CheckMate wrote its default (here without "webp"), the user never changed it
        let mut old = Pipeline::default();
        old.image_ext.retain(|e| e != "webp");
        let text = serde_json::to_string_pretty(&old).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(builtin_path(&dir), &text).unwrap();
        std::fs::write(dir.join(BUILTIN_MARK), &text).unwrap();
        ensure_builtin_file(&dir);
        assert_eq!(read_file(&builtin_path(&dir)).unwrap(), Pipeline::default());
        // the marker isn't a profile
        assert!(!BUILTIN_MARK.ends_with(".json"));
        let _ = std::fs::remove_dir_all(&dir);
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
}
