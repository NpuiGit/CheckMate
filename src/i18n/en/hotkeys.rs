//! English translations — keyboard shortcuts: action labels, help window groups, key names.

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
    ("Inverser le sens de lecture", "Reverse the playback direction"),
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
    ("Afficher / masquer le masque de recadrage", "Show / hide the crop mask"),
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
];
