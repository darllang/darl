//! The JSON rule table in `docs/spec.md`, checked against this crate.

use darl_core::syntax::conformance::Suite;
use darl_core::value::Format;
use darl_json::to_json;

// ========================================================================
// Constants
// ========================================================================

const SUITE: Suite = Suite {
    code_base: 1100,
    directory: concat!(env!("CARGO_MANIFEST_DIR"), "/tests/cases"),
    extension: "json",
    format: Format::Json,
    parse: darl_json::parse_json,
    rules: &darl_json::RULES,
    syntax_code: darl_json::SYNTAX_CODE,
    table: concat!(env!("CARGO_MANIFEST_DIR"), "/docs/spec.md"),
    overrides: &[(darl_json::J10_TEMPLATE, darl_json::parse_json_template)],
    to_json,
};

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
