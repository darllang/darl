//! The prover protocol: how `darl` asks an external prover whether a
//! residual holds, one JSON object per line each way. A request is
//! `{"protocol": 1, "residual": R}`, with `R` as [`residual_json`] writes
//! it; a request with no `protocol` key is version 1. An answer is
//! `{"verdict": "holds"}`, `{"verdict": "fails", "binding": {"GPUS": "0"}}`
//! with each hole's value as Darl text, or `{"verdict": "unknown",
//! "reason": "..."}`.

use serde_json::{Map, Value as JsonValue, json};
use thiserror::Error;

use crate::schema::Expr;
use crate::sema::{Residual, Variable, VariableKind, Verdict};
use crate::syntax::{parse_predicate, print_expr};
use crate::value::{Format, Source, SourceId, SourceMap};

// ========================================================================
// Constants
// ========================================================================

/// The protocol version this crate writes and the newest it reads.
pub const PROTOCOL_VERSION: u64 = 1;

const PROTOCOL_KEY: &str = "protocol";
const RESIDUAL_KEY: &str = "residual";
const CONDITION_KEY: &str = "condition";
const VARIABLES_KEY: &str = "variables";
const NAME_KEY: &str = "name";
const HOLE_KEY: &str = "hole";
const KIND_KEY: &str = "kind";
const CONSTRAINTS_KEY: &str = "constraints";
const VERDICT_KEY: &str = "verdict";
const BINDING_KEY: &str = "binding";
const REASON_KEY: &str = "reason";
const HOLDS: &str = "holds";
const FAILS: &str = "fails";
const UNKNOWN: &str = "unknown";
const DEFAULT_REASON: &str = "the prover does not know";
/// The source name predicates read from a request are parsed under.
const REQUEST_SOURCE: &str = "request";

// ========================================================================
// Data Structures
// ========================================================================

/// Why a request or an answer could not be read.
#[derive(Debug, Error)]
pub enum ProtocolError {
    /// A residual field is missing or has the wrong type.
    #[error("the residual has no `{0}`")]
    MissingField(&'static str),
    /// An answer with no verdict it knows, as its line.
    #[error("`{0}`, which has no verdict")]
    NoVerdict(String),
    /// A line that is not JSON, with the line and why.
    #[error("{0}")]
    NotJson(String),
    /// A predicate that does not parse, with the text and why.
    #[error("{0}")]
    NotPredicate(String),
    /// A variable kind no residual names.
    #[error("`{0}` is not a variable kind")]
    UnknownKind(String),
    /// A request in a protocol version newer than [`PROTOCOL_VERSION`].
    #[error("protocol version {0} is newer than {PROTOCOL_VERSION}")]
    UnsupportedVersion(u64),
}

// ========================================================================
// Requests
// ========================================================================

/// The request asking whether `residual` holds, as one JSON object.
pub fn request_json(residual: &Residual) -> JsonValue {
    json!({
        PROTOCOL_KEY: PROTOCOL_VERSION,
        RESIDUAL_KEY: residual_json(residual),
    })
}

/// A residual as JSON: its condition and each variable's constraints as
/// predicates `parse_predicate` reads back, and each variable's hole and
/// kind.
pub fn residual_json(residual: &Residual) -> JsonValue {
    let variables: Vec<JsonValue> = residual
        .variables
        .iter()
        .map(|variable| {
            let constraints: Vec<String> = variable.constraints.iter().map(print_expr).collect();
            json!({
                NAME_KEY: variable.name,
                HOLE_KEY: variable.hole,
                KIND_KEY: variable.kind.name(),
                CONSTRAINTS_KEY: constraints,
            })
        })
        .collect();
    json!({
        CONDITION_KEY: print_expr(&residual.condition),
        VARIABLES_KEY: variables,
    })
}

/// The residual a request line asks about.
pub fn read_request(line: &str) -> Result<Residual, ProtocolError> {
    let request = read_json(line)?;
    let version = request[PROTOCOL_KEY].as_u64().unwrap_or(PROTOCOL_VERSION);
    if version > PROTOCOL_VERSION {
        return Err(ProtocolError::UnsupportedVersion(version));
    }
    let residual = request[RESIDUAL_KEY]
        .as_object()
        .ok_or(ProtocolError::MissingField(RESIDUAL_KEY))?;
    let mut sources = SourceMap::new();
    let source = sources.add(Source::new(REQUEST_SOURCE, Format::Darl, ""));
    let condition = read_predicate(source, &residual[CONDITION_KEY], CONDITION_KEY)?;
    let variables = residual
        .get(VARIABLES_KEY)
        .and_then(JsonValue::as_array)
        .ok_or(ProtocolError::MissingField(VARIABLES_KEY))?
        .iter()
        .map(|variable| read_variable(source, variable))
        .collect::<Result<_, _>>()?;
    Ok(Residual {
        condition,
        variables,
    })
}

fn read_variable(source: SourceId, json: &JsonValue) -> Result<Variable, ProtocolError> {
    let text = |key: &'static str| {
        json[key]
            .as_str()
            .map(str::to_owned)
            .ok_or(ProtocolError::MissingField(key))
    };
    let kind = text(KIND_KEY)?;
    let constraints = json[CONSTRAINTS_KEY]
        .as_array()
        .ok_or(ProtocolError::MissingField(CONSTRAINTS_KEY))?
        .iter()
        .map(|constraint| read_predicate(source, constraint, CONSTRAINTS_KEY))
        .collect::<Result<_, _>>()?;
    Ok(Variable {
        constraints,
        hole: text(HOLE_KEY)?,
        kind: VariableKind::from_name(&kind).ok_or(ProtocolError::UnknownKind(kind))?,
        name: text(NAME_KEY)?,
    })
}

