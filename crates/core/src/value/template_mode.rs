//! Template mode for formats without holes of their own: in their strings,
//! `${NAME}` and `${root.path}` are holes and `$$` is a literal `$`. This reads
//! back what `Template`'s `Display` writes. Keys are never read this way,
//! since paths need fixed keys.

use std::mem;

use thiserror::Error;

use super::hole::{Hole, InvalidHole, Template, TemplatePart};
use super::map::{MapValue, map_children};
use super::provenance::{Provenance, RuleId};
use super::tree::{Value, ValueKind};

// ========================================================================
// Constants
// ========================================================================

const DOLLAR: char = '$';
const OPEN: char = '{';
const CLOSE: char = '}';

// ========================================================================
// Data Structures
// ========================================================================

/// A string that is not valid template text, and where it is.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{kind}")]
pub struct TemplateError {
    pub kind: TemplateErrorKind,
    pub provenance: Provenance,
}

/// Why a string is not valid template text.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TemplateErrorKind {
    #[error(transparent)]
    InvalidHole(#[from] InvalidHole),
    #[error("`${{` without a closing `}}`")]
    Unterminated,
}

// ========================================================================
// Entry Point
// ========================================================================

/// `value` with every string read as template text. A string holding a
/// hole becomes a `Hole` or `Template` under `rule`; one with `$$` becomes
/// the string it spells; the rest stay as they are.
pub fn read_templates(value: &Value, rule: RuleId) -> Result<Value, TemplateError> {
    TemplateReader { rule }.map_value(value)
}

/// Reads strings as template text, the rest of the tree as it is.
struct TemplateReader {
    rule: RuleId,
}

impl MapValue for TemplateReader {
    type Error = TemplateError;

    fn map_value(&mut self, value: &Value) -> Result<Value, TemplateError> {
        let ValueKind::String(text) = &value.kind else {
            return map_children(self, value);
        };
        if !text.contains(DOLLAR) {
            return Ok(value.clone());
        }
        let kind = read_template_text(text).map_err(|kind| TemplateError {
            kind,
            provenance: value.provenance,
        })?;
        let provenance = if matches!(kind, ValueKind::String(_)) {
            value.provenance
        } else {
            Provenance {
                rule: self.rule,
                ..value.provenance
            }
        };
        Ok(Value::new(kind, provenance))
    }
}

/// `text` read as template text: a `Hole` when it is exactly one hole, a
/// `Template` when it holds holes among text, and a `String` otherwise.
pub fn read_template_text(text: &str) -> Result<ValueKind, TemplateErrorKind> {
    let mut parts = Vec::new();
    let mut literal = String::new();
    let mut rest = text;
    while let Some(index) = rest.find(DOLLAR) {
        literal.push_str(&rest[..index]);
        let after = &rest[index + DOLLAR.len_utf8()..];
        if let Some(after) = after.strip_prefix(DOLLAR) {
            literal.push(DOLLAR);
            rest = after;
        } else if let Some(inner) = after.strip_prefix(OPEN) {
            let end = inner.find(CLOSE).ok_or(TemplateErrorKind::Unterminated)?;
            let hole: Hole = inner[..end].parse()?;
            parts.push(TemplatePart::Text(mem::take(&mut literal)));
            parts.push(TemplatePart::Hole(hole));
            rest = &inner[end + CLOSE.len_utf8()..];
        } else {
            literal.push(DOLLAR);
            rest = after;
        }
    }
    literal.push_str(rest);
    if parts.is_empty() {
        return Ok(ValueKind::String(literal));
    }
    parts.push(TemplatePart::Text(literal));
    let template = Template::new(parts).expect("at least one hole was read");
    match template.parts() {
        [TemplatePart::Hole(hole)] => Ok(ValueKind::Hole(hole.clone())),
        _ => Ok(ValueKind::Template(template)),
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<ValueKind, TemplateErrorKind> {
        read_template_text(text)
    }

    #[test]
    fn test_read_template_text_reads_holes_and_unescapes_dollars() {
        assert!(matches!(
            read("${HOST}"),
            Ok(ValueKind::Hole(Hole::External(_)))
        ));
        assert!(matches!(
            read("${root.server.port}"),
            Ok(ValueKind::Hole(Hole::Reference(_)))
        ));
        let Ok(ValueKind::Template(template)) = read("http://${HOST}:${root.port}/v1") else {
            panic!("text around holes makes a template");
        };
        assert_eq!(template.parts().len(), 5);
        assert_eq!(
            read("cost $5, $$, $"),
            Ok(ValueKind::String("cost $5, $, $".to_owned()))
        );
        assert_eq!(read("a$${X}"), Ok(ValueKind::String("a${X}".to_owned())));
    }

    #[test]
    fn test_read_template_text_inverts_template_display() {
        for text in ["${A}-$$-${B}", "a$$-${X}", "$$-${Y}$$", "${A}${B}"] {
            let Ok(ValueKind::Template(template)) = read(text) else {
                panic!("`{text}` holds holes");
            };
            assert_eq!(
                read(&template.to_string()),
                Ok(ValueKind::Template(template)),
                "`{text}`"
            );
        }
    }

    #[test]
    fn test_read_template_text_rejects_malformed_holes() {
        assert_eq!(read("${HOST"), Err(TemplateErrorKind::Unterminated));
        assert!(matches!(
            read("${a b}"),
            Err(TemplateErrorKind::InvalidHole(_))
        ));
    }
}
