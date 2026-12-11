//! Scene detection: the movie in A (or in B: chosen with a right click when both are movies, B when only B is
//! one) is analysed in the background, its shot changes become notches on the timeline. Notches are saved with
//! the movie's notes.

use super::*;

pub struct Scenes {
    /// notches shown (button clicked again: hidden, kept)
    pub shown: bool,
    /// movie the notches belong to: slot (0 A, 1 B) and version path
    pub target: Option<(usize, PathBuf)>,
    /// notches of the target in its own frame numbers (None: not analysed)
    pub cuts: Option<Vec<i64>>,
    /// analysis running
    pub job: Option<crate::scenes::Job>,
    /// slot chosen when A and B are both movies (0 A, the default; 1 B)
    pub source: usize,
    /// project shot of each part of the edit (found by the analysis)
    pub matches: Vec<crate::shotmatch::ShotMatch>,
    /// look for the project shots during the analysis (right-click checkbox)
    pub match_on: bool,
}

impl Default for Scenes {
    fn default() -> Self {
        Scenes { shown: true, target: None, cuts: None, job: None, source: 0, matches: vec![], match_on: true }
    }
}

impl App {
    /// Movie of a slot (0 A, 1 B), if that slot holds one.
    fn scenes_movie(&self, slot: usize) -> Option<PathBuf> {
        let c = if slot == 0 { &self.a } else { &self.b };
        c.as_ref().filter(|c| c.shared.is_movie()).map(|c| c.version.path.clone())
    }

    /// Movie that scene detection works on: the chosen slot when both are movies, otherwise the one movie.
    /// None for image sequences.
    fn scenes_target(&self) -> Option<(usize, PathBuf)> {
        let first = self.scenes.source.min(1);
        [first, 1 - first].into_iter().find_map(|i| self.scenes_movie(i).map(|p| (i, p)))
    }

    /// A and B are both movies: the right-click menu offers the choice.
    pub fn scenes_can_choose(&self) -> bool {
        self.scenes_movie(0).is_some() && self.scenes_movie(1).is_some()
    }

    /// Slot whose notches are shown (0 A, 1 B).
    pub fn scenes_slot(&self) -> Option<usize> {
        self.scenes.target.as_ref().map(|(i, _)| *i)
    }

    /// Picks A or B (both movies): its saved notches show up, the analysis of the other stops.
    pub fn scenes_choose(&mut self, slot: usize) {
        self.scenes.source = slot;
        self.sync_scenes();
    }

    /// Timeline frame = target frame - this (B is shifted by its offset).
    fn scenes_offset(&self) -> i64 {
        match &self.scenes.target {
            Some((1, _)) => self.b_offset(),
            _ => 0,
        }
    }

    /// Can a scene detection run (a movie is loaded)?
    pub fn scenes_available(&self) -> bool {
        self.scenes.target.is_some()
    }

    /// Analysis done and notches shown: the button is lit.
    pub fn scenes_active(&self) -> bool {
        self.scenes.shown && self.scenes.cuts.is_some()
    }

