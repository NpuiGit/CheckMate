//! Playback: current frame, range, timecode, frame rate, timeline.

use super::*;

/// Playback: current frame, range, in / out, frame rate, loop.
pub struct Playback {
    pub frame: i64,
    pub first: i64,
    pub last: i64,
    pub inp: Option<i64>,
    pub out: Option<i64>,
    pub playing: bool,
    pub clock: Instant,
    pub shown: i64,
    pub fps_t0: Instant,
    pub fps_count: u32,
    pub real_fps: f64,
    pub waiting: bool,
    pub fps_text: String,
    /// playback mode: 0 no loop, 1 loop, 2 ping-pong
    pub loop_mode: u8,
    /// current playback direction: +1 or -1, turning at each end in ping-pong
    pub dir: i64,
    /// direction chosen by the user (play button right-clicked, J): the one playback starts in and the cache loads in
    pub reverse: bool,
    /// playback speed, in % of the frame rate; back to 100 for each media
    pub speed: f64,
    /// images played since the last cache request
    pub since_request: i64,
    pub wait_cache: bool,
    /// timecode: start at 0 at the start of the shot even if the media has a timecode
    pub tc_zero: bool,
    /// Ctrl + drag scrubbing in full screen
    pub scrub: super::scrub::Scrub,
    /// last move of the playhead by the user
    pub moved: Option<Instant>,
    /// the playhead moves fast (timeline dragged, arrow key held): movies show keyframes, their caching waits
    pub rushing: bool,
}

/// Two moves of the playhead closer than this (ms): it is being dragged, not a single jump.
const RUSH_MS: u128 = 250;
/// Without a move for this long (ms), the playhead rests: the exact image is decoded.
const REST_MS: u128 = 120;
/// Longest time (ms) left to the last keyframe before the exact image is decoded.
const PEEK_MS: u128 = 400;

/// Playback speeds accepted, in %.
pub const SPEEDS: std::ops::RangeInclusive<f64> = 1.0..=1000.0;

impl Playback {
    /// Direction playback starts in.
    pub fn start_dir(&self) -> i64 {
        if self.reverse {
            -1
        } else {
            1
        }
    }
}

/// In and out points of what plays, for a change.
struct Points<'a>(&'a mut Option<i64>, &'a mut Option<i64>);

impl Points<'_> {
    /// In point (an out point before it is dropped).
    fn set_in(self, f: Option<i64>) {
        *self.0 = f;
        if self.1.zip(f).is_some_and(|(o, i)| o < i) {
            *self.1 = None;
        }
    }

    /// Out point (an in point after it is dropped).
    fn set_out(self, f: Option<i64>) {
        *self.1 = f;
        if self.0.zip(f).is_some_and(|(i, o)| i > o) {
            *self.0 = None;
        }
    }
}

