//! Checks every configuration gets, schema or not: numbers that other
//! readers change, secrets written as plain text, and
//! layers that change a value's kind or set the value it already has.
//! Each is a warning, with a `DRL30nn` code a caller may allow; YAML's own
//! check, `DRL3001`, is in its reader's crate.

use crate::diagnostic::{Diagnostic, Label};
use crate::value::{BigInt, Format, PathSegment, Value, ValueKind, merge_layers, path_text};

use super::codes::{KIND_CHANGED, PLAIN_SECRET, ROUNDED_DECIMAL, SAME_VALUE, UNSAFE_INTEGER};

// ========================================================================
// Constants
// ========================================================================

/// 2^53: integers beyond it lose precision in a double, as in JavaScript.
const SAFE_INTEGER_BITS: u64 = 53;

/// The last word of a key that names a secret, such as `db_password`.
const SECRET_WORDS: [&str; 5] = ["password", "passwd", "secret", "token", "credentials"];
/// Words that make a final `key` a secret, such as `api_key`.
const SECRET_KEY_QUALIFIERS: [&str; 6] = [
    "access",
    "api",
    "encryption",
    "private",
    "secret",
    "signing",
];
const KEY_WORD: &str = "key";
/// Prefixes of text that points at a secret rather than holding one.
const REFERENCE_PREFIXES: [&str; 2] = ["$", "{{"];

// ========================================================================
// Data Structures
// ========================================================================

/// How a value is grouped when layers are compared: an Int and a Decimal
/// are both numbers, and a typed literal reads like a string in a format
/// without one, so `"30s"` and `30s` agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Bool,
    List,
    Number,
    Object,
    Text,
}

// ========================================================================
// Entry Points
// ========================================================================

/// Warnings about one file's value: numbers other readers change, and
/// plain secrets.
pub fn lint_value(value: &Value) -> Vec<Diagnostic> {
    let mut warnings = Vec::new();
    value.walk(|path, value| {
        warnings.extend(unsafe_integer(value));
        warnings.extend(rounded_decimal(value));
        warnings.extend(plain_secret(path, value));
    });
    warnings
}

/// Warnings about layering `layers`, lowest first: a value replaced by one
/// of another kind, or by the same value.
pub fn lint_layers(layers: &[Value]) -> Vec<Diagnostic> {
    let Some(merged) = merge_layers(layers.iter().cloned()) else {
        return Vec::new();
    };
    let mut warnings = Vec::new();
    for change in merged.overrides {
        let at = describe_path(&change.path);
        let (Some(before), Some(after)) = (shape(&change.replaced), shape(&change.winner)) else {
            continue;
        };
        let diagnostic = if before != after {
            Diagnostic::warning(
                KIND_CHANGED,
                format!(
                    "{at} is {} here, but {} in a lower layer",
                    shape_name(after),
                    shape_name(before)
                ),
            )
            .with_note("a program reading the merged value may expect either; write one kind")
        } else if change.replaced.same_data(&change.winner) {
            Diagnostic::warning(
                SAME_VALUE,
                format!("{at} sets the value a lower layer already has"),
            )
            .with_note("remove it here, or change it where it is set first")
        } else {
            continue;
        };
        warnings.push(
            diagnostic
                .with_label(Label::at(change.winner.provenance).with_message("here"))
                .with_label(Label::at(change.replaced.provenance).with_message("before")),
        );
    }
    warnings
}

// ========================================================================
// Numbers other readers change
// ========================================================================

/// An integer beyond 2^53 in JSON or YAML, whose readers often hold numbers
/// as doubles, or beyond 64 bits in Darl or KDL, whose programs most often
/// hold integers in 64 bits. TOML's own readers stop at 64 bits.
fn unsafe_integer(value: &Value) -> Option<Diagnostic> {
    let provenance = value.provenance;
    let ValueKind::Int(int) = &value.kind else {
        return None;
    };
    let message = match provenance.rule.format() {
        Format::Json | Format::Yaml if is_beyond_double(int) => format!(
            "{int} is beyond 2^53, so readers that hold numbers as doubles, such as JavaScript, change it"
        ),
        Format::Kdl | Format::Darl if i64::try_from(int).is_err() => format!(
            "{int} is beyond 64 bits, so programs that hold integers in 64 bits cannot read it"
        ),
        _ => return None,
    };
    Some(
        Diagnostic::warning(UNSAFE_INTEGER, message)
            .with_label(Label::at(provenance))
            .with_note("write it as a string when it is an identifier"),
    )
}

fn is_beyond_double(int: &BigInt) -> bool {
    int.magnitude().bits() > SAFE_INTEGER_BITS
}

/// A decimal no double holds: more digits than a double keeps, or beyond
/// its range.
fn rounded_decimal(value: &Value) -> Option<Diagnostic> {
    let ValueKind::Decimal(decimal) = &value.kind else {
        return None;
    };
    if decimal.survives_f64() || value.provenance.rule.format() == Format::Env {
        return None;
    }
    Some(
        Diagnostic::warning(
            ROUNDED_DECIMAL,
            format!("no double holds {decimal}, so readers that hold numbers as doubles change it"),
        )
        .with_label(Label::at(value.provenance))
        .with_note("write fewer digits, or a string when every digit matters"),
    )
}

