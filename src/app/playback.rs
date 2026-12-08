//! Lecture : frame courante, plage, timecode, cadence, timeline.

use super::*;

/// Lecture : frame courante, plage, entrée / sortie, cadence, boucle.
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
    /// mode de lecture : 0 pas de boucle, 1 boucle, 2 ping-pong
    pub loop_mode: u8,
    /// sens de lecture (ping-pong) : +1 ou -1
    pub dir: i64,
    pub wait_cache: bool,
    /// timecode : partir de 0 au début du shot même si le média a un timecode
    pub tc_zero: bool,
}

impl App {
    // ============================================================ lecture
    pub fn b_offset(&self) -> i64 {
        match (&self.a, &self.b) {
            (Some(a), Some(b)) => {
                self.cmp.b_offset_user + if self.cmp.align_starts { b.first() - a.first() } else { 0 }
            }
            _ => 0,
        }
    }
    pub fn lo(&self) -> i64 {
        self.play.inp.unwrap_or(self.play.first)
    }
    pub fn hi(&self) -> i64 {
        self.play.out.unwrap_or(self.play.last)
    }

    pub fn b_active(&self) -> bool {
        self.b.is_some() && self.cmp.mode != Mode::A
    }

    pub fn request(&mut self) {
        let Some(a) = &self.a else { return };
        let mut reqs = vec![a.request(0)];
        if let Some(b) = &self.b {
            if self.cmp.mode != Mode::A {
                reqs.push(b.request(self.b_offset()));
            }
        }
        let (lo, hi) = (self.lo(), self.hi());
        self.cache.request(&reqs, self.play.frame, lo, hi);
    }

    pub fn set_frame(&mut self, f: i64) {
        if self.a.is_none() {
            return;
        }
        self.play.frame = f.clamp(self.play.first, self.play.last);
        if !self.play.playing {
            self.request();
        }
    }

    pub fn step(&mut self, d: i64) {
        if self.play.playing {
            self.stop();
        }
        let (lo, hi) = (self.lo(), self.hi());
        let mut f = self.play.frame + d;
        if f > hi {
            f = if self.play.loop_mode == 1 { lo } else { hi };
        }
        if f < lo {
            f = if self.play.loop_mode == 1 { hi } else { lo };
        }
        self.set_frame(f);
    }

    /// Timecode HH:MM:SS:FF de la frame `f` de A : celui des métadonnées s'il existe, sinon 0 au début du shot.
    pub fn timecode(&self, f: i64) -> String {
        let Some(a) = &self.a else { return String::new() };
        let fps = a.shared.movie.as_ref().map(|m| m.fps).unwrap_or_else(|| self.fps()).round().max(1.0) as i64;
        let total = match a.meta.timecode.filter(|_| !self.play.tc_zero) {
            Some([h, m, s, fr]) => ((h as i64 * 60 + m as i64) * 60 + s as i64) * fps + fr as i64 + (f - a.meta.tc_at),
            None => f - self.play.first,
        };
        let day = 24 * 3600 * fps;
        let t = total.rem_euclid(day);
        format!("{:02}:{:02}:{:02}:{:02}", t / (3600 * fps), (t / (60 * fps)) % 60, (t / fps) % 60, t % fps)
    }

    /// Textes du cartouche de frame : grand (n° ou timecode) et compteur « n / total ».
    pub fn frame_labels(&self, f: i64) -> (String, String) {
        let big = if self.view.show_tc { self.timecode(f) } else { format!("{f}") };
        (big, format!("{} / {}", f - self.play.first + 1, self.play.last - self.play.first + 1))
    }

    pub fn fps(&self) -> f64 {
        self.play.fps_text.replace(',', ".").trim().parse::<f64>().ok().filter(|v| *v >= 1.0).unwrap_or(25.0)
    }

