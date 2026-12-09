//! A serde deserializer over a borrowed value tree.
//!
//! Objects read as maps and structs, lists as sequences, symbols and
//! strings as strings or unit enum variants, and an object of one entry as
//! an enum variant carrying data. Quantities and typed scalars (`30s`,
//! `512MiB`, a date) read as the text they print as, for a type of the
//! program's own to parse.

use crate::value::{BigInt, Decimal, Member, Value, ValueKind};
use serde::de::value::StrDeserializer;
use serde::de::{
    DeserializeSeed, Deserializer, EnumAccess, IntoDeserializer, MapAccess, SeqAccess,
    VariantAccess, Visitor,
};
use serde::{Deserialize, forward_to_deserialize_any};

use super::error::Error;

// ========================================================================
// Data Structures
// ========================================================================

/// Reads one node of a value tree.
#[derive(Clone, Copy, Debug)]
pub struct ValueDeserializer<'a> {
    value: &'a Value,
}

/// The entries of an object, one key then its value at a time.
struct Entries<'a, I> {
    entries: I,
    pending: Option<&'a Member>,
}

/// The items of a list.
struct Items<I> {
    items: I,
}

/// An enum variant: its name, and the value it carries, if any.
struct Variant<'a> {
    content: Option<&'a Value>,
    name: &'a str,
    node: &'a Value,
}

// ========================================================================
// ValueDeserializer
// ========================================================================

impl<'a> ValueDeserializer<'a> {
    /// Reads `value`.
    pub fn new(value: &'a Value) -> Self {
        Self { value }
    }

    /// Lays the blame for `result`'s error on this node, unless a node
    /// inside it took the blame already.
    fn here<T>(self, result: Result<T, Error>) -> Result<T, Error> {
        result.map_err(|error| error.at(self.value.provenance))
    }

    /// An error at this node saying it is not `expected`.
    fn mismatch(self, expected: &str) -> Error {
        serde::de::Error::custom(format!(
            "expected {expected}, found {}",
            describe(&self.value.kind)
        ))
    }
}

impl<'de> Deserializer<'de> for ValueDeserializer<'de> {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let result = match &self.value.kind {
            ValueKind::Bool(value) => visitor.visit_bool(*value),
            ValueKind::Decimal(value) => match decimal_to_f64(value) {
                Some(number) => visitor.visit_f64(number),
                None => Err(self.mismatch("a number that fits in 64 bits")),
            },
            ValueKind::Int(value) => visit_int(value, visitor, self),
            ValueKind::List(items) => visitor.visit_seq(Items {
                items: items.iter(),
            }),
            ValueKind::Null => visitor.visit_unit(),
            ValueKind::Object(object) => visitor.visit_map(Entries {
                entries: object.iter(),
                pending: None,
            }),
            ValueKind::Quantity(value) => visitor.visit_string(value.to_string()),
            ValueKind::String(value) | ValueKind::Symbol(value) => {
                visitor.visit_borrowed_str(value)
            }
            ValueKind::Typed(value) => visitor.visit_string(value.to_string()),
            ValueKind::Hole(_) | ValueKind::Template(_) => {
                Err(self.mismatch("a value with every hole filled"))
            }
            // An annotation means something only to the program it is for.
            ValueKind::Annotated(_) => Err(self.mismatch("a value without an annotation")),
        };
        self.here(result)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let result = match self.value.kind {
            ValueKind::Null => visitor.visit_none(),
            _ => visitor.visit_some(self),
        };
        self.here(result)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Error> {
        let result = visitor.visit_newtype_struct(self);
        self.here(result)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        let variant = match &self.value.kind {
            ValueKind::String(name) | ValueKind::Symbol(name) => Variant {
                content: None,
                name,
                node: self.value,
            },
            ValueKind::Object(object) => {
                let mut entries = object.iter();
                match (entries.next(), entries.next()) {
                    (Some((name, member)), None) => Variant {
                        content: Some(&member.value),
                        name,
                        node: self.value,
                    },
                    _ => return Err(self.mismatch("an object of exactly one entry")),
                }
            }
            _ => return Err(self.mismatch("a symbol naming a variant")),
        };
        let result = visitor.visit_enum(variant);
        self.here(result)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }

    forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf unit unit_struct seq tuple tuple_struct map struct
        identifier
    }
}

impl<'de> IntoDeserializer<'de, Error> for ValueDeserializer<'de> {
    type Deserializer = Self;

    fn into_deserializer(self) -> Self {
        self
    }
}

// ========================================================================
// Entries
// ========================================================================

