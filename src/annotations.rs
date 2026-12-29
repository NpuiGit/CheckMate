//! Review notes: each note has a text and drawings (circles, rectangles, arrows, freehand strokes, texts) over
//! one frame or a range of frames, plus a general note per version.
//! Stored as JSON in the user folder (never on the server): %APPDATA%/CheckMate/annotations/
//! Files of CheckMate 0.1 to 0.6 (per-frame format) are migrated when read, the old file kept as `.v1.json.bak`.

use crate::userfile::{self, Disk};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
    /// side by side: half the shape was drawn on (0 A, 1 B). Shapes of the B half are shown only there,
    /// in side by side; the other modes show the A ones (0, the default, also for older files).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub side: u8,
}
fn is_zero(v: &u8) -> bool {
    *v == 0
}
fn default_color() -> String {
    "#ff3b30".into()
}
fn default_width() -> f32 {
    3.0
}

/// "#rrggbb" color as [r, g, b] (red by default if unreadable).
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

/// One review note (a comment, as in Frame.io): a text and drawings over the frames `frame_in..=frame_out`
/// (equal for a single-frame note). Id, author and dates are there so that notes from several people can be
/// merged one day; `replies` is reserved for that and stays empty for now.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Note {
    pub id: String,
    #[serde(rename = "in")]
    pub frame_in: i64,
    #[serde(rename = "out")]
    pub frame_out: i64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub shapes: Vec<Shape>,
    /// reference images (names in `attachments::dir()`)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub created: String,
    #[serde(default)]
    pub modified: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<serde_json::Value>,
    /// note of an edit (Assemble): images its first and last frames stand on, which it follows
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<[Option<crate::edit::Anchor>; 2]>,
}

impl Note {
    /// New single-frame note, by the current user, dated now.
    pub fn new(frame: i64) -> Self {
        let now = now_stamp();
        Note {
            id: new_id(),
            frame_in: frame,
            frame_out: frame,
            text: String::new(),
            shapes: vec![],
            images: vec![],
            author: user_name(),
            created: now.clone(),
            modified: now,
            replies: vec![],
            on: None,
        }
    }
    pub fn covers(&self, frame: i64) -> bool {
        self.frame_in <= frame && frame <= self.frame_out
    }
    fn is_empty(&self) -> bool {
        self.shapes.is_empty() && self.text.trim().is_empty() && self.images.is_empty()
    }
    /// One line: "1029 : text" (or "1029–1036 : …"), the drawn texts or the shape count when it has no text.
    pub fn summary(&self) -> String {
        let range = if self.frame_out > self.frame_in {
            format!("{}–{}", self.frame_in, self.frame_out)
        } else {
            self.frame_in.to_string()
        };
        format!("{range} : {}", self.body())
    }
    /// Its text on one line, otherwise the drawn texts or the shape count.
    pub fn body(&self) -> String {
        if !self.text.trim().is_empty() {
            self.text.trim().replace('\n', " ")
        } else {
            let texts: Vec<String> =
                self.shapes.iter().filter(|s| s.kind == "text").filter_map(|s| s.text.clone()).collect();
            if texts.is_empty() {
                crate::tf!("{} forme(s)", "{} shape(s)", self.shapes.len())
            } else {
                texts.join("; ")
            }
        }
    }
    fn touch(&mut self) {
        self.modified = now_stamp();
    }
}

/// Current file format. 1 (CheckMate up to 0.6): `frames` {frame: [shapes]} and a `status`, no `version`.
const FORMAT: u32 = 2;

#[derive(Serialize, Deserialize, Default)]
struct FileData {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    path: String,
    #[serde(default)]
    saved: String,
    #[serde(default)]
    note: String,
    #[serde(default)]
    notes: Vec<Note>,
    /// shot changes found by scene detection (first frame of each shot), movies only
    #[serde(default, skip_serializing_if = "Option::is_none")]
    cuts: Option<Vec<i64>>,
    /// format 1 only: read for the migration, never written
    #[serde(default, skip_serializing)]
    frames: BTreeMap<String, Vec<Shape>>,
}

impl FileData {
    /// Format 1 → 2: each annotated frame becomes a single-frame note dated from the file (author unknown).
    /// The old `status` is dropped.
    fn migrate(&mut self) -> bool {
        if self.version >= FORMAT || self.frames.is_empty() {
            return false;
        }
        let frames = std::mem::take(&mut self.frames);
        for (k, shapes) in frames {
            let Ok(f) = k.parse::<i64>() else { continue };
            if shapes.is_empty() {
                continue;
            }
            // same id each time the old file is read: two windows that migrate it don't end up with every note twice
            let id = sha1_smol::Sha1::from(format!("{}-{}-{k}", self.path, self.saved)).digest().to_string();
            self.notes.push(Note {
                id: id[..16].to_string(),
                frame_in: f,
                frame_out: f,
                text: String::new(),
                shapes,
                images: vec![],
                author: String::new(),
                created: self.saved.clone(),
                modified: self.saved.clone(),
                replies: vec![],
                on: None,
            });
        }
        true
    }
}

