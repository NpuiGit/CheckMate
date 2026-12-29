//! In-memory cache of decoded frames (half floats for EXR, 8-bit for JPG / video).
//! Color conversion happens on the GPU: changing input, view or display reloads nothing.
//!
//! - N low-priority decoding threads (the interface comes first), prioritized queue: current frame then next.
//! - Memory budget, eviction of inactive clips then LRU.

use crate::color::Baker;
use crate::movie::{self, MovieInfo, Stop};
use crate::readers::{self, Frame, Pixels, Yuv};
use crate::scanner::{SeqKind, Sequence};
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

static NEXT_UID: AtomicU64 = AtomicU64::new(1);

/// Part of a clip useful to the loading threads.
pub struct ClipShared {
    pub uid: u64,
    pub seq: Arc<Sequence>,
    pub movie: Option<MovieInfo>,
    errors: Mutex<HashMap<i64, String>>,
    /// images whose file couldn't be read (server out of reach…): when to try again
    retries: Mutex<Retries>,
    pub size: Mutex<Option<(u32, u32)>>,
    pub movie_count: AtomicUsize,
    /// movie that ends well before its announced length, with an error: message to show
    pub damaged: Mutex<Option<String>>,
    /// movie: approximate images shown while the playhead moves fast (`FrameCache::peek`)
    peek: Mutex<Peek>,
}

/// Files that couldn't be read. Their images stay in error until a read succeeds, so that playback goes on over them
/// instead of waiting for a server that doesn't answer.
#[derive(Default)]
struct Retries {
    /// failed attempts and time of the next one, per image
    at: HashMap<i64, (u32, Instant)>,
    /// last time the interface was told to ask for them again
    asked: Option<Instant>,
}

/// Delay before reading a file again, after `n` failed attempts: 2 s, 4 s, 8 s… 30 s.
fn retry_delay(n: u32) -> Duration {
    Duration::from_secs((1u64 << n.clamp(1, 5)).min(30))
}
/// An image to read again may be out of the part being cached: asked for no more often than this.
const ASK_AGAIN: Duration = Duration::from_secs(5);

/// Images shown while dragging along a movie, one request at a time: a new position waits for the one being decoded
/// (it shows), and replaces the positions still waiting. Per slot: A and B can share the clip at two places.
#[derive(Default)]
struct Peek {
    want: [Option<i64>; 2],
    image: [Option<Arc<Frame>>; 2],
    /// decode in progress
    stop: Option<Arc<Stop>>,
}

impl ClipShared {
    pub fn new(seq: Arc<Sequence>, movie: Option<MovieInfo>) -> Arc<Self> {
        let count = movie.as_ref().map(|m| m.count.max(1)).unwrap_or(0);
        let size = movie.as_ref().map(|m| (m.width, m.height));
        Arc::new(ClipShared {
            uid: NEXT_UID.fetch_add(1, Ordering::Relaxed),
            seq,
            movie,
            errors: Mutex::new(HashMap::new()),
            retries: Default::default(),
            size: Mutex::new(size),
            movie_count: AtomicUsize::new(count),
            damaged: Mutex::new(None),
            peek: Default::default(),
        })
    }
    /// Approximate image of a slot (0 A, 1 B): the last keyframe decoded while dragging, never the exact image.
    pub fn peeked(&self, slot: usize) -> Option<Arc<Frame>> {
        self.peek.lock().image[slot].clone()
    }
    /// The exact image is there: the approximate one is no longer needed.
    pub fn end_peek(&self, slot: usize) {
        let mut p = self.peek.lock();
        (p.want[slot], p.image[slot]) = (None, None);
    }
    /// A keyframe is being decoded or waits to be.
    pub fn peeking(&self) -> bool {
        self.peek.lock().stop.is_some()
    }
    pub fn is_movie(&self) -> bool {
        self.seq.kind == SeqKind::Movie
    }
    pub fn first(&self) -> i64 {
        if self.is_movie() {
            1
        } else {
            self.seq.first()
        }
    }
    pub fn last(&self) -> i64 {
        if self.is_movie() {
            self.movie_count.load(Ordering::Relaxed).max(1) as i64
        } else {
            self.seq.last()
        }
    }
    /// still image: a single image (not a movie)
    pub fn is_still(&self) -> bool {
        !self.is_movie() && self.seq.frames.len() == 1
    }
    /// frame actually read: a still image serves for every frame
    pub fn map(&self, f: i64) -> i64 {
        if self.is_still() {
            self.first()
        } else {
            f
        }
    }
    /// readable frame (present and not empty)
    pub fn has(&self, f: i64) -> bool {
        if self.is_movie() {
            return f >= self.first() && f <= self.last();
        }
        self.seq.frames.contains_key(&f) && !self.seq.empty_files.contains(&f)
    }
    pub fn bad_frames(&self) -> Vec<i64> {
        let mut v = if self.is_movie() { vec![] } else { self.seq.bad_frames() };
        v.extend(self.errors.lock().keys().copied());
        v.sort_unstable();
        v.dedup();
        v
    }
    /// Movie that gave no image at all (or no ffmpeg): why.
    pub fn movie_error(&self) -> Option<String> {
        self.errors.lock().values().next().filter(|_| self.is_movie()).cloned()
    }
    pub fn error(&self, f: i64) -> Option<String> {
        self.errors.lock().get(&f).cloned()
    }
    /// Image `f` failed: true the first time. `again`: its file couldn't be read, worth another try later.
    fn fail(&self, f: i64, why: String, again: bool) -> bool {
        let mut r = self.retries.lock();
        if again {
            let n = r.at.get(&f).map_or(1, |x| x.0 + 1);
            r.at.insert(f, (n, Instant::now() + retry_delay(n)));
        } else {
            r.at.remove(&f);
        }
        self.errors.lock().insert(f, why).is_none()
    }
    /// Image `f` is there: true if it had failed before.
    fn recover(&self, f: i64) -> bool {
        let failed = self.errors.lock().remove(&f).is_some();
        if failed {
            self.retries.lock().at.remove(&f);
        }
        failed
    }
    /// Image `f` failed, and it isn't time to read it again.
    fn given_up(&self, f: i64) -> bool {
        // one lock at a time: `fail` takes them in the other order
        let failed = self.errors.lock().contains_key(&f);
        failed && self.retries.lock().at.get(&f).is_none_or(|(_, at)| *at > Instant::now())
    }
    /// Time before images that couldn't be read are to be asked for again (`FrameCache::request`), zero: now. None:
    /// no such image.
    pub fn retry_in(&self) -> Option<Duration> {
        let mut r = self.retries.lock();
        let next = r.at.values().map(|(_, at)| *at).min()?;
        let next = r.asked.map_or(next, |t| next.max(t + ASK_AGAIN));
        let wait = next.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            r.asked = Some(Instant::now());
        }
        Some(wait)
    }
}

pub type LayerKey = u64;
pub fn layer_key(layer: Option<&str>) -> LayerKey {
    match layer {
        None => 0,
        Some(s) => {
            let mut h: u64 = 1469598103934665603;
            for b in s.bytes() {
                h = (h ^ b as u64).wrapping_mul(1099511628211);
            }
            h | 1
        }
    }
}

type Key = (u64, LayerKey, i64);

/// Cached variant of a clip: AOV, and in 8-bit mode the color conversion applied on load.
#[derive(Clone, Default)]
pub struct Variant {
    pub layer: Option<String>,
    pub bake: Option<Arc<Baker>>,
    /// Cryptomatte selection decoded into the frame (in its view, or on another layer of the file)
    pub crypto: Option<Arc<crate::cryptomatte::Look>>,
}
impl Variant {
    pub fn key(&self) -> LayerKey {
        layer_key(self.layer.as_deref())
            ^ self.bake.as_ref().map(|b| b.id.rotate_left(17)).unwrap_or(0)
            ^ self.crypto.as_ref().map(|l| l.key()).unwrap_or(0)
    }
}

#[derive(Clone)]
pub struct Request {
    pub clip: Arc<ClipShared>,
    pub var: Variant,
    pub offset: i64,
}