impl<'de, I> MapAccess<'de> for Entries<'de, I>
where
    I: Iterator<Item = (&'de str, &'de Member)>,
{
    type Error = Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Error> {
        let Some((key, member)) = self.entries.next() else {
            return Ok(None);
        };
        self.pending = Some(member);
        let key: StrDeserializer<'_, Error> = key.into_deserializer();
        seed.deserialize(key)
            .map(Some)
            .map_err(|error| error.at(member.key_provenance))
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Error> {
        let member = self
            .pending
            .take()
            .expect("serde asks for a value only after its key");
        seed.deserialize(ValueDeserializer::new(&member.value))
    }
}

// ========================================================================
// Items
// ========================================================================

impl<'de, I> SeqAccess<'de> for Items<I>
where
    I: Iterator<Item = &'de Value>,
{
    type Error = Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Error> {
        self.items
            .next()
            .map(|item| seed.deserialize(ValueDeserializer::new(item)))
            .transpose()
    }
}

// ========================================================================
// Variant
// ========================================================================

impl<'de> EnumAccess<'de> for Variant<'de> {
    type Error = Error;
    type Variant = Self;

    fn variant_seed<V: DeserializeSeed<'de>>(self, seed: V) -> Result<(V::Value, Self), Error> {
        let name: StrDeserializer<'_, Error> = self.name.into_deserializer();
        let value = seed
            .deserialize(name)
            .map_err(|error| error.at(self.node.provenance))?;
        Ok((value, self))
    }
}

impl<'de> VariantAccess<'de> for Variant<'de> {
    type Error = Error;

    fn unit_variant(self) -> Result<(), Error> {
        match self.content {
            None => Ok(()),
            Some(content) => Err(<Error as serde::de::Error>::custom(format!(
                "`{}` takes no value",
                self.name
            ))
            .at(content.provenance)),
        }
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Error> {
        seed.deserialize(self.content_deserializer()?)
    }

    fn tuple_variant<V: Visitor<'de>>(self, _len: usize, visitor: V) -> Result<V::Value, Error> {
        self.content_deserializer()?.deserialize_any(visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Error> {
        self.content_deserializer()?.deserialize_any(visitor)
    }
}

impl<'de> Variant<'de> {
    /// The value the variant carries, or an error at its name if it
    /// carries none.
    fn content_deserializer(&self) -> Result<ValueDeserializer<'de>, Error> {
        match self.content {
            Some(content) => Ok(ValueDeserializer::new(content)),
            None => Err(<Error as serde::de::Error>::custom(format!(
                "`{}` needs a value",
                self.name
            ))
            .at(self.node.provenance)),
        }
    }
}

// ========================================================================
// Functions
// ========================================================================

/// Reads `value` as a `T`, the error pointing at the node it is about.
pub fn from_value<'de, T: Deserialize<'de>>(value: &'de Value) -> Result<T, Error> {
    T::deserialize(ValueDeserializer::new(value))
}

/// Visits an integer as the narrowest of `i64`, `u64`, and `i128` holding
/// it, the visitor checking it fits the type it reads.
fn visit_int<'de, V: Visitor<'de>>(
    value: &BigInt,
    visitor: V,
    node: ValueDeserializer<'de>,
) -> Result<V::Value, Error> {
    if let Ok(number) = i64::try_from(value) {
        return visitor.visit_i64(number);
    }
    if let Ok(number) = u64::try_from(value) {
        return visitor.visit_u64(number);
    }
    match i128::try_from(value) {
        Ok(number) => visitor.visit_i128(number),
        Err(_) => Err(node.mismatch("an integer that fits in 128 bits")),
    }
}

/// `value` as the nearest `f64`; `None` when it is beyond the range of
/// `f64`, or so small it would read as zero.
fn decimal_to_f64(value: &Decimal) -> Option<f64> {
    let number: f64 = value.to_string().parse().ok()?;
    let lost = !number.is_finite() || (number == 0.0 && *value.mantissa() != BigInt::ZERO);
    (!lost).then_some(number)
}

/// How an error names the kind of value it found.
fn describe(kind: &ValueKind) -> &'static str {
    match kind {
        ValueKind::Annotated(_) => "an annotated value",
        ValueKind::Bool(_) => "a boolean",
        ValueKind::Decimal(_) => "a decimal",
        ValueKind::Hole(_) => "a hole",
        ValueKind::Int(_) => "an integer",
        ValueKind::List(_) => "a list",
        ValueKind::Null => "null",
        ValueKind::Object(_) => "an object",
        ValueKind::Quantity(_) => "a quantity",
        ValueKind::String(_) => "a string",
        ValueKind::Symbol(_) => "a symbol",
        ValueKind::Template(_) => "a template",
        ValueKind::Typed(_) => "a typed value",
    }
}
