//! Annotations par frame (cercles, rectangles, flèches, traits libres, textes) + note par version.
//! Stockées en JSON dans le dossier utilisateur (jamais sur le serveur) : %APPDATA%/CheckMate/annotations/
//! Même format que CheckMate 0.1 : les annotations existantes sont reprises.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Shape {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub pts: Vec<[f32; 2]>,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default = "default_width")]
    pub width: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
}
fn default_color() -> String {
    "#ff3b30".into()
}
fn default_width() -> f32 {
    3.0
}

/// Couleur « #rrggbb » en [r, g, b] (rouge par défaut si illisible).
pub fn parse_color(s: &str) -> [u8; 3] {
    let h = s.trim_start_matches('#');
    if h.len() >= 6 {
        if let (Ok(r), Ok(g), Ok(b)) =
            (u8::from_str_radix(&h[0..2], 16), u8::from_str_radix(&h[2..4], 16), u8::from_str_radix(&h[4..6], 16))
        {
            return [r, g, b];
        }
    }
    [255, 59, 48]
}
pub fn color_hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

#[derive(Serialize, Deserialize, Default)]
struct FileData {
    #[serde(default)]
    path: String,
    #[serde(default)]
    saved: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    frames: BTreeMap<String, Vec<Shape>>,
}

pub struct VersionNotes {
    pub path: String,
    pub file: PathBuf,
    pub frames: BTreeMap<i64, Vec<Shape>>,
    pub note: String,
    /// "", "ok", "retake", "wait"
    pub status: String,
}

impl VersionNotes {
    fn load(path: &str, file: PathBuf) -> Self {
        let mut n = VersionNotes {
            path: path.into(),
            file,
            frames: BTreeMap::new(),
            note: String::new(),
            status: String::new(),
        };
        if let Ok(s) = std::fs::read_to_string(&n.file) {
            if let Ok(d) = serde_json::from_str::<FileData>(&s) {
                n.frames = d
                    .frames
                    .into_iter()
                    .filter_map(|(k, v)| k.parse().ok().filter(|_| !v.is_empty()).map(|f| (f, v)))
                    .collect();
                n.note = d.note;
                n.status = d.status;
            }
        }
        n
    }
    pub fn shapes(&self, frame: i64) -> &[Shape] {
        self.frames.get(&frame).map(|v| v.as_slice()).unwrap_or(&[])
    }
    pub fn add(&mut self, frame: i64, s: Shape) {
        self.frames.entry(frame).or_default().push(s);
        self.save();
    }
    pub fn undo(&mut self, frame: i64) {
        if let Some(v) = self.frames.get_mut(&frame) {
            v.pop();
            if v.is_empty() {
                self.frames.remove(&frame);
            }
            self.save();
        }
    }
    pub fn clear(&mut self, frame: i64) {
        if self.frames.remove(&frame).is_some() {
            self.save();
        }
    }
    pub fn save(&self) {
        let d = FileData {
            path: self.path.clone(),
            saved: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            note: self.note.clone(),
            status: self.status.clone(),
            frames: self.frames.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
        };
        if let Some(dir) = self.file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = self.file.with_extension("json.tmp");
        if let Ok(s) = serde_json::to_string_pretty(&d) {
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file);
            }
        }
    }
}

/// Dossier des données de l'utilisateur : %APPDATA%/CheckMate (Windows), ~/.local/share/CheckMate sinon.
pub fn data_dir() -> PathBuf {
    if let Ok(a) = std::env::var("APPDATA") {
        return PathBuf::from(a).join("CheckMate");
    }
    if let Ok(h) = std::env::var("HOME") {
        return PathBuf::from(h).join(".local").join("share").join("CheckMate");
    }
    PathBuf::from(".checkmate")
}

/// Clé identique à CheckMate 0.1 (os.path.normcase(os.path.abspath(path))).
fn norm_case(path: &str) -> String {
    if cfg!(windows) {
        let mut s = path.replace('/', "\\");
        while s.ends_with('\\') && s.len() > 3 {
            s.pop();
        }
        s.to_lowercase()
    } else {
        path.trim_end_matches('/').to_string()
    }
}

pub struct AnnotationStore {
    base: PathBuf,
    cache: HashMap<String, VersionNotes>,
}

impl AnnotationStore {
    pub fn new() -> Self {
        AnnotationStore { base: data_dir().join("annotations"), cache: HashMap::new() }
    }
    pub fn key(path: &Path) -> String {
        norm_case(&path.to_string_lossy())
    }
    pub fn notes(&mut self, path: &Path) -> &mut VersionNotes {
        let key = Self::key(path);
        let base = self.base.clone();
        self.cache.entry(key.clone()).or_insert_with(|| {
            let h = sha1_smol::Sha1::from(key.as_bytes()).digest().to_string();
            let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            VersionNotes::load(&path.to_string_lossy(), base.join(format!("{}_{}.json", name, &h[..16])))
        })
    }
    pub fn peek(&mut self, path: &Path) -> (String, usize, bool) {
        let n = self.notes(path);
        (n.status.clone(), n.frames.len(), !n.note.is_empty())
    }
}
