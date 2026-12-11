//! Predicates over typed values: dates, times, and versions order, and a
//! string literal compares with a value of a typed kind as that kind.

use darl_core::diagnostic::Severity;
use darl_core::sema::check;
use darl_core::syntax::{parse, parse_schema};
use darl_core::value::{Format, Source, SourceMap};

// ========================================================================
// Helpers
// ========================================================================

/// The error codes checking `config` against `schema` reports.
fn errors(schema: &str, config: &str) -> Vec<String> {
    let mut sources = SourceMap::new();
    let schema_id = sources.add(Source::new("s.schema.darl", Format::Darl, schema));
    let schema = parse_schema(schema_id, schema).expect("schema parses");
    let config_id = sources.add(Source::new("c.darl", Format::Darl, config));
    let value = parse(config_id, config)
        .expect("config parses")
        .into_value();
    check(&value, &schema)
        .diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == Severity::Error)
        .map(|diagnostic| diagnostic.code.to_string())
        .collect()
}

// ========================================================================
// Tests
// ========================================================================

#[test]
fn test_dates_and_datetimes_order_in_time() {
    let schema = "day: Date where it >= \"2026-01-01\"\n";
    assert!(errors(schema, "day = \"2026-03-01\"\n").is_empty());
    assert_eq!(errors(schema, "day = \"2025-12-31\"\n"), ["DRL2001"]);
    let schema = "at: DateTime where it < \"2026-01-01T09:00:00Z\"\n";
    assert!(errors(schema, "at = \"2026-01-01T10:00:00+02:00\"\n").is_empty());
    assert_eq!(
        errors(schema, "at = \"2026-01-01T10:00:00\"\n"),
        ["DRL2008"],
        "local against UTC"
    );
}

#[test]
fn test_versions_order_by_precedence() {
    let schema = "v: SemVer where \"1.2.0\" <= it < \"2.0.0\"\n";
    assert!(
        errors(schema, "v = \"1.10.0\"\n").is_empty(),
        "numeric, not textual"
    );
    assert_eq!(
        errors(schema, "v = \"2.0.0-rc.1\"\n"),
        [] as [&str; 0],
        "a pre-release comes first"
    );
    assert_eq!(errors(schema, "v = \"2.0.0\"\n"), ["DRL2001"]);
}

#[test]
fn test_addresses_compare_only_for_equality() {
    let schema = "ip: IPv4 where it != \"10.0.0.1\"\n";
    assert!(errors(schema, "ip = \"10.0.0.2\"\n").is_empty());
    assert_eq!(errors(schema, "ip = \"10.0.0.1\"\n"), ["DRL2001"]);
    let ordered = "ip: IPv4 where it > \"10.0.0.1\"\n";
    assert_eq!(errors(ordered, "ip = \"10.0.0.2\"\n"), ["DRL2008"]);
    let unreadable = "day: Date where it > \"tomorrow\"\n";
    assert_eq!(errors(unreadable, "day = \"2026-03-01\"\n"), ["DRL2008"]);
}

#[test]
fn test_symbols_fit_enums_and_equal_their_strings() {
    let schema = "mode: enum { fast, safe } where it == \"fast\"\nname: String\n";
    assert!(errors(schema, "mode = fast\nname = \"api\"\n").is_empty());
    assert!(
        errors(schema, "mode = \"fast\"\nname = \"api\"\n").is_empty(),
        "a string from another format"
    );
    assert_eq!(errors(schema, "mode = safe\nname = \"api\"\n"), ["DRL2001"]);
    assert_eq!(errors(schema, "mode = fsat\nname = \"api\"\n"), ["DRL2005"]);
    assert_eq!(
        errors(schema, "mode = fast\nname = api\n"),
        ["DRL2002"],
        "a string type wants quotes"
    );
}

#[test]
fn test_ident_accepts_symbols_and_quoted_members_match_strings() {
    let schema = "name: Ident\nres: enum { \"1080p\", \"720p\" }\n";
    assert!(errors(schema, "name = users\nres = \"1080p\"\n").is_empty());
    assert!(errors(schema, "name = \"users\"\nres = \"720p\"\n").is_empty());
    assert_eq!(
        errors(schema, "name = \"two words\"\nres = \"480p\"\n"),
        ["DRL2002", "DRL2005"]
    );
}

#[test]
fn test_definitions_check_as_the_bodies_they_stand_for() {
    let schema = "def fits(part, whole) = part > 0 && whole % part == 0\n\
                  def under(r, cap) = r.timeout <= cap\n\
                  hidden: Int\n\
                  heads: Int where fits(it, hidden)\n\
                  server { timeout: Duration }\n\
                  limit: Duration where under(server, it)\n";
    let config = |heads: u32, limit: &str| {
        format!("hidden = 768\nheads = {heads}\nserver {{ timeout = 5s }}\nlimit = {limit}\n")
    };
    assert!(errors(schema, &config(12, "10s")).is_empty());
    assert_eq!(errors(schema, &config(7, "10s")), ["DRL2001"]);
    assert_eq!(errors(schema, &config(12, "2s")), ["DRL2001"]);
}
