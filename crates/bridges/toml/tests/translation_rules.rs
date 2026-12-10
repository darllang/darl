//! The TOML rule table in `docs/spec.md`, checked against this crate.

use darl_core::syntax::conformance::Suite;
use darl_core::value::Format;
use darl_json::to_json;

// ========================================================================
// Constants
// ========================================================================

const SUITE: Suite = Suite {
    code_base: 1200,
    directory: concat!(env!("CARGO_MANIFEST_DIR"), "/tests/cases"),
    extension: "toml",
    format: Format::Toml,
    parse: darl_toml::parse_toml,
    rules: &darl_toml::RULES,
    syntax_code: darl_toml::SYNTAX_CODE,
    table: concat!(env!("CARGO_MANIFEST_DIR"), "/docs/spec.md"),
    overrides: &[(darl_toml::T14_TEMPLATE, darl_toml::parse_toml_template)],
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
