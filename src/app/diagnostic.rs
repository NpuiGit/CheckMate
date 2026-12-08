//! Diagnostic de vitesse (lecture du disque, décodage).

use super::*;

impl App {
    // ============================================================ diagnostic
    pub fn speed_diagnostic(&mut self) {
        let Some(a) = &self.a else {
            self.warn(crate::i18n::tr("Chargez d'abord une séquence d'images en A."));
            return;
        };
        if a.seq.kind != SeqKind::Images {
            self.warn(crate::i18n::tr("Chargez d'abord une séquence d'images en A."));
            return;
        }
        let cached = self.cache.cached_frames(&a.shared, &a.var());
        let frames: Vec<i64> = a.seq.frames.keys().copied().filter(|f| a.shared.has(*f)).collect();
        let mut fresh: Vec<i64> = frames.iter().copied().filter(|f| !cached.contains(f)).collect();
        if fresh.is_empty() {
            fresh = frames.clone();
        }
        let step = (fresh.len() / 12).max(1);
        let mut pick: Vec<i64> = fresh.iter().step_by(step).take(12).copied().collect();
        if pick.len() < 2 {
            pick = frames.iter().take(12).copied().collect();
        }
        let paths: Vec<PathBuf> = pick.iter().map(|f| a.seq.frames[f].clone()).collect();
        let layer = a.layer.clone();
        let workers = self.cache.n_workers;
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        self.dialog = Some(Dialog {
            title: APP_NAME.into(),
            body: crate::tf!(
                "Diagnostic en cours sur {} images de {}…",
                "Running diagnostic on {} images of {}…",
                paths.len(),
                a.label()
            ),
        });
        std::thread::spawn(move || {
            let r = (|| -> Result<String, String> {
                use std::time::Instant;
                let half = (paths.len() / 2).max(1);
                let t = Instant::now();
                let mut nb = 0usize;
                for p in &paths[..half] {
                    nb += std::fs::read(p).map_err(|e| e.to_string())?.len();
                }
                let dt = t.elapsed().as_secs_f64();
                let seq_mbs = nb as f64 / dt / 1048576.0;
                let seq_ms = 1000.0 * dt / half as f64;
                let size_mb = nb as f64 / half as f64 / 1048576.0;
                let rest: Vec<PathBuf> = if paths.len() > half { paths[half..].to_vec() } else { paths.clone() };
                let t = Instant::now();
                let pool = rayon::ThreadPoolBuilder::new().num_threads(workers.min(rest.len()).max(1)).build().unwrap();
                let nb: usize = pool.install(|| {
                    use rayon::prelude::*;
                    rest.par_iter().map(|p| std::fs::read(p).map(|b| b.len()).unwrap_or(0)).sum()
                });
                let dt = t.elapsed().as_secs_f64();
                let par_mbs = nb as f64 / dt / 1048576.0;
                let bytes = std::fs::read(&paths[0]).map_err(|e| e.to_string())?;
                let _ = readers::decode_image(&bytes, &paths[0], layer.as_deref(), false)?;
                let t = Instant::now();
                let mut fr = None;
                for _ in 0..3 {
                    fr = Some(readers::decode_image(&bytes, &paths[0], layer.as_deref(), false)?);
                }
                let dec_ms = 1000.0 * t.elapsed().as_secs_f64() / 3.0;
                let fr = fr.unwrap();
                let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
                let cpu_ips = workers.min(cores) as f64 * 1000.0 / dec_ms.max(1e-3);
                let net_ips = par_mbs / size_mb.max(1e-6);
                let best = cpu_ips.min(net_ips);
                let neck = if net_ips < cpu_ips {
                    crate::i18n::tr("le RÉSEAU (lecture des fichiers)")
                } else {
                    crate::i18n::tr("le PROCESSEUR (décodage)")
                };
                Ok(crate::tf!("Image : {}×{}, {:.1} Mo par fichier\n\nRéseau : {:.0} Mo/s un fichier à la fois ({:.0} ms/image), {:.0} Mo/s en parallèle → {:.1} img/s max\nDécodage (en mémoire) : {:.0} ms/image (sur un cœur)\nConversion couleur : sur la carte graphique (0 ms)\nProcesseur : {} cœurs, {} lecteurs → {:.1} img/s max\n\nDébit attendu ≈ {:.1} img/s. Facteur limitant : {}.\n\nLe réseau est mesuré sur des images pas encore en cache ; si Windows les a déjà lues récemment, la mesure peut être optimiste.", "Image: {}×{}, {:.1} MB per file\n\nNetwork: {:.0} MB/s one file at a time ({:.0} ms/image), {:.0} MB/s in parallel → {:.1} img/s max\nDecoding (in memory): {:.0} ms/image (on one core)\nColour conversion: on the graphics card (0 ms)\nCPU: {} cores, {} readers → {:.1} img/s max\n\nExpected throughput ≈ {:.1} img/s. Limiting factor: {}.\n\nThe network is measured on images not yet cached; if Windows read them recently, the measurement may be optimistic.",
                    fr.w, fr.h, size_mb, seq_mbs, seq_ms, par_mbs, net_ips, dec_ms, cores, workers, cpu_ips, best, neck
                ))
            })();
            let _ = tx.send(BgMsg::Diag(r));
            ctx.request_repaint();
        });
    }
}
