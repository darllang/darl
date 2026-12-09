//! `where` clauses as ranges: a clause that only compares one subject, `it`
//! or a residual's variable, with literals, joined by `and`, such as
//! `1 <= it <= 65535`, allows a range of values. Whether one range holds
//! another is decided without a solver, and so is a residual whose every
//! clause is such a range.

use std::cmp::Ordering;

use crate::schema::{BinaryOp, Expr, ExprKind, Reference, ReferenceBase};
use crate::value::{BigInt, Quantity, ValueKind};

use super::number::Number;
use super::residual::{BYTES_UNIT, NANOS_UNIT, Residual, Variable, VariableKind, Verdict};

// ========================================================================
// Data Structures
// ========================================================================

/// What a range's bounds count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    Bytes,
    Nanos,
    Number,
}

/// The values a clause allows; a missing bound is unbounded.
#[derive(Debug, Clone)]
pub struct Range {
    lower: Option<Bound>,
    pub measure: Measure,
    upper: Option<Bound>,
}

#[derive(Debug, Clone)]
struct Bound {
    is_inclusive: bool,
    value: Number,
}

// ========================================================================
// Entry Point
// ========================================================================

/// The range `predicate` allows `subject`, when it is only comparisons of
/// `subject` with number, duration, or size literals, joined by `and`.
pub fn range_of(predicate: &Expr, subject: &ExprKind) -> Option<Range> {
    let ExprKind::Binary(binary) = &predicate.kind else {
        return None;
    };
    if binary.op == BinaryOp::And {
        return range_of(&binary.lhs, subject)?.intersect(range_of(&binary.rhs, subject)?);
    }
    let (op, literal) = match (&binary.lhs.kind, &binary.rhs.kind) {
        (lhs, ExprKind::Literal(kind)) if lhs == subject => (binary.op, kind),
        (ExprKind::Literal(kind), rhs) if rhs == subject => (flipped(binary.op)?, kind),
        _ => return None,
    };
    let (measure, value) = magnitude(literal)?;
    let bound = |is_inclusive: bool| {
        Some(Bound {
            is_inclusive,
            value: value.clone(),
        })
    };
    let (lower, upper) = match op {
        BinaryOp::Eq => (bound(true), bound(true)),
        BinaryOp::Ge => (bound(true), None),
        BinaryOp::Gt => (bound(false), None),
        BinaryOp::Le => (None, bound(true)),
        BinaryOp::Lt => (None, bound(false)),
        BinaryOp::Add
        | BinaryOp::And
        | BinaryOp::Div
        | BinaryOp::Implies
        | BinaryOp::Matches
        | BinaryOp::Mul
        | BinaryOp::Ne
        | BinaryOp::Or
        | BinaryOp::Rem
        | BinaryOp::Sub => return None,
    };
    Some(Range {
        lower,
        measure,
        upper,
    })
}

/// Decides `residual` when each clause of its condition and constraints
/// compares one variable with literals: it holds when the range each
/// variable's constraints allow lies inside the range the condition asks of
/// it. `None` when it has another form, or no value near the bounds fails.
pub fn decide_by_bounds(residual: &Residual) -> Option<Verdict> {
    let subjects: Vec<ExprKind> = residual.variables.iter().map(variable_subject).collect();
    let allowed: Vec<Range> = residual
        .variables
        .iter()
        .zip(&subjects)
        .map(|(variable, subject)| {
            let range = variable.constraints.iter().try_fold(
                Range::every(measure_of(variable.kind)?),
                |range, constraint| range.intersect(range_of(constraint, subject)?),
            )?;
            Some(range.tightened(is_integral(variable.kind)))
        })
        .collect::<Option<_>>()?;
    // No binding meets the constraints, so none breaks the condition.
    if allowed.iter().any(Range::is_empty) {
        return Some(Verdict::Holds);
    }
    let mut required: Vec<Range> = allowed
        .iter()
        .map(|range| Range::every(range.measure))
        .collect();
    for clause in conjuncts(&residual.condition) {
        let (index, range) = subjects
            .iter()
            .enumerate()
            .find_map(|(index, subject)| Some((index, range_of(clause, subject)?)))?;
        required[index] = required[index].clone().intersect(range)?;
    }
    for ((variable, allowed), required) in residual.variables.iter().zip(&allowed).zip(required) {
        let is_integral = is_integral(variable.kind);
        let required = required.tightened(is_integral);
        if required.contains(allowed) {
            continue;
        }
        let witness = allowed.candidates(&required).into_iter().find(|value| {
            allowed.admits(value)
                && !required.admits(value)
                && (!is_integral || value.as_integer().is_some())
        })?;
        let text = witness_text(&witness, allowed.measure);
        return Some(Verdict::Fails(vec![(variable.hole.clone(), text)]));
    }
    Some(Verdict::Holds)
}

