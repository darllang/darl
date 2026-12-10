//! Arbitrary input must produce a document or an error, never a panic, and
//! every error span must lie on character boundaries inside the input.

use darl_core::syntax::{Document, SyntaxError};
use darl_core::value::{Format, Source, SourceMap};
use proptest::prelude::*;

// ========================================================================
// Constants
// ========================================================================

/// Biased toward Darl punctuation and literal characters so generated
/// inputs reach deep into the lexer and parser.
const INPUT_PATTERN: &str = r#"[a-fA-F0-9:._+/\-"\\{}\[\],# \n\tTZsmhiBu€é$@r]{0,64}"#;

// ========================================================================
// Helpers
// ========================================================================

fn parse(text: &str) -> Result<Document, SyntaxError> {
    let mut sources = SourceMap::new();
    let id = sources.add(Source::new("fuzz.darl", Format::Darl, text));
    darl_core::syntax::parse(id, text)
}

// ========================================================================
// Tests
// ========================================================================

proptest! {
    #[test]
    fn test_parse_never_panics(src in INPUT_PATTERN) {
        if let Err(error) = parse(&src) {
            prop_assert!(error.span.start <= error.span.end && error.span.end <= src.len());
            prop_assert!(src.is_char_boundary(error.span.start) && src.is_char_boundary(error.span.end));
        }
    }

    #[test]
    fn test_parse_never_panics_on_any_unicode(src in "\\PC{0,64}") {
        let _ = parse(&src);
    }
}
