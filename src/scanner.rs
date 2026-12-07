//! Lecture de l'arborescence projet : <root>/WORK/shots/<shot>/images/<dept>/<shot>-<dept>-<branche>_v###.
//!
//! Le scan se fait en deux temps (le serveur est en réseau) :
//!   * `scan_shot_list` / `scan_shot` : noms des shots, départements et dossiers de version ;
//!   * `scan_version` : fichiers d'une version et détection des séquences (en tâche de fond).

use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::UNIX_EPOCH;

use crate::pipeline::{self, Layout};

pub fn is_image_ext(e: &str) -> bool {
    pipeline::current().is_image_ext(e)
}
pub fn is_movie_ext(e: &str) -> bool {
    pipeline::current().is_movie_ext(e)
}
fn ext_of(name: &str) -> String {
    Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}
fn group_rank(group: &str) -> usize {
    pipeline::current().group_rank(group)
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
    pub missing: Vec<i64>,
    pub empty_files: Vec<i64>,
}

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
            missing: vec![],
            empty_files: vec![],
        }
    }
    pub fn movie(directory: PathBuf, path: PathBuf) -> Self {
        let mut s = Self::images(directory, String::new(), String::new(), 0);
        s.kind = SeqKind::Movie;
        s.movie_path = path;
        s
    }
    /// Calcule les frames manquantes et les fichiers vides / tronqués.
    pub fn finalize(&mut self) {
        self.missing.clear();
        self.empty_files.clear();
        if self.kind != SeqKind::Images || self.frames.is_empty() {
            return;
        }
        let (a, b) = (self.first(), self.last());
        self.missing = (a..=b).filter(|f| !self.frames.contains_key(f)).collect();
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
    pub fn bad_frames(&self) -> Vec<i64> {
        let mut v: Vec<i64> = self.missing.iter().chain(self.empty_files.iter()).copied().collect();
        v.sort_unstable();
        v.dedup();
        v
    }
    pub fn has_bad(&self) -> bool {
        !self.missing.is_empty() || !self.empty_files.is_empty()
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
        if !self.missing.is_empty() {
            s += &crate::tf!("  —  {} manquante(s)", "  —  {} missing", self.missing.len());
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
    /// validée à la main : l'avertissement (orange) est ignoré, la version passe en vert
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
    /// Nom court pour l'interface : work_v003, graded/A_V2…
    pub fn short(&self) -> String {
        let mut n = self.name.clone();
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
    pub path: PathBuf,
    pub versions: Vec<Version>,
    pub ignored: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Shot {
    pub name: String,
    pub path: PathBuf,
    pub departments: Vec<Department>,
    pub scanned: bool,
}

impl Shot {
    pub fn dept(&self, name: &str) -> Option<&Department> {
        self.departments.iter().find(|d| d.name == name)
    }
    pub fn dept_mut(&mut self, name: &str) -> Option<&mut Department> {
        self.departments.iter_mut().find(|d| d.name == name)
    }
    pub fn find_version(&self, key: &str) -> Option<&Version> {
        self.departments.iter().flat_map(|d| d.versions.iter()).find(|v| v.key() == key)
    }
    pub fn find_version_mut(&mut self, key: &str) -> Option<&mut Version> {
        self.departments.iter_mut().flat_map(|d| d.versions.iter_mut()).find(|v| v.key() == key)
    }
    /// Plate par défaut : labo/graded d'abord (puis standard, flat, proxies), la plus récente.
    /// Si une roto/paint porte le nom d'une plate (…_A_V2_roto_output_v001 -> …_A_V2), on prend celle-là.
    pub fn plate(&self, for_version: Option<&Version>) -> Option<&Version> {
        let d = self.dept(&pipeline::current().plate_dept())?;
        if d.versions.is_empty() {
            return None;
        }
        let rank = |v: &Version| (group_rank(&v.group), -v.number, -(v.mtime as i64));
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

/// Accepte la racine projet, un dossier intermédiaire (WORK) ou directement le dossier des shots.
pub fn shots_dir(root: &Path) -> PathBuf {
    pipeline::current().shots_dir(root)
}

struct Entry {
    name: String,
    path: PathBuf,
    is_dir: bool,
    size: u64,
    mtime: f64,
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

pub fn scan_shot_list(root: &Path) -> Vec<Shot> {
    let sd = shots_dir(root);
    subdirs(&sd)
        .into_iter()
        .filter(|e| !e.name.starts_with('.'))
        .map(|e| Shot { name: e.name, path: e.path, ..Default::default() })
        .collect()
}

pub fn scan_shot(shot: &mut Shot) {
    let pipe = pipeline::current();
    let images = pipe.depts_dir(&shot.path);
    let present: HashMap<String, Entry> = subdirs(&images).into_iter().map(|e| (e.name.to_lowercase(), e)).collect();
    shot.departments.clear();
    for def in pipe.departments.iter() {
        let Some(e) = present.get(&def.folder().to_lowercase()) else { continue };
        let dept = def.name.as_str();
        if def.layout == Layout::Free {
            shot.departments.push(scan_free(&shot.name, dept, &e.path));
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
                // sous-dossier de rangement (flat, graded…) : on y cherche les versions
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
                        if is_image_ext(&x) || is_movie_ext(&x) {
                            has_images = true;
                        }
                    }
                }
                if found == 0 && has_images {
                    // images posées directement dans flat/ : le dossier lui-même est la version
                    let mut v = Version::new(&shot.name, dept, &en.name, en.path.clone());
                    v.branch = en.name.clone();
                    v.number = 1;
                    v.loose = true;
                    v.mtime = en.mtime;
                    d.versions.push(v);
                } else if found == 0 {
                    d.ignored.push(en.name.clone());
                }
            } else if def.loose_movies && is_movie_ext(&ext_of(&en.name)) {
                // ex. motion : QuickTime souvent posés en vrac, nommage libre
                let mut v = Version::new(&shot.name, dept, &en.name, en.path.clone());
                v.is_loose_movie = true;
                let mut s = Sequence::movie(e.path.clone(), en.path.clone());
                s.finalize();
                v.sequences = vec![Arc::new(s)];
                v.scanned = true;
                v.number = en.mtime as i64;
                d.versions.push(v);
            }
        }
        d.versions.sort_by(|a, b| {
            (group_rank(&a.group), a.group.to_lowercase(), !a.is_loose_movie, -a.number)
                .cmp(&(group_rank(&b.group), b.group.to_lowercase(), !b.is_loose_movie, -b.number))
                .then(b.mtime.partial_cmp(&a.mtime).unwrap_or(std::cmp::Ordering::Equal))
                .then(a.branch.cmp(&b.branch))
        });
        d.ignored.sort();
        shot.departments.push(d);
    }
    shot.scanned = true;
}

/// (sujet, n° de version) d'un nom libre : lexus_intro_0010_arbre1_morph_v003 -> ("arbre1_morph", 3).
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

/// Département en arborescence libre (ex. ia : sous-dossiers images/ et videos/, bg/, topaz_upscale/…).
fn scan_free(shot: &str, dept: &str, path: &Path) -> Department {
    let mut d = Department { name: dept.into(), path: path.to_path_buf(), ..Default::default() };
    fn walk(shot: &str, d: &mut Department, folder: &Path, group: &str, depth: usize) {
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
                    walk(shot, d, &en.path, &sub_group, depth + 1);
                } else {
                    d.ignored.push(sub_group);
                }
            } else {
                let x = ext_of(&en.name);
                if is_image_ext(&x) || is_movie_ext(&x) {
                    files.push(en);
                }
            }
        }
        // images numérotées (sketch.0001.png…) = une séquence ; le reste = un fichier par version
        let mut seqs: BTreeMap<(String, String), Vec<(i64, Entry)>> = BTreeMap::new();
        let mut singles = vec![];
        for en in files {
            let x = ext_of(&en.name);
            let m = if is_image_ext(&x) { seq_frame().captures(&en.name) } else { None };
            match m {
                Some(m)
                    if !m["prefix"].to_lowercase().ends_with("_v") && !m["prefix"].to_lowercase().ends_with("-v") =>
                {
                    let key = (m["prefix"].to_string(), m["ext"].to_string());
                    let fr: i64 = m["frame"].parse().unwrap_or(0);
                    seqs.entry(key).or_default().push((fr, en));
                }
                _ => singles.push(en),
            }
        }
        for ((prefix, ext), items) in seqs {
            if items.len() < 2 {
                singles.extend(items.into_iter().map(|(_, e)| e));
                continue;
            }
            let stem = prefix.trim_end_matches(['.', '_']).to_string();
            let (take, ver) = loose_parts(shot, &stem);
            let pad = seq_frame().captures(&items[0].1.name).map(|m| m["frame"].len()).unwrap_or(4);
            let mut seq = Sequence::images(folder.to_path_buf(), prefix.clone(), ext.clone(), pad);
            let mtime = items[0].1.mtime;
            for (fr, en) in items {
                seq.frames.insert(fr, en.path.clone());
                seq.sizes.insert(fr, en.size);
            }
            seq.finalize();
            let mut v = Version::new(
                shot,
                &d.name.clone(),
                &stem,
                folder.join(format!("{}{}{}", prefix, "#".repeat(pad), ext)),
            );
            v.branch = take;
            v.number = ver;
            v.group = group.into();
            v.loose = true;
            v.mtime = mtime;
            v.sequences = vec![Arc::new(seq)];
            v.scanned = true;
            d.versions.push(v);
        }
        for en in singles {
            let p = Path::new(&en.name);
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
            let (take, ver) = loose_parts(shot, &stem);
            let mut seq = if is_movie_ext(&ext_of(&en.name)) {
                Sequence::movie(folder.to_path_buf(), en.path.clone())
            } else {
                let mut s = Sequence::images(folder.to_path_buf(), stem.clone(), ext, 0);
                s.frames.insert(1, en.path.clone());
                s.sizes.insert(1, en.size);
                s
            };
            seq.finalize();
            let mut v = Version::new(shot, &d.name.clone(), &en.name, en.path.clone());
            v.branch = take;
            v.number = ver;
            v.group = group.into();
            v.loose = true;
            v.mtime = en.mtime;
            v.sequences = vec![Arc::new(seq)];
            v.scanned = true;
            d.versions.push(v);
        }
    }
    walk(shot, &mut d, path, "", 0);
    d.versions.sort_by(|a, b| {
        (a.group.to_lowercase(), a.branch.to_lowercase(), -a.number)
            .cmp(&(b.group.to_lowercase(), b.branch.to_lowercase(), -b.number))
            .then(b.mtime.partial_cmp(&a.mtime).unwrap_or(std::cmp::Ordering::Equal))
    });
    d.ignored.sort();
    d
}

/// Résultat du scan d'une version (fait en tâche de fond).
pub struct VersionScan {
    pub sequences: Vec<Arc<Sequence>>,
    pub error: String,
}

/// Liste les fichiers d'une version (jusqu'à `max_depth` sous-niveaux, ex. …/v003/jpg/) et regroupe en séquences.
pub fn scan_version_path(path: &Path, max_depth: usize) -> VersionScan {
    let mut groups: BTreeMap<(PathBuf, String, String, usize), Sequence> = BTreeMap::new();
    let mut movies = vec![];
    let mut error = String::new();
    fn walk(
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
                    walk(&en.path, depth + 1, max_depth, groups, movies, error);
                }
                continue;
            }
            let x = ext_of(&en.name);
            if is_movie_ext(&x) {
                movies.push(Sequence::movie(path.to_path_buf(), en.path.clone()));
                continue;
            }
            if !is_image_ext(&x) {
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
        }
    }
    walk(path, 0, max_depth, &mut groups, &mut movies, &mut error);
    let mut seqs: Vec<Sequence> = groups.into_values().filter(|s| !s.frames.is_empty()).collect();
    let pipe = pipeline::current();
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
        out.push(if i == j { f[i].to_string() } else { format!("{}-{}", f[i], f[j]) });
        i = j + 1;
    }
    out.join(", ")
}

