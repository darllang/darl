//! Rebuilding a value tree one value at a time: a mapper says what replaces
//! the values it cares about, and the rest are rebuilt around them, so a
//! pass over every kind of value is written once, here.

use super::tree::{Annotated, Member, Value, ValueKind};

// ========================================================================
// Traits
// ========================================================================

/// A pass that rebuilds a value tree. Override `map_value` for the kinds
/// the pass changes, and call `map_children` for the rest.
pub trait MapValue {
    /// Why the pass may stop; `std::convert::Infallible` for one that cannot.
    type Error;

    /// What replaces `value`; by default, `value` with every value inside it
    /// mapped.
    fn map_value(&mut self, value: &Value) -> Result<Value, Self::Error> {
        map_children(self, value)
    }
}

// ========================================================================
// Mapping
// ========================================================================

/// `value` with every value directly inside it mapped by `mapper`: a list's
/// items, an object's members, whose keys keep their provenance, and the
/// value an annotation marks. Any other value is cloned.
pub fn map_children<M: MapValue + ?Sized>(
    mapper: &mut M,
    value: &Value,
) -> Result<Value, M::Error> {
    let kind = match &value.kind {
        ValueKind::Annotated(annotated) => ValueKind::Annotated(Annotated {
            name: annotated.name.clone(),
            value: Box::new(mapper.map_value(&annotated.value)?),
        }),
        ValueKind::List(items) => ValueKind::List(
            items
                .iter()
                .map(|item| mapper.map_value(item))
                .collect::<Result<_, _>>()?,
        ),
        ValueKind::Object(object) => ValueKind::Object(
            object
                .iter()
                .map(|(key, member)| {
                    let value = mapper.map_value(&member.value)?;
                    Ok((key.to_owned(), Member::new(member.key_provenance, value)))
                })
                .collect::<Result<_, M::Error>>()?,
        ),
        ValueKind::Bool(_)
        | ValueKind::Decimal(_)
        | ValueKind::Hole(_)
        | ValueKind::Int(_)
        | ValueKind::Null
        | ValueKind::Quantity(_)
        | ValueKind::String(_)
        | ValueKind::Symbol(_)
        | ValueKind::Template(_)
        | ValueKind::Typed(_) => return Ok(value.clone()),
    };
    Ok(Value::new(kind, value.provenance))
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use super::super::provenance::{Provenance, RuleId};
    use super::super::source::{Format, Source, SourceMap};
    use super::super::span::Span;
    use super::*;

    /// Doubles every integer, wherever it is.
    struct Doubler;

    impl MapValue for Doubler {
        type Error = Infallible;

        fn map_value(&mut self, value: &Value) -> Result<Value, Infallible> {
            match &value.kind {
                ValueKind::Int(int) => Ok(Value::new(ValueKind::Int(int * 2), value.provenance)),
                _ => map_children(self, value),
            }
        }
    }

    #[test]
    fn test_map_children_reaches_list_items_members_and_annotated_values() {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("c", Format::Json, ""));
        let at = Provenance::new(id, Span::default(), RuleId::new(Format::Json, 1));
        let key_at = Provenance::new(id, Span::new(3, 4), RuleId::new(Format::Json, 1));
        let int = |n: i32| Value::new(ValueKind::Int(n.into()), at);
        let annotated = Value::new(
            ValueKind::Annotated(Annotated {
                name: "Ref".to_owned(),
                value: Box::new(int(3)),
            }),
            at,
        );
        let list = Value::new(ValueKind::List(vec![int(1), annotated]), at);
        let object = [("a".to_owned(), Member::new(key_at, list))]
            .into_iter()
            .collect();
        let root = Value::new(ValueKind::Object(object), at);

        let Ok(mapped) = Doubler.map_value(&root);
        let ValueKind::Object(object) = &mapped.kind else {
            panic!("an object maps to an object");
        };
        let member = object.get("a").unwrap();
        assert_eq!(member.key_provenance, key_at);
        let ValueKind::List(items) = &member.value.kind else {
            panic!("a list maps to a list");
        };
        assert_eq!(items[0].kind, ValueKind::Int(2.into()));
        let ValueKind::Annotated(annotated) = &items[1].kind else {
            panic!("an annotated value keeps its annotation");
        };
        assert_eq!(annotated.value.kind, ValueKind::Int(6.into()));
    }
}
