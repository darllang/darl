//! Loading and checking configurations: each file read by its extension,
//! files, environment variables, and assignments layered into one
//! configuration, and that configuration checked against its schemas.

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
pub use files::{Config, ConfigSource, ConfigText, ReadOptions, load_config, load_documents};
pub use report::diagnostic_json;
