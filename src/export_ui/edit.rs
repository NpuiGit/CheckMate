//! Export of the edit (Assemble workspace): one movie of what the timeline plays, across the cuts.
//!
//! `Plan` describes it, apart from the interface. Its shots are read one after the other (`Reader`): each has its own
//! media, its own colors and its own place in the frame, the one the viewer gives it (`Item::rect_in`).

use super::*;
use crate::app::{asm_timecode, crop_rect, to_edit, FrameSource, Task};
use crate::cache::ClipShared;
use crate::color::{ColorTransform, Grade};
use crate::edit::{Item, Part};
use crate::render::draw_edit_info;

/// Drawings and the frames `first..=last` they are shown on.
pub type Drawings = Vec<(i64, i64, Vec<Shape>)>;

fn drawn_on(l: &Drawings, f: i64) -> impl Iterator<Item = &Shape> {
    l.iter().filter(move |d| (d.0..=d.1).contains(&f)).flat_map(|d| &d.2)
}

/// What the export window asks for.
#[derive(Clone, Copy)]
pub struct PlanOptions {
    pub annotations: bool,
    pub grade: bool,
    /// crop mask, when it is shown: `CROP_IGNORE`, `CROP_BURN` or `CROP_TO_RATIO`
    pub crop: u8,
    /// burnt in: name of the shot, timecode of the edit with the frame of the shot
    pub names: bool,
    pub timecode: bool,
    pub fps: f64,
}

/// Frames of the edit to render, as they were when it was made (`App::asm_plan`).
pub struct Plan {
    /// what is shown, in order
    pub parts: Vec<Part>,
    pub shots: HashMap<u64, PlanShot>,
    /// frame of the edit in the viewer: the positions of the shots are in its pixels
    pub base: (f32, f32),
    pub grade: Option<Grade>,
    /// crop mask shown: what to do with it, opacity, color
    pub crop: Option<(u8, f32, [u8; 3])>,
    /// its frame where there is no shot
    pub crop_free: [f32; 4],
    /// drawings of the edit, in its frames and in the pixels of `base`
    pub shapes: Drawings,
    pub fps: f64,
    pub names: bool,
    pub timecode: bool,
}

pub struct PlanShot {
    pub item: Item,
    pub name: String,
    /// burnt in: shot, department, version, extension
    pub tag: String,
    /// None: its media can't be read
    pub clip: Option<PlanClip>,
    /// frame of the crop mask, placed per shot
    pub crop: [f32; 4],
    /// drawings of its version, in source frames and in the pixels of its picture
    pub shapes: Drawings,
}

pub struct PlanClip {
    pub shared: Arc<ClipShared>,
    pub layer: Option<String>,
    pub transform: Arc<ColorTransform>,
    /// pixel aspect ratio
    pub par: f32,
}

/// Largest size in the ratio of `(w, h)` inside the output; nearly the same ratio (rounded sizes) fills it.
fn fitted((w, h): (f32, f32), (ow, oh): (u32, u32)) -> (u32, u32) {
    let (tw, th) = (ow as f32, oh as f32);
    if ((w / h) / (tw / th) - 1.0).abs() < 0.01 {
        return (ow, oh);
    }
    let k = (tw / w).min(th / h);
    (((w * k).round() as u32).clamp(1, ow), ((h * k).round() as u32).clamp(1, oh))
}

impl Plan {
    fn part_at(&self, e: i64) -> Option<&Part> {
        self.parts.get(self.parts.partition_point(|p| p.to < e)).filter(|p| p.from <= e)
    }
    fn shot_at(&self, e: i64) -> Option<&PlanShot> {
        self.shots.get(&self.part_at(e)?.id?)
    }
    /// Frame of its media a shot shows at the edit frame `e`.
    fn source_at(s: &PlanShot, e: i64) -> i64 {
        let f = s.item.source_at(e);
        s.clip.as_ref().map_or(f, |c| c.shared.map(f))
    }

    /// Texts burnt in at the edit frame `e`: the shot, then the timecode and the frame of the shot.
    fn labels(&self, e: i64) -> (Option<&str>, Option<(String, String)>) {
        let shot = self.shot_at(e);
        let name = shot.filter(|_| self.names).map(|s| s.tag.as_str());
        let tc = self.timecode.then(|| {
            let i = shot.map(|s| &s.item);
            let of = i.map(|i| format!("{} · {} / {}", i.source_at(e), e - i.start + 1, i.len()));
            (asm_timecode(e, self.fps), of.unwrap_or_default())
        });
        (name, tc)
    }