/// Images of a clip wanted one after the other, in playing order (`FrameCache::request_spans`).
pub struct Span {
    pub clip: Arc<ClipShared>,
    pub var: Variant,
    /// for a movie, every image from the first to the last, whatever the speed: they are all decoded
    pub frames: Vec<i64>,
    /// `frames` go down: playback in reverse, or a shot in reverse
    pub back: bool,
}

#[derive(Clone)]
struct Job {
    clip: Arc<ClipShared>,
    var: Variant,
    frame: i64,
}

pub enum CacheEvent {
    #[allow(dead_code)] // (clip, image): not yet read by the interface
    Ready(u64, i64),
    Failed(u64, i64),
    /// (clip, image): read at last, after a failure
    Recovered(u64, i64),
}

struct Store {
    map: HashMap<Key, (Arc<Frame>, u64)>,
    tick: u64,
    used: usize,
    /// cache size set by the user
    budget: usize,
    /// size actually allowed now: the budget, less the memory used outside the cache (`extra`: sound tracks),
    /// and less what the machine lacks to keep a margin of free memory (other applications, Windows)
    limit: usize,
    /// memory used outside the cache that counts against the budget (decoded sound tracks)
    extra: usize,
    /// last `limit` update
    limit_at: Instant,
    queue: VecDeque<Job>,
    inflight: HashSet<Key>,
    protect: HashSet<u64>,
    /// size of an image, per clip and variant
    frame_bytes: HashMap<(u64, LayerKey), usize>,
    /// movies: wanted images around the playhead (evicted last)
    want: HashMap<u64, MovieWindow>,
    /// images wanted one shot after the other (`request_spans`), with their distance from the playhead: the others are
    /// evicted first, then the farthest
    wanted: Option<HashMap<Key, u32>>,
    /// last request was for reverse playback
    rev: bool,
    /// working memory of decodes in progress (file read + planes + image), estimated
    reserved: usize,
    stats: VecDeque<(Instant, u64, f64)>,
    /// clips dropped (media replaced): a decode still running for them inserts nothing more
    dropped: HashSet<u64>,
    stop: bool,
}

impl Store {
    /// Size of an image of a clip; for a variant not decoded yet, the largest one of its other variants.
    fn image_bytes(&self, uid: u64, var: LayerKey) -> Option<usize> {
        let known = self.frame_bytes.get(&(uid, var)).copied();
        known.or_else(|| self.frame_bytes.iter().filter(|(k, _)| k.0 == uid).map(|(_, &b)| b).max())
    }
}

struct Inner {
    store: Mutex<Store>,
    cv: Condvar,
    events: crossbeam_channel::Sender<CacheEvent>,
    /// called when a frame is ready (the interface redraws)
    wake: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    ui_active_until: Mutex<Instant>,
    movies: Mutex<HashMap<(u64, LayerKey), MovieJob>>,
}

/// Movie decode in progress: image ranges [start, end] (1-based) decoded one after the other, the one being
/// decoded and the position reached in it.
struct MovieJob {
    stop: Arc<Stop>,
    segs: Vec<(i64, i64)>,
    seg: Arc<AtomicUsize>,
    pos: Arc<AtomicU64>,
    rate: Arc<Mutex<Rate>>,
}

/// Decoding speed of a movie, over the images output since the first one (starting ffmpeg isn't counted).
#[derive(Default)]
struct Rate {
    first: Option<Instant>,
    images: u32,
}

impl Rate {
    fn add(&mut self) {
        self.first.get_or_insert_with(Instant::now);
        self.images += 1;
    }
    /// images/s; a cautious guess for the first images
    fn get(&self) -> f64 {
        match self.first {
            Some(t) if self.images > 8 => (self.images - 1) as f64 / t.elapsed().as_secs_f64().max(1e-3),
            _ => 60.0,
        }
    }
}

/// Waiting this long (s) for the running decode to reach an image is no worse than starting ffmpeg there.
const SOON_S: f64 = 0.35;

/// Movies of an edit decoded at the same time (`request_spans`): the current one and the next one.
const MOVIES_AT_ONCE: usize = 2;

/// Images of a movie the cache can keep: an equal share of the budget, or a number already counted.
enum Room {
    Share(usize),
    Images(i64),
}

/// Cached images in a row worth a seek rather than decoding them again.
const MIN_HOLE: i64 = 48;

impl MovieJob {
    /// The decode will still output image `f` (not passed yet).
    fn covers(&self, f: i64) -> bool {
        let (cur, pos) = (self.seg.load(Ordering::Relaxed), self.pos.load(Ordering::Relaxed) as i64);
        !self.stop.stopped()
            && self
                .segs
                .iter()
                .enumerate()
                .any(|(i, &(a, b))| a <= f && f <= b && (i > cur || (i == cur && pos <= f + 1)))
    }

    /// Seconds before the decode outputs image `f`, at its current speed (`last`: last image of the movie); None if
    /// it won't.
    fn eta(&self, f: i64, last: i64) -> Option<f64> {
        if !self.covers(f) {
            return None;
        }
        let (cur, pos) = (self.seg.load(Ordering::Relaxed), self.pos.load(Ordering::Relaxed) as i64);
        let mut n = 0;
        for (i, &(a, b)) in self.segs.iter().enumerate().skip(cur) {
            let a = if i == cur { pos.max(a) } else { a };
            if f >= a - 1 && f <= b {
                n += (f - a).max(0);
                break;
            }
            n += (b.min(last) - a + 1).max(0);
        }
        Some(n as f64 / self.rate.lock().get().max(0.1))
    }
}

/// Movie images wanted around the playhead: `len` images from `from`, inside the play range `lo..=hi` (in and
/// out points), going on from `lo` after `hi` like looped playback: the start of the range is in memory when
/// playback loops back to it. In reverse (`rev`), the same towards `lo`, then from `hi`.
#[derive(Clone, Copy, Debug)]
struct MovieWindow {
    from: i64,
    lo: i64,
    hi: i64,
    len: i64,
    rev: bool,
}

impl MovieWindow {
    /// Distance in images from the playhead along the loop; None outside the window.
    fn dist(&self, f: i64) -> Option<i64> {
        if f < self.lo || f > self.hi {
            return None;
        }
        let d = match self.rev {
            false if f >= self.from => f - self.from,
            false => self.hi - self.from + 1 + f - self.lo,
            true if f <= self.from => self.from - f,
            true => self.from - self.lo + 1 + self.hi - f,
        };
        (d < self.len).then_some(d)
    }

    /// Image at distance `d` from the playhead along the loop.
    fn at(&self, d: i64) -> i64 {
        let n = self.hi - self.lo + 1;
        let f = if self.rev { self.from - d } else { self.from + d };
        match f {
            f if f > self.hi => f - n,
            f if f < self.lo => f + n,
            f => f,
        }
    }
}

pub struct FrameCache {
    inner: Arc<Inner>,
    pub n_workers: usize,
    pub events: crossbeam_channel::Receiver<CacheEvent>,
}

#[cfg(windows)]
fn memory_status() -> Option<windows_sys::Win32::System::SystemInformation::MEMORYSTATUSEX> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let size = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    let mut m = MEMORYSTATUSEX { dwLength: size, ..Default::default() };
    // SAFETY: `m` is a valid structure for the call to fill, with its size set as required
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m)
}

pub fn total_ram_mb() -> u64 {
    #[cfg(windows)]
    {
        memory_status().map(|m| m.ullTotalPhys >> 20).unwrap_or(16384)
    }
    #[cfg(not(windows))]
    {
        std::fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|s| {
                s.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok())
            })
            .map(|kb| kb / 1024)
            .unwrap_or(16384)
    }
}

