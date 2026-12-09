//! What a reader produced from a source it could read to the end: the
//! value, and the problems it reported but read past, so a file with one
//! rejected value still has the rest checked.

use super::model::{Diagnostic, Severity};

// ========================================================================
// Data Structures
// ========================================================================

/// A value read to the end, with the problems found on the way. Each
/// rejected part of the source stands in the value as a placeholder whose
/// origin is `Rejected`.
#[derive(Debug, Clone, PartialEq)]
pub struct Read<T> {
    pub problems: Vec<Diagnostic>,
    pub value: T,
}

// ========================================================================
// Read
// ========================================================================

impl<T> Read<T> {
    /// The value, or the first error when there is one, for a caller that
    /// stops at the first problem.
    pub fn into_strict(self) -> Result<T, Diagnostic> {
        match self
            .problems
            .into_iter()
            .find(|problem| problem.severity == Severity::Error)
        {
            Some(error) => Err(error),
            None => Ok(self.value),
        }
    }

    /// The same problems, with `f` applied to the value.
    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Read<U> {
        Read {
            problems: self.problems,
            value: f(self.value),
        }
    }
}
