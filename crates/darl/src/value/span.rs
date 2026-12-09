//! Byte ranges into source text, kept on every value so diagnostics can
//! point back at the user's file.

// ========================================================================
// Data Structures
// ========================================================================

/// Half-open byte range `start..end` into the source text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub end: usize,
    pub start: usize,
}

// ========================================================================
// Span
// ========================================================================

impl Span {
    /// Builds the range `start..end`.
    pub fn new(start: usize, end: usize) -> Self {
        Self { end, start }
    }

    /// Smallest span covering both `self` and `other`.
    pub fn to(self, other: Span) -> Span {
        Span::new(self.start.min(other.start), self.end.max(other.end))
    }
}