    /// The edit frame `e` as shown in the viewer, whole or cropped, from the image `fr` of its shot; black around it
    /// when the output has another ratio. `cap`: see `Snap::render_as`.
    pub fn image<T: Depth>(&self, e: i64, fr: Option<&Frame>, (ow, oh): (u32, u32), cap: f32) -> Vec<T> {
        let shot = self.shot_at(e);
        let whole = [0.0, 0.0, self.base.0, self.base.1];
        let crop = shot.map_or(self.crop_free, |s| s.crop);
        let to_ratio = matches!(self.crop, Some((CROP_TO_RATIO, ..)));
        let window = if to_ratio { crop } else { whole };
        let clip = shot.and_then(|s| s.clip.as_ref());
        // place of the shot: from its image, else from the size of its media
        let size = clip.and_then(|c| {
            let (w, h) = fr.map(|f| (f.w, f.h)).or(*c.shared.size.lock())?;
            Some((w as f32 * c.par, h as f32))
        });
        let place = shot.zip(size).map(|(s, size)| (s.item.rect_in(self.base, size), size));
        // the renderer places slot B freely in the reference frame: the shot is drawn as B alone
        let snap = Snap {
            tr: [None, clip.map(|c| c.transform.clone())],
            grade: [None, self.grade],
            mode: Mode::B,
            base: self.base,
            slot_b: place.map_or(whole, |p| p.0),
            mask: 0,
            from_b: false,
            tint: [0; 3],
            wipe_pos: None,
            wipe_angle: 0.0,
            opacity: 1.0,
            ov_style: 0,
            diff_gain: 1.0,
            crop: match self.crop {
                Some((CROP_BURN, opacity, color)) => Some((crop, opacity, color)),
                _ => None,
            },
            window: Some(window),
        };
        let black = |w: u32, h: u32| [T::zeroed(), T::zeroed(), T::zeroed(), T::WHITE].repeat((w * h) as usize);
        let (w, h) = fitted((window[2], window[3]), (ow, oh));
        let mut px = snap.render_as(None, fr, w, h, cap).map_or_else(|| black(w, h), |r| r.2);
        let mut shapes: Vec<Shape> = vec![];
        if let (Some(s), Some((r, size))) = (shot, place) {
            let space = ([r[0], r[1]], [r[2] / size.0, r[3] / size.1]);
            shapes.extend(drawn_on(&s.shapes, Self::source_at(s, e)).cloned());
            shapes.iter_mut().for_each(|s| to_edit(s, space));
        }
        shapes.extend(drawn_on(&self.shapes, e).cloned());
        // drawn on one image: no half to sort them by
        shapes.iter_mut().for_each(|s| s.side = 0);
        px = burn(&snap, w, h, px, &shapes, None);
        if (w, h) != (ow, oh) {
            let mut out = black(ow, oh);
            let (x, y, row) = (((ow - w) / 2) as usize, ((oh - h) / 2) as usize, w as usize * 4);
            for (i, line) in px.chunks_exact(row).enumerate() {
                let at = ((y + i) * ow as usize + x) * 4;
                out[at..at + row].copy_from_slice(line);
            }
            px = out;
        }
        let (name, tc) = self.labels(e);
        if let Some(font) = crate::render::font_pub().filter(|_| name.is_some() || tc.is_some()) {
            draw_over(ow, oh, &mut px, |pix| draw_edit_info(pix, font, name, tc.as_ref()));
        }
        px
    }

    /// Pixels of the largest picture, for the images kept in memory.
    fn largest(&self) -> usize {
        let clips = self.shots.values().filter_map(|s| s.clip.as_ref());
        let sizes = clips.filter_map(|c| *c.shared.size.lock()).map(|(w, h)| w as usize * h as usize);
        sizes.max().unwrap_or(1920 * 1080)
    }
}

// ====================================================================== reading

/// Images `wanted` (from 0, in order, forward or backward) of a movie, decoded by a thread of their own; None for those
/// the movie doesn't have. `ahead`: images decoded in advance; backward, as many are kept to be turned around.
fn decode_wanted(
    path: PathBuf,
    info: MovieInfo,
    wanted: Vec<usize>,
    ahead: usize,
    turned: usize,
) -> Receiver<Option<Arc<Frame>>> {
    let (tx, rx) = sync_channel(ahead);
    let frame = {
        let (w, h) = (info.width, info.height);
        move |pixels| Arc::new(Frame { w, h, pixels, alpha_varies: false, baked: false })
    };
    // variable frame rate: a seek could land on another image
    let from = move |i: usize, info: &MovieInfo| if info.vfr { 0 } else { i };
    std::thread::spawn(move || {
        let backward = wanted.len() > 1 && wanted[1] < wanted[0];
        // a count one image too long is common: the last one stands for it, as in the export of a single media
        let close = |last: &Option<(usize, Arc<Frame>)>, w: usize| {
            last.as_ref().filter(|(i, _)| *i <= w && w <= i + 1).map(|l| l.1.clone())
        };
        if !backward {
            let Some(&first) = wanted.first() else { return };
            let (mut k, mut last, mut open) = (0, None, true);
            let _ = crate::movie::decode_from(&path, &info, from(first, &info), |i, px| {
                if i < wanted[k] {
                    // kept only next to the wanted one, in case the movie ends there
                    if i + 1 == wanted[k] {
                        last = Some((i, frame(px)));
                    }
                    return true;
                }
                let f = frame(px);
                last = Some((i, f.clone()));
                k += 1;
                open = tx.send(Some(f)).is_ok();
                open && k < wanted.len()
            });
            for w in &wanted[k..] {
                if !open || tx.send(close(&last, *w)).is_err() {
                    return;
                }
            }
            return;
        }
        let mut k = 0;
        while k < wanted.len() {
            let some: Vec<usize> = wanted[k..].iter().copied().take_while(|w| wanted[k] - w < turned).collect();
            k += some.len();
            let (lo, hi) = (some[some.len() - 1], some[0]);
            let (mut got, mut last) = (HashMap::new(), None);
            let _ = crate::movie::decode_from(&path, &info, from(lo, &info), |i, px| {
                if i >= lo {
                    let f = frame(px);
                    last = Some((i, f.clone()));
                    if some.contains(&i) {
                        got.insert(i, f);
                    }
                }
                i < hi
            });
            for w in some {
                if tx.send(got.remove(&w).or_else(|| close(&last, w))).is_err() {
                    return;
                }
            }
        }
    });
    rx
}