pub fn lower_thread_priority() {
    #[cfg(windows)]
    // SAFETY: the pseudo-handle of the current thread is always valid
    unsafe {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

impl FrameCache {
    pub fn new(budget_mb: u64) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let n = cores.clamp(2, 16);
        let inner = Arc::new(Inner {
            store: Mutex::new(Store {
                map: HashMap::new(),
                tick: 0,
                used: 0,
                budget: (budget_mb as usize) << 20,
                limit: (budget_mb as usize) << 20,
                extra: 0,
                limit_at: Instant::now() - Duration::from_secs(10),
                queue: VecDeque::new(),
                inflight: HashSet::new(),
                protect: HashSet::new(),
                frame_bytes: HashMap::new(),
                want: HashMap::new(),
                wanted: None,
                rev: false,
                reserved: 0,
                stats: VecDeque::new(),
                dropped: HashSet::new(),
                stop: false,
            }),
            cv: Condvar::new(),
            events: tx,
            wake: Mutex::new(None),
            ui_active_until: Mutex::new(Instant::now()),
            movies: Mutex::new(HashMap::new()),
        });
        for i in 0..n {
            let inner = inner.clone();
            std::thread::Builder::new().name(format!("cm-load-{i}")).spawn(move || worker(inner, i, n)).unwrap();
        }
        FrameCache { inner, n_workers: n, events: rx }
    }

    /// Function called on every frame ready or failed (to redraw the interface).
    pub fn set_waker(&self, wake: impl Fn() + Send + Sync + 'static) {
        *self.inner.wake.lock() = Some(Box::new(wake));
    }

    pub fn budget_mb(&self) -> u64 {
        (self.inner.store.lock().budget >> 20) as u64
    }
    pub fn used_bytes(&self) -> usize {
        self.inner.store.lock().used
    }
    pub fn set_budget_mb(&self, mb: u64) {
        let mut s = self.inner.store.lock();
        s.budget = (mb as usize) << 20;
        s.limit_at = Instant::now() - Duration::from_secs(10);
        refresh_limit(&mut s);
        let freed = evict(&mut s);
        drop(s);
        release(freed);
    }
    /// Size the cache may reach now (the budget, or less when memory runs short).
    pub fn limit_bytes(&self) -> usize {
        self.inner.store.lock().limit
    }
    /// Memory used outside the cache that the budget must leave room for (decoded sound tracks).
    pub fn set_extra_bytes(&self, bytes: usize) {
        let mut s = self.inner.store.lock();
        if s.extra != bytes {
            s.extra = bytes;
            s.limit_at = Instant::now() - Duration::from_secs(10);
            refresh_limit(&mut s);
            let freed = evict(&mut s);
            drop(s);
            release(freed);
        }
    }

    pub fn get(&self, clip: &ClipShared, var: &Variant, f: i64) -> Option<Arc<Frame>> {
        let mut s = self.inner.store.lock();
        s.tick += 1;
        let t = s.tick;
        let e = s.map.get_mut(&(clip.uid, var.key(), f))?;
        e.1 = t;
        Some(e.0.clone())
    }
    pub fn contains(&self, clip: &ClipShared, var: &Variant, f: i64) -> bool {
        self.inner.store.lock().map.contains_key(&(clip.uid, var.key(), f))
    }
    pub fn cached_frames(&self, clip: &ClipShared, var: &Variant) -> HashSet<i64> {
        let lk = var.key();
        self.inner.store.lock().map.keys().filter(|k| k.0 == clip.uid && k.1 == lk).map(|k| k.2).collect()
    }

    /// Cached frames of a clip, unsorted (cheaper than a set: called a few times a second).
    pub fn cached_list(&self, clip: &ClipShared, var: &Variant) -> Vec<i64> {
        let lk = var.key();
        let s = self.inner.store.lock();
        let mut v = Vec::with_capacity(s.map.len());
        v.extend(s.map.keys().filter(|k| k.0 == clip.uid && k.1 == lk).map(|k| k.2));
        v
    }

    fn max_frames(s: &Store, uid: u64, var: LayerKey) -> usize {
        match s.image_bytes(uid, var) {
            None => 1_000_000_000,
            Some(fb) => ((s.limit as f64 * 0.9) as usize / fb.max(1)).max(8),
        }
    }

    /// Replaces the queue: start..hi then lo..start (loop), clips interleaved (B offset by `offset`). `rev`: for
    /// reverse playback, start down to lo then hi down to start. `movies`: false while the playhead moves fast, their
    /// decode waits until it rests (`peek` shows images meanwhile).
    pub fn request(&self, reqs: &[Request], start: i64, (lo, hi): (i64, i64), rev: bool, movies: bool) {
        {
            let mut s = self.inner.store.lock();
            refresh_limit(&mut s);
            s.wanted = None;
            s.protect = reqs.iter().map(|r| r.clip.uid).collect();
            let order: Vec<i64> = if rev {
                (lo..=start).rev().chain((start + 1..=hi).rev()).collect()
            } else {
                (start..=hi).chain(lo..start).collect()
            };
            let nclips = Self::image_sets(reqs);
            // images from the playhead for each request. The same images twice (A and B on the same media): counted
            // once, with room for the ones the offset adds at each end of the range
            let budgets: Vec<usize> = reqs
                .iter()
                .map(|r| {
                    let m = Self::max_frames(&s, r.clip.uid, r.var.key()) / nclips;
                    let same = reqs.iter().filter(|o| o.clip.uid == r.clip.uid && o.var.key() == r.var.key());
                    let shift = same.map(|o| (o.offset - r.offset).unsigned_abs() as usize).max().unwrap_or(0);
                    m.saturating_sub(shift.saturating_mul(2)).max(if shift > 0 { m / 2 } else { m })
                })
                .collect();
            if std::mem::replace(&mut s.rev, rev) != rev {
                // the oldest images are now the next ones: seen again, the nearest last, they are evicted last
                for (r, &m) in reqs.iter().zip(&budgets).filter(|(r, _)| !r.clip.is_movie()) {
                    for f in order.iter().take(m).rev() {
                        s.tick += 1;
                        let t = s.tick;
                        if let Some(e) = s.map.get_mut(&(r.clip.uid, r.var.key(), r.clip.map(f + r.offset))) {
                            e.1 = t;
                        }
                    }
                }
            }
            let mut q = VecDeque::new();
            let mut queued = std::collections::HashSet::new();
            for (i, f) in order.iter().enumerate() {
                for (r, &m) in reqs.iter().zip(budgets.iter()) {
                    if r.clip.is_movie() || i >= m {
                        continue;
                    }
                    let fr = r.clip.map(f + r.offset);
                    if !r.clip.has(fr) || r.clip.given_up(fr) {
                        continue;
                    }
                    let k = (r.clip.uid, r.var.key(), fr);
                    if s.map.contains_key(&k) || s.inflight.contains(&k) || !queued.insert(k) {
                        continue;
                    }
                    q.push_back(Job { clip: r.clip.clone(), var: r.var.clone(), frame: fr });
                }
            }
            s.queue = q;
        }
        self.inner.cv.notify_all();
        if !movies {
            return;
        }
        let nclips = Self::image_sets(reqs);
        for (i, r) in reqs.iter().enumerate() {
            if !r.clip.is_movie() || reqs[..i].iter().any(|o| o.clip.uid == r.clip.uid) {
                continue;
            }
            // one decode per movie: with A and B on the same one, its range covers both
            let offs = || reqs.iter().filter(|o| o.clip.uid == r.clip.uid).map(|o| o.offset);
            let (a, b) = (offs().min().unwrap_or(0), offs().max().unwrap_or(0));
            self.ensure_movie(&r.clip, start + if rev { b } else { a }, (lo + a, hi + b), rev, Room::Share(nclips));
        }
    }

    /// Replaces the queue by the images of several clips played one after the other (Assemble), nearest first, as many
    /// as the budget holds. Movies: at most `MOVIES_AT_ONCE` decode at a time, the nearest ones; call again for the
    /// next ones. `movies`: as in `request`. True when images of movies are still to be read (the others are queued).
    pub fn request_spans(&self, spans: &[Span], rev: bool, movies: bool) -> bool {
        // movies with images missing, in playing order: clip, first image wanted, range, images that fit
        let mut films: Vec<(&Span, i64, (i64, i64), i64, bool)> = vec![];
        let mut missing = false;
        {
            let mut s = self.inner.store.lock();
            refresh_limit(&mut s);
            s.protect = spans.iter().map(|p| p.clip.uid).collect();
            // asked for: its images are kept again
            s.dropped.retain(|uid| !spans.iter().any(|p| p.clip.uid == *uid));
            s.want.clear();
            s.rev = rev;
            // size of the images of a clip not read yet: like the others
            let guess = s.frame_bytes.values().copied().max().unwrap_or(8 << 20);
            let mut left = (s.limit as f64 * 0.9) as i64;
            let mut wanted: HashMap<Key, u32> = HashMap::new();
            let mut q = VecDeque::new();
            'fill: for p in spans {
                let info = p.clip.movie.as_ref();
                let lk = if info.is_some() { 0 } else { p.var.key() };
                let fb = s.image_bytes(p.clip.uid, lk).or(info.map(movie_frame_bytes)).unwrap_or(guess) as i64;
                if p.clip.movie_error().is_some() {
                    continue;
                }
                for &f in &p.frames {
                    let f = p.clip.map(f);
                    let k = (p.clip.uid, lk, f);
                    if !p.clip.has(f) || p.clip.given_up(f) || wanted.contains_key(&k) {
                        continue;
                    }
                    left -= fb;
                    if left < 0 && wanted.len() >= 8 {
                        break 'fill;
                    }
                    let d = wanted.len() as u32;
                    wanted.insert(k, d);
                    let there = s.map.contains_key(&k);
                    missing |= !there && info.is_some();
                    if info.is_some() {
                        match films.iter_mut().find(|m| m.0.clip.uid == p.clip.uid) {
                            Some(m) => {
                                m.2 = (m.2 .0.min(f), m.2 .1.max(f));
                                m.3 += 1;
                                m.4 |= !there;
                            }
                            None => films.push((p, f, (f, f), 1, !there)),
                        }
                    } else if !there && !s.inflight.contains(&k) {
                        q.push_back(Job { clip: p.clip.clone(), var: p.var.clone(), frame: f });
                    }
                }
            }
            s.wanted = Some(wanted);
            s.queue = q;
        }
        self.inner.cv.notify_all();
        if !movies {
            return missing;
        }
        films.retain(|m| m.4);
        films.truncate(MOVIES_AT_ONCE);
        self.inner.movies.lock().retain(|k, job| {
            let keep = films.iter().any(|m| m.0.clip.uid == k.0);
            if !keep {
                job.stop.stop();
            }
            keep
        });
        for (p, from, range, n, _) in films {
            self.ensure_movie(&p.clip, from, range, p.back, Room::Images(n));
        }
        missing
    }

    /// Number of distinct sets of images requested: the same media in A and in B counts once.
    fn image_sets(reqs: &[Request]) -> usize {
        reqs.iter().map(|r| (r.clip.uid, r.var.key())).collect::<HashSet<_>>().len().max(1)
    }

    /// Can a single decode of this movie feed both A and B, B being `off` images further? Yes when both ranges fit
    /// in the budget, or when B stays in the first half of the window decoded ahead of A.
    pub fn movie_covers(&self, clip: &ClipShared, range: (i64, i64), off: i64) -> bool {
        let Some(info) = &clip.movie else { return true };
        let s = self.inner.store.lock();
        let fb = s.image_bytes(clip.uid, 0).unwrap_or_else(|| movie_frame_bytes(info));
        let cap = ((s.limit as f64 * 0.9) as usize / fb.max(1)).max(8) as i64;
        let n = (range.1 + off.max(0)).min(clip.last()) - (range.0 + off.min(0)).max(clip.first()) + 1;
        n <= cap || off.abs() <= cap / 2
    }

    pub fn drop_clip(&self, uid: u64) {
        let mut freed = vec![];
        {
            let mut s = self.inner.store.lock();
            let keys: Vec<Key> = s.map.keys().filter(|k| k.0 == uid).copied().collect();
            for k in keys {
                if let Some((f, _)) = s.map.remove(&k) {
                    s.used -= f.bytes();
                    freed.push(f);
                }
            }
            s.queue.retain(|j| j.clip.uid != uid);
            s.want.remove(&uid);
            s.frame_bytes.retain(|k, _| k.0 != uid);
            s.dropped.insert(uid);
        }
        release(freed);
        let mut m = self.inner.movies.lock();
        m.retain(|k, job| {
            if k.0 == uid {
                job.stop.stop();
                false
            } else {
                true
            }
        });
    }

    pub fn clear(&self) {
        let old = {
            let mut s = self.inner.store.lock();
            s.queue.clear();
            s.used = 0;
            std::mem::take(&mut s.map)
        };
        release(old.into_values().map(|(f, _)| f).collect());
        for (_, job) in self.inner.movies.lock().drain() {
            job.stop.stop();
        }
    }

    pub fn shutdown(&self) {
        self.inner.store.lock().stop = true;
        self.inner.cv.notify_all();
        for job in self.inner.movies.lock().values() {
            job.stop.stop();
        }
    }

    /// Called on every user action: half the readers yield to the interface.
    pub fn ui_activity(&self) {
        *self.inner.ui_active_until.lock() = Instant::now() + Duration::from_millis(350);
    }

    /// Recent throughput: (images/s, MB/s, ms per image).
    pub fn throughput(&self) -> Option<(f64, f64, f64)> {
        let now = Instant::now();
        let mut s = self.inner.store.lock();
        while s.stats.front().map(|x| now - x.0 > Duration::from_secs(3)).unwrap_or(false) {
            s.stats.pop_front();
        }
        if s.stats.is_empty() {
            return None;
        }
        let n = s.stats.len() as f64;
        let span = if s.stats.len() > 1 { (now - s.stats[0].0).as_secs_f64().max(0.5) } else { 3.0 };
        let bytes: u64 = s.stats.iter().map(|x| x.1).sum();
        let ms: f64 = s.stats.iter().map(|x| x.2).sum::<f64>() / n * 1000.0;
        Some((n / span, bytes as f64 / span / (1 << 20) as f64, ms))
    }

    /// Loads the displayed frame right away on a dedicated thread (multi-threaded decoding).
    pub fn load_priority(&self, clip: &Arc<ClipShared>, var: &Variant, f: i64) {
        if clip.is_movie() || !clip.has(f) {
            return;
        }
        let k = (clip.uid, var.key(), f);
        {
            let mut s = self.inner.store.lock();
            if s.map.contains_key(&k) || s.inflight.contains(&k) {
                return;
            }
            s.inflight.insert(k);
        }
        let inner = self.inner.clone();
        let job = Job { clip: clip.clone(), var: var.clone(), frame: f };
        std::thread::Builder::new().name("cm-prio".into()).spawn(move || load_one(&inner, &job, k, true)).ok();
    }

    /// Is this movie image cached, or about to be output by the running decode?
    pub fn movie_soon(&self, clip: &ClipShared, f: i64) -> bool {
        if self.inner.store.lock().map.contains_key(&(clip.uid, 0, f)) {
            return true;
        }
        let m = self.inner.movies.lock();
        m.get(&(clip.uid, 0)).and_then(|j| j.eta(f, clip.last())).is_some_and(|s| s <= SOON_S)
    }

    /// Shows something at image `f` of a movie while the playhead moves fast: the nearest keyframe, decoded in the
    /// background. One at a time: the one being decoded ends and shows, then the latest position is next. The normal
    /// decode of the movie stops, so that a single ffmpeg works for the display.
    pub fn peek(&self, clip: &Arc<ClipShared>, slot: usize, f: i64) {
        let Some(info) = clip.movie.clone() else { return };
        if let Some(job) = self.inner.movies.lock().remove(&(clip.uid, 0)) {
            job.stop.stop();
        }
        let stop = {
            let mut p = clip.peek.lock();
            p.want[slot] = Some(f);
            if p.stop.is_some() {
                return;
            }
            p.stop.insert(Arc::new(Stop::default())).clone()
        };
        let (inner, shared) = (self.inner.clone(), clip.clone());
        let spawned = std::thread::Builder::new().name("cm-peek".into()).spawn(move || {
            let clip = shared;
            let mut slot = slot;
            loop {
                let f = {
                    let mut p = clip.peek.lock();
                    // the other slot first, so that A and B take turns
                    slot = if p.want[1 - slot].is_some() { 1 - slot } else { slot };
                    match p.want[slot].take() {
                        Some(f) if !stop.stopped() => f,
                        _ => {
                            if p.stop.as_ref().is_some_and(|s| Arc::ptr_eq(s, &stop)) {
                                p.stop = None;
                            }
                            break;
                        }
                    }
                };
                let px = movie::keyframe_near(&clip.seq.movie_path, &info, (f - 1).max(0) as usize, &stop);
                let Some(pixels) = px else { continue };
                {
                    let mut p = clip.peek.lock();
                    if stop.stopped() {
                        continue;
                    }
                    let (w, h) = (info.width, info.height);
                    p.image[slot] = Some(Arc::new(Frame { w, h, pixels, alpha_varies: false, baked: false }));
                }
                if let Some(wake) = inner.wake.lock().as_ref() {
                    wake();
                }
            }
        });
        if spawned.is_err() {
            clip.peek.lock().stop = None;
        }
    }

    /// The playhead rests: no more keyframes (the last one stays until the exact image).
    pub fn stop_peek(&self, clip: &ClipShared) {
        let mut p = clip.peek.lock();
        p.want = [None, None];
        if let Some(s) = p.stop.take() {
            s.stop();
        }
    }

    /// Movies: a single ffmpeg per clip, starting at the playhead (or at the first image missing after it). If the
    /// play range (in / out points, otherwise the whole movie) fits in the budget, it ends up decoded entirely: to
    /// its end, then the part before the playhead. Otherwise, only a window of images from the playhead is decoded,
    /// going on from the in point after the out point, like looped playback: nothing is decoded past the out point,
    /// and the loop finds its first images in memory. For reverse playback (`rev`), the same the other way, in short
    /// parts (`reverse_parts`) since ffmpeg only decodes forward.
    fn ensure_movie(&self, clip: &Arc<ClipShared>, from: i64, range: (i64, i64), rev: bool, room: Room) {
        let clip = clip.clone();
        let Some(info) = clip.movie.clone() else { return };
        let mkey = (clip.uid, 0);
        let (first, last) = (clip.first(), clip.last());
        let from = from.clamp(first, last);
        // play range; the playhead outside it (paused, looking elsewhere): the whole movie
        let (mut lo, mut hi) = (range.0.max(first), range.1.min(last));
        if lo > hi || from < lo || from > hi {
            (lo, hi) = (first, last);
        }
        // number of images the budget allows to keep for this clip
        let cap = match room {
            Room::Images(n) => n.max(8),
            Room::Share(nclips) => {
                let s = self.inner.store.lock();
                let fb = s.image_bytes(clip.uid, 0).unwrap_or_else(|| movie_frame_bytes(&info));
                (((s.limit as f64 * 0.9) as usize / fb.max(1)) / nclips).max(8) as i64
            }
        };
        let n = hi - lo + 1;
        let fits = cap >= n;
        // variable frame rate: when everything fits, decoded in order from the start, the only way to number its
        // images exactly
        let (from, rev) = if fits && info.vfr { (lo, false) } else { (from, rev) };
        let win = MovieWindow { from, lo, hi, len: if fits { n } else { cap }, rev };
        // first missing image in the wanted window (distance from its start)
        let gap = {
            let mut s = self.inner.store.lock();
            s.want.insert(clip.uid, win);
            (0..win.len).find(|&d| !s.map.contains_key(&(clip.uid, 0, win.at(d))))
        };
        // a decode running outside the wanted window (the playhead jumped elsewhere) only fills images evicted
        // right away: stop it, even when the window needs nothing (otherwise it decodes to the end of the movie,
        // evicting as it goes, which made playback stutter and freeze)
        {
            let mut m = self.inner.movies.lock();
            let outside = m.get(&mkey).is_some_and(|job| {
                let pos = job.pos.load(Ordering::Relaxed) as i64;
                win.dist(pos).is_none() && win.dist(pos - 1).is_none()
            });
            if outside {
                if let Some(job) = m.remove(&mkey) {
                    job.stop.stop();
                }
            }
        }
        // whole range that fits: only re-decode if images are missing (but the count can still grow)
        let Some(gap) = gap else { return };
        // enough lead in memory (3/4 of the window): don't restart ffmpeg for a few images
        if !fits && gap > cap * 3 / 4 {
            return;
        }
        let start = win.at(gap);
        {
            let mut m = self.inner.movies.lock();
            if let Some(job) = m.get(&mkey) {
                // the running decode already covers the gap, hasn't passed it, and stays inside the play range
                // (in / out points moved: it would decode images evicted right away)
                let inside = job.segs.iter().all(|&(a, b)| a >= lo && (b <= hi || (b == i64::MAX && hi == last)));
                // and it gets there before playback does: after a jump, the playhead doesn't wait for the images in
                // between
                let lead = gap as f64 / if info.fps > 0.0 { info.fps } else { 25.0 };
                let late = |s: f64| s > SOON_S + lead && !(fits && info.vfr);
                if inside && job.eta(start, last).is_some_and(|s| !late(s)) {
                    return;
                }
                // otherwise (another place, or an image evicted behind it): stop it and restart from the gap
                job.stop.stop();
            }
            m.remove(&mkey);
        }
        // images to decode from the gap to the end of the window: up to the out point, then from the in point,
        // without the parts already cached
        let mut segs = {
            let s = self.inner.store.lock();
            missing_runs(&win, gap, |f| s.map.contains_key(&(clip.uid, 0, f)))
        };
        if rev {
            segs = reverse_parts(&segs, gap, win.len);
        }
        if fits && hi == last {
            // the movie's last image may be an estimate: decode to the end of the file
            if let Some(s) = segs.iter_mut().find(|s| s.1 == hi) {
                s.1 = i64::MAX;
            }
        }
        let stop = Arc::new(Stop::default());
        let rate = Arc::new(Mutex::new(Rate::default()));
        let pos = Arc::new(AtomicU64::new(start as u64));
        let seg = Arc::new(AtomicUsize::new(0));
        let job =
            MovieJob { stop: stop.clone(), segs: segs.clone(), seg: seg.clone(), pos: pos.clone(), rate: rate.clone() };
        self.inner.movies.lock().insert(mkey, job);
        let inner = self.inner.clone();
        std::thread::Builder::new()
            .name("cm-movie".into())
            .spawn(move || {
                lower_thread_priority();
                for (i, &(start, end)) in segs.iter().enumerate() {
                    if stop.stopped() {
                        break;
                    }
                    pos.store(start as u64, Ordering::Relaxed);
                    seg.store(i, Ordering::Relaxed);
                    if !decode_segment(&inner, &clip, &info, (start, end), &stop, &pos, &rate) {
                        break;
                    }
                }
                // this thread is done: free its slot (unless another one already replaced it)
                let mut m = inner.movies.lock();
                if m.get(&mkey).map(|j| Arc::ptr_eq(&j.stop, &stop)).unwrap_or(false) {
                    m.remove(&mkey);
                }
            })
            .ok();
    }
}

