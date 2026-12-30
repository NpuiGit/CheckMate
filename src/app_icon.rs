//! Icon of the main window (title bar, taskbar, Alt+Tab).
//!
//! Windows: read from the exe, drawn for each size (no picture to decode or scale at launch), light or dark as
//! chosen in Windows' settings. Read once, at launch: nothing is watched afterwards. The icon of the exe itself
//! (Explorer, shortcuts, right-click menu) can't follow the theme: it is the dark one, readable on both.

/// Icons in the exe's resources (`build.rs`). 1 comes first: Explorer and the shortcuts show it.
#[cfg(windows)]
const DARK_ID: u16 = 1;
#[cfg(windows)]
const LIGHT_ID: u16 = 2;

/// Icon given to eframe when it creates the window.
#[cfg(windows)]
pub fn for_eframe() -> egui::IconData {
    // empty: eframe leaves the icon alone, `install` sets it
    egui::IconData::default()
}

#[cfg(not(windows))]
pub fn for_eframe() -> egui::IconData {
    let Ok(img) = image::load_from_memory(include_bytes!("../assets/checkmate.png")) else {
        return egui::IconData::default();
    };
    let img = img.to_rgba8();
    let (width, height) = img.dimensions();
    egui::IconData { rgba: img.into_raw(), width, height }
}

/// Windows: sets the icon of the main window for the current theme, before the window shows up.
pub fn install(cc: &eframe::CreationContext<'_>) {
    #[cfg(windows)]
    {
        use eframe::egui_wgpu::wgpu::rwh::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = cc.window_handle() {
            if let RawWindowHandle::Win32(w) = h.as_raw() {
                win::set(w.hwnd.get());
            }
        }
    }
    #[cfg(not(windows))]
    let _ = cc;
}

#[cfg(windows)]
mod win {
    use super::{DARK_ID, LIGHT_ID};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, SM_CXICON,
        SM_CXSMICON, WM_SETICON,
    };

    /// `value`: `SystemUsesLightTheme` (taskbar) or `AppsUseLightTheme` (title bars). Dark if unknown.
    fn icon_id(value: &str) -> u16 {
        let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        if crate::shell_menu::reg::get_dword(key, value) == Some(1) {
            LIGHT_ID
        } else {
            DARK_ID
        }
    }

    pub fn set(hwnd: isize) {
        // big = taskbar and Alt+Tab, small = title bar: Windows has a separate theme for each
        for (kind, metric, theme) in
            [(ICON_BIG, SM_CXICON, "SystemUsesLightTheme"), (ICON_SMALL, SM_CXSMICON, "AppsUseLightTheme")]
        {
            // the icons live as long as the window: never freed
            // SAFETY: the icon name is a resource number (MAKEINTRESOURCE), and `hwnd` the main window
            unsafe {
                let px = GetSystemMetrics(metric);
                let name = icon_id(theme) as usize as *const u16; // MAKEINTRESOURCE
                let icon = LoadImageW(GetModuleHandleW(std::ptr::null()), name, IMAGE_ICON, px, px, LR_DEFAULTCOLOR);
                if icon.is_null() {
                    log::warn!("window icon ({px} px): {}", std::io::Error::last_os_error());
                } else {
                    SendMessageW(hwnd as HWND, WM_SETICON, kind as usize, icon as isize);
                }
            }
        }
    }
}
