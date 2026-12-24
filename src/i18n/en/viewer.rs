//! English translations — Viewer, HUD, color picker and loupe.

pub const PAIRS: &[(&str, &str)] = &[
    ("aucun objet", "no object"),
    ("illisible", "unreadable"),
    ("Pxl :", "Pxl:"),
    ("Autre :", "Other:"),
    (
        "Double-cliquez une version dans le navigateur\n(Ctrl+double-clic : charger en B)",
        "Double-click a version in the browser\n(Ctrl+double-click: load in B)",
    ),
    ("{} manquante{pl} / illisible{pl} : {}", "{} missing / unreadable: {}"),
    ("{}+{nb} dans {} autre{} séq.", "{}+{nb} in {} other{} seq."),
    ("Séquence lue complète   ·   ", "Played sequence complete   ·   "),
    ("   ·   chargement…", "   ·   loading…"),
    ("   ·   attente du cache", "   ·   waiting for cache"),
    ("⚠ Plage ≠ version précédente : {}", "⚠ Range ≠ previous version: {}"),
    ("{tag}  x {xi}  y {yi}  (hors image)", "{tag}  x {xi}  y {yi}  (outside image)"),
    ("affiché {:3} {:3} {:3}", "displayed {:3} {:3} {:3}"),
    ("Les bookmarks sont gardés dans un projet", "Bookmarks are kept in a project"),
];