fn read_predicate(
    source: SourceId,
    json: &JsonValue,
    key: &'static str,
) -> Result<Expr, ProtocolError> {
    let text = json.as_str().ok_or(ProtocolError::MissingField(key))?;
    parse_predicate(source, text)
        .map_err(|error| ProtocolError::NotPredicate(format!("`{text}`: {error}")))
}

// ========================================================================
// Answers
// ========================================================================

/// The answer giving `verdict`, as one JSON object.
pub fn verdict_json(verdict: &Verdict) -> JsonValue {
    match verdict {
        Verdict::Fails(binding) => {
            let binding: Map<String, JsonValue> = binding
                .iter()
                .map(|(hole, value)| (hole.clone(), JsonValue::from(value.as_str())))
                .collect();
            json!({ VERDICT_KEY: FAILS, BINDING_KEY: binding })
        }
        Verdict::Holds => json!({ VERDICT_KEY: HOLDS }),
        Verdict::Unknown(reason) => json!({ VERDICT_KEY: UNKNOWN, REASON_KEY: reason }),
    }
}

/// The verdict an answer line gives.
pub fn read_verdict(line: &str) -> Result<Verdict, ProtocolError> {
    let answer = read_json(line)?;
    match answer[VERDICT_KEY].as_str() {
        Some(HOLDS) => Ok(Verdict::Holds),
        Some(FAILS) => {
            let binding = answer[BINDING_KEY]
                .as_object()
                .map(|binding| {
                    binding
                        .iter()
                        .map(|(hole, value)| {
                            let text = value
                                .as_str()
                                .map_or_else(|| value.to_string(), str::to_owned);
                            (hole.clone(), text)
                        })
                        .collect()
                })
                .unwrap_or_default();
            Ok(Verdict::Fails(binding))
        }
        Some(UNKNOWN) => {
            let reason = answer[REASON_KEY].as_str().unwrap_or(DEFAULT_REASON);
            Ok(Verdict::Unknown(reason.to_owned()))
        }
        _ => Err(ProtocolError::NoVerdict(line.to_owned())),
    }
}

fn read_json(line: &str) -> Result<JsonValue, ProtocolError> {
    serde_json::from_str(line).map_err(|error| ProtocolError::NotJson(format!("`{line}`: {error}")))
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn predicate(text: &str) -> Expr {
        let mut sources = SourceMap::new();
        let source = sources.add(Source::new(REQUEST_SOURCE, Format::Darl, ""));
        parse_predicate(source, text).expect("a predicate")
    }

    #[test]
    fn test_read_request_reads_back_what_request_json_writes() {
        let residual = Residual {
            condition: predicate("v1 * 2 <= v2"),
            variables: vec![
                Variable {
                    constraints: vec![predicate("v1 >= 1")],
                    hole: "GPUS".to_owned(),
                    kind: VariableKind::Int,
                    name: "v1".to_owned(),
                },
                Variable {
                    constraints: vec![],
                    hole: "root.timeout".to_owned(),
                    kind: VariableKind::Duration,
                    name: "v2".to_owned(),
                },
            ],
        };
        let line = request_json(&residual).to_string();
        let reread = read_request(&line).expect("a request");
        assert_eq!(residual_json(&reread), residual_json(&residual));
    }

    #[test]
    fn test_read_request_accepts_unversioned_and_refuses_newer_versions() {
        let residual = r#"{"condition":"v1 >= 1","variables":[{"name":"v1","hole":"N","kind":"Int","constraints":[]}]}"#;
        assert!(read_request(&format!(r#"{{"residual":{residual}}}"#)).is_ok());
        assert!(matches!(
            read_request(&format!(r#"{{"protocol":2,"residual":{residual}}}"#)),
            Err(ProtocolError::UnsupportedVersion(2))
        ));
        let bad_kind = residual.replace("Int", "Float");
        assert!(matches!(
            read_request(&format!(r#"{{"residual":{bad_kind}}}"#)),
            Err(ProtocolError::UnknownKind(kind)) if kind == "Float"
        ));
    }

    #[test]
    fn test_read_verdict_reads_each_answer_and_rejects_others() {
        let fails = Verdict::Fails(vec![
            ("GPUS".into(), "0".into()),
            ("S".into(), "\"a\"".into()),
        ]);
        for verdict in [Verdict::Holds, fails, Verdict::Unknown("too hard".into())] {
            let line = verdict_json(&verdict).to_string();
            assert_eq!(read_verdict(&line).expect("a verdict"), verdict);
        }
        assert_eq!(
            read_verdict(r#"{"verdict":"fails","binding":{"N":3}}"#).expect("a verdict"),
            Verdict::Fails(vec![("N".into(), "3".into())])
        );
        assert!(matches!(
            read_verdict("sat"),
            Err(ProtocolError::NotJson(_))
        ));
        assert!(matches!(
            read_verdict(r#"{"verdict":"maybe"}"#),
            Err(ProtocolError::NoVerdict(_))
        ));
    }
}
