//! Runtime `dlopen` shim replacing `libxdo` / `libxdo-sys`.
//!
//! Avoids hard `DT_NEEDED: libxdo.so.3` on Linux so binaries run on distros
//! shipping `libxdo.so.4` (Arch Linux `xdotool >= 4`), `libxdo.so.3` (Debian/Ubuntu),
//! or Wayland-minimal setups without `libxdo` installed.

use std::ffi::NulError;
use std::fmt;

#[derive(Debug)]
pub enum CreationError {
    Nul(NulError),
    Ffi,
}

impl From<NulError> for CreationError {
    fn from(err: NulError) -> Self {
        Self::Nul(err)
    }
}

impl fmt::Display for CreationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nul(e) => write!(f, "Nul byte in string: {e}"),
            Self::Ffi => write!(f, "Failed to initialize libxdo via dlopen"),
        }
    }
}

impl std::error::Error for CreationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Nul(e) => Some(e),
            Self::Ffi => None,
        }
    }
}

#[derive(Debug)]
pub enum OpError {
    Nul(NulError),
    Ffi(i32),
}

impl From<NulError> for OpError {
    fn from(err: NulError) -> Self {
        Self::Nul(err)
    }
}

impl fmt::Display for OpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nul(e) => write!(f, "Nul byte in string: {e}"),
            Self::Ffi(code) => write!(f, "libxdo call failed with code {code}"),
        }
    }
}

impl std::error::Error for OpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Nul(e) => Some(e),
            Self::Ffi(_) => None,
        }
    }
}

#[cfg(unix)]
mod imp {
    use super::{CreationError, OpError};
    use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void, CStr, CString};

    const CURRENT_WINDOW: c_ulong = 0;

    type XdoNewFn = unsafe extern "C" fn(*const c_char) -> *mut c_void;
    type XdoFreeFn = unsafe extern "C" fn(*mut c_void);
    type XdoSendKeysequenceWindowFn =
        unsafe extern "C" fn(*const c_void, c_ulong, *const c_char, c_uint) -> c_int;

    const CANDIDATES: [&CStr; 3] = [c"libxdo.so.4", c"libxdo.so.3", c"libxdo.so"];

    pub struct XDo {
        lib: *mut c_void,
        handle: *mut c_void,
        free_fn: XdoFreeFn,
        send_fn: XdoSendKeysequenceWindowFn,
    }

    // Matches upstream libxdo lifetime pattern; handle belongs exclusively to this XDo instance.
    unsafe impl Send for XDo {}

    impl XDo {
        pub fn new(display: Option<&str>) -> Result<Self, CreationError> {
            let display_cstr = match display {
                Some(d) => Some(CString::new(d)?),
                None => None,
            };

            let mut lib: *mut c_void = std::ptr::null_mut();
            for candidate in CANDIDATES {
                // SAFETY: `candidate` is a valid static NUL-terminated C string.
                let opened = unsafe { libc::dlopen(candidate.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
                if !opened.is_null() {
                    lib = opened;
                    break;
                }
            }
            if lib.is_null() {
                return Err(CreationError::Ffi);
            }

            // SAFETY: `lib` is a valid dlopen handle and symbol names are valid NUL-terminated C strings.
            let (new_sym, free_sym, send_sym) = unsafe {
                (
                    libc::dlsym(lib, c"xdo_new".as_ptr()),
                    libc::dlsym(lib, c"xdo_free".as_ptr()),
                    libc::dlsym(lib, c"xdo_send_keysequence_window".as_ptr()),
                )
            };
            if new_sym.is_null() || free_sym.is_null() || send_sym.is_null() {
                // SAFETY: `lib` is a valid handle returned by `dlopen`.
                unsafe {
                    libc::dlclose(lib);
                }
                return Err(CreationError::Ffi);
            }

            // SAFETY: symbol signatures match `xdo.h` C ABI across libxdo 3 & 4.
            let (new_fn, free_fn, send_fn): (XdoNewFn, XdoFreeFn, XdoSendKeysequenceWindowFn) = unsafe {
                (
                    std::mem::transmute::<*mut c_void, XdoNewFn>(new_sym),
                    std::mem::transmute::<*mut c_void, XdoFreeFn>(free_sym),
                    std::mem::transmute::<*mut c_void, XdoSendKeysequenceWindowFn>(send_sym),
                )
            };

            let display_ptr = display_cstr.as_ref().map_or(std::ptr::null(), |s| s.as_ptr());
            // SAFETY: `display_ptr` is either NULL or points to live NUL-terminated `display_cstr`.
            let handle = unsafe { new_fn(display_ptr) };
            if handle.is_null() {
                // SAFETY: `lib` is a valid handle returned by `dlopen`.
                unsafe {
                    libc::dlclose(lib);
                }
                return Err(CreationError::Ffi);
            }

            Ok(Self {
                lib,
                handle,
                free_fn,
                send_fn,
            })
        }

        pub fn send_keysequence(&self, sequence: &str, delay: u32) -> Result<(), OpError> {
            let seq = CString::new(sequence)?;
            // SAFETY: `self.handle` is a valid `xdo_t *` and `seq` is NUL-terminated.
            let res = unsafe { (self.send_fn)(self.handle, CURRENT_WINDOW, seq.as_ptr(), delay as c_uint) };
            if res == 0 {
                Ok(())
            } else {
                Err(OpError::Ffi(res))
            }
        }
    }

    impl Drop for XDo {
        fn drop(&mut self) {
            // SAFETY: `self.handle` and `self.lib` are valid and only freed here.
            unsafe {
                (self.free_fn)(self.handle);
                libc::dlclose(self.lib);
            }
        }
    }
}

#[cfg(not(unix))]
mod imp {
    use super::{CreationError, OpError};
    use std::ffi::CString;

    pub struct XDo;

    impl XDo {
        pub fn new(display: Option<&str>) -> Result<Self, CreationError> {
            if let Some(d) = display {
                let _ = CString::new(d)?;
            }
            Err(CreationError::Ffi)
        }

        pub fn send_keysequence(&self, sequence: &str, _delay: u32) -> Result<(), OpError> {
            let _ = CString::new(sequence)?;
            Err(OpError::Ffi(-1))
        }
    }
}

pub use imp::XDo;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nul_byte_in_display_returns_err() {
        let res = XDo::new(Some("bad\0display"));
        assert!(matches!(res, Err(CreationError::Nul(_))));
    }

    #[test]
    fn missing_libxdo_does_not_panic() {
        // On macOS / headless Linux without libxdo or X display, returns Err cleanly instead of aborting.
        let res = XDo::new(None);
        if let Ok(xdo) = res {
            let _ = xdo.send_keysequence("ctrl+c", 0);
        }
    }
}
