//! The IR as KDL 2.0 for an application to read, in the shapes the reader
//! reads back: an object is a block of child nodes, a list of plain values
//! the arguments of one node, any other list one node per item, and an
//! annotation a type annotation such as `(Ref)`. A list of one value and
//! an empty list read back as written only where a schema says the field
//! is a list (rules K1, K5, and K7), as when `darl export` writes them.

use darl_core::value::{
    BigInt, Decimal, Infinity, Object, PathSegment, TypedValue, Unwritable, Value, ValueKind,
};
use kdl::KdlValue;

use super::is_reader_annotation;

// ========================================================================
// Constants
// ========================================================================

const INDENT: &str = "    ";
const NULL: &str = "#null";
const POSITIVE_INFINITY: &str = "#inf";
const NEGATIVE_INFINITY: &str = "#-inf";

const ANNOTATED_ROOT: &str = "a KDL document has no annotation";
const NESTED_ANNOTATION: &str =
    "a KDL value takes one annotation, so KDL has no form for an annotation on an annotation";
const NESTED_LIST: &str = "the arguments of a KDL node are plain values, so KDL has no form for an object or list inside a list inside a list";
const NOT_AN_OBJECT: &str = "a KDL document is a list of nodes, so its root is an object";
const REPEATED_ANNOTATION: &str =
    "a list written as repeated KDL nodes has no node to carry an annotation";

// ========================================================================
// Entry Points
// ========================================================================

/// `value` as KDL text, or the first value KDL has no form for.
pub fn write_kdl(value: &Value) -> Result<String, Unwritable> {
    let mut path = Vec::new();
    let object = match &value.kind {
        ValueKind::Object(object) => object,
        ValueKind::Annotated(_) => return Err(refuse(&path, ANNOTATED_ROOT)),
        _ => return Err(refuse(&path, NOT_AN_OBJECT)),
    };
    let mut lines = Vec::new();
    write_members(object, &mut path, "", &mut lines)?;
    Ok(lines.into_iter().map(|line| line + "\n").collect())
}

// ========================================================================
// Nodes
// ========================================================================

fn write_members(
    object: &Object,
    path: &mut Vec<PathSegment>,
    indent: &str,
    lines: &mut Vec<String>,
) -> Result<(), Unwritable> {
    for (key, member) in object.iter() {
        path.push(PathSegment::Key(key.to_owned()));
        write_node(&string(key), &member.value, path, indent, lines)?;
        path.pop();
    }
    Ok(())
}

/// The node or nodes `name` names for `value`: more than one only for a
/// list that is not all plain values.
fn write_node(
    name: &str,
    value: &Value,
    path: &mut Vec<PathSegment>,
    indent: &str,
    lines: &mut Vec<String>,
) -> Result<(), Unwritable> {
    if is_plain(value) {
        lines.push(format!("{indent}{name} {}", plain(value, path)?));
        return Ok(());
    }
    let (annotation, value) = match &value.kind {
        ValueKind::Annotated(annotated) => (annotation(&annotated.name, path)?, &*annotated.value),
        _ => (String::new(), value),
    };
    match &value.kind {
        ValueKind::Annotated(_) => Err(refuse(path, NESTED_ANNOTATION)),
        ValueKind::Object(object) if object.iter().next().is_none() => {
            lines.push(format!("{indent}{annotation}{name}"));
            Ok(())
        }
        ValueKind::Object(object) => {
            lines.push(format!("{indent}{annotation}{name} {{"));
            write_members(object, path, &format!("{indent}{INDENT}"), lines)?;
            lines.push(format!("{indent}}}"));
            Ok(())
        }
        ValueKind::List(items) if items.iter().all(is_plain) => {
            let mut line = format!("{indent}{annotation}{name}");
            for (index, item) in items.iter().enumerate() {
                path.push(PathSegment::Index(index));
                line.push(' ');
                line.push_str(&plain(item, path)?);
                path.pop();
            }
            lines.push(line);
            Ok(())
        }
        ValueKind::List(_) if !annotation.is_empty() => Err(refuse(path, REPEATED_ANNOTATION)),
        ValueKind::List(items) => {
            for (index, item) in items.iter().enumerate() {
                path.push(PathSegment::Index(index));
                if matches!(item.kind, ValueKind::List(_)) && !is_plain_list(item) {
                    return Err(refuse(path, NESTED_LIST));
                }
                write_node(name, item, path, indent, lines)?;
                path.pop();
            }
            Ok(())
        }
        _ => unreachable!("every other value is plain"),
    }
}