/// Image of an edit frame, on its way.
enum Got {
    /// nothing to show: a hole, a shot without media
    Nothing,
    /// the one before again (slow shot)
    Same,
    Here(Option<Arc<Frame>>),
    Reading(Receiver<Option<Arc<Frame>>>),
}

/// Reads the images of the edit in order.
struct Reader<'a> {
    plan: &'a Plan,
    first: i64,
    part: usize,
    /// movies being decoded, by part: the one shown and the next one
    movies: HashMap<usize, Receiver<Option<Arc<Frame>>>>,
    /// images decoded ahead per movie
    ahead: usize,
    /// part and source frame of the last image asked for
    last: Option<(usize, i64)>,
}

impl<'a> Reader<'a> {
    fn new(plan: &'a Plan) -> Self {
        let first = plan.parts.first().map_or(1, |p| p.from);
        let ahead = read_ahead(plan.largest(), 2, 6);
        Reader { plan, first, part: 0, movies: HashMap::new(), ahead, last: None }
    }

    /// Starts decoding the movie of a part, if it is one.
    fn open(&mut self, k: usize) {
        let Some(p) = self.plan.parts.get(k).filter(|_| !self.movies.contains_key(&k)) else { return };
        let Some(s) = p.id.and_then(|id| self.plan.shots.get(&id)) else { return };
        let Some((c, info)) = s.clip.as_ref().and_then(|c| Some((c, c.shared.movie.clone()?))) else { return };
        let mut wanted: Vec<usize> = (p.from..=p.to).map(|e| (Plan::source_at(s, e) - 1).max(0) as usize).collect();
        wanted.dedup();
        // about 256 MB of images turned around at a time
        let bytes = info.width as usize * info.height as usize * 4;
        let turned = (256_000_000 / bytes.max(1)).clamp(4, 64);
        let rx = decode_wanted(c.shared.seq.movie_path.clone(), info, wanted, self.ahead, turned);
        self.movies.insert(k, rx);
    }

    /// Image `i` of the export.
    fn read(&mut self, i: usize, pool: &rayon::ThreadPool) -> Got {
        let e = self.first + i as i64;
        while self.plan.parts.get(self.part).is_some_and(|p| p.to < e) {
            self.movies.remove(&self.part);
            self.part += 1;
        }
        let k = self.part;
        self.open(k);
        // the next cut won't wait for its movie
        self.open(k + 1);
        let Some(s) = self.plan.shot_at(e) else { return Got::Nothing };
        let Some(c) = &s.clip else { return Got::Nothing };
        let f = Plan::source_at(s, e);
        if self.last == Some((k, f)) {
            return Got::Same;
        }
        self.last = Some((k, f));
        if let Some(rx) = self.movies.get(&k) {
            return Got::Here(rx.recv().ok().flatten());
        }
        let Some(path) = c.shared.seq.frames.get(&f).cloned() else { return Got::Here(None) };
        let (tx, rx) = sync_channel(1);
        let layer = c.layer.clone();
        pool.spawn(move || {
            let _ = tx.send(readers::read_image(&path, layer.as_deref(), false).ok().map(Arc::new));
        });
        Got::Reading(rx)
    }
}

/// Renders and encodes the edit.
pub(super) fn export<T: Depth>(plan: &Plan, job: &Job, size: (u32, u32), args: Vec<String>) -> Result<(), String> {
    let mut reader = Reader::new(plan);
    let first = reader.first;
    let mut last: Option<Arc<Frame>> = None;
    encode(
        job,
        size,
        |threads| read_ahead(plan.largest(), 1, threads),
        args,
        |i, pool| reader.read(i, pool),
        |i, got, pool| {
            match got {
                Got::Nothing => last = None,
                Got::Same => {}
                Got::Here(f) => last = f,
                Got::Reading(rx) => last = rx.recv().ok().flatten(),
            }
            let e = first + i as i64;
            // every frame of a shot should have an image
            if let Some(s) = plan.shot_at(e).filter(|_| last.is_none()) {
                job.lost(&s.name, Plan::source_at(s, e));
            }
            Some(pool.install(|| plan.image::<T>(e, last.as_deref(), size, FULL)))
        },
    )
}

