//! Diagnostics as JSON, for tools: the shape `darl check-config --format
//! json` prints, one object per diagnostic, and bindings return.

use darl_core::diagnostic::{Diagnostic, Label};
use darl_core::value::SourceMap;
use serde_json::{Value as JsonValue, json};

// ========================================================================
// Reporting
// ========================================================================

/// `diagnostic` with its code, message, notes, and each label's file,
/// line, and column, counted from 1 in Unicode characters.
pub fn diagnostic_json(diagnostic: &Diagnostic, sources: &SourceMap) -> JsonValue {
    let labels: Vec<JsonValue> = diagnostic
        .labels
        .iter()
        .map(|label| label_json(label, sources))
        .collect();
    json!({
        "severity": diagnostic.severity.to_string(),
        "code": diagnostic.code.to_string(),
        "name": diagnostic.code.name(),
        "message": diagnostic.message,
        "labels": labels,
        "notes": diagnostic.notes,
    })
}

fn label_json(label: &Label, sources: &SourceMap) -> JsonValue {
    let source = sources.get(label.source);
    let start = source.locate(label.span.start);
    let end = source.locate(label.span.end);
    json!({
        "file": source.name(),
        "line": start.line,
        "column": start.column,
        "end_line": end.line,
        "end_column": end.column,
        "message": label.message,
    })
}
