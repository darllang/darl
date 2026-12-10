//! Schema defaults inserted as the lowest layer, before holes are bound,
//! so `${root.path}` references can name them.

use crate::schema::{TypeExpr, TypeKind};
use crate::value::{Member, Object, Origin, Value, ValueKind};

use super::{Checker, with_origin};

// ========================================================================
// Checker: Defaults
// ========================================================================

impl<'a> Checker<'a> {
    /// Adds the schema defaults of missing fields, as the lowest layer, so
    /// `${root.path}` holes can name them. Inside a union, the defaults are
    /// those of the first alternative the value fits, as in the type pass.
    pub(super) fn insert_defaults(&self, value: &Value, ty: &'a TypeExpr) -> Value {
        match &ty.kind {
            TypeKind::Annotated(expected) => match &value.kind {
                ValueKind::Annotated(annotated) if annotated.name == expected.name => {
                    let annotated =
                        annotated.map(|inner| self.insert_defaults(inner, &expected.ty));
                    Value::new(ValueKind::Annotated(annotated), value.provenance)
                }
                _ => value.clone(),
            },
            TypeKind::Named(name) => self.insert_defaults(value, self.resolve(name)),
            TypeKind::Optional(inner) => self.insert_defaults(value, inner),
            TypeKind::Refined(refined) => self.insert_defaults(value, &refined.base),
            TypeKind::List(element) => {
                let ValueKind::List(items) = &value.kind else {
                    return value.clone();
                };
                let items = items
                    .iter()
                    .map(|item| self.insert_defaults(item, element))
                    .collect();
                Value::new(ValueKind::List(items), value.provenance)
            }
            TypeKind::Map(map) => {
                let ValueKind::Object(object) = &value.kind else {
                    return value.clone();
                };
                let object = object
                    .iter()
                    .map(|(key, member)| {
                        let value = self.insert_defaults(&member.value, &map.value);
                        (key.to_owned(), Member::new(member.key_provenance, value))
                    })
                    .collect();
                Value::new(ValueKind::Object(object), value.provenance)
            }
            TypeKind::Record(record) => {
                let ValueKind::Object(object) = &value.kind else {
                    return value.clone();
                };
                let mut members: Vec<(String, Member)> = object
                    .iter()
                    .map(|(key, member)| {
                        let field_type = record
                            .fields
                            .get(key)
                            .map(|field| &field.ty)
                            .or(record.rest.as_deref());
                        let value = field_type.map_or_else(
                            || member.value.clone(),
                            |field_type| self.insert_defaults(&member.value, field_type),
                        );
                        (key.to_owned(), Member::new(member.key_provenance, value))
                    })
                    .collect();
                for (name, field) in &record.fields {
                    if let Some(default) = &field.default
                        && object.get(name).is_none()
                    {
                        let key = default.provenance.with_origin(Origin::Default);
                        let value =
                            self.insert_defaults(&with_origin(default, Origin::Default), &field.ty);
                        members.push((name.clone(), Member::new(key, value)));
                    }
                }
                let object: Object = members.into_iter().collect();
                Value::new(ValueKind::Object(object), value.provenance)
            }
            TypeKind::Builtin(_) | TypeKind::Enum(_) | TypeKind::Measure(_) => value.clone(),
            TypeKind::Union(alternatives) => alternatives
                .iter()
                .find(|alternative| self.check_value(value, alternative, &[]).is_ok())
                .map_or_else(
                    || value.clone(),
                    |alternative| self.insert_defaults(value, alternative),
                ),
        }
    }
}
