//! English translations — Viewer, HUD, color picker and loupe.

pub const PAIRS: &[(&str, &str)] = &[
    ("aucune image", "no image"),
    ("aucun objet", "no object"),
    ("illisible", "unreadable"),
    ("Pxl :", "Pxl:"),
    ("{} manquante{pl} / illisible{pl} : {}", "{} missing / unreadable: {}"),
    ("{}+{nb} dans {} autre{} séq.", "{}+{nb} in {} other{} seq."),
    ("⚠ Plage ≠ version précédente : {}", "⚠ Range ≠ previous version: {}"),
    ("{tag}  x {xi}  y {yi}  (hors image)", "{tag}  x {xi}  y {yi}  (outside image)"),
    ("affiché {:3} {:3} {:3}", "displayed {:3} {:3} {:3}"),
    ("Les bookmarks sont gardés dans un projet", "Bookmarks are kept in a project"),
    (" · chargement…", " · loading…"),
    (" · attente du cache", " · waiting for the cache"),
    ("Séquence lue complète · ", "Whole sequence read · "),
    ("Aucun média ouvert", "No media open"),
    (
        "Double-cliquez une version dans le navigateur pour l'ouvrir en A",
        "Double-click a version in the browser to open it in A",
    ),
    (
        "Ctrl + double-clic : l'ouvrir en B · ou déposez un fichier ici",
        "Ctrl + double-click: open it in B · or drop a file here",
    ),
];