/// Ranges [start, end] of missing images from distance `gap` in the window, in the order of the window. Short cached
/// parts are decoded again: a seek costs more.
fn missing_runs(win: &MovieWindow, gap: i64, cached: impl Fn(i64) -> bool) -> Vec<(i64, i64)> {
    let mut segs: Vec<(i64, i64)> = vec![];
    for f in (gap..win.len).map(|d| win.at(d)).filter(|&f| !cached(f)) {
        match segs.last_mut() {
            Some(s) if !win.rev && f > s.1 && f - s.1 <= MIN_HOLE => s.1 = f,
            Some(s) if win.rev && f < s.0 && s.0 - f <= MIN_HOLE => s.0 = f,
            _ => segs.push((f, f)),
        }
    }
    segs
}

/// Cuts ranges to decode for reverse playback into parts decoded from the last to the first, each one forward: the
/// first ones are short, so that the images next to the playhead come soon (it is `gap` images away), then longer and
/// longer, each part costing a seek. `len`: images in the window.
fn reverse_parts(segs: &[(i64, i64)], gap: i64, len: i64) -> Vec<(i64, i64)> {
    let most = (len / 4).clamp(12, 192);
    let mut size = (gap / 2).clamp(12, most);
    let mut parts = vec![];
    for &(a, b) in segs {
        let mut end = b;
        while end >= a {
            let start = (end - size + 1).max(a);
            parts.push((start, end));
            end = start - 1;
            size = (size * 2).min(most);
        }
    }
    parts
}

