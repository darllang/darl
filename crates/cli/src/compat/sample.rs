//! Sample values: the smallest value a type accepts, with only the fields
//! it requires, from which a counterexample configuration is built and then
//! checked against both schemas.

use darl::schema::{BuiltinType, ExprKind, RecordType, Schema, TypeExpr, TypeKind};
use darl::sema::{Measure, Number, Range, range_of};
use darl::value::{
    Annotated, BigInt, Decimal, Format, Member, Object, Provenance, Quantity, RuleId, SourceId,
    Span, TypedKind, Value, ValueKind, is_bare_key,
};

// ========================================================================
// Constants
// ========================================================================

/// How deep samples go, so a type that requires itself has none.
const MAX_DEPTH: usize = 32;
/// A sample is written as Darl, rule N1.
const SAMPLE_RULE: RuleId = RuleId::new(Format::Darl, 1);
/// Duration units by nanoseconds, largest first, for writing samples.
const DURATION_UNITS: [(&str, u64); 7] = [
    ("d", 86_400_000_000_000),
    ("h", 3_600_000_000_000),
    ("m", 60_000_000_000),
    ("s", 1_000_000_000),
    ("ms", 1_000_000),
    ("us", 1_000),
    ("ns", 1),
];
/// Size units by bytes, largest first, for writing samples.
const SIZE_UNITS: [(&str, u64); 5] = [
    ("TiB", 1 << 40),
    ("GiB", 1 << 30),
    ("MiB", 1 << 20),
    ("KiB", 1 << 10),
    ("B", 1),
];

/// Text each typed kind's grammar reads, for a sample of that kind.
const TYPED_SAMPLES: [(TypedKind, &str); 10] = [
    (TypedKind::Cidr, "10.0.0.0/8"),
    (TypedKind::Date, "2000-01-01"),
    (TypedKind::DateTime, "2000-01-01T00:00:00Z"),
    (TypedKind::Duration, "1s"),
    (TypedKind::Infinity, "inf"),
    (TypedKind::Ipv4, "10.0.0.1"),
    (TypedKind::Ipv6, "::1"),
    (TypedKind::SemVer, "1.0.0"),
    (TypedKind::Size, "1B"),
    (TypedKind::Time, "00:00:00"),
];

// ========================================================================
// Data Structures
// ========================================================================

/// Builds samples for the types of one schema.
pub(super) struct Sampler<'a> {
    schema: &'a Schema,
    /// The source samples claim to be written in.
    source: SourceId,
}

// ========================================================================
// Sampler
// ========================================================================

impl<'a> Sampler<'a> {
    pub(super) fn new(schema: &'a Schema, source: SourceId) -> Self {
        Self { schema, source }
    }

    /// The smallest value `ty` accepts, when one is found.
    pub(super) fn sample(&self, ty: &TypeExpr) -> Option<Value> {
        self.sample_at(ty, 0)
    }

    /// A record with only the fields it requires.
    pub(super) fn sample_record(&self, record: &RecordType) -> Option<Value> {
        self.record_at(record, 0)
    }

    /// A value of `kind`, as samples are written.
    pub(super) fn value(&self, kind: ValueKind) -> Value {
        Value::new(
            kind,
            Provenance::new(self.source, Span::default(), SAMPLE_RULE),
        )
    }

    /// `record` with `key` set to `value`.
    pub(super) fn with_member(&self, record: Value, key: &str, value: Value) -> Value {
        let ValueKind::Object(object) = record.kind else {
            return record;
        };
        let key_provenance = value.provenance;
        let mut members: Vec<(String, Member)> = object
            .iter()
            .filter(|(name, _)| *name != key)
            .map(|(name, member)| (name.to_owned(), member.clone()))
            .collect();
        members.push((key.to_owned(), Member::new(key_provenance, value)));
        self.value(ValueKind::Object(members.into_iter().collect()))
    }

    /// The value a range bound gives, written as the range counts it.
    pub(super) fn number(
        &self,
        number: &Number,
        measure: Measure,
        is_integer: bool,
    ) -> Option<Value> {
        let kind = match measure {
            Measure::Number => match number.as_integer() {
                Some(int) => ValueKind::Int(int),
                None if is_integer => return None,
                None => ValueKind::Decimal(number.to_decimal()),
            },
            Measure::Bytes | Measure::Nanos => {
                let count = number.as_integer().filter(|count| *count >= BigInt::ZERO)?;
                let count: u64 = count.to_string().parse().ok()?;
                let units = if measure == Measure::Nanos {
                    &DURATION_UNITS[..]
                } else {
                    &SIZE_UNITS[..]
                };
                // The largest unit that writes the count exactly; zero takes the smallest.
                let (suffix, per_unit) = units
                    .iter()
                    .find(|(_, per_unit)| count != 0 && count.is_multiple_of(*per_unit))
                    .or(units.last())?;
                let text = format!("{}{suffix}", count / per_unit);
                ValueKind::Quantity(text.parse::<Quantity>().ok()?)
            }
        };
        Some(self.value(kind))
    }

