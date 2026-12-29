//! Assemble workspace: shots of the browser played one after the other (`crate::edit`).
//!
//! Slot A holds the shot under the playhead and `play.frame` its source frame, as in Compare: the viewer, the notes,
//! the colors and the color picker work on it without knowing about the edit. Here are the position in the edit, the
//! other shots, ready to take slot A when the playhead crosses a cut, and what is set aside of Compare.

use super::*;
use crate::cache::Span;
use crate::edit::{Edit, Item, Source};
use crate::userfile::{self, Disk};
use std::collections::BTreeSet;

/// Editing tools, in the order of their buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Select,
    /// a shot and all those after it
    Push,
    Trim,
    Roll,
    Slip,
    Speed,
    Place,
}

/// What a drag in the timeline changes; `base`: the edit before it.
pub struct Drag {
    pub what: Dragged,
    pub base: Edit,
    /// edit frame where the drag started
    pub from: f64,
    /// first frame and points per frame of the timeline, which doesn't refit under the mouse
    pub view: (f64, f64),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dragged {
    Move(u64),
    Push(u64),
    In(u64),
    Out(u64),
    Roll(u64, u64),
    Slip(u64),
    Speed(u64),
    /// a field of the settings window
    Settings(u64),
    /// position of the picture, dragged in the viewer
    Place(u64),
}

/// Where shots go in the edit.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    End,
    /// at this edit frame; `shift`: what starts there or later makes room
    At {
        frame: i64,
        shift: bool,
    },
    /// takes the place of the media of a shot
    Replace(u64),
}

/// What to open for the edit.
#[derive(Clone)]
pub enum Media {
    /// its version is chosen: latest one of the favorite department, otherwise of the next ones
    Shot(Shot),
    /// its latest version in this department
    Dept(Shot, String),
    /// a version, in this format when it has it
    Version(Box<Version>, Option<String>),
    File(PathBuf),
    /// shot of a saved edit
    Saved(Source, String),
}

/// A media read in the background, ready to play.
pub struct Found {
    pub version: Version,
    pub seq: Arc<Sequence>,
    pub prep: Arc<Prep>,
}

/// Zoom of the timeline: first edit frame shown and points per frame; None: the whole edit.
pub type TimelineZoom = Option<(f64, f64)>;

/// Compare set aside while Assemble is shown.
struct Parked {
    a: Option<ClipState>,
    b: Option<ClipState>,
    range: (i64, i64, i64),
    in_out: (Option<i64>, Option<i64>),
    mode: Mode,
    b_enabled: bool,
    look: (f32, egui::Vec2, bool),
    speed: f64,
    reverse: bool,
    fps_text: String,
}

/// Selection rectangle: where it started (edit frame, height on screen) and what was selected before it.
pub struct Lasso {
    pub from: (f64, f32),
    pub before: BTreeSet<u64>,
}

pub struct Assemble {
    pub on: bool,
    pub edit: Edit,
    /// playhead, in edit frames (from 1), and range played
    pub pos: i64,
    pub inp: Option<i64>,
    pub out: Option<i64>,
    /// shot whose media is in slot A
    pub cur: Option<u64>,
    /// media of the other shots
    pub(super) clips: HashMap<u64, ClipState>,
    loading: HashSet<u64>,
    pub failed: HashMap<u64, String>,
    /// shots being added
    pub adding: usize,
    pub selected: BTreeSet<u64>,
    /// last shot clicked: Shift + click takes everything up to another
    pub anchor: Option<u64>,
    /// rectangle drawn to select shots
    pub lasso: Option<Lasso>,
    pub tool: Tool,
    /// trim: the shots after it shift
    pub ripple: bool,
    pub snap: bool,
    pub two_tracks: bool,
    pub zoom: TimelineZoom,
    pub drag: Option<Drag>,
    /// shot whose settings window is open
    pub window: Option<u64>,
    /// shots picked in the browser (Ctrl + click) and those dragged from it
    pub picked: BTreeSet<String>,
    pub dragged: Vec<String>,
    /// place shown under a drag from the browser, by the timeline of the last frame
    pub drop_at: Option<Place>,
    /// output frame: size of the first shot
    base: Option<(f32, f32)>,
    /// images in memory, in edit frames, per shot
    pub cached: HashMap<u64, Vec<(i64, i64)>>,
    pub cached_count: usize,
    /// frames of the edit that show a shot (its holes have no image to read)
    pub shown_count: usize,
    /// hole of the timeline whose menu is open: one of its frames
    pub hole: Option<i64>,
    /// the timeline follows the mouse, middle button down
    pub panning: bool,
    /// middle of the top of the block the settings window opens on, and how many times it was opened
    pub window_at: Option<(egui::Pos2, u64)>,
    /// just opened: its place isn't known yet
    pub window_ask: bool,
    /// notes seen on the timeline, by first frame, and the end of one being dragged
    pub notes: Vec<EditNote>,
    pub note_drag: Option<NoteDrag>,
    /// versions whose notes are read; every shot's is
    pub(super) noted: HashSet<PathBuf>,
    pub(super) notes_read: bool,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    parked: Option<Parked>,
    /// project the edit belongs to
    project: Option<String>,
    dirty: Option<Instant>,
    /// content of the edit's file as last read or written; different when another window saved since
    disk: String,
    /// the user was told that another window edits the same project
    shared: bool,
    /// images still to be read, last request
    incomplete: bool,
    asked: Instant,
    /// folder of the saved edits (none in the tests)
    pub(crate) dir: Option<PathBuf>,
}

const UNDO_MAX: usize = 100;
pub const WORKSPACE_KEY: &str = "workspace";
/// Department whose version is taken first.
pub const DEPT_KEY: &str = "assemble/dept";

