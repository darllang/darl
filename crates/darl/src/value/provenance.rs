//! Provenance: where a value came from (source, span, and the translation
//! rule that produced it) and how it got into the tree.

use std::fmt::{self, Display, Formatter};

use super::source::{Format, SourceId};
use super::span::Span;

// ========================================================================
// Data Structures
// ========================================================================

/// Where a node came from: source, span, rule, and origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Provenance {
    pub origin: Origin,
    pub rule: RuleId,
    pub source: SourceId,
    pub span: Span,
}

/// How a node got into the tree. New variants arrive with the passes that
/// create them: aliases, merges, and filled holes are still to come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Origin {
    /// Inserted from a schema default; the span points into the schema.
    Default,
    /// Converted by a schema, such as the string `"30s"` read as a Duration;
    /// the rule still names how the source wrote it.
    Elaborated,
    /// Supplied for a hole: a binding from outside the document, or the
    /// value at the location a reference names; the span is that value's.
    Filled,
    /// An object no source wrote directly, created to hold labelled blocks
    /// such as `route "/a" { ... }`; its span is the label that created it.
    LabelGroup,
    /// Stands where a reader rejected what the source wrote, such as a TOML
    /// `nan`, so the rest of the file can still be checked; the reader has
    /// reported the problem, and checks skip the value.
    Rejected,
    /// Read directly from the source text.
    Written,
}

/// A translation rule, such as `J5` or `N1`, from the format's rule table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RuleId {
    format: Format,
    number: u16,
}

// ========================================================================
// Provenance
// ========================================================================

impl Provenance {
    /// A node read directly from `span` of `source` under `rule`.
    pub fn new(source: SourceId, span: Span, rule: RuleId) -> Self {
        Self {
            origin: Origin::Written,
            rule,
            source,
            span,
        }
    }

    /// The same location and rule, reached in a different way.
    pub fn with_origin(self, origin: Origin) -> Self {
        Self { origin, ..self }
    }
}

// ========================================================================
// RuleId
// ========================================================================

impl RuleId {
    /// Rule `number` of `format`'s table.
    pub const fn new(format: Format, number: u16) -> Self {
        Self { format, number }
    }

    /// The format whose rule table defines this rule.
    pub fn format(self) -> Format {
        self.format
    }
}

impl Display for RuleId {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.format.rule_prefix(), self.number)
    }
}
