//! The YAML check every configuration gets, schema or not: plain scalars
//! that this reader takes as strings under YAML 1.2, but YAML 1.1 readers,
//! such as PyYAML, read as booleans or numbers. Each is a warning a caller
//! may allow.

use darl_core::diagnostic::{Code, Diagnostic, Label};
use darl_core::value::{Value, ValueKind};

use super::{Y6_OLD_BOOL, Y7_OLD_NUMBER};

// ========================================================================
// Constants
// ========================================================================

/// A YAML scalar that YAML 1.1 readers, such as PyYAML, read differently.
pub const YAML_11_SCALAR_CODE: Code = Code::new(3001, "yaml-11-scalar");

// ========================================================================
// Entry Points
// ========================================================================

/// Warnings about the YAML 1.1 readings of one file's value; a value read
/// from another format has none.
pub fn lint_yaml(value: &Value) -> Vec<Diagnostic> {
    let mut warnings = Vec::new();
    value.walk(|_, value| warnings.extend(yaml_11_scalar(value)));
    warnings
}

// ========================================================================
// Helpers
// ========================================================================

fn yaml_11_scalar(value: &Value) -> Option<Diagnostic> {
    let provenance = value.provenance;
    let ValueKind::String(text) = &value.kind else {
        return None;
    };
    let (reading, note) = if provenance.rule == Y6_OLD_BOOL {
        (
            "a boolean",
            "quote it to keep a string, or write `true` or `false`",
        )
    } else if provenance.rule == Y7_OLD_NUMBER {
        (
            "a number",
            "quote it to keep a string, or write the number as YAML 1.2 does, such as `0o755`",
        )
    } else {
        return None;
    };
    Some(
        Diagnostic::warning(
            YAML_11_SCALAR_CODE,
            format!(
                "`{text}` is the string \"{text}\" here, but YAML 1.1 readers, such as PyYAML, read it as {reading}"
            ),
        )
        .with_label(Label::at(provenance))
        .with_note(note),
    )
}