    /// Each frame: follows the loaded movie, collects the analysis result, gives the notches to the timeline.
    pub fn sync_scenes(&mut self) {
        let target = self.scenes_target();
        if target != self.scenes.target {
            self.scenes.job = None;
            self.scenes.cuts = target.as_ref().and_then(|(_, p)| self.store.notes(p).cuts.clone());
            self.scenes.matches = target.as_ref().map(|(_, p)| self.store.notes(p).shots.clone()).unwrap_or_default();
            self.scenes.target = target;
        }
        if let Some(r) = self.scenes.job.as_ref().and_then(|j| j.take()) {
            self.scenes.job = None;
            match r {
                Ok(found) => {
                    let n = found.cuts.len();
                    self.scenes.cuts = Some(found.cuts);
                    let mut msg = crate::tf!("{n} changement(s) de plan détecté(s)", "{n} shot change(s) detected");
                    if let Some(m) = found.matches {
                        msg += &crate::tf!(
                            ", {} plan(s) retrouvé(s) dans le projet",
                            ", {} found in the project",
                            m.len()
                        );
                        self.scenes.matches = m;
                    }
                    self.scenes.shown = true;
                    self.save_cuts();
                    self.toast = Some((msg, Instant::now()));
                }
                Err(e) if e.is_empty() => {}
                Err(e) => self.warn(e),
            }
        }
        if self.scenes.job.is_some() {
            self.ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let off = self.scenes_offset();
        self.timeline.cuts.clear();
        if let (true, Some(c)) = (self.scenes.shown, &self.scenes.cuts) {
            self.timeline.cuts.extend(c.iter().map(|f| f - off));
        }
        self.timeline.cuts_edit = self.scenes_active();
    }

    /// Analysis progress, 0 to 1, while it runs.
    pub fn scenes_progress(&self) -> Option<f32> {
        self.scenes.job.as_ref().map(|j| j.progress())
    }

    /// Button click: analyse, cancel the analysis, or hide / show the notches.
    pub fn scenes_click(&mut self) {
        if self.scenes.job.is_some() {
            self.scenes.job = None;
        } else if self.scenes.cuts.is_none() {
            self.scenes_analyse();
        } else {
            self.scenes.shown = !self.scenes.shown;
        }
    }

    /// Starts (or restarts) the analysis of the movie.
    pub fn scenes_analyse(&mut self) {
        let Some((slot, _)) = &self.scenes.target else { return };
        let Some(c) = (if *slot == 0 { self.a.as_ref() } else { self.b.as_ref() }) else { return };
        let Some(info) = c.shared.movie.clone() else { return };
        let ctx = self.ctx.clone();
        // project shots to look into (none without a project root)
        let shots = (self.scenes.match_on && !self.browser.shots.is_empty())
            .then(|| self.browser.shots.iter().map(|s| (s.name.clone(), s.path.clone())).collect());
        self.scenes.job =
            Some(crate::scenes::Job::start(&c.seq.movie_path, &info, shots, move || ctx.request_repaint()));
    }

    /// Deletes every notch of the movie (back to "not analysed").
    pub fn scenes_clear(&mut self) {
        self.scenes.job = None;
        self.scenes.cuts = None;
        self.scenes.matches.clear();
        self.save_cuts();
    }

    /// A notch edited on the timeline (timeline frames).
    pub fn scenes_edit(&mut self, hit: &crate::timeline::Hit) {
        use crate::timeline::Hit;
        let off = self.scenes_offset();
        let Some(cuts) = self.scenes.cuts.as_mut() else { return };
        match *hit {
            Hit::CutMove { from, to, done } => {
                if let Some(i) = cuts.iter().position(|c| *c == from + off) {
                    cuts[i] = to + off;
                }
                // the image follows the notch: the new shot's first frame
                self.stop();
                self.set_frame(to);
                if !done {
                    return;
                }
            }
            Hit::CutAdd(f) => cuts.push(f + off),
            Hit::CutRemove(f) => cuts.retain(|c| *c != f + off),
            _ => return,
        }
        if let Some(c) = self.scenes.cuts.as_mut() {
            c.sort_unstable();
            c.dedup();
        }
        self.save_cuts();
    }

    fn save_cuts(&mut self) {
        let Some((_, p)) = self.scenes.target.clone() else { return };
        let n = self.store.notes(&p);
        n.cuts = self.scenes.cuts.clone();
        n.shots = self.scenes.matches.clone();
        n.save();
    }

    /// Shot matching on / off (right-click checkbox, remembered).
    pub fn scenes_set_match(&mut self, on: bool) {
        self.scenes.match_on = on;
        self.settings.set("scenes/match", on);
    }

    /// Project shot of the edit at timeline frame `f` ("0030 · compositing v012 · 1012-1045"): shown while the
    /// notches are, with shot matching on, and only when a shot was found for that part of the edit.
    pub fn scenes_shot_label(&self, f: i64) -> Option<String> {
        if !self.scenes.match_on || !self.scenes_active() {
            return None;
        }
        let f = f + self.scenes_offset();
        self.scenes.matches.iter().find(|m| m.start <= f && f <= m.end).map(|m| m.label())
    }
}
