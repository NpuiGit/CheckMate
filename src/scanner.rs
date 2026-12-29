//! Reading the project tree: <root>/WORK/shots/<shot>/images/<dept>/<shot>-<dept>-<branch>_v###.
//!
//! The scan happens in two steps (the server is on the network):
//!   * `scan_shot_list` / `scan_shot`: shot names, departments and version folders;
//!   * `scan_version`: files of a version and sequence detection (in the background).

use regex::Regex;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::UNIX_EPOCH;

use crate::pipeline::{self, Layout, Pipeline};

pub fn is_image_ext(e: &str) -> bool {
    pipeline::current().is_image_ext(e)
}
pub fn ext_of(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn frame_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^(?P<prefix>.*?)(?P<frame>\d+)(?P<ext>\.[A-Za-z0-9]+)$").unwrap())
}
fn ver_tail() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)[_-]v(\d+)$").unwrap())
}
fn seq_frame() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^(?P<prefix>.*?[._])(?P<frame>\d{3,})(?P<ext>\.[A-Za-z0-9]+)$").unwrap())
}
/// Frame number of a free sub-folder: also stuck to the name (IMG0001.jpg) or alone (1001.exr).
fn free_frame() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^(?P<prefix>(?:.*\D)?)(?P<frame>\d{3,})(?P<ext>\.[A-Za-z0-9]+)$").unwrap())
}
fn loose_regex(shot: &str) -> Regex {
    Regex::new(&format!(r"(?i)^{}(?:[_-](?P<take>.+?))??(?:[_-]v(?P<ver>\d+))?$", regex::escape(shot))).unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeqKind {
    Images,
    Movie,
}

#[derive(Clone, Debug)]
pub struct Sequence {
    pub kind: SeqKind,
    pub directory: PathBuf,
    pub prefix: String,
    pub ext: String,
    pub padding: usize,
    pub frames: BTreeMap<i64, PathBuf>,
    pub sizes: BTreeMap<i64, u64>,
    pub movie_path: PathBuf,
    /// missing frames: [first, last] of each hole. Ranges, not one entry per frame: two images with distant numbers
    /// (1 and 60,000,000) would fill the memory
    pub gaps: Vec<(i64, i64)>,
    pub empty_files: Vec<i64>,
    /// paths, sizes and dates of the files when they were listed (`disk_stamp`); 0 = unknown
    pub stamp: u64,
}

/// Most missing frames listed one by one.
const BAD_MAX: usize = 20_000;

impl Sequence {
    pub fn images(directory: PathBuf, prefix: String, ext: String, padding: usize) -> Self {
        Sequence {
            kind: SeqKind::Images,
            directory,
            prefix,
            ext,
            padding,
            frames: BTreeMap::new(),
            sizes: BTreeMap::new(),
            movie_path: PathBuf::new(),
            gaps: vec![],
            empty_files: vec![],
            stamp: 0,
        }
    }
    pub fn movie(directory: PathBuf, path: PathBuf) -> Self {
        let mut s = Self::images(directory, String::new(), String::new(), 0);
        s.kind = SeqKind::Movie;
        s.movie_path = path;
        s
    }
    /// Counts a file of the sequence in `stamp` (in any order).
    fn stamp_file(&mut self, en: &Entry) {
        self.stamp = self.stamp.wrapping_add(en.stamp());
    }
    /// `stamp` of the same files as they are on the disk now (reads the folder: never on the interface thread).
    pub fn disk_stamp(&self) -> Option<u64> {
        let files: std::collections::HashSet<&Path> = match self.kind {
            SeqKind::Movie => [self.movie_path.as_path()].into(),
            SeqKind::Images => self.frames.values().map(|p| p.as_path()).collect(),
        };
        let l = list_dir(&self.directory).ok()?;
        Some(l.iter().filter(|e| files.contains(e.path.as_path())).fold(0, |s, e| s.wrapping_add(e.stamp())))
    }
    /// Same files, unchanged between the two listings?
    pub fn same_media(&self, o: &Sequence) -> bool {
        std::ptr::eq(self, o)
            || (self.stamp != 0
                && self.stamp == o.stamp
                && self.kind == o.kind
                && self.movie_path == o.movie_path
                && self.frames == o.frames)
    }
    /// Computes missing frames and empty / truncated files.
    pub fn finalize(&mut self) {
        self.gaps.clear();
        self.empty_files.clear();
        if self.kind != SeqKind::Images || self.frames.is_empty() {
            return;
        }
        let nums = self.frames.keys().copied();
        self.gaps = nums.clone().zip(nums.skip(1)).filter(|(a, b)| b - a > 1).map(|(a, b)| (a + 1, b - 1)).collect();
        if !self.sizes.is_empty() {
            let mut vals: Vec<u64> = self.sizes.values().copied().collect();
            vals.sort_unstable();
            let med = vals[vals.len() / 2] as f64;
            self.empty_files = self
                .sizes
                .iter()
                .filter(|(_, &s)| s == 0 || (med > 50_000.0 && (s as f64) < med * 0.05))
                .map(|(f, _)| *f)
                .collect();
        }
    }
    pub fn label(&self) -> String {
        if self.kind == SeqKind::Movie {
            return file_name(&self.movie_path);
        }
        format!("{}{}{}", self.prefix, "#".repeat(self.padding), self.ext)
    }
    pub fn ext_upper(&self) -> String {
        let e = if self.kind == SeqKind::Movie {
            ext_of(&self.movie_path.to_string_lossy())
        } else {
            self.ext.trim_start_matches('.').to_string()
        };
        e.to_uppercase()
    }
    pub fn first(&self) -> i64 {
        self.frames.keys().next().copied().unwrap_or(0)
    }
    pub fn last(&self) -> i64 {
        self.frames.keys().next_back().copied().unwrap_or(0)
    }
    /// Missing and empty frames one by one, for the timeline: the first `BAD_MAX` ones.
    pub fn bad_frames(&self) -> Vec<i64> {
        let missing = self.gaps.iter().flat_map(|&(a, b)| a..=b).take(BAD_MAX);
        let mut v: Vec<i64> = missing.chain(self.empty_files.iter().copied()).collect();
        v.sort_unstable();
        v
    }
    pub fn missing_count(&self) -> usize {
        self.gaps.iter().map(|(a, b)| (b - a + 1) as usize).sum()
    }
    /// Number of missing and empty frames.
    pub fn bad_count(&self) -> usize {
        self.missing_count() + self.empty_files.len()
    }
    pub fn has_bad(&self) -> bool {
        !self.gaps.is_empty() || !self.empty_files.is_empty()
    }
    pub fn summary(&self) -> String {
        if self.kind == SeqKind::Movie {
            return format!("QuickTime : {}", self.label());
        }
        let mut s = crate::tf!(
            "{}  {}-{}  ({} fichiers)",
            "{}  {}-{}  ({} files)",
            self.ext_upper(),
            self.first(),
            self.last(),
            self.frames.len()
        );
        if !self.gaps.is_empty() {
            s += &crate::tf!("  —  {} manquante(s)", "  —  {} missing", self.missing_count());
        }
        if !self.empty_files.is_empty() {
            s += &crate::tf!("  —  {} vide(s)/corrompue(s)", "  —  {} empty/corrupt", self.empty_files.len());
        }
        s
    }
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

#[derive(Clone, Debug, Default)]
pub struct Version {
    pub shot: String,
    pub dept: String,
    pub name: String,
    pub path: PathBuf,
    pub branch: String,
    pub number: i64,
    pub nonstandard: bool,
    pub is_loose_movie: bool,
    pub group: String,
    pub loose: bool,
    pub range_warning: String,
    /// validated by hand: the (orange) warning is ignored, the version turns green
    pub validated: bool,
    pub mtime: f64,
    pub sequences: Vec<Arc<Sequence>>,
    pub scanned: bool,
    pub error: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ok,
    Warn,
    Error,
    Unknown,
}

pub fn norm_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\");
    let s = s.trim_end_matches('\\').to_string();
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}

impl Version {
    pub fn new(shot: &str, dept: &str, name: &str, path: PathBuf) -> Self {
        Version { shot: shot.into(), dept: dept.into(), name: name.into(), path, ..Default::default() }
    }
    pub fn key(&self) -> String {
        norm_key(&self.path)
    }
    /// Media of a free sub-folder: `shot` is the row of the browser (a date…), `group` the folders below it, and
    /// there is no department.
    pub fn in_free_tree(&self) -> bool {
        self.dept.is_empty() && !self.shot.is_empty()
    }
    /// Name in the headers: "lighting · work_v003".
    pub fn label(&self) -> String {
        if self.shot.is_empty() || self.dept.is_empty() {
            self.name.clone()
        } else {
            format!("{} · {}", self.dept, self.short())
        }
    }
    /// Name in the tree of a free sub-folder, without the extension (shown at the end of the row).
    pub fn stem(&self) -> &str {
        let ext = self.path.extension().map(|e| e.len() + 1).unwrap_or(0);
        match self.name.len().checked_sub(ext).and_then(|i| self.name.split_at_checked(i)) {
            Some((stem, e)) if !stem.is_empty() && self.path.to_string_lossy().ends_with(e) && e.starts_with('.') => {
                stem
            }
            _ => &self.name,
        }
    }
    /// Kind of a media of a free sub-folder, for the format filter (`pipeline::FORMATS`).
    pub fn format(&self) -> &'static str {
        let Some(s) = self.sequences.first() else { return "images" };
        match (s.kind, s.ext_upper().as_str()) {
            (SeqKind::Images, "EXR") => "exr",
            (SeqKind::Images, _) => "images",
            (SeqKind::Movie, "MOV") => "mov",
            (SeqKind::Movie, "MP4") => "mp4",
            (SeqKind::Movie, _) => "videos",
        }
    }
    /// Short name for the interface: work_v003, graded/A_V2…
    pub fn short(&self) -> String {
        let mut n = self.name.clone();
        if self.in_free_tree() {
            return if self.group.is_empty() { n } else { format!("{}/{n}", self.group) };
        }
        let lower = n.to_lowercase();
        let pres = [format!("{}-{}-", self.shot, self.dept), format!("{}_", self.shot), format!("{}-", self.shot)];
        let mut done = false;
        for pre in pres.iter() {
            if !self.shot.is_empty() && lower.starts_with(&pre.to_lowercase()) && n.len() > pre.len() {
                if let Some(rest) = n.get(pre.len()..) {
                    n = rest.to_string();
                    done = true;
                    break;
                }
            }
        }
        if !done && !self.shot.is_empty() && lower == self.shot.to_lowercase() {
            n = crate::i18n::tr("(sans suffixe)").into();
        }
        if self.group.is_empty() {
            n
        } else {
            format!("{}/{}", self.group, n)
        }
    }
    pub fn image_range(&self) -> Option<(i64, i64)> {
        let s = self.best_sequence("EXR")?;
        if s.kind == SeqKind::Images {
            Some((s.first(), s.last()))
        } else {
            None
        }
    }
    pub fn best_sequence(&self, prefer: &str) -> Option<Arc<Sequence>> {
        if self.sequences.is_empty() {
            return None;
        }
        if let Some(s) = self.sequences.iter().find(|s| s.ext_upper() == prefer.to_uppercase()) {
            return Some(s.clone());
        }
        self.sequences
            .iter()
            .max_by_key(|s| if s.kind == SeqKind::Images { s.frames.len() } else { 1_000_000 })
            .cloned()
    }
    pub fn status(&self) -> Status {
        if !self.scanned {
            return Status::Unknown;
        }
        if !self.error.is_empty() || self.sequences.is_empty() {
            return Status::Error;
        }
        if (self.sequences.iter().any(|s| s.has_bad()) || !self.range_warning.is_empty()) && !self.validated {
            return Status::Warn;
        }
        Status::Ok
    }
}