    pub fn toggle_play(&mut self) {
        if self.play.playing {
            self.stop();
        } else if self.a.is_some() {
            self.play.playing = true;
            self.play.dir = 1;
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

    pub fn ready(&self, c: &ClipState, f: i64) -> bool {
        let f = c.shared.map(f);
        if !c.shared.has(f) || c.shared.error(f).is_some() {
            return true; // frame manquante : on l'affiche (en rouge) sans attendre
        }
        self.cache.contains(&c.shared, &c.var(), f)
    }

    /// Avance la lecture selon l'horloge (appelé à chaque image de l'interface).
    pub fn tick(&mut self) {
        if !self.play.playing || self.a.is_none() {
            return;
        }
        let fps = self.fps();
        let due = (self.play.clock.elapsed().as_secs_f64() * fps).floor() as i64;
        if due <= self.play.shown {
            return;
        }
        let (lo, hi) = (self.lo(), self.hi());
        // frame suivante selon le mode de lecture (pas de boucle / boucle / ping-pong)
        let advance = |f: i64, dir: i64, mode: u8| -> Option<(i64, i64)> {
            let n = f + dir;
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
        let Some((nxt, _)) = advance(self.play.frame, self.play.dir, self.play.loop_mode) else {
            self.stop();
            return;
        };
        let a = self.a.as_ref().unwrap();
        let off = self.b_offset();
        let ready = self.ready(a, nxt) && (!self.b_active() || self.ready(self.b.as_ref().unwrap(), nxt + off));
        if !ready && self.play.wait_cache {
            self.play.waiting = true;
            // l'horloge attend : pas de saut de frame
            self.play.clock = Instant::now() - std::time::Duration::from_secs_f64(self.play.shown as f64 / fps);
            return;
        }
        self.play.waiting = false;
        // temps réel : on rattrape le retard en sautant des frames si « attendre le cache » est décoché
        let mut steps = 1;
        if !self.play.wait_cache {
            steps = (due - self.play.shown).max(1);
        }
        let (mut f, mut dir) = (self.play.frame, self.play.dir);
        for _ in 0..steps {
            match advance(f, dir, self.play.loop_mode) {
                Some((n, d)) => {
                    f = n;
                    dir = d;
                }
                None => break,
            }
        }
        self.play.dir = dir;
        self.play.frame = f;
        self.play.shown = due;
        self.play.fps_count += 1;
        if self.play.fps_count.is_multiple_of(12) || f == lo {
            self.request();
        }
        let el = self.play.fps_t0.elapsed().as_secs_f64();
        if el > 1.0 {
            self.play.real_fps = self.play.fps_count as f64 / el;
            self.play.fps_t0 = Instant::now();
            self.play.fps_count = 0;
        }
    }

    /// Image d'un slot pour la frame : (image, texte si manquante).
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
        (self.cache.get(&c.shared, &c.var(), f), None)
    }

    pub fn refresh_timeline(&mut self) {
        self.timeline.first = self.play.first;
        self.timeline.last = self.play.last;
        self.timeline.frame = self.play.frame;
        self.timeline.inp = self.play.inp;
        self.timeline.out = self.play.out;
        if self.tl_refresh.elapsed().as_millis() < 150 {
            return;
        }
        self.tl_refresh = Instant::now();
        self.timeline.cached =
            self.a.as_ref().map(|a| self.cache.cached_frames(&a.shared, &a.var())).unwrap_or_default();
        let off = self.b_offset();
        self.timeline.cached_b = self
            .b
            .as_ref()
            .map(|b| self.cache.cached_frames(&b.shared, &b.var()).into_iter().map(|f| f - off).collect())
            .unwrap_or_default();
        if let Some(a) = &self.a {
            for f in a.shared.bad_frames() {
                self.timeline.missing.insert(f);
            }
            if a.shared.is_movie() {
                self.play.last = a.last();
            }
        }
        if self.a.as_ref().map(|a| a.shared.is_still()).unwrap_or(false) {
            self.fit_range();
        }
    }

    /// Plage de lecture : celle de A, ou celle de B (recalée) quand A est une image fixe.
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
