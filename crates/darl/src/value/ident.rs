//! Identifier and keyword grammar shared by the Darl lexer, paths, and
//! hole names, so every place agrees on what needs quoting.

use super::tree::ValueKind;

// ========================================================================
// Identifiers
// ========================================================================

/// Whether `c` may begin an identifier.
pub fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

/// Whether `c` may continue an identifier.
pub fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// Whether `s` has identifier shape; keywords included.
pub fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(is_ident_start) && chars.all(is_ident_char)
}

/// Whether `s` can be written as a key without quotes.
pub fn is_bare_key(s: &str) -> bool {
    is_identifier(s) && parse_keyword(s).is_none()
}

/// The value a keyword denotes, or `None` for an ordinary identifier.
pub fn parse_keyword(word: &str) -> Option<ValueKind> {
    match word {
        "false" => Some(ValueKind::Bool(false)),
        "null" => Some(ValueKind::Null),
        "true" => Some(ValueKind::Bool(true)),
        _ => None,
    }
}
