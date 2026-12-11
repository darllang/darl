//! The C API for Darl, declared in `bindings/c/darl.h`: `darl_load` takes a
//! JSON request naming a configuration and its schema and returns a JSON
//! result, which `darl_free` releases. Languages that call C, such as Go
//! and Ruby, build their bindings on these three functions.

use std::ffi::{CStr, CString, c_char};
use std::panic::catch_unwind;

use darl_binding::{load, refuse};

// ========================================================================
// Constants
// ========================================================================

/// This library's version, NUL-terminated for C.
const VERSION: &CStr =
    match CStr::from_bytes_with_nul(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()) {
        Ok(version) => version,
        Err(_) => panic!("the package version holds no NUL"),
    };

const NULL_REQUEST: &str = "the request is a null pointer";
const NOT_UTF8: &str = "the request is not UTF-8";
const PANICKED: &str = "internal error: darl panicked; please report it";

// ========================================================================
// C API
// ========================================================================

/// Carries out the JSON `request` and returns the JSON result, never null.
/// The caller frees the result with `darl_free`.
///
/// # Safety
///
/// `request` is null or points to a NUL-terminated string that stays valid
/// for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn darl_load(request: *const c_char) -> *mut c_char {
    let result = if request.is_null() {
        refuse(NULL_REQUEST)
    } else {
        // SAFETY: the caller passes a NUL-terminated string valid for the
        // call, as this function's contract requires.
        let request = unsafe { CStr::from_ptr(request) };
        match request.to_str() {
            Ok(text) => catch_unwind(|| load(text)).unwrap_or_else(|_| refuse(PANICKED)),
            Err(_) => refuse(NOT_UTF8),
        }
    };
    CString::new(result)
        .expect("JSON text escapes every NUL")
        .into_raw()
}

/// Frees a result `darl_load` returned; null is ignored.
///
/// # Safety
///
/// `result` is null or a pointer `darl_load` returned, not freed before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn darl_free(result: *mut c_char) {
    if !result.is_null() {
        // SAFETY: `result` came from `CString::into_raw` in `darl_load` and
        // has not been freed, as this function's contract requires.
        drop(unsafe { CString::from_raw(result) });
    }
}

/// This library's version, such as `0.1.0`; the string is static, so it is
/// never freed.
#[unsafe(no_mangle)]
pub extern "C" fn darl_version() -> *const c_char {
    VERSION.as_ptr()
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::ptr;

    use super::*;

    /// The result of `darl_load` for `request`, freed after reading.
    fn call(request: *const c_char) -> String {
        // SAFETY: `request` is null or a live CString in every test.
        let result = unsafe { darl_load(request) };
        // SAFETY: `darl_load` returns a NUL-terminated string.
        let text = unsafe { CStr::from_ptr(result) }
            .to_str()
            .unwrap()
            .to_owned();
        // SAFETY: `result` came from `darl_load` and is freed once.
        unsafe { darl_free(result) };
        text
    }

    #[test]
    fn test_darl_load_returns_the_checked_configuration() {
        let request = CString::new(r#"{"config": {"text": "workers: Int = 4\n"}}"#).unwrap();
        assert_eq!(
            call(request.as_ptr()),
            r#"{"ok":true,"value":{"workers":4},"warnings":[]}"#
        );
    }

    #[test]
    fn test_darl_load_refuses_a_null_request() {
        assert!(call(ptr::null()).contains(NULL_REQUEST));
    }

    #[test]
    fn test_darl_version_is_the_package_version() {
        // SAFETY: `darl_version` returns a static NUL-terminated string.
        let version = unsafe { CStr::from_ptr(darl_version()) };
        assert_eq!(version.to_str().unwrap(), env!("CARGO_PKG_VERSION"));
    }
}
