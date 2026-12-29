//! Sound: track decoding and synced playback.

use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// Sound: output, decoded tracks, source, volume.
pub struct AudioState {
    /// sound output and decoded tracks per clip (uid; None = in progress / no sound)
    pub out: crate::audio::Audio,
    pub tracks: HashMap<u64, Option<Arc<crate::audio::Track>>>,
    /// decodes in progress, per clip: setting the flag kills their ffmpeg
    pub jobs: HashMap<u64, Arc<AtomicBool>>,
    /// sound played: 1 = A, 2 = B
    pub src: u8,
    pub on: bool,
    pub volume: f32,
}

impl App {
    // ============================================================ sound
    /// Starts decoding a QuickTime clip's sound (once per clip).
    pub(super) fn ensure_audio(&mut self, which: usize) {
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
        let Some(c) = c else { return };
        let Some(m) = &c.shared.movie else { return };
        if m.audio.is_none() || self.audio.tracks.contains_key(&c.shared.uid) {
            return;
        }
        let uid = c.shared.uid;
        let duration = m.audio.as_ref().map(|a| a.duration).filter(|d| *d > 0.0).unwrap_or(m.duration);
        let path = c.seq.movie_path.clone();
        self.prune_audio();
        self.audio.tracks.insert(uid, None);
        let cancel = Arc::new(AtomicBool::new(false));
        self.audio.jobs.insert(uid, cancel.clone());
        let rate = self.audio.out.rate;
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name("cm-audio".into())
            .spawn(move || {
                let t = match crate::audio::decode(&path, rate, duration, &cancel) {
                    Ok(t) => Some(Arc::new(t)),
                    Err(e) => {
                        if !cancel.load(Ordering::Relaxed) {
                            log::warn!("sound unreadable ({}): {e}", path.display());
                        }
                        None
                    }
                };
                let _ = tx.send(BgMsg::Audio(uid, t));
            })
            .ok();
    }

    /// Forgets the tracks of clips no longer loaded in A or B and stops their decodes
    /// (a long movie's track weighs hundreds of MB: replacing the media must free it).
    pub(super) fn prune_audio(&mut self) {
        let keep: Vec<u64> = [self.a.as_ref(), self.b.as_ref()]
            .into_iter()
            .flatten()
            .map(|c| c.shared.uid)
            .chain(self.asm_uids())
            .collect();
        self.audio.tracks.retain(|k, _| keep.contains(k));
        self.audio.jobs.retain(|k, cancel| {
            let alive = keep.contains(k);
            if !alive {
                cancel.store(true, Ordering::Relaxed);
            }
            alive
        });
        self.sync_audio_memory();
    }

    /// The decoded tracks are held besides the image cache: the cache leaves them room in its budget.
    fn sync_audio_memory(&self) {
        let bytes = self.audio.tracks.values().flatten().map(|t| t.data.capacity() * 4).sum();
        self.cache.set_extra_bytes(bytes);
    }

    /// Decoded track arrived: kept only if its clip is still loaded.
    pub(super) fn audio_decoded(&mut self, uid: u64, t: Option<Arc<crate::audio::Track>>) {
        self.audio.jobs.remove(&uid);
        if let Some(slot) = self.audio.tracks.get_mut(&uid) {
            *slot = t;
        }
        self.sync_audio_memory();
    }

    /// Clip whose sound is played (A, or B if chosen and loaded).
    pub fn audio_clip(&self) -> Option<usize> {
        if self.audio.src == 2 && self.b.is_some() && self.b_active() {
            Some(1)
        } else if self.a.is_some() {
            Some(0)
        } else {
            None
        }
    }

    /// Syncs sound to the image: plays during forward playback at normal speed, otherwise silence.
    pub fn update_audio(&mut self) {
        let which = self.audio_clip();
        if let Some(w) = which {
            self.ensure_audio(w);
        }
        let c = which.and_then(|w| if w == 0 { self.a.as_ref() } else { self.b.as_ref() });
        let track = c.and_then(|c| self.audio.tracks.get(&c.shared.uid).cloned().flatten());
        self.audio.out.set_track(track.clone());
        self.audio.out.set_volume(self.audio.volume);
        let (Some(c), Some(_)) = (c, track) else { return };
        let movie_fps = c.shared.movie.as_ref().map(|m| m.fps).unwrap_or(0.0);
        // sound is only played at the movie's frame rate (otherwise it would drift constantly)
        let same_speed = movie_fps > 0.0 && self.shot_speed_ok() && (self.play_rate() - movie_fps).abs() < 0.01;
        if !self.audio.on || !self.play.playing || self.play.waiting || self.play.dir < 0 || !same_speed {
            self.audio.out.pause();
            return;
        }
        let f = self.play.frame + if which == Some(1) { self.b_offset() } else { 0 };
        // time elapsed within the frame shown: the sound runs continuously, the image by whole frames
        // (up to 42 ms at 24 fps, which would otherwise count as drift and trigger needless jumps)
        let fps = self.play_rate();
        let within = (self.play.clock.elapsed().as_secs_f64() - self.play.shown as f64 / fps).clamp(0.0, 1.0 / fps);
        let secs = (f - 1) as f64 / movie_fps + within;
        self.audio.out.play_at(secs, 0.12);
    }

    /// The shot of the edit isn't sped up nor slowed down (always true in Compare).
    fn shot_speed_ok(&self) -> bool {
        !self.asm.on || self.asm_plain_speed()
    }

    /// Sound is playing along with the image (on, forward, at the movie's frame rate, track loaded).
    pub(super) fn sound_leads(&self) -> bool {
        if !self.audio.on || !self.audio.out.ok() || self.play.dir < 0 {
            return false;
        }
        let Some(w) = self.audio_clip() else { return false };
        let c = if w == 0 { self.a.as_ref() } else { self.b.as_ref() };
        let Some(c) = c else { return false };
        let movie_fps = c.shared.movie.as_ref().map(|m| m.fps).unwrap_or(0.0);
        movie_fps > 0.0
            && self.shot_speed_ok()
            && (self.play_rate() - movie_fps).abs() < 0.01
            && matches!(self.audio.tracks.get(&c.shared.uid), Some(Some(_)))
    }
}
