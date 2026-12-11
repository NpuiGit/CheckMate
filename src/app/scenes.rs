//! Scene detection: the movie in A (or in B when A isn't one) is analysed in the background, its shot changes
//! become notches on the timeline. Notches are saved with the movie's notes.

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
}

impl Default for Scenes {
    fn default() -> Self {
        Scenes { shown: true, target: None, cuts: None, job: None }
    }
}

impl App {
    /// Movie that scene detection works on: A if it's a movie, otherwise B. None for image sequences.
    fn scenes_target(&self) -> Option<(usize, PathBuf)> {
        [&self.a, &self.b]
            .iter()
            .enumerate()
            .find_map(|(i, c)| c.as_ref().filter(|c| c.shared.is_movie()).map(|c| (i, c.version.path.clone())))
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
            self.scenes.target = target;
        }
        if let Some(r) = self.scenes.job.as_ref().and_then(|j| j.take()) {
            self.scenes.job = None;
            match r {
                Ok(cuts) => {
                    let n = cuts.len();
                    self.scenes.cuts = Some(cuts);
                    self.scenes.shown = true;
                    self.save_cuts();
                    self.toast = Some((
                        crate::tf!("{n} changement(s) de plan détecté(s)", "{n} shot change(s) detected"),
                        Instant::now(),
                    ));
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
        self.scenes.job = Some(crate::scenes::Job::start(&c.seq.movie_path, &info, move || ctx.request_repaint()));
    }

    /// Deletes every notch of the movie (back to "not analysed").
    pub fn scenes_clear(&mut self) {
        self.scenes.job = None;
        self.scenes.cuts = None;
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
        n.save();
    }
}