impl App {
    // ============================================================ playback
    pub fn b_offset(&self) -> i64 {
        match (&self.a, &self.b) {
            (Some(a), Some(b)) => {
                self.cmp.b_offset_user + if self.cmp.align_starts { b.first() - a.first() } else { 0 }
            }
            _ => 0,
        }
    }
    // Playhead of the timeline: the frame of A, or in Assemble the frame of the edit.
    pub fn pos(&self) -> i64 {
        if self.asm.on {
            self.asm.pos
        } else {
            self.play.frame
        }
    }
    /// First and last positions of the timeline.
    pub fn pos_range(&self) -> (i64, i64) {
        if self.asm.on {
            (1, self.asm.edit.last())
        } else {
            (self.play.first, self.play.last)
        }
    }
    /// In and out points of the timeline.
    pub fn points(&self) -> (Option<i64>, Option<i64>) {
        if self.asm.on {
            (self.asm.inp, self.asm.out)
        } else {
            (self.play.inp, self.play.out)
        }
    }
    fn points_mut(&mut self) -> Points<'_> {
        if self.asm.on {
            Points(&mut self.asm.inp, &mut self.asm.out)
        } else {
            Points(&mut self.play.inp, &mut self.play.out)
        }
    }
    /// Something to play: a media in A, or an edit.
    pub fn has_media(&self) -> bool {
        if self.asm.on {
            !self.asm.edit.is_empty()
        } else {
            self.a.is_some()
        }
    }
    pub fn lo(&self) -> i64 {
        self.points().0.unwrap_or(self.pos_range().0)
    }
    pub fn hi(&self) -> i64 {
        self.points().1.unwrap_or(self.pos_range().1)
    }
    /// Shows a position, without asking for its images.
    fn show_at(&mut self, p: i64) {
        if self.asm.on {
            self.asm_goto(p);
        } else {
            self.play.frame = p;
        }
    }
    /// The images of a position are in memory (or missing for good).
    fn ready_at(&self, p: i64) -> bool {
        if self.asm.on {
            return self.asm_ready(p);
        }
        self.a.as_ref().is_none_or(|a| self.ready(a, p))
            && (!self.b_active() || self.b.as_ref().is_none_or(|b| self.ready(b, p + self.b_offset())))
    }

    pub fn b_active(&self) -> bool {
        self.b.is_some() && self.cmp.mode != Mode::A
    }

    pub fn request(&mut self) {
        if self.asm.on {
            return self.asm_request();
        }
        // one movie shared by A and B, too far apart for one decode to feed both: B gets its own
        let (lo, hi, off) = (self.lo(), self.hi(), self.b_offset());
        if self.b_active() && off != 0 && self.ab_shared() && !self.play.rushing {
            let a = self.a.as_ref().unwrap();
            if a.shared.is_movie() && !self.cache.movie_covers(&a.shared, (lo, hi), off) {
                self.unshare(1);
            }
        }
        let Some(a) = &self.a else { return };
        let mut reqs = vec![a.request(0)];
        if let Some(b) = &self.b {
            if self.cmp.mode != Mode::A {
                reqs.push(b.request(off));
            }
        }
        self.cache.request(&reqs, self.play.frame, (lo, hi), self.play.reverse, !self.play.rushing);
        self.play.since_request = 0;
    }

    /// Asks again for the images whose file couldn't be read, once their delay is over.
    pub fn retry_reads(&mut self) {
        let b = self.b.as_ref().filter(|_| self.b_active());
        let clips = self.a.iter().chain(b).chain(self.asm.clips.values());
        let Some(wait) = clips.filter_map(|c| c.shared.retry_in()).min() else { return };
        if wait.is_zero() {
            self.request();
        }
        self.ctx.request_repaint_after(wait.max(std::time::Duration::from_secs(1)));
    }

    /// Movies on screen: (slot, clip, image at the playhead).
    fn movies_shown(&self) -> Vec<(usize, Arc<ClipShared>, i64)> {
        let f = self.play.frame;
        let a = self.a.as_ref().map(|a| (0, a, f));
        let b = self.b.as_ref().filter(|_| self.b_active()).map(|b| (1, b, f + self.b_offset()));
        a.into_iter()
            .chain(b)
            .filter(|(_, c, f)| c.shared.is_movie() && c.shared.has(*f))
            .map(|(w, c, f)| (w, c.shared.clone(), f))
            .collect()
    }

    /// The playhead was moved by `step` images: dragged through images that aren't there, movies show the nearest
    /// keyframes, one at a time, instead of starting a decode at each position.
    fn rush(&mut self, step: i64) {
        let quick = self.play.moved.is_some_and(|t| t.elapsed().as_millis() < RUSH_MS);
        self.play.moved = Some(Instant::now());
        let movies = self.movies_shown();
        if !quick || movies.is_empty() {
            self.end_rush();
            return;
        }
        let far: Vec<_> = movies.into_iter().filter(|(_, c, f)| !self.cache.movie_soon(c, *f)).collect();
        if far.is_empty() && !self.play.rushing && step.abs() <= 2 {
            return; // image by image through what is decoded: like playback
        }
        self.play.rushing = true;
        for (which, clip, f) in far {
            self.cache.peek(&clip, which, f);
        }
    }

    pub(super) fn end_rush(&mut self) {
        if std::mem::take(&mut self.play.rushing) {
            for c in [&self.a, &self.b].into_iter().flatten() {
                self.cache.stop_peek(&c.shared);
            }
        }
    }

    /// Goes back to normal caching once the playhead rests, the exact image first.
    fn settle(&mut self) {
        if !self.play.rushing {
            return;
        }
        let still = self.play.moved.map(|t| t.elapsed().as_millis()).unwrap_or(u128::MAX);
        // the keyframe of the last position is on its way: a single ffmpeg at a time
        let peeking = [&self.a, &self.b].into_iter().flatten().any(|c| c.shared.peeking());
        if still < REST_MS || (peeking && still < PEEK_MS) {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(15));
            return;
        }
        self.end_rush();
        self.request();
    }

    /// Goes to a frame of A (in Assemble, of the current shot: where the edit shows it).
    pub fn set_frame(&mut self, f: i64) {
        self.set_pos(if self.asm.on { self.asm_from_source(f) } else { f });
    }

    /// Moves the playhead of the timeline.
    pub fn set_pos(&mut self, p: i64) {
        if !self.has_media() {
            return;
        }
        let (from, (first, last)) = (self.pos(), self.pos_range());
        self.show_at(p.clamp(first, last));
        self.rush(self.pos() - from);
        // also while playing: playback only requests every 12 frames shown, and waits on a frame not cached yet,
        // so a jump would wait forever on the old decode window
        self.request();
    }

    pub fn step(&mut self, d: i64) {
        if self.play.playing {
            self.stop();
        }
        let (lo, hi) = (self.lo(), self.hi());
        let mut f = self.pos() + d;
        if f > hi {
            f = if self.play.loop_mode == 1 { lo } else { hi };
        }
        if f < lo {
            f = if self.play.loop_mode == 1 { hi } else { lo };
        }
        self.set_pos(f);
    }

    /// Timecode of A's frame `f`: from the metadata's if any (drop-frame like it), otherwise 0 at the start of the shot.
    pub fn timecode(&self, f: i64) -> String {
        let Some(a) = &self.a else { return String::new() };
        let fps = a.shared.movie.as_ref().map(|m| m.fps).unwrap_or_else(|| self.fps()).round().max(1.0) as i64;
        let tc = match a.meta.timecode.filter(|_| !self.play.tc_zero) {
            Some(t) => crate::timecode::at(t.frames(fps) + f - a.meta.tc_at, fps, t.drop),
            None => crate::timecode::at(f - self.play.first, fps, false),
        };
        tc.to_string()
    }

    /// Frame label texts: large (number or timecode) and "n / total" counter.
    pub fn frame_labels(&self, f: i64) -> (String, String) {
        let big = if self.view.show_tc { self.timecode(f) } else { format!("{f}") };
        (big, format!("{} / {}", f - self.play.first + 1, self.play.last - self.play.first + 1))
    }

    pub fn fps(&self) -> f64 {
        self.play.fps_text.replace(',', ".").trim().parse::<f64>().ok().filter(|v| *v >= 1.0).unwrap_or(25.0)
    }

    /// Frame rates written in the media in A and B (movie, EXR), to 3 decimals; a still image has none.
    pub fn slot_fps(&self) -> [Option<f64>; 2] {
        [&self.a, &self.b].map(|c| {
            let c = c.as_ref().filter(|c| !c.shared.is_still())?;
            let fps = c.shared.movie.as_ref().map(|m| m.fps).or(c.meta.fps)?;
            Some((fps * 1000.0).round() / 1000.0)
        })
    }

    /// Frame rate the media play at: A's, otherwise B's (read frame by frame along with A).
    pub fn media_fps(&self) -> Option<String> {
        let [a, b] = self.slot_fps();
        a.or(b).map(|f| f.to_string())
    }

    /// Frame rates of A and B when they are compared and differ.
    pub fn fps_mismatch(&self) -> Option<(f64, f64)> {
        let [a, b] = self.slot_fps();
        a.zip(b).filter(|(a, b)| self.b_active() && (a - b).abs() > 0.002)
    }

    /// Images per second at the chosen speed.
    pub fn play_rate(&self) -> f64 {
        self.fps() * self.play.speed / 100.0
    }

    /// Playback speed in %; while playing, the image shown keeps the part of its time already spent.
    pub fn set_speed(&mut self, percent: f64) {
        if !percent.is_finite() {
            return;
        }
        let spent =
            (self.play.clock.elapsed().as_secs_f64() * self.play_rate() - self.play.shown as f64).clamp(0.0, 1.0);
        self.play.speed = percent.clamp(*SPEEDS.start(), *SPEEDS.end());
        self.play.clock = Instant::now() - std::time::Duration::from_secs_f64(spent / self.play_rate());
        self.play.shown = 0;
        self.play.fps_t0 = Instant::now();
        self.play.fps_count = 0;
    }

    /// New media: 100 %, forward.
    pub(super) fn reset_speed(&mut self) {
        self.set_speed(100.0);
        self.play.reverse = false;
        self.play.dir = 1;
    }

    /// Turns the playback direction around, without starting nor stopping playback: the cache loads that way.
    pub fn toggle_direction(&mut self) {
        let dir = if self.play.playing { -self.play.dir } else { -self.play.start_dir() };
        self.play.dir = dir;
        self.play.reverse = dir < 0;
        // full-screen viewer: the play button isn't there to show it
        if self.layout.viewer_full && !self.play.playing {
            let t = if dir < 0 { "Lecture inversée" } else { "Lecture en avant" };
            self.toast = Some((crate::i18n::tr(t).into(), Instant::now()));
        }
        self.request();
    }

    pub fn toggle_play(&mut self) {
        if self.play.playing {
            self.stop();
        } else if self.has_media() {
            self.play.playing = true;
            self.play.dir = self.play.start_dir();
            // reverse without a loop, from the first frame (where a media opens): from the end, not stopped at once
            if self.play.reverse && self.play.loop_mode == 0 && self.pos() <= self.lo() {
                self.show_at(self.hi());
            }
            self.play.clock = Instant::now();
            self.play.shown = 0;
            self.play.fps_t0 = Instant::now();
            self.play.fps_count = 0;
            self.request();
        }
    }

    pub fn stop(&mut self) {
        if !self.play.playing {
            return;
        }
        self.play.playing = false;
        self.play.waiting = false;
        self.request();
    }

    /// Stops and goes to the first frame of the range (in point if set).
    pub fn go_to_start(&mut self) {
        self.stop();
        let lo = self.lo();
        self.set_pos(lo);
    }

    /// Stops and goes to the last frame of the range (out point if set).
    pub fn go_to_end(&mut self) {
        self.stop();
        let hi = self.hi();
        self.set_pos(hi);
    }

    /// In point on the current frame (an out point before it is dropped).
    pub fn set_in_point(&mut self) {
        let p = self.pos();
        self.points_mut().set_in(Some(p));
        self.request();
    }

    /// Out point on the current frame (an in point after it is dropped).
    pub fn set_out_point(&mut self) {
        let p = self.pos();
        self.points_mut().set_out(Some(p));
        self.request();
    }

    /// In (`false`) or out (`true`) point typed or dragged in the playback bar, brought back into the media. The first
    /// or last frame is no point at all.
    pub fn edit_range(&mut self, out: bool, f: i64) {
        let (first, last) = self.pos_range();
        let f = f.clamp(first, last);
        if out {
            self.points_mut().set_out((f != last).then_some(f));
        } else {
            self.points_mut().set_in((f != first).then_some(f));
        }
        self.request();
    }

    pub fn clear_in_out(&mut self) {
        let p = self.points_mut();
        (*p.0, *p.1) = (None, None);
        self.request();
    }

    pub fn ready(&self, c: &ClipState, f: i64) -> bool {
        let f = c.shared.map(f);
        if !c.shared.has(f) || c.shared.error(f).is_some() {
            return true; // missing frame: shown (in red) without waiting
        }
        self.cache.contains(&c.shared, &c.var(), f)
    }

    /// Advances playback according to the clock (called on every interface frame).
    pub fn tick(&mut self) {
        self.settle();
        if !self.play.playing || !self.has_media() {
            return;
        }
        let fps = self.play_rate();
        let due = (self.play.clock.elapsed().as_secs_f64() * fps).floor() as i64;
        if due <= self.play.shown {
            return;
        }
        let (lo, hi) = (self.lo(), self.hi());
        // next frame according to the playback mode (no loop / loop / ping-pong)
        let advance = |f: i64, dir: i64, mode: u8| -> Option<(i64, i64)> {
            let n = f + dir;
            if n > hi && dir < 0 {
                return Some((hi, dir)); // playhead past the out point
            }
            if n > hi {
                return match mode {
                    0 => None,
                    1 => Some((lo, 1)),
                    _ => Some(((hi - 1).max(lo), -1)),
                };
            }
            if n < lo {
                return match mode {
                    0 => None,
                    1 => Some((hi, dir)),
                    _ => Some(((lo + 1).min(hi), 1)),
                };
            }
            Some((n, dir))
        };
        let Some((nxt, _)) = advance(self.pos(), self.play.dir, self.play.loop_mode) else {
            self.stop();
            return;
        };
        if !self.ready_at(nxt) && self.play.wait_cache {
            // starts waiting: make sure the cache works on this frame (not only every 12 frames shown)
            if !self.play.waiting {
                self.play.waiting = true;
                self.request();
            }
            // the clock waits: no frame skipping
            self.play.clock = Instant::now() - std::time::Duration::from_secs_f64(self.play.shown as f64 / fps);
            return;
        }
        self.play.waiting = false;
        let step = |steps: i64| {
            let (mut f, mut dir) = (self.pos(), self.play.dir);
            for _ in 0..steps {
                match advance(f, dir, self.play.loop_mode) {
                    Some((n, d)) => {
                        f = n;
                        dir = d;
                    }
                    None => break,
                }
            }
            (f, dir)
        };
        // real time: catch up by skipping frames if "wait for cache" is unticked
        let late = (due - self.play.shown).max(1);
        let (mut f, mut dir) = step(if self.play.wait_cache { 1 } else { late });
        // sound playing: the image follows it. A slow interface frame (not the cache) would otherwise
        // leave the image one frame further behind the sound each time, until the sound jumps back.
        if self.play.wait_cache && late > 1 && self.sound_leads() {
            let (g, d) = step(late);
            if self.ready_at(g) {
                (f, dir) = (g, d);
            }
        }
        // sped up beyond what the display refreshes: go on through the images already there, up to the first missing
        // one, instead of slowing down
        let mut played = 1;
        if self.play.wait_cache && late > 1 && self.play.speed > 100.0 {
            while played < late.min(hi - lo + 1) {
                let Some((g, d)) = advance(f, dir, self.play.loop_mode) else { break };
                if !self.ready_at(g) {
                    break;
                }
                (f, dir) = (g, d);
                played += 1;
            }
        }
        self.play.dir = dir;
        self.show_at(f);
        self.play.shown = due;
        self.play.fps_count += played as u32;
        self.play.since_request += played;
        if self.play.since_request >= 12 || f == if self.play.reverse { hi } else { lo } {
            self.request();
        }
        let el = self.play.fps_t0.elapsed().as_secs_f64();
        if el > 1.0 {
            self.play.real_fps = self.play.fps_count as f64 / el;
            self.play.fps_t0 = Instant::now();
            self.play.fps_count = 0;
        }
    }

    /// Slot image for the frame: (image, text if missing).
    pub fn image_for(&self, which: usize, f: i64) -> (Option<Arc<Frame>>, Option<String>) {
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
        let Some(c) = c else { return (None, None) };
        let f = c.shared.map(f);
        if !c.shared.has(f) || c.shared.error(f).is_some() {
            if c.seq.kind == SeqKind::Images && (f < c.first() || f > c.last()) {
                return (None, Some(crate::tf!("HORS PLAGE\n{f}", "OUT OF RANGE\n{f}")));
            }
            let mut reason = c.shared.error(f);
            if c.seq.kind == SeqKind::Images && c.seq.empty_files.contains(&f) {
                reason = Some(crate::i18n::tr("fichier vide / tronqué").into());
            }
            return (
                None,
                Some(crate::tf!(
                    "FRAME MANQUANTE\n{f}{}",
                    "MISSING FRAME\n{f}{}",
                    reason.map(|r| format!("\n{r}")).unwrap_or_default()
                )),
            );
        }
        let img = self.cache.get(&c.shared, &c.var(), f);
        // a movie that can't be decoded: the reason instead of an empty view
        let why = c.shared.movie_error().filter(|_| img.is_none());
        (img, why)
    }

    pub fn refresh_timeline(&mut self) {
        if self.asm.on {
            return self.asm_refresh_timeline();
        }
        self.timeline.first = self.play.first;
        self.timeline.last = self.play.last;
        self.timeline.frame = self.play.frame;
        self.timeline.inp = self.play.inp;
        self.timeline.out = self.play.out;
        if self.tl_refresh.elapsed().as_millis() < 150 {
            return;
        }
        self.tl_refresh = Instant::now();
        let a_frames = self.a.as_ref().map(|a| self.cache.cached_list(&a.shared, &a.var())).unwrap_or_default();
        self.timeline.cached_count = a_frames.len();
        self.timeline.cached = crate::timeline::frame_runs(a_frames);
        let off = self.b_offset();
        self.timeline.cached_b = crate::timeline::frame_runs(
            self.b
                .as_ref()
                .map(|b| self.cache.cached_list(&b.shared, &b.var()).into_iter().map(|f| f - off).collect())
                .unwrap_or_default(),
        );
        if let Some(a) = &self.a {
            for f in a.shared.bad_frames() {
                self.timeline.missing.insert(f);
            }
            if a.shared.is_movie() {
                self.play.last = a.last();
                // shorter than announced: a jump past the real end comes back to its last image
                if self.play.frame > self.play.last {
                    self.play.frame = self.play.last;
                    self.request();
                }
            }
        }
        if self.a.as_ref().map(|a| a.shared.is_still()).unwrap_or(false) {
            self.fit_range();
        }
    }

    /// Playback range: A's, or B's (realigned) when A is a still image.
    pub fn fit_range(&mut self) {
        let Some(a) = &self.a else { return };
        let (mut first, mut last) = (a.first(), a.last());
        if a.shared.is_still() {
            if let Some(b) = self.b.as_ref().filter(|b| !b.shared.is_still()) {
                let off = self.b_offset();
                first = b.first() - off;
                last = b.last() - off;
            }
        }
        if (first, last) != (self.play.first, self.play.last) {
            self.play.first = first;
            self.play.last = last;
            self.play.frame = self.play.frame.clamp(first, last);
        }
    }
}