impl Assemble {
    #[cfg(test)]
    pub fn undo_steps(&self) -> usize {
        self.undo.len()
    }
    /// `saved`: with the edits of the user (not in the benchmarks and the tests).
    pub(super) fn new(settings: &Settings, saved: bool) -> Self {
        let dir = saved.then(|| crate::annotations::data_dir().join("assemblies"));
        Assemble {
            on: false,
            edit: Edit::default(),
            pos: 1,
            inp: None,
            out: None,
            cur: None,
            clips: HashMap::new(),
            loading: HashSet::new(),
            failed: HashMap::new(),
            adding: 0,
            selected: BTreeSet::new(),
            anchor: None,
            lasso: None,
            tool: Tool::Select,
            ripple: settings.get_bool("assemble/ripple", false),
            snap: settings.get_bool("assemble/snap", true),
            two_tracks: settings.get_bool("assemble/two_tracks", false),
            zoom: None,
            drag: None,
            window: None,
            picked: BTreeSet::new(),
            dragged: vec![],
            drop_at: None,
            base: None,
            cached: HashMap::new(),
            cached_count: 0,
            shown_count: 0,
            hole: None,
            panning: false,
            window_at: None,
            window_ask: false,
            notes: vec![],
            note_drag: None,
            noted: HashSet::new(),
            notes_read: false,
            undo: vec![],
            redo: vec![],
            parked: None,
            project: None,
            dirty: None,
            disk: String::new(),
            shared: false,
            incomplete: false,
            asked: Instant::now(),
            dir,
        }
    }
    pub fn base_size(&self) -> (f32, f32) {
        self.base.unwrap_or((1920.0, 1080.0))
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
}

/// Order of the formats when none is asked: the light ones first, an edit reads many shots in a row.
const LIGHT_FIRST: [&str; 7] = ["JPG", "JPEG", "MOV", "MP4", "M4V", "PNG", "EXR"];

/// Media of a version played in the edit: the format asked, otherwise the lightest.
fn pick_seq(v: &Version, format: Option<&str>) -> Option<Arc<Sequence>> {
    let rank = |s: &Sequence| {
        let e = s.ext_upper();
        if format.is_some_and(|f| f.eq_ignore_ascii_case(&e)) {
            return 0;
        }
        1 + LIGHT_FIRST.iter().position(|x| *x == e).unwrap_or(LIGHT_FIRST.len())
    };
    v.sequences.iter().min_by_key(|s| (rank(s), std::cmp::Reverse(s.frames.len()))).cloned()
}

/// Departments in the order a shot of the edit is looked for: the favorite, compositing, lighting, the others, then
/// the ones that aren't an image of the finished shot (plates, roto, paint).
fn dept_order(shot: &Shot, favorite: &str) -> Vec<String> {
    let pipe = pipeline::of(&shot.path);
    let rank = |n: &str| {
        let l = n.to_lowercase();
        match pipe.role(n) {
            _ if n == favorite => 0,
            Role::Plate => 5,
            Role::Roto | Role::Paint => 6,
            _ if l.contains("comp") => 1,
            _ if l.contains("light") => 2,
            _ => 3,
        }
    };
    let mut names: Vec<String> = shot.departments.iter().map(|d| d.name.clone()).collect();
    names.sort_by_key(|n| rank(n));
    names
}

fn scanned(v: &Version) -> Version {
    let mut v = v.clone();
    if !v.scanned {
        let r = scanner::scan_version(&v.path);
        scanner::apply_scan(&mut v, r);
    }
    v
}

fn source_of(v: &Version) -> Source {
    Source {
        shot: v.shot.clone(),
        dept: v.dept.clone(),
        name: v.name.clone(),
        group: v.group.clone(),
        branch: v.branch.clone(),
        number: v.number,
        path: v.path.clone(),
        loose: v.loose,
    }
}

/// HH:MM:SS:FF of a frame of the edit, from 00:00:00:00.
pub fn asm_timecode(pos: i64, fps: f64) -> String {
    let (n, f) = ((pos - 1).max(0), fps.round().max(1.0) as i64);
    format!("{:02}:{:02}:{:02}:{:02}", n / (3600 * f), n / (60 * f) % 60, n / f % 60, n % f)
}

/// Name of a shot in the edit: without the version for a media outside the projects.
pub fn shot_name(s: &Source) -> &str {
    if s.shot.is_empty() {
        &s.name
    } else {
        &s.shot
    }
}

/// A file of a folder is itself, not one of the formats of a version: the rest of its folder isn't offered instead.
fn only(mut v: Version, seq: Arc<Sequence>) -> (Version, Arc<Sequence>) {
    if v.loose && v.shot.is_empty() {
        v.sequences = vec![seq.clone()];
    }
    (v, seq)
}

/// Finds and reads a media: never on the interface thread. The error names it.
fn find_media(m: Media, favorite: &str, known: &HashMap<String, PrepResult>) -> Result<Found, String> {
    let none = |what: &str| crate::tf!("{what} : aucun média lisible", "{what}: no readable media");
    let (version, seq) = match m {
        Media::Shot(mut shot) => {
            if !shot.scanned {
                scanner::scan_shot(&mut shot);
            }
            let order = dept_order(&shot, favorite);
            let versions = order.iter().filter_map(|n| shot.dept(n)).flat_map(|d| d.versions.iter());
            let mut found = versions.map(scanned).filter_map(|v| pick_seq(&v, None).map(|s| (v, s)));
            found.next().ok_or_else(|| none(&shot.name))?
        }
        Media::Dept(mut shot, dept) => {
            if !shot.scanned {
                scanner::scan_shot(&mut shot);
            }
            let versions = shot.dept(&dept).into_iter().flat_map(|d| d.versions.iter());
            let mut found = versions.map(scanned).filter_map(|v| pick_seq(&v, None).map(|s| (v, s)));
            found.next().ok_or_else(|| none(&format!("{} · {dept}", shot.name)))?
        }
        Media::Version(v, format) => {
            let v = scanned(&v);
            let s = pick_seq(&v, format.as_deref()).ok_or_else(|| none(&v.name))?;
            (v, s)
        }
        Media::File(p) => {
            let (v, seq) = media_from_path(&p, "JPG").ok_or_else(|| none(&scanner::file_name(&p)))?;
            only(v, seq)
        }
        Media::Saved(s, format) => {
            let mut v = Version::new(&s.shot, &s.dept, &s.name, s.path.clone());
            (v.group, v.branch, v.number, v.loose) = (s.group.clone(), s.branch.clone(), s.number, s.loose);
            let v = if s.path.is_dir() { scanned(&v) } else { v };
            match pick_seq(&v, Some(&format)) {
                Some(seq) => (v, seq),
                // a single file or a sequence among others
                None => {
                    let (m, seq) = media_from_path(&s.path, &format).ok_or_else(|| none(&s.name))?;
                    only(Version { sequences: m.sequences, scanned: true, ..v }, seq)
                }
            }
        }
    };
    let prep = known.get(&seq_key(&seq)).cloned().unwrap_or_else(|| prepare_seq(&seq))?;
    Ok(Found { version, seq, prep })
}

/// Reads several media, a few at a time, in the order asked.
fn find_all(l: Vec<Media>, favorite: &str, known: &HashMap<String, PrepResult>) -> Vec<Result<Found, String>> {
    use rayon::prelude::*;
    let read = |m: Media| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| find_media(m, favorite, known)))
            .unwrap_or_else(|_| Err(crate::i18n::tr("erreur de lecture").into()))
    };
    match rayon::ThreadPoolBuilder::new().num_threads(6).build() {
        Ok(pool) => pool.install(|| l.into_par_iter().map(read).collect()),
        Err(_) => l.into_iter().map(read).collect(),
    }
}