pub struct VersionNotes {
    pub path: String,
    pub file: PathBuf,
    /// sorted by first frame, then by creation
    pub notes: Vec<Note>,
    /// general note on the version
    pub note: String,
    /// shot changes (scene detection markers): first frame of each shot, sorted;
    /// None until the movie is analysed (Some(empty): analysed, no cut found)
    pub cuts: Option<Vec<i64>>,
    /// content of the file as last read or written here; different when another window saved since
    disk: String,
    /// the last save failed
    unsaved: bool,
    /// messages for the user (damaged file, notes that can't be saved), see [`AnnotationStore::take_problems`]
    problems: Problems,
}

type Problems = Arc<Mutex<Vec<String>>>;

impl VersionNotes {
    fn new(path: &str, file: PathBuf) -> Self {
        VersionNotes {
            path: path.into(),
            file,
            notes: vec![],
            note: String::new(),
            cuts: None,
            disk: String::new(),
            unsaved: false,
            problems: Problems::default(),
        }
    }
    #[cfg(test)]
    fn load(path: &str, file: PathBuf) -> Self {
        Self::load_with(path, file, Problems::default())
    }
    fn load_with(path: &str, file: PathBuf, problems: Problems) -> Self {
        let mut n = VersionNotes { problems, ..Self::new(path, file) };
        let e = match userfile::read(&n.file) {
            Disk::Missing => return n,
            Disk::Unreadable(e) => e.to_string(),
            Disk::Text(s) => match serde_json::from_str::<FileData>(&s) {
                Ok(mut d) => {
                    if d.migrate() {
                        // keep the format-1 file next to the new one, once (older CheckMate can't read format 2)
                        let bak = n.file.with_extension("v1.json.bak");
                        if !bak.exists() {
                            let _ = std::fs::write(&bak, &s);
                        }
                    }
                    n.take(d);
                    n.disk = s;
                    return n;
                }
                Err(e) => e.to_string(),
            },
        };
        log::warn!("notes: {} unreadable: {e}", n.file.display());
        n.problems.lock().push(crate::tf!(
            "Les notes de cette version n'ont pas pu être lues :\n{}\n{e}\n\nLe fichier n'est pas modifié. S'il est abîmé, il sera gardé à côté du nouveau à la prochaine note.",
            "The notes of this version could not be read:\n{}\n{e}\n\nThe file is left untouched. If it is damaged, it will be kept next to the new one at the next note.",
            n.file.display()
        ));
        n
    }
    /// Notes, general note and cuts of a file.
    fn take(&mut self, d: FileData) {
        self.notes = d.notes.into_iter().filter(|x| !x.is_empty()).collect();
        self.note = d.note;
        self.cuts = d.cuts.map(|mut c| {
            c.sort_unstable();
            c.dedup();
            c
        });
        self.sort();
    }
    pub fn sort(&mut self) {
        self.notes.sort_by(|a, b| (a.frame_in, &a.created).cmp(&(b.frame_in, &b.created)));
    }
    /// Shapes of every note shown on `frame`.
    pub fn shapes(&self, frame: i64) -> Vec<Shape> {
        self.notes.iter().filter(|n| n.covers(frame)).flat_map(|n| n.shapes.iter().cloned()).collect()
    }
    /// First frame of each note, without duplicates, in order.
    pub fn note_starts(&self) -> Vec<i64> {
        let s: BTreeSet<i64> = self.notes.iter().map(|n| n.frame_in).collect();
        s.into_iter().collect()
    }
    /// At least one note has drawings (something to burn into an export).
    pub fn has_shapes(&self) -> bool {
        self.notes.iter().any(|n| !n.shapes.is_empty())
    }
    /// Shapes per frame, ranges expanded (burnt into exported movies).
    pub fn shapes_by_frame(&self) -> HashMap<i64, Vec<Shape>> {
        let mut m: HashMap<i64, Vec<Shape>> = HashMap::new();
        for n in self.notes.iter().filter(|n| !n.shapes.is_empty()) {
            for f in n.frame_in..=n.frame_out {
                m.entry(f).or_default().extend(n.shapes.iter().cloned());
            }
        }
        m
    }
    /// Index of the note that receives drawings made on `frame`: the latest one covering it.
    fn target(&self, frame: i64) -> Option<usize> {
        self.notes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.covers(frame))
            .max_by(|(_, a), (_, b)| a.created.cmp(&b.created))
            .map(|(i, _)| i)
    }
    /// Adds a shape to the note shown on `frame` (a new single-frame note if there is none).
    /// Returns the note's id and whether it was created.
    pub fn add(&mut self, frame: i64, s: Shape) -> (String, bool) {
        let r = match self.target(frame) {
            Some(i) => {
                self.notes[i].shapes.push(s);
                self.notes[i].touch();
                (self.notes[i].id.clone(), false)
            }
            None => {
                let mut n = Note::new(frame);
                n.shapes.push(s);
                let id = n.id.clone();
                self.notes.push(n);
                self.sort();
                (id, true)
            }
        };
        self.save();
        r
    }
    /// New note without drawing on `frame` (saved once it has a text). Returns its id.
    pub fn add_empty(&mut self, frame: i64) -> String {
        let n = Note::new(frame);
        let id = n.id.clone();
        self.notes.push(n);
        self.sort();
        id
    }
    /// Changes a note's text in memory (the caller saves when typing pauses).
    pub fn set_text(&mut self, id: &str, text: &str) {
        if let Some(n) = self.notes.iter_mut().find(|n| n.id == id) {
            if n.text != text {
                n.text = text.to_string();
                n.touch();
            }
        }
    }
    /// Changes a note's frames in memory (`save` once the drag ends).
    pub fn set_range(&mut self, id: &str, frame_in: i64, frame_out: i64) {
        if let Some(n) = self.notes.iter_mut().find(|n| n.id == id) {
            if (n.frame_in, n.frame_out) != (frame_in, frame_out) {
                n.frame_in = frame_in.min(frame_out);
                n.frame_out = frame_out.max(frame_in);
                n.touch();
            }
        }
        self.sort();
    }
    /// Attaches a reference image to a note (once).
    pub fn add_image(&mut self, id: &str, name: &str) {
        if let Some(n) = self.notes.iter_mut().find(|n| n.id == id) {
            if !n.images.iter().any(|x| x == name) {
                n.images.push(name.to_string());
                n.touch();
                self.save();
            }
        }
    }
    /// Removes a reference image from a note (the file stays: another note may use it).
    pub fn remove_image(&mut self, id: &str, name: &str) {
        if let Some(n) = self.notes.iter_mut().find(|n| n.id == id) {
            n.images.retain(|x| x != name);
            n.touch();
            self.save();
        }
    }
    /// Deletes a note.
    pub fn remove(&mut self, id: &str) {
        let before = self.notes.len();
        self.notes.retain(|n| n.id != id);
        if self.notes.len() != before {
            self.save();
        }
    }
    /// Eraser: removes every shape shown on `frame` (on half `side`) that passes within `r` of `p`
    /// (image pixels). A note left without shapes, text nor images goes away. Returns the touched notes
    /// as they were before, for [`Self::restore`].
    pub fn erase_at(&mut self, frame: i64, side: u8, p: [f32; 2], r: f32) -> Vec<Note> {
        let mut before = vec![];
        for n in self.notes.iter_mut().filter(|n| n.covers(frame)) {
            if n.shapes.iter().any(|s| s.side == side && shape_hit(s, p, r)) {
                before.push(n.clone());
                n.shapes.retain(|s| !(s.side == side && shape_hit(s, p, r)));
                n.touch();
            }
        }
        if !before.is_empty() {
            self.notes.retain(|n| !n.is_empty());
            self.save();
        }
        before
    }
    /// Puts notes back as they were (undo of the eraser): replaced by id, or added again if deleted.
    pub fn restore(&mut self, notes: Vec<Note>) {
        if notes.is_empty() {
            return;
        }
        for n in notes {
            match self.notes.iter_mut().find(|x| x.id == n.id) {
                Some(x) => *x = n,
                None => self.notes.push(n),
            }
        }
        self.sort();
        self.save();
    }
    /// Removes the last shape of the note shown on `frame`; a note left without shapes nor text goes away.
    pub fn undo(&mut self, frame: i64) {
        let Some(i) = self.target(frame) else { return };
        if self.notes[i].shapes.pop().is_none() {
            return;
        }
        self.notes[i].touch();
        if self.notes[i].is_empty() {
            self.notes.remove(i);
        }
        self.save();
    }
    /// Deletes the notes shown on `frame`.
    pub fn clear(&mut self, frame: i64) {
        let before = self.notes.len();
        self.notes.retain(|n| !n.covers(frame));
        if self.notes.len() != before {
            self.save();
        }
    }
    /// Deletes every note (the general note stays).
    pub fn clear_all(&mut self) {
        if !self.notes.is_empty() {
            self.notes.clear();
            self.save();
        }
    }
    /// Writes the notes. Those another window saved since are kept, and shown here from now on.
    pub fn save(&mut self) {
        let d = FileData {
            version: FORMAT,
            path: self.path.clone(),
            saved: now_stamp(),
            note: self.note.clone(),
            notes: self.notes.iter().filter(|n| !n.is_empty()).cloned().collect(),
            cuts: self.cuts.clone(),
            frames: BTreeMap::new(),
        };
        let Ok(mut text) = serde_json::to_string_pretty(&d) else { return };
        let _lock = userfile::lock(&self.file);
        let mut merged = None;
        let done = match userfile::read(&self.file) {
            Disk::Text(t) if t != self.disk => match serde_json::from_str::<FileData>(&t) {
                Ok(theirs) => {
                    if let Some((s, d)) = merge(&self.disk, &text, theirs) {
                        (text, merged) = (s, Some(d));
                    }
                    Ok(())
                }
                Err(_) => userfile::set_aside(&self.file).map(|_| ()),
            },
            Disk::Unreadable(e) => Err(e),
            _ => Ok(()),
        };
        if let Err(e) = done.and_then(|_| userfile::write(&self.file, &text)) {
            log::warn!("notes: {} not written: {e}", self.file.display());
            self.unsaved = true;
            let msg = crate::tf!(
                "Les notes n'ont pas pu être enregistrées :\n{}\n{e}\n\nElles restent affichées. CheckMate réessaiera à la prochaine note et à la fermeture.",
                "The notes could not be saved:\n{}\n{e}\n\nThey stay on screen. CheckMate will try again at the next note and on exit.",
                self.file.display()
            );
            let mut l = self.problems.lock();
            if !l.contains(&msg) {
                l.push(msg);
            }
            return;
        }
        (self.disk, self.unsaved) = (text, false);
        if let Some(d) = merged {
            // notes started here and still empty: not in the file
            let started: Vec<Note> = self.notes.iter().filter(|n| n.is_empty()).cloned().collect();
            self.take(d);
            self.notes.extend(started);
            self.sort();
        }
    }
}

