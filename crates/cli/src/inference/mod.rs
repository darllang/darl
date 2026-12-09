//! Schema inference: a schema from sample configurations, for a person to
//! review. The inferred schema accepts every sample; it never guesses
//! `where` bounds, since samples cannot tell a limit from a coincidence.
//!
//! # Architecture
//!
//! - `shape`: what the samples put at each location
//! - this module: a type for each shape

// Observation
mod shape;

use darl::schema::{
    AnnotatedType, BuiltinType, Field, MapType, RecordType, Schema, TypeExpr, TypeKind,
};
use darl::value::{SourceId, Span, Value, is_bare_key, is_identifier};

use self::shape::{ObjectShape, Shape, StringShape};

// ========================================================================
// Constants
// ========================================================================

/// An `enum` with more members than this is more likely free text.
const MAX_ENUM_MEMBERS: usize = 8;
/// One repeated value is a constant across samples, not a choice.
const MIN_ENUM_MEMBERS: usize = 2;

// ========================================================================
// Entry Point
// ========================================================================

/// A schema every sample satisfies. `source` is where the printed schema
/// will live; the inferred types point at no text in it.
pub fn infer_schema<'v>(samples: impl IntoIterator<Item = &'v Value>, source: SourceId) -> Schema {
    let mut shape = Shape::default();
    for sample in samples {
        shape.add(sample);
    }
    let root = shape
        .object
        .as_ref()
        .map_or_else(RecordType::default, infer_record);
    let mut schema = Schema::new(source);
    schema.root = root;
    schema
}

// ========================================================================
// Inference
// ========================================================================

/// The narrowest type inference knows that accepts everything in `shape`.
fn infer_type(shape: &Shape) -> TypeExpr {
    let mut alternatives = Vec::new();
    if let Some(object) = &shape.object {
        alternatives.push(infer_object(object));
    }
    if let Some(element) = &shape.list {
        let element = if element.is_empty() {
            builtin(BuiltinType::Any)
        } else {
            infer_type(element)
        };
        alternatives.push(expr(TypeKind::List(Box::new(element))));
    }
    if let Some(strings) = &shape.strings {
        alternatives.push(infer_strings(strings));
    }
    if !shape.symbols.is_empty() {
        alternatives.push(expr(TypeKind::Enum(shape.symbols.clone())));
    }
    for kind in &shape.typed {
        alternatives.push(builtin(BuiltinType::Typed(*kind)));
    }
    if shape.has_decimal {
        alternatives.push(builtin(BuiltinType::Decimal));
    } else if shape.has_int {
        alternatives.push(builtin(BuiltinType::Int));
    }
    if shape.has_bool {
        alternatives.push(builtin(BuiltinType::Bool));
    }
    if shape.has_null {
        alternatives.push(builtin(BuiltinType::Null));
    }
    for (name, inner) in &shape.annotated {
        let annotated = AnnotatedType {
            name: name.clone(),
            ty: Box::new(infer_type(inner)),
        };
        alternatives.push(expr(TypeKind::Annotated(annotated)));
    }
    alternatives.dedup();
    match alternatives.len() {
        0 => builtin(BuiltinType::Any),
        1 => alternatives.remove(0),
        _ => expr(TypeKind::Union(alternatives)),
    }
}

/// A record when every key is a plain name, since names are what records
/// list; any other key, such as `/items` or `app.kubernetes.io/name`,
/// makes a map whose values share one type.
fn infer_object(object: &ObjectShape) -> TypeExpr {
    let is_record = !object.fields.is_empty() && object.fields.keys().all(|key| is_bare_key(key));
    if !is_record {
        let mut values = Shape::default();
        for field in object.fields.values() {
            values.merge(field.shape.clone());
        }
        let value = if values.is_empty() {
            builtin(BuiltinType::Any)
        } else {
            infer_type(&values)
        };
        let map = MapType {
            key: Box::new(builtin(BuiltinType::String)),
            value: Box::new(value),
        };
        return expr(TypeKind::Map(map));
    }
    expr(TypeKind::Record(infer_record(object)))
}

/// A field per key, optional when some objects lack it.
fn infer_record(object: &ObjectShape) -> RecordType {
    let mut record = RecordType::default();
    for (key, field) in &object.fields {
        let mut ty = infer_type(&field.shape);
        if field.present < object.count {
            ty = expr(TypeKind::Optional(Box::new(ty)));
        }
        let field = Field {
            default: None,
            env: None,
            name_span: Span::default(),
            predicate: None,
            ty,
            ty_inferred: false,
        };
        record.fields.insert(key.clone(), field);
    }
    record
}

