//! Glisser d'une version vers l'extérieur (Explorateur).

use super::*;

/// Glisser en cours d'une version du navigateur.
pub struct DragOut {
    pub version: Version,
    /// médias de la version (séquences d'images, films)
    pub items: Vec<Arc<Sequence>>,
    pub sel: usize,
    /// ligne d'où part le glisser (pour placer le choix du média) ; pas encore lue
    #[allow(dead_code)]
    pub origin: egui::Rect,
}

/// Version glissée vers l'Explorateur, en attente du choix du média (après le lâcher).
pub struct DragChoice {
    pub version: Version,
    pub items: Vec<Arc<Sequence>>,
    /// dossier de dépôt trouvé sous le curseur
    pub dest: Option<PathBuf>,
}

/// Glisser d'une version vers l'extérieur (Explorateur).
pub struct DragOutState {
    /// glisser d'une version du navigateur vers l'extérieur (Explorateur)
    pub current: Option<DragOut>,
    pub choice: Option<DragChoice>,
    /// erreurs des copies lancées après un glisser vers l'Explorateur (affichées par l'interface)
    pub copy_errors: Arc<parking_lot::Mutex<Vec<String>>>,
    /// relâcher le bouton de la souris côté egui après un glisser système (DoDragDrop avale le relâchement)
    pub fake_release: bool,
}