/// Decodes a movie's images `start..=end` into the cache; false on a read error.
fn decode_segment(
    inner: &Arc<Inner>,
    clip: &Arc<ClipShared>,
    info: &MovieInfo,
    (start, end): (i64, i64),
    stop: &Stop,
    pos: &AtomicU64,
    rate: &Mutex<Rate>,
) -> bool {
    let (mut reached_end, mut first) = (false, true);
    let mut on_frame = |i: usize, px: Pixels| {
        if stop.stopped() {
            return false;
        }
        rate.lock().add();
        let f = i as i64 + 1;
        pos.store(f as u64, Ordering::Relaxed);
        let k = (clip.uid, 0, f);
        let frame = Arc::new(Frame { w: info.width, h: info.height, pixels: px, alpha_varies: false, baked: false });
        insert(inner, k, frame);
        // it plays after all: the reason of a former failure no longer shows
        if first {
            first = false;
            let failed: Vec<i64> = clip.errors.lock().keys().copied().collect();
            for f in failed {
                clip.recover(f);
                let _ = inner.events.send(CacheEvent::Recovered(clip.uid, f));
            }
        }
        if f > clip.movie_count.load(Ordering::Relaxed) as i64 {
            clip.movie_count.store(f as usize, Ordering::Relaxed);
        }
        let _ = inner.events.send(CacheEvent::Ready(clip.uid, f));
        if let Some(wake) = inner.wake.lock().as_ref() {
            wake();
        }
        if f >= end {
            reached_end = true;
            return false;
        }
        true
    };
    let mut from = (start - 1).max(0) as usize;
    let mut back = 64;
    let res = loop {
        let res = movie::decode_until(&clip.seq.movie_path, info, from, stop, &mut on_frame);
        // no image there: the movie is shorter than announced. From further back, to find its real end
        if from == 0 || stop.stopped() || !matches!(res, Ok(n) if n == from) {
            break res;
        }
        from = from.saturating_sub(back);
        back *= 4;
    };
    let res = match res {
        Ok(0) if !reached_end && !stop.stopped() => {
            let m = stop.message();
            Err(if m.is_empty() { crate::i18n::tr("aucune image").to_string() } else { m })
        }
        r => r,
    };
    match res {
        // natural end of file: exact image count
        Ok(n) if n > 0 && !reached_end && !stop.stopped() => {
            clip.movie_count.store(n, Ordering::Relaxed);
            let m = stop.message();
            // the announced length can be an estimate, off by an image or two: only with an error from ffmpeg
            if n + 2 < info.count && !m.is_empty() {
                log::warn!("{}: {n} images out of {}: {m}", clip.seq.movie_path.display(), info.count);
                *clip.damaged.lock() = Some(crate::tf!(
                    "vidéo abîmée ou incomplète : {n} images lues sur {}",
                    "damaged or incomplete movie: {n} of {} frames read",
                    info.count
                ));
            }
            true
        }
        Ok(_) => true,
        Err(e) => {
            clip.fail(start.max(1), crate::tf!("QuickTime illisible : {e}", "Unreadable QuickTime: {e}"), false);
            let _ = inner.events.send(CacheEvent::Failed(clip.uid, start.max(1)));
            false
        }
    }
}