// ====================================================================== window

/// Most frequent size of the shots, half of it, 1080p, custom.
const SIZE_SHOTS: u8 = 0;
const SIZE_HALF: u8 = 1;
const SIZE_1080: u8 = 2;
const SIZE_CUSTOM: u8 = 3;

/// Preview being rendered: what it is of, the image it was made from and the picture.
type Rendered = (String, Option<Arc<Frame>>, egui::ColorImage);

/// Settings of the export window that only an edit has.
pub(super) struct EditWin {
    size_mode: u8,
    names: bool,
    timecode: bool,
    /// last frame of the edit when the window was last drawn
    last: i64,
    task: Option<Task<Rendered>>,
    /// image of the preview and what it is: kept, as one out of the cache is read from disk
    image: Option<(String, Option<Arc<Frame>>)>,
}

impl EditWin {
    pub fn open(app: &App) -> EditWin {
        EditWin {
            size_mode: app.settings.get_i64("export/edit_size_mode", 0).clamp(0, SIZE_CUSTOM as i64) as u8,
            names: app.settings.get_bool("export/burn_shot", true),
            timecode: app.settings.get_bool("export/burn_edit_timecode", false),
            last: app.asm.edit.last(),
            task: None,
            image: None,
        }
    }

    /// Output size chosen, from the size of the shots; None: the one typed.
    pub fn size(&self, app: &App, (nw, nh): (u32, u32), cropping: bool) -> Option<(u32, u32)> {
        match self.size_mode {
            SIZE_SHOTS => Some((nw, nh)),
            SIZE_HALF => Some((nw / 2, nh / 2)),
            SIZE_1080 => Some(size_1080(cropping.then(|| app.crop.aspect()))),
            _ => None,
        }
    }

    pub fn burn_setting(&mut self, ui: &mut Ui) {
        let tr = crate::i18n::tr;
        row(ui, |ui| {
            ui.check(&mut self.names, tr("Shot, département, version, extension"))
                .tip(tr("Le nom du shot affiché, en haut à gauche : il change à chaque coupe"));
        });
        row(ui, |ui| {
            ui.check(&mut self.timecode, tr("Timecode"))
                .tip(tr("En haut à droite : timecode du montage, puis frame du shot et position dans le shot"));
        });
    }
}

/// 1080p: 1920 × 1080, or the largest size of a crop ratio inside it (inside 1080 × 1920 for an upright one).
fn size_1080(crop: Option<f32>) -> (u32, u32) {
    match crop {
        Some(a) if a < 1.0 => fitted((a, 1.0), (1080, 1920)),
        Some(a) => fitted((a, 1.0), (1920, 1080)),
        None => (1920, 1080),
    }
}

/// Most frequent size of the shots; cropped to the ratio of the crop mask, its frame at that scale.
pub(super) fn native_size(app: &App, cropping: bool) -> (u32, u32) {
    let (size, _) = app.asm_frequent_size();
    if !cropping {
        return size;
    }
    let (bw, bh) = app.asm.base_size();
    let r = crop_rect((bw, bh), app.crop.aspect(), [0.0, 0.0, 1.0]);
    let k = (size.0 as f32 / bw).min(size.1 as f32 / bh);
    ((r[2] * k).round().max(1.0) as u32, (r[3] * k).round().max(1.0) as u32)
}

/// "<project>_edit".
pub(super) fn default_name(app: &App) -> String {
    let project = app.projects.active().map(|p| p.name.trim().to_string()).unwrap_or_default();
    let safe = |c: char| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c };
    let project: String = project.chars().map(safe).collect();
    if project.is_empty() {
        "edit".into()
    } else {
        format!("{project}_edit")
    }
}

/// The edit can change while the window is open: the range stays inside, and still goes to the end if it did.
pub(super) fn follow(app: &App, w: &mut ExportWin) {
    let last = app.asm.edit.last();
    let Some(e) = w.edit.as_mut().filter(|e| e.last != last) else { return };
    let to_end = w.r_out >= std::mem::replace(&mut e.last, last);
    w.r_out = if to_end { last } else { w.r_out.min(last) };
    w.r_in = w.r_in.min(w.r_out);
    w.preview_f = w.preview_f.min(last);
}

fn options(w: &ExportWin) -> PlanOptions {
    let e = w.edit.as_ref();
    PlanOptions {
        annotations: w.burn_annot,
        grade: w.apply_cc,
        crop: w.crop_mode(),
        names: e.is_some_and(|e| e.names),
        timecode: e.is_some_and(|e| e.timecode),
        fps: w.fps,
    }
}