// ====================================================================== workspace
impl App {
    pub fn set_assemble(&mut self, on: bool) {
        if self.asm.on == on {
            return;
        }
        self.stop();
        self.save_note();
        self.end_rush();
        self.annot.draft = None;
        // an open on its way belongs to the other workspace
        self.deferred.clear();
        self.toast = None;
        if on {
            self.save_session();
            self.restore_pending = false;
            let (p, v) = (&mut self.play, &self.view);
            self.asm.parked = Some(Parked {
                a: self.a.take(),
                b: self.b.take(),
                range: (p.frame, p.first, p.last),
                in_out: (p.inp.take(), p.out.take()),
                mode: self.cmp.mode,
                b_enabled: self.cmp.b_enabled,
                look: (v.zoom, v.pan, v.fit_auto),
                speed: p.speed,
                reverse: p.reverse,
                fps_text: p.fps_text.clone(),
            });
            self.cmp.mode = Mode::A;
            self.cmp.b_enabled = false;
            self.asm.on = true;
            self.reset_speed();
            if !self.asm.edit.fps.is_empty() {
                self.play.fps_text = self.asm.edit.fps.clone();
            }
            self.view.need_fit = true;
            self.asm_project();
            self.asm_open_notes();
            self.asm_changed();
        } else {
            self.asm_save();
            self.asm.edit.fps = self.play.fps_text.clone();
            if let (Some(id), Some(a)) = (self.asm.cur.take(), self.a.take()) {
                self.asm.clips.insert(id, a);
            }
            self.asm.window = None;
            self.asm.note_drag = None;
            self.asm.on = false;
            if let Some(p) = self.asm.parked.take() {
                (self.a, self.b) = (p.a, p.b);
                (self.play.frame, self.play.first, self.play.last) = p.range;
                (self.play.inp, self.play.out) = p.in_out;
                self.cmp.mode = p.mode;
                self.cmp.b_enabled = p.b_enabled;
                (self.view.zoom, self.view.pan, self.view.fit_auto) = p.look;
                self.view.fit_vp = egui::Vec2::ZERO;
                self.set_speed(p.speed);
                self.play.reverse = p.reverse;
                self.play.fps_text = p.fps_text;
                // the display or the 8-bit cache may have changed meanwhile
                for which in 0..2 {
                    let mut c = if which == 0 { self.a.take() } else { self.b.take() };
                    if let Some(c) = &mut c {
                        self.apply_color(c);
                    }
                    *(if which == 0 { &mut self.a } else { &mut self.b }) = c;
                }
            }
            self.asm_slot_changed();
            // opened on Assemble: the session of Compare hasn't been read yet
            if self.a.is_none() && self.projects.active().is_some() && !self.restore_pending {
                self.read_session();
            }
            self.request();
        }
        self.settings.set(WORKSPACE_KEY, if on { "assemble" } else { "compare" });
    }

    /// Slot A holds another media: what follows it in the interface.
    fn asm_slot_changed(&mut self) {
        self.view.shown = [None, None];
        self.missing = [None, None];
        match self.notes_path() {
            // the panel shows the notes of the whole edit
            _ if self.asm.on => {}
            Some(p) => self.load_notes_ui(&p),
            None => {
                self.notes.text.clear();
                self.notes.text_of = None;
                self.notes.selected = None;
                self.refresh_note_marks();
            }
        }
        if let Some(a) = &self.a {
            self.timeline.missing = a.shared.bad_frames().into_iter().collect();
        }
        let name = self.a.as_ref().map(|a| a.version.name.clone()).unwrap_or_default();
        self.last_title = if name.is_empty() {
            String::new()
        } else {
            format!("{APP_NAME} {} — {name}", crate::dev_builds_ui::version_label())
        };
    }

    /// Each frame: project changed, images still to ask for, edit to save.
    pub fn asm_poll(&mut self) {
        if !self.asm.on {
            return;
        }
        self.asm_project();
        self.asm_read_notes();
        if self.asm.incomplete && !self.play.playing && !self.play.rushing {
            // the next movies wait for the first ones to be decoded
            const EVERY: std::time::Duration = std::time::Duration::from_millis(500);
            if self.asm.asked.elapsed() >= EVERY {
                self.request();
            }
            self.ctx.request_repaint_after(EVERY);
        }
        if let Some(t) = self.asm.dirty {
            let left = std::time::Duration::from_secs(1).saturating_sub(t.elapsed());
            if left.is_zero() {
                self.asm_save();
            } else {
                self.ctx.request_repaint_after(left);
            }
        }
    }