/// In-memory size of a movie image (YUV kept as is when possible).
fn movie_frame_bytes(info: &MovieInfo) -> usize {
    let (w, h) = (info.width.max(1) as usize, info.height.max(1) as usize);
    let p = info.pix_fmt.as_str();
    if p.starts_with("yuv") && !p.starts_with("yuva") {
        let (cw, ch) = Yuv::plane_sizes(w as u32, h as u32, p);
        w * h + 2 * (cw as usize) * (ch as usize)
    } else {
        w * h * 4
    }
}

/// Free memory of the machine (physical, and on Windows also what can still be committed), in bytes.
fn free_memory() -> Option<usize> {
    #[cfg(windows)]
    {
        memory_status().map(|m| m.ullAvailPhys.min(m.ullAvailPageFile) as usize)
    }
    #[cfg(not(windows))]
    {
        let s = std::fs::read_to_string("/proc/meminfo").ok()?;
        let l = s.lines().find(|l| l.starts_with("MemAvailable:"))?;
        l.split_whitespace().nth(1)?.parse::<usize>().ok().map(|kb| kb << 10)
    }
}

/// Free memory kept for the rest of the machine: 1/16 of the RAM, between 2 and 6 GB.
fn memory_margin() -> usize {
    ((total_ram_mb() as usize) << 20).div_ceil(16).clamp(2 << 30, 6 << 30)
}

/// Updates the size the cache may reach (at most 4 times a second): the budget less the sound tracks, and never
/// more than what keeps `memory_margin` free on the machine. Past it, Windows pages memory out (freezes of
/// several seconds) or refuses allocations (crash).
fn refresh_limit(s: &mut Store) {
    if s.limit_at.elapsed() < Duration::from_millis(250) {
        return;
    }
    s.limit_at = Instant::now();
    // the sound takes at most half the budget (a long movie in a small cache keeps images to play)
    let own = s.budget - s.extra.min(s.budget / 2);
    let room = free_memory().map(|f| s.used + f.saturating_sub(memory_margin())).unwrap_or(usize::MAX);
    s.limit = compute_limit(own, room);
}

/// Cache limit from the budget left by the sound (`own`) and the room the machine leaves (`room`).
fn compute_limit(own: usize, room: usize) -> usize {
    // always a little cache, to show an image
    own.min(room).max(own.min(256 << 20))
}

/// Frees images removed from the cache, outside its lock: tens of thousands of frees can take a while
/// (a long movie, a replaced media), and playback must not wait for them. Many are freed on a thread of their own.
fn release(frames: Vec<Arc<Frame>>) {
    if frames.len() > 64 {
        let _ = std::thread::Builder::new().name("cm-free".into()).spawn(move || drop(frames));
    }
}

/// Removes images until the cache is back under its limit; returns them, to be freed once the lock is released.
#[must_use]
fn evict(s: &mut Store) -> Vec<Arc<Frame>> {
    let mut freed = vec![];
    if s.used <= s.limit {
        return freed;
    }
    // evict a little below the limit: the sort below covers every cached frame (tens of thousands for a long
    // movie), doing it for each frame inserted into a full cache held the lock and starved playback
    let target = s.limit - (s.limit / 64).min(512 << 20);
    // inactive clips first, then movie images outside the wanted window, then the least recently seen; inside a
    // movie's window, the farthest from the playhead first (the oldest are the nearest: the decoder fills it in
    // order, and dropping them would make playback wait while the decoder keeps refilling the far end)
    let rank = |k: &Key, tick: u64| -> (bool, u64) {
        match s.want.get(&k.0) {
            Some(w) => match w.dist(k.2) {
                Some(d) => (true, (w.len - 1 - d) as u64),
                None => (false, tick),
            },
            None => (true, tick),
        }
    };
    let mut keys: Vec<(bool, bool, u64, Key)> = s
        .map
        .iter()
        .map(|(k, v)| {
            if let Some(w) = &s.wanted {
                return match w.get(k) {
                    Some(d) => (true, true, u64::MAX - *d as u64, *k),
                    None => (s.protect.contains(&k.0), false, v.1, *k),
                };
            }
            let (inside, r) = rank(k, v.1);
            (s.protect.contains(&k.0), inside, r, *k)
        })
        .collect();
    keys.sort();
    for (_, _, _, k) in keys {
        if s.used <= target || s.map.len() <= 1 {
            break;
        }
        if let Some((f, _)) = s.map.remove(&k) {
            s.used -= f.bytes();
            freed.push(f);
        }
    }
    freed
}

fn insert(inner: &Inner, k: Key, frame: Arc<Frame>) {
    let mut s = inner.store.lock();
    if s.map.contains_key(&k) || s.dropped.contains(&k.0) {
        return;
    }
    s.tick += 1;
    let t = s.tick;
    s.used += frame.bytes();
    s.frame_bytes.insert((k.0, k.1), frame.bytes());
    s.map.insert(k, (frame, t));
    refresh_limit(&mut s);
    let freed = evict(&mut s);
    drop(s);
    release(freed);
}

