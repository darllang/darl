//! Loads and checks configurations: picks each file's reader by its
//! extension, reads YAML streams, layers files, environment variables, and
//! assignments into one configuration, and checks it against its schemas.
//! Every file is registered in a source map, so diagnostics quote the
//! files as written.
//!
//! # Architecture
//!
//! - `error`: files that cannot be read, as opposed to problems in them
//! - `files`: configuration and Darl files or text into values, with their
//!   warnings
//! - `env`: environment variables a schema claims, as values
//! - `layers`: layering a configuration and binding its holes
//! - `evaluate`: a whole check, from a request naming files or text
//! - `report`: diagnostics as JSON, for tools

// Reading
mod error;
mod files;

// Layering
mod env;
mod layers;

// Checking
mod evaluate;
mod report;

pub use env::ENV_CODES;
pub use error::{LoadError, Result};
pub use evaluate::{
    CheckedConfig, Evaluation, Origins, Reading, Request, SchemaSource, SchemaText, evaluate,
    has_errors,
};
pub use files::{
    Config, ConfigSource, ConfigText, ReadOptions, load_config, load_document, load_documents,
    load_files, load_schema_file, read_files,
};
pub use layers::{Assignments, load_bindings, merge_with_overrides};
pub use report::diagnostic_json;