#[derive(Clone, Debug, Default)]
pub struct Department {
    pub name: String,
    #[allow(dead_code)]
    pub path: PathBuf,
    pub versions: Vec<Version>,
    pub ignored: Vec<String>,
}

/// Is the folder `group` of a free tree inside `parent` ("exr/v001" in "exr")?
pub fn in_folder(group: &str, parent: &str) -> bool {
    group.strip_prefix(parent).is_some_and(|r| r.starts_with('/'))
}

impl Department {
    /// Does this folder of a free tree hold something, itself or below?
    pub fn has_folder(&self, group: &str) -> bool {
        self.versions.iter().any(|v| v.group == group || in_folder(&v.group, group))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Shot {
    pub name: String,
    pub path: PathBuf,
    pub departments: Vec<Department>,
    pub scanned: bool,
    /// row of a free sub-folder that couldn't be read
    pub error: String,
}

impl Shot {
    pub fn dept(&self, name: &str) -> Option<&Department> {
        self.departments.iter().find(|d| d.name == name)
    }
    pub fn find_version(&self, key: &str) -> Option<&Version> {
        self.departments.iter().flat_map(|d| d.versions.iter()).find(|v| v.key() == key)
    }
    pub fn find_version_mut(&mut self, key: &str) -> Option<&mut Version> {
        self.departments.iter_mut().flat_map(|d| d.versions.iter_mut()).find(|v| v.key() == key)
    }
    /// Default plate: labo/graded first (then standard, flat, proxies), the most recent.
    /// If a roto/paint carries a plate's name (…_A_V2_roto_output_v001 -> …_A_V2), that one is taken.
    pub fn plate(&self, for_version: Option<&Version>) -> Option<&Version> {
        let pipe = pipeline::of(&self.path);
        if pipe.is_free() {
            return None;
        }
        let d = self.dept(&pipe.plate_dept())?;
        if d.versions.is_empty() {
            return None;
        }
        let rank = |v: &Version| (pipe.group_rank(&v.group), -v.number, -(v.mtime as i64));
        if let Some(fv) = for_version {
            let n = fv.name.to_lowercase();
            let matches: Vec<&Version> = d
                .versions
                .iter()
                .filter(|p| p.key() != fv.key() && n.starts_with(&(p.name.to_lowercase() + "_")))
                .collect();
            if !matches.is_empty() {
                let longest = matches.iter().map(|p| p.name.len()).max().unwrap();
                return matches.into_iter().filter(|p| p.name.len() == longest).min_by_key(|p| rank(p));
            }
        }
        d.versions.iter().min_by_key(|v| rank(v))
    }
}

struct Entry {
    name: String,
    path: PathBuf,
    is_dir: bool,
    size: u64,
    mtime: f64,
}

impl Entry {
    fn stamp(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&self.path, self.size, self.mtime.to_bits()).hash(&mut h);
        h.finish()
    }
}

fn list_dir(path: &Path) -> Result<Vec<Entry>, String> {
    let rd = std::fs::read_dir(path).map_err(|e| e.to_string())?;
    let mut out = vec![];
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let ft = e.file_type().ok();
        let mut is_dir = ft.map(|t| t.is_dir()).unwrap_or(false);
        let (mut size, mut mtime) = (0, 0.0);
        if ft.map(|t| t.is_symlink()).unwrap_or(false) {
            is_dir = e.path().is_dir();
        }
        if let Ok(md) = e.metadata() {
            size = md.len();
            mtime = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
        }
        out.push(Entry { name, path: e.path(), is_dir, size, mtime });
    }
    out.sort_by_key(|e| e.name.to_lowercase());
    Ok(out)
}

