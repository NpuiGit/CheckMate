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
    use std::collections::{HashMap, HashSet};
    use std::path::{Path, PathBuf};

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

    /// Chaque `tr("…")` écrit dans le code a sa traduction : sinon le texte reste en français dans
    /// l'interface anglaise (cas typique : le texte français a été retouché, pas sa clé dans la table).
    /// Les textes passés à `tr` par une variable (tableaux `MODES`, `STATUSES`…) ne sont pas vérifiés.
    #[test]
    fn every_tr_literal_is_translated() {
        let keys: HashSet<&str> = TABLES.iter().flat_map(|t| t.iter().map(|(fr, _)| *fr)).collect();
        let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![];
        rust_files(&src, &mut files);
        let mut missing = vec![];
        for f in files {
            if f.starts_with(src.join("i18n")) {
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap();
            // la chaîne peut continuer sur les lignes suivantes : on la lit dans le texte entier
            let mut start = 0;
            for (n, line) in text.split_inclusive('\n').enumerate() {
                let line_start = start;
                start += line.len();
                if line.trim_start().starts_with("//") {
                    continue;
                }
                for (i, _) in line.match_indices("tr(\"") {
                    if line[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    if let Some(s) = string_literal(&text[line_start + i + 3..]) {
                        if !keys.contains(s.as_str()) {
                            missing.push(format!("{}:{}: {s:?}", f.display(), n + 1));
                        }
                    }
                }
            }
        }
        assert!(missing.is_empty(), "textes sans traduction anglaise (src/i18n/en/) :\n{}", missing.join("\n"));
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                rust_files(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }

    /// Valeur d'une chaîne Rust ordinaire qui commence au début de `s` (`"…"`), échappements compris.
    fn string_literal(s: &str) -> Option<String> {
        let mut it = s.strip_prefix('"')?.chars().peekable();
        let mut out = String::new();
        while let Some(c) = it.next() {
            match c {
                '"' => return Some(out),
                '\\' => match it.next()? {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    '0' => out.push('\0'),
                    'u' => {
                        let hex: String = it.by_ref().skip(1).take_while(|&c| c != '}').collect();
                        out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    }
                    // fin de ligne échappée : le saut de ligne et les blancs qui suivent ne comptent pas
                    '\r' | '\n' => {
                        while it.peek().is_some_and(|c| c.is_whitespace()) {
                            it.next();
                        }
                    }
                    c => out.push(c),
                },
                c => out.push(c),
            }
        }
        None
    }
}
