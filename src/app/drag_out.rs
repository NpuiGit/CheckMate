//! Dragging a version outside (Explorer).

use super::*;

/// Drag in progress of a browser version.
pub struct DragOut {
    pub version: Version,
    /// media of the version (image sequences, movies)
    pub items: Vec<Arc<Sequence>>,
    pub sel: usize,
    /// row the drag starts from (to place the media choice); not read yet
    #[allow(dead_code)]
    pub origin: egui::Rect,
}

/// Version dragged to Explorer, waiting for the media choice (after the drop).
pub struct DragChoice {
    pub version: Version,
    pub items: Vec<Arc<Sequence>>,
    /// drop folder found under the cursor
    pub dest: Option<PathBuf>,
}

/// Dragging a version outside (Explorer).
pub struct DragOutState {
    /// drag of a browser version outside (Explorer)
    pub current: Option<DragOut>,
    pub choice: Option<DragChoice>,
    /// errors of copies started after a drag to Explorer (shown by the interface)
    pub copy_errors: Arc<parking_lot::Mutex<Vec<String>>>,
    /// release the mouse button on the egui side after a system drag (DoDragDrop swallows the release)
    pub fake_release: bool,
}
