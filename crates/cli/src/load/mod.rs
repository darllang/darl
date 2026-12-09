//! Loads configurations from files into Darl values: picks each file's
//! reader by its extension, reads YAML streams, and layers files,
//! environment variables, and assignments into one configuration. Every
//! file is registered in a source map, so diagnostics quote the files as
//! written.
//!
//! # Architecture
//!
//! - `error`: files that cannot be read, as opposed to problems in them
//! - `files`: configuration and Darl files into values, with their warnings
//! - `env`: environment variables a schema claims, as values
//! - `layers`: layering a configuration and binding its holes

// Reading
mod error;
mod files;

// Layering
mod env;
mod layers;

// Re-exports for the commands
pub(crate) use env::CODES as ENV_CODES;
pub(crate) use files::{
    Config, ReadOptions, load_config, load_document, load_documents, load_files, load_schema_file,
    read_files,
};
pub(crate) use layers::{Assignments, load_bindings, merge_with_overrides};