/// The range chosen, to export; the settings are kept for the next time.
pub(super) fn source(app: &mut App, w: &ExportWin) -> Source {
    if let Some(e) = &w.edit {
        app.settings.set("export/edit_size_mode", e.size_mode as i64);
        app.settings.set("export/burn_shot", e.names);
        app.settings.set("export/burn_edit_timecode", e.timecode);
        app.settings.save();
    }
    Source::Edit(Box::new(app.asm_plan(w.r_in, w.r_out, options(w))))
}

pub(super) fn size_setting(app: &App, w: &mut ExportWin, ui: &mut Ui) {
    let tr = crate::i18n::tr;
    let (nw, nh) = w.base_size(app);
    let cropping = w.cropping(app);
    let (_, same) = app.asm_frequent_size();
    let (fw, fh) = size_1080(cropping.then(|| app.crop.aspect()));
    let names = [
        if same {
            crate::tf!("Celle des shots ({nw}×{nh})", "Size of the shots ({nw}×{nh})")
        } else {
            crate::tf!("La plus fréquente des shots ({nw}×{nh})", "Most frequent size of the shots ({nw}×{nh})")
        },
        crate::tf!("Moitié ({}×{})", "Half ({}×{})", nw / 2, nh / 2),
        format!("1080p ({fw}×{fh})"),
        tr("Personnalisée").to_string(),
    ];
    let Some(e) = &mut w.edit else { return };
    let list = theme::combo("exp_edit_size").selected_text(names[e.size_mode.min(SIZE_CUSTOM) as usize].clone());
    list.width(ui.available_width()).show_ui(ui, |ui| {
        for (i, n) in names.iter().enumerate() {
            ui.selectable_value(&mut e.size_mode, i as u8, n.as_str());
        }
    });
    if e.size_mode == SIZE_CUSTOM {
        custom_size(w, (nw, nh), ui);
    }
    if !same {
        theme::hint(ui, tr("Les shots d'une autre taille sont ajustés au cadre, sans déformation."));
    }
}

/// What to know before the export starts.
pub(super) fn warnings(app: &App, ui: &mut Ui) {
    let bad = app.asm_unreadable();
    if !bad.is_empty() {
        let l = bad.join(", ");
        let t = crate::tf!("Média illisible, noir dans la vidéo : {l}", "Unreadable media, black in the movie: {l}");
        crate::settings_ui::note(ui, t, theme::WARN);
    }
}

