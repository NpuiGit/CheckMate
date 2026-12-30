//! Interface language: French or English. On a first install it follows the system language (French if the system
//! is in French, English otherwise); existing settings without a saved language keep French, the former default.
//! Strings are written in French in the code; `tr` gives the English translation (tables in `i18n/en/`, one per area),
//! and `tf!` picks between two `format!` templates.

mod en;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static EN: AtomicBool = AtomicBool::new(false);

pub const LANGS: [(&str, &str); 2] = [("fr", "Français"), ("en", "English")];

pub fn set_lang(code: &str) {
    EN.store(code == "en", Ordering::Relaxed);
}
/// Reads the interface language from the settings and applies it. On the first launch without a saved `lang`, picks
/// one and saves it: the system language on a fresh install (no `settings.json` before this launch), French for
/// existing settings (the default before English, so their interface doesn't change).
pub fn init(settings: &mut crate::settings::Settings) {
    set_lang(&saved_lang(settings));
}

/// The `lang` setting, picked and saved first if missing (see `init`).
fn saved_lang(settings: &mut crate::settings::Settings) -> String {
    if settings.get_value("lang").and_then(|v| v.as_str()).is_none() {
        // damaged settings: not saved yet, the file stays as it is until the user has seen the message about it
        let damaged = settings.problem().is_some();
        let known = settings.existed() && !damaged;
        let code = if known { "fr" } else { lang_for_locale(sys_locale::get_locale().as_deref()) };
        settings.set("lang", code);
        if !damaged {
            settings.save();
        }
    }
    settings.get_str("lang", "en")
}

/// `"fr"` for a French locale (`fr`, `fr-FR`, `fr_CA.UTF-8`…), `"en"` for anything else or no locale.
fn lang_for_locale(locale: Option<&str>) -> &'static str {
    let primary = locale.and_then(|l| l.split(['-', '_', '.', '@']).next()).unwrap_or("");
    if primary.eq_ignore_ascii_case("fr") {
        "fr"
    } else {
        "en"
    }
}

pub fn lang() -> &'static str {
    if en() {
        "en"
    } else {
        "fr"
    }
}
#[inline]
pub fn en() -> bool {
    EN.load(Ordering::Relaxed)
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| en::TABLES.iter().flat_map(|t| t.iter().copied()).collect())
}

/// Text in the chosen language (French is the key).
pub fn tr(s: &'static str) -> &'static str {
    if !en() {
        return s;
    }
    table().get(s).copied().unwrap_or(s)
}

/// Size of a file or of memory: "1.23 GB", "45.6 MB", "7 KB".
pub fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        crate::tf!("{:.2} Go", "{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        crate::tf!("{:.1} Mo", "{:.1} MB", b / 1e6)
    } else {
        crate::tf!("{:.0} Ko", "{:.0} KB", (b / 1e3).ceil())
    }
}

/// The French text has an English translation (for tests of strings passed to `tr` through a variable).
#[cfg(test)]
pub fn has_translation(s: &str) -> bool {
    table().contains_key(s)
}

/// `tf!("French template {}", "English template {}", args…)`
#[macro_export]
macro_rules! tf {
    ($fr:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::i18n::en() { format!($en $(, $a)*) } else { format!($fr $(, $a)*) }
    };
}

#[cfg(test)]
mod tests {
    use super::lang_for_locale;
    use crate::settings::Settings;

    #[test]
    fn missing_language_is_picked_and_saved_once() {
        let dir = std::env::temp_dir().join(format!("checkmate-i18n-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let lang_saved = |p: &std::path::Path| Settings::load_from(p.to_path_buf()).get_str("lang", "none");

        // fresh install: a language is picked (system-dependent) and saved
        let mut st = Settings::load_from(path.clone());
        assert!(!st.existed());
        super::saved_lang(&mut st);
        let picked = lang_saved(&path);
        assert!(picked == "fr" || picked == "en", "{picked}");

        // existing settings without a language: French, as before
        std::fs::write(&path, r#"{"cache_mb": 4096}"#).unwrap();
        super::saved_lang(&mut Settings::load_from(path.clone()));
        assert_eq!(lang_saved(&path), "fr");

        // a saved language is kept
        std::fs::write(&path, r#"{"lang": "en"}"#).unwrap();
        super::saved_lang(&mut Settings::load_from(path.clone()));
        assert_eq!(lang_saved(&path), "en");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn french_locales_give_french() {
        for l in ["fr", "fr-FR", "fr-CA", "fr_BE.UTF-8", "FR-fr", "fr@euro"] {
            assert_eq!(lang_for_locale(Some(l)), "fr", "{l}");
        }
    }

    #[test]
    fn other_locales_give_english() {
        for l in ["en-US", "de-DE", "frr-DE", "fur-IT", "C", "POSIX", ""] {
            assert_eq!(lang_for_locale(Some(l)), "en", "{l}");
        }
        assert_eq!(lang_for_locale(None), "en");
    }
}
