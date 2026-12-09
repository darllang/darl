//! Tests of schema compatibility: changes that keep every old configuration
//! valid, breaking changes with a configuration checked against both
//! schemas, and changes the comparison cannot decide.

use darl::diagnostic::Severity;
use darl::schema::Schema;
use darl::sema::check;
use darl::syntax::parse_schema;
use darl::value::{Format, Source, SourceMap, Value};

use super::compare_schemas;

// ========================================================================
// Helpers
// ========================================================================

/// The code of each change from `old` to `new`; each breaking change's
/// example is checked to pass `old` and fail `new`.
fn changes(old: &str, new: &str) -> Vec<String> {
    let mut sources = SourceMap::new();
    let old_id = sources.add(Source::new("old.schema.darl", Format::Darl, old));
    let new_id = sources.add(Source::new("new.schema.darl", Format::Darl, new));
    let examples = sources.add(Source::new("example", Format::Darl, ""));
    let old = parse_schema(old_id, old).expect("old schema parses");
    let new = parse_schema(new_id, new).expect("new schema parses");
    let errors = |value: &Value, schema: &Schema| {
        check(value, schema)
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == Severity::Error)
    };
    compare_schemas(&old, &new, examples)
        .into_iter()
        .map(|incompatibility| {
            let code = incompatibility.diagnostic.code.to_string();
            if let Some(example) = &incompatibility.example {
                assert!(
                    !errors(example, &old),
                    "{code}: the example passes the old schema"
                );
                assert!(
                    errors(example, &new),
                    "{code}: the example fails the new schema"
                );
            }
            assert_eq!(
                incompatibility.example.is_some(),
                code == "DRL6001",
                "only breaking changes have examples: {}",
                incompatibility.diagnostic.message
            );
            code
        })
        .collect()
}

// ========================================================================
// Tests
// ========================================================================

#[test]
fn test_compare_schemas_accepts_changes_that_keep_old_configs_valid() {
    let old = "\
type Port = Int where 1024 <= it <= 49151
mode: enum { fast, safe }
port: Port
ratio: Int
timeout: Duration where it <= 5m
";
    let new = "\
type Port = Int where 1 <= it <= 65535
mode: enum { fast, safe, legacy }
port: Port
ratio: Decimal
timeout: Duration where it <= 10m
debug: Bool?
level: Int = 3
";
    assert!(changes(old, new).is_empty());
    assert!(changes("mode: enum { fast, safe }", "mode: Ident").is_empty());
    let tree = "type Tree = { name: String, children: [Tree] }\nroot: Tree\n";
    assert!(changes(tree, tree).is_empty(), "recursive types end");
}

#[test]
fn test_compare_schemas_sees_an_unchanged_every_item_predicate() {
    let schema = "routes: [{ timeout: Duration }] where all(t in it[*].timeout: t <= 30s)\n";
    assert_eq!(changes(schema, schema), Vec::<String>::new());
}

#[test]
fn test_compare_schemas_shows_breaking_changes_with_examples() {
    let cases = [
        (
            "port: Int where 1 <= it <= 65535",
            "port: Int where 1024 <= it <= 65535",
        ),
        ("mode: enum { fast, safe }", "mode: enum { fast }"),
        ("x: Int", "x: Int\ny: String"),
        ("x: Int\ny: Bool?", "x: Int"),
        ("x: Int?", "x: Int"),
        ("x: String", "x: Int"),
        ("xs: [String]", "xs: [Ident]"),
        ("m: {[String]: Int}", "m: {[String]: Bool}"),
        ("limits { rps: Int\n... }", "limits { rps: Int }"),
        ("n: Int | String", "n: Int"),
        ("name: Ident", "name: String"),
        ("mode: enum { fast }", "mode: String"),
        ("t: Duration where it >= 1s", "t: Duration where it >= 1m"),
    ];
    for (old, new) in cases {
        assert_eq!(changes(old, new), ["DRL6001"], "{old} -> {new}");
    }
}

#[test]
fn test_compare_schemas_reports_what_it_cannot_decide() {
    let old = "name: String where it =~ \"^a\"";
    let new = "name: String where it =~ \"^b\"";
    assert_eq!(changes(old, new), ["DRL6002"]);
    assert!(changes(old, old).is_empty(), "an unchanged clause holds");
}
