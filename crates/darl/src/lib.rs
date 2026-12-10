//! The Darl language: the value model, diagnostics, schemas, surface
//! syntax, and semantic checking of configurations against schemas.
//!
//! This crate is both the library and the `darl` command. The library is
//! [`darl-core`](https://docs.rs/darl-core), re-exported whole, so its
//! modules are reached as `darl::value`, `darl::schema`, and so on.
//!
//! The command needs the dependencies of the default `cli` feature. A
//! program that uses only the library leaves them out:
//!
//! ```sh
//! cargo add darl --no-default-features
//! ```
//!
//! The `protocol` and `serde` features turn on the modules of the same
//! names in `darl-core`.

#[doc(inline)]
pub use darl_core::*;