    // ============================================================ media of the shots
    pub fn asm_clip(&self, id: u64) -> Option<&ClipState> {
        if self.asm.cur == Some(id) {
            self.a.as_ref()
        } else {
            self.asm.clips.get(&id)
        }
    }
    fn asm_take(&mut self, id: u64) -> Option<ClipState> {
        if self.asm.cur == Some(id) {
            self.asm.cur = None;
            self.a.take()
        } else {
            self.asm.clips.remove(&id)
        }
    }
    /// Forgets the media of a shot and its images, unless another shot plays them too.
    fn asm_drop(&mut self, id: u64) {
        if let Some(c) = self.asm_take(id) {
            self.asm_drop_clip(c);
        }
    }
    fn asm_drop_clip(&mut self, c: ClipState) {
        let uid = c.shared.uid;
        let used = self.a.iter().chain(self.asm.clips.values()).any(|c| c.shared.uid == uid);
        if !used {
            self.cache.drop_clip(uid);
        }
        self.prune_audio();
    }
    /// Media of every shot, for the settings that change all of them.
    pub(super) fn asm_each_clip(&mut self, f: impl Fn(&App, &mut ClipState)) {
        let mut clips = std::mem::take(&mut self.asm.clips);
        clips.values_mut().for_each(|c| f(self, c));
        self.asm.clips = clips;
    }
    /// Versions of the edit, and those of Compare set aside.
    pub(super) fn asm_versions(&self) -> impl Iterator<Item = &Version> {
        let parked = self.asm.parked.iter().flat_map(|p| p.a.iter().chain(&p.b));
        self.asm.clips.values().chain(parked).map(|c| &c.version)
    }
    pub(super) fn asm_uids(&self) -> impl Iterator<Item = u64> + '_ {
        self.asm.clips.values().chain(self.asm.parked.iter().flat_map(|p| p.a.iter().chain(&p.b))).map(|c| c.shared.uid)
    }

    /// Clip of a media read in the background.
    fn asm_make(&mut self, f: Found) -> Option<ClipState> {
        self.prep_cache.insert(seq_key(&f.seq), Ok(f.prep));
        let mut c = self.make_clip(&f.version, Some(f.seq), 0)?;
        self.setup_color(&mut c);
        // the same sequence twice in the edit: read once. A movie decodes one range at a time, each has its own
        let twin = |o: &&ClipState| !o.shared.is_movie() && o.seq.same_media(&c.seq);
        if let Some(o) = self.a.iter().chain(self.asm.clips.values()).find(twin) {
            c.shared = o.shared.clone();
        }
        Some(c)
    }

    /// Reads the media of the shots that have none yet (edit just read, undo).
    fn asm_load(&mut self) {
        let asm = &self.asm;
        let has = |i: &Item| {
            self.asm_clip(i.id).is_some_and(|c| c.version.path == i.source.path && c.seq.ext_upper() == i.format)
        };
        let gone: Vec<u64> =
            asm.edit.items.iter().filter(|i| self.asm_clip(i.id).is_some() && !has(i)).map(|i| i.id).collect();
        let mut todo: Vec<(u64, i64, Media)> = asm
            .edit
            .items
            .iter()
            .filter(|i| !has(i) && !asm.loading.contains(&i.id) && !asm.failed.contains_key(&i.id))
            .map(|i| (i.id, (i.start - asm.pos).abs(), Media::Saved(i.source.clone(), i.format.clone())))
            .collect();
        for id in gone {
            self.asm_drop(id);
        }
        if todo.is_empty() {
            return;
        }
        // the ones next to the playhead first, a few at a time
        todo.sort_by_key(|t| t.1);
        self.asm.loading.extend(todo.iter().map(|t| t.0));
        let known = self.prep_cache.clone();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            for some in todo.chunks(6) {
                let l = find_all(some.iter().map(|t| t.2.clone()).collect(), "", &known);
                for ((id, _, m), r) in some.iter().zip(l) {
                    let Media::Saved(s, f) = m else { continue };
                    let _ = tx.send(BgMsg::AsmMedia(*id, s.path.clone(), f.clone(), r.map(Box::new)));
                }
                ctx.request_repaint();
            }
        });
    }

    /// The media of a shot of the edit was read.
    pub(super) fn asm_media(&mut self, id: u64, path: PathBuf, format: String, r: Result<Box<Found>, String>) {
        self.asm.loading.remove(&id);
        // removed or changed meanwhile
        let same = |i: &&Item| i.source.path == path && i.format == format;
        if self.asm.edit.get(id).filter(same).is_none() {
            self.asm_load();
            return;
        }
        match r {
            Ok(f) => {
                let found = f.seq.ext_upper();
                let Some(c) = self.asm_make(*f) else { return };
                let range = (c.first(), c.last());
                if let Some(i) = self.asm.edit.get_mut(id) {
                    // the files changed since the edit was saved
                    i.format = found;
                    if (i.first, i.last) != range {
                        i.set_media(range.0, range.1);
                    }
                }
                self.asm.clips.insert(id, c);
            }
            Err(e) => {
                self.asm.failed.insert(id, e);
            }
        }
        if self.asm.on {
            self.asm_refresh();
        }
    }

    /// Adds media to the edit (or replaces the one of a shot) once they are read in the background.
    pub fn asm_add(&mut self, media: Vec<Media>, place: Place) {
        if media.is_empty() {
            return;
        }
        self.asm.adding += media.len();
        let known = self.prep_cache.clone();
        let favorite = self.settings.get_str(DEPT_KEY, "");
        let (tx, ctx, n) = (self.tx.clone(), self.ctx.clone(), media.len());
        std::thread::spawn(move || {
            let _ = tx.send(BgMsg::AsmAdd(find_all(media, &favorite, &known), place, n));
            ctx.request_repaint();
        });
    }

    pub(super) fn asm_added(&mut self, l: Vec<Result<Found, String>>, place: Place, asked: usize) {
        self.asm.adding = self.asm.adding.saturating_sub(asked);
        let mut errors = vec![];
        let mut clips = vec![];
        for r in l {
            match r {
                Ok(f) => clips.extend(self.asm_make(f)),
                Err(e) => errors.push(e),
            }
        }
        if !errors.is_empty() {
            self.warn(errors.join("\n"));
        }
        let item = |c: &ClipState| Item::new(source_of(&c.version), &c.seq.ext_upper(), c.first(), c.last());
        if let Place::Replace(id) = place {
            let Some(c) = clips.pop().filter(|_| self.asm.edit.get(id).is_some()) else { return };
            let new = item(&c);
            let before = self.asm.edit.clone();
            // the same media opened again keeps its images: in the edit before the former clip is dropped
            let old = self.asm_take(id);
            self.asm.clips.insert(id, c);
            old.into_iter().for_each(|o| self.asm_drop_clip(o));
            self.asm.failed.remove(&id);
            if let Some(i) = self.asm.edit.get_mut(id) {
                (i.source, i.format) = (new.source, new.format);
                i.set_media(new.first, new.last);
            }
            // the same media again isn't a step to undo
            if self.asm.edit != before {
                self.asm_push_undo(before);
            }
            self.asm_changed();
            return;
        }
        if clips.is_empty() {
            return;
        }
        // first shots of the edit: their frame rate
        if self.asm.edit.is_empty() {
            let fps = clips.iter().find_map(|c| c.shared.movie.as_ref().map(|m| m.fps).or(c.meta.fps));
            if let Some(f) = fps.filter(|_| self.asm.on) {
                self.play.fps_text = ((f * 1000.0).round() / 1000.0).to_string();
            }
            self.view.need_fit = true;
        }
        self.asm_record();
        let (at, shift) = match place {
            Place::At { frame, shift } => (frame, shift),
            _ => (self.asm.edit.append_at(), false),
        };
        let ids = self.asm.edit.insert(clips.iter().map(item).collect(), at, shift);
        self.asm.selected = ids.iter().copied().collect();
        self.asm.clips.extend(ids.into_iter().zip(clips));
        self.asm_changed();
    }

    /// Shots of the browser, by name: in the edit, in the order of their names.
    pub fn asm_add_shots(&mut self, names: impl IntoIterator<Item = String>, place: Place) {
        let mut names: Vec<String> = names.into_iter().collect();
        names.sort();
        let l = names.iter().filter_map(|n| self.shot(n)).cloned().map(Media::Shot).collect();
        self.asm.picked.clear();
        self.asm_add(l, place);
    }

    /// Shot of the edit whose version comes from this shot of the browser.
    pub fn asm_find_shot(&self, shot: &Shot) -> Option<u64> {
        self.asm.edit.items.iter().find(|i| i.source.path.starts_with(&shot.path)).map(|i| i.id)
    }
    pub fn asm_find_version(&self, key: &str) -> Option<u64> {
        self.asm.edit.items.iter().find(|i| scanner::norm_key(&i.source.path) == key).map(|i| i.id)
    }

    /// A version opened from the browser or a menu: it replaces the one of its shot in the edit (the current one
    /// first), otherwise it is added at the end.
    pub(super) fn asm_open(&mut self, v: Version, seq: Option<Arc<Sequence>>) {
        // same name and same folder: two projects can have shots of the same name
        let named = |p: &Path| p.file_name().is_some_and(|n| n.to_string_lossy() == v.shot.as_str());
        let folder = v.path.ancestors().skip(1).find(|p| named(p));
        let same = |i: &Item| folder.is_some_and(|d| i.source.path.starts_with(d));
        let cur = self.asm.edit.at(self.asm.pos).filter(|i| same(i) || i.source.path == v.path);
        let id = cur.or_else(|| self.asm.edit.items.iter().find(|i| same(i))).map(|i| i.id);
        let format = seq.map(|s| s.ext_upper()).or_else(|| Some(self.asm.edit.get(id?)?.format.clone()));
        let place = id.map_or(Place::End, Place::Replace);
        self.asm_add(vec![Media::Version(Box::new(v), format)], place);
    }

    /// Opens asked by the rest of the interface: they go in the edit.
    pub(super) fn asm_defer(&mut self, d: Deferred) {
        match d {
            Deferred::LoadA(v, seq, _) => self.asm_open(v, seq),
            Deferred::SeqA(v, s) => self.asm_open(v, Some(s)),
            Deferred::LoadB(v) => self.asm_open(v, None),
            Deferred::OpenFile(p) | Deferred::OpenDroppedA(p) | Deferred::OpenDroppedB(p) => {
                self.asm_add(vec![Media::File(p)], Place::End)
            }
            Deferred::OpenDropped(l) => self.asm_add(l.into_iter().map(Media::File).collect(), Place::End),
            Deferred::BChanged(_) | Deferred::BOn | Deferred::SeqB(..) => {}
        }
    }

    /// Other format of the version of a shot.
    pub fn asm_set_format(&mut self, id: u64, format: String) {
        let Some(v) = self.asm_clip(id).map(|c| c.version.clone()) else { return };
        self.asm_add(vec![Media::Version(Box::new(v), Some(format))], Place::Replace(id));
    }

    /// Shot of the browser a shot of the edit comes from.
    fn asm_shot(&self, id: u64) -> Option<&Shot> {
        let s = &self.asm.edit.get(id)?.source;
        let all = || self.browser.shots.iter().chain(&self.browser.kept);
        let mut same = all().filter(|b| b.name == s.shot && s.path.starts_with(&b.path));
        same.clone().find(|b| b.scanned).or_else(|| same.next())
    }
    /// Where a shot of the edit is in the browser: sub-folder of the project, shot. None for a media from elsewhere.
    pub fn asm_in_browser(&self, id: u64) -> Option<(String, String)> {
        let path = &self.asm.edit.get(id)?.source.path;
        let p = self.projects.active()?;
        // the deepest one: a sub-folder can be inside another
        let dirs = p.folders.iter().map(|f| (f.shots_dir(&p.root_path()), &f.name));
        let (dir, folder) = dirs.filter(|(d, _)| path.starts_with(d)).max_by_key(|(d, _)| d.components().count())?;
        let shot = path.strip_prefix(&dir).ok()?.components().next()?;
        Some((folder.clone(), shot.as_os_str().to_string_lossy().into_owned()))
    }
    /// Unfolds the browser down to the version of a shot of the edit, and selects it.
    pub fn asm_reveal(&mut self, id: u64) {
        let Some((folder, shot)) = self.asm_in_browser(id) else { return };
        let Some(s) = self.asm.edit.get(id).map(|i| i.source.clone()) else { return };
        self.layout.show_browser = true;
        self.reveal_version(&folder, shot, s.dept, scanner::norm_key(&s.path));
    }
    /// Departments that have versions of a shot of the edit; its own only while its folder is being read.
    pub fn asm_depts(&mut self, id: u64) -> Vec<String> {
        let own = self.asm.edit.get(id).map(|i| i.source.dept.clone()).filter(|d| !d.is_empty());
        let Some(shot) = self.asm_shot(id) else { return own.into_iter().collect() };
        if !shot.scanned {
            let name = shot.name.clone();
            self.scan_shot_bg(&name);
            return own.into_iter().collect();
        }
        shot.departments.iter().filter(|d| !d.versions.is_empty()).map(|d| d.name.clone()).collect()
    }
    /// Versions of a shot of the edit in its department, latest first; only its own while its folder is being read.
    pub fn asm_dept_versions(&self, id: u64) -> Vec<Version> {
        let dept = self.asm.edit.get(id).map(|i| i.source.dept.as_str()).unwrap_or_default();
        let l = self.asm_shot(id).and_then(|s| s.dept(dept)).map(|d| d.versions.clone()).unwrap_or_default();
        if l.is_empty() {
            self.asm_clip(id).map(|c| c.version.clone()).into_iter().collect()
        } else {
            l
        }
    }
    /// Other version of a shot, in its place, with its cut and, when it exists, its format.
    pub fn asm_set_version(&mut self, id: u64, v: Version) {
        let format = self.asm.edit.get(id).map(|i| i.format.clone());
        self.asm_add(vec![Media::Version(Box::new(v), format)], Place::Replace(id));
    }
    /// Latest version of a shot in another department, in its place and with its cut.
    pub fn asm_set_dept(&mut self, id: u64, dept: String) {
        let Some(shot) = self.asm_shot(id).cloned() else { return };
        self.asm_add(vec![Media::Dept(shot, dept)], Place::Replace(id));
    }

    /// Opens the version of a shot in Compare, on the same source frame.
    pub fn asm_open_in_compare(&mut self, id: u64, slot_b: bool) {
        let Some(c) = self.asm_clip(id) else { return };
        let (v, seq) = (c.version.clone(), c.seq.clone());
        let f = self.asm.edit.get(id).map(|i| i.source_at(self.asm.pos.clamp(i.start, i.end() - 1)));
        self.set_assemble(false);
        self.restore_pending = false;
        if slot_b && self.a.is_some() {
            self.defer(Deferred::LoadB(v));
            return;
        }
        let key = v.key();
        self.defer(Deferred::LoadA(v, Some(seq), false));
        if let Some(f) = f.filter(|_| self.a.as_ref().is_some_and(|a| a.version.key() == key)) {
            self.set_frame(f);
        }
    }

    // ============================================================ changes to the edit
    /// Keeps the edit as it is, for undo: call just before changing it.
    fn asm_record(&mut self) {
        self.asm_push_undo(self.asm.edit.clone());
    }
    fn asm_push_undo(&mut self, e: Edit) {
        if self.asm.undo.len() >= UNDO_MAX {
            self.asm.undo.remove(0);
        }
        self.asm.undo.push(e);
        self.asm.redo.clear();
    }

    /// One change to the edit, one step to undo.
    pub fn asm_edit(&mut self, f: impl FnOnce(&mut Edit)) {
        let before = self.asm.edit.clone();
        f(&mut self.asm.edit);
        if self.asm.edit != before {
            self.asm_push_undo(before);
            self.asm_changed();
        }
    }
    pub fn asm_undo(&mut self) {
        if let Some(e) = self.asm.undo.pop() {
            let now = std::mem::replace(&mut self.asm.edit, e);
            self.asm.redo.push(now);
            self.asm_changed();
        }
    }
    pub fn asm_redo(&mut self) {
        if let Some(e) = self.asm.redo.pop() {
            let now = std::mem::replace(&mut self.asm.edit, e);
            self.asm.undo.push(now);
            self.asm_changed();
        }
    }

    pub fn asm_drag_start(&mut self, what: Dragged, from: f64, view: (f64, f64)) {
        self.stop();
        self.asm.drag = Some(Drag { what, base: self.asm.edit.clone(), from, view });
    }
    /// The edit under the drag, made again from what it was at its start.
    pub fn asm_drag_to(&mut self, f: impl FnOnce(&mut Edit), show: impl FnOnce(&Edit) -> Option<i64>) {
        let Some(d) = &self.asm.drag else { return };
        let mut e = d.base.clone();
        f(&mut e);
        if e == self.asm.edit {
            return;
        }
        self.asm.edit = e;
        if let Some(p) = show(&self.asm.edit) {
            self.asm.pos = p;
        }
        self.asm_refresh();
    }
    pub fn asm_drag_end(&mut self) {
        let Some(d) = self.asm.drag.take() else { return };
        if d.base != self.asm.edit {
            self.asm_push_undo(d.base);
            self.asm_changed();
        }
    }

    /// Opens the settings of a shot; the timeline then puts the window over its block.
    pub fn asm_open_settings(&mut self, id: u64) {
        self.asm.window = Some(id);
        self.asm.window_ask = true;
    }

    pub fn asm_remove(&mut self, ids: &[u64], close: bool) {
        self.asm_edit(|e| e.remove(ids, close));
    }
    /// Selects every shot between the last one clicked and this one, in the order of the edit; `add`: besides those
    /// selected already.
    pub fn asm_select_to(&mut self, id: u64, add: bool) {
        let at = |id| self.asm.edit.items.iter().position(|i| i.id == id);
        let Some(b) = at(id) else { return };
        let a = self.asm.anchor.and_then(at).unwrap_or(b);
        let range: Vec<u64> = self.asm.edit.items[a.min(b)..=a.max(b)].iter().map(|i| i.id).collect();
        if !add {
            self.asm.selected.clear();
        }
        self.asm.selected.extend(range);
    }
    /// The shots selected, otherwise the one under the playhead.
    pub fn asm_targets(&self) -> Vec<u64> {
        if self.asm.selected.is_empty() {
            self.asm.edit.at(self.asm.pos).map(|i| i.id).into_iter().collect()
        } else {
            self.asm.selected.iter().copied().collect()
        }
    }

    /// The edit changed: its media, its image, its file.
    fn asm_changed(&mut self) {
        let edit = &self.asm.edit;
        self.asm.selected.retain(|id| edit.get(*id).is_some());
        self.asm.window = self.asm.window.filter(|id| edit.get(*id).is_some());
        self.asm.failed.retain(|id, _| edit.get(*id).is_some());
        let gone: Vec<u64> =
            self.asm.clips.keys().copied().chain(self.asm.cur).filter(|id| edit.get(*id).is_none()).collect();
        for id in gone {
            self.asm_drop(id);
        }
        self.asm.dirty = Some(Instant::now());
        self.asm.notes_read = false;
        self.asm_load();
        self.asm_refresh();
    }

    /// Range, output size and image shown, after a change to the edit or a media just read.
    fn asm_refresh(&mut self) {
        let last = self.asm.edit.last();
        self.asm.pos = self.asm.pos.clamp(1, last);
        let inside = |f: &i64| (1..=last).contains(f);
        self.asm.inp = self.asm.inp.filter(inside);
        self.asm.out = self.asm.out.filter(inside);
        let size = |c: &ClipState| {
            let (w, h) = (*c.shared.size.lock())?;
            Some((w as f32 * c.par(), h as f32))
        };
        let base = self.asm.edit.items.iter().find_map(|i| self.asm_clip(i.id).and_then(size));
        if base.is_some() && base != self.asm.base {
            self.asm.base = base;
            self.view.need_fit |= self.view.fit_auto;
        }
        self.asm_list_notes();
        self.asm_sync();
        self.request();
    }

    /// Place of the current shot in the frame of the edit [x, y, w, h]: as large as it fits, then moved and scaled.
    pub(super) fn asm_rect(&self) -> [f32; 4] {
        let (bw, bh) = self.asm.base_size();
        self.disp_size(0).map_or([0.0, 0.0, bw, bh], |size| self.asm_rect_of(self.asm.cur, size))
    }
    /// The same for any shot, whose picture is `w` × `h`.
    fn asm_rect_of(&self, id: Option<u64>, (w, h): (f32, f32)) -> [f32; 4] {
        let (bw, bh) = self.asm.base_size();
        let item = id.and_then(|id| self.asm.edit.get(id));
        let (pos, scale) = item.map_or(([0.0; 2], 100.0), |i| (i.pos, i.scale));
        // hardly another ratio (2048×858 beside 1920×804): fills it, as B over A
        let fills = ((w / h) / (bw / bh) - 1.0).abs() < 0.01;
        let k = (bw / w).min(bh / h);
        let (w, h) = if fills { (bw, bh) } else { (w * k, h * k) };
        let s = scale / 100.0;
        let (w, h) = (w * s, h * s);
        [(bw - w) / 2.0 + pos[0], (bh - h) / 2.0 + pos[1], w, h]
    }
    /// Frame of the edit to pixels of the current shot, where its annotations are: offset, then scale.
    pub fn note_space(&self) -> ([f32; 2], [f32; 2]) {
        match self.disp_size(0).filter(|_| self.asm.on) {
            Some(size) => self.asm_space_of(self.asm.cur, size),
            None => ([0.0; 2], [1.0; 2]),
        }
    }
    pub(super) fn asm_space_of(&self, id: Option<u64>, (w, h): (f32, f32)) -> ([f32; 2], [f32; 2]) {
        let r = self.asm_rect_of(id, (w, h));
        ([r[0], r[1]], [(r[2] / w).max(1e-6), (r[3] / h).max(1e-6)])
    }

    // ============================================================ playhead
    /// Puts in slot A the shot under the playhead, on its source frame.
    fn asm_sync(&mut self) {
        let shown = self.asm.edit.at(self.asm.pos).map(|i| (i.id, i.source_at(self.asm.pos)));
        let id = shown.map(|s| s.0).filter(|id| self.asm_clip(*id).is_some());
        if id != self.asm.cur || self.a.is_none() != id.is_none() {
            self.save_note();
            self.end_rush();
            if let (Some(old), Some(a)) = (self.asm.cur.take(), self.a.take()) {
                self.asm.clips.insert(old, a);
            }
            self.a = id.and_then(|id| self.asm.clips.remove(&id));
            self.asm.cur = id;
            self.asm_slot_changed();
            // its versions, for the menus
            let shot = self.a.as_ref().and_then(|a| self.shot_of(&a.version)).filter(|s| !s.scanned);
            if let Some(n) = shot.map(|s| s.name.clone()) {
                self.scan_shot_bg(&n);
            }
        }
        if let (Some(a), Some((_, f))) = (&self.a, shown) {
            (self.play.first, self.play.last, self.play.frame) = (a.first(), a.last(), f);
        }
    }
    pub(super) fn asm_goto(&mut self, pos: i64) {
        self.asm.pos = pos;
        self.asm_sync();
    }
    pub fn asm_ready(&self, pos: i64) -> bool {
        let Some(i) = self.asm.edit.at(pos) else { return true };
        match self.asm_clip(i.id) {
            Some(c) => self.ready(c, i.source_at(pos)),
            None => !self.asm.loading.contains(&i.id),
        }
    }
    /// The shot under the playhead plays at its own frame rate.
    pub(super) fn asm_plain_speed(&self) -> bool {
        self.asm.edit.at(self.asm.pos).is_some_and(|i| i.speed == 100.0)
    }
    /// Edit frame showing the source frame `f` of the current shot.
    pub(super) fn asm_from_source(&self, f: i64) -> i64 {
        self.asm.edit.at(self.asm.pos).map_or(self.asm.pos, |i| i.edit_at(f))
    }
    /// Start of the previous or next shot.
    pub fn asm_jump(&mut self, d: i64) {
        if let Some(f) = self.asm.edit.neighbour(self.asm.pos, d).map(|i| i.start) {
            self.stop();
            self.set_pos(f);
        }
    }

    /// Asks the cache for the images of the edit, from the playhead on, across the cuts: only those shown.
    pub(super) fn asm_request(&mut self) {
        let (lo, hi) = (self.lo(), self.hi());
        let (pos, rev) = (self.asm.pos.clamp(lo, hi), self.play.reverse);
        // the rest comes last: the loop goes back to it
        let parts = if rev {
            let after = if pos < hi { self.asm.edit.parts(pos + 1, hi) } else { vec![] };
            self.asm.edit.parts(lo, pos).into_iter().rev().chain(after.into_iter().rev()).collect::<Vec<_>>()
        } else {
            let before = if pos > lo { self.asm.edit.parts(lo, pos - 1) } else { vec![] };
            self.asm.edit.parts(pos, hi).into_iter().chain(before).collect()
        };
        let spans: Vec<Span> = parts
            .into_iter()
            .filter_map(|p| {
                let i = self.asm.edit.get(p.id?)?;
                let c = self.asm_clip(i.id)?;
                let mut frames: Vec<i64> = if c.shared.is_movie() {
                    let (a, b) = (i.source_at(p.from), i.source_at(p.to));
                    if a <= b {
                        (a..=b).collect()
                    } else {
                        (b..=a).rev().collect()
                    }
                } else {
                    (p.from..=p.to).map(|e| i.source_at(e)).collect()
                };
                frames.dedup();
                if rev {
                    frames.reverse();
                }
                Some(Span { clip: c.shared.clone(), var: c.var(), frames, back: rev != i.reversed() })
            })
            .collect();
        self.asm.incomplete = self.cache.request_spans(&spans, rev, !self.play.rushing);
        self.asm.asked = Instant::now();
        self.play.since_request = 0;
    }

    /// Images in memory, for the timeline (a few times a second).
    pub(super) fn asm_refresh_timeline(&mut self) {
        if self.tl_refresh.elapsed().as_millis() < 150 {
            return;
        }
        self.tl_refresh = Instant::now();
        let mut shorter = vec![];
        let mut cached = HashMap::new();
        for i in &self.asm.edit.items {
            let Some(c) = self.asm_clip(i.id) else { continue };
            let have: HashSet<i64> = self.cache.cached_list(&c.shared, &c.var()).into_iter().collect();
            let there: Vec<i64> =
                (i.start..i.end()).filter(|e| have.contains(&c.shared.map(i.source_at(*e)))).collect();
            cached.insert(i.id, crate::timeline::frame_runs(there));
            // movie shorter than announced
            if c.shared.is_movie() && c.last() != i.last {
                shorter.push((i.id, c.last()));
            }
        }
        // where two shots overlap, the images of the one shown
        let (mut count, mut shown) = (0, 0);
        for p in self.asm.edit.parts(1, self.asm.edit.last()) {
            let Some(id) = p.id else { continue };
            shown += p.to - p.from + 1;
            let runs = cached.get(&id).into_iter().flatten();
            count += runs.map(|&(a, b): &(i64, i64)| (b.min(p.to) - a.max(p.from) + 1).max(0)).sum::<i64>();
        }
        (self.asm.cached, self.asm.cached_count, self.asm.shown_count) = (cached, count as usize, shown as usize);
        for (id, last) in shorter {
            if let Some(i) = self.asm.edit.get_mut(id) {
                i.set_media(i.first, last);
            }
        }
    }

    // ============================================================ file
    /// Loads the edit of the project shown when it isn't the one in memory.
    fn asm_project(&mut self) {
        let id = self.projects.active().map(|p| p.id.clone()).unwrap_or_default();
        if self.asm.project.as_ref() == Some(&id) {
            return;
        }
        self.asm_save();
        self.save_note();
        self.asm.note_drag = None;
        self.asm.project = Some(id);
        let ids: Vec<u64> = self.asm.clips.keys().copied().chain(self.asm.cur).collect();
        ids.into_iter().for_each(|id| self.asm_drop(id));
        self.asm.undo.clear();
        self.asm.redo.clear();
        self.asm.failed.clear();
        self.asm.loading.clear();
        (self.asm.inp, self.asm.out, self.asm.zoom, self.asm.base) = (None, None, None, None);
        self.asm.edit = Edit::default();
        (self.asm.disk, self.asm.shared) = (String::new(), false);
        let loaded = match self.asm_file().map(|p| userfile::read(&p)) {
            Some(Disk::Text(text)) => Edit::from_json(&text).map(|e| (self.asm.edit, self.asm.disk) = (e, text)),
            Some(Disk::Unreadable(e)) => Err(e.to_string()),
            Some(Disk::Missing) | None => Ok(()),
        };
        if let Err(e) = loaded {
            log::warn!("Assemble: edit unreadable: {e}");
            // never written over
            self.asm.dir = None;
            self.warn(crate::tf!(
                "Le montage de ce projet n'a pas pu être lu ({e}). Son fichier est laissé tel quel, et les montages ne seront pas enregistrés jusqu'au prochain lancement.",
                "The edit of this project could not be read ({e}). Its file is left as it is, and edits won't be saved until the next launch."
            ));
        }
        self.asm.pos = self.asm.edit.frame;
        if self.asm.on && !self.asm.edit.fps.is_empty() {
            self.play.fps_text = self.asm.edit.fps.clone();
        }
        if self.asm.on {
            self.asm_open_notes();
        }
        self.asm_changed();
        self.asm.dirty = None;
    }

    pub(super) fn asm_file(&self) -> Option<PathBuf> {
        let id = self.asm.project.as_deref()?;
        let name: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect();
        Some(self.asm.dir.as_ref()?.join(format!("{}.json", if name.is_empty() { "no_project" } else { &name })))
    }

    pub fn asm_save(&mut self) {
        let moved = self.asm.on && !self.asm.edit.is_empty() && self.asm.edit.frame != self.asm.pos;
        let edited = self.asm.dirty.take().is_some();
        if !edited && !moved {
            return;
        }
        let Some(file) = self.asm_file() else { return };
        self.asm.edit.frame = self.asm.pos;
        if self.asm.on {
            self.asm.edit.fps = self.play.fps_text.clone();
        }
        let Ok(text) = serde_json::to_string_pretty(&self.asm.edit) else { return };
        let _lock = userfile::lock(&file);
        let other = match userfile::read(&file) {
            Disk::Text(t) if t != self.asm.disk => Some(t),
            Disk::Unreadable(e) => {
                log::warn!("Assemble: edit not saved: {e}");
                // tried again later
                self.asm.dirty = edited.then(Instant::now);
                return;
            }
            _ => None,
        };
        if let Some(t) = other {
            // another window saved this edit: two edits can't be merged. Nothing changed here: the other one stays;
            // otherwise it is kept next to the file
            if !edited {
                return;
            }
            let kept = file.with_extension("other.json.bak");
            if let Err(e) = userfile::write(&kept, &t) {
                log::warn!("Assemble: edit not saved: {e}");
                self.asm.dirty = Some(Instant::now());
                return;
            }
            if !std::mem::replace(&mut self.asm.shared, true) {
                self.warn(crate::tf!(
                    "Le montage de ce projet a aussi été modifié dans une autre fenêtre de CheckMate. Le montage affiché ici est enregistré, l'autre est gardé dans :\n{}",
                    "The edit of this project was also changed in another CheckMate window. The edit shown here is saved, the other one is kept in:\n{}",
                    kept.display()
                ));
            }
        }
        match userfile::write(&file, &text) {
            Ok(()) => self.asm.disk = text,
            Err(e) => log::warn!("Assemble: edit not saved: {e}"),
        }
    }
}

