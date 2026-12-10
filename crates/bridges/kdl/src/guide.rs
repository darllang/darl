//! Schema-guided shapes, rules K1, K2, K5, and K7: a node's written shape
//! does not always say what it means, so the schema's types settle it. A
//! single argument or block at a list field is a one-element list, a bare node at a
//! list field is an empty list and at a `Bool` field is `true`, and
//! repeated nodes are a list only where the field is one.

use darl_core::diagnostic::{Diagnostic, Label};
use darl_core::schema::{BuiltinType, RecordType, Schema, TypeExpr, TypeKind, prelude_type};
use darl_core::value::{Format, Member, Object, Path, PathSegment, Value, ValueKind};

use super::{K5_EMPTY, K7_REPEATED, REPEATED_CODE};

// ========================================================================
// Entry Point
// ========================================================================

/// `value` with each KDL shape settled by `schema`'s types; values from
/// other formats pass through unchanged. A repeated node at a field that is
/// not a list is an error.
pub fn apply_schema(value: &Value, schema: &Schema) -> Result<Value, Diagnostic> {
    let guide = Guide { schema };
    guide.settle_record(value, &schema.root, &mut Vec::new())
}

// ========================================================================
// Data Structures
// ========================================================================

struct Guide<'a> {
    schema: &'a Schema,
}

// ========================================================================
// Guide
// ========================================================================

