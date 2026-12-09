//! The type pass: walks a value and its type together, reading guided
//! strings as typed values and rejecting unknown, missing, and mistyped
//! values, which stay in the tree as written.

use crate::diagnostic::Diagnostic;
use crate::schema::{
    AnnotatedType, BuiltinType, MeasureType, RecordType, TypeExpr, TypeKind, prelude_type,
};
use crate::value::{
    Annotated, Format, Infinity, Member, Object, Origin, PathSegment, Quantity, TypedKind,
    TypedValue, Value, ValueKind, is_identifier,
};

use super::super::codes::{
    NO_ALTERNATIVE, NOT_IN_ENUM, TYPE_MISMATCH, UNITLESS_QUANTITY, UNREADABLE_STRING,
};
use super::super::describe::{describe_kind, describe_value};
use super::super::eval::hole_names;
use super::super::suggest::closest;
use super::super::units::{describe_units, read_measure};
use super::contracts::{Condition, Contract, HoleType};
use super::{
    Checked, Checker, Gathered, PendingPredicate, at, child_path, elaborated, with_origin,
};

// ========================================================================
// Checker: Types
// ========================================================================

impl<'a> Checker<'a> {
    pub(super) fn check_value(
        &self,
        value: &Value,
        ty: &'a TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        if value.provenance.origin == Origin::Rejected {
            return Checked::rejected(value, path);
        }
        if let ValueKind::Hole(_) | ValueKind::Template(_) = value.kind {
            let hole = if let ValueKind::Hole(hole) = &value.kind {
                Some(hole.body())
            } else {
                None
            };
            let contract = Contract {
                condition: Condition::Type(HoleType {
                    hole,
                    name: describe_type(ty),
                    ty: ty.clone(),
                }),
                location: value.provenance,
                needs: hole_names(&value.kind),
                path: path.to_vec(),
                residual: None,
                values: Vec::new(),
            };
            let mut checked = Checked::passed(value.clone());
            checked.deferred.push(contract);
            return checked;
        }
        match &ty.kind {
            TypeKind::Annotated(annotated) => self.check_annotated(annotated, value, ty, path),
            TypeKind::Builtin(builtin) => self.check_builtin(*builtin, value, ty, path),
            TypeKind::Enum(members) => self.check_enum(members, value, ty, path),
            TypeKind::List(element) => self.check_list(element, value, ty, path),
            TypeKind::Map(map) => self.check_map(&map.key, &map.value, value, ty, path),
            TypeKind::Measure(units) => self.check_measure(units, value, ty, path),
            TypeKind::Named(name) => self.check_value(value, self.resolve(name), path),
            TypeKind::Optional(inner) => self.check_value(value, inner, path),
            TypeKind::Record(record) => self.check_record(record, value, ty, path),
            TypeKind::Refined(refined) => {
                let checked = self.check_value(value, &refined.base, path);
                if !checked.is_ok() {
                    return checked;
                }
                let units = self.measure_units(&refined.base);
                let mut checked = checked;
                match self.check_refinement(&refined.predicate, &checked.value, units, path) {
                    Ok(None) => checked.proved += 1,
                    Ok(Some(contract)) => checked.deferred.push(contract),
                    Err(error) => return Checked::failed(value, path, error),
                }
                checked
            }
            TypeKind::Union(alternatives) => self.check_union(alternatives, value, ty, path),
        }
    }

    fn check_builtin(
        &self,
        builtin: BuiltinType,
        value: &Value,
        ty: &TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        if let BuiltinType::Typed(kind) = builtin {
            return self.check_typed(kind, value, ty, path);
        }
        if let ValueKind::String(text) = &value.kind
            && value.provenance.rule.format() == Format::Env
            && let Some(kind) = read_env_string(builtin, text)
        {
            return Checked::passed(elaborated(value, kind));
        }
        let accepted = match (builtin, &value.kind) {
            (BuiltinType::Any, _) => true,
            (BuiltinType::Bool, ValueKind::Bool(_))
            | (BuiltinType::Decimal, ValueKind::Decimal(_) | ValueKind::Int(_))
            | (BuiltinType::Int, ValueKind::Int(_))
            | (BuiltinType::Null, ValueKind::Null)
            | (BuiltinType::String, ValueKind::String(_)) => true,
            (BuiltinType::Ident, ValueKind::String(text)) => is_identifier(text),
            // A symbol is identifier-shaped by how it is written.
            (BuiltinType::Ident, ValueKind::Symbol(_)) => true,
            _ => false,
        };
        if accepted {
            return Checked::passed(value.clone());
        }
        let expected = if builtin == BuiltinType::Ident {
            "an identifier".to_owned()
        } else {
            builtin.name().to_owned()
        };
        let message = format!(
            "{}: expected {expected}, found {}",
            at(path),
            describe_kind(&value.kind)
        );
        let mut error = self.mismatch(TYPE_MISMATCH, message, value, ty);
        if let ValueKind::Symbol(name) = &value.kind
            && builtin == BuiltinType::String
        {
            error = error.with_note(format!(
                "a bare word is a symbol, which only an enum accepts; write the string `\"{name}\"`"
            ));
        }
        Checked::failed(value, path, error)
    }

    /// A typed kind accepts a value of that kind, or a string or quantity
    /// that the kind's own grammar reads, as rule J3 and the quantity rule
    /// allow. `Inf` reads symbols instead, and never a string.
    fn check_typed(
        &self,
        kind: TypedKind,
        value: &Value,
        ty: &TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        if kind == TypedKind::Measure {
            return self.check_any_quantity(value, ty, path);
        }
        let text = match &value.kind {
            ValueKind::Typed(typed) if typed.kind() == kind => {
                return Checked::passed(value.clone());
            }
            ValueKind::Symbol(name) if kind == TypedKind::Infinity => Some(name.clone()),
            ValueKind::String(text) if kind != TypedKind::Infinity => Some(text.clone()),
            ValueKind::Quantity(quantity) if kind.is_quantity() => Some(quantity.to_string()),
            _ => None,
        };
        if let Some(text) = &text
            && let Some(typed) = TypedValue::parse(kind, text)
        {
            return Checked::passed(elaborated(value, ValueKind::Typed(typed)));
        }
        let error = match &value.kind {
            ValueKind::String(text) if kind == TypedKind::Infinity => {
                let message = format!("{}: expected Inf, found a string", at(path));
                let error = self.mismatch(TYPE_MISMATCH, message, value, ty);
                match Infinity::parse(text) {
                    Some(_) => error.with_note(format!(
                        "a quoted word is a string; write `{text}` without quotes for infinity"
                    )),
                    None => error,
                }
            }
            ValueKind::String(text) => {
                let message = format!("{}: cannot read {text:?} as {}", at(path), kind.name());
                self.mismatch(UNREADABLE_STRING, message, value, ty)
            }
            ValueKind::Quantity(quantity) => {
                let message = format!(
                    "{}: `{quantity}` is not a {}; its unit `{}` does not fit",
                    at(path),
                    kind.name(),
                    quantity.unit()
                );
                self.mismatch(TYPE_MISMATCH, message, value, ty)
            }
            ValueKind::Int(_) | ValueKind::Decimal(_) if kind.is_quantity() => {
                let example = if kind == TypedKind::Duration {
                    "30s"
                } else {
                    "512MiB"
                };
                let message = format!("{}: a {} needs a unit", at(path), kind.name());
                self.mismatch(UNITLESS_QUANTITY, message, value, ty)
                    .with_note(format!(
                        "write the unit explicitly, such as `{example}` or `\"{example}\"`"
                    ))
            }
            _ => {
                let message = format!(
                    "{}: expected {}, found {}",
                    at(path),
                    kind.name(),
                    describe_kind(&value.kind)
                );
                self.mismatch(TYPE_MISMATCH, message, value, ty)
            }
        };
        Checked::failed(value, path, error)
    }

    fn check_enum(
        &self,
        members: &[String],
        value: &Value,
        ty: &TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        // A symbol is the natural spelling; a string comes from formats without symbols.
        let (ValueKind::String(text) | ValueKind::Symbol(text)) = &value.kind else {
            let message = format!(
                "{}: expected one of {}, found {}",
                at(path),
                members.join(", "),
                describe_kind(&value.kind)
            );
            return Checked::failed(
                value,
                path,
                self.mismatch(TYPE_MISMATCH, message, value, ty),
            );
        };
        if members.contains(text) {
            return Checked::passed(elaborated(value, ValueKind::Symbol(text.clone())));
        }
        let message = format!(
            "{}: {} is not one of {}",
            at(path),
            describe_value(value),
            members.join(", ")
        );
        let mut error = self.mismatch(NOT_IN_ENUM, message, value, ty);
        if let Some(suggestion) = closest(text, members.iter().map(String::as_str)) {
            error = error.with_note(format!("did you mean `{suggestion}`?"));
        }
        Checked::failed(value, path, error)
    }

    /// `@Name T` accepts a value annotated `@Name` whose value is a `T`; the
    /// annotation is kept on the checked value.
    fn check_annotated(
        &self,
        expected: &'a AnnotatedType,
        value: &Value,
        ty: &TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        let wanted = format!("a value annotated @{}", expected.name);
        let ValueKind::Annotated(annotated) = &value.kind else {
            return self.container_mismatch(&wanted, value, ty, path);
        };
        if annotated.name != expected.name {
            return self.container_mismatch(&wanted, value, ty, path);
        }
        let mut gathered = Gathered::default();
        let inner = gathered.take(self.check_value(&annotated.value, &expected.ty, path));
        let checked = Annotated {
            name: annotated.name.clone(),
            value: Box::new(inner),
        };
        gathered.finish(Value::new(ValueKind::Annotated(checked), value.provenance))
    }

    fn check_list(
        &self,
        element: &'a TypeExpr,
        value: &Value,
        ty: &TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        let ValueKind::List(items) = &value.kind else {
            return self.container_mismatch("a list", value, ty, path);
        };
        let mut gathered = Gathered::default();
        let checked_items = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let item_path = child_path(path, PathSegment::Index(index));
                gathered.take(self.check_value(item, element, &item_path))
            })
            .collect();
        gathered.finish(Value::new(ValueKind::List(checked_items), value.provenance))
    }

    fn check_map(
        &self,
        key_type: &'a TypeExpr,
        value_type: &'a TypeExpr,
        value: &Value,
        ty: &TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        let ValueKind::Object(object) = &value.kind else {
            return self.container_mismatch("an object", value, ty, path);
        };
        let mut gathered = Gathered::default();
        let mut members = Vec::new();
        for (key, member) in object.iter() {
            let member_path = child_path(path, PathSegment::Key(key.to_owned()));
            let key_value = Value::new(ValueKind::String(key.to_owned()), member.key_provenance);
            gathered.take(self.check_value(&key_value, key_type, &member_path));
            let checked = gathered.take(self.check_value(&member.value, value_type, &member_path));
            members.push((key.to_owned(), Member::new(member.key_provenance, checked)));
        }
        let object: Object = members.into_iter().collect();
        gathered.finish(Value::new(ValueKind::Object(object), value.provenance))
    }

    fn check_record(
        &self,
        record: &'a RecordType,
        value: &Value,
        ty: &TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        let ValueKind::Object(object) = &value.kind else {
            return self.container_mismatch("an object", value, ty, path);
        };
        let mut gathered = Gathered::default();
        let mut members = Vec::new();
        for (key, member) in object.iter() {
            let member_path = child_path(path, PathSegment::Key(key.to_owned()));
            let member_type = match (record.fields.get(key), &record.rest) {
                (Some(field), _) => &field.ty,
                (None, Some(rest)) => rest,
                (None, None) => {
                    gathered
                        .errors
                        .push(self.unknown_key(key, member, record, path));
                    continue;
                }
            };
            let checked = gathered.take(self.check_value(&member.value, member_type, &member_path));
            members.push((key.to_owned(), Member::new(member.key_provenance, checked)));
        }
        for (name, field) in &record.fields {
            if object.get(name).is_some() {
                continue;
            }
            let field_path = child_path(path, PathSegment::Key(name.clone()));
            if let Some(default) = &field.default {
                let default_value = with_origin(default, Origin::Default);
                let checked =
                    gathered.take(self.check_value(&default_value, &field.ty, &field_path));
                let key = default.provenance.with_origin(Origin::Default);
                members.push((name.clone(), Member::new(key, checked)));
            } else if !field.ty.is_optional() {
                gathered
                    .errors
                    .push(self.missing_field(name, field, value, path));
                gathered.failed.push(field_path);
            }
        }
        for (name, field) in &record.fields {
            if let Some(predicate) = &field.predicate {
                gathered.pending.push(PendingPredicate {
                    field: name.clone(),
                    predicate,
                    record_path: path.to_vec(),
                    units: self.measure_units(&field.ty),
                });
            }
        }
        let object: Object = members.into_iter().collect();
        gathered.finish(Value::new(ValueKind::Object(object), value.provenance))
    }

    fn check_union(
        &self,
        alternatives: &'a [TypeExpr],
        value: &Value,
        ty: &TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        let mut reasons = Vec::new();
        for alternative in alternatives {
            let checked = self.check_value(value, alternative, path);
            if checked.is_ok() {
                return checked;
            }
            reasons.extend(checked.errors.into_iter().next().map(|error| error.message));
        }
        let names: Vec<String> = alternatives.iter().map(describe_type).collect();
        let message = format!(
            "{}: {} matches none of {}",
            at(path),
            describe_value(value),
            names.join(" | ")
        );
        let error = reasons.into_iter().fold(
            self.mismatch(NO_ALTERNATIVE, message, value, ty),
            Diagnostic::with_note,
        );
        Checked::failed(value, path, error)
    }

    /// `Quantity units { ... }` accepts numbers, quantities, and strings its
    /// units can read, keeping each as written with its base-unit value.
    fn check_measure(
        &self,
        units: &MeasureType,
        value: &Value,
        ty: &TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        if let Some(measure) = read_measure(units, &value.kind) {
            let kind = ValueKind::Typed(TypedValue::Measure(measure));
            return Checked::passed(elaborated(value, kind));
        }
        let message = format!(
            "{}: {} is not a quantity in {}",
            at(path),
            describe_value(value),
            describe_units(units)
        );
        Checked::failed(
            value,
            path,
            self.mismatch(TYPE_MISMATCH, message, value, ty),
        )
    }

    /// The builtin `Quantity` without units accepts any quantity, as written.
    fn check_any_quantity(
        &self,
        value: &Value,
        ty: &TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        match &value.kind {
            ValueKind::Quantity(_) => return Checked::passed(value.clone()),
            ValueKind::String(text) => {
                if let Ok(quantity) = text.parse::<Quantity>() {
                    return Checked::passed(elaborated(value, ValueKind::Quantity(quantity)));
                }
            }
            _ => {}
        }
        let message = format!(
            "{}: expected a quantity, found {}",
            at(path),
            describe_kind(&value.kind)
        );
        Checked::failed(
            value,
            path,
            self.mismatch(TYPE_MISMATCH, message, value, ty),
        )
    }

    /// A declared type, or else a standard one; schema validation guarantees one exists.
    pub(super) fn resolve(&self, name: &str) -> &'a TypeExpr {
        let decl = self.schema.types.get(name).or_else(|| prelude_type(name));
        &decl.expect("validated schemas name only known types").ty
    }

    /// The quantity units of `ty`, looking through names, optionals, and refinements.
    fn measure_units(&self, ty: &'a TypeExpr) -> Option<&'a MeasureType> {
        match &ty.kind {
            TypeKind::Measure(units) => Some(units),
            TypeKind::Named(name) => self.measure_units(self.resolve(name)),
            TypeKind::Optional(inner) => self.measure_units(inner),
            TypeKind::Refined(refined) => self.measure_units(&refined.base),
            TypeKind::Annotated(_)
            | TypeKind::Builtin(_)
            | TypeKind::Enum(_)
            | TypeKind::List(_)
            | TypeKind::Map(_)
            | TypeKind::Record(_)
            | TypeKind::Union(_) => None,
        }
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// The extra readings environment variables get, since they are always
/// strings: a decimal Int, and `true`, `false`, `1`, or `0` for Bool.
fn read_env_string(builtin: BuiltinType, text: &str) -> Option<ValueKind> {
    match builtin {
        BuiltinType::Int => {
            let digits = text.strip_prefix('-').unwrap_or(text);
            let is_decimal = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
            is_decimal.then(|| text.parse().ok().map(ValueKind::Int))?
        }
        BuiltinType::Bool => match text {
            "true" | "1" => Some(ValueKind::Bool(true)),
            "false" | "0" => Some(ValueKind::Bool(false)),
            _ => None,
        },
        BuiltinType::Any
        | BuiltinType::Decimal
        | BuiltinType::Ident
        | BuiltinType::Null
        | BuiltinType::String
        | BuiltinType::Typed(_) => None,
    }
}

/// A type as a diagnostic names it, such as `Int`, `[String]`, or `Port?`.
pub fn describe_type(ty: &TypeExpr) -> String {
    match &ty.kind {
        TypeKind::Annotated(annotated) => {
            format!("@{} {}", annotated.name, describe_type(&annotated.ty))
        }
        TypeKind::Builtin(builtin) => builtin.name().to_owned(),
        TypeKind::Measure(units) => format!("a quantity in {}", describe_units(units)),
        TypeKind::Enum(members) => format!("enum {{ {} }}", members.join(", ")),
        TypeKind::List(element) => format!("[{}]", describe_type(element)),
        TypeKind::Map(map) => format!(
            "{{[{}]: {}}}",
            describe_type(&map.key),
            describe_type(&map.value)
        ),
        TypeKind::Named(name) => name.clone(),
        TypeKind::Optional(inner) => format!("{}?", describe_type(inner)),
        TypeKind::Record(_) => "a record".to_owned(),
        TypeKind::Refined(refined) => format!("{} where ...", describe_type(&refined.base)),
        TypeKind::Union(alternatives) => {
            let names: Vec<String> = alternatives.iter().map(describe_type).collect();
            names.join(" | ")
        }
    }
}