// ====================================================================== hotkeys
use egui::Key;

pub const HK_REMOVE: Action = Action::new(
    "assemble.remove",
    Group::Assemble,
    "Retirer les shots sélectionnés",
    &[plain(Key::Delete)],
    |app, _| {
        if app.asm.on {
            let ids: Vec<u64> = app.asm.selected.iter().copied().collect();
            app.asm_remove(&ids, false);
        }
    },
);
pub const HK_SELECT_ALL: Action =
    Action::new("assemble.select_all", Group::Assemble, "Sélectionner tous les shots", &[ctrl(Key::A)], |app, _| {
        if app.asm.on {
            app.asm.selected = app.asm.edit.items.iter().map(|i| i.id).collect();
        }
    });
pub const HK_REDO: Action =
    Action::new("assemble.redo", Group::Assemble, "Rétablir", &[ctrl(Key::Y), ctrl_shift(Key::Z)], |app, _| {
        if app.asm.on {
            app.asm_redo();
        }
    });
pub const HK_SNAP: Action =
    Action::new("assemble.snap", Group::Assemble, "Aimantation sur les coupes", &[plain(Key::N)], |app, _| {
        if app.asm.on {
            app.asm.snap = !app.asm.snap;
            app.settings.set("assemble/snap", app.asm.snap);
        }
    });