impl Guide<'_> {
    fn settle(
        &self,
        value: &Value,
        ty: &TypeExpr,
        path: &mut Vec<PathSegment>,
    ) -> Result<Value, Diagnostic> {
        let rule = value.provenance.rule;
        match &ty.kind {
            TypeKind::Named(name) => match self.resolve(name) {
                Some(resolved) => self.settle(value, resolved, path),
                None => Ok(value.clone()),
            },
            TypeKind::Optional(inner) => self.settle(value, inner, path),
            TypeKind::Refined(refined) => self.settle(value, &refined.base, path),
            TypeKind::Annotated(expected) => match &value.kind {
                ValueKind::Annotated(annotated) if annotated.name == expected.name => {
                    let inner = self.settle(&annotated.value, &expected.ty, path)?;
                    let annotated = annotated.map(|_| inner);
                    Ok(Value::new(
                        ValueKind::Annotated(annotated),
                        value.provenance,
                    ))
                }
                _ => Ok(value.clone()),
            },
            TypeKind::List(element) => {
                let items = if let ValueKind::List(items) = &value.kind {
                    items.clone()
                } else if rule == K5_EMPTY {
                    Vec::new()
                } else if rule.format() == Format::Kdl {
                    vec![value.clone()]
                } else {
                    return Ok(value.clone());
                };
                let items = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        path.push(PathSegment::Index(index));
                        let settled = self.settle(item, element, path);
                        path.pop();
                        settled
                    })
                    .collect::<Result<_, _>>()?;
                Ok(Value::new(ValueKind::List(items), value.provenance))
            }
            TypeKind::Builtin(BuiltinType::Bool) if rule == K5_EMPTY => {
                Ok(Value::new(ValueKind::Bool(true), value.provenance))
            }
            TypeKind::Record(record) => self.settle_record(value, record, path),
            TypeKind::Map(map) => self.settle_members(value, path, |_| Some(&map.value)),
            TypeKind::Builtin(_)
            | TypeKind::Enum(_)
            | TypeKind::Measure(_)
            | TypeKind::Union(_) => self.reject_repeat(value, path),
        }
    }

    fn settle_record(
        &self,
        value: &Value,
        record: &RecordType,
        path: &mut Vec<PathSegment>,
    ) -> Result<Value, Diagnostic> {
        self.settle_members(value, path, |key| {
            record
                .fields
                .get(key)
                .map(|field| &field.ty)
                .or(record.rest.as_deref())
        })
    }

    /// Settles each member by the type `type_of` gives its key; members no
    /// type covers are left for the checker to report.
    fn settle_members<'t>(
        &self,
        value: &Value,
        path: &mut Vec<PathSegment>,
        type_of: impl Fn(&str) -> Option<&'t TypeExpr>,
    ) -> Result<Value, Diagnostic> {
        let ValueKind::Object(object) = &value.kind else {
            return self.reject_repeat(value, path);
        };
        let members = object
            .iter()
            .map(|(key, member)| {
                path.push(PathSegment::Key(key.to_owned()));
                let settled = match type_of(key) {
                    Some(ty) => self.settle(&member.value, ty, path),
                    None => Ok(member.value.clone()),
                };
                path.pop();
                Ok((key.to_owned(), Member::new(member.key_provenance, settled?)))
            })
            .collect::<Result<Object, Diagnostic>>()?;
        Ok(Value::new(ValueKind::Object(members), value.provenance))
    }

    /// Repeated nodes where the schema wants a single value.
    fn reject_repeat(&self, value: &Value, path: &[PathSegment]) -> Result<Value, Diagnostic> {
        if value.provenance.rule != K7_REPEATED {
            return Ok(value.clone());
        }
        let ValueKind::List(items) = &value.kind else {
            return Ok(value.clone());
        };
        let name = Path::from_segments(path.to_vec())
            .map_or_else(|| "the node".to_owned(), |path| format!("`{path}`"));
        let message = format!(
            "{name} is written {} times, but its type is not a list",
            items.len()
        );
        let mut diagnostic = Diagnostic::error(REPEATED_CODE, message);
        for (item, label) in items.iter().zip(["first written here", "repeated here"]) {
            diagnostic = diagnostic.with_label(Label::at(item.provenance).with_message(label));
        }
        Err(diagnostic)
    }

    fn resolve(&self, name: &str) -> Option<&TypeExpr> {
        self.schema
            .types
            .get(name)
            .or_else(|| prelude_type(name))
            .map(|decl| &decl.ty)
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use darl_core::syntax::parse_schema;
    use darl_core::value::{Format, Source, SourceMap};

    use super::super::{KdlOptions, parse_kdl_with};
    use super::*;

    const SCHEMA: &str = r#"
tags: [String]
ports: [Int]
debug: Bool = false
verbose: Bool = false
server: [{ host: String }]
name: String
"#;

    fn settle(kdl: &str) -> Result<Value, Diagnostic> {
        let mut sources = SourceMap::new();
        let schema_id = sources.add(Source::new("s", Format::Darl, SCHEMA));
        let schema = parse_schema(schema_id, SCHEMA).unwrap();
        let id = sources.add(Source::new("c.kdl", Format::Kdl, kdl));
        let options = KdlOptions {
            repeats_as_lists: true,
            ..KdlOptions::default()
        };
        apply_schema(&parse_kdl_with(id, kdl, options)?, &schema)
    }

    fn field<'v>(value: &'v Value, key: &str) -> &'v ValueKind {
        let ValueKind::Object(object) = &value.kind else {
            panic!("an object");
        };
        &object.get(key).unwrap().value.kind
    }

    fn length(kind: &ValueKind) -> usize {
        let ValueKind::List(items) = kind else {
            panic!("a list, found {kind:?}");
        };
        items.len()
    }

    #[test]
    fn test_apply_schema_settles_shapes_by_field_type() {
        let value = settle("tags \"web\"\nports\ndebug\nname \"api\"").unwrap();
        assert_eq!(
            length(field(&value, "tags")),
            1,
            "one argument at a list field"
        );
        assert_eq!(
            length(field(&value, "ports")),
            0,
            "a bare node at a list field"
        );
        assert_eq!(
            *field(&value, "debug"),
            ValueKind::Bool(true),
            "a bare node at a Bool field"
        );
        assert_eq!(*field(&value, "name"), ValueKind::String("api".to_owned()));
    }

    #[test]
    fn test_apply_schema_keeps_repeats_only_where_a_list_is_wanted() {
        let value = settle("server host=\"a\"\nserver host=\"b\"\nserver host=\"c\"").unwrap();
        assert_eq!(length(field(&value, "server")), 3);
        let value = settle("server host=\"a\"").unwrap();
        assert_eq!(
            length(field(&value, "server")),
            1,
            "one block at a list field"
        );
        let error = settle("name \"a\"\nname \"b\"").unwrap_err();
        assert_eq!(error.code, REPEATED_CODE);
        assert!(
            error.message.contains("`name` is written 2 times"),
            "{}",
            error.message
        );
    }
}
