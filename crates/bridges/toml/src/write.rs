//! The IR as TOML for an application to read: objects become tables, lists
//! of objects arrays of tables, and dates and times TOML's own. TOML has no
//! null, no document that is not a table, no integer beyond 64 bits, and only
//! 64-bit floats, so a value needing one of these is refused rather than
//! changed.

use std::str::FromStr;

use darl_core::value::{
    BigInt, Decimal, Object, PathSegment, TypedValue, Unwritable, Value, ValueKind,
};
use toml_edit::Value as TomlValue;
use toml_edit::{Array, ArrayOfTables, Datetime, DocumentMut, InlineTable, Item, Table};

// ========================================================================
// Constants
// ========================================================================

const NO_NULL: &str = "TOML has no null";
const NO_INFINITY: &str = "TOML has no infinity for a typed value";
const NO_ANNOTATIONS: &str = "TOML has no annotations";
const NOT_A_TABLE: &str = "a TOML document is a table";

// ========================================================================
// Entry Points
// ========================================================================

/// `value` as TOML text, or the first value TOML has no form for.
pub fn write_toml(value: &Value) -> Result<String, Unwritable> {
    let mut path = Vec::new();
    let ValueKind::Object(object) = &value.kind else {
        return Err(refuse(&path, NOT_A_TABLE));
    };
    let mut document = DocumentMut::new();
    *document.as_table_mut() = to_table(object, &mut path)?;
    Ok(document.to_string())
}

// ========================================================================
// Tables and items
// ========================================================================

fn to_table(object: &Object, path: &mut Vec<PathSegment>) -> Result<Table, Unwritable> {
    let mut table = Table::new();
    for (key, member) in object.iter() {
        path.push(PathSegment::Key(key.to_owned()));
        table.insert(key, to_item(&member.value, path)?);
        path.pop();
    }
    Ok(table)
}

/// An object as a table, a non-empty list of objects as an array of
/// tables, and anything else as a value.
fn to_item(value: &Value, path: &mut Vec<PathSegment>) -> Result<Item, Unwritable> {
    match &value.kind {
        ValueKind::Object(object) => Ok(Item::Table(to_table(object, path)?)),
        ValueKind::List(items) if !items.is_empty() && items.iter().all(is_object) => {
            let mut tables = ArrayOfTables::new();
            for (index, item) in items.iter().enumerate() {
                let ValueKind::Object(object) = &item.kind else {
                    unreachable!("every item is an object");
                };
                path.push(PathSegment::Index(index));
                tables.push(to_table(object, path)?);
                path.pop();
            }
            Ok(Item::ArrayOfTables(tables))
        }
        _ => Ok(Item::Value(to_value(value, path)?)),
    }
}

// ========================================================================
// Values
// ========================================================================

fn to_value(value: &Value, path: &mut Vec<PathSegment>) -> Result<TomlValue, Unwritable> {
    let toml = match &value.kind {
        ValueKind::Annotated(_) => return Err(refuse(path, NO_ANNOTATIONS)),
        ValueKind::Bool(b) => TomlValue::from(*b),
        ValueKind::Decimal(decimal) => exact_float(decimal, path)?,
        ValueKind::Hole(hole) => TomlValue::from(hole.to_string()),
        ValueKind::Int(int) => TomlValue::from(exact_integer(int, path)?),
        ValueKind::List(items) => {
            let mut array = Array::new();
            for (index, item) in items.iter().enumerate() {
                path.push(PathSegment::Index(index));
                array.push(to_value(item, path)?);
                path.pop();
            }
            TomlValue::Array(array)
        }
        ValueKind::Null => return Err(refuse(path, NO_NULL)),
        ValueKind::Object(object) => {
            let mut table = InlineTable::new();
            for (key, member) in object.iter() {
                path.push(PathSegment::Key(key.to_owned()));
                table.insert(key, to_value(&member.value, path)?);
                path.pop();
            }
            TomlValue::InlineTable(table)
        }
        ValueKind::Quantity(quantity) => TomlValue::from(quantity.to_string()),
        ValueKind::String(s) | ValueKind::Symbol(s) => TomlValue::from(s.as_str()),
        ValueKind::Template(template) => TomlValue::from(template.to_string()),
        ValueKind::Typed(TypedValue::Infinity(_)) => return Err(refuse(path, NO_INFINITY)),
        ValueKind::Typed(
            typed @ (TypedValue::Date(_) | TypedValue::DateTime(_) | TypedValue::Time(_)),
        ) => native_datetime(&typed.to_string()),
        ValueKind::Typed(typed) => TomlValue::from(typed.to_string()),
    };
    Ok(toml)
}

