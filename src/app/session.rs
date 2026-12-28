//! Window layout and session (persisted settings, restore at launch).

use super::*;

/// Layout: panels shown, widths, full screen, window geometry.
pub struct Layout {
    pub show_browser: bool,
    pub show_notes: bool,
    pub show_annot_bar: bool,
    /// full-screen viewer: window full screen, panels and bars hidden (not remembered)
    pub viewer_full: bool,
    /// width of the browser / notes panels (remembered)
    pub browser_w: f32,
    pub notes_w: f32,
    /// window geometry (position, inner size, maximized), remembered on close
    pub win_geom: Option<([f32; 2], [f32; 2], bool)>,
    pub a_drop_rect: Option<egui::Rect>,
    /// header's B frame ("B" drop zone), updated every frame
    pub b_drop_rect: Option<egui::Rect>,
    /// browser panel: files dropped on it are bookmarked
    pub browser_rect: Option<egui::Rect>,
    /// full screen: cursor hidden after a second without mouse activity
    pub idle_cursor: IdleCursor,
}

impl App {
    // ============================================================ session
    /// Interface layout: panels, widths, tree, window.
    pub fn save_layout(&mut self) {
        let st = &mut self.settings;
        st.set("layout/browser", self.layout.show_browser);
        st.set("layout/notes", self.layout.show_notes);
        st.set("layout/hud", self.view.hud);
        st.set("layout/hud_info", self.view.hud_info);
        st.set("view/annot_bar", self.layout.show_annot_bar);
        st.set("layout/browser_w", (self.layout.browser_w as f64).round());
        st.set("layout/notes_w", (self.layout.notes_w as f64).round());
        if let Some((pos, size, max)) = self.layout.win_geom {
            st.set("layout/win_maximized", max);
            if !max {
                st.set("layout/win_x", pos[0].round() as f64);
                st.set("layout/win_y", pos[1].round() as f64);
                st.set("layout/win_w", size[0].round() as f64);
                st.set("layout/win_h", size[1].round() as f64);
            }
        }
        st.save();
        self.store_view();
        self.projects.save();
    }

    pub fn save_session(&mut self) {
        // Assemble: the session of Compare was saved when leaving it
        if self.asm.on {
            return;
        }
        let Some(a) = &self.a else { return };
        if a.version.shot.is_empty() {
            return;
        }
        // A and B can come from another project or sub-folder than the one shown
        let path = |v: &Version| self.shot_of(v).map(|s| s.path.to_string_lossy().to_string()).unwrap_or_default();
        let (a_path, b_path) = (path(&a.version), self.b.as_ref().map(|b| path(&b.version)).unwrap_or_default());
        let st = &mut self.settings;
        st.set("session/shot_path", a_path);
        st.set("session/b_shot_path", b_path);
        st.set("session/shot", a.version.shot.clone());
        st.set("session/dept", a.version.dept.clone());
        st.set("session/version", a.version.name.clone());
        st.set("session/version_short", a.version.short());
        st.set("session/seq", a.seq.ext_upper());
        st.set("session/frame", self.play.frame);
        st.set("session/mode", self.cmp.mode.key());
        let b = self.b.as_ref();
        st.set("session/b_dept", b.map(|b| b.version.dept.clone()).unwrap_or_default());
        st.set("session/b_version", b.map(|b| b.version.name.clone()).unwrap_or_default());
        st.set("session/b_version_short", b.map(|b| b.version.short()).unwrap_or_default());
        st.set("session/b_seq", b.map(|b| b.seq.ext_upper()).unwrap_or_default());
        st.set("fps", self.play.fps_text.clone());
        st.save();
    }

    /// Folder of the shot of A or B in the last session, if it is still in a project.
    fn session_shot(&self, key: &str) -> Option<Shot> {
        let st = &self.settings;
        let mut path = PathBuf::from(st.get_str(key, ""));
        if path.as_os_str().is_empty() && key == "session/shot_path" && !st.get_str("session/shot", "").is_empty() {
            // session of a version without projects: a root and a shot name
            let p = self.projects.active()?;
            let root = PathBuf::from(st.get_str("session/root", ""));
            if p.active()?.project_root(&root) != p.root_path() {
                return None;
            }
            path = p.shots_dir(&p.folder)?.join(st.get_str("session/shot", ""));
        }
        let name = path.file_name()?.to_string_lossy().to_string();
        pipeline::in_a_project(&path).then(|| Shot { name, path, ..Default::default() })
    }

