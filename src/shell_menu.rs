//! "Open with CheckMate" in Explorer's right-click menu (Windows): per-user verbs under
//! `HKCU\Software\Classes`, the same keys as the installer's component (`packaging/installer/checkmate.nsi`),
//! so the installer and Settings > General turn on and off the same menu.

/// Media extensions given the verb: the default profile's images and movies (`pipeline.rs`).
/// Same list as `ForEachExt` in the installer script.
pub const MEDIA_EXTS: &[&str] =
    &["exr", "hdr", "jpg", "jpeg", "png", "tif", "tiff", "webp", "mov", "mp4", "m4v", "avi", "mkv", "mxf"];

/// Verb key name, under `<type>\shell`.
const VERB: &str = "CheckMate";
/// Media files also get "Open as A / B in CheckMate" (key names sort after `VERB`: listed below it).
const VERB_A: &str = "CheckMate.A";
const VERB_B: &str = "CheckMate.B";
const CLASSES: &str = r"Software\Classes";
/// Where the installer remembers the choice (`ShellMenu` = 0 / 1), read on update.
const APP_KEY: &str = r"Software\CheckMate";

/// The menu can be changed from the app (Windows only).
pub const SUPPORTED: bool = cfg!(windows);

/// Registry types given the verb, and the argument sent to the exe (`%1` item, `%V` folder background).
fn targets() -> Vec<(String, &'static str)> {
    let mut v = vec![("Directory".to_string(), "%1"), (r"Directory\Background".to_string(), "%V")];
    v.extend(MEDIA_EXTS.iter().map(|e| (format!(r"SystemFileAssociations\.{e}"), "%1")));
    v
}

fn verb_key(target: &str) -> String {
    verb_key_of(target, VERB)
}

fn verb_key_of(target: &str, verb: &str) -> String {
    format!(r"{CLASSES}\{target}\shell\{verb}")
}

/// Every verb key written: (target, verb, option before the argument).
fn verbs() -> Vec<(String, &'static str, &'static str, &'static str)> {
    let mut out = vec![];
    for (t, arg) in targets() {
        out.push((t.clone(), VERB, "", arg));
        if t.starts_with("SystemFileAssociations") {
            out.push((t.clone(), VERB_A, "--a ", arg));
            out.push((t, VERB_B, "--b ", arg));
        }
    }
    out
}

/// Menu labels: (open, open as A, open as B).
pub struct Labels<'a> {
    pub open: &'a str,
    pub a: &'a str,
    pub b: &'a str,
}

/// String values to write: (key under HKCU, value name, "" = default value, data).
fn entries(exe: &str, labels: &Labels) -> Vec<(String, &'static str, String)> {
    let mut out = vec![];
    for (t, verb, opt, arg) in verbs() {
        let k = verb_key_of(&t, verb);
        let label = match verb {
            VERB_A => labels.a,
            VERB_B => labels.b,
            _ => labels.open,
        };
        out.push((k.clone(), "", label.to_string()));
        out.push((k.clone(), "Icon", format!("\"{exe}\",0")));
        out.push((format!(r"{k}\command"), "", format!("\"{exe}\" {opt}\"{arg}\"")));
    }
    out
}

/// State read from the registry.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub on: bool,
    /// The menu opens another exe than this one (other install folder, dev build): its path.
    pub other_exe: Option<String>,
}

/// Exe path in a verb command (`"C:\…\CheckMate.exe" "%1"`).
pub(crate) fn command_exe(cmd: &str) -> &str {
    let c = cmd.trim();
    match c.strip_prefix('"') {
        Some(r) => r.split('"').next().unwrap_or(""),
        None => c.split(' ').next().unwrap_or(""),
    }
}

pub(crate) fn this_exe() -> Result<String, String> {
    std::env::current_exe().map(|p| p.to_string_lossy().to_string()).map_err(|e| e.to_string())
}

/// Last state read; `None` = to read again.
static CACHE: parking_lot::Mutex<Option<Status>> = parking_lot::Mutex::new(None);

/// Current state (cached: the registry is read once, then after each change).
pub fn status() -> Status {
    let mut c = CACHE.lock();
    if let Some(s) = c.as_ref() {
        return s.clone();
    }
    let cmd = reg::get_str(&format!(r"{}\command", verb_key("Directory")));
    let s = match cmd {
        Some(cmd) => {
            let exe = command_exe(&cmd).to_string();
            let same = this_exe().map(|me| me.eq_ignore_ascii_case(&exe)).unwrap_or(true);
            Status { on: true, other_exe: (!same).then_some(exe) }
        }
        None => Status::default(),
    };
    *c = Some(s.clone());
    s
}

