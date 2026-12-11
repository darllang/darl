//! The IR as YAML 1.2 for an application to read, in block style: numbers
//! keep every digit, infinity is `.inf`, an annotation is a local tag such
//! as `!Ref`, strings a reader would take for another type are quoted, and
//! typed literals and holes become their canonical strings.

use darl_core::value::{Infinity, PathSegment, TypedValue, Unwritable, Value, ValueKind};
use yaml_rust2::{Yaml, YamlEmitter};

// ========================================================================
// Constants
// ========================================================================

const DOCUMENT_START: &str = "---\n";
const EMPTY_LIST: &str = "[]";
const EMPTY_OBJECT: &str = "{}";
const INDENT: &str = "  ";
const ITEM: &str = "- ";
const NEGATIVE_INFINITY: &str = "-.inf";
const NULL: &str = "null";
const POSITIVE_INFINITY: &str = ".inf";
const TAG_SIGN: char = '!';

const NESTED_TAG: &str =
    "a YAML node takes one tag, so YAML has no form for an annotation on an annotation";
const TAGGED_SCALAR: &str = "a tagged YAML scalar reads as a string, so YAML has no form for an annotation on a value that is not one";

// ========================================================================
// Data Structures
// ========================================================================

/// A value written as YAML: its tag, if annotated, and its text.
struct Node {
    body: Body,
    tag: Option<String>,
}

enum Body {
    /// A scalar, `[]`, or `{}`, written on the line of its key or item.
    Inline(String),
    /// A block mapping or sequence, one line each, indented from column 0.
    Lines(Vec<String>),
}

// ========================================================================
// Entry Points
// ========================================================================

/// `value` as YAML text, or the first value YAML has no form for.
pub fn write_yaml(value: &Value) -> Result<String, Unwritable> {
    let node = to_node(value, &mut Vec::new())?;
    let tag = node.tag.map(|tag| format!("{TAG_SIGN}{tag}"));
    let lines = match (tag, node.body) {
        (None, Body::Inline(text)) => vec![text],
        (Some(tag), Body::Inline(text)) => vec![format!("{tag} {text}")],
        (tag, Body::Lines(lines)) => tag.into_iter().chain(lines).collect(),
    };
    Ok(lines.join("\n") + "\n")
}

// ========================================================================
// Nodes
// ========================================================================

fn to_node(value: &Value, path: &mut Vec<PathSegment>) -> Result<Node, Unwritable> {
    let body = match &value.kind {
        ValueKind::Annotated(annotated) => {
            let inner = to_node(&annotated.value, path)?;
            if inner.tag.is_some() {
                return Err(refuse(path, NESTED_TAG));
            }
            if !reads_as_string_or_collection(&annotated.value.kind) {
                return Err(refuse(path, TAGGED_SCALAR));
            }
            return Ok(Node {
                tag: Some(annotated.name.clone()),
                ..inner
            });
        }
        ValueKind::Bool(b) => Body::Inline(scalar(&Yaml::Boolean(*b))),
        ValueKind::Decimal(decimal) => Body::Inline(decimal.to_string()),
        ValueKind::Hole(hole) => Body::Inline(string(&hole.to_string())),
        ValueKind::Int(int) => Body::Inline(int.to_string()),
        ValueKind::List(items) if items.is_empty() => Body::Inline(EMPTY_LIST.to_owned()),
        ValueKind::List(items) => {
            let mut lines = Vec::new();
            for (index, item) in items.iter().enumerate() {
                path.push(PathSegment::Index(index));
                item_lines(to_node(item, path)?, &mut lines);
                path.pop();
            }
            Body::Lines(lines)
        }
        ValueKind::Null => Body::Inline(NULL.to_owned()),
        ValueKind::Object(object) if object.iter().next().is_none() => {
            Body::Inline(EMPTY_OBJECT.to_owned())
        }
        ValueKind::Object(object) => {
            let mut lines = Vec::new();
            for (key, member) in object.iter() {
                path.push(PathSegment::Key(key.to_owned()));
                entry_lines(&string(key), to_node(&member.value, path)?, &mut lines);
                path.pop();
            }
            Body::Lines(lines)
        }
        ValueKind::Quantity(quantity) => Body::Inline(string(&quantity.to_string())),
        ValueKind::String(s) | ValueKind::Symbol(s) => Body::Inline(string(s)),
        ValueKind::Template(template) => Body::Inline(string(&template.to_string())),
        ValueKind::Typed(TypedValue::Infinity(infinity)) => Body::Inline(
            match infinity {
                Infinity::Negative => NEGATIVE_INFINITY,
                Infinity::Positive => POSITIVE_INFINITY,
            }
            .to_owned(),
        ),
        ValueKind::Typed(typed) => Body::Inline(string(&typed.to_string())),
    };
    Ok(Node { body, tag: None })
}

