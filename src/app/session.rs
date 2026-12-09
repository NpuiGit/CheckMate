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
        let mut ex: Vec<String> = self.browser.expanded.iter().cloned().collect();
        ex.sort();
        st.set("layout/expanded", serde_json::json!(ex));
        let mut cd: Vec<String> = self.browser.collapsed_depts.iter().map(|(a, b)| format!("{a}|{b}")).collect();
        cd.sort();
        st.set("layout/collapsed_depts", serde_json::json!(cd));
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
    }

    pub fn save_session(&mut self) {
        let Some(a) = &self.a else { return };
        if a.version.shot.is_empty() {
            return;
        }
        let st = &mut self.settings;
        st.set("session/root", self.browser.root_text.trim().trim_matches('"').to_string());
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

    pub fn restore_session(&mut self) {
        self.restore_pending = false;
        let st = &self.settings;
        let root = self.browser.root_text.trim().trim_matches('"').to_string();
        let shot_name = st.get_str("session/shot", "");
        if shot_name.is_empty()
            || scanner::norm_key(Path::new(&st.get_str("session/root", ""))) != scanner::norm_key(Path::new(&root))
        {
            return;
        }
        let Some(idx) = self.browser.shots.iter().position(|s| s.name == shot_name) else { return };
        let mut shot = self.browser.shots[idx].clone();
        scanner::scan_shot(&mut shot);
        self.browser.scanning_shots.insert(shot_name.clone());
        self.on_shot_scanned(shot_name.clone(), shot);
        self.browser.expanded.insert(shot_name.clone());
        let find = |app: &App, dept: &str, name: &str, short: &str| -> Option<Version> {
            let d = app.shot(&shot_name)?.dept(dept)?;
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
        let v = find(self, &dept, &name, &short)
            .or_else(|| self.shot(&shot_name).and_then(|s| s.dept(&dept)).and_then(|d| d.versions.first().cloned()));
        let Some(v) = v else {
            self.browser.selected = Some(Selection::Shot(shot_name));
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
        if let Some(vb) = find(self, &bdept, &bname, &bshort) {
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
        self.browser.selected = Some(Selection::Version(shot_name, v.key()));
        self.browser.scroll_to_selected = true;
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
        if self.notes.selected.is_some() {
            self.deselect_note();
            return;
        }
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
    "Désélectionner la note, quitter l'outil d'annotation, puis le plein écran",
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
