//! Annotation cursor: a white crosshair over a dark outline with a dot of the pen colour, visible on black as on
//! white frames (the system crosshair disappears on dark images).
//!
//! On Windows it is a real system cursor: Windows moves it on its own, without waiting for CheckMate to repaint, so
//! it never lags behind the mouse. The window procedure is subclassed to answer `WM_SETCURSOR` with it while the
//! viewer asks for it (`set`). Elsewhere `native()` is false and the viewer draws the same crosshair itself.

use egui::Color32;

/// Arms of the crosshair, in points: gap around the centre, length, outline and line widths, dot radius.
pub const GAP: f32 = 4.0;
pub const ARM: f32 = 11.0;
pub const OUTLINE_W: f32 = 3.5;
pub const LINE_W: f32 = 1.5;
pub const DOT_R: f32 = 2.0;

/// RGBA pixels of the cursor (not premultiplied), `size` x `size`, centred on pixel `size / 2`, drawn at `scale`
/// pixels per point.
#[cfg_attr(not(windows), allow(dead_code))] // Windows cursor, and tests
pub fn image(size: u32, scale: f32, pen: Color32) -> Vec<u8> {
    let c = (size / 2) as f32 + 0.5;
    let mut px = vec![0u8; (size * size * 4) as usize];
    // distance from p to the four arms
    let arm_dist = |x: f32, y: f32| -> f32 {
        let (dx, dy) = ((x - c).abs(), (y - c).abs());
        let (g, a) = (GAP * scale, ARM * scale);
        let along = |t: f32| {
            if t < g {
                g - t
            } else if t > a {
                t - a
            } else {
                0.0
            }
        };
        let h = (along(dx).powi(2) + dy * dy).sqrt();
        let v = (along(dy).powi(2) + dx * dx).sqrt();
        h.min(v)
    };
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = arm_dist(fx, fy);
            let r = ((fx - c).powi(2) + (fy - c).powi(2)).sqrt();
            // coverage with one pixel of anti-aliasing
            let cover = |half: f32, d: f32| (half - d + 0.5).clamp(0.0, 1.0);
            let outline = cover(OUTLINE_W * scale / 2.0, d).max(cover(DOT_R * scale + scale, r));
            let line = cover(LINE_W * scale / 2.0, d);
            let dot = cover(DOT_R * scale, r);
            // white line, then the pen dot, over the dark outline (black)
            let mut rgb = [0.0f32; 3];
            let mut a = outline * 200.0 / 255.0;
            for (col, k) in [([255.0, 255.0, 255.0], line), ([pen.r() as f32, pen.g() as f32, pen.b() as f32], dot)] {
                for i in 0..3 {
                    rgb[i] = rgb[i] * (1.0 - k) + col[i] * k;
                }
                a = a * (1.0 - k) + k;
            }
            let i = ((y * size + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&[rgb[0] as u8, rgb[1] as u8, rgb[2] as u8, (a * 255.0).round() as u8]);
        }
    }
    px
}

