//! End to end: a JSON configuration checked against a Darl schema.

use darl_core::diagnostic::Severity;
use darl_core::sema::{CheckOutcome, check, validate_schema};
use darl_core::syntax::parse_schema;
use darl_core::value::{Format, Origin, Source, SourceMap, TypedValue, Value, ValueKind};
use darl_json::parse_json;

// ========================================================================
// Constants
// ========================================================================

const SCHEMA: &str = r#"
type Port = Int where 1 <= it <= 65535
type Method = enum { GET, POST }

server {
  host: IPv4 | String
  port: Port
  tls: Bool = false
  cert: String? where tls ==> present(it)
  timeout: Duration where it > 0s
  workers: Int where 1 <= it <= 64
  routes: {[String]: Route}
}

type Route = {
  handler: Ident
  methods: [Method] where len(it) >= 1
}

training {
  tensor_parallel: Int
  pipeline_parallel: Int
  data_parallel: Int
  world_size: Int where it == tensor_parallel * pipeline_parallel * data_parallel
  hidden_size: Int
  num_heads: Int where hidden_size % it == 0
}
"#;

const VALID: &str = r#"{
  "server": {
    "host": "0.0.0.0",
    "port": 8080,
    "timeout": "30s",
    "workers": 8,
    "routes": { "/users": { "handler": "users", "methods": ["GET", "POST"] } }
  },
  "training": {
    "tensor_parallel": 8, "pipeline_parallel": 4, "data_parallel": 2, "world_size": 64,
    "hidden_size": 4096, "num_heads": 32
  }
}"#;

// ========================================================================
// Helpers
// ========================================================================

fn run(json: &str) -> CheckOutcome {
    let mut sources = SourceMap::new();
    let schema_id = sources.add(Source::new("app.schema.darl", Format::Darl, SCHEMA));
    let schema = parse_schema(schema_id, SCHEMA).expect("schema parses");
    assert!(validate_schema(&schema).is_empty(), "schema is valid");
    let data_id = sources.add(Source::new("config.json", Format::Json, json));
    let value = parse_json(data_id, json).expect("config parses");
    check(&value, &schema)
}

fn error_codes(json: &str) -> Vec<String> {
    run(json)
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.code.to_string())
        .collect()
}

fn field<'v>(value: &'v Value, path: &[&str]) -> &'v Value {
    path.iter().fold(value, |value, key| match &value.kind {
        ValueKind::Object(object) => {
            &object
                .get(key)
                .unwrap_or_else(|| panic!("no `{key}`"))
                .value
        }
        other => panic!("expected an object at `{key}`, found {other:?}"),
    })
}

/// `VALID` with one JSON fragment replaced.
fn variant(from: &str, to: &str) -> String {
    assert!(VALID.contains(from), "`{from}` is in the valid config");
    VALID.replacen(from, to, 1)
}

// ========================================================================
// Tests
// ========================================================================

#[test]
fn test_check_accepts_valid_config_and_elaborates_it() {
    let outcome = run(VALID);
    assert!(outcome.diagnostics.is_empty(), "{:?}", outcome.diagnostics);
    let value = outcome.value.unwrap();
    let timeout = field(&value, &["server", "timeout"]);
    assert!(matches!(
        timeout.kind,
        ValueKind::Typed(TypedValue::Duration(_))
    ));
    assert_eq!(timeout.provenance.origin, Origin::Elaborated);
    assert!(matches!(
        field(&value, &["server", "host"]).kind,
        ValueKind::Typed(TypedValue::Ipv4(_))
    ));
    let tls = field(&value, &["server", "tls"]);
    assert_eq!(tls.kind, ValueKind::Bool(false));
    assert_eq!(tls.provenance.origin, Origin::Default);
}

