//! The YAML rule table in `docs/spec.md`, checked against this crate.

use darl_core::diagnostic::Diagnostic;
use darl_core::syntax::conformance::Suite;
use darl_core::value::{Format, Provenance, SourceId, Span, Value, ValueKind};
use darl_json::to_json;
use darl_yaml::{Y15_DOCUMENT, read_yaml_documents};

// ========================================================================
// Constants
// ========================================================================

const SUITE: Suite = Suite {
    code_base: 1300,
    directory: concat!(env!("CARGO_MANIFEST_DIR"), "/tests/cases"),
    extension: "yaml",
    format: Format::Yaml,
    parse: darl_yaml::parse_yaml,
    rules: &darl_yaml::RULES,
    syntax_code: darl_yaml::SYNTAX_CODE,
    table: concat!(env!("CARGO_MANIFEST_DIR"), "/docs/spec.md"),
    overrides: &[
        (darl_yaml::Y14_TEMPLATE, darl_yaml::parse_yaml_template),
        (Y15_DOCUMENT, parse_stream),
    ],
    to_json,
};

// ========================================================================
// Helpers
// ========================================================================

/// The whole stream as a list of its documents, for checking rule Y15.
fn parse_stream(source: SourceId, text: &str) -> Result<Value, Diagnostic> {
    let documents = read_yaml_documents(source, text)?.into_strict()?;
    let provenance = Provenance::new(source, Span::new(0, text.len()), Y15_DOCUMENT);
    Ok(Value::new(ValueKind::List(documents), provenance))
}

// ========================================================================
// Tests
// ========================================================================

#[test]
fn test_rule_table_matches_the_implementation() {
    SUITE.assert_rule_table_matches();
}

#[test]
fn test_every_implemented_rule_has_a_case() {
    SUITE.assert_every_rule_has_a_case();
}

#[test]
fn test_cases_translate_or_fail_as_their_rule_says() {
    SUITE.assert_cases_translate_or_fail();
}
