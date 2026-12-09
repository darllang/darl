//! Shapes: what the samples put at one location, gathered so a type can be
//! inferred for it. Every sample adds to the shape; nothing is ever removed,
//! so the inferred type accepts every sample.

use darl::value::{Quantity, TypedKind, TypedValue, Value, ValueKind};
use indexmap::IndexMap;

// ========================================================================
// Constants
// ========================================================================

/// Typed kinds a string may turn out to be, most specific first.
const STRING_KINDS: [TypedKind; 9] = [
    TypedKind::Ipv4,
    TypedKind::Ipv6,
    TypedKind::Cidr,
    TypedKind::DateTime,
    TypedKind::Date,
    TypedKind::Time,
    TypedKind::Duration,
    TypedKind::Size,
    TypedKind::SemVer,
];

/// `500m` reads as a duration but is as often Kubernetes millicores, so a
/// string with this unit is never taken for a duration.
const AMBIGUOUS_DURATION_UNIT: &str = "m";

/// Distinct strings kept per location, enough for any useful `enum`.
const MAX_KEPT_STRINGS: usize = 32;

// ========================================================================
// Data Structures
// ========================================================================

/// Everything seen at one location across the samples.
#[derive(Debug, Clone, Default)]
pub(crate) struct Shape {
    /// The values each annotation marked, by the annotation's name.
    pub(crate) annotated: IndexMap<String, Shape>,
    pub(crate) has_bool: bool,
    pub(crate) has_decimal: bool,
    pub(crate) has_int: bool,
    pub(crate) has_null: bool,
    /// Element shape of every list seen; empty lists add nothing to it.
    pub(crate) list: Option<Box<Shape>>,
    pub(crate) object: Option<ObjectShape>,
    /// Typed kinds of quantities and native typed values, such as `30s`
    /// in Darl or a TOML datetime.
    pub(crate) typed: Vec<TypedKind>,
    pub(crate) strings: Option<StringShape>,
    /// Distinct symbols, which are inferred as an enum of exactly these names.
    pub(crate) symbols: Vec<String>,
}

/// The objects seen at one location: each key's shape, and in how many of
/// the objects it appeared.
#[derive(Debug, Clone, Default)]
pub(crate) struct ObjectShape {
    pub(crate) count: usize,
    pub(crate) fields: IndexMap<String, FieldShape>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct FieldShape {
    pub(crate) present: usize,
    pub(crate) shape: Shape,
}

/// The strings seen at one location.
#[derive(Debug, Clone)]
pub(crate) struct StringShape {
    pub(crate) count: usize,
    /// Distinct values, up to `MAX_KEPT_STRINGS`; `None` past that.
    pub(crate) distinct: Option<Vec<String>>,
    /// The typed kinds every string so far reads as.
    pub(crate) kinds: Vec<TypedKind>,
}

// ========================================================================
// Shape
// ========================================================================

impl Shape {
    /// Records one more value seen here.
    pub(crate) fn add(&mut self, value: &Value) {
        match &value.kind {
            ValueKind::Annotated(annotated) => self
                .annotated
                .entry(annotated.name.clone())
                .or_default()
                .add(&annotated.value),
            ValueKind::Bool(_) => self.has_bool = true,
            ValueKind::Decimal(_) => self.has_decimal = true,
            ValueKind::Int(_) => self.has_int = true,
            ValueKind::Null => self.has_null = true,
            ValueKind::Quantity(quantity) => push_unique(&mut self.typed, quantity_kind(quantity)),
            ValueKind::Typed(typed) => push_unique(&mut self.typed, typed.kind()),
            ValueKind::String(text) => self.add_string(text),
            ValueKind::Symbol(name) => push_unique(&mut self.symbols, name.clone()),
            // A hole or template is a string the samples do not spell out.
            ValueKind::Hole(_) | ValueKind::Template(_) => {
                self.add_string("");
            }
            ValueKind::List(items) => {
                let element = self.list.get_or_insert_with(Box::default);
                for item in items {
                    element.add(item);
                }
            }
            ValueKind::Object(object) => {
                let shape = self.object.get_or_insert_with(ObjectShape::default);
                shape.count += 1;
                for (key, member) in object.iter() {
                    let field = shape.fields.entry(key.to_owned()).or_default();
                    field.present += 1;
                    field.shape.add(&member.value);
                }
            }
        }
    }

