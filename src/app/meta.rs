//! Infos et métadonnées des médias affichés.

use super::*;

/// Métadonnées complètes d'un fichier, en texte (ffprobe, en-tête EXR, ou taille d'image).
pub fn read_metadata_list(p: &Path, movie: bool) -> Vec<(String, String)> {
    let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if movie {
        movie::metadata(p)
    } else if e == "exr" {
        readers::exr_attr_list(p)
    } else {
        let mut v = vec![(crate::i18n::tr("format").to_string(), e.to_uppercase())];
        if let Ok((w, h)) = image::image_dimensions(p) {
            v.push(("resolution".into(), format!("{w} × {h}")));
        }
        if let Ok(md) = std::fs::metadata(p) {
            v.push(("size".into(), format!("{} bytes", md.len())));
        }
        v
    }
}

/// Fenêtres d'infos et de métadonnées.
pub struct MediaInfo {
    /// fenêtre d'infos sur les médias ouverte
    pub open: bool,
    /// bouton i : 0 = infos générales, 1 = métadonnées
    pub kind: u8,
    /// métadonnées déjà lues, par fichier
    pub cache: HashMap<PathBuf, Arc<Vec<(String, String)>>>,
    /// métadonnées en cours de lecture, et dernières affichées par slot (pendant la lecture d'une séquence)
    pub inflight: Option<PathBuf>,
    pub last: [Option<(PathBuf, Arc<Vec<(String, String)>>)>; 2],
}

impl App {
    /// Fichier affiché par un slot à la frame courante (film : le fichier du film).
    pub fn slot_file(&self, which: usize) -> Option<PathBuf> {
        let c = if which == 0 { self.a.as_ref()? } else { self.b.as_ref()? };
        if c.seq.kind == SeqKind::Movie {
            return Some(c.seq.movie_path.clone());
        }
        let f = if which == 0 { self.play.frame } else { self.play.frame + self.b_offset() };
        let f = c.shared.map(f);
        c.seq.frames.get(&f).or_else(|| c.seq.frames.values().next()).cloned()
    }

    /// Métadonnées complètes du fichier affiché par un slot (lues une fois par fichier).
    /// Lue en tâche de fond (une lecture à la fois, aucune pendant la lecture) : en attendant,
    /// on garde les dernières métadonnées affichées pour ce slot.
    pub fn slot_metadata(&mut self, which: usize) -> Option<(PathBuf, Arc<Vec<(String, String)>>)> {
        let which = which.min(1);
        let p = self.slot_file(which)?;
        if let Some(m) = self.meta.cache.get(&p) {
            self.meta.last[which] = Some((p.clone(), m.clone()));
            return Some((p, m.clone()));
        }
        if self.meta.inflight.is_none() && !self.play.playing {
            self.meta.inflight = Some(p.clone());
            let movie = self.slot_is_movie(which);
            let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
            std::thread::spawn(move || {
                let list = std::panic::catch_unwind(|| read_metadata_list(&p, movie)).unwrap_or_default();
                let _ = tx.send(BgMsg::Meta(p, Arc::new(list)));
                ctx.request_repaint();
            });
        }
        self.meta.last[which].clone()
    }
    pub(super) fn slot_is_movie(&self, which: usize) -> bool {
        (if which == 0 { self.a.as_ref() } else { self.b.as_ref() })
            .map(|c| c.seq.kind == SeqKind::Movie)
            .unwrap_or(false)
    }
}
