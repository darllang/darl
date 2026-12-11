//! `Darl.Native`, the NIF module Darl's Elixir package wraps: `load`
//! carries out a JSON request and returns the JSON result, on a dirty CPU
//! scheduler so a long check never blocks the BEAM's normal schedulers.

// ========================================================================
// Module
// ========================================================================

/// Carries out the JSON `request` and returns the JSON result.
#[rustler::nif(schedule = "DirtyCpu")]
fn load(request: &str) -> String {
    darl_binding::load(request)
}

/// This library's version, such as `0.1.0`.
#[rustler::nif]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

rustler::init!("Elixir.Darl.Native");
