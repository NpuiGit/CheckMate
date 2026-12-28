//! Paths given on the command line: `CheckMate.exe [--a | --b] <file or folder> [<second>]`, as sent by
//! Explorer's "Open with CheckMate" (or "Open as A / B in CheckMate") or a script. They open like files dropped on
//! the window (on the A or B frame with `--a` / `--b`). Later launches reach the open window through
//! `instance.rs`; the paths that arrive close together open as one (two files selected in Explorer → A and B).

use super::*;
use crate::instance::{Request, Server, Slot};
use std::time::{Duration, Instant};

/// Explorer starts one process per selected file: paths arriving within this delay of each other open together.
const BATCH_WAIT: Duration = Duration::from_millis(400);

/// Launches waiting to be opened, and the link with later launches.
#[derive(Default)]
pub struct LaunchQueue {
    server: Option<Server>,
    /// paths of "Open with" launches gathered so far
    batch: Vec<PathBuf>,
    /// the batch holds the paths of several launches (sorted when opened: their arrival order is random)
    merged: bool,
    last: Option<Instant>,
}

/// Where the command line sends its paths: `--a` / `--b` (Explorer's "Open as A / B"), otherwise like a drop.
pub fn launch_slot(args: impl IntoIterator<Item = String>) -> Slot {
    let mut slot = Slot::Auto;
    for a in args {
        match a.trim() {
            "--a" => slot = Slot::A,
            "--b" => slot = Slot::B,
            _ => {}
        }
    }
    slot
}

/// Paths of the command line (program name excluded), made absolute. Options (`--…`) are ignored.
pub fn launch_paths(args: impl IntoIterator<Item = String>) -> Vec<PathBuf> {
    args.into_iter()
        .map(|a| unquote(&a))
        .filter(|a| !a.is_empty() && !a.starts_with("--"))
        .map(|a| {
            let p = PathBuf::from(a);
            std::path::absolute(&p).unwrap_or(p)
        })
        .collect()
}

/// Explorer sends `"%1"`: for a drive root `"D:\"`, Windows reads `\"` as an escaped quote and the
/// argument arrives as `D:"`. Gives back `D:\` (a bare `D:` would mean the current folder of drive D).
fn unquote(a: &str) -> String {
    let t = a.trim().trim_matches('"');
    if t.len() == 2 && t.ends_with(':') {
        format!("{t}\\")
    } else {
        t.to_string()
    }
}

impl App {
    /// The instance's link with later launches (see `instance.rs`).
    pub fn set_instance(&mut self, server: Option<Server>) {
        if let Some(s) = &server {
            s.set_ctx(&self.ctx);
        }
        self.launch.server = server;
    }

    /// A launch to open: "Open as A / B" at once, the others gathered for `BATCH_WAIT`.
    pub(super) fn queue_launch(&mut self, req: Request) {
        let Some(first) = req.paths.first().cloned() else {
            return;
        };
        // opened from Explorer: to look at it alone
        self.set_assemble(false);
        self.restore_pending = false;
        match req.slot {
            Slot::A => self.defer(Deferred::OpenDroppedA(first)),
            Slot::B => self.defer(Deferred::OpenDroppedB(first)),
            Slot::Auto => {
                let q = &mut self.launch;
                q.merged |= !q.batch.is_empty();
                q.batch.extend(req.paths);
                q.last = Some(Instant::now());
            }
        }
    }

    /// Each frame: launches received from Explorer (window brought to the front), batch opened once complete.
    /// Costs one channel read when nothing happens.
    pub fn poll_launch(&mut self) {
        let mut got = false;
        while let Some(req) = self.launch.server.as_ref().and_then(|s| s.try_recv()) {
            log::info!("instance: received {:?}", req);
            got = true;
            self.queue_launch(req);
        }
        if got {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        let Some(last) = self.launch.last else {
            return;
        };
        let left = BATCH_WAIT.saturating_sub(last.elapsed());
        if !left.is_zero() {
            self.ctx.request_repaint_after(left);
            return;
        }
        let q = &mut self.launch;
        q.last = None;
        let mut paths = std::mem::take(&mut q.batch);
        if std::mem::take(&mut q.merged) {
            paths.sort();
            paths.dedup();
        }
        self.open_launch_paths(paths);
    }

    /// Opens the command-line paths: one media → A, two → A and B, a folder of images → A.
    pub(super) fn open_launch_paths(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        log::info!("startup: opening {:?}", paths);
        self.defer(Deferred::OpenDropped(paths));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn launch_paths_skip_options_and_quotes() {
        let abs = std::env::temp_dir().join("plate.0001.exr");
        let quoted = format!("\"{}\"", abs.display());
        let got = launch_paths(args(&["--verbose", "", &quoted]));
        assert_eq!(got, vec![abs]);
    }

    #[test]
    fn drive_root_keeps_its_backslash() {
        assert_eq!(unquote("D:\""), "D:\\");
        assert_eq!(unquote("\"D:\\plates\""), "D:\\plates");
    }

    #[test]
    fn slot_from_options() {
        assert_eq!(launch_slot(args(&["x.exr"])), Slot::Auto);
        assert_eq!(launch_slot(args(&["--a", "x.exr"])), Slot::A);
        assert_eq!(launch_slot(args(&["--b", "x.exr"])), Slot::B);
        assert_eq!(launch_paths(args(&["--b", "x.exr"])).len(), 1);
    }

    #[test]
    fn launch_paths_made_absolute() {
        let got = launch_paths(args(&["shot/plate.mov"]));
        assert_eq!(got.len(), 1);
        assert!(got[0].is_absolute());
        assert!(got[0].ends_with("shot/plate.mov"));
    }
}
