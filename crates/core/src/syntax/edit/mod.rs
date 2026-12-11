//! Edits a Darl document by path, keeping every comment and the layout of
//! everything the edit does not touch, so a program can change a file
//! people write by hand.
//!
//! Each edit parses the document, finds the text a path names from the
//! spans the parser records, and splices a new value in as Darl text: the
//! value as the program would write it, such as `true`, `"C-S-s"`, or
//! `{ command = save, keys = "C-S-s" }`. The result is parsed again, so an
//! edit never leaves a document that does not read.
//!
//! # Architecture
//!
//! - `error`: why an edit was refused
//! - `locate`: the text a path names, from the parsed spans
//! - `splice`: line-aware insertion and removal in text
//! - `ops`: the edits themselves

// Finding
mod error;
mod locate;

// Changing
mod ops;
mod splice;

// Re-exports for consumers
pub use error::EditError;
pub use ops::{push, remove, set};
