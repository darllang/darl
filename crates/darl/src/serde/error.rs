//! The error a deserialization stops at, located at the node it is about.

use std::fmt::{self, Display, Formatter};

use crate::diagnostic::{Code, Diagnostic, Label};
use crate::value::Provenance;

// ========================================================================
// Constants
// ========================================================================

/// A value the program's types cannot take, after the schema accepted it.
pub const DESERIALIZE_CODE: Code = Code::new(7001, "deserialize");

/// Every code this module reports, in order.
pub const CODES: &[Code] = &[DESERIALIZE_CODE];

// ========================================================================
// Data Structures
// ========================================================================

/// Why a value tree could not be read into a Rust type, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// What went wrong, as serde or the visitor said it.
    message: String,
    /// The node it is about; `None` until a node claims it.
    provenance: Option<Provenance>,
}

// ========================================================================
// Error
// ========================================================================

impl Error {
    /// What went wrong.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Where it went wrong, when a node was found to blame.
    pub fn provenance(&self) -> Option<Provenance> {
        self.provenance
    }

    /// The error as a diagnostic pointing at its node, for the renderer.
    pub fn to_diagnostic(&self) -> Diagnostic {
        let diagnostic = Diagnostic::error(DESERIALIZE_CODE, self.message.clone());
        match self.provenance {
            Some(provenance) => diagnostic.with_label(Label::at(provenance)),
            None => diagnostic,
        }
    }

    /// The error with `provenance` as its node, unless a node nearer to the
    /// cause claimed it first.
    pub(super) fn at(mut self, provenance: Provenance) -> Self {
        self.provenance.get_or_insert(provenance);
        self
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Error {}

impl serde::de::Error for Error {
    fn custom<T: Display>(message: T) -> Self {
        Self {
            message: message.to_string(),
            provenance: None,
        }
    }
}
