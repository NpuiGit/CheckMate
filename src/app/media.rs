//! Ouverture des médias : préparation en tâche de fond, chargement d'une version, ouvertures en attente.

use super::*;

/// Informations lues sur le disque pour ouvrir une séquence (en-tête EXR, taille, ffprobe).
pub struct Prep {
    pub meta: Meta,
    pub kind: FileKind,
    pub movie: Option<crate::movie::MovieInfo>,
    pub layers: Vec<String>,
    pub size: Option<(u32, u32)>,
    pub exr_half: bool,
}
pub type PrepResult = Result<Arc<Prep>, String>;

/// Clé d'une séquence (stable d'un scan à l'autre).
pub fn seq_key(seq: &Sequence) -> String {
    if seq.kind == SeqKind::Movie {
        return scanner::norm_key(&seq.movie_path);
    }
    format!("{}|{}|{}|{}", scanner::norm_key(&seq.directory), seq.prefix, seq.ext, seq.first())
}

/// Lit sur le disque ce qu'il faut pour ouvrir une séquence. Sans `&mut App` : peut tourner en tâche de fond.
pub fn prepare_seq(seq: &Sequence) -> PrepResult {
    if seq.kind == SeqKind::Movie {
        return match movie::probe(&seq.movie_path) {
            Ok(info) => Ok(Arc::new(Prep {
                meta: info.meta.clone(),
                kind: FileKind::Movie,
                size: Some((info.width, info.height)),
                movie: Some(info),
                layers: vec![],
                exr_half: false,
            })),
            Err(e) => Err(crate::tf!("Impossible d'ouvrir {} :\n{e}", "Cannot open {}:\n{e}", seq.label())),
        };
    }
    let mut size: Option<(u32, u32)> = None;
    let mut float_tiff = false;
    let mut exr_half = false;
    let is_exr = seq.ext.to_lowercase() == ".exr";
    let mut meta = Meta::default();
    let mut layers = vec![];
    if let Some((&f0, p)) = seq.frames.iter().find(|(f, _)| seq.sizes.get(f).copied().unwrap_or(1) > 0) {
        if is_exr {
            if let Ok(h) = readers::exr_headers(p) {
                meta = readers::meta_from_headers(&h);
                meta.tc_at = f0;
                layers = readers::layers_from_headers(&h);
                exr_half = h.iter().all(|hd| hd.channels().iter().all(|c| c.sample_type == rusty_exr::SampleType::F16));
                if let Some(dw) = h.first().and_then(|h0| h0.display_window().or_else(|| h0.data_window())) {
                    size = Some(((dw.x_max - dw.x_min + 1).max(1) as u32, (dw.y_max - dw.y_min + 1).max(1) as u32));
                }
            }
        } else {
            if let Ok((w, h)) = image::image_dimensions(p) {
                size = Some((w, h));
            }
            let e = seq.ext.to_lowercase();
            if (e == ".tif" || e == ".tiff") && readers::tiff_is_float(p) {
                float_tiff = true;
            }
        }
    }
    let kind = if is_exr || float_tiff {
        FileKind::Exr
    } else if seq.ext.eq_ignore_ascii_case(".hdr") {
        FileKind::Hdr
    } else {
        FileKind::Ldr
    };
    Ok(Arc::new(Prep { meta, kind, movie: None, layers, size, exr_half }))
}