/// Side of the cursor image in pixels for `scale` pixels per point.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn size_for(scale: f32) -> u32 {
    (((ARM + OUTLINE_W) * 2.0 * scale).ceil() as u32 + 2).max(32)
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        CreateBitmap, CreateCompatibleBitmap, DeleteObject, GetDC, ReleaseDC, SetBitmapBits,
    };
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, DestroyCursor, SetCursor, HCURSOR, HTCLIENT, ICONINFO, WM_SETCURSOR,
    };

    static INSTALLED: AtomicBool = AtomicBool::new(false);
    static ACTIVE: AtomicBool = AtomicBool::new(false);
    static CURSOR: AtomicIsize = AtomicIsize::new(0);
    /// pen colour and size of `CURSOR`
    static KEY: AtomicU64 = AtomicU64::new(u64::MAX);

    pub fn install(hwnd: *mut core::ffi::c_void) {
        // SAFETY: the main window, of this thread; `proc` lives as long as the program
        let ok = unsafe { SetWindowSubclass(HWND(hwnd), Some(proc), 0xC4EC, 0) };
        INSTALLED.store(ok.as_bool(), Ordering::Relaxed);
        if !ok.as_bool() {
            log::warn!("annotation cursor: window subclass refused, the crosshair is drawn by CheckMate");
        }
    }

    pub fn native() -> bool {
        INSTALLED.load(Ordering::Relaxed)
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
        if msg == WM_SETCURSOR && (lp.0 & 0xffff) as u32 == HTCLIENT && ACTIVE.load(Ordering::Relaxed) {
            let h = CURSOR.load(Ordering::Relaxed);
            if h != 0 {
                // SAFETY: a cursor made by `create`, destroyed only once replaced in `CURSOR`
                unsafe { SetCursor(Some(HCURSOR(h as *mut _))) };
                return LRESULT(1);
            }
        }
        // SAFETY: called from the window procedure, with the arguments it received
        unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
    }

    pub fn set(pen: Option<Color32>, scale: f32) {
        let Some(pen) = pen else {
            ACTIVE.store(false, Ordering::Relaxed);
            return;
        };
        let size = size_for(scale);
        let key = (u32::from_le_bytes(pen.to_array()) as u64) << 16 | size as u64;
        if KEY.load(Ordering::Relaxed) != key {
            if let Some(h) = create(size, scale, pen) {
                let old = CURSOR.swap(h.0 as isize, Ordering::Relaxed);
                KEY.store(key, Ordering::Relaxed);
                // SAFETY: `h` was just made; `old`, made by an earlier call, is no longer in `CURSOR`, and replaced on
                // screen before it is destroyed
                unsafe {
                    if ACTIVE.load(Ordering::Relaxed) {
                        SetCursor(Some(h));
                    }
                    if old != 0 {
                        let _ = DestroyCursor(HCURSOR(old as *mut _));
                    }
                }
            }
        }
        if !ACTIVE.swap(true, Ordering::Relaxed) {
            let h = CURSOR.load(Ordering::Relaxed);
            if h != 0 {
                // SAFETY: a cursor made by `create`, destroyed only once replaced in `CURSOR`
                unsafe { SetCursor(Some(HCURSOR(h as *mut _))) };
            }
        }
    }

    fn create(size: u32, scale: f32, pen: Color32) -> Option<HCURSOR> {
        let mut bgra = image(size, scale, pen);
        bgra.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
        let s = size as i32;
        // SAFETY: the bitmaps are read from buffers of their size, checked before use, and freed once the icon has its
        // own copy
        unsafe {
            let dc = GetDC(None);
            let color = CreateCompatibleBitmap(dc, s, s);
            ReleaseDC(None, dc);
            if color.is_invalid() {
                return None;
            }
            SetBitmapBits(color, bgra.len() as u32, bgra.as_ptr() as *const _);
            let mask_bits = vec![0xffu8; (((size + 15) >> 4) << 1) as usize * size as usize];
            let mask = CreateBitmap(s, s, 1, 1, Some(mask_bits.as_ptr() as *const _));
            let info = ICONINFO {
                fIcon: false.into(),
                xHotspot: size / 2,
                yHotspot: size / 2,
                hbmMask: mask,
                hbmColor: color,
            };
            let icon = CreateIconIndirect(&info);
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mask.into());
            icon.ok().map(|i| HCURSOR(i.0))
        }
    }
}

/// Subclasses the main window so that the annotation cursor can be a system cursor (Windows).
pub fn install(cc: &eframe::CreationContext<'_>) {
    #[cfg(windows)]
    {
        use eframe::egui_wgpu::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = cc.window_handle() {
            if let RawWindowHandle::Win32(w) = h.as_raw() {
                win::install(w.hwnd.get() as *mut _);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = cc;
}

/// The annotation cursor is a system cursor: the viewer doesn't draw it.
pub fn native() -> bool {
    #[cfg(windows)]
    return win::native();
    #[cfg(not(windows))]
    false
}

/// Shows the annotation cursor in the window (`Some(pen colour)`), or gives the cursor back to egui (`None`).
/// To call on every frame while `native()`.
pub fn set(pen: Option<Color32>, pixels_per_point: f32) {
    #[cfg(windows)]
    win::set(pen, pixels_per_point);
    #[cfg(not(windows))]
    let _ = (pen, pixels_per_point);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crosshair_is_opaque_on_its_arms_and_clear_elsewhere() {
        let s = size_for(1.0);
        let px = image(s, 1.0, Color32::RED);
        let at = |x: u32, y: u32| &px[((y * s + x) * 4) as usize..((y * s + x) * 4 + 4) as usize];
        let c = s / 2;
        // on an arm: white and opaque
        assert_eq!(at(c + 7, c), &[255, 255, 255, 255]);
        // the pen dot in the centre
        assert_eq!(at(c, c)[0], 255);
        assert!(at(c, c)[1] < 10);
        // a corner: transparent
        assert_eq!(at(1, 1)[3], 0);
    }
}
