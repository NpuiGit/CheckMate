//! Full-screen scrubbing: Ctrl + drag in the viewer moves through the shot, stopping at both ends.

use super::*;

/// Seconds without scrubbing before the mini timeline fades out.
pub const SCRUB_IDLE_S: f32 = 1.0;

/// Ctrl + drag scrubbing in full screen, and the mini timeline's visibility.
#[derive(Default)]
pub struct Scrub {
    /// a Ctrl + drag is in progress
    pub active: bool,
    /// fractional frame position, so slow mouse moves still add up
    pos: f64,
    /// last scrub start or move: the mini timeline hides `SCRUB_IDLE_S` after it
    pub last: Option<Instant>,
}

impl App {
    /// Starts a scrub at the current frame; playback stops.
    pub fn scrub_start(&mut self) {
        self.stop();
        self.play.scrub.active = true;
        self.play.scrub.pos = self.play.frame as f64;
        self.play.scrub.last = Some(Instant::now());
    }

    /// Moves by `frames` (may be fractional); stops at the first and last frames, no loop.
    /// Ends the scrub if playback was resumed meanwhile.
    pub fn scrub_by(&mut self, frames: f64) {
        if !self.play.scrub.active || self.a.is_none() {
            return;
        }
        if self.play.playing {
            self.play.scrub.active = false;
            return;
        }
        if frames == 0.0 {
            return;
        }
        let (lo, hi) = (self.play.first as f64, self.play.last as f64);
        self.play.scrub.pos = (self.play.scrub.pos + frames).clamp(lo, hi);
        self.play.scrub.last = Some(Instant::now());
        let f = self.play.scrub.pos.round() as i64;
        if f != self.play.frame {
            self.set_frame(f);
        }
    }

    pub fn scrub_end(&mut self) {
        self.play.scrub.active = false;
    }

    /// Time left before the mini timeline starts to fade out (None: hidden).
    pub fn scrub_shown_for(&self) -> Option<f32> {
        if !self.layout.viewer_full || self.play.playing || self.a.is_none() {
            return None;
        }
        let left = SCRUB_IDLE_S - self.play.scrub.last?.elapsed().as_secs_f32();
        (left > 0.0).then_some(left)
    }
}