    /// Reads in the background the shots of the last session, wherever they are; `restore_session` follows.
    pub fn read_session(&mut self) {
        let Some(a) = self.session_shot("session/shot_path") else { return };
        let mut shots = vec![a];
        shots.extend(self.session_shot("session/b_shot_path").filter(|b| b.path != shots[0].path));
        let st = &self.settings;
        let names = [st.get_str("session/version", ""), st.get_str("session/b_version", "")];
        self.restore_pending = true;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            for s in shots.iter_mut() {
                scanner::scan_shot(s);
                for v in s.departments.iter_mut().flat_map(|d| d.versions.iter_mut()) {
                    if !v.scanned && names.contains(&v.name) {
                        let r = scanner::scan_version(&v.path);
                        scanner::apply_scan(v, r);
                    }
                }
            }
            let _ = tx.send(BgMsg::Session(shots));
            ctx.request_repaint();
        });
    }

    /// Loads the A and B of the last session, from their shots (`read_session`).
    pub(super) fn restore_session(&mut self, shots: Vec<Shot>) {
        // something was opened in the meantime: it stays
        if !std::mem::take(&mut self.restore_pending) || self.a.is_some() {
            return;
        }
        let Some(a_shot) = shots.first().cloned() else { return };
        let b_path = PathBuf::from(self.settings.get_str("session/b_shot_path", ""));
        let b_shot = shots.iter().find(|s| s.path == b_path).cloned().unwrap_or_else(|| a_shot.clone());
        for s in shots {
            if !self.browser.kept.iter().any(|k| k.path == s.path) {
                self.browser.kept.push(s);
            }
        }
        let find = |s: &Shot, dept: &str, name: &str, short: &str| -> Option<Version> {
            let d = s.dept(dept)?;
            d.versions
                .iter()
                .find(|x| !short.is_empty() && x.short() == short)
                .or_else(|| d.versions.iter().find(|x| x.name == name))
                .cloned()
        };
        let st = &self.settings;
        let (dept, name, short, seqx) = (
            st.get_str("session/dept", ""),
            st.get_str("session/version", ""),
            st.get_str("session/version_short", ""),
            st.get_str("session/seq", ""),
        );
        let (bdept, bname, bshort, bseqx) = (
            st.get_str("session/b_dept", ""),
            st.get_str("session/b_version", ""),
            st.get_str("session/b_version_short", ""),
            st.get_str("session/b_seq", ""),
        );
        let mode = Mode::from_key(&st.get_str("session/mode", "A"));
        let frame = st.get_i64("session/frame", 0);
        let v = find(&a_shot, &dept, &name, &short)
            .or_else(|| a_shot.dept(&dept).and_then(|d| d.versions.first().cloned()));
        let shown = self.projects.active().and_then(|p| p.shots_dir(&p.folder));
        let reveal = shown.as_deref() == a_shot.path.parent();
        let Some(v) = v else {
            if reveal {
                self.browser.reveal = Some(Reveal {
                    shot: a_shot.name,
                    dept: String::new(),
                    group: String::new(),
                    key: None,
                    unfilter: false,
                });
                self.apply_reveal();
            }
            return;
        };
        let pick = |app: &mut App, v: &Version, ext: &str| -> Option<Arc<Sequence>> {
            app.ensure_scanned(&v.shot, &v.key());
            let v2 = app.version(&v.shot, &v.key())?.clone();
            if ext.is_empty() {
                None
            } else {
                v2.sequences.iter().find(|s| s.ext_upper() == ext).cloned()
            }
        };
        let seq = pick(self, &v, &seqx);
        self.load_version(&v, seq, true);
        if let Some(vb) = find(&b_shot, &bdept, &bname, &bshort) {
            if self.b.as_ref().map(|b| b.version.key()) != Some(vb.key()) {
                let sq = pick(self, &vb, &bseqx);
                self.set_b(Some(&vb), sq);
                self.cmp.b_enabled = self.b.is_some();
            }
        }
        if mode != self.cmp.mode {
            self.set_mode(mode);
        }
        self.set_frame(frame);
        if reveal {
            self.browser.reveal = Some(Reveal {
                shot: v.shot.clone(),
                dept: v.dept.clone(),
                group: String::new(),
                key: Some(v.key()),
                unfilter: false,
            });
            self.apply_reveal();
        }
    }
}

impl App {
    /// Full-screen viewer on / off (window full screen, panels and bars hidden).
    pub fn set_viewer_full(&mut self, ctx: &egui::Context, on: bool) {
        if self.layout.viewer_full == on {
            return;
        }
        self.layout.viewer_full = on;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }

    /// Esc: first leave the annotation tool, then full screen.
    pub fn leave(&mut self, ctx: &egui::Context) {
        if self.annot.tool.is_none() && self.annot.draft.is_none() {
            self.set_viewer_full(ctx, false);
        }
        self.annot.tool = None;
        self.annot.draft = None;
    }
}

// ====================================================================== hotkeys
use egui::Key;

pub const HK_FULL_VIEWER: Action =
    Action::new("view.full_viewer", Group::View, "Viewer en plein écran", &[ctrl(Key::F)], |app, ctx| {
        let on = !app.layout.viewer_full;
        app.set_viewer_full(ctx, on)
    });
pub const HK_LEAVE: Action = Action::new(
    "general.leave",
    Group::General,
    "Quitter l'outil d'annotation, puis le plein écran",
    &[plain(Key::Escape)],
    |app, ctx| app.leave(ctx),
);
pub const HK_SETTINGS: Action =
    Action::new("general.settings", Group::General, "Réglages…", &[ctrl(Key::Comma)], |app, _| {
        if app.settings_win.is_none() {
            app.settings_win = Some(crate::settings_ui::SettingsWin::open(app, 2));
        }
    })
    .always();

pub(super) const ACTIONS: &[Action] = &[HK_FULL_VIEWER, HK_LEAVE, HK_SETTINGS];