/// `theirs` (the file now) with the changes from `base` (its text as last read here) to `mine`: text and content.
fn merge(base: &str, mine: &str, mut theirs: FileData) -> Option<(String, FileData)> {
    // both sides in the current format
    let mut base = serde_json::from_str::<FileData>(base).unwrap_or_default();
    base.migrate();
    theirs.migrate();
    let v = |d: &FileData| serde_json::from_str(&serde_json::to_string(d).ok()?).ok();
    let out: serde_json::Value = userfile::merge(&v(&base)?, &serde_json::from_str(mine).ok()?, &v(&theirs)?);
    let text = serde_json::to_string_pretty(&out).ok()?;
    let d = serde_json::from_str(&text).ok()?;
    Some((text, d))
}

fn now_stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Session user name (USERNAME on Windows, USER elsewhere).
fn user_name() -> String {
    std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default()
}

/// Unique enough note id: time in ns + a process counter + the user, hashed (no new dependency).
fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let seed = format!("{t}-{}-{}-{}", N.fetch_add(1, Ordering::Relaxed), std::process::id(), user_name());
    sha1_smol::Sha1::from(seed.as_bytes()).digest().to_string()[..16].to_string()
}

/// User data folder: %APPDATA%/CheckMate (Windows), ~/.local/share/CheckMate otherwise.
pub fn data_dir() -> PathBuf {
    if let Ok(a) = std::env::var("APPDATA") {
        return PathBuf::from(a).join("CheckMate");
    }
    if let Ok(h) = std::env::var("HOME") {
        return PathBuf::from(h).join(".local").join("share").join("CheckMate");
    }
    PathBuf::from(".checkmate")
}

