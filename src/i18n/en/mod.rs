//! Traductions anglaises, une table par zone de l'interface (clé = texte français tel qu'écrit dans le code).
//! Un nouveau texte va dans la table de la zone qui l'affiche ; `general` réunit les textes communs à
//! plusieurs zones.

mod browser;
mod dev_builds;
mod export;
mod general;
mod header;
mod playback;
mod settings;
mod toolbar;
mod updater;
mod viewer;

/// Toutes les tables, réunies au premier appel de `tr`.
pub const TABLES: &[&[(&str, &str)]] = &[
    general::PAIRS,
    browser::PAIRS,
    header::PAIRS,
    playback::PAIRS,
    viewer::PAIRS,
    toolbar::PAIRS,
    settings::PAIRS,
    export::PAIRS,
    updater::PAIRS,
    dev_builds::PAIRS,
];

#[cfg(test)]
mod tests {
    use super::TABLES;
    use std::collections::HashMap;

    /// Une même clé dans deux tables : la seconde traduction écraserait la première sans prévenir.
    #[test]
    fn no_duplicate_keys() {
        let mut seen: HashMap<&str, usize> = HashMap::new();
        let mut dups = vec![];
        for (i, t) in TABLES.iter().enumerate() {
            for (fr, _) in t.iter() {
                if let Some(j) = seen.insert(fr, i) {
                    dups.push(format!("{fr:?} (tables {j} et {i})"));
                }
            }
        }
        assert!(dups.is_empty(), "clés en double : {dups:?}");
    }
}
