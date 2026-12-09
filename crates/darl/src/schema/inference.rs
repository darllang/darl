//! Type inference: a schema field written `name = value` takes the type of
//! its default's literal, so `retries = 3` is an `Int` field. Inference is
//! local to the one literal. Every inferred type points at the default's text.

use crate::value::{Span, TypedKind, Value, ValueKind};

use super::types::{AnnotatedType, BuiltinType, Field, RecordType, TypeExpr, TypeKind};

// ========================================================================
// Inference
// ========================================================================

/// The type `value` is written as, or the reason no single type fits it.
pub fn type_of_default(value: &Value) -> Result<TypeExpr, &'static str> {
    infer(value, value.provenance.span)
}

/// Uses `span` for every node, so element types compare equal exactly when
/// they are the same type.
fn infer(value: &Value, span: Span) -> Result<TypeExpr, &'static str> {
    let builtin = |builtin| Ok(TypeExpr::new(TypeKind::Builtin(builtin), span));
    match &value.kind {
        ValueKind::Annotated(annotated) => {
            let ty = AnnotatedType {
                name: annotated.name.clone(),
                ty: Box::new(infer(&annotated.value, span)?),
            };
            Ok(TypeExpr::new(TypeKind::Annotated(ty), span))
        }
        ValueKind::Bool(_) => builtin(BuiltinType::Bool),
        ValueKind::Decimal(_) => builtin(BuiltinType::Decimal),
        ValueKind::Int(_) => builtin(BuiltinType::Int),
        ValueKind::String(_) => builtin(BuiltinType::String),
        ValueKind::Symbol(_) => Err(
            "a symbol does not say which other names are allowed; write the enum, such as `mode: enum { fast, safe } = fast`",
        ),
        ValueKind::Typed(typed) => builtin(BuiltinType::Typed(typed.kind())),
        ValueKind::Quantity(quantity) => {
            let kind = if quantity.to_duration().is_some() {
                TypedKind::Duration
            } else if quantity.to_size().is_some() {
                TypedKind::Size
            } else {
                TypedKind::Measure
            };
            builtin(BuiltinType::Typed(kind))
        }
        ValueKind::List(items) => {
            let Some((first, rest)) = items.split_first() else {
                return Err("an empty list has no element type");
            };
            let element = infer(first, span)?;
            for item in rest {
                if infer(item, span)? != element {
                    return Err("the list's items have different types");
                }
            }
            Ok(TypeExpr::new(TypeKind::List(Box::new(element)), span))
        }
        ValueKind::Object(object) => {
            let mut record = RecordType::default();
            for (key, member) in object.iter() {
                let field = Field {
                    default: None,
                    env: None,
                    name_span: span,
                    predicate: None,
                    ty: infer(&member.value, span)?,
                    ty_inferred: false,
                };
                record.fields.insert(key.to_owned(), field);
            }
            Ok(TypeExpr::new(TypeKind::Record(record), span))
        }
        ValueKind::Null => Err("`null` could be a value of any optional type"),
        ValueKind::Hole(_) | ValueKind::Template(_) => {
            Err("a hole takes its type from the field, so the field needs one")
        }
    }
}
