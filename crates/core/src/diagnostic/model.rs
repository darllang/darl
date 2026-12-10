//! The diagnostic data model: what went wrong, how badly, and where.

use std::cmp::Ordering;
use std::fmt::{self, Display, Formatter};
use std::hash::{Hash, Hasher};

use crate::value::{Provenance, SourceId, Span};

// ========================================================================
// Data Structures
// ========================================================================

/// One finding. The first label is the primary location; later labels are
/// related locations, such as the value a conflicting one overrode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: Code,
    pub labels: Vec<Label>,
    pub message: String,
    pub notes: Vec<String>,
    pub severity: Severity,
    /// What the text at the first label was probably meant to be, such as
    /// the field a misspelled key names; an editor can offer it as a fix.
    /// Boxed, so a diagnostic stays small enough to return as an error.
    pub suggestion: Option<Box<str>>,
}

/// A stable code such as `DRL2004`, with a short name such as
/// `unknown-key`; codes are never reused. Codes compare by number.
#[derive(Debug, Clone, Copy)]
pub struct Code {
    name: &'static str,
    number: u16,
}

/// How a diagnostic affects the outcome: only errors fail a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Info,
    Warning,
}

/// A span in one source, optionally with text shown next to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub message: Option<String>,
    pub source: SourceId,
    pub span: Span,
}

// ========================================================================
// Code
// ========================================================================

impl Code {
    /// The code `DRL` followed by `number` as four digits, named `name`.
    pub const fn new(number: u16, name: &'static str) -> Self {
        Self { name, number }
    }

    /// The short name, such as `unknown-key`.
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// The number after `DRL`.
    pub const fn number(self) -> u16 {
        self.number
    }
}

/// `DRL2004`; the name is shown beside it where there is room.
impl Display for Code {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "DRL{:04}", self.number)
    }
}

impl PartialEq for Code {
    fn eq(&self, other: &Self) -> bool {
        self.number == other.number
    }
}

impl Eq for Code {}

impl Hash for Code {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.number.hash(state);
    }
}

impl PartialOrd for Code {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Code {
    fn cmp(&self, other: &Self) -> Ordering {
        self.number.cmp(&other.number)
    }
}

// ========================================================================
// Diagnostic
// ========================================================================

impl Diagnostic {
    /// A diagnostic with no locations or notes yet.
    pub fn new(severity: Severity, code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            labels: Vec::new(),
            message: message.into(),
            notes: Vec::new(),
            severity,
            suggestion: None,
        }
    }

    /// A diagnostic that fails the check.
    pub fn error(code: Code, message: impl Into<String>) -> Self {
        Self::new(Severity::Error, code, message)
    }

    /// A diagnostic that is reported but does not fail the check.
    pub fn warning(code: Code, message: impl Into<String>) -> Self {
        Self::new(Severity::Warning, code, message)
    }

    /// Adds a location; the first one added is the primary location.
    pub fn with_label(mut self, label: Label) -> Self {
        self.labels.push(label);
        self
    }

    /// Adds a line of context printed after the locations.
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    /// Suggests `replacement` for the text at the first label, which must
    /// be the misspelled name alone, and says so in a note.
    pub fn with_suggestion(mut self, replacement: impl Into<String>) -> Self {
        let replacement = replacement.into();
        self.notes.push(format!("did you mean `{replacement}`?"));
        self.suggestion = Some(replacement.into_boxed_str());
        self
    }
}

// ========================================================================
// Label
// ========================================================================

impl Label {
    /// A location with no text of its own.
    pub fn new(source: SourceId, span: Span) -> Self {
        Self {
            message: None,
            source,
            span,
        }
    }

    /// Points at the node a provenance record describes.
    pub fn at(provenance: Provenance) -> Self {
        Self::new(provenance.source, provenance.span)
    }

    /// Text printed next to the carets under the span.
    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }
}

// ========================================================================
// Severity
// ========================================================================

impl Display for Severity {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Error => "error",
            Self::Info => "info",
            Self::Warning => "warning",
        })
    }
}