fn subdirs(path: &Path) -> Vec<Entry> {
    list_dir(path).unwrap_or_default().into_iter().filter(|e| e.is_dir).collect()
}

/// Shots (or assets, dates…) of a sub-folder of a project (`Pipeline::shots_dir`), with its settings.
pub fn scan_shot_list(dir: &Path, pipe: &Pipeline) -> Vec<Shot> {
    let mut l: Vec<Shot> = subdirs(dir)
        .into_iter()
        .filter(|e| !e.name.starts_with('.'))
        .map(|e| Shot { name: e.name, path: e.path, ..Default::default() })
        .collect();
    if pipe.is_free() {
        l.sort_by(|a, b| free_order(&a.name, &b.name, pipe.free.recent_first));
    }
    l
}

/// Names compared with their numbers as numbers: "v2" before "v10".
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (la, lb) = (a.to_lowercase(), b.to_lowercase());
    let (mut x, mut y) = (la.as_str(), lb.as_str());
    loop {
        let (nx, ny) = (digits(x), digits(y));
        if nx > 0 && ny > 0 {
            let (p, q) = (x[..nx].trim_start_matches('0'), y[..ny].trim_start_matches('0'));
            match p.len().cmp(&q.len()).then(p.cmp(q)) {
                Ordering::Equal => (x, y) = (&x[nx..], &y[ny..]),
                o => return o,
            }
            continue;
        }
        match (x.chars().next(), y.chars().next()) {
            (Some(p), Some(q)) if p == q => (x, y) = (&x[p.len_utf8()..], &y[p.len_utf8()..]),
            (p, q) => return p.cmp(&q).then_with(|| a.cmp(b)),
        }
    }
}

