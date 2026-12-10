//! The Darl language: the value model, diagnostics, schemas, surface
//! syntax, and semantic checking of configurations against schemas.
//!
//! # Architecture
//!
//! Each module depends only on the ones listed before it.
//!
//! - `value`: the typed value tree every front-end produces
//! - `diagnostic`: stable codes, source-located labels, and rendering
//! - `schema`: schemas, type expressions, and the `where` predicate language
//! - `syntax`: parsing and printing Darl text
//! - `sema`: loading and validating schemas, checking configurations
//!   against them, and the warnings any configuration gets
//! - `protocol`: residuals and verdicts as JSON lines for external provers,
//!   behind the `protocol` feature
//! - `serde`: checked values read into a program's Rust types, behind the
//!   `serde` feature

// Data model
pub mod diagnostic;
pub mod value;

// Language
pub mod schema;
pub mod syntax;

// Analysis
pub mod sema;

// Provers
#[cfg(feature = "protocol")]
pub mod protocol;

// Host programs
#[cfg(feature = "serde")]
pub mod serde;