/// Tools, in the order of `Tool` and of their buttons: Alt + 1 to 7.
pub const HK_TOOLS: [Action; 7] = [
    Action::new("assemble.select", Group::Assemble, "Outil sélection", &[alt(Key::Num1)], |app, _| {
        app.asm.tool = Tool::Select
    }),
    Action::new("assemble.push", Group::Assemble, "Outil déplacer avec les suivants", &[alt(Key::Num2)], |app, _| {
        app.asm.tool = Tool::Push
    }),
    Action::new("assemble.trim", Group::Assemble, "Outil trim", &[alt(Key::Num3)], |app, _| app.asm.tool = Tool::Trim),
    Action::new("assemble.roll", Group::Assemble, "Outil roll", &[alt(Key::Num4)], |app, _| app.asm.tool = Tool::Roll),
    Action::new("assemble.slip", Group::Assemble, "Outil slip", &[alt(Key::Num5)], |app, _| app.asm.tool = Tool::Slip),
    Action::new("assemble.speed", Group::Assemble, "Outil vitesse", &[alt(Key::Num6)], |app, _| {
        app.asm.tool = Tool::Speed
    }),
    Action::new("assemble.place", Group::Assemble, "Outil position et échelle", &[alt(Key::Num7)], |app, _| {
        app.asm.tool = Tool::Place
    }),
];

pub(super) const ACTIONS: &[Action] = &[
    HK_TOOLS[0],
    HK_TOOLS[1],
    HK_TOOLS[2],
    HK_TOOLS[3],
    HK_TOOLS[4],
    HK_TOOLS[5],
    HK_TOOLS[6],
    HK_SNAP,
    HK_SELECT_ALL,
    HK_REMOVE,
    HK_REDO,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timecodes_read_back() {
        for (f, t) in [(1, "00:00:00:00"), (25, "00:00:00:24"), (26, "00:00:01:00"), (90_001, "01:00:00:00")] {
            assert_eq!(asm_timecode(f, 25.0), t);
        }
        assert_eq!(asm_timecode(25, 23.976), "00:00:01:00");
    }
}
