//! CheckMate as a program for `.mov` / `.mp4` files (Windows, Settings > General > Explorer). Off by default.
//!
//! Turning it on registers CheckMate as a candidate, per user (`HKCU`, no administrator rights): a ProgID with
//! its open command, the extensions' `OpenWithProgids` and a `RegisteredApplications` entry, so it appears in
//! "Open with" and in Windows' "Default apps". Windows protects the user's choice (`UserChoice`): an app can't
//! make itself the default, so a button opens the "Default apps" page where the user confirms. Turning it off
//! (or uninstalling, `packaging/installer/checkmate.nsi`) removes all of it; if CheckMate was the default,
//! Windows falls back on its own.

use crate::shell_menu::{command_exe, reg, this_exe, Status};

/// Extensions CheckMate can be the program of. Same list as the installer's uninstall section.
pub const EXTS: &[&str] = &["mov", "mp4"];

const PROGID: &str = "CheckMate.Video";
const CLASSES: &str = r"Software\Classes";
/// Name under `RegisteredApplications`: the "Default apps" page lists CheckMate under it.
const APP_NAME: &str = "CheckMate";
const CAPABILITIES: &str = r"Software\CheckMate\Capabilities";
const REGISTERED: &str = r"Software\RegisteredApplications";

fn progid_key() -> String {
    format!(r"{CLASSES}\{PROGID}")
}

fn open_with_key(ext: &str) -> String {
    format!(r"{CLASSES}\.{ext}\OpenWithProgids")
}

/// String values to write: (key under HKCU, value name, "" = default value, data).
fn entries(exe: &str, type_name: &str, description: &str) -> Vec<(String, String, String)> {
    let p = progid_key();
    let mut out = vec![
        (p.clone(), String::new(), type_name.to_string()),
        (format!(r"{p}\DefaultIcon"), String::new(), format!("\"{exe}\",0")),
        (format!(r"{p}\shell\open\command"), String::new(), format!("\"{exe}\" \"%1\"")),
        (CAPABILITIES.to_string(), "ApplicationName".into(), APP_NAME.into()),
        (CAPABILITIES.to_string(), "ApplicationDescription".into(), description.to_string()),
        (REGISTERED.to_string(), APP_NAME.into(), CAPABILITIES.into()),
    ];
    for e in EXTS {
        out.push((open_with_key(e), PROGID.into(), String::new()));
        out.push((format!(r"{CAPABILITIES}\FileAssociations"), format!(".{e}"), PROGID.into()));
    }
    out
}

/// State read from the registry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AssocStatus {
    /// registered, and which exe it opens
    pub reg: Status,
    /// extensions Windows already opens with CheckMate (the user confirmed it)
    pub default_for: Vec<&'static str>,
}

/// Last state read and when: the user changes the default in Windows' settings, outside CheckMate, so it is
/// read again every few seconds while the Settings window shows it (a few registry reads, no disk access).
static CACHE: parking_lot::Mutex<Option<(std::time::Instant, AssocStatus)>> = parking_lot::Mutex::new(None);

pub fn status() -> AssocStatus {
    let mut c = CACHE.lock();
    if let Some((t, s)) = c.as_ref() {
        if t.elapsed().as_secs_f32() < 2.0 {
            return s.clone();
        }
    }
    let reg = match reg::get_str(&format!(r"{}\shell\open\command", progid_key())) {
        Some(cmd) => {
            let exe = command_exe(&cmd).to_string();
            let same = this_exe().map(|me| me.eq_ignore_ascii_case(&exe)).unwrap_or(true);
            Status { on: true, other_exe: (!same).then_some(exe) }
        }
        None => Status::default(),
    };
    let default_for = EXTS
        .iter()
        .copied()
        .filter(|e| {
            let k = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{e}\UserChoice");
            reg::get_value(&k, "ProgId").is_some_and(|p| p.eq_ignore_ascii_case(PROGID))
        })
        .collect();
    let s = AssocStatus { reg, default_for };
    *c = Some((std::time::Instant::now(), s.clone()));
    s
}

/// Registers CheckMate for the extensions (pointing to this exe), or removes the registration.
pub fn set(on: bool) -> Result<(), String> {
    let r = if on {
        let exe = this_exe()?;
        let (t, d) = (crate::i18n::tr("Vidéo (CheckMate)"), crate::i18n::tr("Lecteur de revue image et vidéo"));
        entries(&exe, t, d).iter().try_for_each(|(k, name, data)| reg::set_str(k, name, data))
    } else {
        let mut r = reg::delete_tree(&progid_key());
        for e in EXTS {
            r = r.and(reg::delete_value(&open_with_key(e), PROGID));
        }
        r.and(reg::delete_tree(CAPABILITIES)).and(reg::delete_value(REGISTERED, APP_NAME))
    };
    reg::notify_shell();
    *CACHE.lock() = None;
    log::info!("file association: {} ({:?})", if on { "on" } else { "off" }, r);
    r
}

/// Opens Windows' "Default apps" page on CheckMate (Windows 11; the general page on Windows 10), where the user
/// makes it the program of the extensions.
pub fn open_default_apps() -> Result<(), String> {
    *CACHE.lock() = None;
    reg::open_uri(&format!("ms-settings:defaultapps?registeredAppUser={APP_NAME}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_are_movies_of_the_default_profile() {
        let p = crate::pipeline::Pipeline::default();
        assert!(EXTS.iter().all(|e| p.is_movie_ext(e)));
    }

    #[test]
    fn entries_register_a_candidate() {
        let exe = r"C:\Users\me\AppData\Local\Programs\CheckMate\CheckMate.exe";
        let e = entries(exe, "Video (CheckMate)", "Review player");
        let get = |k: &str, n: &str| e.iter().find(|x| x.0 == k && x.1 == n).map(|x| x.2.clone());
        let p = r"Software\Classes\CheckMate.Video";
        assert_eq!(get(&format!(r"{p}\shell\open\command"), ""), Some(format!("\"{exe}\" \"%1\"")));
        assert_eq!(get(&format!(r"{p}\DefaultIcon"), ""), Some(format!("\"{exe}\",0")));
        // a candidate only: the extension's own default value (its current program) is never written
        assert_eq!(get(r"Software\Classes\.mov", ""), None);
        assert_eq!(get(r"Software\Classes\.mov\OpenWithProgids", "CheckMate.Video").as_deref(), Some(""));
        assert_eq!(
            get(r"Software\CheckMate\Capabilities\FileAssociations", ".mp4").as_deref(),
            Some("CheckMate.Video")
        );
        assert_eq!(
            get(r"Software\RegisteredApplications", "CheckMate").as_deref(),
            Some(r"Software\CheckMate\Capabilities")
        );
    }
}
