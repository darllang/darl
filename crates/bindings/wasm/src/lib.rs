//! Darl compiled to WebAssembly: `loadRequest` carries out a JSON request
//! and returns the JSON result, for the JavaScript package in
//! `bindings/js` to wrap. WebAssembly has no file system, so configurations
//! and schemas arrive as text.

use wasm_bindgen::prelude::wasm_bindgen;

// ========================================================================
// Module
// ========================================================================

/// Carries out the JSON `request` and returns the JSON result.
#[wasm_bindgen(js_name = loadRequest)]
pub fn load_request(request: &str) -> String {
    darl_binding::load(request)
}

/// This module's version, such as `0.1.0`.
#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}