/// Order of the rows of a free sub-folder. Latest first: the folders starting with a number (dates), from the
/// highest, then the others from A to Z.
fn free_order(a: &str, b: &str, recent_first: bool) -> Ordering {
    let dated = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
    match (recent_first, dated(a), dated(b)) {
        (true, true, true) => natural_cmp(b, a),
        (true, true, false) => Ordering::Less,
        (true, false, true) => Ordering::Greater,
        _ => natural_cmp(a, b),
    }
}

/// Order of the folders of a free tree ("exr/v001"): each one right before what it contains.
fn group_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.split('/').filter(|s| !s.is_empty()), b.split('/').filter(|s| !s.is_empty()));
    loop {
        match (x.next(), y.next()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) => match natural_cmp(p, q) {
                Ordering::Equal => {}
                o => return o,
            },
        }
    }
}

/// Everything below a row of a free sub-folder, in one department without a name: each media is a version, its
/// `group` is the folder it is in.
fn scan_tree(pipe: &Pipeline, shot: &Shot) -> Result<Department, String> {
    fn walk(pipe: &Pipeline, shot: &str, d: &mut Department, folder: &Path, group: &str, depth: usize, l: Vec<Entry>) {
        let mut files = vec![];
        for en in l.into_iter().filter(|e| !e.name.starts_with('.')) {
            if en.is_dir {
                let sub = if group.is_empty() { en.name.clone() } else { format!("{group}/{}", en.name) };
                if depth >= pipe.free.depth {
                    d.ignored.push(sub);
                } else if let Ok(l) = list_dir(&en.path) {
                    walk(pipe, shot, d, &en.path, &sub, depth + 1, l);
                }
            } else {
                let x = ext_of(&en.name);
                if pipe.is_image_ext(&x) || pipe.is_movie_ext(&x) {
                    files.push(en);
                }
            }
        }
        let mut l = media_versions(pipe, shot, "", folder, group, files, true);
        l.sort_by(|a, b| natural_cmp(&a.name, &b.name));
        // the same sequence in EXR and in JPG: two names
        let names: Vec<String> = l.iter().map(|v| v.name.clone()).collect();
        for i in 1..l.len() {
            if names[i] == names[i - 1] {
                l[i].name = format!("{} ({})", names[i], l[i].sequences[0].ext_upper());
            }
        }
        d.versions.extend(l);
    }
    let mut d = Department { path: shot.path.clone(), ..Default::default() };
    walk(pipe, &shot.name, &mut d, &shot.path, "", 0, list_dir(&shot.path)?);
    d.versions.sort_by(|a, b| group_cmp(&a.group, &b.group));
    Ok(d)
}

