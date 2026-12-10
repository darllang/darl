//! Value tree: the JSON data model extended with typed scalar literals and
//! holes, with provenance on every node. Values are exact as written.

use indexmap::IndexMap;
use num_bigint::BigInt;

use super::hole::{Hole, Template};
use super::number::Decimal;
use super::provenance::{Origin, Provenance};
use super::quantity::Quantity;
use super::typed::TypedValue;

// ========================================================================
// Data Structures
// ========================================================================

/// A value together with where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Value {
    pub kind: ValueKind,
    pub provenance: Provenance,
}

/// The core kinds generic code matches on, with every typed scalar behind
/// one variant. Numbers are exact: integers of any size, decimals digit for digit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueKind {
    /// A value marked for the program that reads the configuration, such
    /// as `@Ref "MyBucket"`; Darl keeps the mark but gives it no meaning.
    Annotated(Annotated),
    Bool(bool),
    Decimal(Decimal),
    Hole(Hole),
    Int(BigInt),
    List(Vec<Value>),
    Null,
    Object(Object),
    /// A number with a unit, not yet given a meaning by a type.
    Quantity(Quantity),
    String(String),
    /// A bare word, such as `dark`: a name from a fixed set, which an enum
    /// accepts and a string type does not.
    Symbol(String),
    Template(Template),
    /// Every other scalar: dates, addresses, durations, and so on.
    Typed(TypedValue),
}

/// An annotation's name and the value it marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotated {
    /// The name after `@`, such as `Ref`.
    pub name: String,
    pub value: Box<Value>,
}

/// Insertion-ordered map from key to member; keys are unique.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Object(IndexMap<String, Member>);

/// An object member; the key keeps its own provenance for duplicate-key and
/// missing-field diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub key_provenance: Provenance,
    pub value: Value,
}

// ========================================================================
// Annotated
// ========================================================================

impl Annotated {
    /// The same annotation on the value `f` makes of the one it marks.
    pub fn map(&self, f: impl FnOnce(&Value) -> Value) -> Self {
        Self {
            name: self.name.clone(),
            value: Box::new(f(&self.value)),
        }
    }
}

// ========================================================================
// Member
// ========================================================================

impl Member {
    /// Pairs a value with the provenance of the key it was written under.
    pub fn new(key_provenance: Provenance, value: Value) -> Self {
        Self {
            key_provenance,
            value,
        }
    }
}

// ========================================================================
// Object
// ========================================================================

impl Object {
    /// Looks up a member by its exact key.
    pub fn get(&self, key: &str) -> Option<&Member> {
        self.0.get(key)
    }

    /// Members in source order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Member)> {
        self.0.iter().map(|(key, member)| (key.as_str(), member))
    }

    /// Whether both objects hold the same keys, in the same order, with the
    /// same data, ignoring provenance.
    pub fn same_data(&self, other: &Object) -> bool {
        self.0.len() == other.0.len()
            && self
                .iter()
                .zip(other.iter())
                .all(|((ka, a), (kb, b))| ka == kb && a.value.same_data(&b.value))
    }
}

/// Later duplicates replace earlier ones; front-ends reject duplicates
/// before building an object.
impl FromIterator<(String, Member)> for Object {
    fn from_iter<I: IntoIterator<Item = (String, Member)>>(iter: I) -> Self {
        Self(iter.into_iter().collect())
    }
}

// ========================================================================
// Value
// ========================================================================

impl Value {
    /// Attaches where a value came from.
    pub fn new(kind: ValueKind, provenance: Provenance) -> Self {
        Self { kind, provenance }
    }

    /// Whether both trees hold the same data in the same order, ignoring
    /// where any of it came from.
    pub fn same_data(&self, other: &Value) -> bool {
        self.kind.same_data(&other.kind)
    }

    /// A placeholder where a reader rejected what the source wrote at
    /// `provenance`, so the rest of the source can still be read and checked.
    pub fn rejected(provenance: Provenance) -> Self {
        let provenance = Provenance {
            origin: Origin::Rejected,
            ..provenance
        };
        Self::new(ValueKind::Null, provenance)
    }
}

// ========================================================================
// ValueKind
// ========================================================================

impl ValueKind {
    /// Whether both hold the same data in the same order, ignoring where
    /// any value inside a list or object came from.
    pub fn same_data(&self, other: &ValueKind) -> bool {
        match (self, other) {
            (ValueKind::List(a), ValueKind::List(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.same_data(y))
            }
            (ValueKind::Object(a), ValueKind::Object(b)) => a.same_data(b),
            (ValueKind::Annotated(a), ValueKind::Annotated(b)) => {
                a.name == b.name && a.value.same_data(&b.value)
            }
            (ValueKind::List(_) | ValueKind::Object(_) | ValueKind::Annotated(_), _)
            | (_, ValueKind::List(_) | ValueKind::Object(_) | ValueKind::Annotated(_)) => false,
            (a, b) => a == b,
        }
    }
}