// ========================================================================
// Secrets
// ========================================================================

fn plain_secret(path: &[PathSegment], value: &Value) -> Option<Diagnostic> {
    let ValueKind::String(text) = &value.kind else {
        return None;
    };
    let Some(PathSegment::Key(key)) = path.last() else {
        return None;
    };
    let is_reference = REFERENCE_PREFIXES
        .iter()
        .any(|prefix| text.starts_with(prefix));
    if text.is_empty() || is_reference || !names_a_secret(key) {
        return None;
    }
    let hole: Vec<String> = path
        .iter()
        .filter_map(|segment| match segment {
            PathSegment::Key(key) => Some(
                key.to_uppercase()
                    .replace(|c: char| !c.is_ascii_alphanumeric(), "_"),
            ),
            PathSegment::Index(_) => None,
        })
        .collect();
    let hole = hole.join("_");
    Some(
        Diagnostic::warning(
            PLAIN_SECRET,
            format!("{} holds a secret as plain text", describe_path(path)),
        )
        .with_label(Label::at(value.provenance))
        .with_note(format!(
            "leave it out of the file: write `${{{hole}}}` and bind it when checking, or read it with `@env`"
        )),
    )
}

/// Whether a key names a secret by its last word: `db_password`,
/// `authToken`, and `api-key` do; `token_url` and `password_file` do not.
fn names_a_secret(key: &str) -> bool {
    let words = words(key);
    match words.as_slice() {
        [.., last] if SECRET_WORDS.contains(&last.as_str()) => true,
        [.., qualifier, last] if last == KEY_WORD => {
            SECRET_KEY_QUALIFIERS.contains(&qualifier.as_str())
        }
        _ => false,
    }
}

/// A key's words, lowercase: split at `_`, `-`, `.`, spaces, and before an
/// uppercase letter that follows a lowercase one.
fn words(key: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut previous_lower = false;
    for c in key.chars() {
        if !c.is_alphanumeric() {
            words.push(String::new());
            previous_lower = false;
            continue;
        }
        if c.is_uppercase() && previous_lower || words.is_empty() {
            words.push(String::new());
        }
        if let Some(word) = words.last_mut() {
            word.extend(c.to_lowercase());
        }
        previous_lower = c.is_lowercase();
    }
    words.retain(|word| !word.is_empty());
    words
}

// ========================================================================
// Helpers
// ========================================================================

/// What a value is, for comparing layers; `None` for values a layer may
/// replace with anything, such as `null` or a hole.
fn shape(value: &Value) -> Option<Shape> {
    match &value.kind {
        ValueKind::Bool(_) => Some(Shape::Bool),
        ValueKind::Decimal(_) | ValueKind::Int(_) => Some(Shape::Number),
        ValueKind::List(_) => Some(Shape::List),
        ValueKind::Object(_) => Some(Shape::Object),
        ValueKind::String(_) | ValueKind::Typed(_) => Some(Shape::Text),
        ValueKind::Annotated(annotated) => shape(&annotated.value),
        _ => None,
    }
}

fn shape_name(shape: Shape) -> &'static str {
    match shape {
        Shape::Bool => "a boolean",
        Shape::List => "a list",
        Shape::Number => "a number",
        Shape::Object => "an object",
        Shape::Text => "a string",
    }
}

/// A location as the subject of a sentence, such as `` `[0].password` ``.
fn describe_path(path: &[PathSegment]) -> String {
    path_text(path).map_or_else(|| "the document".to_owned(), |text| format!("`{text}`"))
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::diagnostic::Code;
    use crate::syntax::parse;
    use crate::value::{Source, SourceMap};

    use super::*;

    fn warning_codes(text: &str) -> Vec<Code> {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("c.darl", Format::Darl, text));
        let value = parse(id, text).unwrap().into_value();
        lint_value(&value)
            .into_iter()
            .map(|warning| warning.code)
            .collect()
    }

    #[test]
    fn test_lint_value_warns_of_numbers_other_readers_change() {
        assert_eq!(warning_codes("a = 9223372036854775808\n"), [UNSAFE_INTEGER]);
        assert_eq!(warning_codes("a = -9223372036854775808\n"), []);
        assert_eq!(
            warning_codes("a = 9007199254740993\n"),
            [],
            "Darl is not read as doubles"
        );
        assert_eq!(
            warning_codes("a = 0.1000000000000000055\n"),
            [ROUNDED_DECIMAL]
        );
        assert_eq!(
            warning_codes("a = 1e400\nb = 0.10\nc = 1e300\n"),
            [ROUNDED_DECIMAL]
        );
    }

    #[test]
    fn test_names_a_secret_reads_the_last_word_of_a_key() {
        for key in [
            "password",
            "db_password",
            "authToken",
            "api-key",
            "CLIENT_SECRET",
        ] {
            assert!(names_a_secret(key), "{key}");
        }
        for key in [
            "token_url",
            "password_file",
            "key",
            "keyboard",
            "passwords_min",
            "monkey",
        ] {
            assert!(!names_a_secret(key), "{key}");
        }
    }
}
