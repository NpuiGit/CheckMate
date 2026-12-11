//! Paths given on the command line: `CheckMate.exe <file or folder> [<second>]`, as sent by
//! Explorer's "Open with CheckMate" or a script. They open like files dropped on the window.

use super::*;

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
    /// Opens the command-line paths: one media → A, two → A and B, a folder of images → A,
    /// a project folder → project browser.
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
    fn launch_paths_made_absolute() {
        let got = launch_paths(args(&["shot/plate.mov"]));
        assert_eq!(got.len(), 1);
        assert!(got[0].is_absolute());
        assert!(got[0].ends_with("shot/plate.mov"));
    }
}
