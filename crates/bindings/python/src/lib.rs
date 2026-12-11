//! `darl._native`, the module Darl's Python package wraps: `load` carries
//! out a JSON request and returns the JSON result, with the interpreter
//! free for other threads while it runs.

use pyo3::prelude::*;

// ========================================================================
// Module
// ========================================================================

/// Carries out the JSON `request` and returns the JSON result.
#[pyfunction]
fn load(py: Python<'_>, request: &str) -> String {
    py.detach(|| darl_binding::load(request))
}

/// This module's version, such as `0.1.0`.
#[pyfunction]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[pymodule]
fn _native(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_function(wrap_pyfunction!(load, module)?)?;
    module.add_function(wrap_pyfunction!(version, module)?)?;
    Ok(())
}
