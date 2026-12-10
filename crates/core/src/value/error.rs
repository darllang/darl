//! The error every typed-literal parser reports.

use thiserror::Error;

// ========================================================================
// Data Structures
// ========================================================================

/// Text that does not spell a value of the named literal type.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid {kind} `{text}`")]
pub struct InvalidLiteral {
    kind: &'static str,
    text: String,
}

// ========================================================================
// InvalidLiteral
// ========================================================================

impl InvalidLiteral {
    pub(crate) fn new(kind: &'static str, text: &str) -> Self {
        Self {
            kind,
            text: text.to_owned(),
        }
    }
}
