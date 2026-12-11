//! `PATH=VALUE` assignments, such as the flags `--bind GPUS=8` and
//! `--set server.port=80`: each becomes an object holding the value under
//! its path.

use thiserror::Error;

use crate::diagnostic::Diagnostic;
use crate::value::{
    Format, Member, Path, PathSegment, Source, SourceMap, Value, ValueKind, is_bare_key,
};

use super::{ENTRY_SIGN, parse, quote_string};

// ========================================================================
// Constants
// ========================================================================

const ASSIGNMENT_SEPARATOR: char = '=';

// ========================================================================
// Data Structures
// ========================================================================

/// An assignment that cannot be applied, before its value is read.
#[derive(Debug, Error)]
pub enum AssignError {
    /// `--set a=1 --set a=2`: one path given twice.
    #[error("`{origin} {path}` is given more than once")]
    AssignedTwice { origin: String, path: String },
    /// An assignment without `=`, with a path that does not parse, or with
    /// a path through a list index.
    #[error("`{origin} {assignment}`: {reason}")]
    Invalid {
        origin: String,
        assignment: String,
        reason: String,
    },
}

// ========================================================================
// Parsing
// ========================================================================

/// One object per `PATH=VALUE` assignment, nesting the value under the
/// path, such as `{ server { port = 80 } }` for `server.port=80`. `origin`
/// names where the assignments were given, such as `--set`, in messages
/// and source names. A path given twice is an error; the inner error is a
/// value that does not parse.
pub fn parse_assignments(
    sources: &mut SourceMap,
    origin: &str,
    assignments: &[String],
) -> Result<Result<Vec<Value>, Diagnostic>, AssignError> {
    let invalid = |assignment: &str, reason: String| AssignError::Invalid {
        origin: origin.to_owned(),
        assignment: assignment.to_owned(),
        reason,
    };
    let mut seen = Vec::new();
    let mut layers = Vec::new();
    for assignment in assignments {
        let (path_text, value) = assignment
            .split_once(ASSIGNMENT_SEPARATOR)
            .ok_or_else(|| invalid(assignment, "needs the form PATH=VALUE".to_owned()))?;
        let path: Path = path_text
            .parse()
            .map_err(|_| invalid(assignment, format!("`{path_text}` is not a path")))?;
        let mut keys = Vec::new();
        for segment in path.segments() {
            let PathSegment::Key(key) = segment else {
                let reason = "a path through a list index cannot be set".to_owned();
                return Err(invalid(assignment, reason));
            };
            keys.push(key.as_str());
        }
        if seen.contains(&path) {
            return Err(AssignError::AssignedTwice {
                origin: origin.to_owned(),
                path: path_text.to_owned(),
            });
        }
        seen.push(path.clone());
        let source_name = format!("{origin} {path_text}");
        match parse_assignment(sources, &source_name, &keys, value) {
            Ok(layer) => layers.push(layer),
            Err(diagnostic) => return Ok(Err(diagnostic)),
        }
    }
    Ok(Ok(layers))
}

/// `KEY: VALUE` as Darl, for the last key of `keys`, or with the value
/// quoted when it is not a Darl value or is a bare word, so
/// `host=10.0.0.1` and `name=llama` assign strings, which an enum accepts
/// too; then nested under the other keys.
fn parse_assignment(
    sources: &mut SourceMap,
    source_name: &str,
    keys: &[&str],
    value: &str,
) -> Result<Value, Diagnostic> {
    let (last, outer) = keys.split_last().expect("a path has at least one segment");
    let key = if is_bare_key(last) {
        (*last).to_owned()
    } else {
        quote_string(last)
    };
    let mut parse_line = |line: String| {
        let id = sources.add(Source::new(source_name, Format::Darl, &*line));
        parse(id, &line)
            .map(|document| document.into_value())
            .map_err(|error| error.to_diagnostic(id))
    };
    let leaf = parse_line(format!("{key} {ENTRY_SIGN} {value}"))
        .ok()
        .filter(|value| has_one_member(value) && !is_bare_word(value))
        .map_or_else(
            || parse_line(format!("{key} {ENTRY_SIGN} {}", quote_string(value))),
            Ok,
        )?;
    Ok(outer.iter().rev().fold(leaf, |inner, key| {
        let provenance = inner.provenance;
        let object = [((*key).to_owned(), Member::new(provenance, inner))]
            .into_iter()
            .collect();
        Value::new(ValueKind::Object(object), provenance)
    }))
}

/// Whether the one value a parsed assignment sets is a symbol.
fn is_bare_word(value: &Value) -> bool {
    let ValueKind::Object(object) = &value.kind else {
        return false;
    };
    object
        .iter()
        .any(|(_, member)| matches!(member.value.kind, ValueKind::Symbol(_)))
}

/// Whether a parsed assignment sets a single key, so a value such as
/// `8, b = 1` cannot set a second one.
fn has_one_member(value: &Value) -> bool {
    matches!(&value.kind, ValueKind::Object(object) if object.iter().count() == 1)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn assign(items: &[&str]) -> Result<Result<Vec<Value>, Diagnostic>, AssignError> {
        let items: Vec<String> = items.iter().map(|item| (*item).to_owned()).collect();
        parse_assignments(&mut SourceMap::new(), "--set", &items)
    }

    #[test]
    fn test_parse_assignments_rejects_one_path_given_twice_however_written() {
        for pair in [["a=1", "a=2"], ["a=1", "\"a\"=2"], ["s.t=1", "s.\"t\"=2"]] {
            let error = assign(&pair).unwrap_err();
            assert!(
                matches!(error, AssignError::AssignedTwice { .. }),
                "{pair:?}"
            );
        }
        assert!(assign(&["a=1", "b=2"]).unwrap().is_ok());
    }
}
