//! Reads a Darl value tree into Rust types through serde, so a program
//! that checks its configuration with Darl keeps its own structs. Behind
//! the `serde` feature.
//!
//! Every error points at the node it is about: a value of the wrong kind,
//! a key the struct does not know, or the object missing a field. Read the
//! tree `crate::sema::check` returns, which has its defaults filled in and
//! its quantities given their types.
//!
//! # Architecture
//!
//! - `error`: the error, located at a node, and its diagnostic
//! - `de`: the deserializer over a borrowed value tree

// Reading
mod de;
mod error;

// Re-exports for consumers
pub use de::{ValueDeserializer, from_value};
pub use error::{CODES, DESERIALIZE_CODE, Error};