/// Same key as CheckMate 0.1 (os.path.normcase(os.path.abspath(path))).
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
    problems: Problems,
}

impl AnnotationStore {
    pub fn new() -> Self {
        Self::at(data_dir().join("annotations"))
    }
    pub fn at(base: PathBuf) -> Self {
        AnnotationStore { base, cache: HashMap::new(), problems: Problems::default() }
    }
    /// Tries again to write the notes whose last save failed.
    pub fn save_failed(&mut self) {
        self.cache.values_mut().filter(|n| n.unsaved).for_each(VersionNotes::save);
    }
    /// Messages to show since the last call: damaged files, notes that couldn't be saved.
    pub fn take_problems(&self) -> Vec<String> {
        std::mem::take(&mut self.problems.lock())
    }
    pub fn key(path: &Path) -> String {
        norm_case(&path.to_string_lossy())
    }
    pub fn notes(&mut self, path: &Path) -> &mut VersionNotes {
        let key = Self::key(path);
        let (base, problems) = (&self.base, &self.problems);
        self.cache.entry(key.clone()).or_insert_with(|| {
            let h = sha1_smol::Sha1::from(key.as_bytes()).digest().to_string();
            let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let file = base.join(format!("{}_{}.json", name, &h[..16]));
            VersionNotes::load_with(&path.to_string_lossy(), file, problems.clone())
        })
    }
    /// (number of notes, has a general note)
    pub fn peek(&mut self, path: &Path) -> (usize, bool) {
        let n = self.notes(path);
        (n.notes.len(), !n.note.is_empty())
    }
    /// Folder of the note files (`attachments\` inside holds the reference images).
    pub fn dir(&self) -> &Path {
        &self.base
    }
    /// What clearing the folder would delete: every note file (and its backups) and every reference image,
    /// except the notes of `keep` (the version being reviewed) and the images they use. Reads file sizes only.
    pub fn plan_clear(&mut self, keep: Option<&Path>) -> ClearPlan {
        let (keep_file, keep_images) = match keep {
            Some(p) => {
                let n = self.notes(p);
                let imgs: HashSet<String> = n.notes.iter().flat_map(|x| x.images.iter().cloned()).collect();
                (Some(n.file.clone()), imgs)
            }
            None => (None, HashSet::new()),
        };
        let mut plan = ClearPlan::default();
        for (f, len) in files_in(&self.base) {
            let name = f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            // the version's file, its format-1 backup and a temporary left by an interrupted save
            let kept = keep_file.as_ref().is_some_and(|k| {
                let stem = k.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                name.starts_with(&format!("{stem}."))
            });
            if kept {
                plan.kept += 1;
            } else if name.ends_with(".json") {
                plan.versions += 1;
                plan.bytes += len;
                plan.files.push(f);
            } else if name.ends_with(".json.bak") || name.ends_with(".json.tmp") {
                plan.bytes += len;
                plan.files.push(f);
            }
        }
        for (f, len) in files_in(&self.base.join("attachments")) {
            let name = f.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            if keep_images.contains(&name) {
                continue;
            }
            plan.images += 1;
            plan.bytes += len;
            plan.files.push(f);
        }
        plan.keep_file = keep_file;
        plan
    }
    /// Deletes the files of `plan` and forgets the notes held in memory for them. Returns the files that could
    /// not be deleted (open elsewhere, read-only…).
    pub fn clear(&mut self, plan: &ClearPlan) -> usize {
        let failed = plan.files.iter().filter(|f| std::fs::remove_file(f).is_err()).count();
        self.cache.retain(|_, v| plan.keep_file.as_ref() == Some(&v.file));
        failed
    }
}

