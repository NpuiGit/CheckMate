//! Access to OpenColorIO (statically linked, see build.rs and native/ocio_shim.cpp).
//!
//! Only used to read a config and sample its conversions: `color_ocio.rs` turns them into curves and 3D LUTs,
//! then applied by the GPU.

use serde::Deserialize;
use std::ffi::{c_char, c_int, CStr, CString};

#[repr(C)]
struct Raw {
    _p: [u8; 0],
}

extern "C" {
    fn cm_ocio_open(path: *const c_char, err: *mut c_char, errlen: usize) -> *mut Raw;
    fn cm_ocio_close(h: *mut Raw);
    fn cm_ocio_version() -> *const c_char;
    fn cm_ocio_clear_cache(h: *mut Raw);
    fn cm_ocio_describe(h: *mut Raw, err: *mut c_char, errlen: usize) -> *mut c_char;
    fn cm_ocio_free_str(s: *mut c_char);
    fn cm_ocio_apply_vt(
        h: *mut Raw,
        vt: *const c_char,
        rgb: *mut f32,
        npix: usize,
        err: *mut c_char,
        errlen: usize,
    ) -> c_int;
    fn cm_ocio_file_rule(h: *mut Raw, path: *const c_char, out: *mut c_char, outlen: usize) -> c_int;
    fn cm_ocio_apply_cs(
        h: *mut Raw,
        src: *const c_char,
        dst: *const c_char,
        rgb: *mut f32,
        npix: usize,
        is_noop: *mut c_int,
        err: *mut c_char,
        errlen: usize,
    ) -> c_int;
    fn cm_ocio_apply_view(
        h: *mut Raw,
        src: *const c_char,
        display: *const c_char,
        view: *const c_char,
        inverse: c_int,
        rgb: *mut f32,
        npix: usize,
        is_noop: *mut c_int,
        err: *mut c_char,
        errlen: usize,
    ) -> c_int;
}

#[derive(Deserialize, Debug, Clone)]
pub struct OcioColorSpace {
    pub name: String,
    pub aliases: Vec<String>,
    pub encoding: String,
    #[allow(dead_code)]
    pub family: String,
    pub data: bool,
}

#[derive(Deserialize, Debug, Clone)]
pub struct OcioView {
    pub name: String,
    pub raw: bool,
}

#[derive(Deserialize, Debug, Clone)]
pub struct OcioDisplay {
    pub name: String,
    pub views: Vec<OcioView>,
}

/// Contents of a config, as described by OCIO.
#[derive(Deserialize, Debug, Clone)]
pub struct Description {
    pub name: String,
    pub colorspaces: Vec<OcioColorSpace>,
    pub roles: Vec<(String, String)>,
    pub displays: Vec<OcioDisplay>,
    pub default_display: String,
    pub default_view: String,
}

/// An open OCIO config. OCIO guarantees reading a config from several threads.
pub struct Config {
    h: *mut Raw,
}
// SAFETY: the handle is only an address, freed once by `Drop`
unsafe impl Send for Config {}
// SAFETY: OCIO allows reading a config from several threads; its processor cache has its own lock
unsafe impl Sync for Config {}

impl Drop for Config {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, closed only here
        unsafe { cm_ocio_close(self.h) }
    }
}

const ERR: usize = 2048;

fn err_string(buf: &[c_char]) -> String {
    // SAFETY: the buffer starts zeroed and the shim always ends what it writes with a zero
    let s = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().trim().to_string();
    if s.is_empty() {
        crate::i18n::tr("erreur OCIO").into()
    } else {
        s
    }
}

fn cstr(s: &str) -> Result<CString, String> {
    CString::new(s).map_err(|_| crate::tf!("nom invalide : {s:?}", "invalid name: {s:?}"))
}

/// Built-in OpenColorIO version (e.g. "2.6.0").
pub fn version() -> String {
    // SAFETY: constant string of the library, ended by a zero
    unsafe { CStr::from_ptr(cm_ocio_version()) }.to_string_lossy().into_owned()
}

impl Config {
    /// Opens a .ocio file, or a config built into OCIO ("ocio://studio-config-latest"…).
    pub fn open(path: &str) -> Result<Config, String> {
        let p = cstr(path)?;
        let mut err = vec![0 as c_char; ERR];
        // SAFETY: the path and the error buffer live until the call returns, with its size
        let h = unsafe { cm_ocio_open(p.as_ptr(), err.as_mut_ptr(), ERR) };
        if h.is_null() {
            return Err(err_string(&err));
        }
        Ok(Config { h })
    }

    /// Frees the processors OCIO keeps in cache (several tens of MB after analysing a config).
    pub fn clear_cache(&self) {
        // SAFETY: the config is open
        unsafe { cm_ocio_clear_cache(self.h) }
    }