/// Média d'un fichier (image d'une séquence ou QuickTime) ou d'un dossier d'images. Sans `&mut App`.
pub fn media_from_path(path: &Path, prefer: &str) -> Option<(Version, Arc<Sequence>)> {
    if path.is_dir() {
        let mut v = version_from_path(path);
        let r = scanner::scan_version_path(path, 2);
        scanner::apply_scan(&mut v, r);
        let seq = v.best_sequence(prefer)?;
        v.scanned = true;
        return Some((v, seq));
    }
    let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let mut v = version_from_path(&dir);
    v.name = scanner::file_name(path);
    let r = scanner::scan_version_path(&dir, 0);
    scanner::apply_scan(&mut v, r);
    let same = |p: &Path| scanner::norm_key(p) == scanner::norm_key(path);
    let seq = v
        .sequences
        .iter()
        .find(|s| {
            (s.kind == SeqKind::Images && s.frames.values().any(|p| same(p)))
                || (s.kind == SeqKind::Movie && same(&s.movie_path))
        })
        .cloned()?;
    v.name = seq.label();
    // Chemin propre au média (comme les fichiers isolés du navigateur) : deux médias déposés depuis le
    // même dossier n'ont pas les mêmes annotations ni la même note.
    v.path = match seq.kind {
        SeqKind::Movie => seq.movie_path.clone(),
        SeqKind::Images if seq.frames.len() == 1 => seq.frames.values().next().cloned().unwrap_or_default(),
        SeqKind::Images => dir.join(format!("{}{}{}", seq.prefix, "#".repeat(seq.padding.max(1)), seq.ext)),
    };
    v.loose = true;
    Some((v, seq))
}

/// Action d'ouverture mise en attente pendant que la tâche de fond lit le serveur.
pub enum Deferred {
    /// lire en A (double-clic navigateur, menu des versions) ; auto = B automatique (plate…)
    LoadA(Version, Option<Arc<Sequence>>, bool),
    /// double-clic B dans le navigateur
    LoadB(Version),
    /// changement de B (menu, ↑/↓)
    BChanged(Option<Version>),
    /// activation de B (version proposée)
    BOn,
    /// autre séquence pour A (B gardée telle quelle)
    SeqA(Version, Arc<Sequence>),
    /// autre séquence pour B
    SeqB(Version, Arc<Sequence>),
    OpenFile(PathBuf),
    OpenDropped(Vec<PathBuf>),
    /// média déposé sur le cadre B de l'en-tête
    OpenDroppedB(PathBuf),
    /// média déposé sur le cadre A de l'en-tête : remplace A, garde B
    OpenDroppedA(PathBuf),
}

impl App {
    // ============================================================ chargement
    pub(super) fn make_clip(&mut self, v: &Version, seq: Option<Arc<Sequence>>) -> Option<ClipState> {
        let mut v = v.clone();
        if !v.scanned {
            if !v.shot.is_empty() {
                self.ensure_scanned(&v.shot.clone(), &v.key());
                if let Some(nv) = self.version(&v.shot, &v.key()) {
                    v = nv.clone();
                }
            }
            if !v.scanned {
                let r = scanner::scan_version_path(&v.path, pipeline::current().version_depth);
                scanner::apply_scan(&mut v, r);
            }
        }
        let prefer = self.settings.get_str("prefer", "EXR");
        let seq = match seq.or_else(|| v.best_sequence(&prefer)) {
            Some(s) => s,
            None => {
                self.warn(crate::tf!("Aucune image lisible dans\n{}", "No readable image in\n{}", v.path.display()));
                return None;
            }
        };
        // en-têtes / ffprobe : déjà lus en tâche de fond le plus souvent, sinon lus ici
        let key = seq_key(&seq);
        let prep = match self.prep_cache.get(&key) {
            Some(p) => p.clone(),
            None => {
                let p = prepare_seq(&seq);
                self.prep_cache.insert(key, p.clone());
                p
            }
        };
        let prep = match prep {
            Ok(p) => p,
            Err(e) => {
                self.warn(e);
                return None;
            }
        };
        let (meta, kind, movie_info, layers, size, exr_half) =
            (prep.meta.clone(), prep.kind, prep.movie.clone(), prep.layers.clone(), prep.size, prep.exr_half);
        let par_auto = meta.pixel_aspect.filter(|p| (p - 1.0).abs() > 1e-3).unwrap_or(1.0);
        let shared = ClipShared::new(seq.clone(), movie_info);
        if size.is_some() && shared.size.lock().is_none() {
            *shared.size.lock() = size;
        }
        Some(ClipState {
            shared,
            version: v,
            seq,
            meta,
            kind,
            layer: None,
            layers,
            colorspace: String::new(),
            colorspace_auto: String::new(),
            reason: String::new(),
            view: String::new(),
            transform: Arc::new(ColorTransform::passthrough()),
            bake: None,
            par_auto,
            par_over: None,
            exr_half,
        })
    }

