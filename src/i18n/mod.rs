//! Langue de l'interface : français (par défaut) ou anglais.
//! Les textes sont écrits en français dans le code ; `tr` donne la traduction anglaise (tables de `i18n/en/`, une par zone),
//! et `tf!` choisit entre deux gabarits de `format!`.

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

/// Texte dans la langue choisie (le français sert de clé).
pub fn tr(s: &'static str) -> &'static str {
    if !en() {
        return s;
    }
    table().get(s).copied().unwrap_or(s)
}

/// `tf!("gabarit français {}", "English template {}", args…)`
#[macro_export]
macro_rules! tf {
    ($fr:literal, $en:literal $(, $a:expr)* $(,)?) => {
        if $crate::i18n::en() { format!($en $(, $a)*) } else { format!($fr $(, $a)*) }
    };
}