// ========================================================================
// Values
// ========================================================================

/// A value an argument holds: anything but an object or a list, with at
/// most one annotation.
fn is_plain(value: &Value) -> bool {
    match &value.kind {
        ValueKind::Annotated(annotated) => {
            is_plain(&annotated.value) && !matches!(annotated.value.kind, ValueKind::Annotated(_))
        }
        ValueKind::List(_) | ValueKind::Object(_) => false,
        _ => true,
    }
}

fn is_plain_list(value: &Value) -> bool {
    match &value.kind {
        ValueKind::List(items) => items.iter().all(is_plain),
        ValueKind::Annotated(annotated) => is_plain_list(&annotated.value),
        _ => false,
    }
}

/// A plain value as an argument, annotation first.
fn plain(value: &Value, path: &[PathSegment]) -> Result<String, Unwritable> {
    let text = match &value.kind {
        ValueKind::Annotated(annotated) => {
            let annotation = annotation(&annotated.name, path)?;
            return Ok(annotation + &plain(&annotated.value, path)?);
        }
        ValueKind::Bool(b) => KdlValue::Bool(*b).to_string(),
        ValueKind::Decimal(decimal) => decimal_text(decimal, path)?,
        ValueKind::Hole(hole) => string(&hole.to_string()),
        ValueKind::Int(int) => integer_text(int, path)?,
        ValueKind::Null => NULL.to_owned(),
        ValueKind::Quantity(quantity) => string(&quantity.to_string()),
        ValueKind::String(s) | ValueKind::Symbol(s) => string(s),
        ValueKind::Template(template) => string(&template.to_string()),
        ValueKind::Typed(TypedValue::Infinity(Infinity::Negative)) => NEGATIVE_INFINITY.to_owned(),
        ValueKind::Typed(TypedValue::Infinity(Infinity::Positive)) => POSITIVE_INFINITY.to_owned(),
        ValueKind::Typed(typed) => string(&typed.to_string()),
        ValueKind::List(_) | ValueKind::Object(_) => {
            unreachable!("lists and objects are not plain")
        }
    };
    Ok(text)
}

/// `(name)`, when a reader reads it back as this annotation rather than as
/// a type KDL reserves or a Darl type.
fn annotation(name: &str, path: &[PathSegment]) -> Result<String, Unwritable> {
    if !is_reader_annotation(name) {
        let reason = format!("a KDL reader reads `({name})` as a type, not an annotation");
        return Err(refuse(path, &reason));
    }
    Ok(format!("({})", string(name)))
}

/// An integer within the 128 bits KDL readers hold.
fn integer_text(int: &BigInt, path: &[PathSegment]) -> Result<String, Unwritable> {
    i128::try_from(int).map(|_| int.to_string()).map_err(|_| {
        refuse(
            path,
            &format!("KDL readers hold no integer as large as {int}"),
        )
    })
}

