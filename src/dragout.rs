//! Dragging a media file from the browser to Windows Explorer (or any application that accepts files).
//!
//! - Movie / single file: classic file list (CF_HDROP): Explorer copies the file.
//! - Image sequence: "virtual" files (FileGroupDescriptorW + FileContents) describing a folder
//!   named after the version containing the whole sequence; Explorer creates the folder and reads each image
//!   straight from the source file (no intermediate copy). Async mode lets
//!   Explorer copy in the background with its progress window.

use std::path::PathBuf;

/// What is dragged.
pub enum Payload {
    /// files dropped as is
    Files(Vec<PathBuf>),
    /// `folder` folder containing the files (name in the folder, source path, size)
    Folder { folder: String, files: Vec<(String, PathBuf, Option<u64>)> },
}

/// Outcome of the system drag and drop.
pub enum Outcome {
    /// dropped: the target copies by itself
    #[cfg_attr(not(windows), allow(dead_code))]
    Dropped,
    /// cancelled (Esc, or target that refuses)
    Cancelled,
    /// button released in "choose after drop" mode: nothing copied, cursor position (screen, pixels)
    Released(i32, i32),
}

/// Where the button was released.
pub enum Target {
    /// folder shown by the Explorer window (or the desktop) under the cursor
    Folder(PathBuf),
    /// over CheckMate
    #[cfg_attr(not(windows), allow(dead_code))]
    Own,
    /// another application, or folder not found
    Unknown,
}

/// Starts the system drag and drop. Blocks until the drop (or cancellation).
/// `defer_choice`: on release, the drop is cancelled and the cursor position returned; the media choice
/// then happens in CheckMate and the copy starts with [`copy_to`].
#[cfg(windows)]
pub fn start(p: Payload, defer_choice: bool) -> Result<Outcome, String> {
    win::start(p, defer_choice)
}

#[cfg(not(windows))]
pub fn start(p: Payload, defer_choice: bool) -> Result<Outcome, String> {
    match &p {
        Payload::Files(f) => {
            log::info!("drag out (not on Windows): {} file(s) {:?}", f.len(), f.first())
        }
        Payload::Folder { folder, files } => {
            log::info!("drag out (not on Windows): folder {folder} ({} files)", files.len())
        }
    }
    Ok(if defer_choice { Outcome::Released(0, 0) } else { Outcome::Cancelled })
}

/// Folder under the screen point (x, y): Explorer window (active tab) or desktop.
#[cfg(windows)]
pub fn target_at(x: i32, y: i32) -> Target {
    win::target_at(x, y)
}

#[cfg(not(windows))]
pub fn target_at(_x: i32, _y: i32) -> Target {
    // outside Windows (testing): folder given by the environment variable
    match std::env::var("CHECKMATE_TEST_DROP_DIR") {
        Ok(d) if !d.is_empty() => Target::Folder(PathBuf::from(d)),
        _ => Target::Unknown,
    }
}

/// Copies the media to `dest` (movie: the file; sequence: a folder named after the version), in the background,
/// with Windows' progress window. `done` receives the error message, if any.
pub fn copy_to(p: Payload, dest: PathBuf, done: impl FnOnce(Result<(), String>) + Send + 'static) {
    std::thread::spawn(move || done(copy_now(p, &dest)));
}

#[cfg(windows)]
fn copy_now(p: Payload, dest: &std::path::Path) -> Result<(), String> {
    win::copy_now(p, dest)
}