// ====================================================================== hotkeys
use egui::Key;

pub const HK_PLAY_PAUSE: Action =
    Action::new("playback.play_pause", Group::Playback, "Lecture / pause", &[plain(Key::Space)], |app, _| {
        app.toggle_play()
    });
pub const HK_REVERSE: Action =
    Action::new("playback.reverse", Group::Playback, "Inverser le sens de lecture", &[plain(Key::J)], |app, _| {
        app.toggle_direction()
    });
pub const HK_PREV_FRAME: Action =
    Action::new("playback.prev_frame", Group::Playback, "Frame précédente", &[plain(Key::ArrowLeft)], |app, _| {
        app.step(-1)
    });
pub const HK_NEXT_FRAME: Action =
    Action::new("playback.next_frame", Group::Playback, "Frame suivante", &[plain(Key::ArrowRight)], |app, _| {
        app.step(1)
    });
pub const HK_BACK_10: Action =
    Action::new("playback.back_10", Group::Playback, "10 frames en arrière", &[shift(Key::ArrowLeft)], |app, _| {
        app.step(-10)
    });
pub const HK_FORWARD_10: Action =
    Action::new("playback.forward_10", Group::Playback, "10 frames en avant", &[shift(Key::ArrowRight)], |app, _| {
        app.step(10)
    });