    /// Folds another location's shape into this one, as when every value
    /// of a map shares one type.
    pub(crate) fn merge(&mut self, other: Self) {
        self.has_bool |= other.has_bool;
        self.has_decimal |= other.has_decimal;
        self.has_int |= other.has_int;
        self.has_null |= other.has_null;
        for kind in other.typed {
            push_unique(&mut self.typed, kind);
        }
        for name in other.symbols {
            push_unique(&mut self.symbols, name);
        }
        if let Some(list) = other.list {
            self.list.get_or_insert_with(Box::default).merge(*list);
        }
        if let Some(object) = other.object {
            let shape = self.object.get_or_insert_with(ObjectShape::default);
            shape.count += object.count;
            for (key, field) in object.fields {
                let merged = shape.fields.entry(key).or_default();
                merged.present += field.present;
                merged.shape.merge(field.shape);
            }
        }
        if let Some(strings) = other.strings {
            match &mut self.strings {
                Some(mine) => mine.merge(strings),
                None => self.strings = Some(strings),
            }
        }
    }

    /// Whether nothing at all was seen, as inside a list that was always empty.
    pub(crate) fn is_empty(&self) -> bool {
        !(self.has_bool || self.has_decimal || self.has_int || self.has_null)
            && self.annotated.is_empty()
            && self.list.is_none()
            && self.object.is_none()
            && self.typed.is_empty()
            && self.strings.is_none()
            && self.symbols.is_empty()
    }

    fn add_string(&mut self, text: &str) {
        let kinds = string_kinds(text);
        match &mut self.strings {
            Some(strings) => strings.merge(StringShape::of(text, kinds)),
            None => self.strings = Some(StringShape::of(text, kinds)),
        }
    }
}

// ========================================================================
// StringShape
// ========================================================================

impl StringShape {
    fn of(text: &str, kinds: Vec<TypedKind>) -> Self {
        Self {
            count: 1,
            distinct: Some(vec![text.to_owned()]),
            kinds,
        }
    }

    fn merge(&mut self, other: Self) {
        self.count += other.count;
        self.kinds.retain(|kind| other.kinds.contains(kind));
        self.distinct = match (self.distinct.take(), other.distinct) {
            (Some(mut mine), Some(theirs)) => {
                for text in theirs {
                    if !mine.contains(&text) {
                        mine.push(text);
                    }
                }
                (mine.len() <= MAX_KEPT_STRINGS).then_some(mine)
            }
            _ => None,
        };
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// The typed kinds `text` reads as, most specific first.
fn string_kinds(text: &str) -> Vec<TypedKind> {
    let is_ambiguous_duration = text
        .parse::<Quantity>()
        .is_ok_and(|quantity| quantity.unit() == AMBIGUOUS_DURATION_UNIT);
    STRING_KINDS
        .into_iter()
        .filter(|&kind| !(kind == TypedKind::Duration && is_ambiguous_duration))
        .filter(|&kind| TypedValue::parse(kind, text).is_some())
        .collect()
}

fn push_unique<T: PartialEq>(items: &mut Vec<T>, item: T) {
    if !items.contains(&item) {
        items.push(item);
    }
}

fn quantity_kind(quantity: &Quantity) -> TypedKind {
    if quantity.to_duration().is_some() {
        TypedKind::Duration
    } else if quantity.to_size().is_some() {
        TypedKind::Size
    } else {
        TypedKind::Measure
    }
}
