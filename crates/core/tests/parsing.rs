//! Parsing Darl text into value trees, checked through their JSON form.

use darl_core::syntax::{CURRENT_VERSION, Document, SyntaxError, SyntaxErrorKind};
use darl_core::value::limits::MAX_NESTING_DEPTH;
use darl_core::value::{Format, Origin, Source, SourceMap, Span, ValueKind};
use serde_json::json;

/// Shadows the library's `parse`, registering `src` as a fresh source.
fn parse(src: &str) -> Result<Document, SyntaxError> {
    let mut sources = SourceMap::new();
    let id = sources.add(Source::new("test.darl", Format::Darl, src));
    darl_core::syntax::parse(id, src)
}

fn parse_json(src: &str) -> serde_json::Value {
    let document = parse(src).unwrap_or_else(|e| panic!("parse failed: {e}"));
    darl_json::to_json(&document.root)
}

fn parse_error(src: &str) -> SyntaxError {
    parse(src).unwrap_err()
}

#[test]
fn test_parse_merges_items_whose_paths_share_a_prefix() {
    let src = "route.\"/users\" { handler = \"users\" }\nroute.\"/health\" { handler = \"ok\" }";
    let expected =
        json!({ "route": { "/users": { "handler": "users" }, "/health": { "handler": "ok" } } });
    assert_eq!(parse_json(src), expected);
    let src = "server.port = 80\nserver.tls.cert = \"a.pem\"\nserver.tls.key = \"a.key\"";
    let expected = json!({ "server": { "port": 80, "tls": { "cert": "a.pem", "key": "a.key" } } });
    assert_eq!(parse_json(src), expected);
    let reopened = parse_error("server.tls.cert = \"a.pem\"\nserver.tls { key = \"a.key\" }");
    assert_eq!(
        reopened.kind,
        SyntaxErrorKind::DuplicateKey("tls".to_owned())
    );
}

#[test]
fn test_parse_rejects_labels_written_with_spaces() {
    let error = parse_error("route \"/users\" { handler = \"users\" }");
    assert_eq!(error.span, Span::new(6, 14));
    for (src, gap) in [
        ("server .port: 80", Span::new(6, 8)),
        ("server. port = 80", Span::new(6, 8)),
        ("route . \"/a\" {}", Span::new(5, 8)),
    ] {
        let error = parse_error(src);
        assert_eq!(error.kind, SyntaxErrorKind::SpaceInPath, "source `{src}`");
        assert_eq!(error.span, gap, "source `{src}`");
    }
    assert!(
        parse_error("server.port 80")
            .to_string()
            .contains("`:`, `.`, or `{`")
    );
}

#[test]
fn test_parse_nests_multiple_labels_in_order() {
    let src = "resource.aws.web { size = 1 }\nresource.aws.db { size = 2 }\nresource.gcp.vm {}";
    let expected = json!({
        "resource": { "aws": { "web": { "size": 1 }, "db": { "size": 2 } }, "gcp": { "vm": {} } }
    });
    assert_eq!(parse_json(src), expected);
}

#[test]
fn test_parse_rejects_duplicate_label_at_second_occurrence() {
    let src = "route.a {}\nroute.a {}";
    let error = parse_error(src);
    assert_eq!(error.kind, SyntaxErrorKind::DuplicateKey("a".to_owned()));
    assert_eq!(error.span, Span::new(17, 18));
}

#[test]
fn test_parse_rejects_entry_and_block_sharing_a_name() {
    let entry_first = parse_error("route = 1\nroute.a {}");
    let block_first = parse_error("route.a {}\nroute = 1");
    assert_eq!(
        entry_first.kind,
        SyntaxErrorKind::DuplicateKey("route".to_owned())
    );
    assert_eq!(
        block_first.kind,
        SyntaxErrorKind::DuplicateKey("route".to_owned())
    );
}

#[test]
fn test_parse_rejects_repeated_unlabelled_block() {
    let error = parse_error("server {}\nserver {}");
    assert_eq!(
        error.kind,
        SyntaxErrorKind::DuplicateKey("server".to_owned())
    );
}

#[test]
fn test_parse_rejects_block_inside_inline_object() {
    let error = parse_error("limits = { inner { a = 1 } }");
    assert_eq!(error.kind, SyntaxErrorKind::BlockInInlineObject);
}

#[test]
fn test_parse_requires_separator_between_entries() {
    assert_eq!(parse_json("a = 1, b = 2,"), json!({ "a": 1, "b": 2 }));
    let error = parse_error("a = 1 b = 2");
    assert!(matches!(error.kind, SyntaxErrorKind::UnexpectedToken(_)));
    assert_eq!(error.span, Span::new(6, 7));
}

#[test]
fn test_parse_allows_newlines_inside_lists_and_inline_objects() {
    let src = "methods = [\n  \"GET\"\n  \"POST\",\n]\nlimits = {\n  rps = 100\n  burst = 20\n}";
    assert_eq!(
        parse_json(src),
        json!({ "methods": ["GET", "POST"], "limits": { "rps": 100, "burst": 20 } })
    );
}

