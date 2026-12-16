//! English translations — keyboard shortcuts: action labels, help window groups, key names, Shortcuts tab
//! of the settings.

pub const PAIRS: &[(&str, &str)] = &[
    // groups ("Lecture", "Général", "Annotations": other tables)
    ("Vue", "View"),
    ("Comparaison", "Comparison"),
    // key names ("Espace": general)
    ("Maj", "Shift"),
    ("Échap", "Esc"),
    ("Début", "Home"),
    ("Fin", "End"),
    // playback
    ("Lecture / pause", "Play / pause"),
    ("Frame précédente", "Previous frame"),
    ("Frame suivante", "Next frame"),
    ("10 frames en arrière", "10 frames back"),
    ("10 frames en avant", "10 frames forward"),
    ("Première frame", "First frame"),
    ("Dernière frame", "Last frame"),
    ("Point d'entrée de la boucle", "Loop in point"),
    ("Point de sortie de la boucle", "Loop out point"),
    ("Effacer les points d'entrée / sortie", "Clear the in / out points"),
    // view
    ("Adapter à la fenêtre", "Fit to window"),
    ("Zoom 100 %", "Zoom 100 %"),
    ("Zoom 200 %", "Zoom 200 %"),
    ("Infos à l'écran : tout → n° de frame → rien", "On-screen info: all → frame number → none"),
    ("Alterner RVB → A → damier", "Cycle RGB → A → checkerboard"),
    ("Pipette (valeurs du pixel)", "Colour picker (pixel values)"),
    // comparison (mode labels: general, from `MODES`)
    ("Version B suivante", "Next B version"),
    ("Version B précédente", "Previous B version"),
    // annotations
    ("Main levée", "Freehand"),
    ("Rectangle", "Rectangle"),
    ("Ellipse", "Ellipse"),
    ("Flèche", "Arrow"),
    ("Texte", "Text"),
    ("Gomme", "Eraser"),
    ("Annuler la dernière annotation", "Undo last annotation"),
    ("Frame annotée précédente", "Previous annotated frame"),
    ("Frame annotée suivante", "Next annotated frame"),
    // general ("Viewer en plein écran": header, "Réglages…": general)
    ("Quitter l'outil d'annotation, puis le plein écran", "Leave the annotation tool, then full screen"),
    ("Copier le viewport tel qu'affiché (zoom compris)", "Copy the viewport as displayed (zoom included)"),
    ("Copier l'image affichée à 100 % (sans le zoom)", "Copy the displayed image at 100 % (without zoom)"),
    // Settings > Shortcuts ("Annuler": general)
    ("Raccourcis", "Shortcuts"),
    (
        "Cliquez un raccourci puis appuyez sur la nouvelle combinaison (Échap annule). + en ajoute un, ✕ le retire. Les raccourcis modifiés sont en jaune.",
        "Click a shortcut, then press the new key combination (Esc cancels). + adds one, ✕ removes it. Changed shortcuts are shown in yellow.",
    ),
    ("Rechercher", "Search"),
    ("Rétablir tous les raccourcis par défaut ?", "Restore every default shortcut?"),
    ("Rétablir", "Restore"),
    ("Tout rétablir par défaut", "Restore all defaults"),
    ("est déjà utilisé par", "is already used by"),
    ("Échanger", "Swap"),
    ("Réattribuer", "Reassign"),
    ("Appuyez sur une touche…", "Press a key…"),
    ("Cliquez pour changer", "Click to change"),
    ("Retirer ce raccourci", "Remove this shortcut"),
    ("Ajouter un raccourci", "Add a shortcut"),
    ("Rétablir le raccourci par défaut", "Restore the default shortcut"),
    ("Touche réservée au presse-papiers", "Key reserved for the clipboard"),
    (
        "Échap seule ferme les fenêtres et annule : choisissez une autre touche",
        "Esc alone closes windows and cancels: choose another key",
    ),
    (
        "Ce raccourci reste actif pendant la saisie : il faut Ctrl ou Alt",
        "This shortcut stays active while typing: it needs Ctrl or Alt",
    ),
];
