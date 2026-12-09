//! Why an edit was refused.

use thiserror::Error;

use crate::value::Path;

use super::super::error::SyntaxError;

// ========================================================================
// Data Structures
// ========================================================================

/// An edit that was not made; the document is left as it was.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum EditError {
    /// The document does not parse, so its spans cannot be trusted.
    #[error("the document does not read: {0}")]
    Document(SyntaxError),
    /// The new value is not a Darl value on its own.
    #[error("`{fragment}` is not a Darl value: {error}")]
    Fragment {
        error: SyntaxError,
        fragment: String,
    },
    /// A list index names no item, or is not the next one to add.
    #[error("`{0}` names no item of its list")]
    NoItem(Path),
    /// The path goes through a value that holds no entries or items.
    #[error("`{0}` goes through a value that is not an object or a list")]
    NotAContainer(Path),
    /// `push` was asked to add to a value that is not a list.
    #[error("`{0}` is not a list")]
    NotAList(Path),
    /// `remove` was asked for something the document does not hold.
    #[error("`{0}` is not in the document")]
    NotFound(Path),
    /// The edit would leave a document that does not read, such as a block
    /// inside an inline object.
    #[error("the edit at `{path}` would not read: {error}")]
    Result { error: SyntaxError, path: Path },
}