/// Departments and version folders of a shot, with the settings of the sub-folder it is in.
pub fn scan_shot(shot: &mut Shot) {
    let pipe = pipeline::of(&shot.path);
    if pipe.is_free() {
        shot.error.clear();
        shot.departments = match scan_tree(&pipe, shot) {
            Ok(d) => vec![d],
            Err(e) => {
                shot.error = e;
                vec![]
            }
        };
        shot.scanned = true;
        return;
    }
    let images = pipe.depts_dir(&shot.path);
    let present: HashMap<String, Entry> = subdirs(&images).into_iter().map(|e| (e.name.to_lowercase(), e)).collect();
    shot.departments.clear();
    for def in pipe.departments.iter() {
        let Some(e) = present.get(&def.folder().to_lowercase()) else { continue };
        let dept = def.name.as_str();
        if def.layout == Layout::Free {
            shot.departments.push(scan_free(&pipe, &shot.name, dept, &e.path));
            continue;
        }
        let mut d = Department { name: dept.into(), path: e.path.clone(), ..Default::default() };
        let rx = pipe.version_rx(&shot.name, def);
        let lrx = loose_regex(&shot.name);
        let entries = list_dir(&e.path).unwrap_or_default();
        let loose_version = |en: &Entry, group: &str| -> Option<Version> {
            let m = lrx.captures(&en.name)?;
            let take = m.name("take").map(|x| x.as_str().to_string()).unwrap_or_default();
            let ver = m.name("ver").and_then(|x| x.as_str().parse().ok()).unwrap_or(1);
            let mut v = Version::new(&shot.name, dept, &en.name, en.path.clone());
            v.branch = take;
            v.number = ver;
            v.group = group.into();
            v.loose = true;
            v.mtime = en.mtime;
            Some(v)
        };
        for en in entries.iter() {
            if en.is_dir {
                if let Some(m) = rx.captures(&en.name) {
                    let mut v = Version::new(&shot.name, dept, &en.name, en.path.clone());
                    v.branch = m.branch;
                    v.number = m.number;
                    v.nonstandard = m.nonstandard;
                    v.mtime = en.mtime;
                    d.versions.push(v);
                    continue;
                }
                if def.layout != Layout::Grouped {
                    d.ignored.push(en.name.clone());
                    continue;
                }
                if let Some(v) = loose_version(en, "") {
                    d.versions.push(v);
                    continue;
                }
                // storage sub-folder (flat, graded…): look for versions in it
                let (mut found, mut has_images) = (0, false);
                for se in list_dir(&en.path).unwrap_or_default() {
                    if se.is_dir {
                        if let Some(m2) = rx.captures(&se.name) {
                            let mut v = Version::new(&shot.name, dept, &se.name, se.path.clone());
                            v.branch = m2.branch;
                            v.number = m2.number;
                            v.nonstandard = m2.nonstandard;
                            v.group = en.name.clone();
                            v.mtime = se.mtime;
                            d.versions.push(v);
                            found += 1;
                            continue;
                        }
                        if let Some(v) = loose_version(&se, &en.name) {
                            d.versions.push(v);
                            found += 1;
                        } else {
                            d.ignored.push(format!("{}/{}", en.name, se.name));
                        }
                    } else {
                        let x = ext_of(&se.name);
                        if pipe.is_image_ext(&x) || pipe.is_movie_ext(&x) {
                            has_images = true;
                        }
                    }
                }
                if found == 0 && has_images {
                    // images placed directly in flat/: the folder itself is the version
                    let mut v = Version::new(&shot.name, dept, &en.name, en.path.clone());
                    v.branch = en.name.clone();
                    v.number = 1;
                    v.loose = true;
                    v.mtime = en.mtime;
                    d.versions.push(v);
                } else if found == 0 {
                    d.ignored.push(en.name.clone());
                }
            } else if def.loose_movies && pipe.is_movie_ext(&ext_of(&en.name)) {
                // e.g. motion: QuickTimes often placed loose, free naming
                let mut v = Version::new(&shot.name, dept, &en.name, en.path.clone());
                v.is_loose_movie = true;
                let mut s = Sequence::movie(e.path.clone(), en.path.clone());
                s.stamp_file(en);
                s.finalize();
                v.sequences = vec![Arc::new(s)];
                v.scanned = true;
                v.number = en.mtime as i64;
                d.versions.push(v);
            }
        }
        d.versions.sort_by(|a, b| {
            (pipe.group_rank(&a.group), a.group.to_lowercase(), !a.is_loose_movie, -a.number)
                .cmp(&(pipe.group_rank(&b.group), b.group.to_lowercase(), !b.is_loose_movie, -b.number))
                .then(b.mtime.partial_cmp(&a.mtime).unwrap_or(std::cmp::Ordering::Equal))
                .then(a.branch.cmp(&b.branch))
        });
        d.ignored.sort();
        shot.departments.push(d);
    }
    shot.scanned = true;
}

/// (subject, version number) of a free name: demo_intro_0010_arbre1_morph_v003 -> ("arbre1_morph", 3).
fn loose_parts(shot: &str, stem: &str) -> (String, i64) {
    let (base, ver) = match ver_tail().captures(stem) {
        Some(m) => (stem[..m.get(0).unwrap().start()].to_string(), m[1].parse().unwrap_or(1)),
        None => (stem.to_string(), 1),
    };
    let mut b = base.clone();
    if b.to_lowercase().starts_with(&shot.to_lowercase()) {
        if let Some(rest) = b.get(shot.len()..) {
            b = rest.trim_start_matches(['_', '-']).to_string();
        }
    }
    (if b.is_empty() { stem.to_string() } else { b }, ver)
}

