//! A value an output format has no form for, such as `null` in TOML, with
//! where it is, so a writer can refuse a document and say why.

use super::path::PathSegment;

// ========================================================================
// Data Structures
// ========================================================================

/// The first value a format cannot write: its path, and the reason, such as
/// "TOML has no null".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unwritable {
    pub path: Vec<PathSegment>,
    pub reason: String,
}