    pub fn describe(&self) -> Result<Description, String> {
        let mut err = vec![0 as c_char; ERR];
        // SAFETY: the config is open, and the strings and buffers passed live until the call returns, with their sizes
        let s = unsafe { cm_ocio_describe(self.h, err.as_mut_ptr(), ERR) };
        if s.is_null() {
            return Err(err_string(&err));
        }
        // SAFETY: not null (checked), ended by a zero, freed only below
        let json = unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned();
        // SAFETY: given by `cm_ocio_describe`, copied above and not used after
        unsafe { cm_ocio_free_str(s) };
        serde_json::from_str(&json).map_err(|e| e.to_string())
    }

    /// Color space given by the config's file rules (`file_rules`) for this path, if a rule other than the
    /// default one applies.
    pub fn file_rule(&self, path: &str) -> Option<String> {
        let p = cstr(path).ok()?;
        let mut out = vec![0 as c_char; 512];
        // SAFETY: the config is open, and the strings and buffers passed live until the call returns, with their sizes
        let r = unsafe { cm_ocio_file_rule(self.h, p.as_ptr(), out.as_mut_ptr(), out.len()) };
        // SAFETY: written by the shim, which ends it with a zero
        (r == 1).then(|| unsafe { CStr::from_ptr(out.as_ptr()) }.to_string_lossy().into_owned())
    }

    /// Converts interleaved RGB pixels in place from one color space to another. Returns "no-op".
    pub fn apply_cs(&self, src: &str, dst: &str, rgb: &mut [f32]) -> Result<bool, String> {
        let (s, d) = (cstr(src)?, cstr(dst)?);
        let mut err = vec![0 as c_char; ERR];
        let mut noop: c_int = 0;
        // SAFETY: the config is open, and the strings and buffers passed live until the call returns, with their sizes; `rgb` holds `len / 3` pixels
        let r = unsafe {
            cm_ocio_apply_cs(
                self.h,
                s.as_ptr(),
                d.as_ptr(),
                rgb.as_mut_ptr(),
                rgb.len() / 3,
                &mut noop,
                err.as_mut_ptr(),
                ERR,
            )
        };
        if r != 0 {
            return Err(err_string(&err));
        }
        Ok(noop != 0)
    }

    /// Applies the config's view transform `vt` in place (scene reference -> display reference).
    pub fn apply_vt(&self, vt: &str, rgb: &mut [f32]) -> Result<(), String> {
        let v = cstr(vt)?;
        let mut err = vec![0 as c_char; ERR];
        // SAFETY: the config is open, and the strings and buffers passed live until the call returns, with their sizes; `rgb` holds `len / 3` pixels
        let r = unsafe { cm_ocio_apply_vt(self.h, v.as_ptr(), rgb.as_mut_ptr(), rgb.len() / 3, err.as_mut_ptr(), ERR) };
        if r != 0 {
            return Err(err_string(&err));
        }
        Ok(())
    }

    /// Converts RGB pixels in place from a color space to a display / view (or the reverse: display values ->
    /// color space). Returns "no-op".
    pub fn apply_view(
        &self,
        src: &str,
        display: &str,
        view: &str,
        inverse: bool,
        rgb: &mut [f32],
    ) -> Result<bool, String> {
        let (s, d, v) = (cstr(src)?, cstr(display)?, cstr(view)?);
        let mut err = vec![0 as c_char; ERR];
        let mut noop: c_int = 0;
        // SAFETY: the config is open, and the strings and buffers passed live until the call returns, with their sizes; `rgb` holds `len / 3` pixels
        let r = unsafe {
            cm_ocio_apply_view(
                self.h,
                s.as_ptr(),
                d.as_ptr(),
                v.as_ptr(),
                inverse as c_int,
                rgb.as_mut_ptr(),
                rgb.len() / 3,
                &mut noop,
                err.as_mut_ptr(),
                ERR,
            )
        };
        if r != 0 {
            return Err(err_string(&err));
        }
        Ok(noop != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_studio_config() {
        assert!(version().starts_with('2'));
        let c = Config::open("ocio://studio-config-latest").unwrap();
        let d = c.describe().unwrap();
        assert!(d.colorspaces.iter().any(|c| c.name == "ACEScg"));
        assert!(d.displays.iter().any(|x| x.name == "sRGB - Display"));
        let mut px = [0.18f32, 0.18, 0.18];
        let noop = c.apply_view("ACEScg", "sRGB - Display", "Un-tone-mapped", false, &mut px).unwrap();
        assert!(!noop);
        assert!((px[0] - 0.4613).abs() < 0.003, "{px:?}");
        assert!(Config::open("/nexiste/pas.ocio").is_err());
    }
}