    fn sample_at(&self, ty: &TypeExpr, depth: usize) -> Option<Value> {
        if depth > MAX_DEPTH {
            return None;
        }
        let next = depth + 1;
        match &ty.kind {
            TypeKind::Annotated(annotated) => {
                let inner = self.sample_at(&annotated.ty, next)?;
                let kind = ValueKind::Annotated(Annotated {
                    name: annotated.name.clone(),
                    value: Box::new(inner),
                });
                Some(self.value(kind))
            }
            TypeKind::Builtin(builtin) => self.builtin(*builtin),
            TypeKind::Enum(members) => members.first().map(|member| {
                let kind = if is_bare_key(member) {
                    ValueKind::Symbol(member.clone())
                } else {
                    ValueKind::String(member.clone())
                };
                self.value(kind)
            }),
            TypeKind::List(_) => Some(self.value(ValueKind::List(Vec::new()))),
            TypeKind::Map(_) => Some(self.value(ValueKind::Object(Object::default()))),
            TypeKind::Measure(measure) => {
                let unit = measure.units.keys().next()?;
                let kind = if unit.is_empty() {
                    ValueKind::Int(BigInt::ZERO)
                } else {
                    ValueKind::Quantity(format!("1{unit}").parse::<Quantity>().ok()?)
                };
                Some(self.value(kind))
            }
            TypeKind::Named(name) => self.sample_at(&self.schema.types.get(name)?.ty, next),
            TypeKind::Optional(inner) => self.sample_at(inner, next),
            TypeKind::Record(record) => self.record_at(record, next),
            TypeKind::Refined(refined) => {
                let base = self.sample_at(&refined.base, next)?;
                match range_of(&refined.predicate, &ExprKind::It) {
                    Some(range) => self.inside(&range, &refined.base).or(Some(base)),
                    None => Some(base),
                }
            }
            TypeKind::Union(alternatives) => alternatives
                .iter()
                .find_map(|alternative| self.sample_at(alternative, next)),
        }
    }

    fn record_at(&self, record: &RecordType, depth: usize) -> Option<Value> {
        let mut members = Vec::new();
        for (name, field) in &record.fields {
            let is_optional = matches!(field.ty.kind, TypeKind::Optional(_));
            if is_optional || field.default.is_some() {
                continue;
            }
            let mut value = self.sample_at(&field.ty, depth + 1)?;
            if let Some(range) = field
                .predicate
                .as_ref()
                .and_then(|predicate| range_of(predicate, &ExprKind::It))
            {
                value = self.inside(&range, &field.ty).unwrap_or(value);
            }
            members.push((name.clone(), Member::new(value.provenance, value)));
        }
        Some(self.value(ValueKind::Object(members.into_iter().collect())))
    }

    /// A value inside `range`, nearest zero, written for the base type.
    fn inside(&self, range: &Range, base: &TypeExpr) -> Option<Value> {
        let is_integer = !matches!(base.kind, TypeKind::Builtin(BuiltinType::Decimal));
        let mut candidates: Vec<Number> = range
            .candidates(range)
            .into_iter()
            .filter(|candidate| range.admits(candidate))
            .collect();
        candidates.sort_by(|a, b| a.magnitude().compare(&b.magnitude()));
        candidates
            .iter()
            .find_map(|candidate| self.number(candidate, range.measure, is_integer))
    }

    fn builtin(&self, builtin: BuiltinType) -> Option<Value> {
        let kind = match builtin {
            BuiltinType::Any | BuiltinType::Null => ValueKind::Null,
            BuiltinType::Bool => ValueKind::Bool(false),
            BuiltinType::Decimal => ValueKind::Decimal(Decimal::new(BigInt::ZERO, 0)),
            BuiltinType::Ident => ValueKind::Symbol("a".to_owned()),
            BuiltinType::Int => ValueKind::Int(BigInt::ZERO),
            BuiltinType::String => ValueKind::String(String::new()),
            BuiltinType::Typed(kind @ (TypedKind::Duration | TypedKind::Size)) => {
                let (_, text) = TYPED_SAMPLES.iter().find(|(sample, _)| *sample == kind)?;
                ValueKind::Quantity(text.parse::<Quantity>().ok()?)
            }
            BuiltinType::Typed(TypedKind::Measure) => ValueKind::Int(BigInt::ZERO),
            BuiltinType::Typed(kind) => {
                let (_, text) = TYPED_SAMPLES.iter().find(|(sample, _)| *sample == kind)?;
                ValueKind::String((*text).to_owned())
            }
        };
        Some(self.value(kind))
    }
}