// ========================================================================
// Range
// ========================================================================

impl Range {
    /// Every value of `measure`; durations and sizes count up from zero.
    fn every(measure: Measure) -> Self {
        let lower = match measure {
            Measure::Bytes | Measure::Nanos => Some(Bound {
                is_inclusive: true,
                value: Number::from_int(BigInt::ZERO),
            }),
            Measure::Number => None,
        };
        Self {
            lower,
            measure,
            upper: None,
        }
    }

    /// Whether no value is in the range.
    fn is_empty(&self) -> bool {
        let (Some(lower), Some(upper)) = (&self.lower, &self.upper) else {
            return false;
        };
        match lower.value.compare(&upper.value) {
            Ordering::Greater => true,
            Ordering::Equal => !(lower.is_inclusive && upper.is_inclusive),
            Ordering::Less => false,
        }
    }

    /// For whole-number values, each strict whole bound as the inclusive
    /// one next to it, so `it > 1` reads as `it >= 2`.
    fn tightened(self, is_integral: bool) -> Self {
        if !is_integral {
            return self;
        }
        let step = Number::from_int(BigInt::from(1));
        let tighten = |bound: Option<Bound>,
                       next: fn(&Number, &Number) -> Result<Number, String>| {
            bound.map(
                |bound| match (bound.is_inclusive, bound.value.as_integer()) {
                    (false, Some(_)) => match next(&bound.value, &step) {
                        Ok(value) => Bound {
                            is_inclusive: true,
                            value,
                        },
                        Err(_) => bound,
                    },
                    (true, _) | (false, None) => bound,
                },
            )
        };
        Self {
            lower: tighten(self.lower, Number::add),
            measure: self.measure,
            upper: tighten(self.upper, Number::sub),
        }
    }

    /// The values both ranges allow; `None` when they count different things.
    pub fn intersect(self, other: Self) -> Option<Self> {
        if self.measure != other.measure {
            return None;
        }
        let lower = pick(self.lower, other.lower, Ordering::Greater);
        let upper = pick(self.upper, other.upper, Ordering::Less);
        Some(Self {
            lower,
            measure: self.measure,
            upper,
        })
    }