/// Media files of a folder with free naming, one version each: an image sequence, a movie or a single image.
/// `any_name`: free sub-folder, without any convention (`free_frame`).
fn media_versions(
    pipe: &Pipeline,
    shot: &str,
    dept: &str,
    folder: &Path,
    group: &str,
    files: Vec<Entry>,
    any_name: bool,
) -> Vec<Version> {
    let mut out = vec![];
    let frame = if any_name { free_frame() } else { seq_frame() };
    // numbered images (sketch.0001.png…) = one sequence; the rest = one file per version
    let mut seqs: BTreeMap<(String, String), Vec<(i64, Entry)>> = BTreeMap::new();
    let mut singles = vec![];
    for en in files {
        let x = ext_of(&en.name);
        let m = if pipe.is_image_ext(&x) { frame.captures(&en.name) } else { None };
        match m {
            Some(m) if !m["prefix"].to_lowercase().ends_with("_v") && !m["prefix"].to_lowercase().ends_with("-v") => {
                let key = (m["prefix"].to_string(), m["ext"].to_string());
                let fr: i64 = m["frame"].parse().unwrap_or(0);
                seqs.entry(key).or_default().push((fr, en));
            }
            _ => singles.push(en),
        }
    }
    for ((prefix, ext), items) in seqs {
        // shot_0010.jpg, shot_0020.jpg…: stills of several shots, not a sequence
        let shots = any_name && items.iter().all(|(f, _)| f % 10 == 0);
        if items.len() < 2 || shots {
            singles.extend(items.into_iter().map(|(_, e)| e));
            continue;
        }
        let stem = match prefix.trim_end_matches(['.', '_']) {
            "" => format!("{}{ext}", "#".repeat(4)),
            s => s.to_string(),
        };
        let (take, ver) = loose_parts(shot, &stem);
        let pad = frame.captures(&items[0].1.name).map(|m| m["frame"].len()).unwrap_or(4);
        let mut seq = Sequence::images(folder.to_path_buf(), prefix.clone(), ext.clone(), pad);
        let mtime = items[0].1.mtime;
        for (fr, en) in items {
            seq.frames.insert(fr, en.path.clone());
            seq.sizes.insert(fr, en.size);
            seq.stamp_file(&en);
        }
        seq.finalize();
        let mut v = Version::new(shot, dept, &stem, folder.join(format!("{}{}{}", prefix, "#".repeat(pad), ext)));
        v.branch = take;
        v.number = ver;
        v.group = group.into();
        v.loose = true;
        v.mtime = mtime;
        v.sequences = vec![Arc::new(seq)];
        v.scanned = true;
        out.push(v);
    }
    for en in singles {
        let p = Path::new(&en.name);
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
        let (take, ver) = loose_parts(shot, &stem);
        let mut seq = if pipe.is_movie_ext(&ext_of(&en.name)) {
            Sequence::movie(folder.to_path_buf(), en.path.clone())
        } else {
            let mut s = Sequence::images(folder.to_path_buf(), stem.clone(), ext, 0);
            s.frames.insert(1, en.path.clone());
            s.sizes.insert(1, en.size);
            s
        };
        seq.stamp_file(&en);
        seq.finalize();
        let mut v = Version::new(shot, dept, &en.name, en.path.clone());
        v.branch = take;
        v.number = ver;
        v.group = group.into();
        v.loose = true;
        v.mtime = en.mtime;
        v.sequences = vec![Arc::new(seq)];
        v.scanned = true;
        out.push(v);
    }
    out
}

/// Free-tree department (e.g. ia: images/ and videos/ sub-folders, bg/, topaz_upscale/…).
fn scan_free(pipe: &Pipeline, shot: &str, dept: &str, path: &Path) -> Department {
    let mut d = Department { name: dept.into(), path: path.to_path_buf(), ..Default::default() };
    fn walk(pipe: &Pipeline, shot: &str, d: &mut Department, folder: &Path, group: &str, depth: usize) {
        let dept = d.name.clone();
        let Ok(entries) = list_dir(folder) else { return };
        let mut files = vec![];
        for en in entries {
            if en.name.starts_with('.') {
                continue;
            }
            let sub_group = if group.is_empty() { en.name.clone() } else { format!("{}/{}", group, en.name) };
            if en.is_dir {
                let versioned =
                    ver_tail().is_match(&en.name) || en.name.to_lowercase().starts_with(&shot.to_lowercase());
                if versioned {
                    let (take, ver) = loose_parts(shot, &en.name);
                    let mut v = Version::new(shot, &d.name.clone(), &en.name, en.path.clone());
                    v.branch = take;
                    v.number = ver;
                    v.group = group.into();
                    v.loose = true;
                    v.mtime = en.mtime;
                    d.versions.push(v);
                } else if depth < 3 {
                    walk(pipe, shot, d, &en.path, &sub_group, depth + 1);
                } else {
                    d.ignored.push(sub_group);
                }
            } else {
                let x = ext_of(&en.name);
                if pipe.is_image_ext(&x) || pipe.is_movie_ext(&x) {
                    files.push(en);
                }
            }
        }
        d.versions.extend(media_versions(pipe, shot, &dept, folder, group, files, false));
    }
    walk(pipe, shot, &mut d, path, "", 0);
    d.versions.sort_by(|a, b| {
        (a.group.to_lowercase(), a.branch.to_lowercase(), -a.number)
            .cmp(&(b.group.to_lowercase(), b.branch.to_lowercase(), -b.number))
            .then(b.mtime.partial_cmp(&a.mtime).unwrap_or(std::cmp::Ordering::Equal))
    });
    d.ignored.sort();
    d
}