/// Turns the menu on (pointing to this exe, label in the interface language) or off.
pub fn set(on: bool) -> Result<(), String> {
    let r = if on {
        let exe = this_exe()?;
        let labels = Labels {
            open: crate::i18n::tr("Ouvrir avec CheckMate"),
            a: crate::i18n::tr("Ouvrir en A dans CheckMate"),
            b: crate::i18n::tr("Ouvrir en B dans CheckMate"),
        };
        entries(&exe, &labels).iter().try_for_each(|(k, name, data)| reg::set_str(k, name, data))
    } else {
        verbs().iter().try_for_each(|(t, verb, _, _)| reg::delete_tree(&verb_key_of(t, verb)))
    };
    // remembered for the installer's next update
    let _ = reg::set_dword(APP_KEY, "ShellMenu", on as u32);
    reg::notify_shell();
    *CACHE.lock() = None;
    log::info!("shell menu: {} ({:?})", if on { "on" } else { "off" }, r);
    r
}

/// Menu turned on by an older version (no "Open as A / B" yet) for this exe: written again, with them.
pub fn upgrade() {
    if !SUPPORTED {
        return;
    }
    let st = status();
    let probe = verb_key_of(r"SystemFileAssociations\.exr", VERB_A);
    if st.on && st.other_exe.is_none() && reg::get_str(&format!(r"{probe}\command")).is_none() {
        let _ = set(true);
    }
}

/// Registry access under `HKEY_CURRENT_USER` (no-op stubs off Windows), shared with `file_assoc.rs`.
#[cfg(windows)]
pub(crate) mod reg {
    use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows_sys::Win32::System::Registry::{
        RegDeleteTreeW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_DWORD,
        RRF_RT_REG_SZ,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn check(r: u32, what: &str, key: &str) -> Result<(), String> {
        if r == 0 {
            Ok(())
        } else {
            Err(format!("{what} HKCU\\{key}: {}", std::io::Error::from_raw_os_error(r as i32)))
        }
    }

    /// Default value of a key, if it exists.
    pub fn get_str(key: &str) -> Option<String> {
        get_value(key, "")
    }

    /// String value `name` of a key ("" = default value), if it exists.
    pub fn get_value(key: &str, name: &str) -> Option<String> {
        let (k, n) = (wide(key), wide(name));
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: the key, the name and the data are zero-ended strings or buffers that live until the call returns, with their sizes
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                k.as_ptr(),
                if name.is_empty() { std::ptr::null() } else { n.as_ptr() },
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if r != 0 {
            return None;
        }
        let n = (size as usize / 2).min(buf.len());
        Some(String::from_utf16_lossy(&buf[..n]).trim_end_matches('\0').to_string())
    }

    /// Number value `name` of a key, if it exists.
    pub fn get_dword(key: &str, name: &str) -> Option<u32> {
        let (k, n) = (wide(key), wide(name));
        let (mut v, mut size) = (0u32, 4u32);
        // SAFETY: the key, the name and the data are zero-ended strings or buffers that live until the call returns, with their sizes
        let r = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                k.as_ptr(),
                n.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut v as *mut u32).cast(),
                &mut size,
            )
        };
        (r == 0).then_some(v)
    }

    /// Writes a string value, creating the key if needed ("" = default value).
    pub fn set_str(key: &str, name: &str, data: &str) -> Result<(), String> {
        let (k, n, d) = (wide(key), wide(name), wide(data));
        // SAFETY: the key, the name and the data are zero-ended strings or buffers that live until the call returns, with their sizes
        let r = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_SZ, d.as_ptr().cast(), (d.len() * 2) as u32)
        };
        check(r, "write", key)
    }

    pub fn set_dword(key: &str, name: &str, v: u32) -> Result<(), String> {
        let (k, n) = (wide(key), wide(name));
        // SAFETY: the key, the name and the data are zero-ended strings or buffers that live until the call returns, with their sizes
        let r = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_DWORD, (&v as *const u32).cast(), 4)
        };
        check(r, "write", key)
    }

    /// Deletes a key and its sub-keys (nothing to do if it doesn't exist).
    pub fn delete_tree(key: &str) -> Result<(), String> {
        let k = wide(key);
        // SAFETY: the key, the name and the data are zero-ended strings or buffers that live until the call returns, with their sizes
        let r = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr()) };
        if r == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        check(r, "delete", key)
    }

    /// Deletes one value of a key (nothing to do if it doesn't exist).
    pub fn delete_value(key: &str, name: &str) -> Result<(), String> {
        use windows_sys::Win32::System::Registry::RegDeleteKeyValueW;
        let (k, n) = (wide(key), wide(name));
        // SAFETY: the key, the name and the data are zero-ended strings or buffers that live until the call returns, with their sizes
        let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr()) };
        if r == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        check(r, "delete", key)
    }

    /// Opens a URI with its Windows handler (e.g. an `ms-settings:` page).
    pub fn open_uri(uri: &str) -> Result<(), String> {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let (verb, u) = (wide("open"), wide(uri));
        // SAFETY: the key, the name and the data are zero-ended strings or buffers that live until the call returns, with their sizes
        let r = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                u.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        // ShellExecute returns a value > 32 on success
        if r as isize > 32 {
            Ok(())
        } else {
            Err(format!("cannot open {uri} ({})", r as isize))
        }
    }

    /// Tells Explorer the associations changed: the menu is up to date without logging off.
    pub fn notify_shell() {
        use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
        // SAFETY: no item is passed, as this event expects
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
    }
}

