//! Default resource limits every front-end enforces, so hostile input fails
//! with a diagnostic instead of exhausting the stack or memory.

/// Deepest nesting of objects, lists, blocks, and labels.
pub const MAX_NESTING_DEPTH: usize = 128;

/// Most digits one number may have; bounds the cost of exact arithmetic.
pub const MAX_NUMBER_DIGITS: usize = 4096;

/// Most nodes alias expansion may produce, so a few aliases cannot build an
/// enormous tree.
pub const MAX_ALIAS_NODES: usize = 1_000_000;
