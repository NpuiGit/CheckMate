//! What it takes to render a frame of the player away from the interface thread: described there (view, images to
//! read, drawings), then read and rendered by a task (copy, review PDF).

use super::*;
use crate::render::{draw_annotations, font_pub};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};

/// Image of a slot: already in the cache, or where to read it.
pub enum FrameSource {
    Nothing,
    Here(Arc<Frame>),
    Image { path: PathBuf, layer: Option<String> },
    Movie { path: PathBuf, info: Box<movie::MovieInfo>, index: usize },
}

impl FrameSource {
    pub fn read(self) -> Option<Arc<Frame>> {
        match self {
            FrameSource::Nothing => None,
            FrameSource::Here(f) => Some(f),
            FrameSource::Image { path, layer } => readers::read_image(&path, layer.as_deref(), true).ok().map(Arc::new),
            FrameSource::Movie { path, info, index } => {
                let pixels = crate::movie::image_at(&path, &info, index)?;
                Some(Arc::new(Frame { w: info.width, h: info.height, pixels, alpha_varies: false, baked: false }))
            }
        }
    }
}

/// A frame as shown in the viewer, with its drawings.
pub struct Capture {
    pub snap: Snap,
    pub images: [FrameSource; 2],
    pub shapes: Vec<Shape>,
}

impl Capture {
    /// At its original size, or smaller to fit in `max` pixels.
    pub fn render(self, max: Option<u32>) -> Option<image::RgbImage> {
        let [fa, fb] = self.images.map(FrameSource::read);
        let (w0, h0) = self.snap.native_size();
        let k = max.map_or(1.0, |m| (m as f32 / w0.max(h0) as f32).min(1.0));
        let size = |v: u32| ((v as f32 * k).round() as u32).max(1);
        let (w, h, rgba) = self.snap.render(fa.as_deref(), fb.as_deref(), size(w0), size(h0))?;
        let mut pix = tiny_skia::Pixmap::from_vec(rgba, tiny_skia::IntSize::from_wh(w, h)?)?;
        // same place as in the viewer: B alone is reframed, side by side draws on both halves
        let maps = self.snap.shape_maps(w, h);
        let panel_w = if self.snap.mode == Mode::Side { w0 / 2 } else { w0 };
        draw_annotations(&mut pix, &self.shapes, &maps, Some((panel_w as f32 / 1600.0).max(1.0) * k), font_pub());
        let rgb = pix.data().as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        image::RgbImage::from_raw(w, h, rgb)
    }
}

/// How far a task is, seen from both sides.
pub struct Progress {
    done: AtomicUsize,
    pub total: usize,
    cancel: AtomicBool,
    ctx: egui::Context,
}

impl Progress {
    pub fn done(&self) -> usize {
        self.done.load(Ordering::Relaxed)
    }
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    /// One more step done: the interface shows it.
    pub fn step(&self) {
        self.done.fetch_add(1, Ordering::Relaxed);
        self.ctx.request_repaint();
    }
}

/// Work done away from the interface thread, which looks at `poll` at each frame. Cancelled when dropped.
pub struct Task<T> {
    rx: Receiver<T>,
    pub progress: Arc<Progress>,
}

impl<T: Send + 'static> Task<T> {
    pub fn spawn(ctx: &egui::Context, total: usize, work: impl FnOnce(&Progress) -> T + Send + 'static) -> Self {
        let (tx, rx) = sync_channel(1);
        let progress =
            Arc::new(Progress { done: AtomicUsize::new(0), total, cancel: AtomicBool::new(false), ctx: ctx.clone() });
        let p = progress.clone();
        std::thread::spawn(move || {
            let out = work(&p);
            let _ = tx.send(out);
            p.ctx.request_repaint();
        });
        Task { rx, progress }
    }

    /// None: not finished. Some(None): it failed (panic).
    pub fn poll(&self) -> Option<Option<T>> {
        match self.rx.try_recv() {
            Ok(x) => Some(Some(x)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }

    /// Waits for the end (the application closes).
    pub fn wait(self) -> Option<T> {
        self.rx.recv().ok()
    }
}

impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
    }
}