/// `key: value`, with a block value on the lines below, indented.
fn entry_lines(key: &str, node: Node, lines: &mut Vec<String>) {
    let tag = node
        .tag
        .map(|tag| format!(" {TAG_SIGN}{tag}"))
        .unwrap_or_default();
    match node.body {
        Body::Inline(text) => lines.push(format!("{key}:{tag} {text}")),
        Body::Lines(block) => {
            lines.push(format!("{key}:{tag}"));
            lines.extend(block.into_iter().map(|line| format!("{INDENT}{line}")));
        }
    }
}

/// `- item`, with an untagged block starting on the dash's line.
fn item_lines(node: Node, lines: &mut Vec<String>) {
    match (node.tag, node.body) {
        (None, Body::Inline(text)) => lines.push(format!("{ITEM}{text}")),
        (Some(tag), Body::Inline(text)) => lines.push(format!("{ITEM}{TAG_SIGN}{tag} {text}")),
        (Some(tag), Body::Lines(block)) => {
            lines.push(format!("{ITEM}{TAG_SIGN}{tag}"));
            lines.extend(block.into_iter().map(|line| format!("{INDENT}{line}")));
        }
        (None, Body::Lines(block)) => {
            for (index, line) in block.into_iter().enumerate() {
                let lead = if index == 0 { ITEM } else { INDENT };
                lines.push(format!("{lead}{line}"));
            }
        }
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// Whether a value keeps its meaning under a tag: a tagged scalar reads
/// as a string, so only strings and collections do.
fn reads_as_string_or_collection(kind: &ValueKind) -> bool {
    !matches!(
        kind,
        ValueKind::Bool(_)
            | ValueKind::Decimal(_)
            | ValueKind::Int(_)
            | ValueKind::Null
            | ValueKind::Typed(TypedValue::Infinity(_))
    )
}

/// `text` as a YAML string, quoted when a reader would take it for
/// another type or it holds a character a plain scalar cannot.
fn string(text: &str) -> String {
    scalar(&Yaml::String(text.to_owned()))
}

fn scalar(yaml: &Yaml) -> String {
    let mut text = String::new();
    YamlEmitter::new(&mut text)
        .dump(yaml)
        .expect("writing to a string cannot fail");
    text.strip_prefix(DOCUMENT_START)
        .unwrap_or(&text)
        .to_owned()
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
    use darl_core::syntax::parse;
    use darl_core::value::{Format, Source, SourceMap};
    use darl_json::parse_json;

    use crate::parse_yaml;

    use super::*;

    fn yaml(text: &str) -> Value {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("in.yaml", Format::Yaml, text));
        parse_yaml(id, text).unwrap_or_else(|e| panic!("{}:\n{text}", e.message))
    }

    fn json(text: &str) -> Value {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("in.json", Format::Json, text));
        parse_json(id, text).unwrap()
    }

    #[test]
    fn test_write_yaml_reads_back_as_the_same_data() {
        let text = r##"{ "name": "api", "big": 123456789012345678901234567890,
            "ratio": 0.1000000000000000055, "tiny": 1e-300, "none": null,
            "looks": ["no", "0755", "true", "1e3", "~", ".inf", "", " x", "a: b", "#c"],
            "lines": "one\ntwo", "empty": {}, "nothing": [],
            "nested": [{ "port": 80 }, [1, 2]] }"##;
        let value = json(text);
        let written = write_yaml(&value).unwrap();
        assert!(yaml(&written).same_data(&value), "{written}");
    }

    #[test]
    fn test_write_yaml_writes_infinity_as_yaml_infinity() {
        let value = yaml("high: .inf\nlow: -.inf\n");
        let written = write_yaml(&value).unwrap();
        assert!(written.contains("high: .inf"), "{written}");
        assert!(yaml(&written).same_data(&value), "{written}");
    }

    #[test]
    fn test_write_yaml_writes_annotations_as_local_tags() {
        let text =
            "a: !Ref b\nlist:\n  - !Ref x\n  - !Seq\n    - 1\n  - k: 1\n    m: !Map\n      p: 2\n";
        let value = yaml(text);
        let written = write_yaml(&value).unwrap();
        assert_eq!(written, text);
        let root = yaml("!Root\nk: v\n");
        assert!(yaml(&write_yaml(&root).unwrap()).same_data(&root));
    }

    #[test]
    fn test_write_yaml_refuses_tags_a_reader_would_read_differently() {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("in.darl", Format::Darl, ""));
        let number = parse(id, "a = [@Port 80]\n").unwrap().into_value();
        let refused = write_yaml(&number).expect_err("`!Port 80` reads as a string");
        assert_eq!(
            refused.path,
            [PathSegment::Key("a".into()), PathSegment::Index(0)]
        );
        assert_eq!(refused.reason, TAGGED_SCALAR);
    }
}