/// A date or time as TOML's own, when TOML holds it exactly, as with up to
/// nine fractional digits; otherwise its canonical string.
fn native_datetime(text: &str) -> TomlValue {
    match Datetime::from_str(text) {
        Ok(datetime) if datetime.to_string() == text => TomlValue::from(datetime),
        _ => TomlValue::from(text),
    }
}

fn exact_integer(int: &BigInt, path: &[PathSegment]) -> Result<i64, Unwritable> {
    i64::try_from(int).map_err(|_| refuse(path, &format!("TOML has no integer as large as {int}")))
}

/// `decimal` as a TOML float written with its own digits, when a reader's
/// 64-bit float gives those digits back; TOML has no wider float.
fn exact_float(decimal: &Decimal, path: &[PathSegment]) -> Result<TomlValue, Unwritable> {
    let text = decimal.to_string();
    let inexact = || {
        refuse(
            path,
            &format!("TOML floats are 64-bit, so {text} would not read back with the same digits"),
        )
    };
    match TomlValue::from_str(&text) {
        Ok(value @ TomlValue::Float(_)) if decimal.survives_f64() => Ok(value),
        _ => Err(inexact()),
    }
}

// ========================================================================
// Helpers
// ========================================================================

fn is_object(value: &Value) -> bool {
    matches!(value.kind, ValueKind::Object(_))
}

fn refuse(path: &[PathSegment], reason: &str) -> Unwritable {
    Unwritable {
        path: path.to_vec(),
        reason: reason.to_owned(),
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use darl_core::value::{Format, Source, SourceMap, path_text};
    use darl_json::parse_json;

    use crate::parse_toml;

    use super::*;

    fn toml(text: &str) -> Value {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("in.toml", Format::Toml, text));
        parse_toml(id, text).unwrap()
    }

    fn json(text: &str) -> Value {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("in.json", Format::Json, text));
        parse_json(id, text).unwrap()
    }

    fn refusal(value: &Value) -> (String, String) {
        let refused = write_toml(value).expect_err("TOML cannot write this");
        (path_text(&refused.path).unwrap_or_default(), refused.reason)
    }

    #[test]
    fn test_write_toml_reads_back_as_the_same_data() {
        let text = "title = \"api\"\nratio = 0.5\nbig = 1e300\nwhen = 1979-05-27T07:32:00.5Z\n\
                    day = 2024-01-01\nat = 07:32:00\nports = [80, 443]\n\
                    inline = { a = 1 }\n[server]\nhost = \"h\"\n\
                    [[route]]\npath = \"/a\"\n[[route]]\npath = \"/b\"\n";
        let value = toml(text);
        let written = write_toml(&value).unwrap();
        assert!(toml(&written).same_data(&value), "{written}");
        assert!(written.contains("[[route]]"), "{written}");
        assert!(
            written.contains("when = 1979-05-27T07:32:00.5Z"),
            "{written}"
        );
    }

    #[test]
    fn test_write_toml_refuses_what_toml_has_no_form_for() {
        let null = json(r#"{ "a": { "b": [1, null] } }"#);
        assert_eq!(refusal(&null), ("a.b[1]".into(), NO_NULL.into()));
        let list = json("[1]");
        assert_eq!(refusal(&list), (String::new(), NOT_A_TABLE.into()));
        let big = json(r#"{ "n": 9223372036854775808 }"#);
        assert_eq!(refusal(&big).0, "n");
        assert!(write_toml(&json(r#"{ "n": 9223372036854775807 }"#)).is_ok());
    }

    #[test]
    fn test_write_toml_refuses_decimals_a_float_rounds() {
        assert!(write_toml(&json(r#"{ "x": 0.1 }"#)).is_ok());
        let precise = json(r#"{ "x": 0.1000000000000000055 }"#);
        assert_eq!(refusal(&precise).0, "x");
        let huge = json(r#"{ "x": 1e400 }"#);
        assert_eq!(refusal(&huge).0, "x");
    }
}
