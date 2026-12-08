//! Son : décodage des pistes et lecture synchronisée.

use super::*;

/// Son : sortie, pistes décodées, source, volume.
pub struct AudioState {
    /// sortie son et pistes décodées par clip (uid ; None = en cours / pas de son)
    pub out: crate::audio::Audio,
    pub tracks: HashMap<u64, Option<Arc<crate::audio::Track>>>,
    /// son joué : 1 = A, 2 = B
    pub src: u8,
    pub on: bool,
    pub volume: f32,
}

impl App {
    // ============================================================ son
    /// Lance le décodage du son d'un clip QuickTime (une fois par clip).
    pub(super) fn ensure_audio(&mut self, which: usize) {
        let c = if which == 0 { self.a.as_ref() } else { self.b.as_ref() };
        let Some(c) = c else { return };
        let Some(m) = &c.shared.movie else { return };
        if m.audio.is_none() || self.audio.tracks.contains_key(&c.shared.uid) {
            return;
        }
        let uid = c.shared.uid;
        self.audio.tracks.insert(uid, None);
        // on ne garde que les pistes des clips encore chargés
        let keep: Vec<u64> = [self.a.as_ref(), self.b.as_ref()].into_iter().flatten().map(|c| c.shared.uid).collect();
        self.audio.tracks.retain(|k, _| keep.contains(k));
        let path = c.seq.movie_path.clone();
        let rate = self.audio.out.rate;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let t = crate::audio::decode(&path, rate).ok().map(Arc::new);
            let _ = tx.send(BgMsg::Audio(uid, t));
        });
    }

    /// Clip dont on joue le son (A, ou B si choisi et chargé).
    pub fn audio_clip(&self) -> Option<usize> {
        if self.audio.src == 2 && self.b.is_some() && self.b_active() {
            Some(1)
        } else if self.a.is_some() {
            Some(0)
        } else {
            None
        }
    }

    /// Cale le son sur l'image : joue pendant la lecture avant à vitesse normale, sinon silence.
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
        // le son n'est joué qu'à la cadence du film (sinon il serait décalé en permanence)
        let same_speed = movie_fps > 0.0 && (self.fps() - movie_fps).abs() < 0.01;
        if !self.audio.on || !self.play.playing || self.play.waiting || self.play.dir < 0 || !same_speed {
            self.audio.out.pause();
            return;
        }
        let f = self.play.frame + if which == Some(1) { self.b_offset() } else { 0 };
        let secs = (f - 1) as f64 / movie_fps;
        self.audio.out.play_at(secs, 0.12);
    }
}