/// A typed kind every string reads as; else an `enum` when a few distinct
/// names repeat; else `String`.
fn infer_strings(strings: &StringShape) -> TypeExpr {
    if let Some(kind) = strings.kinds.first() {
        return builtin(BuiltinType::Typed(*kind));
    }
    if let Some(members) = &strings.distinct
        && (MIN_ENUM_MEMBERS..=MAX_ENUM_MEMBERS).contains(&members.len())
        && strings.count > members.len()
        && members.iter().all(|member| is_identifier(member))
    {
        return expr(TypeKind::Enum(members.clone()));
    }
    builtin(BuiltinType::String)
}

fn builtin(builtin: BuiltinType) -> TypeExpr {
    expr(TypeKind::Builtin(builtin))
}

fn expr(kind: TypeKind) -> TypeExpr {
    TypeExpr::new(kind, Span::default())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use darl::value::{Format, Source, SourceMap, TypedKind};
    use darl_json::parse_json;
    use indexmap::IndexMap;

    use super::*;

    /// The inferred type of each top-level key.
    fn inferred_types(samples: &[&str]) -> IndexMap<String, TypeKind> {
        let mut sources = SourceMap::new();
        let values: Vec<Value> = samples
            .iter()
            .map(|json| {
                let id = sources.add(Source::new("sample.json", Format::Json, *json));
                parse_json(id, json).unwrap()
            })
            .collect();
        let id = sources.add(Source::new("inferred", Format::Darl, ""));
        let schema = infer_schema(&values, id);
        schema
            .root
            .fields
            .into_iter()
            .map(|(key, field)| (key, field.ty.kind))
            .collect()
    }

    fn builtin_kind(builtin: BuiltinType) -> TypeKind {
        TypeKind::Builtin(builtin)
    }

    fn optional(kind: TypeKind) -> TypeKind {
        TypeKind::Optional(Box::new(expr(kind)))
    }

    #[test]
    fn test_infer_schema_marks_fields_some_samples_lack_as_optional() {
        let types = inferred_types(&[r#"{ "a": 1, "b": true }"#, r#"{ "a": 2 }"#]);
        assert_eq!(types["a"], builtin_kind(BuiltinType::Int));
        assert_eq!(types["b"], optional(builtin_kind(BuiltinType::Bool)));
    }

    #[test]
    fn test_infer_schema_widens_numbers_and_unites_other_kinds() {
        let types = inferred_types(&[r#"{ "n": 1, "x": 1 }"#, r#"{ "n": 0.5, "x": "a" }"#]);
        assert_eq!(types["n"], builtin_kind(BuiltinType::Decimal));
        let TypeKind::Union(alternatives) = &types["x"] else {
            panic!("a string and an integer make a union");
        };
        assert_eq!(alternatives.len(), 2);
    }

    #[test]
    fn test_infer_schema_reads_strings_with_one_grammar_as_typed() {
        let types = inferred_types(&[
            r#"{ "ip": "10.0.0.1", "when": "2026-11-29T08:30:00Z", "wait": "30s", "cpu": "500m" }"#,
            r#"{ "ip": "10.0.0.2", "when": "2026-11-30T00:00:00Z", "wait": "1h", "cpu": "250m" }"#,
        ]);
        assert_eq!(
            types["ip"],
            builtin_kind(BuiltinType::Typed(TypedKind::Ipv4))
        );
        let date_time = builtin_kind(BuiltinType::Typed(TypedKind::DateTime));
        assert_eq!(types["when"], date_time);
        let duration = builtin_kind(BuiltinType::Typed(TypedKind::Duration));
        assert_eq!(types["wait"], duration);
        assert_eq!(
            types["cpu"],
            builtin_kind(BuiltinType::String),
            "`500m` could be millicores, so it stays a string"
        );
    }

    #[test]
    fn test_infer_schema_makes_enums_only_from_repeated_names() {
        let types = inferred_types(&[
            r#"{ "level": "info", "name": "a" }"#,
            r#"{ "level": "warn", "name": "b" }"#,
            r#"{ "level": "info", "name": "c" }"#,
        ]);
        let members = vec!["info".to_owned(), "warn".to_owned()];
        assert_eq!(types["level"], TypeKind::Enum(members));
        assert_eq!(types["name"], builtin_kind(BuiltinType::String));
        let constant = inferred_types(&[r#"{ "kind": "Pod" }"#, r#"{ "kind": "Pod" }"#]);
        assert_eq!(constant["kind"], builtin_kind(BuiltinType::String));
    }

    #[test]
    fn test_infer_schema_makes_maps_for_keys_that_are_not_names() {
        let types = inferred_types(&[
            r#"{ "labels": { "app.io/name": "api", "tier": "web" }, "tags": [] }"#,
        ]);
        let TypeKind::Map(map) = &types["labels"] else {
            panic!("keys with `/` make a map");
        };
        assert_eq!(map.value.kind, builtin_kind(BuiltinType::String));
        let TypeKind::List(element) = &types["tags"] else {
            panic!("a list stays a list");
        };
        assert_eq!(element.kind, builtin_kind(BuiltinType::Any));
    }
}