#[cfg(not(windows))]
fn copy_now(p: Payload, dest: &std::path::Path) -> Result<(), String> {
    let (to, files): (PathBuf, Vec<PathBuf>) = match p {
        Payload::Files(f) => (dest.to_path_buf(), f),
        Payload::Folder { folder, files } => (dest.join(folder), files.into_iter().map(|f| f.1).collect()),
    };
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    for f in files {
        let name = f.file_name().ok_or("empty file name")?;
        std::fs::copy(&f, to.join(name)).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    Ok(())
}

#[cfg(windows)]
mod win {
    use super::Payload;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::core::{implement, w, Ref, Result as WResult, BOOL, HRESULT, HSTRING, PCWSTR};
    use windows::Win32::Foundation::*;
    use windows::Win32::System::Com::*;
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    use windows::Win32::System::Memory::*;
    use windows::Win32::System::Ole::*;
    use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
    use windows::Win32::UI::Shell::*;

    const CF_HDROP_ID: u16 = 15;
    const MK_LBUTTON_BIT: u32 = 0x0001;
    const FILE_ATTRIBUTE_DIRECTORY_BIT: u32 = 0x10;
    const FILE_ATTRIBUTE_NORMAL_BIT: u32 = 0x80;

    struct Entry {
        name: String,
        path: Option<std::path::PathBuf>,
        size: Option<u64>,
        dir: bool,
    }

    #[implement(IDataObject, IDataObjectAsyncCapability)]
    struct DataObj {
        hdrop: Vec<std::path::PathBuf>,
        entries: Vec<Entry>,
        cf_desc: u16,
        cf_contents: u16,
        cf_pref: u16,
        async_mode: AtomicBool,
        in_op: AtomicBool,
    }

    #[implement(IDropSource)]
    struct DropSrc {
        /// choose after drop: cancel the drop and note that the button was released
        defer: bool,
        released: std::sync::Arc<AtomicBool>,
    }

    impl IDropSource_Impl for DropSrc_Impl {
        fn QueryContinueDrag(&self, esc: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
            if esc.as_bool() {
                return DRAGDROP_S_CANCEL;
            }
            if keys.0 & MK_LBUTTON_BIT == 0 {
                if self.defer {
                    self.released.store(true, Ordering::SeqCst);
                    return DRAGDROP_S_CANCEL;
                }
                return DRAGDROP_S_DROP;
            }
            S_OK
        }
        fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
            DRAGDROP_S_USEDEFAULTCURSORS
        }
    }

    fn hglobal_from(bytes: &[u8]) -> WResult<HGLOBAL> {
        // SAFETY: the block is at least as large as `bytes`, and locked (not null) while it is written
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len().max(1))?;
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(h);
            Ok(h)
        }
    }

    fn medium_hglobal(h: HGLOBAL) -> STGMEDIUM {
        STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: h },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        }
    }

    fn as_bytes<T>(v: &T) -> &[u8] {
        // SAFETY: `v` is a plain Windows structure (integers and UTF-16, no padding), read over its own size
        unsafe { std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>()) }
    }

    impl DataObj {
        fn formats(&self) -> Vec<FORMATETC> {
            let f = |cf: u16, tymed: TYMED, lindex: i32| FORMATETC {
                cfFormat: cf,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex,
                tymed: tymed.0 as u32,
            };
            let mut v = vec![];
            if !self.hdrop.is_empty() {
                v.push(f(CF_HDROP_ID, TYMED_HGLOBAL, -1));
            } else {
                v.push(f(self.cf_desc, TYMED_HGLOBAL, -1));
                v.push(f(self.cf_contents, TYMED_ISTREAM, -1));
            }
            v.push(f(self.cf_pref, TYMED_HGLOBAL, -1));
            v
        }
        fn supports(&self, fmt: &FORMATETC) -> bool {
            self.formats().iter().any(|x| x.cfFormat == fmt.cfFormat && (x.tymed & fmt.tymed) != 0)
        }
        fn hdrop_bytes(&self) -> Vec<u8> {
            let head = DROPFILES {
                pFiles: std::mem::size_of::<DROPFILES>() as u32,
                pt: POINT::default(),
                fNC: false.into(),
                fWide: true.into(),
            };
            let mut b = as_bytes(&head).to_vec();
            for p in &self.hdrop {
                let s: Vec<u16> = p.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
                for c in s {
                    b.extend_from_slice(&c.to_le_bytes());
                }
            }
            b.extend_from_slice(&0u16.to_le_bytes());
            b
        }
        fn desc_bytes(&self) -> Vec<u8> {
            let mut b = (self.entries.len() as u32).to_le_bytes().to_vec();
            for e in &self.entries {
                let mut d = FILEDESCRIPTORW::default();
                let mut flags = FD_ATTRIBUTES.0 as u32 | FD_PROGRESSUI.0 as u32 | FD_UNICODE.0 as u32;
                d.dwFileAttributes = if e.dir { FILE_ATTRIBUTE_DIRECTORY_BIT } else { FILE_ATTRIBUTE_NORMAL_BIT };
                if let Some(sz) = e.size.filter(|_| !e.dir) {
                    flags |= FD_FILESIZE.0 as u32;
                    d.nFileSizeHigh = (sz >> 32) as u32;
                    d.nFileSizeLow = sz as u32;
                }
                d.dwFlags = flags;
                for (i, c) in e.name.encode_utf16().take(259).enumerate() {
                    d.cFileName[i] = c;
                }
                b.extend_from_slice(as_bytes(&d));
            }
            b
        }
    }

    impl IDataObject_Impl for DataObj_Impl {
        fn GetData(&self, pfmt: *const FORMATETC) -> WResult<STGMEDIUM> {
            // SAFETY: null, or a structure of the caller that lives until the return
            let fmt = unsafe { pfmt.as_ref() }.ok_or(windows::core::Error::from(E_INVALIDARG))?;
            if !self.supports(fmt) {
                return Err(DV_E_FORMATETC.into());
            }
            if fmt.cfFormat == CF_HDROP_ID {
                return Ok(medium_hglobal(hglobal_from(&self.hdrop_bytes())?));
            }
            if fmt.cfFormat == self.cf_pref {
                return Ok(medium_hglobal(hglobal_from(&DROPEFFECT_COPY.0.to_le_bytes())?));
            }
            if fmt.cfFormat == self.cf_desc {
                return Ok(medium_hglobal(hglobal_from(&self.desc_bytes())?));
            }
            if fmt.cfFormat == self.cf_contents {
                let e = usize::try_from(fmt.lindex)
                    .ok()
                    .and_then(|i| self.entries.get(i))
                    .ok_or(windows::core::Error::from(DV_E_LINDEX))?;
                let Some(path) = &e.path else { return Err(DV_E_LINDEX.into()) };
                let hs = HSTRING::from(path.as_os_str());
                // SAFETY: `hs` is a zero-ended path that lives until the call returns
                let stm = unsafe {
                    SHCreateStreamOnFileEx(
                        PCWSTR(hs.as_ptr()),
                        (STGM_READ | STGM_SHARE_DENY_WRITE).0,
                        FILE_ATTRIBUTE_NORMAL_BIT,
                        false,
                        None,
                    )?
                };
                return Ok(STGMEDIUM {
                    tymed: TYMED_ISTREAM.0 as u32,
                    u: STGMEDIUM_0 { pstm: std::mem::ManuallyDrop::new(Some(stm)) },
                    pUnkForRelease: std::mem::ManuallyDrop::new(None),
                });
            }
            Err(DV_E_FORMATETC.into())
        }
        fn GetDataHere(&self, _f: *const FORMATETC, _m: *mut STGMEDIUM) -> WResult<()> {
            Err(E_NOTIMPL.into())
        }
        fn QueryGetData(&self, pfmt: *const FORMATETC) -> HRESULT {
            // SAFETY: null, or a structure of the caller that lives until the return
            match unsafe { pfmt.as_ref() } {
                Some(f) if self.supports(f) => S_OK,
                _ => DV_E_FORMATETC,
            }
        }
        fn GetCanonicalFormatEtc(&self, _i: *const FORMATETC, pout: *mut FORMATETC) -> HRESULT {
            // SAFETY: null, or a structure of the caller to fill
            if let Some(o) = unsafe { pout.as_mut() } {
                o.ptd = std::ptr::null_mut();
            }
            E_NOTIMPL
        }
        fn SetData(&self, _f: *const FORMATETC, pmedium: *const STGMEDIUM, release: BOOL) -> WResult<()> {
            // Explorer reports the result ("Performed DropEffect"…): just release the medium
            if release.as_bool() && !pmedium.is_null() {
                // SAFETY: not null, and `release` hands the medium over to us
                unsafe { ReleaseStgMedium(pmedium as *mut STGMEDIUM) };
            }
            Ok(())
        }
        fn EnumFormatEtc(&self, dir: u32) -> WResult<IEnumFORMATETC> {
            if dir == DATADIR_GET.0 as u32 {
                // SAFETY: the formats are copied by the call
                unsafe { SHCreateStdEnumFmtEtc(&self.formats()) }
            } else {
                Err(E_NOTIMPL.into())
            }
        }
        fn DAdvise(&self, _f: *const FORMATETC, _a: u32, _s: Ref<IAdviseSink>) -> WResult<u32> {
            Err(OLE_E_ADVISENOTSUPPORTED.into())
        }
        fn DUnadvise(&self, _c: u32) -> WResult<()> {
            Err(OLE_E_ADVISENOTSUPPORTED.into())
        }
        fn EnumDAdvise(&self) -> WResult<IEnumSTATDATA> {
            Err(OLE_E_ADVISENOTSUPPORTED.into())
        }
    }

    impl IDataObjectAsyncCapability_Impl for DataObj_Impl {
        fn SetAsyncMode(&self, on: BOOL) -> WResult<()> {
            self.async_mode.store(on.as_bool(), Ordering::SeqCst);
            Ok(())
        }
        fn GetAsyncMode(&self) -> WResult<BOOL> {
            Ok(self.async_mode.load(Ordering::SeqCst).into())
        }
        fn StartOperation(&self, _b: Ref<IBindCtx>) -> WResult<()> {
            self.in_op.store(true, Ordering::SeqCst);
            Ok(())
        }
        fn InOperation(&self) -> WResult<BOOL> {
            Ok(self.in_op.load(Ordering::SeqCst).into())
        }
        fn EndOperation(&self, _hr: HRESULT, _b: Ref<IBindCtx>, _e: u32) -> WResult<()> {
            self.in_op.store(false, Ordering::SeqCst);
            Ok(())
        }
    }

    pub fn start(p: Payload, defer: bool) -> Result<super::Outcome, String> {
        use super::Outcome;
        // SAFETY: OLE runs on this thread, which owns the window; `data`, `src` and `effect` live until `DoDragDrop` returns
        unsafe {
            // already done by the window (incoming drag and drop): no effect in that case
            let _ = OleInitialize(None);
            let cf_desc = RegisterClipboardFormatW(CFSTR_FILEDESCRIPTORW) as u16;
            let cf_contents = RegisterClipboardFormatW(CFSTR_FILECONTENTS) as u16;
            let cf_pref = RegisterClipboardFormatW(w!("Preferred DropEffect")) as u16;
            let (hdrop, entries) = match p {
                Payload::Files(f) => (f, vec![]),
                Payload::Folder { folder, files } => {
                    let mut e = vec![Entry { name: folder.clone(), path: None, size: None, dir: true }];
                    for (n, path, size) in files {
                        e.push(Entry { name: format!("{folder}\\{n}"), path: Some(path), size, dir: false });
                    }
                    (vec![], e)
                }
            };
            let data: IDataObject = DataObj {
                hdrop,
                entries,
                cf_desc,
                cf_contents,
                cf_pref,
                async_mode: AtomicBool::new(true),
                in_op: AtomicBool::new(false),
            }
            .into();
            let released = std::sync::Arc::new(AtomicBool::new(false));
            let src: IDropSource = DropSrc { defer, released: released.clone() }.into();
            let mut effect = DROPEFFECT_NONE;
            let hr = DoDragDrop(&data, &src, DROPEFFECT_COPY, &mut effect);
            if released.load(Ordering::SeqCst) {
                let mut pt = POINT::default();
                let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
                Ok(Outcome::Released(pt.x, pt.y))
            } else if hr == DRAGDROP_S_DROP {
                Ok(Outcome::Dropped)
            } else if hr == DRAGDROP_S_CANCEL || hr.is_ok() {
                Ok(Outcome::Cancelled)
            } else {
                Err(format!("DoDragDrop: {hr:?}"))
            }
        }
    }

    /// Folder shown under the screen point: desktop, or Explorer window (visible tab on Windows 11).
    pub fn target_at(x: i32, y: i32) -> super::Target {
        use super::Target;
        use windows::core::Interface;
        use windows::Win32::System::Variant::VARIANT;
        use windows::Win32::UI::WindowsAndMessaging::*;
        // SAFETY: handles and interfaces are checked before use, buffers are given with their sizes, and what the shell
        // allocates (path, `pidl`) is freed once, after its last use
        unsafe {
            let hwnd = WindowFromPoint(POINT { x, y });
            if hwnd.is_invalid() {
                return Target::Unknown;
            }
            let root = GetAncestor(hwnd, GA_ROOT);
            let mut pid = 0u32;
            GetWindowThreadProcessId(root, Some(&mut pid));
            if pid == windows::Win32::System::Threading::GetCurrentProcessId() {
                return Target::Own;
            }
            let mut cls = [0u16; 64];
            let n = GetClassNameW(root, &mut cls).max(0) as usize;
            let cname = String::from_utf16_lossy(&cls[..n]);
            if cname == "Progman" || cname == "WorkerW" {
                if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) {
                    let s = p.to_string().ok();
                    CoTaskMemFree(Some(p.0 as *const _));
                    if let Some(s) = s {
                        return Target::Folder(s.into());
                    }
                }
                return Target::Unknown;
            }
            let Ok(sw) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL) else {
                return Target::Unknown;
            };
            let count = sw.Count().unwrap_or(0);
            let mut hidden: Option<std::path::PathBuf> = None;
            for i in 0..count {
                let Ok(disp) = sw.Item(&VARIANT::from(i)) else { continue };
                let Ok(wb) = disp.cast::<IWebBrowser2>() else { continue };
                let Ok(h) = wb.HWND() else { continue };
                if h.0 != root.0 as isize {
                    continue;
                }
                let Ok(sp) = wb.cast::<IServiceProvider>() else { continue };
                let Ok(sb) = sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else { continue };
                let Ok(view) = sb.QueryActiveShellView() else { continue };
                let visible = view.GetWindow().map(|w| IsWindowVisible(w).as_bool()).unwrap_or(true);
                let Ok(fv) = view.cast::<IFolderView>() else { continue };
                let Ok(pf) = fv.GetFolder::<IPersistFolder2>() else { continue };
                let Ok(pidl) = pf.GetCurFolder() else { continue };
                let mut buf = [0u16; 260];
                let ok = SHGetPathFromIDListW(pidl, &mut buf).as_bool();
                CoTaskMemFree(Some(pidl as *const _));
                if !ok {
                    continue;
                }
                let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
                let path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n]));
                if visible {
                    return Target::Folder(path);
                }
                hidden.get_or_insert(path);
            }
            hidden.map(Target::Folder).unwrap_or(Target::Unknown)
        }
    }

    /// Copy with SHFileOperation (Windows' progress window and conflict questions).
    pub fn copy_now(p: Payload, dest: &std::path::Path) -> Result<(), String> {
        let (to, files): (std::path::PathBuf, Vec<std::path::PathBuf>) = match p {
            Payload::Files(f) => (dest.to_path_buf(), f),
            Payload::Folder { folder, files } => (dest.join(folder), files.into_iter().map(|f| f.1).collect()),
        };
        // lists terminated by a double zero
        let mut from: Vec<u16> = vec![];
        for f in &files {
            from.extend(f.as_os_str().to_string_lossy().encode_utf16());
            from.push(0);
        }
        from.push(0);
        let mut to_w: Vec<u16> = to.as_os_str().to_string_lossy().encode_utf16().collect();
        to_w.extend([0, 0]);
        // SAFETY: both lists end with two zeros, as the call requires, and live until it returns
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let mut op = SHFILEOPSTRUCTW {
                wFunc: FO_COPY,
                pFrom: PCWSTR(from.as_ptr()),
                pTo: PCWSTR(to_w.as_ptr()),
                fFlags: (FOF_NOCONFIRMMKDIR.0 | FOF_ALLOWUNDO.0) as u16,
                ..Default::default()
            };
            let r = SHFileOperationW(&mut op);
            if r != 0 {
                return Err(crate::tf!("Copie impossible : erreur {r:#x}", "Copy failed: error {r:#x}"));
            }
            if op.fAnyOperationsAborted.as_bool() {
                return Err(crate::i18n::tr("Copie interrompue.").into());
            }
        }
        Ok(())
    }
}