    /// Whether every value of `other` is in this range.
    pub fn contains(&self, other: &Self) -> bool {
        let lower_holds = match (&self.lower, &other.lower) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(bound), Some(theirs)) => match theirs.value.compare(&bound.value) {
                Ordering::Greater => true,
                Ordering::Equal => bound.is_inclusive || !theirs.is_inclusive,
                Ordering::Less => false,
            },
        };
        let upper_holds = match (&self.upper, &other.upper) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(bound), Some(theirs)) => match theirs.value.compare(&bound.value) {
                Ordering::Less => true,
                Ordering::Equal => bound.is_inclusive || !theirs.is_inclusive,
                Ordering::Greater => false,
            },
        };
        self.measure == other.measure && lower_holds && upper_holds
    }

    /// Whether `value` is in the range.
    pub fn admits(&self, value: &Number) -> bool {
        let above_lower = self.lower.as_ref().is_none_or(|bound| {
            let ordering = value.compare(&bound.value);
            ordering == Ordering::Greater || (bound.is_inclusive && ordering == Ordering::Equal)
        });
        let below_upper = self.upper.as_ref().is_none_or(|bound| {
            let ordering = value.compare(&bound.value);
            ordering == Ordering::Less || (bound.is_inclusive && ordering == Ordering::Equal)
        });
        above_lower && below_upper
    }

    /// Values near this range's bounds and `other`'s, for finding one that
    /// `other` allows and this range does not, or one inside a range.
    pub fn candidates(&self, other: &Self) -> Vec<Number> {
        let one = Number::from_int(BigInt::from(1));
        let mut values = Vec::new();
        for bound in [&self.lower, &self.upper, &other.lower, &other.upper]
            .into_iter()
            .flatten()
        {
            values.push(bound.value.clone());
            values.extend(bound.value.sub(&one).ok());
            values.extend(bound.value.add(&one).ok());
        }
        values.push(Number::from_int(BigInt::ZERO));
        values.push(one);
        values
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// The tighter of two bounds: the greater lower bound, or the lesser upper.
fn pick(a: Option<Bound>, b: Option<Bound>, tighter: Ordering) -> Option<Bound> {
    match (a, b) {
        (None, bound) | (bound, None) => bound,
        (Some(a), Some(b)) => Some(match a.value.compare(&b.value) {
            Ordering::Equal => Bound {
                is_inclusive: a.is_inclusive && b.is_inclusive,
                value: a.value,
            },
            ordering if ordering == tighter => a,
            _ => b,
        }),
    }
}

/// The variable as a residual's clauses read it: `v1`.
fn variable_subject(variable: &Variable) -> ExprKind {
    ExprKind::Reference(Reference {
        base: ReferenceBase::Record(0),
        fields: vec![variable.name.clone()],
    })
}

/// What a variable's values count, for the kinds ranges hold.
fn measure_of(kind: VariableKind) -> Option<Measure> {
    match kind {
        VariableKind::Decimal | VariableKind::Int => Some(Measure::Number),
        VariableKind::Duration => Some(Measure::Nanos),
        VariableKind::Size => Some(Measure::Bytes),
        VariableKind::Bool | VariableKind::String => None,
    }
}

/// Whether a kind's values are whole: integers, nanoseconds, and bytes.
fn is_integral(kind: VariableKind) -> bool {
    match kind {
        VariableKind::Duration | VariableKind::Int | VariableKind::Size => true,
        VariableKind::Bool | VariableKind::Decimal | VariableKind::String => false,
    }
}

/// The clauses `expr` joins with `and`.
fn conjuncts(expr: &Expr) -> Vec<&Expr> {
    if let ExprKind::Binary(binary) = &expr.kind
        && binary.op == BinaryOp::And
    {
        let mut clauses = conjuncts(&binary.lhs);
        clauses.extend(conjuncts(&binary.rhs));
        clauses
    } else {
        vec![expr]
    }
}

/// A value as Darl text: `0`, `1.5`, `120000000001ns`, `512B`.
fn witness_text(value: &Number, measure: Measure) -> String {
    let unit = match measure {
        Measure::Bytes => BYTES_UNIT,
        Measure::Nanos => NANOS_UNIT,
        Measure::Number => "",
    };
    match value.as_integer() {
        Some(int) => format!("{int}{unit}"),
        None => format!("{}{unit}", value.to_decimal()),
    }
}

/// `lit op it` as `it op' lit`.
fn flipped(op: BinaryOp) -> Option<BinaryOp> {
    Some(match op {
        BinaryOp::Eq => BinaryOp::Eq,
        BinaryOp::Ge => BinaryOp::Le,
        BinaryOp::Gt => BinaryOp::Lt,
        BinaryOp::Le => BinaryOp::Ge,
        BinaryOp::Lt => BinaryOp::Gt,
        BinaryOp::Add
        | BinaryOp::And
        | BinaryOp::Div
        | BinaryOp::Implies
        | BinaryOp::Matches
        | BinaryOp::Mul
        | BinaryOp::Ne
        | BinaryOp::Or
        | BinaryOp::Rem
        | BinaryOp::Sub => return None,
    })
}

/// A literal's exact magnitude: a number, or a duration or size.
fn magnitude(literal: &ValueKind) -> Option<(Measure, Number)> {
    match literal {
        ValueKind::Int(int) => Some((Measure::Number, Number::from_int(int.clone()))),
        ValueKind::Decimal(decimal) => Some((Measure::Number, Number::from_decimal(decimal))),
        ValueKind::Quantity(quantity) => quantity_magnitude(quantity),
        ValueKind::Annotated(_)
        | ValueKind::Bool(_)
        | ValueKind::Hole(_)
        | ValueKind::List(_)
        | ValueKind::Null
        | ValueKind::Object(_)
        | ValueKind::String(_)
        | ValueKind::Symbol(_)
        | ValueKind::Template(_)
        | ValueKind::Typed(_) => None,
    }
}

fn quantity_magnitude(quantity: &Quantity) -> Option<(Measure, Number)> {
    if let Some(duration) = quantity.to_duration() {
        let nanos = BigInt::from(duration.as_nanos());
        return Some((Measure::Nanos, Number::from_int(nanos)));
    }
    let size = quantity.to_size()?;
    Some((
        Measure::Bytes,
        Number::from_int(BigInt::from(size.as_bytes())),
    ))
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::syntax::{parse_predicate, parse_schema};
    use crate::value::{Format, Source, SourceMap};

    use super::*;

    fn range(predicate: &str) -> Option<Range> {
        let text = format!("x: Int where {predicate}");
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("s", Format::Darl, &*text));
        let schema = parse_schema(id, &text).unwrap();
        range_of(
            schema.root.fields["x"].predicate.as_ref().unwrap(),
            &ExprKind::It,
        )
    }

    #[test]
    fn test_range_of_reads_comparisons_of_it_with_literals() {
        let port = range("1 <= it <= 65535").unwrap();
        assert!(port.contains(&range("1024 <= it < 49152").unwrap()));
        assert!(!port.contains(&range("it >= 0").unwrap()));
        assert!(
            !range("it < 10")
                .unwrap()
                .contains(&range("it <= 10").unwrap())
        );
        assert!(
            range("it <= 10")
                .unwrap()
                .contains(&range("it < 10").unwrap())
        );
        assert!(
            range("it > 1s")
                .unwrap()
                .contains(&range("it >= 1m").unwrap())
        );
        assert!(range("it != 3").is_none());
        assert!(range("it > other").is_none());
        assert!(
            range("it > 1s && it < 5").is_none(),
            "durations and numbers do not mix"
        );
    }

    fn residual(condition: &str, variables: &[(VariableKind, &[&str])]) -> Residual {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("r", Format::Darl, ""));
        let predicate = |text: &str| parse_predicate(id, text).unwrap();
        Residual {
            condition: predicate(condition),
            variables: variables
                .iter()
                .enumerate()
                .map(|(index, (kind, constraints))| Variable {
                    constraints: constraints.iter().map(|text| predicate(text)).collect(),
                    hole: format!("H{}", index + 1),
                    kind: *kind,
                    name: format!("v{}", index + 1),
                })
                .collect(),
        }
    }

    fn fails(hole: &str, value: &str) -> Option<Verdict> {
        Some(Verdict::Fails(vec![(hole.to_owned(), value.to_owned())]))
    }

    #[test]
    fn test_decide_by_bounds_proves_or_breaks_ranges_of_each_kind() {
        use VariableKind::{Decimal, Duration, Int};
        let decide = |condition, variables| decide_by_bounds(&residual(condition, variables));
        assert_eq!(decide("8 <= v1", &[(Int, &[])]), fails("H1", "7"));
        assert_eq!(
            decide("1 <= v1 && v1 <= 10", &[(Int, &["v1 >= 2"])]),
            fails("H1", "11")
        );
        assert_eq!(
            decide("v1 >= 1", &[(Int, &["v1 > 0"])]),
            Some(Verdict::Holds),
            "a strict bound on an Int is the next whole number"
        );
        assert_eq!(
            decide("v1 >= 1", &[(Decimal, &["v1 > 0"])]),
            None,
            "no value near the bounds lies between 0 and 1"
        );
        assert_eq!(
            decide("v1 <= 2m", &[(Duration, &[])]),
            fails("H1", "120000000001ns")
        );
        assert_eq!(
            decide("v1 >= 0ns", &[(Duration, &[])]),
            Some(Verdict::Holds),
            "durations are never negative"
        );
        assert_eq!(
            decide("v1 == 3", &[(Int, &["v1 > 5 && v1 < 3"])]),
            Some(Verdict::Holds),
            "no binding meets the constraints"
        );
        assert_eq!(
            decide(
                "v1 >= 1 && v2 <= 10",
                &[(Int, &["v1 >= 1"]), (Int, &["v2 <= 5"])]
            ),
            Some(Verdict::Holds)
        );
        assert_eq!(
            decide("v1 >= 1 && v2 <= 10", &[(Int, &["v1 >= 1"]), (Int, &[])]),
            fails("H2", "11")
        );
        assert_eq!(decide("v1 <= v2", &[(Int, &[]), (Int, &[])]), None);
        assert_eq!(decide("v1 != 3", &[(Int, &[])]), None);
    }
}