/// Filtre des shots. Un nombre (« 20 ») vise le numéro du shot : 0020, 0120… (fin du numéro, zéros ignorés),
/// pas 0200. Un texte cherche dans le nom. Plusieurs termes séparés par espace/virgule = OU.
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loose() {
        let r = loose_regex("lexus_intro_0030");
        let m = r.captures("lexus_intro_0030_A_V2").unwrap();
        assert_eq!(m.name("take").unwrap().as_str(), "A");
        assert_eq!(m.name("ver").unwrap().as_str(), "2");
        let m = r.captures("lexus_intro_0030_A").unwrap();
        assert_eq!(m.name("take").unwrap().as_str(), "A");
        assert!(m.name("ver").is_none());
        let m = loose_regex("lexus_intro_0090").captures("lexus_intro_0090_A_V2_roto_output_v003").unwrap();
        assert_eq!(m.name("ver").unwrap().as_str(), "003");
        assert_eq!(loose_parts("lexus_intro_0010", "lexus_intro_0010_arbre1_morph_v003"), ("arbre1_morph".into(), 3));
        assert!(shot_matches("lexus_intro_0120", "20"));
        assert!(!shot_matches("lexus_intro_0200", "20"));
        assert_eq!(ranges(&[1, 2, 3, 7, 9, 10]), "1-3, 7, 9-10");
    }
}