#[test]
fn test_parse_rejects_list_items_without_separator() {
    let error = parse_error("xs = [1 2]");
    assert!(matches!(error.kind, SyntaxErrorKind::UnexpectedToken(_)));
}

#[test]
fn test_parse_reads_any_value_as_the_root() {
    let list = "#:schema ./users.schema.darl\n[\n  { id = 1 }\n  { id = 2 }\n]\n";
    assert_eq!(parse_json(list), json!([{ "id": 1 }, { "id": 2 }]));
    assert_eq!(parse_json("{ a = 1 }"), json!({ "a": 1 }));
    assert_eq!(parse_json("42\n"), json!(42));
    assert_eq!(parse_json("\"text\""), json!("text"));
    assert_eq!(
        parse("fast").unwrap().root.kind,
        ValueKind::Symbol("fast".to_owned())
    );
    assert_eq!(parse_json(""), json!({}));
}

#[test]
fn test_parse_allows_nothing_after_a_root_value() {
    let error = parse_error("[1]\nport = 80");
    assert_eq!(error.span, Span::new(4, 8));
    assert!(parse("\"a\" \"b\"").is_err());
    assert!(
        parse("server\nport = 80").is_err(),
        "a lone word starts items"
    );
}

#[test]
fn test_parse_rejects_unquoted_free_text() {
    let document = parse("a = fast\nb = \"fast\"\nc =\n  where\nd = 1").unwrap();
    assert_eq!(
        document.root_object().unwrap().get("c").unwrap().value.kind,
        ValueKind::Symbol("where".to_owned()),
        "a value after `:` on the next line, even the word `where`"
    );
    let kind = |key: &str| {
        document
            .root_object()
            .unwrap()
            .get(key)
            .unwrap()
            .value
            .kind
            .clone()
    };
    assert_eq!(kind("a"), ValueKind::Symbol("fast".to_owned()));
    assert_eq!(kind("b"), ValueKind::String("fast".to_owned()));
    assert!(parse("greeting = hello world").is_err());
    assert!(parse("url = https://example.com").is_err());
}

#[test]
fn test_parse_reads_schema_directive_only_at_top() {
    let document = parse("\n#:schema ./server.schema.darl\nname = \"x\"").unwrap();
    assert_eq!(
        document.schema.map(|schema| schema.path).as_deref(),
        Some("./server.schema.darl")
    );
    let error = parse_error("name = \"x\"\n#:schema ./late.darl");
    assert_eq!(error.kind, SyntaxErrorKind::MisplacedSchemaDirective);
}

#[test]
fn test_parse_rejects_operators_outside_types_as_characters() {
    for (src, c) in [
        ("path = /etc/ssl", '/'),
        ("a = 1 <= 2", '<'),
        ("x = = 1", '='),
        ("x = |", '|'),
    ] {
        assert_eq!(
            parse_error(src).kind,
            SyntaxErrorKind::UnexpectedChar(c),
            "`{src}`"
        );
    }
}

#[test]
fn test_parse_reads_typed_entries_and_type_declarations() {
    let src = "\
type Port = Int where 1 <= it <= 65535
name = \"api\"
port: Port = 8080
server {
  workers: Int = 8 where it >= 1
  mode: enum { fast, safe } = \"fast\"
}
type = \"a key named type\"
";
    let document = parse(src).unwrap();
    assert!(document.inline.types.contains_key("Port"));
    let paths: Vec<String> = document
        .inline
        .entries
        .iter()
        .map(|entry| entry.path.join("."))
        .collect();
    assert_eq!(paths, ["port", "server.workers", "server.mode"]);
    assert!(document.inline.entries[1].predicate.is_some());
    assert_eq!(parse_json(src)["server"]["workers"], json!(8));
    assert_eq!(parse_json(src)["type"], json!("a key named type"));
    let schema = document.inline.schema().unwrap();
    assert!(schema.root.fields.contains_key("port") && schema.root.rest.is_some());
    assert!(parse("name = \"api\"").unwrap().inline.schema().is_none());
}

#[test]
fn test_parse_rejects_types_where_they_cannot_go() {
    let cases = [
        ("a = [{ b: Int = 1 }]", SyntaxErrorKind::TypeInList),
        (
            "a: { b: Int } = { b: Int = 1 }",
            SyntaxErrorKind::TypeInTypedValue,
        ),
        (
            "s {\n  type T = Int\n}",
            SyntaxErrorKind::DeclarationNotAtTop("type".to_owned()),
        ),
    ];
    for (src, expected) in cases {
        assert_eq!(parse_error(src).kind, expected, "`{src}`");
    }
}

#[test]
fn test_parse_points_a_value_after_colon_to_equals() {
    let error = parse_error("port: 8080");
    let SyntaxErrorKind::UnexpectedToken(token) = error.kind else {
        panic!("expected an unexpected token, found {:?}", error.kind);
    };
    assert!(token.expected.contains("`=`"), "{}", token.expected);
    assert_eq!(error.span, Span::new(6, 10));
}

