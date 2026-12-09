//! Why a file could not be loaded at all, as opposed to a problem in its
//! content, which is a diagnostic pointing into the file.

use std::io;
use std::path::PathBuf;

use darl::syntax::AssignError;
use thiserror::Error;

// ========================================================================
// Data Structures
// ========================================================================

/// A file that could not be read, or a request that cannot be carried out.
#[derive(Debug, Error)]
pub enum LoadError {
    /// A `PATH=VALUE` assignment that cannot be applied.
    #[error(transparent)]
    Assign(#[from] AssignError),
    /// Layering was asked for with no configuration at all.
    #[error("no configuration file given")]
    NoConfiguration,
    /// A file whose format is not the one the request needs.
    #[error("{path} is not {expected}")]
    NotFormat {
        path: PathBuf,
        expected: &'static str,
    },
    #[error("cannot read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    /// An extension no front-end claims.
    #[error(
        "cannot tell the format of {path}; use a `.json`, `.toml`, `.yaml`, `.kdl`, or `.darl` extension"
    )]
    UnknownFormat { path: PathBuf },
}

/// The result of a load; the error is about the file, not its content.
pub type Result<T, E = LoadError> = std::result::Result<T, E>;