#[cfg(not(windows))]
pub(crate) mod reg {
    pub fn get_str(_key: &str) -> Option<String> {
        None
    }
    pub fn get_value(_key: &str, _name: &str) -> Option<String> {
        None
    }
    pub fn delete_value(_key: &str, _name: &str) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn open_uri(_uri: &str) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn set_str(_key: &str, _name: &str, _data: &str) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn set_dword(_key: &str, _name: &str, _v: u32) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn delete_tree(_key: &str) -> Result<(), String> {
        Err("Windows only".into())
    }
    pub fn notify_shell() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_exts_match_default_profile() {
        let p = crate::pipeline::Pipeline::default();
        let mut want: Vec<String> = p.image_ext.iter().chain(&p.movie_ext).cloned().collect();
        let mut got: Vec<String> = MEDIA_EXTS.iter().map(|s| s.to_string()).collect();
        want.sort();
        got.sort();
        assert_eq!(got, want);
    }

    #[test]
    fn entries_match_installer() {
        let exe = r"C:\Users\me\AppData\Local\Programs\CheckMate\CheckMate.exe";
        let e = entries(
            exe,
            &Labels { open: "Open with CheckMate", a: "Open as A in CheckMate", b: "Open as B in CheckMate" },
        );
        let get = |k: &str, n: &str| e.iter().find(|x| x.0 == k && x.1 == n).map(|x| x.2.clone());
        let dir = r"Software\Classes\Directory\shell\CheckMate";
        assert_eq!(get(dir, "").as_deref(), Some("Open with CheckMate"));
        assert_eq!(get(dir, "Icon"), Some(format!("\"{exe}\",0")));
        assert_eq!(get(&format!(r"{dir}\command"), ""), Some(format!("\"{exe}\" \"%1\"")));
        let bg = r"Software\Classes\Directory\Background\shell\CheckMate\command";
        assert_eq!(get(bg, ""), Some(format!("\"{exe}\" \"%V\"")));
        let exr = r"Software\Classes\SystemFileAssociations\.exr\shell\CheckMate\command";
        assert_eq!(get(exr, ""), Some(format!("\"{exe}\" \"%1\"")));
        let exr_b = r"Software\Classes\SystemFileAssociations\.exr\shell\CheckMate.B";
        assert_eq!(get(exr_b, "").as_deref(), Some("Open as B in CheckMate"));
        assert_eq!(get(&format!(r"{exr_b}\command"), ""), Some(format!("\"{exe}\" --b \"%1\"")));
        let exr_a = r"Software\Classes\SystemFileAssociations\.exr\shell\CheckMate.A\command";
        assert_eq!(get(exr_a, ""), Some(format!("\"{exe}\" --a \"%1\"")));
        assert!(get(r"Software\Classes\Directory\shell\CheckMate.A", "").is_none());
        assert_eq!(e.len(), (2 + MEDIA_EXTS.len() * 3) * 3);
    }

    #[test]
    fn command_exe_reads_quoted_path() {
        assert_eq!(
            command_exe(r#""C:\Program Files\CheckMate\CheckMate.exe" "%1""#),
            r"C:\Program Files\CheckMate\CheckMate.exe"
        );
        assert_eq!(command_exe(r"C:\cm\CheckMate.exe %1"), r"C:\cm\CheckMate.exe");
    }
}
