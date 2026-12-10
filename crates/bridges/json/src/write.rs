//! The IR as plain JSON: typed literals and holes become their canonical
//! strings, numbers keep every digit, and everything else maps by structure.
//! `write_json` writes a document for an application, refusing what JSON
//! has no form for.

use std::fmt::Display;
use std::str::FromStr;

use darl_core::value::{Object, TypedValue, Unwritable, Value, ValueKind};
use serde_json::{Map, Number, Value as JsonValue};

// ========================================================================
// Constants
// ========================================================================

/// The sign before an annotation's name, as in `@Ref`.
const ANNOTATION_SIGN: char = '@';

// ========================================================================
// Entry Points
// ========================================================================

/// `value` as plain JSON; typed literals become their canonical strings,
/// and an annotated value the object `{"@Name": value}`. JSON has no
/// annotations, so a tool writing a configuration for an application
/// refuses one rather than write this form.
pub fn to_json(value: &Value) -> JsonValue {
    match &value.kind {
        ValueKind::Annotated(annotated) => {
            let key = format!("{ANNOTATION_SIGN}{}", annotated.name);
            JsonValue::Object(Map::from_iter([(key, to_json(&annotated.value))]))
        }
        ValueKind::Bool(b) => JsonValue::Bool(*b),
        ValueKind::Decimal(decimal) => exact_number(decimal),
        ValueKind::Hole(hole) => JsonValue::String(hole.to_string()),
        ValueKind::Int(int) => exact_number(int),
        ValueKind::List(items) => JsonValue::Array(items.iter().map(to_json).collect()),
        ValueKind::Null => JsonValue::Null,
        ValueKind::Object(object) => object_to_json(object),
        ValueKind::Quantity(quantity) => JsonValue::String(quantity.to_string()),
        ValueKind::String(s) | ValueKind::Symbol(s) => JsonValue::String(s.clone()),
        ValueKind::Template(template) => JsonValue::String(template.to_string()),
        ValueKind::Typed(typed) => JsonValue::String(typed.to_string()),
    }
}

/// `value` as pretty JSON text for an application to read, or the first
/// value JSON has no form for: infinity or an annotation.
pub fn write_json(value: &Value) -> Result<String, Unwritable> {
    let mut refused = None;
    value.walk(|path, value| {
        let reason = match value.kind {
            ValueKind::Typed(TypedValue::Infinity(_)) => "JSON has no infinity",
            ValueKind::Annotated(_) => "JSON has no annotations",
            _ => return,
        };
        refused.get_or_insert_with(|| Unwritable {
            path: path.to_vec(),
            reason: reason.to_owned(),
        });
    });
    if let Some(refused) = refused {
        return Err(refused);
    }
    let text = serde_json::to_string_pretty(&to_json(value)).expect("a JSON value serializes");
    Ok(text + "\n")
}

/// `object` as a plain JSON object, with members in source order.
pub fn object_to_json(object: &Object) -> JsonValue {
    let members: Map<String, JsonValue> = object
        .iter()
        .map(|(key, member)| (key.to_owned(), to_json(&member.value)))
        .collect();
    JsonValue::Object(members)
}

// ========================================================================
// Helpers
// ========================================================================

/// Uses the number's own digits, which JSON's number grammar always accepts.
fn exact_number(number: &impl Display) -> JsonValue {
    let text = number.to_string();
    let number = Number::from_str(&text).expect("canonical numbers are valid JSON numbers");
    JsonValue::Number(number)
}