/// Result of a version scan (done in the background).
pub struct VersionScan {
    pub sequences: Vec<Arc<Sequence>>,
    pub error: String,
}

/// Scan of a version folder, as deep as the settings of its sub-folder say.
pub fn scan_version(path: &Path) -> VersionScan {
    scan_version_path(path, pipeline::of(path).version_depth)
}

/// Lists a version's files (down to `max_depth` sub-levels, e.g. …/v003/jpg/) and groups them into sequences.
pub fn scan_version_path(path: &Path, max_depth: usize) -> VersionScan {
    let mut groups: BTreeMap<(PathBuf, String, String, usize), Sequence> = BTreeMap::new();
    let mut movies = vec![];
    let mut error = String::new();
    fn walk(
        pipe: &Pipeline,
        path: &Path,
        depth: usize,
        max_depth: usize,
        groups: &mut BTreeMap<(PathBuf, String, String, usize), Sequence>,
        movies: &mut Vec<Sequence>,
        error: &mut String,
    ) {
        let entries = match list_dir(path) {
            Ok(e) => e,
            Err(e) => {
                *error = e;
                return;
            }
        };
        for en in entries {
            if en.is_dir {
                if depth < max_depth {
                    walk(pipe, &en.path, depth + 1, max_depth, groups, movies, error);
                }
                continue;
            }
            let x = ext_of(&en.name);
            if pipe.is_movie_ext(&x) {
                let mut s = Sequence::movie(path.to_path_buf(), en.path.clone());
                s.stamp_file(&en);
                movies.push(s);
                continue;
            }
            if !pipe.is_image_ext(&x) {
                continue;
            }
            let Some(m) = frame_re().captures(&en.name) else { continue };
            let fr = &m["frame"];
            let key = (path.to_path_buf(), m["prefix"].to_string(), m["ext"].to_lowercase(), fr.len());
            let s = groups.entry(key).or_insert_with(|| {
                Sequence::images(path.to_path_buf(), m["prefix"].to_string(), m["ext"].to_string(), fr.len())
            });
            let f: i64 = fr.parse().unwrap_or(0);
            s.frames.insert(f, en.path.clone());
            s.sizes.insert(f, en.size);
            s.stamp_file(&en);
        }
    }
    let pipe = pipeline::of(path);
    walk(&pipe, path, 0, max_depth, &mut groups, &mut movies, &mut error);
    let mut seqs: Vec<Sequence> = groups.into_values().filter(|s| !s.frames.is_empty()).collect();
    let order = |e: &str| pipe.format_rank(e);
    seqs.sort_by(|a, b| {
        (order(&a.ext), std::cmp::Reverse(a.frames.len())).cmp(&(order(&b.ext), std::cmp::Reverse(b.frames.len())))
    });
    let mut out: Vec<Arc<Sequence>> = vec![];
    for mut s in seqs.into_iter().chain(movies) {
        s.finalize();
        out.push(Arc::new(s));
    }
    VersionScan { sequences: out, error }
}

pub fn apply_scan(v: &mut Version, scan: VersionScan) {
    v.sequences = scan.sequences;
    v.error = scan.error;
    v.scanned = true;
}

/// "[1,2,3,7,9,10]" -> "1-3, 7, 9-10"
pub fn ranges(frames: &[i64]) -> String {
    let mut f: Vec<i64> = frames.to_vec();
    f.sort_unstable();
    f.dedup();
    let mut out = vec![];
    let mut i = 0;
    while i < f.len() {
        let mut j = i;
        while j + 1 < f.len() && f[j + 1] == f[j] + 1 {
            j += 1;
        }
        out.push((f[i], f[j]));
        i = j + 1;
    }
    ranges_text(&out)
}

/// "[(1, 3), (7, 7)]" -> "1-3, 7"
pub fn ranges_text(ranges: &[(i64, i64)]) -> String {
    let l: Vec<String> = ranges.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).collect();
    l.join(", ")
}

/// Shot filter. A number ("20") targets the shot number: 0020, 0120… (end of the number, zeros ignored),
/// not 0200. Text searches the name. Several terms separated by space/comma = OR.
pub fn shot_matches(name: &str, text: &str) -> bool {
    static NUM: OnceLock<Regex> = OnceLock::new();
    let num_re = NUM.get_or_init(|| Regex::new(r"(\d+)\D*$").unwrap());
    let name = name.to_lowercase();
    let terms: Vec<String> =
        text.to_lowercase().split([' ', ',', ';', '\t']).filter(|t| !t.is_empty()).map(String::from).collect();
    if terms.is_empty() {
        return true;
    }
    let num = num_re.captures(&name).map(|m| m[1].trim_start_matches('0').to_string());
    for t in terms {
        if t.chars().all(|c| c.is_ascii_digit()) {
            let t = t.trim_start_matches('0');
            if let Some(n) = &num {
                if if t.is_empty() { n.is_empty() } else { n.ends_with(t) } {
                    return true;
                }
            }
        } else if name.contains(&t) {
            return true;
        }
    }
    false
}