/// Preview of the edit frame chosen, read and rendered in the background like the export.
pub(super) fn preview(app: &mut App, w: &mut ExportWin, ui: &mut Ui, pw: f32, ph: f32) {
    let (ow, oh) = w.out_size(app);
    let (rect, _) = ui.allocate_exact_size(vec2(pw, ph), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, Color32::from_gray(0x0a));
    let done = w.edit.as_ref().and_then(|e| e.task.as_ref()).and_then(|t| t.poll());
    if let Some(done) = done {
        if let Some(e) = &mut w.edit {
            e.task = None;
        }
        // a preview that failed (panic) isn't tried again
        if let Some((of, image, ci)) = done {
            if let Some(e) = &mut w.edit {
                e.image = Some((of, image));
            }
            set_preview(w, ui, ci);
        }
    }
    let f = w.preview_f;
    let plan = app.asm_plan(f, f, options(w));
    let fit = (pw / ow as f32).min(ph / oh as f32);
    // small, in the proportions of the output
    let tw = ((ow as f32 * fit * 1.25) as u32).clamp(64, ow.max(64));
    let th = ((tw as f32 * oh as f32 / ow as f32).round() as u32).max(16);
    // the image it needs, then everything else the picture depends on
    let shot = plan.shot_at(f);
    let clip = shot.and_then(|s| s.clip.as_ref());
    let of = format!("{:?}", clip.map(|c| (c.shared.uid, &c.layer, shot.map(|s| Plan::source_at(s, f)))));
    let look = shot.map(|s| (&s.item, &s.tag, s.crop, &s.shapes, clip.map(|c| (Arc::as_ptr(&c.transform), c.par))));
    let drawn: Vec<&Shape> = drawn_on(&plan.shapes, f).collect();
    let key = format!("{of}|{look:?}|{drawn:?}|{:?}|{:?}|{:?}", plan.base, plan.grade, plan.crop);
    let key = format!("{key}|{:?}|{tw}x{th}|{ow}x{oh}", plan.labels(f));
    let Some(e) = &mut w.edit else { return };
    if key != w.preview_key && e.task.is_none() {
        w.preview_key = key;
        let kept = e.image.as_ref().filter(|(o, i)| *o == of && i.is_some()).map(|i| i.1.clone());
        let source = match kept {
            Some(_) => FrameSource::Nothing,
            None => app.asm_source(f).unwrap_or(FrameSource::Nothing),
        };
        e.task = Some(Task::spawn(ui.ctx(), 1, move |_| {
            let image = kept.unwrap_or_else(|| source.read());
            let px = plan.image::<u8>(f, image.as_deref(), (tw, th), 2.0);
            (of, image, egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &px))
        }));
    }
    draw_preview(w, ui, rect);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Media, Place};
    use crate::perf::headless::Headless;
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(30);

    /// Three sequences of ten images: the red of each tells its frame, the blue its shot. The last one is larger and
    /// square.
    fn edit(tag: &str) -> (Headless, PathBuf) {
        let d = std::env::temp_dir().join(format!("checkmate_export_edit_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let mut media = vec![];
        for (i, (w, h)) in [(64, 36), (64, 36), (72, 72)].into_iter().enumerate() {
            let dir = d.join(format!("s{i}"));
            std::fs::create_dir_all(&dir).unwrap();
            for f in 1..=10u8 {
                let c = image::Rgb([f * 20, 0, 50 + i as u8 * 50]);
                image::RgbImage::from_pixel(w, h, c)
                    .save(dir.join(format!("s{i}.{:04}.png", 1000 + f as u32)))
                    .unwrap();
            }
            media.push(Media::File(dir.join(format!("s{i}.1001.png"))));
        }
        let mut h = Headless::new(None);
        h.app.set_assemble(true);
        h.app.asm_add(media, Place::End);
        assert!(h.until(WAIT, |a| a.asm.edit.items.len() == 3 && !a.asm.is_loading()));
        (h, d)
    }
    fn plan(h: &mut Headless, names: bool, crop: u8) -> Plan {
        let o = PlanOptions { annotations: true, grade: false, crop, names, timecode: names, fps: 25.0 };
        let last = h.app.asm.edit.last();
        h.app.asm_plan(1, last, o)
    }
    /// Every image of the plan, read and rendered as the export does.
    fn images(p: &Plan, size: (u32, u32)) -> Vec<Vec<u8>> {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build().unwrap();
        let mut r = Reader::new(p);
        let (mut last, mut out) = (None, vec![]);
        for e in 1..=p.parts.last().unwrap().to {
            match r.read(e as usize - 1, &pool) {
                Got::Nothing => last = None,
                Got::Same => {}
                Got::Here(f) => last = f,
                Got::Reading(rx) => last = rx.recv().unwrap(),
            }
            out.push(p.image::<u8>(e, last.as_deref(), size, FULL));
        }
        out
    }
    /// (shot, frame) told by a pixel; None: black.
    fn told(px: &[u8], w: u32, x: u32, y: u32) -> Option<(i64, i64)> {
        let c = &px[((y * w + x) * 4) as usize..][..4];
        let near = |v: u8, step: f32| (v as f32 / step).round() as i64;
        (c[2] > 20).then(|| (near(c[2], 50.0) - 1, 1000 + near(c[0], 20.0)))
    }

    /// Cut, slip, speed, reverse, gap and overlap: the frames Assemble plays, one by one.
    #[test]
    fn exports_what_the_timeline_plays() {
        let (mut h, d) = edit("order");
        let ids: Vec<u64> = h.app.asm.edit.items.iter().map(|i| i.id).collect();
        h.app.asm_edit(|e| {
            e.set_cut(ids[0], 1003, 1006, false);
            e.get_mut(ids[0]).unwrap().set_slip(1);
            // the second one in reverse, twice slower, then hidden by the third one
            e.set_cut(ids[1], 1002, 1006, false);
            e.set_speed(ids[1], -50.0);
            e.move_to(ids[1], 7);
            e.set_speed(ids[2], 300.0);
            e.move_to(ids[2], 14);
        });
        let p = plan(&mut h, false, CROP_IGNORE);
        let got: Vec<_> = images(&p, (64, 36)).iter().map(|i| told(i, 64, 32, 18)).collect();
        let on = |s: i64, f: &[i64]| f.iter().map(|f| Some((s, 1000 + f))).collect::<Vec<_>>();
        let expected = [on(0, &[4, 5, 6, 7]), vec![None; 2], on(1, &[6, 6, 5, 5, 4, 4, 3]), on(2, &[1, 4, 7])].concat();
        assert_eq!(got, expected);
        // the same as the player shows
        for (e, x) in expected.iter().enumerate() {
            h.app.set_pos(e as i64 + 1);
            assert_eq!(h.app.a.is_some().then_some(h.app.play.frame), x.map(|x| x.1), "at {}", e + 1);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Another size or ratio is fitted, and the position of a shot is the same at any output size.
    #[test]
    fn shots_keep_their_place_at_any_size() {
        let (mut h, d) = edit("place");
        assert_eq!(h.app.asm_frequent_size(), ((64, 36), false));
        let id = h.app.asm.edit.items[0].id;
        h.app.asm_edit(|e| {
            let i = e.get_mut(id).unwrap();
            // a quarter of the frame, in its right half
            (i.scale, i.pos) = (50.0, [16.0, 0.0]);
        });
        let p = plan(&mut h, false, CROP_IGNORE);
        for (k, extra) in [(1, 0), (2, 0), (4, 0), (2, 20)] {
            // `extra`: a taller output, black above and under
            let (w, hh) = (64 * k, 36 * k + 2 * extra);
            let all = images(&p, (w, hh));
            let at = |e: usize, x: u32, y: u32| told(&all[e], w, x * k, y * k + extra).map(|t| t.0);
            assert_eq!([at(0, 8, 18), at(0, 40, 18), at(0, 58, 18), at(0, 48, 4)], [None, Some(0), Some(0), None]);
            // square in a wide frame: black on both sides
            assert_eq!([at(25, 4, 18), at(25, 32, 18), at(25, 60, 18)], [None, Some(2), None]);
            if extra > 0 {
                assert_eq!([told(&all[15], w, w / 2, extra / 2), told(&all[15], w, w / 2, hh - 5)], [None; 2]);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sizes_offered() {
        assert_eq!(size_1080(None), (1920, 1080));
        assert_eq!(size_1080(Some(16.0 / 9.0)), (1920, 1080));
        assert_eq!(size_1080(Some(9.0 / 16.0)), (1080, 1920));
        assert_eq!(size_1080(Some(1.0)), (1080, 1080));
        assert_eq!(size_1080(Some(0.8)), (1080, 1350));
        assert_eq!(size_1080(Some(2.39)), (1920, 803));
        assert_eq!(fitted((2048.0, 858.0), (1920, 804)), (1920, 804));
        assert_eq!(fitted((2048.0, 858.0), (1920, 1080)), (1920, 804));
        // cropped to a square: the full height of the most frequent size
        let (mut h, d) = edit("sizes");
        h.app.crop.ratio = 2;
        assert_eq!(native_size(&h.app, false), (64, 36));
        assert_eq!(native_size(&h.app, true), (36, 36));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The burn-ins follow the shots; a gap only has the timecode of the edit.
    #[test]
    fn burnt_in_texts_change_at_the_cuts() {
        let (mut h, d) = edit("labels");
        let id = h.app.asm.edit.items[2].id;
        h.app.asm_edit(|e| {
            e.items[1].source = crate::edit::Source {
                shot: "demo_0010".into(),
                dept: "compositing".into(),
                number: 12,
                ..e.items[1].source.clone()
            };
            e.move_to(id, 27);
        });
        let p = plan(&mut h, true, CROP_IGNORE);
        let text = |e: i64| {
            let (name, tc) = p.labels(e);
            (name.map(String::from), tc.unwrap())
        };
        assert_eq!(text(11).0.as_deref(), Some("demo_0010 · compositing · v012 · PNG"));
        assert_eq!(text(13).1, ("00:00:00:12".to_string(), "1003 · 3 / 10".to_string()));
        assert_eq!(text(26), (None, ("00:00:01:00".into(), String::new())));
        assert_ne!(text(10).0, text(11).0);
        // drawn on the image, at the top only
        let img = &images(&p, (640, 360))[10];
        let differs = |y: u32| (0..640).any(|x| told(img, 640, x, y) != Some((1, 1001)));
        assert!(differs(12) && !differs(300));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Movies, forward and backward, faster and slower, cut in the middle: the right images. Needs ffmpeg.
    #[test]
    fn reads_movies_both_ways() {
        let d = std::env::temp_dir().join(format!("checkmate_export_edit_movie_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mov = d.join("m.mp4");
        // luma = image number, distant keyframes
        let ok = crate::movie::command_pub("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i"])
            .arg("color=black:size=64x64:rate=25:duration=6,format=yuv420p,geq=lum='16+N':cb=128:cr=128")
            .args(["-c:v", "libx264", "-qp", "0", "-g", "100", "-y"])
            .arg(&mov)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return;
        }
        let info = crate::movie::probe(&mov).unwrap();
        let read = |wanted: Vec<usize>, turned: usize| -> Vec<Option<usize>> {
            let rx = decode_wanted(mov.clone(), info.clone(), wanted, 2, turned);
            let luma = |f: Arc<Frame>| Some((f.pixel(32, 32)[0] * 219.0).round() as usize);
            rx.iter().map(|f| f.and_then(luma)).collect()
        };
        for wanted in [vec![0, 1, 2], vec![40, 41, 42, 43], (10..140).step_by(7).collect(), vec![149], vec![77]] {
            assert_eq!(read(wanted.clone(), 8), wanted.iter().map(|w| Some(*w)).collect::<Vec<_>>());
            let back: Vec<usize> = wanted.into_iter().rev().collect();
            assert_eq!(read(back.clone(), 8), back.iter().map(|w| Some(*w)).collect::<Vec<_>>());
        }
        // past the end: the last image once, then nothing
        assert_eq!(read(vec![148, 149, 150, 151], 8), [Some(148), Some(149), Some(149), None]);
        assert_eq!(read(vec![151, 150, 149, 148], 8), [None, Some(149), Some(149), Some(148)]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The whole way to the file, with an unreadable image named with its shot, and the edit changed meanwhile.
    #[test]
    fn exports_a_movie_of_the_edit() {
        if crate::movie::tool("ffmpeg").is_none() {
            return;
        }
        let (mut h, d) = edit("file");
        let id = h.app.asm.edit.items[1].id;
        h.app.asm_edit(|e| e.move_to(id, 12));
        std::fs::remove_file(d.join("s0/s0.1004.png")).unwrap();
        std::fs::write(d.join("s2/s2.1009.png"), "no image").unwrap();
        let out = d.join("edit.mp4");
        let mut w = ExportWin::open(&h.app);
        assert_eq!((w.r_in, w.r_out, w.audio_clip(&h.app)), (1, 30, None));
        assert!(PathBuf::from(&w.out).file_stem().is_some_and(|n| n == "edit"), "{}", w.out);
        // whatever the settings were
        w.format = 0;
        w.edit.as_mut().unwrap().size_mode = SIZE_SHOTS;
        w.out = out.to_string_lossy().to_string();
        start(&mut h.app, &mut w);
        h.app.asm_edit(|e| e.items.clear());
        let job = w.job.clone().unwrap();
        while !job.finished.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(*job.error.lock().unwrap(), None);
        let bad = job.bad.lock().unwrap().clone();
        assert_eq!(bad.iter().map(|b| b.1.clone()).collect::<Vec<_>>(), [vec![1004], vec![1009]]);
        assert!(bad[0].0.contains("s0") && bad[1].0.contains("s2"), "{bad:?}");
        let info = crate::movie::probe(&out).unwrap();
        assert_eq!((info.width, info.height, info.count, info.audio.is_some()), (64, 36, 30, false));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The window: preview made in the background, range that follows the edit, no A / B choice left over.
    #[test]
    fn window_follows_the_edit() {
        let (mut h, d) = edit("window");
        h.app.export_win = Some(ExportWin::open(&h.app));
        let shown = |a: &App| a.export_win.as_ref().is_some_and(|w| w.preview.is_some());
        assert!(h.until(WAIT, shown), "no preview");
        let id = h.app.asm.edit.items[2].id;
        h.app.asm_remove(&[id], false);
        h.frame();
        let w = h.app.export_win.as_ref().unwrap();
        assert_eq!((w.r_in, w.r_out), (1, 20));
        // Compare has its own
        h.app.set_assemble(false);
        h.frame();
        assert!(h.app.export_win.as_ref().unwrap().edit.is_none());
        h.app.set_assemble(true);
        h.frame();
        assert!(h.app.export_win.as_ref().unwrap().edit.is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Drawings of a version follow its picture; those of the edit are in the frame of the edit. The crop mask is
    /// placed per shot.
    #[test]
    fn drawings_and_crop_mask_are_placed() {
        let (mut h, d) = edit("drawn");
        let (id, path) = (h.app.asm.edit.items[0].id, h.app.asm.edit.items[0].source.path.clone());
        h.app.asm_edit(|e| (e.items[0].scale, e.items[0].pos) = (50.0, [16.0, 0.0]));
        let shape = |a: [f32; 2], b: [f32; 2]| Shape {
            kind: "rect".into(),
            pts: vec![a, b],
            color: "#00ff00".into(),
            width: 2.0,
            text: None,
            size: None,
            side: 0,
        };
        h.app.store.notes(&path).add(1002, shape([0.0, 0.0], [64.0, 36.0]));
        let p = plan(&mut h, false, CROP_IGNORE);
        let img = &images(&p, (64, 36))[1];
        let green = |img: &[u8], w: u32, x: u32, y: u32| img[((y * w + x) * 4 + 1) as usize] > 200;
        // around the picture, scaled to half and moved to the right
        assert!(green(img, 64, 32, 18) && green(img, 64, 48, 9) && !green(img, 64, 0, 18) && !green(img, 64, 48, 18));
        // cropped to a square on the right, a placement saved for a shot that isn't shown
        h.app.set_pos(15);
        h.frame();
        h.app.crop.on = true;
        h.app.crop.ratio = 2;
        let key = crate::app::crop_shot_key(h.app.asm_clip(id).unwrap());
        h.app.settings.set("crop/offsets", serde_json::json!({ key: { "1:1": [1.0, 0.0, 1.0] } }));
        let p = plan(&mut h, false, CROP_TO_RATIO);
        assert_eq!((p.shots[&id].crop[0], p.crop_free[0]), (28.0, 14.0));
        let img = &images(&p, (36, 36))[0];
        assert_eq!([told(img, 36, 2, 18).map(|t| t.0), told(img, 36, 20, 18).map(|t| t.0)], [None, Some(0)]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
