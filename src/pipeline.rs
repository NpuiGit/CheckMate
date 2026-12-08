//! Profil de pipeline : tout ce qui décrit l'arborescence d'un projet et la façon de lire les versions.
//!
//! Le profil par défaut (« CheckMate ») suit cette organisation :
//!   <racine>/WORK/shots/<shot>/images/<département>/<shot>-<département>-<branche>_v###
//!
//! Les profils sont des fichiers JSON (%APPDATA%\CheckMate\pipelines\*.json), qu'on peut exporter / importer.
//! Un fichier `checkmate_pipeline.json` posé à la racine d'un projet s'applique à ce projet en priorité.

use parking_lot::RwLock;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

pub const BUILTIN_NAME: &str = "CheckMate";
/// Anciens noms du profil par défaut : un profil enregistré sous l'un d'eux est repris sous `BUILTIN_NAME`.
const LEGACY_BUILTIN_NAMES: [&str; 1] = ["MTC"];

/// Nom de profil à jour : un ancien nom du profil par défaut (ex. dans les réglages) devient `BUILTIN_NAME`.
pub fn current_profile_name(name: &str) -> &str {
    if LEGACY_BUILTIN_NAMES.contains(&name) {
        BUILTIN_NAME
    } else {
        name
    }
}
pub const PROJECT_FILE: &str = "checkmate_pipeline.json";

/// Organisation des versions dans le dossier d'un département.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// un dossier par version, nommé selon la nomenclature
    Standard,
    /// comme Standard, plus des sous-dossiers de rangement (flat/, graded/…) et des noms libres
    Grouped,
    /// arborescence libre : dossiers et fichiers versionnés (…_v003), séquences, vidéos
    Free,
}

/// Rôle d'un département dans les comparaisons automatiques.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    #[default]
    None,
    /// plates (source de la plate par défaut en B)
    Plate,
    /// mattes : plate en B en superposition, entrée Raw
    Roto,
    /// retouche : plate en B en split
    Paint,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DeptDef {
    /// nom affiché (et identifiant dans les notes / sessions)
    pub name: String,
    /// nom du dossier sur le disque (majuscules / minuscules indifférentes)
    #[serde(default)]
    pub folder: String,
    /// nom du département dans les noms de version ({dept}) ; vide = nom du dossier
    #[serde(default)]
    pub code: String,
    pub layout: Layout,
    /// QuickTime posés en vrac dans le dossier (nommage libre) acceptés comme versions
    #[serde(default)]
    pub loose_movies: bool,
    #[serde(default)]
    pub role: Role,
    /// Entrée couleur par défaut quand les métadonnées ne disent rien (vide = automatique)
    #[serde(default)]
    pub input: String,
    /// nomenclature propre à ce département (vide = nomenclature générale)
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
    /// chemin d'un département depuis la racine du projet, avec {shot} et {dept}
    pub tree: String,
    /// nomenclature des dossiers de version : {shot} {dept} {branch} {ver}
    pub version_name: String,
    /// profondeur de sous-dossiers lue dans une version (ex. v003/jpg/ = 1)
    pub version_depth: usize,
    pub departments: Vec<DeptDef>,
    /// ordre de préférence des sous-dossiers de plate ("" = images posées à la racine du département)
    pub plate_groups: Vec<String>,
    pub image_ext: Vec<String>,
    pub movie_ext: Vec<String>,
    /// format préféré quand une version contient plusieurs séquences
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
                // montage : arborescence libre, tous les sous-dossiers sont lus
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
            image_ext: ["exr", "jpg", "jpeg", "png", "tif", "tiff", "hdr"].map(String::from).to_vec(),
            movie_ext: ["mov", "mp4", "m4v", "avi", "mkv", "mxf"].map(String::from).to_vec(),
            format_order: ["exr", "hdr", "jpg", "png", "tif"].map(String::from).to_vec(),
        }
    }
}

/// Nomenclature compilée pour un shot et un département.
pub struct VersionRx {
    rx: Regex,
    /// séparateur attendu avant « v » (un autre séparateur est accepté mais signalé)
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
    /// département des plates (premier département de rôle « plate »)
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

    /// Dossier des shots. La racine peut être le projet, un dossier intermédiaire (WORK) ou le dossier des shots lui-même.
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

    /// Dossier qui contient les départements d'un shot.
    pub fn depts_dir(&self, shot_path: &Path) -> PathBuf {
        let (_, mid) = self.tree_parts();
        let mut c = shot_path.to_path_buf();
        for p in mid {
            c.push(p);
        }
        c
    }

    /// Nomenclature des versions d'un département pour un shot.
    pub fn version_rx(&self, shot: &str, dept: &DeptDef) -> VersionRx {
        let pat = if dept.pattern.trim().is_empty() { self.version_name.as_str() } else { dept.pattern.as_str() };
        compile_pattern(pat, shot, dept.code())
    }
}

/// {shot} {dept} {branch} {ver} -> expression régulière. Le séparateur juste avant « v{ver} » accepte _ ou - (signalé s'il diffère).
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
            // « _v{ver} » ou « -v{ver} » : séparateur souple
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

// ------------------------------------------------------------------ profil actif

fn slot() -> &'static RwLock<Arc<Pipeline>> {
    static P: OnceLock<RwLock<Arc<Pipeline>>> = OnceLock::new();
    P.get_or_init(|| RwLock::new(Arc::new(Pipeline::default())))
}

/// Profil en cours d'utilisation (lu par le scan, y compris dans les fils de fond).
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

/// Profil par défaut, avec les modifications de l'utilisateur s'il en a enregistré.
/// Un département ajouté au profil par défaut après coup (ex. « edit_cut ») est ajouté une seule fois au profil
/// par défaut déjà enregistré ; un fichier témoin évite de le remettre si l'utilisateur l'a supprimé ensuite.
pub fn builtin_profile() -> Pipeline {
    migrate_legacy_builtin(&profiles_dir());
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

/// Reprise d'un profil par défaut enregistré sous un ancien nom (ex. `MTC.json`) : il est réécrit sous
/// `BUILTIN_NAME`, avec les modifications de l'utilisateur, et l'ancien fichier est supprimé.
/// Rien ne change si un profil existe déjà sous le nouveau nom.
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

/// Départements apparus dans le profil par défaut après sa première version.
pub const ADDED_DEPTS: [&str; 1] = ["edit_cut"];
/// Extensions d'image apparues dans le profil par défaut après sa première version.
const ADDED_EXT: [&str; 1] = ["hdr"];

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

/// Profils enregistrés (le profil par défaut d'abord).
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

/// Profil posé à la racine du projet (prioritaire), s'il existe.
pub fn project_profile(root: &Path) -> Option<(PathBuf, Result<Pipeline, String>)> {
    if root.as_os_str().is_empty() {
        return None;
    }
    let mut dir = Some(root);
    // la racine choisie peut être WORK ou WORK/shots : on remonte de deux niveaux au plus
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
        // déjà repris : un nouveau MTC.json (ex. import) ne remplace pas le profil en place
        write_file(&old, &dir.join("MTC.json")).unwrap();
        migrate_legacy_builtin(&dir);
        assert!(dir.join("MTC.json").exists());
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