/// Files to delete when clearing the annotations folder (see `AnnotationStore::plan_clear`).
#[derive(Default, Debug)]
pub struct ClearPlan {
    pub files: Vec<PathBuf>,
    /// note files (one per version)
    pub versions: usize,
    /// reference images
    pub images: usize,
    pub bytes: u64,
    /// files of the kept version (0 or 1, 2 with a backup)
    pub kept: usize,
    pub keep_file: Option<PathBuf>,
}

/// Files directly in `dir` (not in its subfolders), with their size.
fn files_in(dir: &Path) -> Vec<(PathBuf, u64)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    rd.flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            m.is_file().then(|| (e.path(), m.len()))
        })
        .collect()
}

/// Distance from `p` to the segment `a`–`b`.
fn seg_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let (x, y) = (a[0] + t * dx - p[0], a[1] + t * dy - p[1]);
    (x * x + y * y).sqrt()
}

/// Distance from `p` to a polyline (a single point counts).
fn poly_dist(p: [f32; 2], pts: &[[f32; 2]]) -> f32 {
    match pts {
        [] => f32::MAX,
        [a] => seg_dist(p, *a, *a),
        _ => pts.windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f32::MAX, f32::min),
    }
}

/// Whether the eraser (disc of radius `r` at `p`, image pixels) touches the drawn line of a shape.
pub fn shape_hit(s: &Shape, p: [f32; 2], r: f32) -> bool {
    let reach = r + s.width / 2.0;
    let pts = &s.pts;
    match s.kind.as_str() {
        "rect" if pts.len() >= 2 => {
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            poly_dist(p, &[a, [b[0], a[1]], b, [a[0], b[1]], a]) <= reach
        }
        "ellipse" if pts.len() >= 2 => {
            let (a, b) = (pts[0], pts[pts.len() - 1]);
            let (cx, cy, rx, ry) =
                ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (b[0] - a[0]).abs() / 2.0, (b[1] - a[1]).abs() / 2.0);
            let e: Vec<[f32; 2]> = (0..=96)
                .map(|i| {
                    let t = i as f32 / 96.0 * std::f32::consts::TAU;
                    [cx + rx * t.cos(), cy + ry * t.sin()]
                })
                .collect();
            poly_dist(p, &e) <= reach
        }
        "arrow" if pts.len() >= 2 => seg_dist(p, pts[0], pts[pts.len() - 1]) <= reach.max(r + 6.0),
        "text" if !pts.is_empty() => {
            // anchored bottom-left; width estimated from the character count
            let size = s.size.unwrap_or(22.0);
            let w = s.text.as_deref().unwrap_or("").chars().count() as f32 * size * 0.6;
            let [x, y] = pts[0];
            p[0] >= x - r && p[0] <= x + w + r && p[1] >= y - size - r && p[1] <= y + r
        }
        _ => poly_dist(p, pts) <= reach,
    }
}

/// Smooths a freehand stroke: a centripetal Catmull-Rom curve through its points (no overshoot, no loops),
/// sampled finely, then simplified (Ramer-Douglas-Peucker) so it keeps at most `MAX_STROKE_PTS` points.
/// `px` = one screen pixel in image units at the zoom the stroke was drawn at.
pub fn smooth_stroke(pts: &[[f32; 2]], px: f32) -> Vec<[f32; 2]> {
    let d = |a: [f32; 2], b: [f32; 2]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
    // drop points closer than half a pixel: repeated pointer events, mouse jitter
    let mut p: Vec<[f32; 2]> = Vec::with_capacity(pts.len());
    for &q in pts {
        if p.last().is_none_or(|&l| d(l, q) >= px * 0.5) {
            p.push(q);
        }
    }
    if let (Some(&last), Some(&kept)) = (pts.last(), p.last()) {
        if kept != last {
            p.push(last);
        }
    }
    if p.len() < 3 {
        return p;
    }
    let mut out = vec![p[0]];
    let n = p.len();
    for i in 0..n - 1 {
        let (p0, p1, p2, p3) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(n - 1)]);
        // centripetal parametrisation: knot spacing = sqrt(distance)
        let k = |a: [f32; 2], b: [f32; 2]| d(a, b).sqrt().max(1e-4);
        let (t1, t2, t3) = (k(p0, p1), k(p0, p1) + k(p1, p2), k(p0, p1) + k(p1, p2) + k(p2, p3));
        let steps = (d(p1, p2) / (px * 1.5)).ceil().clamp(1.0, 64.0) as usize;
        for s in 1..=steps {
            let t = t1 + (t2 - t1) * s as f32 / steps as f32;
            let lerp = |a: [f32; 2], b: [f32; 2], ta: f32, tb: f32| {
                let w = if tb - ta > 1e-6 { (t - ta) / (tb - ta) } else { 0.0 };
                [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w]
            };
            let a1 = lerp(p0, p1, 0.0, t1);
            let a2 = lerp(p1, p2, t1, t2);
            let a3 = lerp(p2, p3, t2, t3);
            let b1 = lerp(a1, a2, 0.0, t2);
            let b2 = lerp(a2, a3, t1, t3);
            out.push(lerp(b1, b2, t1, t2));
        }
    }
    // keep only what the curve needs: a quarter pixel of tolerance, more if the stroke is very long
    let mut tol = px * 0.25;
    let mut s = simplify(&out, tol);
    while s.len() > MAX_STROKE_PTS {
        tol *= 2.0;
        s = simplify(&out, tol);
    }
    s
}