    pub fn default_view(&self, cs: &str) -> String {
        let cfg = config();
        let views = cfg.views(&self.display);
        if !cs.is_empty() && cfg.is_display_referred(cs) {
            if let Some(v) = cfg.untonemapped_view(&self.display) {
                return v;
            }
        }
        let pref = self.settings.get_str("view", "");
        if views.contains(&pref) {
            pref
        } else {
            cfg.default_view_for(&self.display)
        }
    }

    pub fn load_version(&mut self, v: &Version, seq: Option<Arc<Sequence>>, auto_b: bool) {
        self.cmp.matte_src = 0;
        log::info!("lire en A : {} ({})", v.name, seq.as_ref().map(|s| s.label()).unwrap_or_default());
        let Some(mut clip) = self.make_clip(v, seq) else { return };
        self.stop();
        if let Some(a) = &self.a {
            self.cache.drop_clip(a.shared.uid);
        }
        self.setup_color(&mut clip);
        self.play.first = clip.first();
        self.play.last = clip.last();
        self.play.inp = None;
        self.play.out = None;
        if let Some(m) = &clip.shared.movie {
            self.play.fps_text = format!("{}", (m.fps * 1000.0).round() / 1000.0);
        }
        let path = clip.version.path.clone();
        let title = clip.version.name.clone();
        self.a = Some(clip);
        self.load_notes_ui(&path);
        self.timeline.inp = None;
        self.timeline.out = None;
        self.timeline.missing = self.a.as_ref().unwrap().shared.bad_frames().into_iter().collect();
        self.view.need_fit = true;
        self.cmp.wipe_pos = None;
        self.view.shown[0] = None;
        if !(self.play.first..=self.play.last).contains(&self.play.frame) {
            self.play.frame = self.play.first;
        }
        self.last_title = format!("{APP_NAME} {} — {title}", crate::dev_builds_ui::version_label());
        if auto_b {
            self.auto_pair(v);
        }
        self.request();
        self.save_session();
    }