#[test]
fn test_check_reports_each_kind_of_error() {
    let cases = [
        (r#""port": 8080"#, r#""port": 70000"#, "DRL2001"),
        (r#""port": 8080"#, r#""port": "8080""#, "DRL2002"),
        (r#""workers": 8,"#, "", "DRL2003"),
        (
            r#""workers": 8"#,
            r#""workers": 8, "timeot": "1s""#,
            "DRL2004",
        ),
        (r#"["GET", "POST"]"#, r#"["GET", "PSOT"]"#, "DRL2005"),
        (r#""host": "0.0.0.0""#, r#""host": 1"#, "DRL2006"),
        (r#""timeout": "30s""#, r#""timeout": "30x""#, "DRL2007"),
        (r#""timeout": "30s""#, r#""timeout": 30"#, "DRL2009"),
        (
            r#""methods": ["GET", "POST"]"#,
            r#""methods": []"#,
            "DRL2001",
        ),
        (
            r#""handler": "users""#,
            r#""handler": "two words""#,
            "DRL2002",
        ),
    ];
    for (from, to, expected) in cases {
        assert_eq!(error_codes(&variant(from, to)), [expected], "`{to}`");
    }
}

#[test]
fn test_check_evaluates_cross_field_constraints() {
    assert_eq!(
        error_codes(&variant(r#""world_size": 64"#, r#""world_size": 32"#)),
        ["DRL2001"]
    );
    assert_eq!(
        error_codes(&variant(r#""num_heads": 32"#, r#""num_heads": 30"#)),
        ["DRL2001"]
    );
    let cert_required = variant(r#""port": 8080"#, r#""port": 8080, "tls": true"#);
    let outcome = run(&cert_required);
    let diagnostic = &outcome.diagnostics[0];
    assert_eq!(diagnostic.code.to_string(), "DRL2001");
    assert!(
        diagnostic.message.contains("server.cert"),
        "{}",
        diagnostic.message
    );
    assert!(
        diagnostic.notes.iter().any(|n| n == "`tls` is true"),
        "{:?}",
        diagnostic.notes
    );
}

#[test]
fn test_check_runs_where_clauses_beside_unrelated_type_errors() {
    let broken = variant(r#""world_size": 64"#, r#""world_size": 32"#).replacen(
        r#""timeout": "30s""#,
        r#""timeout": 30"#,
        1,
    );
    assert_eq!(error_codes(&broken), ["DRL2009", "DRL2001"]);
}

#[test]
fn test_check_skips_where_clauses_that_read_failed_values() {
    let broken = variant(r#""tensor_parallel": 8"#, r#""tensor_parallel": "8""#);
    assert_eq!(error_codes(&broken), ["DRL2002"]);
}

#[test]
fn test_check_reports_every_error_in_one_run() {
    let broken = variant(r#""port": 8080"#, r#""port": 0, "extra": 1"#).replacen(
        r#""timeout": "30s""#,
        r#""timeout": "soon""#,
        1,
    );
    assert_eq!(error_codes(&broken), ["DRL2001", "DRL2004", "DRL2007"]);
}

// ========================================================================
// Quantities with schema units
// ========================================================================

const K8S_SCHEMA: &str = r#"
type Gpus = Quantity units { "" = 1 }

resources {
  requests { cpu: K8sCpu, memory: K8sMemory }
  limits {
    cpu: K8sCpu where it >= parent.requests.cpu
    memory: K8sMemory where it <= 64Gi
  }
  share: Percent where it <= 100%
}
"#;

fn run_k8s(json: &str) -> CheckOutcome {
    let mut sources = SourceMap::new();
    let schema_id = sources.add(Source::new("k8s.schema.darl", Format::Darl, K8S_SCHEMA));
    let schema = parse_schema(schema_id, K8S_SCHEMA).expect("schema parses");
    assert!(
        validate_schema(&schema).is_empty(),
        "schema is valid: {:?}",
        validate_schema(&schema)
    );
    let data_id = sources.add(Source::new("pod.json", Format::Json, json));
    check(&parse_json(data_id, json).unwrap(), &schema)
}

fn k8s_codes(json: &str) -> Vec<String> {
    run_k8s(json)
        .diagnostics
        .iter()
        .map(|d| d.code.to_string())
        .collect()
}

#[test]
fn test_check_reads_kubernetes_quantities_with_their_units() {
    let pod = r#"{"resources": {
        "requests": {"cpu": "500m", "memory": "512Mi"},
        "limits": {"cpu": 2, "memory": "32Gi"},
        "share": "25%"}}"#;
    assert!(k8s_codes(pod).is_empty(), "{:?}", run_k8s(pod).diagnostics);
}

#[test]
fn test_check_compares_quantities_exactly_in_base_units() {
    let over_limit = r#"{"resources": {
        "requests": {"cpu": "500m", "memory": "512Mi"},
        "limits": {"cpu": "250m", "memory": "65Gi"},
        "share": "25%"}}"#;
    assert_eq!(k8s_codes(over_limit), ["DRL2001", "DRL2001"]);
    let wrong_unit = r#"{"resources": {
        "requests": {"cpu": "500m", "memory": "512MiB"},
        "limits": {"cpu": 1, "memory": "1Gi"},
        "share": "120%"}}"#;
    assert_eq!(k8s_codes(wrong_unit), ["DRL2002", "DRL2001"]);
}

#[test]
fn test_check_compares_lists_by_contents_not_where_they_were_written() {
    let schema_text = "a: [Int]\nb: [Int] where it == a\n";
    let mut sources = SourceMap::new();
    let schema_id = sources.add(Source::new("s.darl", Format::Darl, schema_text));
    let schema = parse_schema(schema_id, schema_text).unwrap();
    for (json, holds) in [
        (r#"{"a": [1, 2], "b": [1, 2]}"#, true),
        (r#"{"a": [1], "b": [2]}"#, false),
    ] {
        let data_id = sources.add(Source::new("c.json", Format::Json, json));
        let outcome = check(&parse_json(data_id, json).unwrap(), &schema);
        assert_eq!(
            outcome.value.is_some(),
            holds,
            "{json}: {:?}",
            outcome.diagnostics
        );
    }
}