pub const HK_FIRST_FRAME: Action =
    Action::new("playback.first_frame", Group::Playback, "Première frame", &[plain(Key::Home)], |app, _| {
        app.go_to_start()
    });
pub const HK_LAST_FRAME: Action =
    Action::new("playback.last_frame", Group::Playback, "Dernière frame", &[plain(Key::End)], |app, _| {
        app.go_to_end()
    });
pub const HK_SET_IN: Action =
    Action::new("playback.set_in", Group::Playback, "Point d'entrée de la boucle", &[plain(Key::I)], |app, _| {
        app.set_in_point()
    });
pub const HK_SET_OUT: Action =
    Action::new("playback.set_out", Group::Playback, "Point de sortie de la boucle", &[plain(Key::O)], |app, _| {
        app.set_out_point()
    });
pub const HK_CLEAR_IN_OUT: Action = Action::new(
    "playback.clear_in_out",
    Group::Playback,
    "Effacer les points d'entrée / sortie",
    &[alt(Key::X)],
    |app, _| app.clear_in_out(),
);

pub(super) const ACTIONS: &[Action] = &[
    HK_PLAY_PAUSE,
    HK_REVERSE,
    HK_PREV_FRAME,
    HK_NEXT_FRAME,
    HK_BACK_10,
    HK_FORWARD_10,
    HK_FIRST_FRAME,
    HK_LAST_FRAME,
    HK_SET_IN,
    HK_SET_OUT,
    HK_CLEAR_IN_OUT,
];