/// A decimal with its own digits, unless a reader would take it for
/// infinity, as one too large for a 64-bit float is.
fn decimal_text(decimal: &Decimal, path: &[PathSegment]) -> Result<String, Unwritable> {
    let text = decimal.to_string();
    match text.parse::<f64>() {
        Ok(float) if float.is_finite() => Ok(text),
        _ => Err(refuse(
            path,
            &format!("a KDL reader reads {text} as infinity"),
        )),
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// `text` as a KDL string or name: bare when it is an identifier, quoted
/// otherwise.
fn string(text: &str) -> String {
    KdlValue::String(text.to_owned()).to_string()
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
    use darl_core::syntax::{parse, parse_schema};
    use darl_core::value::{Format, Source, SourceMap};

    use crate::{KdlOptions, apply_schema, parse_kdl, parse_kdl_with};

    use super::*;

    fn darl(text: &str) -> Value {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("in.darl", Format::Darl, text));
        parse(id, text).unwrap().into_value()
    }

    fn kdl(text: &str) -> Value {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("in.kdl", Format::Kdl, text));
        parse_kdl(id, text).unwrap_or_else(|e| panic!("{}:\n{text}", e.message))
    }

    /// `text` read as KDL with `schema` settling its shapes.
    fn kdl_with_schema(text: &str, schema: &str) -> Value {
        let mut sources = SourceMap::new();
        let schema_id = sources.add(Source::new("s.darl", Format::Darl, schema));
        let schema = parse_schema(schema_id, schema).unwrap();
        let id = sources.add(Source::new("in.kdl", Format::Kdl, text));
        let options = KdlOptions {
            repeats_as_lists: true,
            ..KdlOptions::default()
        };
        let value =
            parse_kdl_with(id, text, options).unwrap_or_else(|e| panic!("{}:\n{text}", e.message));
        apply_schema(&value, &schema).unwrap()
    }

    fn refusal(value: &Value) -> (Vec<PathSegment>, String) {
        let refused = write_kdl(value).expect_err("KDL cannot write this");
        (refused.path, refused.reason)
    }

    #[test]
    fn test_write_kdl_reads_back_as_the_same_data() {
        let value = kdl(
            "name api\nport 8080\nratio 0.10\nbig 1e300\nnone #null\non #true\nfar #-inf\n\
             \"two words\" \"a \\\"b\\\"\"\nports 80 443\nbucket (Ref)MyBucket\n\
             server {\n    host h\n    tls {\n        cert c\n    }\n}\nempty\n",
        );
        let written = write_kdl(&value).unwrap();
        assert!(kdl(&written).same_data(&value), "{written}");
        assert!(
            written.contains("server {\n    host h\n    tls {\n"),
            "{written}"
        );
    }

    #[test]
    fn test_write_kdl_writes_lists_a_schema_reads_back() {
        let schema = "routes: [{ path: String }]\none: [{ path: String }]\n\
                      tags: [String]\nnone: [Int]\ngrid: [[Int]]\n";
        let value = darl(
            "routes = [{ path = \"/a\" }, { path = \"/b\" }]\none = [{ path = \"/c\" }]\n\
             tags = [\"web\"]\nnone = []\ngrid = [[1, 2], [3], []]\n",
        );
        let written = write_kdl(&value).unwrap();
        assert!(
            kdl_with_schema(&written, schema).same_data(&value),
            "{written}"
        );
    }

    #[test]
    fn test_write_kdl_refuses_what_kdl_reads_differently() {
        let key = |key: &str| PathSegment::Key(key.to_owned());
        assert_eq!(refusal(&darl("a = [[{ b = 1 }]]\n")).1, NESTED_LIST);
        assert_eq!(
            refusal(&darl("a = @Tag [{ b = 1 }]\n")).1,
            REPEATED_ANNOTATION
        );
        let typed = refusal(&darl("a = @date \"x\"\n"));
        assert_eq!(typed.0, [key("a")]);
        let big = refusal(&darl("a = [1, 1e400]\n"));
        assert_eq!(big.0, [key("a"), PathSegment::Index(1)]);
        let huge = "a = 1".to_owned() + &"0".repeat(40) + "\n";
        assert_eq!(refusal(&darl(&huge)).0, [key("a")]);
        assert!(write_kdl(&darl("a = 170141183460469231731687303715884105727\n")).is_ok());
    }
}