/// Name filter of a free sub-folder: the text is searched in the name (terms separated by space/comma = OR).
pub fn free_matches(name: &str, text: &str) -> bool {
    let name = name.to_lowercase();
    let text = text.to_lowercase();
    let mut terms = text.split([' ', ',', ';', '\t']).filter(|t| !t.is_empty()).peekable();
    terms.peek().is_none() || terms.any(|t| name.contains(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(l: &[&str], recent_first: bool) -> Vec<String> {
        let mut l: Vec<String> = l.iter().map(|s| s.to_string()).collect();
        l.sort_by(|a, b| free_order(a, b, recent_first));
        l
    }

    #[test]
    fn dates_of_a_free_folder() {
        let l = ["261204", "_old", "261210 retours", "261205 - send agence", "archive"];
        assert_eq!(sorted(&l, true), ["261210 retours", "261205 - send agence", "261204", "_old", "archive"]);
        assert_eq!(sorted(&["take 10", "Take 2", "a"], false), ["a", "Take 2", "take 10"]);
        assert_eq!(sorted(&["2026-12-05", "2026-12-11", "2026-1-30"], true), ["2026-12-11", "2026-12-05", "2026-1-30"]);
    }

    #[test]
    fn free_tree_reads_every_level() {
        let dir = std::env::temp_dir().join(format!("checkmate_free_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut files: Vec<String> =
            ["edit v01.mov", "MOV/HD/finish.mp4", "stills/sh_0010.jpg", "stills/sh_0020.jpg", "notes/read.txt"]
                .map(String::from)
                .to_vec();
        for f in [1001, 1002, 1004] {
            files.push(format!("EXR/ACES/v001/comp.{f}.exr"));
            files.push(format!("EXR/ACES/v001/comp.{f}.jpg"));
            files.push(format!("raw/IMG{f}.png"));
        }
        files.push("a/b/c/deep.mov".into());
        for f in &files {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        let mut pipe = Pipeline::free_from(&Pipeline::default(), "OUT");
        let shot = Shot { name: "261204".into(), path: dir.clone(), ..Default::default() };
        let d = scan_tree(&pipe, &shot).unwrap();
        let got: Vec<(&str, &str, &str)> =
            d.versions.iter().map(|v| (v.group.as_str(), v.stem(), v.format())).collect();
        let want = [
            ("", "edit v01", "mov"),
            ("a/b/c", "deep", "mov"),
            ("EXR/ACES/v001", "comp", "exr"),
            ("EXR/ACES/v001", "comp (JPG)", "images"),
            ("MOV/HD", "finish", "mp4"),
            ("raw", "IMG", "images"),
            ("stills", "sh_0010", "images"),
            ("stills", "sh_0020", "images"),
        ];
        assert_eq!(got, want);
        assert_eq!(d.versions[2].sequences[0].gaps, [(1003, 1003)]);
        assert_eq!(d.versions[2].short(), "EXR/ACES/v001/comp");
        assert!(d.versions.iter().all(|v| v.in_free_tree() && v.scanned));
        pipe.free.depth = 2;
        let d = scan_tree(&pipe, &shot).unwrap();
        assert_eq!(d.ignored, ["a/b/c", "EXR/ACES/v001"]);
        assert_eq!(d.versions.len(), 5);
        assert!(scan_tree(&pipe, &Shot { path: dir.join("gone"), ..shot }).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(free_matches("261205 - send agence", "agence, client"));
        assert!(!free_matches("261205", "0512"));
    }

    #[test]
    fn loose() {
        let r = loose_regex("demo_intro_0030");
        let m = r.captures("demo_intro_0030_A_V2").unwrap();
        assert_eq!(m.name("take").unwrap().as_str(), "A");
        assert_eq!(m.name("ver").unwrap().as_str(), "2");
        let m = r.captures("demo_intro_0030_A").unwrap();
        assert_eq!(m.name("take").unwrap().as_str(), "A");
        assert!(m.name("ver").is_none());
        let m = loose_regex("demo_intro_0090").captures("demo_intro_0090_A_V2_roto_output_v003").unwrap();
        assert_eq!(m.name("ver").unwrap().as_str(), "003");
        assert_eq!(loose_parts("demo_intro_0010", "demo_intro_0010_arbre1_morph_v003"), ("arbre1_morph".into(), 3));
        assert!(shot_matches("demo_intro_0120", "20"));
        assert!(!shot_matches("demo_intro_0200", "20"));
        assert_eq!(ranges(&[1, 2, 3, 7, 9, 10]), "1-3, 7, 9-10");
    }
}
