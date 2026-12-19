//! Full screen: the mouse cursor hides after a second without mouse activity and comes back as soon as the mouse
//! moves, with a short fade both ways.

/// Seconds without mouse activity before the cursor starts to fade out.
pub const CURSOR_IDLE_S: f64 = 1.0;
/// Fade durations (seconds): quick when it comes back, a bit slower when it goes.
pub const CURSOR_FADE_IN_S: f32 = 0.1;
pub const CURSOR_FADE_OUT_S: f32 = 0.25;
/// Longest step taken by the fade in one frame: after a long still period, the first frame still starts the fade
/// instead of jumping to the end.
const MAX_STEP_S: f64 = 1.0 / 60.0;

/// Cursor visibility in full screen.
pub struct IdleCursor {
    /// last mouse move, click, scroll or held button (egui time, seconds); None outside full screen
    last_active: Option<f64>,
    /// time of the previous `step`
    last_step: Option<f64>,
    /// the cursor should be shown (it may still be fading in)
    target_shown: bool,
    /// 0 hidden … 1 fully shown
    pub alpha: f32,
    /// a fading cursor bitmap was given to the window (to clear once the fade is over)
    pub image_on: bool,
}

impl Default for IdleCursor {
    fn default() -> Self {
        Self { last_active: None, last_step: None, target_shown: true, alpha: 1.0, image_on: false }
    }
}

impl IdleCursor {
    /// Leaving full screen: cursor shown, timer stopped.
    pub fn reset(&mut self) {
        let image_on = self.image_on;
        *self = Self { image_on, ..Self::default() };
    }

    /// True while the cursor should be shown (or is fading in).
    pub fn shown(&self) -> bool {
        self.target_shown
    }

    /// Advances the fade to `now` (seconds). `active`: the mouse moved, clicked or scrolled, or a button is held.
    /// Returns when to repaint next (seconds from now), None when nothing more happens until the mouse moves.
    pub fn step(&mut self, now: f64, active: bool) -> Option<f64> {
        if active || self.last_active.is_none() {
            self.last_active = Some(now);
        }
        let idle = now - self.last_active.unwrap_or(now);
        let target = idle < CURSOR_IDLE_S;
        let dt = self.last_step.map_or(0.0, |t| (now - t).clamp(0.0, MAX_STEP_S)) as f32;
        self.last_step = Some(now);
        self.target_shown = target;
        self.alpha = if target {
            (self.alpha + dt / CURSOR_FADE_IN_S).min(1.0)
        } else {
            (self.alpha - dt / CURSOR_FADE_OUT_S).max(0.0)
        };
        if target && self.alpha >= 1.0 {
            Some(CURSOR_IDLE_S - idle)
        } else if (target && self.alpha < 1.0) || (!target && self.alpha > 0.0) {
            Some(0.0)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steps at 60 fps from `t0` for `secs`, returns the time reached.
    fn run(c: &mut IdleCursor, t0: f64, secs: f64, active: bool) -> f64 {
        let mut t = t0;
        while t < t0 + secs {
            t += 1.0 / 60.0;
            c.step(t, active);
        }
        t
    }

    #[test]
    fn hides_after_a_second_then_fades_out() {
        let mut c = IdleCursor::default();
        assert_eq!(c.step(10.0, false), Some(CURSOR_IDLE_S));
        // still shown just before the second
        assert!(c.step(10.9, false).is_some_and(|s| (s - 0.1).abs() < 1e-9));
        assert_eq!(c.alpha, 1.0);
        // the repaint asked for: the fade starts, one frame at a time
        assert_eq!(c.step(11.0, false), Some(0.0));
        assert!(c.alpha < 1.0 && c.alpha > 0.9, "{}", c.alpha);
        assert!(!c.shown());
        let t = run(&mut c, 11.0, CURSOR_FADE_OUT_S as f64 + 0.05, false);
        assert_eq!(c.alpha, 0.0);
        // fully hidden: no more repaints
        assert_eq!(c.step(t + 1.0 / 60.0, false), None);
    }

    #[test]
    fn mouse_move_brings_it_back_with_a_quick_fade() {
        let mut c = IdleCursor::default();
        c.step(0.0, false);
        let t = run(&mut c, 1.0, 1.0, false);
        assert_eq!(c.alpha, 0.0);
        // long still period, then a move: the fade starts at its first step, not at its end
        assert_eq!(c.step(t + 30.0, true), Some(0.0));
        assert!(c.shown());
        assert!(c.alpha > 0.0 && c.alpha < 0.5, "{}", c.alpha);
        let t = run(&mut c, t + 30.0, CURSOR_FADE_IN_S as f64 + 0.05, false);
        assert_eq!(c.alpha, 1.0);
        // and it hides again a second after the move
        assert!(c.step(t, false).is_some_and(|s| s > 0.0 && s < CURSOR_IDLE_S));
    }

    #[test]
    fn held_button_keeps_it_shown() {
        let mut c = IdleCursor::default();
        run(&mut c, 0.0, 5.0, true);
        assert_eq!(c.alpha, 1.0);
    }

    #[test]
    fn reset_shows_it_again() {
        let mut c = IdleCursor::default();
        c.step(0.0, false);
        run(&mut c, 0.0, 2.0, false);
        assert!(!c.shown());
        c.reset();
        assert!(c.shown());
        assert_eq!(c.alpha, 1.0);
    }
}