fn worker(inner: Arc<Inner>, index: usize, n: usize) {
    lower_thread_priority();
    let yield_from = n.div_ceil(2).max(1);
    loop {
        if index >= yield_from {
            loop {
                let until = *inner.ui_active_until.lock();
                if Instant::now() >= until || inner.store.lock().stop {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        let (job, k) = {
            let mut s = inner.store.lock();
            loop {
                if s.stop {
                    return;
                }
                if let Some(j) = s.queue.pop_front() {
                    let k = (j.clip.uid, j.var.key(), j.frame);
                    if s.map.contains_key(&k) || s.inflight.contains(&k) {
                        continue;
                    }
                    // working memory capped at 1/4 of the budget: beyond that, wait for a decode to finish
                    // (always at least one decode, even for a huge image)
                    let est = work_bytes(&s, &j);
                    if s.reserved > 0 && s.reserved + est > s.limit / 4 {
                        s.queue.push_front(j);
                        inner.cv.wait(&mut s);
                        continue;
                    }
                    s.inflight.insert(k);
                    break (j, k);
                }
                inner.cv.wait(&mut s);
            }
        };
        load_one(&inner, &job, k, false);
    }
}

/// Estimated working memory of a decode: whole file read + decoded planes + final image.
fn work_bytes(s: &Store, j: &Job) -> usize {
    let file = j.clip.seq.sizes.get(&j.frame).copied().unwrap_or(0) as usize;
    let fb = s.image_bytes(j.clip.uid, j.var.key()).unwrap_or(file);
    file + 2 * fb
}

fn load_one(inner: &Inner, job: &Job, k: Key, threads: bool) {
    let est = {
        let mut s = inner.store.lock();
        let e = work_bytes(&s, job);
        s.reserved += e;
        e
    };
    load_one_inner(inner, job, k, threads);
    inner.store.lock().reserved -= est;
    inner.cv.notify_all();
}

fn load_one_inner(inner: &Inner, job: &Job, k: Key, threads: bool) {
    let t0 = Instant::now();
    let path = job.clip.seq.frames.get(&job.frame).cloned();
    let size = job.clip.seq.sizes.get(&job.frame).copied().unwrap_or(0);
    // the file itself couldn't be read, as opposed to a damaged one
    let mut unread = false;
    let res = match path {
        Some(p) => {
            // a corrupted file must not stop the reader: catch a possible decoder panic
            let layer = job.var.layer.clone();
            let bake = job.var.bake.clone();
            let look = job.var.crypto.clone();
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let bytes = readers::read_file(&p).inspect_err(|_| unread = true)?;
                // Cryptomatte view with a selection: decoded with it (already display-referred, never baked)
                if let (Some(name), Some(look)) =
                    (layer.as_deref().and_then(crate::cryptomatte::layer_name), look.as_deref())
                {
                    return crate::cryptomatte::decode(&bytes, name, Some(look), threads);
                }
                // another layer with a Cryptomatte selection shown on it: the IDs come from the same file
                let mut f = readers::decode_image(&bytes, &p, layer.as_deref(), threads)?;
                if let Some(look) = look.as_deref() {
                    crate::cryptomatte::apply_look(&mut f, &bytes, look, threads)?;
                }
                drop(bytes);
                Ok(match (&bake, &f.pixels) {
                    // 8-bit cache: color conversion done here, once and for all
                    (Some(b), Pixels::F16(v)) => Frame {
                        w: f.w,
                        h: f.h,
                        pixels: Pixels::U8(b.bake(v, threads)),
                        alpha_varies: f.alpha_varies,
                        baked: true,
                    },
                    (Some(b), Pixels::Rgb16(v)) => Frame {
                        w: f.w,
                        h: f.h,
                        pixels: Pixels::U8(b.bake_rgb(v, threads)),
                        alpha_varies: false,
                        baked: true,
                    },
                    _ => f,
                })
            }))
            .unwrap_or_else(|_| Err(crate::i18n::tr("erreur de décodage").into()))
        }
        None => Err(crate::i18n::tr("frame absente").into()),
    };
    match res {
        Ok(frame) => {
            {
                let mut sz = job.clip.size.lock();
                if sz.is_none() {
                    *sz = Some((frame.w, frame.h));
                }
            }
            inner.store.lock().stats.push_back((Instant::now(), size, t0.elapsed().as_secs_f64()));
            insert(inner, k, Arc::new(frame));
            let recovered = job.clip.recover(job.frame);
            let ev = if recovered { CacheEvent::Recovered } else { CacheEvent::Ready };
            let _ = inner.events.send(ev(job.clip.uid, job.frame));
        }
        Err(e) => {
            let text = format!("frame {} unreadable: {e}", job.frame);
            if job.clip.fail(job.frame, e, unread) {
                log::warn!("{text}");
                let _ = inner.events.send(CacheEvent::Failed(job.clip.uid, job.frame));
            }
        }
    }
    inner.store.lock().inflight.remove(&k);
    if let Some(wake) = inner.wake.lock().as_ref() {
        wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file that couldn't be read is read again later; a damaged one isn't. Both stay in error meanwhile.
    #[test]
    fn failed_reads_are_tried_again() {
        let dir = std::env::temp_dir().join(format!("checkmate_retry_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = |f: i64| dir.join(format!("a.{f:04}.png"));
        std::fs::write(file(2), b"not an image").unwrap();
        let mut seq = Sequence::images(dir.clone(), "a.".into(), ".png".into(), 4);
        seq.frames = (1..=2).map(|f| (f, file(f))).collect();
        let clip = ClipShared::new(Arc::new(seq), None);
        let cache = FrameCache::new(64);
        let req = [Request { clip: clip.clone(), var: Variant::default(), offset: 0 }];
        let ask = || cache.request(&req, 1, (1, 2), false, true);
        let wait = |done: &dyn Fn() -> bool| {
            let t = Instant::now();
            loop {
                if done() || t.elapsed() > Duration::from_secs(10) {
                    return t.elapsed() < Duration::from_secs(10);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        ask();
        assert!(wait(&|| clip.error(1).is_some() && clip.error(2).is_some()));
        assert!(clip.given_up(1) && clip.given_up(2), "not at once");
        assert!(clip.retry_in().is_some_and(|d| !d.is_zero()));
        image::RgbImage::new(4, 4).save(file(1)).unwrap();
        image::RgbImage::new(4, 4).save(file(2)).unwrap();
        // the delay is over
        clip.retries.lock().at.values_mut().for_each(|x| x.1 = Instant::now());
        assert_eq!(clip.retry_in(), Some(Duration::ZERO));
        assert!(clip.retry_in().is_some_and(|d| !d.is_zero()), "asked for once");
        assert!(!clip.given_up(1) && clip.given_up(2) && clip.error(1).is_some());
        ask();
        assert!(wait(&|| clip.error(1).is_none()));
        assert!(cache.contains(&clip, &Variant::default(), 1));
        assert!(clip.error(2).is_some() && clip.retry_in().is_none());
        let recovered = |e: CacheEvent| matches!(e, CacheEvent::Recovered(_, 1));
        assert!(wait(&|| cache.events.try_iter().any(recovered)));
        cache.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn retries_slow_down() {
        assert_eq!([1, 2, 4, 5, 40].map(|n| retry_delay(n).as_secs()), [2, 4, 16, 30, 30]);
    }

    #[test]
    fn dropped_clip_gets_no_late_frames() {
        let cache = FrameCache::new(64);
        let frame =
            || Arc::new(Frame { w: 2, h: 2, pixels: Pixels::U8(vec![0; 16]), alpha_varies: false, baked: false });
        insert(&cache.inner, (7, 0, 1), frame());
        assert_eq!(cache.used_bytes(), 16);
        cache.drop_clip(7);
        assert_eq!(cache.used_bytes(), 0);
        // a decode still running for the replaced media finishes after the drop
        insert(&cache.inner, (7, 0, 2), frame());
        assert_eq!(cache.used_bytes(), 0);
        insert(&cache.inner, (8, 0, 1), frame());
        assert_eq!(cache.used_bytes(), 16);
        cache.shutdown();
    }

    #[test]
    fn limit_leaves_room_for_sound_and_machine() {
        const G: usize = 1 << 30;
        // enough free memory: the budget less the sound
        assert_eq!(compute_limit(32 * G - 4 * G, usize::MAX), 28 * G);
        // memory short: what the machine leaves
        assert_eq!(compute_limit(28 * G, 20 * G), 20 * G);
        // never below a minimal cache, nor above the budget
        assert_eq!(compute_limit(28 * G, 0), 256 << 20);
        assert_eq!(compute_limit(100 << 20, 0), 100 << 20);
    }

    #[test]
    fn movie_window_drops_its_far_end_first() {
        let cache = FrameCache::new(1);
        let frame =
            || Arc::new(Frame { w: 64, h: 64, pixels: Pixels::U8(vec![0; 16384]), alpha_varies: false, baked: false });
        cache.inner.store.lock().want.insert(3, MovieWindow { from: 100, lo: 1, hi: 1000, len: 101, rev: false });
        // frame 50 is behind the playhead (outside the window), 100.. are inserted in order from the playhead
        insert(&cache.inner, (3, 0, 50), frame());
        for f in 100..163 {
            insert(&cache.inner, (3, 0, f), frame());
        }
        insert(&cache.inner, (3, 0, 163), frame());
        // 65 frames for 64 places: back to 63, dropping the one outside, then the farthest from the playhead
        let s = cache.inner.store.lock();
        assert!(!s.map.contains_key(&(3, 0, 50)), "outside the window goes first");
        assert!(!s.map.contains_key(&(3, 0, 163)), "then the far end of the window");
        assert!((100..163).all(|f| s.map.contains_key(&(3, 0, f))), "the frames nearest the playhead stay");
        drop(s);
        cache.shutdown();
    }

    #[test]
    fn missing_runs_skip_what_is_cached() {
        // playhead on 500, 1..=100 and 700..=710 cached: to the end, then the part before the playhead
        let w = MovieWindow { from: 500, lo: 1, hi: 1000, len: 1000, rev: false };
        let cached = |f: i64| f <= 100 || (700..=710).contains(&f);
        assert_eq!(missing_runs(&w, 0, cached), [(500, 1000), (101, 499)]);
        let cached = |f: i64| (600..=800).contains(&f);
        assert_eq!(missing_runs(&w, 0, cached), [(500, 599), (801, 1000), (1, 499)]);
        assert_eq!(missing_runs(&w, 0, |_| true), []);
    }

    #[test]
    fn movie_window_loops_back_to_the_in_point() {
        // range 10..=20, playhead on 18, 6 images: 18 19 20 then 10 11 12
        let w = MovieWindow { from: 18, lo: 10, hi: 20, len: 6, rev: false };
        assert_eq!((0..6).map(|d| w.at(d)).collect::<Vec<_>>(), [18, 19, 20, 10, 11, 12]);
        assert_eq!(w.dist(18), Some(0));
        assert_eq!(w.dist(10), Some(3));
        assert_eq!(w.dist(12), Some(5));
        assert_eq!(w.dist(13), None, "past the window");
        assert_eq!(w.dist(17), None, "behind the playhead");
        assert_eq!(w.dist(21), None, "past the out point");
        assert_eq!(w.dist(9), None, "before the in point");
        // no wrap needed
        let w = MovieWindow { from: 12, lo: 10, hi: 20, len: 4, rev: false };
        assert_eq!((0..4).map(|d| w.at(d)).collect::<Vec<_>>(), [12, 13, 14, 15]);
    }

    #[test]
    fn reverse_movie_window_loops_back_to_the_out_point() {
        // range 10..=20, playhead on 12, 6 images: 12 11 10 then 20 19 18
        let w = MovieWindow { from: 12, lo: 10, hi: 20, len: 6, rev: true };
        assert_eq!((0..6).map(|d| w.at(d)).collect::<Vec<_>>(), [12, 11, 10, 20, 19, 18]);
        assert!((0..6).all(|d| w.dist(w.at(d)) == Some(d)));
        assert_eq!(w.dist(13), None, "behind the playhead");
        assert_eq!(w.dist(17), None, "past the window");
    }

    #[test]
    fn reverse_parts_start_short_next_to_the_playhead() {
        let w = MovieWindow { from: 100, lo: 1, hi: 200, len: 200, rev: true };
        let runs = missing_runs(&w, 0, |f| (150..=200).contains(&f));
        assert_eq!(runs, [(1, 100), (101, 149)]);
        let parts = reverse_parts(&runs, 0, 200);
        assert_eq!(parts, [(89, 100), (65, 88), (17, 64), (1, 16), (100 + 1, 149)]);
        // far from the playhead: longer at once
        assert_eq!(reverse_parts(&[(1, 300)], 100, 800)[..2], [(251, 300), (151, 250)]);
    }

    #[test]
    fn turning_back_keeps_the_images_behind() {
        let mut seq = Sequence::images(std::path::PathBuf::new(), "a.".into(), ".png".into(), 4);
        seq.frames = (1..=100).map(|f| (f, std::path::PathBuf::new())).collect();
        let clip = ClipShared::new(Arc::new(seq), None);
        // images already in memory, 1..=64 in this order: no worker is needed
        let cache = FrameCache::new(1);
        let frame =
            || Arc::new(Frame { w: 64, h: 64, pixels: Pixels::U8(vec![0; 16384]), alpha_varies: false, baked: false });
        for f in 1..=64 {
            insert(&cache.inner, (clip.uid, 0, f), frame());
        }
        // unreadable from here on, so that nothing is loaded
        for f in 65..=100 {
            clip.fail(f, String::new(), false);
        }
        let req = [Request { clip: clip.clone(), var: Variant::default(), offset: 0 }];
        cache.request(&req, 40, (1, 100), true, true);
        for f in 101..=110 {
            insert(&cache.inner, (clip.uid, 0, f), frame());
        }
        let s = cache.inner.store.lock();
        assert!((1..=40).all(|f| s.map.contains_key(&(clip.uid, 0, f))), "images behind evicted");
        drop(s);
        cache.shutdown();
    }

    #[test]
    fn movie_window_keeps_the_loop_start_over_images_past_the_out_point() {
        let cache = FrameCache::new(1);
        let frame =
            || Arc::new(Frame { w: 64, h: 64, pixels: Pixels::U8(vec![0; 16384]), alpha_varies: false, baked: false });
        // out point 200, playhead 180: the window goes 180..=200 then 100..=142
        cache.inner.store.lock().want.insert(3, MovieWindow { from: 180, lo: 100, hi: 200, len: 64, rev: false });
        insert(&cache.inner, (3, 0, 201), frame());
        for f in (180..=200).chain(100..=141) {
            insert(&cache.inner, (3, 0, f), frame());
        }
        insert(&cache.inner, (3, 0, 142), frame());
        // 65 frames for 64 places: back to 63, dropping the one past the out point, then the far end
        let s = cache.inner.store.lock();
        assert!(!s.map.contains_key(&(3, 0, 201)), "past the out point goes first");
        assert!(!s.map.contains_key(&(3, 0, 142)), "then the far end of the window");
        assert!((100..=141).all(|f| s.map.contains_key(&(3, 0, f))), "the loop start stays");
        drop(s);
        cache.shutdown();
    }

    #[test]
    fn full_cache_evicts_in_batches() {
        // 1 MB budget, 16 KB frames: eviction goes 16 KB under the budget (1/64), i.e. one frame of slack
        let cache = FrameCache::new(1);
        let frame =
            || Arc::new(Frame { w: 64, h: 64, pixels: Pixels::U8(vec![0; 16384]), alpha_varies: false, baked: false });
        for f in 0..64 {
            insert(&cache.inner, (9, 0, f), frame());
        }
        assert_eq!(cache.used_bytes(), 1 << 20);
        insert(&cache.inner, (9, 0, 64), frame());
        assert_eq!(cache.used_bytes(), (1 << 20) - 16384);
        // the next insert fits without evicting (and without sorting the cache)
        insert(&cache.inner, (9, 0, 65), frame());
        assert_eq!(cache.used_bytes(), 1 << 20);
        cache.shutdown();
    }
}
