//! Short descriptions of values for diagnostics: the value itself when it
//! is a scalar, its size when it is a list or object.

use crate::value::{Value, ValueKind};

// ========================================================================
// Descriptions
// ========================================================================

/// The value as a diagnostic quotes it, such as `"30x"`, `8080`, or `a list of 3 items`.
pub(crate) fn describe_value(value: &Value) -> String {
    match &value.kind {
        ValueKind::Annotated(annotated) => {
            format!("@{} {}", annotated.name, describe_value(&annotated.value))
        }
        ValueKind::Bool(b) => b.to_string(),
        ValueKind::Decimal(decimal) => decimal.to_string(),
        ValueKind::Hole(hole) => hole.to_string(),
        ValueKind::Int(int) => int.to_string(),
        ValueKind::List(items) => format!("a list of {} items", items.len()),
        ValueKind::Null => "null".to_owned(),
        ValueKind::Object(object) => format!("an object with {} keys", object.iter().count()),
        ValueKind::Quantity(quantity) => quantity.to_string(),
        ValueKind::String(text) => format!("{text:?}"),
        ValueKind::Symbol(name) => name.clone(),
        ValueKind::Template(template) => format!("\"{template}\""),
        ValueKind::Typed(typed) => typed.to_string(),
    }
}

/// The kind of a value, as in "expected Int, found a string".
pub(crate) fn describe_kind(kind: &ValueKind) -> String {
    let description = match kind {
        ValueKind::Annotated(annotated) => return format!("a value annotated @{}", annotated.name),
        ValueKind::Bool(_) => "a boolean",
        ValueKind::Decimal(_) => "a decimal",
        ValueKind::Hole(_) => "a hole",
        ValueKind::Int(_) => "an integer",
        ValueKind::List(_) => "a list",
        ValueKind::Null => "null",
        ValueKind::Object(_) => "an object",
        ValueKind::Quantity(_) => "a quantity",
        ValueKind::String(_) => "a string",
        ValueKind::Symbol(_) => "a symbol",
        ValueKind::Template(_) => "a string template",
        ValueKind::Typed(typed) => return format!("a {} value", typed.kind().name()),
    };
    description.to_owned()
}
