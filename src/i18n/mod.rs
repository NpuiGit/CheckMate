//! Interface language: French (default) or English.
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