    // ============================================================ ouvertures sans geler l'interface
    /// Lance une ouverture : ce qu'il faut lire sur le serveur (scan de version, en-tête EXR, ffprobe)
    /// est lu en tâche de fond, puis l'action est faite. Si tout est déjà connu, elle est faite tout de suite.
    pub fn defer(&mut self, d: Deferred) {
        let prefer = self.settings.get_str("prefer", "EXR");
        // (shot, clé, chemin, déjà scannée, séquence imposée ou choisie)
        let mut needs: Vec<(String, String, PathBuf, bool, Option<Arc<Sequence>>)> = vec![];
        let mut paths: Vec<PathBuf> = vec![];
        let mut add = |app: &App, v: &Version, seq: Option<Arc<Sequence>>| {
            let tv = app.version(&v.shot, &v.key()).cloned().unwrap_or_else(|| v.clone());
            let seq = seq.or_else(|| if tv.scanned { tv.best_sequence(&prefer) } else { None });
            needs.push((tv.shot.clone(), tv.key(), tv.path.clone(), tv.scanned || seq.is_some(), seq));
        };
        let mut label = String::new();
        match &d {
            Deferred::LoadA(v, seq, auto) => {
                add(self, v, seq.clone());
                label = v.name.clone();
                if *auto && matches!(role(&v.dept), Role::Roto | Role::Paint) {
                    if let Some(p) = self.shot(&v.shot).and_then(|s| s.plate(Some(v)).cloned()) {
                        add(self, &p, None);
                    }
                }
            }
            Deferred::LoadB(v) | Deferred::BChanged(Some(v)) => {
                add(self, v, None);
                label = v.name.clone();
            }
            Deferred::BChanged(None) => {}
            Deferred::BOn => {
                if let Some(c) = self.a.as_ref().and_then(|a| self.default_b(&a.version)) {
                    add(self, &c, None);
                    label = c.name.clone();
                }
            }
            Deferred::SeqA(v, s) | Deferred::SeqB(v, s) => {
                add(self, v, Some(s.clone()));
                label = v.name.clone();
            }
            Deferred::OpenFile(p) => {
                paths.push(p.clone());
                label = scanner::file_name(p);
            }
            Deferred::OpenDroppedB(p) | Deferred::OpenDroppedA(p) => {
                paths.push(p.clone());
                label = scanner::file_name(p);
            }
            Deferred::OpenDropped(ps) => {
                paths.extend(ps.iter().take(2).cloned());
                label = ps.first().map(|p| scanner::file_name(p)).unwrap_or_default();
            }
        }
        // déjà tout en mémoire : rien à lire
        let missing = |app: &App, n: &(String, String, PathBuf, bool, Option<Arc<Sequence>>)| {
            !n.3 || n.4.as_ref().map(|s| !app.prep_cache.contains_key(&seq_key(s))).unwrap_or(false)
        };
        let busy = !self.deferred.is_empty();
        if !busy && paths.is_empty() && !needs.iter().any(|n| missing(self, n)) {
            self.do_deferred(d);
            return;
        }
        self.defer_gen += 1;
        let gen = self.defer_gen;
        self.deferred.push_back((gen, d, false));
        if !label.is_empty() {
            self.toast = Some((crate::tf!("Ouverture de {label}…", "Opening {label}…"), Instant::now()));
        }
        let known: HashSet<String> = self.prep_cache.keys().cloned().collect();
        let depth = pipeline::current().version_depth;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let mut scans = vec![];
            let mut preps: Vec<(String, PrepResult)> = vec![];
            let mut medias = vec![];
            let prep = |seq: &Arc<Sequence>, preps: &mut Vec<(String, PrepResult)>| {
                let k = seq_key(seq);
                if !known.contains(&k) && !preps.iter().any(|(x, _)| *x == k) {
                    let r = std::panic::catch_unwind(|| prepare_seq(seq))
                        .unwrap_or_else(|_| Err(crate::i18n::tr("erreur de lecture").into()));
                    preps.push((k, r));
                }
            };
            for (shot, key, path, scanned, seq) in needs {
                let seq = match (seq, scanned) {
                    (Some(s), _) => Some(s),
                    (None, true) => None,
                    (None, false) => {
                        let r = scanner::scan_version_path(&path, depth);
                        let mut tv = Version::default();
                        scanner::apply_scan(
                            &mut tv,
                            VersionScan { sequences: r.sequences.clone(), error: r.error.clone() },
                        );
                        scans.push((shot, key, r));
                        tv.best_sequence(&prefer)
                    }
                };
                if let Some(s) = seq {
                    prep(&s, &mut preps);
                }
            }
            for p in paths {
                let m = media_from_path(&p, &prefer);
                if let Some((_, s)) = &m {
                    prep(s, &mut preps);
                }
                medias.push((p, m));
            }
            let _ = tx.send(BgMsg::Prepared(gen, scans, preps, medias));
            ctx.request_repaint();
        });
    }

    /// Fait, dans l'ordre, les ouvertures dont la préparation est arrivée.
    pub(super) fn run_deferred(&mut self) {
        while self.deferred.front().map(|d| d.2).unwrap_or(false) {
            let (_, d, _) = self.deferred.pop_front().unwrap();
            self.do_deferred(d);
        }
    }

    pub(super) fn do_deferred(&mut self, d: Deferred) {
        match d {
            Deferred::LoadA(v, seq, auto) => self.load_version(&v, seq, auto),
            Deferred::LoadB(v) => {
                if self.a.is_none() {
                    self.load_version(&v, None, true);
                } else {
                    self.read_in_b(&v);
                }
            }
            Deferred::BChanged(v) => self.b_changed(v.as_ref()),
            Deferred::BOn => self.b_toggled(true),
            Deferred::SeqA(v, s) => {
                let (b, mode) = (self.b.as_ref().map(|b| (b.version.clone(), b.seq.clone())), self.cmp.mode);
                self.load_version(&v, Some(s), false);
                if let Some((bv, bs)) = b {
                    self.set_b(Some(&bv), Some(bs));
                    self.cmp.b_enabled = true;
                    self.set_mode(mode);
                }
            }
            Deferred::SeqB(v, s) => {
                self.set_b(Some(&v), Some(s));
                self.cmp.b_enabled = true;
            }
            Deferred::OpenFile(p) => self.open_file(p),
            Deferred::OpenDropped(ps) => self.open_dropped(ps),
            Deferred::OpenDroppedB(p) => self.open_dropped_b(p),
            Deferred::OpenDroppedA(p) => self.open_dropped_a(p),
        }
        if self.deferred.is_empty() {
            self.toast = None;
        }
    }

    /// Média d'un fichier (image d'une séquence ou QuickTime) ou d'un dossier d'images.
    pub(super) fn media_from(&mut self, path: &Path) -> Option<(Version, Arc<Sequence>)> {
        if let Some(m) = self.media_cache.remove(path) {
            return m;
        }
        let prefer = self.settings.get_str("prefer", "EXR");
        media_from_path(path, &prefer)
    }

    pub fn open_file(&mut self, path: PathBuf) {
        let Some((v, seq)) = self.media_from(&path) else {
            self.warn(crate::tf!("Format non reconnu :\n{}", "Unrecognised format:\n{}", path.display()));
            return;
        };
        self.load_version(&v, Some(seq), false);
        self.set_b(None, None);
        self.set_mode(Mode::A);
    }

    /// Glisser-déposer : un dossier projet devient la racine du navigateur ; un média ou un dossier
    /// d'images s'ouvre en A ; un second élément déposé en même temps s'ouvre en B.
    /// Média déposé sur le cadre B : chargé en B, A reste en place (sans A : ouvert en A).
    pub fn open_dropped_b(&mut self, p: PathBuf) {
        if self.a.is_none() {
            return self.open_dropped(vec![p]);
        }
        match self.media_from(&p) {
            Some((v, seq)) => {
                self.set_b(Some(&v), Some(seq));
                if self.b.is_some() {
                    self.cmp.b_enabled = true;
                    self.center_wipe();
                    if matches!(self.cmp.mode, Mode::A | Mode::B) {
                        let m =
                            self.cmp.restore.take().filter(|m| !matches!(m, Mode::A | Mode::B)).unwrap_or(Mode::Side);
                        self.set_mode(m);
                    }
                }
            }
            None => self.warn(crate::tf!("Rien de lisible dans :\n{}", "Nothing readable in:\n{}", p.display())),
        }
    }

    /// Dépôt sur le cadre A : remplace A sans toucher à B (même logique que le cadre B).
    pub fn open_dropped_a(&mut self, p: PathBuf) {
        if self.a.is_none() {
            return self.open_dropped(vec![p]);
        }
        match self.media_from(&p) {
            Some((v, seq)) => self.load_version(&v, Some(seq), false),
            None => self.warn(crate::tf!("Rien de lisible dans :\n{}", "Nothing readable in:\n{}", p.display())),
        }
    }

    pub fn open_dropped(&mut self, paths: Vec<PathBuf>) {
        let mut slot = 0;
        for p in paths.into_iter().take(2) {
            let media = self.media_from(&p);
            match media {
                Some((v, seq)) => {
                    if slot == 0 {
                        self.load_version(&v, Some(seq), false);
                        self.set_b(None, None);
                        self.set_mode(Mode::A);
                    } else {
                        self.set_b(Some(&v), Some(seq));
                        if self.b.is_some() {
                            self.cmp.b_enabled = true;
                            self.center_wipe();
                            self.set_mode(Mode::Side);
                        }
                    }
                    slot += 1;
                }
                None if p.is_dir() && slot == 0 => {
                    // pas d'images directement dedans : dossier projet
                    self.browser.root_text = p.to_string_lossy().to_string();
                    self.scan_root();
                    return;
                }
                None => self.warn(crate::tf!("Rien de lisible dans :\n{}", "Nothing readable in:\n{}", p.display())),
            }
        }
    }
}