/// Most points kept in a smoothed freehand stroke (annotation files stay small).
pub const MAX_STROKE_PTS: usize = 1500;

/// Ramer-Douglas-Peucker: drops the points closer than `tol` to the line through their neighbours.
fn simplify(p: &[[f32; 2]], tol: f32) -> Vec<[f32; 2]> {
    if p.len() < 3 {
        return p.to_vec();
    }
    let mut keep = vec![false; p.len()];
    keep[0] = true;
    keep[p.len() - 1] = true;
    let mut stack = vec![(0usize, p.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (ax, ay, bx, by) = (p[a][0], p[a][1], p[b][0], p[b][1]);
        let (dx, dy) = (bx - ax, by - ay);
        let len = (dx * dx + dy * dy).sqrt();
        let (mut far, mut idx) = (0.0f32, 0);
        for (i, q) in p.iter().enumerate().take(b).skip(a + 1) {
            let dist = if len < 1e-6 {
                ((q[0] - ax).powi(2) + (q[1] - ay).powi(2)).sqrt()
            } else {
                ((q[0] - ax) * dy - (q[1] - ay) * dx).abs() / len
            };
            if dist > far {
                far = dist;
                idx = i;
            }
        }
        if far > tol {
            keep[idx] = true;
            stack.push((a, idx));
            stack.push((idx, b));
        }
    }
    p.iter().zip(keep).filter(|(_, k)| *k).map(|(q, _)| *q).collect()
}

#[cfg(test)]
mod side_tests {
    use super::Shape;

    /// `side` is optional: older files load on the A half, and A shapes are saved as before.
    #[test]
    fn side_is_optional() {
        let s: Shape =
            serde_json::from_str(r##"{"type":"free","pts":[[1,2],[3,4]],"color":"#ff0000","width":3}"##).unwrap();
        assert_eq!(s.side, 0);
        assert!(!serde_json::to_string(&s).unwrap().contains("side"));
        let b = Shape { side: 1, ..s };
        let back: Shape = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(back.side, 1);
    }
}

#[cfg(test)]
mod notes_tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("checkmate_notes_{}_{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.join("v.json")
    }

    /// A per-frame file (CheckMate 0.1 to 0.6) becomes one single-frame note per annotated frame;
    /// the general note is kept, the status dropped, the old file kept as a backup.
    #[test]
    fn migrates_format_1() {
        let f = tmp("migrate");
        let old = r##"{"path":"X:/v","saved":"2026-12-01 10:00:00","note":"general","status":"retake",
            "frames":{"1029":[{"type":"free","pts":[[1,2],[3,4]]}],"1001":[{"type":"text","pts":[[0,0]],"text":"hi"}],"1050":[]}}"##;
        std::fs::write(&f, old).unwrap();
        let mut n = VersionNotes::load("X:/v", f.clone());
        assert_eq!(n.note, "general");
        assert_eq!(n.notes.len(), 2);
        assert_eq!((n.notes[0].frame_in, n.notes[0].frame_out), (1001, 1001));
        assert_eq!(n.notes[1].frame_in, 1029);
        assert_eq!(n.notes[1].created, "2026-12-01 10:00:00");
        assert_ne!(n.notes[0].id, n.notes[1].id);
        assert!(f.with_extension("v1.json.bak").exists());
        n.save();
        let saved = std::fs::read_to_string(&f).unwrap();
        assert!(saved.contains("\"version\": 2") && !saved.contains("status") && !saved.contains("\"frames\""));
        let again = VersionNotes::load("X:/v", f.clone());
        assert_eq!(again.notes, n.notes);
    }

    /// Clearing deletes every note file and image except the kept version's notes and the images they use;
    /// other files and subfolders are left alone, and the notes held in memory are forgotten.
    #[test]
    fn clear_keeps_the_open_version() {
        let base = tmp("clear").parent().unwrap().join("annotations");
        let att = base.join("attachments");
        std::fs::create_dir_all(&att).unwrap();
        let mut store = AnnotationStore::at(base.clone());
        let (a, b) = (Path::new("X:/a_v001"), Path::new("X:/b_v002"));
        for (p, img) in [(a, "aaaa.jpg"), (b, "bbbb.png")] {
            let n = store.notes(p);
            let (id, _) = n.add(1001, serde_json::from_str(r#"{"type":"free","pts":[[0,0]]}"#).unwrap());
            n.add_image(&id, img);
            std::fs::write(att.join(img), b"img").unwrap();
        }
        let a_file = store.notes(a).file.clone();
        let b_file = store.notes(b).file.clone();
        std::fs::write(b_file.with_extension("v1.json.bak"), "{}").unwrap();
        std::fs::write(base.join("readme.txt"), "x").unwrap();

        let plan = store.plan_clear(Some(a));
        assert_eq!((plan.versions, plan.images, plan.kept), (1, 1, 1));
        assert_eq!(plan.files.len(), 3);
        assert_eq!(store.clear(&plan), 0);
        assert!(a_file.exists() && att.join("aaaa.jpg").exists() && base.join("readme.txt").exists());
        assert!(!b_file.exists() && !att.join("bbbb.png").exists());
        assert!(!b_file.with_extension("v1.json.bak").exists());
        assert_eq!(store.peek(b), (0, false));
        assert_eq!(store.peek(a).0, 1);

        let all = store.plan_clear(None);
        assert_eq!((all.versions, all.images, all.kept), (1, 1, 0));
        store.clear(&all);
        assert!(!a_file.exists() && !att.join("aaaa.jpg").exists());
        assert_eq!(store.peek(a), (0, false));
    }

    /// Drawings go to the note shown on the frame; undo empties then removes it; a range shows its shapes on
    /// every frame it covers.
    #[test]
    fn add_undo_and_ranges() {
        let f = tmp("ranges");
        let mut n = VersionNotes::load("X:/v", f.clone());
        let s: Shape = serde_json::from_str(r#"{"type":"rect","pts":[[0,0],[1,1]]}"#).unwrap();
        n.add(10, s.clone());
        n.add(10, s.clone());
        assert_eq!(n.notes.len(), 1);
        assert_eq!(n.shapes(10).len(), 2);
        n.notes[0].frame_out = 12;
        assert_eq!(n.shapes(12).len(), 2);
        assert!(n.shapes(13).is_empty());
        assert_eq!(n.shapes_by_frame().len(), 3);
        n.add(11, s.clone());
        assert_eq!(n.notes.len(), 1, "frame 11 is inside the range: same note");
        n.undo(11);
        n.undo(11);
        n.undo(11);
        assert!(n.notes.is_empty());
        n.add(5, s);
        n.clear(5);
        assert!(n.notes.is_empty());
    }

    /// Range changes keep in <= out and the notes sorted by first frame.
    #[test]
    fn set_range() {
        let mut n = VersionNotes::load("X:/v", tmp("range"));
        let a = n.add_empty(20);
        let b = n.add_empty(30);
        n.set_range(&b, 35, 10);
        assert_eq!((n.notes[0].id.as_str(), n.notes[0].frame_in, n.notes[0].frame_out), (b.as_str(), 10, 35));
        assert_eq!(n.notes[1].id, a);
        assert_eq!(n.shapes(12).len(), 0);
    }

    /// Two windows on the same version: each keeps the notes of the other, and a deleted note stays deleted.
    #[test]
    fn two_windows_keep_each_other_s_notes() {
        let f = tmp("two");
        let shape: Shape = serde_json::from_str(r#"{"type":"free","pts":[[0.1,0.2]],"width":2.3}"#).unwrap();
        let mut a = VersionNotes::load("X:/v", f.clone());
        let (first, _) = a.add(10, shape.clone());
        a.add(20, shape.clone());
        let mut b = VersionNotes::load("X:/v", f.clone());
        let id = a.add_empty(30);
        a.set_text(&id, "window a");
        a.note = "general a".into();
        a.save();
        b.remove(&first);
        let (_, created) = b.add(40, shape.clone());
        assert!(created);
        assert_eq!(b.notes.iter().map(|n| n.frame_in).collect::<Vec<_>>(), [20, 30, 40]);
        let started = a.add_empty(50);
        a.add(20, shape);
        let on_disk = VersionNotes::load("X:/v", f);
        assert_eq!(on_disk.notes.iter().map(|n| n.frame_in).collect::<Vec<_>>(), [20, 30, 40]);
        assert_eq!((on_disk.note.as_str(), on_disk.shapes(20).len()), ("general a", 2));
        assert_eq!(a.notes.last().map(|n| n.id.clone()), Some(started), "a note just started stays on screen");
        assert_eq!(a.notes[..3], on_disk.notes[..]);
    }

    /// A damaged file is reported, then kept aside when notes are saved.
    #[test]
    fn damaged_file_is_kept_aside() {
        let base = tmp("damaged").parent().unwrap().to_path_buf();
        let mut store = AnnotationStore::at(base.clone());
        let v = Path::new("X:/v");
        let id = store.notes(v).add_empty(1);
        store.notes(v).set_text(&id, "precious");
        store.notes(v).save();
        let file = store.notes(v).file.clone();
        let half = std::fs::read_to_string(&file).unwrap()[..120].to_string();
        std::fs::write(&file, &half).unwrap();
        let mut store = AnnotationStore::at(base.clone());
        assert_eq!(store.peek(v), (0, false));
        assert_eq!(store.take_problems().len(), 1);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), half, "reading changes nothing");
        let id = store.notes(v).add_empty(2);
        store.notes(v).set_text(&id, "new");
        store.notes(v).save();
        assert_eq!(AnnotationStore::at(base.clone()).notes(v).notes[0].text, "new");
        let kept: Vec<_> =
            files_in(&base).into_iter().filter(|f| f.0.to_string_lossy().contains("unreadable")).collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::read_to_string(&kept[0].0).unwrap(), half);
    }

    /// A text-only note is kept once it has a text; an empty one is not written.
    #[test]
    fn text_notes() {
        let f = tmp("text");
        let mut n = VersionNotes::load("X:/v", f.clone());
        let empty = n.add_empty(7);
        let id = n.add_empty(9);
        n.set_text(&id, "grain too strong");
        n.save();
        let back = VersionNotes::load("X:/v", f.clone());
        assert_eq!(back.notes.len(), 1);
        assert_eq!((back.notes[0].frame_in, back.notes[0].text.as_str()), (9, "grain too strong"));
        assert!(back.notes.iter().all(|x| x.id != empty));
        n.remove(&id);
        assert_eq!(VersionNotes::load("X:/v", f).notes.len(), 0);
    }
}

#[cfg(test)]
mod smooth_tests {
    use super::{smooth_stroke, MAX_STROKE_PTS};

    #[test]
    fn smooth_stroke_rounds_a_coarse_circle() {
        // 12 points on a circle of radius 100, as a fast mouse move gives them
        let pts: Vec<[f32; 2]> = (0..=12)
            .map(|i| {
                let a = i as f32 / 12.0 * std::f32::consts::TAU;
                [200.0 + 100.0 * a.cos(), 200.0 + 100.0 * a.sin()]
            })
            .collect();
        let s = smooth_stroke(&pts, 1.0);
        assert_eq!(s[0], pts[0]);
        assert_eq!(*s.last().unwrap(), *pts.last().unwrap());
        assert!(s.len() > 30 && s.len() <= MAX_STROKE_PTS, "{}", s.len());
        // stays close to the circle (the polygon's edges are 3.4 px inside it at mid-edge; the open ends are a bit flatter)
        for q in &s {
            let r = ((q[0] - 200.0).powi(2) + (q[1] - 200.0).powi(2)).sqrt();
            assert!((r - 100.0).abs() < 2.0, "{r}");
        }
        // no sharp corners left: consecutive segments turn by less than 15°
        for w in s.windows(3) {
            let (u, v) = ([w[1][0] - w[0][0], w[1][1] - w[0][1]], [w[2][0] - w[1][0], w[2][1] - w[1][1]]);
            let c = (u[0] * v[0] + u[1] * v[1]) / (u[0].hypot(u[1]) * v[0].hypot(v[1])).max(1e-6);
            assert!(c > 15f32.to_radians().cos(), "{c}");
        }
    }

    #[test]
    fn smooth_stroke_caps_long_strokes() {
        let pts: Vec<[f32; 2]> = (0..20_000).map(|i| [i as f32 * 0.7, (i as f32 * 0.05).sin() * 300.0]).collect();
        assert!(smooth_stroke(&pts, 1.0).len() <= MAX_STROKE_PTS);
    }
}

#[cfg(test)]
mod erase_tests {
    use super::*;

    fn shape(kind: &str, pts: Vec<[f32; 2]>) -> Shape {
        Shape { kind: kind.into(), pts, color: default_color(), width: 2.0, text: None, size: None, side: 0 }
    }

    #[test]
    fn hit_follows_the_drawn_line() {
        let r = shape("rect", vec![[0.0, 0.0], [100.0, 50.0]]);
        assert!(shape_hit(&r, [50.0, 2.0], 3.0));
        assert!(!shape_hit(&r, [50.0, 25.0], 3.0), "inside a rectangle is not on its line");
        let e = shape("ellipse", vec![[0.0, 0.0], [100.0, 100.0]]);
        assert!(shape_hit(&e, [100.0, 50.0], 2.0));
        assert!(!shape_hit(&e, [50.0, 50.0], 2.0));
        let f = shape("free", vec![[0.0, 0.0], [10.0, 10.0], [20.0, 0.0]]);
        assert!(shape_hit(&f, [15.0, 5.0], 1.0));
        assert!(!shape_hit(&f, [10.0, 0.0], 1.0));
    }

    #[test]
    fn erase_then_restore() {
        let dir = std::env::temp_dir().join(format!("cm_erase_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut v = VersionNotes::new("x", dir.join("n.json"));
        v.add(5, shape("free", vec![[0.0, 0.0], [10.0, 0.0]]));
        v.add(5, shape("free", vec![[0.0, 50.0], [10.0, 50.0]]));
        let before = v.erase_at(5, 0, [5.0, 0.0], 2.0);
        assert_eq!(before.len(), 1);
        assert_eq!(v.shapes(5).len(), 1);
        // the last stroke goes too: the note, drawing-only, is deleted
        let before2 = v.erase_at(5, 0, [5.0, 50.0], 2.0);
        assert!(v.notes.is_empty());
        v.restore(before2);
        assert_eq!(v.shapes(5).len(), 1);
        v.restore(before);
        assert_eq!(v.shapes(5).len(), 2);
        // nothing near: nothing erased
        assert!(v.erase_at(5, 0, [500.0, 500.0], 2.0).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Scene detection markers are saved with the notes and read back sorted; files without them still load.
    #[test]
    fn cuts_round_trip() {
        let dir = std::env::temp_dir().join(format!("cm_cuts_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("n.json");
        let mut v = VersionNotes::load("x", file.clone());
        assert_eq!(v.cuts, None);
        v.cuts = Some(vec![40, 12, 40]);
        v.save();
        assert_eq!(VersionNotes::load("x", file.clone()).cuts, Some(vec![12, 40]));
        v.cuts = Some(vec![]);
        v.save();
        assert_eq!(VersionNotes::load("x", file.clone()).cuts, Some(vec![]));
        v.cuts = None;
        v.save();
        assert!(!std::fs::read_to_string(&file).unwrap().contains("cuts"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