#[test]
fn test_parse_reads_the_version_header_first() {
    let document = parse("#:darl 0.1\n#:schema ./s.darl\nx = 1").unwrap();
    assert_eq!(document.version, Some(CURRENT_VERSION));
    assert!(parse("x = 1").unwrap().version.is_none());
    let cases = [
        (
            "#:darl 0.0\nx = 1",
            SyntaxErrorKind::UnsupportedVersion("0.0".to_owned(), "0.1".to_owned()),
        ),
        (
            "#:darl 0.9\nx = 1",
            SyntaxErrorKind::UnsupportedVersion("0.9".to_owned(), "0.1".to_owned()),
        ),
        (
            "#:darl 1.0\nx = 1",
            SyntaxErrorKind::UnsupportedVersion("1.0".to_owned(), "0.1".to_owned()),
        ),
        (
            "#:darl latest\nx = 1",
            SyntaxErrorKind::InvalidVersion("latest".to_owned()),
        ),
        (
            "#:schema ./s.darl\n#:darl 0.1\nx = 1",
            SyntaxErrorKind::MisplacedVersionDirective,
        ),
        (
            "x = 1\n#:darl 0.1",
            SyntaxErrorKind::MisplacedVersionDirective,
        ),
    ];
    for (src, expected) in cases {
        assert_eq!(parse_error(src).kind, expected, "`{src}`");
    }
}

#[test]
fn test_parse_warns_about_unknown_directives_before_the_first_item() {
    let document = parse("# a comment\n#:yaml-ish thing\nx = 1\n#:later 1").unwrap();
    let kinds: Vec<_> = document.warnings.iter().map(|w| w.kind.clone()).collect();
    assert_eq!(
        kinds,
        [SyntaxErrorKind::UnknownDirective("yaml".to_owned())]
    );
}

#[test]
fn test_parse_limits_nesting_depth() {
    let within = format!(
        "a = {}{}",
        "[".repeat(MAX_NESTING_DEPTH),
        "]".repeat(MAX_NESTING_DEPTH)
    );
    assert!(parse(&within).is_ok());
    let deep = format!("a = {}", "[".repeat(100_000));
    let error = parse_error(&deep);
    assert_eq!(
        error.kind,
        SyntaxErrorKind::NestingTooDeep(MAX_NESTING_DEPTH)
    );
    assert_eq!(
        error.span,
        Span::new(4 + MAX_NESTING_DEPTH, 5 + MAX_NESTING_DEPTH)
    );
}

#[test]
fn test_parse_counts_block_labels_toward_nesting_depth() {
    let labels = ".x".repeat(MAX_NESTING_DEPTH);
    let error = parse_error(&format!("route{labels} {{}}"));
    assert_eq!(
        error.kind,
        SyntaxErrorKind::NestingTooDeep(MAX_NESTING_DEPTH)
    );
}

#[test]
fn test_parse_accepts_holes_anywhere_a_value_goes() {
    let src = "port = ${PORT}\nurl = \"http://${HOST}:${root.port}\"\nhosts = [${A}, { b = ${root.hosts[0]} }]";
    let expected = json!({
        "port": "${PORT}",
        "url": "http://${HOST}:${root.port}",
        "hosts": ["${A}", { "b": "${root.hosts[0]}" }]
    });
    assert_eq!(parse_json(src), expected);
}

#[test]
fn test_parse_rejects_holes_in_keys_and_labels() {
    for src in [
        "${K}: 1",
        "\"a${K}\": 1",
        "route.${K} {}",
        "route.\"/${K}\" {}",
    ] {
        assert_eq!(
            parse_error(src).kind,
            SyntaxErrorKind::HoleInKey,
            "source `{src}`"
        );
    }
}

#[test]
fn test_parse_records_block_and_value_spans() {
    let src = "server.api {\n  port = 8080\n}";
    let document = parse(src).unwrap();
    let server = &document.root_object().unwrap().get("server").unwrap().value;
    let ValueKind::Object(labels) = &server.kind else {
        panic!("expected object")
    };
    let api = labels.get("api").unwrap();
    let key_span = api.key_provenance.span;
    assert_eq!(&src[key_span.start..key_span.end], "api");
    assert_eq!(server.provenance.origin, Origin::LabelGroup);
    assert_eq!(api.value.provenance.origin, Origin::Written);
    assert_eq!(server.provenance.rule.to_string(), "N1");
    assert_eq!(
        &src[api.value.provenance.span.start..api.value.provenance.span.end],
        "{\n  port = 8080\n}"
    );
    let ValueKind::Object(body) = &api.value.kind else {
        panic!("expected object")
    };
    let port = &body.get("port").unwrap().value;
    assert_eq!(
        &src[port.provenance.span.start..port.provenance.span.end],
        "8080"
    );
}
