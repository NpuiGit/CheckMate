//! Opening media: background preparation, loading a version, pending opens.

use super::*;

/// Information read from disk to open a sequence (EXR header, size, ffprobe).
pub struct Prep {
    pub meta: Meta,
    pub kind: FileKind,
    pub movie: Option<crate::movie::MovieInfo>,
    pub layers: Vec<String>,
    /// Cryptomatte layers of the first frame (names, manifests)
    pub crypto: Arc<Vec<crate::cryptomatte::Info>>,
    pub size: Option<(u32, u32)>,
    pub exr_half: bool,
}
pub type PrepResult = Result<Arc<Prep>, String>;

/// Sequence key (stable from one scan to the next).
pub fn seq_key(seq: &Sequence) -> String {
    if seq.kind == SeqKind::Movie {
        return scanner::norm_key(&seq.movie_path);
    }
    format!("{}|{}|{}|{}", scanner::norm_key(&seq.directory), seq.prefix, seq.ext, seq.first())
}

/// Reads from disk what's needed to open a sequence. No `&mut App`: can run in the background.
pub fn prepare_seq(seq: &Sequence) -> PrepResult {
    if seq.kind == SeqKind::Movie {
        return match movie::probe(&seq.movie_path) {
            Ok(info) => Ok(Arc::new(Prep {
                meta: info.meta.clone(),
                kind: FileKind::Movie,
                size: Some((info.width, info.height)),
                movie: Some(info),
                layers: vec![],
                crypto: Arc::default(),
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
    let mut crypto = vec![];
    if let Some((&f0, p)) = seq.frames.iter().find(|(f, _)| seq.sizes.get(f).copied().unwrap_or(1) > 0) {
        if is_exr {
            if let Ok(h) = readers::exr_headers(p) {
                meta = readers::meta_from_headers(&h);
                meta.tc_at = f0;
                layers = readers::layers_from_headers(&h);
                // Cryptomatte views right after the main layer
                crypto = crate::cryptomatte::infos(&h, p.parent());
                for (i, c) in crypto.iter().enumerate() {
                    layers.insert((1 + i).min(layers.len()), c.layer());
                }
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
    Ok(Arc::new(Prep { meta, kind, movie: None, layers, crypto: Arc::new(crypto), size, exr_half }))
}

/// Media of a file (sequence image or QuickTime) or of an image folder. No `&mut App`.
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
    let pattern = is_pattern(path);
    let same = |p: &Path| scanner::norm_key(p) == scanner::norm_key(path);
    let seq = v
        .sequences
        .iter()
        .find(|s| {
            (s.kind == SeqKind::Images && s.frames.values().any(|p| same(p)))
                || (pattern && s.kind == SeqKind::Images && same(&dir.join(s.label())))
                || (s.kind == SeqKind::Movie && same(&s.movie_path))
        })
        .cloned()
        .or_else(|| single_image(path, &dir))?;
    v.name = seq.label();
    // Media-specific path (like the browser's single files): two media dropped from the
    // same folder don't share annotations or note.
    v.path = match seq.kind {
        SeqKind::Movie => seq.movie_path.clone(),
        SeqKind::Images if seq.frames.len() == 1 => seq.frames.values().next().cloned().unwrap_or_default(),
        SeqKind::Images => dir.join(format!("{}{}{}", seq.prefix, "#".repeat(seq.padding.max(1)), seq.ext)),
    };
    v.loose = true;
    Some((v, seq))
}

/// Path of a sequence ("plate.####.exr"), which isn't a file?
pub fn is_pattern(path: &Path) -> bool {
    scanner::file_name(path).contains('#') && !path.exists()
}

/// A lone image without a frame number before its extension ("canary_wharf_2k.exr"): the folder
/// scan only groups numbered frames, so it becomes a one-frame sequence, as in the browser.
fn single_image(path: &Path, dir: &Path) -> Option<Arc<Sequence>> {
    let ext = path.extension()?.to_string_lossy().to_string();
    if !scanner::is_image_ext(&ext) || !path.is_file() {
        return None;
    }
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let mut s = Sequence::images(dir.to_path_buf(), stem, format!(".{ext}"), 0);
    s.frames.insert(1, path.to_path_buf());
    s.sizes.insert(1, std::fs::metadata(path).map(|m| m.len()).unwrap_or(0));
    s.finalize();
    s.stamp = s.disk_stamp().unwrap_or(0);
    Some(Arc::new(s))
}

/// Open action put on hold while the background task reads the server.
pub enum Deferred {
    /// play in A (browser double-click, version menu); auto = automatic B (plate…)
    LoadA(Version, Option<Arc<Sequence>>, bool),
    /// B double-click in the browser
    LoadB(Version),
    /// B change (menu, ↑/↓)
    BChanged(Option<Version>),
    /// enabling B (offered version)
    BOn,
    /// another sequence for A (B kept as is)
    SeqA(Version, Arc<Sequence>),
    /// another sequence for B
    SeqB(Version, Arc<Sequence>),
    OpenFile(PathBuf),
    OpenDropped(Vec<PathBuf>),
    /// media dropped on the header's B frame
    OpenDroppedB(PathBuf),
    /// media dropped on the header's A frame: replaces A, keeps B
    OpenDroppedA(PathBuf),
}

impl App {
    // ============================================================ loading
    /// Clip for slot `which` (0 A, 1 B). The same media in the other slot: both share its cached images.
    pub(super) fn make_clip(&mut self, v: &Version, seq: Option<Arc<Sequence>>, which: usize) -> Option<ClipState> {
        let mut v = v.clone();
        if !v.scanned {
            if !v.shot.is_empty() {
                self.ensure_scanned(&v.shot.clone(), &v.key());
                if let Some(nv) = self.version(&v.shot, &v.key()) {
                    v = nv.clone();
                }
            }
            if !v.scanned {
                let r = scanner::scan_version(&v.path);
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
        // headers / ffprobe: usually already read in the background, otherwise read here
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
        let crypto = prep.crypto.clone();
        let par_auto = meta.pixel_aspect.filter(|p| (p - 1.0).abs() > 1e-3).unwrap_or(1.0);
        let other = if which == 0 { self.b.as_ref() } else { self.a.as_ref() };
        let shared = match other.filter(|o| o.seq.same_media(&seq)) {
            Some(o) => {
                self.check_shared(&o.shared, which);
                o.shared.clone()
            }
            None => ClipShared::new(seq.clone(), movie_info),
        };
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
            crypto,
            crypto_look: None,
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

    /// Slot `which` just took the images of the other slot: checks in the background that the files haven't been
    /// written again since they were listed (`MediaChanged` otherwise).
    fn check_shared(&self, shared: &Arc<ClipShared>, which: usize) {
        let (shared, tx, ctx) = (shared.clone(), self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            if shared.seq.disk_stamp().is_some_and(|s| s != shared.seq.stamp) {
                let _ = tx.send(BgMsg::MediaChanged(shared.uid, which));
                ctx.request_repaint();
            }
        });
    }

    /// A and B hold the same media and share its cached images.
    pub fn ab_shared(&self) -> bool {
        matches!((&self.a, &self.b), (Some(a), Some(b)) if a.shared.uid == b.shared.uid)
    }

    /// Gives slot `which` its own images when it shares those of the other slot.
    pub(super) fn unshare(&mut self, which: usize) {
        if !self.ab_shared() {
            return;
        }
        let c = if which == 0 { self.a.as_mut() } else { self.b.as_mut() };
        let Some(c) = c else { return };
        let own = ClipShared::new(c.seq.clone(), c.shared.movie.clone());
        *own.size.lock() = *c.shared.size.lock();
        c.shared = own;
    }

    /// The files of a media shared by A and B were written again after the first slot read them: the slot loaded
    /// last reads them from the disk.
    pub(super) fn on_media_changed(&mut self, uid: u64, which: usize) {
        if self.ab_shared() && self.a.as_ref().is_some_and(|a| a.shared.uid == uid) {
            self.unshare(which);
            self.view.shown[which] = None;
            self.request();
        }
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
        let Some(mut clip) = self.make_clip(v, seq, 0) else { return };
        self.stop();
        if let Some(a) = self.a.as_ref().filter(|_| !self.ab_shared()) {
            self.cache.drop_clip(a.shared.uid);
        }
        self.setup_color(&mut clip);
        self.reset_speed();
        self.play.first = clip.first();
        self.play.last = clip.last();
        self.play.inp = None;
        self.play.out = None;
        // text typed in the notes of the previous version and not saved yet
        self.save_note();
        let path = clip.version.path.clone();
        let title = clip.version.name.clone();
        self.a = Some(clip);
        // sound of the replaced media: stop its decode and free its track
        self.prune_audio();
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
        if let Some(fps) = self.media_fps() {
            self.play.fps_text = fps;
        }
        self.request();
        self.save_session();
    }

    // ============================================================ opening without freezing the interface
    /// Starts an open: what must be read from the server (version scan, EXR header, ffprobe)
    /// is read in the background, then the action is done. If everything is known, it's done right away.
    pub fn defer(&mut self, d: Deferred) {
        if self.asm.on {
            return self.asm_defer(d);
        }
        let prefer = self.settings.get_str("prefer", "EXR");
        // (shot, key, path, already scanned, forced or chosen sequence)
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
                if *auto && matches!(role(v), Role::Roto | Role::Paint) {
                    if let Some(p) = self.shot_of(v).and_then(|s| s.plate(Some(v)).cloned()) {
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
        // everything already in memory: nothing to read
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
                        let r = scanner::scan_version(&path);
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

    /// Performs, in order, the opens whose preparation has arrived.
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

    /// Media of a file (sequence image or QuickTime) or of an image folder.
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

    /// Media dropped on the B frame: loaded in B, A stays (without A: opened in A).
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

    /// Drop on the A frame: replaces A without touching B (same logic as the B frame).
    pub fn open_dropped_a(&mut self, p: PathBuf) {
        if self.a.is_none() {
            return self.open_dropped(vec![p]);
        }
        match self.media_from(&p) {
            Some((v, seq)) => self.load_version(&v, Some(seq), false),
            None => self.warn(crate::tf!("Rien de lisible dans :\n{}", "Nothing readable in:\n{}", p.display())),
        }
    }

    /// Drag and drop: a media file or an image folder opens in A; a second item dropped at the same time opens in B.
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
                    // projects are only managed in the settings
                    self.warn(crate::tf!("Aucun média directement dans ce dossier :\n{}\n\nPour ouvrir un projet, ajoutez-le dans Réglages > Projets.", "No media directly in this folder:\n{}\n\nTo open a project, add it in Settings > Projects.", p.display()));
                    return;
                }
                None => self.warn(crate::tf!("Rien de lisible dans :\n{}", "Nothing readable in:\n{}", p.display())),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_image_without_frame_number_opens() {
        let dir = std::env::temp_dir().join(format!("checkmate_drop_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lone = dir.join("canary_wharf_2k.png");
        let numbered = dir.join("plate_v004.png");
        let img = image::RgbImage::new(4, 2);
        img.save(&lone).unwrap();
        img.save(&numbered).unwrap();
        std::fs::write(dir.join("notes.txt"), "x").unwrap();

        let (v, seq) = media_from_path(&lone, "EXR").expect("lone image");
        assert_eq!(seq.frames.len(), 1);
        assert_eq!(seq.frames.values().next().unwrap(), &lone);
        assert_eq!(v.path, lone);

        let (_, seq) = media_from_path(&numbered, "EXR").expect("numbered image");
        assert_eq!(seq.frames.values().next().unwrap(), &numbered);

        assert!(media_from_path(&dir.join("notes.txt"), "EXR").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
