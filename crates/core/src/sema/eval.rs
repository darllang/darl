//! Predicate evaluation over a checked configuration. Every comparison is
//! exact, and every field a predicate reads is recorded so a violation can
//! show the values that caused it. A value not known yet, an unbound
//! parameter or hole, makes the result unknown unless the rest decides it,
//! as `false and x` is false whatever `x` is.

use std::cmp::Ordering;

use regex::Regex;

use crate::schema::MeasureType;
use crate::schema::{
    BinaryOp, EveryExpr, EveryStep, Expr, ExprKind, Function, QuantifiedExpr, Quantifier,
    Reference, ReferenceBase, UnaryOp,
};
use crate::value::{
    BigInt, Infinity, Magnitude, PathSegment, Quantity, Span, TemplatePart, TypedValue, Value,
    ValueKind,
};

use super::describe::describe_value;
use super::number::Number;
use super::units::{describe_units, read_quantity};

// ========================================================================
// Data Structures
// ========================================================================

/// What a predicate can see: the value being constrained, and for field
/// predicates the record holding it and the whole configuration.
pub(crate) struct Env<'a> {
    pub(crate) it: Option<&'a Value>,
    pub(crate) scope: Option<FieldScope<'a>>,
    /// The quantity units of `it`'s type, which give quantity literals
    /// compared with a measure their meaning.
    pub(crate) units: Option<&'a MeasureType>,
}

/// The surroundings of a field predicate; type predicates have none.
pub(crate) struct FieldScope<'a> {
    /// Paths whose values failed their type and are kept as written.
    pub(crate) failed: &'a [Vec<PathSegment>],
    pub(crate) record_path: &'a [PathSegment],
    pub(crate) root: &'a Value,
}

/// A predicate that could not be evaluated, such as one dividing by zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EvalError {
    pub(crate) message: String,
    pub(crate) span: Span,
}

pub(crate) struct Evaluator<'a> {
    /// The items `all`, `any`, and `count` bind, innermost last.
    bound: Vec<(String, Value)>,
    env: Env<'a>,
    /// Whether a field read failed its type, which makes the result meaningless.
    pub(crate) has_read_failed: bool,
    /// `name is value` for every field read, in reading order, without repeats.
    pub(crate) observations: Vec<String>,
    /// The known values read, by the name the predicate uses, without repeats.
    pub(crate) known: Vec<(String, Value)>,
}

/// Whether a predicate holds, or the parameters and holes that decide it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Truth {
    Known(bool),
    Unknown(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Operand {
    Absent,
    Bool(bool),
    Bytes(BigInt),
    /// Infinity, which orders beyond every number.
    Infinity(Infinity),
    Nanos(BigInt),
    Number(Number),
    /// A value only `==` and `!=` apply to, such as a date or an address.
    Other(ValueKind),
    /// A quantity whose meaning comes from what it is compared with.
    Quantity(Quantity),
    String(String),
    /// A value not known yet.
    Unknown(Unknown),
}

/// A value not known yet: the parameters and holes it waits for, and the
/// one it is, when it is a parameter or a hole itself rather than a value
/// built from one, such as a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unknown {
    pub(crate) name: Option<String>,
    pub(crate) needs: Vec<String>,
}

// ========================================================================
// Evaluator
// ========================================================================

impl<'a> Evaluator<'a> {
    pub(crate) fn new(env: Env<'a>) -> Self {
        Self {
            bound: Vec::new(),
            env,
            has_read_failed: false,
            known: Vec::new(),
            observations: Vec::new(),
        }
    }

    /// What the predicate sees.
    pub(crate) fn env(&self) -> &Env<'a> {
        &self.env
    }

    /// Whether the predicate holds; a missing field makes a comparison false.
    pub(crate) fn holds(&mut self, expr: &Expr) -> Result<Truth, EvalError> {
        let operand = self.eval(expr)?;
        truth(&operand, expr.span)
    }

    pub(crate) fn eval(&mut self, expr: &Expr) -> Result<Operand, EvalError> {
        let fail = |message: String| EvalError {
            message,
            span: expr.span,
        };
        match &expr.kind {
            // A schema is checked with its definitions expanded.
            ExprKind::Apply(apply) => Err(fail(format!("`{}` is not expanded", apply.name))),
            ExprKind::Binary(binary) => {
                self.eval_binary(binary.op, &binary.lhs, &binary.rhs, expr.span)
            }
            ExprKind::Call(call) => self.eval_call(call.function, &call.args[0]),
            ExprKind::It => Ok(self.env.it.map_or(Operand::Absent, operand_of)),
            ExprKind::Literal(kind) => Ok(operand_of_kind(kind)),
            ExprKind::Quantified(quantified) => self.eval_quantified(quantified),
            ExprKind::Reference(reference) => self.resolve(reference).map_err(fail),
            ExprKind::Every(every) => self.eval_every(every),
            ExprKind::Unary(unary) => {
                let operand = self.eval(&unary.operand)?;
                match unary.op {
                    UnaryOp::Neg => negate(operand).map_err(fail),
                    UnaryOp::Not => {
                        let negated = match truth(&operand, unary.operand.span)? {
                            Truth::Known(holds) => Truth::Known(!holds),
                            unknown @ Truth::Unknown(_) => unknown,
                        };
                        Ok(operand_of_truth(negated))
                    }
                }
            }
        }
    }

    /// Every value `every` reaches, gathered into one list; a base not known
    /// yet makes the whole list wait for it.
    fn eval_every(&mut self, every: &EveryExpr) -> Result<Operand, EvalError> {
        let mut values = match self.eval(&every.base)? {
            Operand::Unknown(unknown) => return Ok(unknown_of(unknown.needs)),
            Operand::Other(kind) => items_of(&kind),
            _ => Vec::new(),
        };
        for step in &every.steps {
            values = match step {
                EveryStep::Each => values
                    .iter()
                    .flat_map(|value| items_of(&value.kind))
                    .collect(),
                EveryStep::Field(name) => values
                    .iter()
                    .filter_map(|value| match &unannotated(value).kind {
                        ValueKind::Object(object) => {
                            object.get(name).map(|member| member.value.clone())
                        }
                        _ => None,
                    })
                    .collect(),
            };
        }
        Ok(Operand::Other(ValueKind::List(values)))
    }

    fn eval_binary(
        &mut self,
        op: BinaryOp,
        lhs: &Expr,
        rhs: &Expr,
        span: Span,
    ) -> Result<Operand, EvalError> {
        let fail = |message: String| EvalError { message, span };
        match op {
            BinaryOp::And => return Ok(operand_of_truth(self.both(lhs, rhs)?)),
            BinaryOp::Or => return Ok(operand_of_truth(self.either(lhs, rhs, false)?)),
            BinaryOp::Implies => return Ok(operand_of_truth(self.either(lhs, rhs, true)?)),
            BinaryOp::Add
            | BinaryOp::Div
            | BinaryOp::Eq
            | BinaryOp::Ge
            | BinaryOp::Gt
            | BinaryOp::Le
            | BinaryOp::Lt
            | BinaryOp::Matches
            | BinaryOp::Mul
            | BinaryOp::Ne
            | BinaryOp::Rem
            | BinaryOp::Sub => {}
        }
        let lhs = self.eval(lhs)?;
        let rhs = self.eval(rhs)?;
        if let Some(needs) = unknown_needs(&lhs, &rhs) {
            return Ok(unknown_of(needs));
        }
        if op == BinaryOp::Matches {
            return search(&lhs, &rhs).map(Operand::Bool).map_err(fail);
        }
        if lhs == Operand::Absent || rhs == Operand::Absent {
            let result = if op == BinaryOp::Eq {
                Operand::Bool(lhs == rhs)
            } else if op == BinaryOp::Ne {
                Operand::Bool(lhs != rhs)
            } else if is_comparison(op) {
                Operand::Bool(false)
            } else {
                Operand::Absent
            };
            return Ok(result);
        }
        let (lhs, rhs) = self.resolve_quantities(lhs, rhs).map_err(fail)?;
        if is_comparison(op) {
            let ordering = compare(&lhs, &rhs, op).map_err(fail)?;
            return Ok(Operand::Bool(comparison_holds(op, ordering)));
        }
        arithmetic(op, &lhs, &rhs).map_err(fail)
    }

    /// `lhs and rhs`: false as soon as either side is.
    fn both(&mut self, lhs: &Expr, rhs: &Expr) -> Result<Truth, EvalError> {
        let left = self.holds(lhs)?;
        if left == Truth::Known(false) {
            return Ok(left);
        }
        let right = self.holds(rhs)?;
        Ok(match (left, right) {
            (Truth::Known(_), right) => right,
            (left, Truth::Known(true)) => left,
            (Truth::Unknown(_), Truth::Known(false)) => Truth::Known(false),
            (Truth::Unknown(a), Truth::Unknown(b)) => Truth::Unknown(merge_needs(a, b)),
        })
    }

    /// `lhs or rhs`, or `lhs ==> rhs` when `negate_lhs`: true as soon as
    /// either side decides it.
    fn either(&mut self, lhs: &Expr, rhs: &Expr, negate_lhs: bool) -> Result<Truth, EvalError> {
        let left = match self.holds(lhs)? {
            Truth::Known(holds) => Truth::Known(holds != negate_lhs),
            unknown @ Truth::Unknown(_) => unknown,
        };
        if left == Truth::Known(true) {
            return Ok(left);
        }
        let right = self.holds(rhs)?;
        Ok(match (left, right) {
            (Truth::Known(_), right) => right,
            (left, Truth::Known(false)) => left,
            (Truth::Unknown(_), Truth::Known(true)) => Truth::Known(true),
            (Truth::Unknown(a), Truth::Unknown(b)) => Truth::Unknown(merge_needs(a, b)),
        })
    }

    fn eval_call(&mut self, function: Function, arg: &Expr) -> Result<Operand, EvalError> {
        let operand = self.eval(arg)?;
        match function {
            // A hole or parameter has a value once bound, so it is present.
            Function::Present => Ok(Operand::Bool(operand != Operand::Absent)),
            Function::Len => {
                let length = match &operand {
                    Operand::Absent => return Ok(operand),
                    Operand::Unknown(unknown) => return Ok(unknown_of(unknown.needs.clone())),
                    Operand::String(text) => text.chars().count(),
                    Operand::Other(ValueKind::List(items)) => items.len(),
                    Operand::Other(ValueKind::Object(object)) => object.iter().count(),
                    Operand::Bool(_)
                    | Operand::Bytes(_)
                    | Operand::Infinity(_)
                    | Operand::Nanos(_)
                    | Operand::Number(_)
                    | Operand::Other(_)
                    | Operand::Quantity(_) => {
                        return Err(EvalError {
                            message: "`len` needs a list, an object, or a string".to_owned(),
                            span: arg.span,
                        });
                    }
                };
                Ok(Operand::Number(Number::from_int(BigInt::from(length))))
            }
            Function::Max | Function::Min | Function::Sum => {
                aggregate(function, operand).map_err(|message| EvalError {
                    message,
                    span: arg.span,
                })
            }
        }
    }

    /// `all`, `any`, or `count` over the items of a list or the values of
    /// an object; a missing collection has none. `all` stops at the first
    /// item that fails and `any` at the first that holds, as `and` and `or` do.
    fn eval_quantified(&mut self, quantified: &QuantifiedExpr) -> Result<Operand, EvalError> {
        let name = quantified.quantifier.name();
        let items: Vec<Value> = match self.eval(&quantified.items)? {
            Operand::Absent => Vec::new(),
            Operand::Unknown(unknown) => return Ok(unknown_of(unknown.needs)),
            Operand::Other(ValueKind::List(items)) => items,
            Operand::Other(ValueKind::Object(object)) => object
                .iter()
                .map(|(_, member)| member.value.clone())
                .collect(),
            Operand::Bool(_)
            | Operand::Bytes(_)
            | Operand::Infinity(_)
            | Operand::Nanos(_)
            | Operand::Number(_)
            | Operand::Other(_)
            | Operand::Quantity(_)
            | Operand::String(_) => {
                return Err(EvalError {
                    message: format!("`{name}` needs a list or an object"),
                    span: quantified.items.span,
                });
            }
        };
        let mut holding: usize = 0;
        let mut needs = Vec::new();
        for item in items {
            self.bound.push((quantified.var.clone(), item));
            let truth = self.holds(&quantified.body);
            self.bound.pop();
            match (truth?, quantified.quantifier) {
                (Truth::Known(false), Quantifier::All) => return Ok(Operand::Bool(false)),
                (Truth::Known(true), Quantifier::Any) => return Ok(Operand::Bool(true)),
                (Truth::Known(true), _) => holding += 1,
                (Truth::Known(false), _) => {}
                (Truth::Unknown(more), _) => needs = merge_needs(needs, more),
            }
        }
        if !needs.is_empty() {
            return Ok(unknown_of(needs));
        }
        Ok(match quantified.quantifier {
            Quantifier::All => Operand::Bool(true),
            Quantifier::Any => Operand::Bool(false),
            Quantifier::Count => Operand::Number(Number::from_int(BigInt::from(holding))),
        })
    }

    /// Gives each raw quantity the meaning of the other side: a measure's
    /// units, a duration, or a size; with nothing to decide, the default units.
    fn resolve_quantities(&self, lhs: Operand, rhs: Operand) -> Result<(Operand, Operand), String> {
        let lhs_resolved = self.resolve_quantity(lhs.clone(), &rhs)?;
        let rhs_resolved = self.resolve_quantity(rhs, &lhs_resolved)?;
        Ok((lhs_resolved, rhs_resolved))
    }

    fn resolve_quantity(&self, operand: Operand, other: &Operand) -> Result<Operand, String> {
        let Operand::Quantity(quantity) = operand else {
            return Ok(operand);
        };
        let mismatch = |what: &str| format!("`{quantity}` cannot be read as {what}");
        match other {
            Operand::Nanos(_) => quantity
                .to_duration()
                .map(|duration| Operand::Nanos(BigInt::from(duration.as_nanos())))
                .ok_or_else(|| mismatch("a duration")),
            Operand::Bytes(_) => quantity
                .to_size()
                .map(|size| Operand::Bytes(BigInt::from(size.as_bytes())))
                .ok_or_else(|| mismatch("a size")),
            Operand::Number(_) | Operand::Infinity(_) => match self.env.units {
                Some(units) => read_quantity(units, &quantity)
                    .map(|measure| Operand::Number(Number::from_decimal(measure.magnitude())))
                    .ok_or_else(|| mismatch(&format!("a quantity in {}", describe_units(units)))),
                None => Ok(magnitude_operand(
                    quantity.magnitude(),
                    &ValueKind::Quantity(quantity),
                )),
            },
            Operand::Absent
            | Operand::Bool(_)
            | Operand::Other(_)
            | Operand::Quantity(_)
            | Operand::String(_)
            | Operand::Unknown(_) => Ok(magnitude_operand(
                quantity.magnitude(),
                &ValueKind::Quantity(quantity),
            )),
        }
    }

    /// Reads the value a reference names, recording what it saw. A bare
    /// name that the schema declares as a parameter reads the parameter.
    pub(crate) fn resolve(&mut self, reference: &Reference) -> Result<Operand, String> {
        let name = &reference.fields[0];
        let bound = self.bound.iter().rev().find(|(var, _)| var == name);
        if reference.base == ReferenceBase::Record(0)
            && let Some((_, item)) = bound
        {
            let value = reference.fields[1..].iter().try_fold(item, |value, field| {
                child(value, &PathSegment::Key(field.clone()))
            });
            return Ok(value.map_or(Operand::Absent, operand_of));
        }
        let Some(scope) = &self.env.scope else {
            return Err(
                "type predicates may only use `it`; move this check to a field `where`".to_owned(),
            );
        };
        let base: Vec<PathSegment> = match reference.base {
            ReferenceBase::Root => Vec::new(),
            ReferenceBase::Record(parents) => enclosing_path(scope.record_path, parents)
                .ok_or_else(|| "`parent` goes above the top of the configuration".to_owned())?,
        };
        let mut path = base;
        path.extend(reference.fields.iter().cloned().map(PathSegment::Key));
        let overlaps =
            |failed: &Vec<PathSegment>| path.starts_with(failed) || failed.starts_with(&path);
        if scope.failed.iter().any(overlaps) {
            self.has_read_failed = true;
        }
        let value = path
            .iter()
            .try_fold(scope.root, |value, segment| child(value, segment));
        self.observe(reference, value);
        Ok(value.map_or(Operand::Absent, operand_of))
    }

    fn observe(&mut self, reference: &Reference, value: Option<&Value>) {
        let name = reference.fields.join(".");
        let shown = value.map_or_else(|| "missing".to_owned(), describe_value);
        let observation = format!("`{name}` is {shown}");
        if !self.observations.contains(&observation) {
            self.observations.push(observation);
        }
        if let Some(value) = value
            && hole_names(&value.kind).is_empty()
            && !self.known.iter().any(|(seen, _)| *seen == name)
        {
            self.known.push((name, value.clone()));
        }
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// The path of the object `parents` levels above `record_path`, stepping
/// over list indexes.
fn enclosing_path(record_path: &[PathSegment], parents: usize) -> Option<Vec<PathSegment>> {
    let mut path = record_path.to_vec();
    for _ in 0..parents {
        while matches!(path.last(), Some(PathSegment::Index(_))) {
            path.pop();
        }
        path.pop()?;
    }
    Some(path)
}

fn child<'v>(value: &'v Value, segment: &PathSegment) -> Option<&'v Value> {
    match (&value.kind, segment) {
        (ValueKind::Object(object), PathSegment::Key(key)) => object.get(key).map(|m| &m.value),
        (ValueKind::List(items), PathSegment::Index(index)) => items.get(*index),
        _ => None,
    }
}

pub(crate) fn operand_of(value: &Value) -> Operand {
    operand_of_kind(&value.kind)
}

pub(crate) fn operand_of_kind(kind: &ValueKind) -> Operand {
    match kind {
        ValueKind::Bool(b) => Operand::Bool(*b),
        ValueKind::Decimal(decimal) => Operand::Number(Number::from_decimal(decimal)),
        ValueKind::Int(int) => Operand::Number(Number::from_int(int.clone())),
        ValueKind::Quantity(quantity) => Operand::Quantity(quantity.clone()),
        // A symbol equals the string that spells it.
        ValueKind::String(text) | ValueKind::Symbol(text) => Operand::String(text.clone()),
        ValueKind::Typed(TypedValue::Infinity(infinity)) => Operand::Infinity(*infinity),
        ValueKind::Typed(typed) => magnitude_operand(typed.magnitude(), kind),
        ValueKind::Hole(hole) => Operand::Unknown(Unknown {
            name: Some(hole.body()),
            needs: hole_names(kind),
        }),
        ValueKind::Template(_) => unknown_of(hole_names(kind)),
        // Equality only, once every hole inside is bound.
        ValueKind::Annotated(_) => match hole_names(kind) {
            needs if needs.is_empty() => Operand::Other(kind.clone()),
            needs => unknown_of(needs),
        },
        ValueKind::List(_) | ValueKind::Null | ValueKind::Object(_) => Operand::Other(kind.clone()),
    }
}

/// The items of a list, or the values of an object, through any
/// annotation; nothing for any other value.
fn items_of(kind: &ValueKind) -> Vec<Value> {
    match kind {
        ValueKind::Annotated(annotated) => items_of(&annotated.value.kind),
        ValueKind::List(items) => items.clone(),
        ValueKind::Object(object) => object
            .iter()
            .map(|(_, member)| member.value.clone())
            .collect(),
        _ => Vec::new(),
    }
}

/// The value `value` marks, through any annotation.
fn unannotated(value: &Value) -> &Value {
    match &value.kind {
        ValueKind::Annotated(annotated) => unannotated(&annotated.value),
        _ => value,
    }
}

/// The holes a value waits for, as written without `${}`: `PORT`, `root.a.b`.
pub(crate) fn hole_names(kind: &ValueKind) -> Vec<String> {
    let names = match kind {
        ValueKind::Hole(hole) => vec![hole.body()],
        ValueKind::Annotated(annotated) => return hole_names(&annotated.value.kind),
        ValueKind::Template(template) => template
            .parts()
            .iter()
            .filter_map(|part| match part {
                TemplatePart::Hole(hole) => Some(hole.body()),
                TemplatePart::Text(_) => None,
            })
            .collect(),
        ValueKind::Bool(_)
        | ValueKind::Decimal(_)
        | ValueKind::Int(_)
        | ValueKind::List(_)
        | ValueKind::Null
        | ValueKind::Object(_)
        | ValueKind::Quantity(_)
        | ValueKind::String(_)
        | ValueKind::Symbol(_)
        | ValueKind::Typed(_) => Vec::new(),
    };
    merge_needs(names, Vec::new())
}

/// Both lists in one, sorted, without repeats.
fn merge_needs(mut a: Vec<String>, b: Vec<String>) -> Vec<String> {
    a.extend(b);
    a.sort();
    a.dedup();
    a
}

/// What two operands wait for together, if either is unknown.
fn unknown_needs(lhs: &Operand, rhs: &Operand) -> Option<Vec<String>> {
    match (lhs, rhs) {
        (Operand::Unknown(a), Operand::Unknown(b)) => {
            Some(merge_needs(a.needs.clone(), b.needs.clone()))
        }
        (Operand::Unknown(unknown), _) | (_, Operand::Unknown(unknown)) => {
            Some(unknown.needs.clone())
        }
        _ => None,
    }
}

fn operand_of_truth(truth: Truth) -> Operand {
    match truth {
        Truth::Known(holds) => Operand::Bool(holds),
        Truth::Unknown(needs) => unknown_of(needs),
    }
}

/// A value built from unknowns, waiting for `needs`.
fn unknown_of(needs: Vec<String>) -> Operand {
    Operand::Unknown(Unknown { name: None, needs })
}

/// Values with a magnitude order by it; the rest only support `==` and `!=`.
pub(crate) fn magnitude_operand(magnitude: Option<Magnitude>, kind: &ValueKind) -> Operand {
    match magnitude {
        Some(Magnitude::Bytes(bytes)) => Operand::Bytes(BigInt::from(bytes)),
        Some(Magnitude::Nanos(nanos)) => Operand::Nanos(BigInt::from(nanos)),
        Some(Magnitude::Number(decimal)) => Operand::Number(Number::from_decimal(&decimal)),
        None => Operand::Other(kind.clone()),
    }
}

fn truth(operand: &Operand, span: Span) -> Result<Truth, EvalError> {
    match operand {
        Operand::Bool(b) => Ok(Truth::Known(*b)),
        Operand::Absent => Ok(Truth::Known(false)),
        Operand::Unknown(unknown) => Ok(Truth::Unknown(unknown.needs.clone())),
        Operand::Bytes(_)
        | Operand::Infinity(_)
        | Operand::Nanos(_)
        | Operand::Number(_)
        | Operand::Other(_)
        | Operand::Quantity(_)
        | Operand::String(_) => Err(EvalError {
            message: "expected a true or false condition".to_owned(),
            span,
        }),
    }
}

fn negate(operand: Operand) -> Result<Operand, String> {
    match operand {
        Operand::Absent => Ok(operand),
        Operand::Unknown(unknown) => Ok(unknown_of(unknown.needs)),
        Operand::Bytes(bytes) => Ok(Operand::Bytes(-bytes)),
        Operand::Nanos(nanos) => Ok(Operand::Nanos(-nanos)),
        Operand::Number(number) => Ok(Operand::Number(number.neg())),
        Operand::Infinity(infinity) => Ok(Operand::Infinity(infinity.negated())),
        Operand::Bool(_) | Operand::Other(_) | Operand::Quantity(_) | Operand::String(_) => {
            Err("`-` needs a number, a duration, or a size".to_owned())
        }
    }
}

fn is_comparison(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::Eq | BinaryOp::Ge | BinaryOp::Gt | BinaryOp::Le | BinaryOp::Lt | BinaryOp::Ne
    )
}

fn comparison_holds(op: BinaryOp, ordering: Ordering) -> bool {
    match op {
        BinaryOp::Eq => ordering == Ordering::Equal,
        BinaryOp::Ge => ordering != Ordering::Less,
        BinaryOp::Gt => ordering == Ordering::Greater,
        BinaryOp::Le => ordering != Ordering::Greater,
        BinaryOp::Lt => ordering == Ordering::Less,
        BinaryOp::Ne => ordering != Ordering::Equal,
        BinaryOp::Add
        | BinaryOp::And
        | BinaryOp::Div
        | BinaryOp::Implies
        | BinaryOp::Matches
        | BinaryOp::Mul
        | BinaryOp::Or
        | BinaryOp::Rem
        | BinaryOp::Sub => false,
    }
}

/// `sum`, `min`, or `max` of a list of numbers, durations, or sizes. A
/// missing list has no items: its sum is 0, and its least and greatest
/// items are missing.
fn aggregate(function: Function, list: Operand) -> Result<Operand, String> {
    let name = function.name();
    let items = match list {
        Operand::Absent => Vec::new(),
        Operand::Unknown(unknown) => return Ok(unknown_of(unknown.needs)),
        Operand::Other(ValueKind::List(items)) => items,
        Operand::Bool(_)
        | Operand::Bytes(_)
        | Operand::Infinity(_)
        | Operand::Nanos(_)
        | Operand::Number(_)
        | Operand::Other(_)
        | Operand::Quantity(_)
        | Operand::String(_) => return Err(format!("`{name}` needs a list")),
    };
    let mut operands = Vec::new();
    let mut needs = Vec::new();
    for item in &items {
        match operand_of(item) {
            Operand::Unknown(unknown) => needs = merge_needs(needs, unknown.needs),
            Operand::Quantity(quantity) => {
                let kind = ValueKind::Quantity(quantity.clone());
                operands.push(magnitude_operand(quantity.magnitude(), &kind));
            }
            operand @ (Operand::Bytes(_)
            | Operand::Infinity(_)
            | Operand::Nanos(_)
            | Operand::Number(_)) => {
                operands.push(operand);
            }
            Operand::Absent | Operand::Bool(_) | Operand::Other(_) | Operand::String(_) => {
                return Err(format!("`{name}` needs numbers, durations, or sizes"));
            }
        }
    }
    if !needs.is_empty() {
        return Ok(unknown_of(needs));
    }
    let mut operands = operands.into_iter();
    let Some(first) = operands.next() else {
        return Ok(match function {
            Function::Sum => Operand::Number(Number::from_int(BigInt::ZERO)),
            Function::Len | Function::Max | Function::Min | Function::Present => Operand::Absent,
        });
    };
    operands.try_fold(first, |total, item| match function {
        Function::Sum => arithmetic(BinaryOp::Add, &total, &item),
        Function::Len | Function::Max | Function::Min | Function::Present => {
            let ordering = compare(&item, &total, BinaryOp::Lt)?;
            let is_better = if function == Function::Max {
                ordering == Ordering::Greater
            } else {
                ordering == Ordering::Less
            };
            Ok(if is_better { item } else { total })
        }
    })
}

/// `text =~ pattern`: whether the pattern is found in the text; a
/// missing text matches nothing.
fn search(text: &Operand, pattern: &Operand) -> Result<bool, String> {
    match (text, pattern) {
        (Operand::Absent, _) => Ok(false),
        (Operand::String(text), Operand::String(pattern)) => Regex::new(pattern)
            .map(|regex| regex.is_match(text))
            .map_err(|error| format!("not a regular expression: {error}")),
        _ => Err("`=~` needs a string to search and a pattern string".to_owned()),
    }
}

/// Orders two operands of the same kind; `==` and `!=` also accept values
/// that have no order, comparing them for equality.
fn compare(lhs: &Operand, rhs: &Operand, op: BinaryOp) -> Result<Ordering, String> {
    let is_equality = matches!(op, BinaryOp::Eq | BinaryOp::Ne);
    let null = Operand::Other(ValueKind::Null);
    if is_equality && (*lhs == null || *rhs == null) {
        return Ok(if lhs == rhs {
            Ordering::Equal
        } else {
            Ordering::Less
        });
    }
    if let Some((a, b)) = typed_pair(lhs, rhs)? {
        return match a.cmp_ordered(&b) {
            Some(ordering) => Ok(ordering),
            None if is_equality => Ok(if a == b {
                Ordering::Equal
            } else {
                Ordering::Less
            }),
            None => Err(format!(
                "`{}` cannot order {} values",
                op.text(),
                a.kind().name()
            )),
        };
    }
    match (lhs, rhs) {
        (Operand::Number(a), Operand::Number(b)) => Ok(a.compare(b)),
        (Operand::Infinity(a), Operand::Infinity(b)) => Ok(a.cmp(b)),
        (Operand::Infinity(infinity), Operand::Number(_)) => Ok(beyond(*infinity)),
        (Operand::Number(_), Operand::Infinity(infinity)) => Ok(beyond(*infinity).reverse()),
        (Operand::Nanos(a), Operand::Nanos(b)) | (Operand::Bytes(a), Operand::Bytes(b)) => {
            Ok(a.cmp(b))
        }
        (Operand::String(a), Operand::String(b)) => Ok(a.cmp(b)),
        (Operand::Bool(a), Operand::Bool(b)) if is_equality => Ok(a.cmp(b)),
        (Operand::Other(a), Operand::Other(b)) if is_equality => Ok(if a.same_data(b) {
            Ordering::Equal
        } else {
            Ordering::Less
        }),
        _ => Err(format!(
            "cannot compare {} with {} using `{}`",
            kind_name(lhs),
            kind_name(rhs),
            op.text()
        )),
    }
}

/// Two typed values of one kind to compare, a string literal read as the
/// other side's kind; `None` unless one side is a typed value without a
/// magnitude, such as a date.
fn typed_pair(lhs: &Operand, rhs: &Operand) -> Result<Option<(TypedValue, TypedValue)>, String> {
    let read = |typed: &TypedValue, text: &str| {
        let kind = typed.kind();
        TypedValue::parse(kind, text)
            .ok_or_else(|| format!("{} is not a {}", quote(text), kind.name()))
    };
    Ok(match (lhs, rhs) {
        (Operand::Other(ValueKind::Typed(a)), Operand::Other(ValueKind::Typed(b))) => {
            (a.kind() == b.kind()).then(|| (a.clone(), b.clone()))
        }
        (Operand::Other(ValueKind::Typed(a)), Operand::String(text)) => {
            Some((a.clone(), read(a, text)?))
        }
        (Operand::String(text), Operand::Other(ValueKind::Typed(b))) => {
            Some((read(b, text)?, b.clone()))
        }
        _ => None,
    })
}

fn quote(text: &str) -> String {
    format!("\"{text}\"")
}

fn arithmetic(op: BinaryOp, lhs: &Operand, rhs: &Operand) -> Result<Operand, String> {
    let unsupported = || {
        format!(
            "cannot apply `{}` to {} and {}",
            op.text(),
            kind_name(lhs),
            kind_name(rhs)
        )
    };
    match (lhs, rhs) {
        (Operand::Infinity(_), Operand::Infinity(_) | Operand::Number(_))
        | (Operand::Number(_), Operand::Infinity(_)) => infinite_arithmetic(op, lhs, rhs),
        (Operand::Number(a), Operand::Number(b)) => {
            let number = match op {
                BinaryOp::Add => a.add(b),
                BinaryOp::Div => a.div(b),
                BinaryOp::Mul => a.mul(b),
                BinaryOp::Rem => a.rem(b),
                BinaryOp::Sub => a.sub(b),
                _ => Err(unsupported()),
            }?;
            Ok(Operand::Number(number))
        }
        (Operand::Nanos(a), Operand::Nanos(b)) => match op {
            BinaryOp::Add => Ok(Operand::Nanos(a + b)),
            BinaryOp::Sub => Ok(Operand::Nanos(a - b)),
            _ => Err(unsupported()),
        },
        (Operand::Bytes(a), Operand::Bytes(b)) => match op {
            BinaryOp::Add => Ok(Operand::Bytes(a + b)),
            BinaryOp::Sub => Ok(Operand::Bytes(a - b)),
            _ => Err(unsupported()),
        },
        (Operand::Nanos(quantity) | Operand::Bytes(quantity), Operand::Number(factor))
        | (Operand::Number(factor), Operand::Nanos(quantity) | Operand::Bytes(quantity))
            if op == BinaryOp::Mul =>
        {
            let factor = factor.as_integer().ok_or_else(unsupported)?;
            let product = quantity * factor;
            Ok(
                if matches!(lhs, Operand::Nanos(_)) || matches!(rhs, Operand::Nanos(_)) {
                    Operand::Nanos(product)
                } else {
                    Operand::Bytes(product)
                },
            )
        }
        _ => Err(unsupported()),
    }
}

/// `+`, `-`, and `*` with an infinity, by the usual signs; a result with
/// no defined value, such as `inf - inf` or `0 * inf`, and `/` and `%` with
/// an infinity, are errors.
fn infinite_arithmetic(op: BinaryOp, lhs: &Operand, rhs: &Operand) -> Result<Operand, String> {
    let undefined = || {
        format!(
            "`{}` of {} and {} has no defined value",
            op.text(),
            kind_name(lhs),
            kind_name(rhs)
        )
    };
    let sign = |operand: &Operand| match operand {
        Operand::Infinity(Infinity::Negative) => Ordering::Less,
        Operand::Infinity(Infinity::Positive) => Ordering::Greater,
        Operand::Number(number) => number.compare(&Number::from_int(BigInt::ZERO)),
        _ => Ordering::Equal,
    };
    let infinity_of = |sign: Ordering| match sign {
        Ordering::Less => Ok(Operand::Infinity(Infinity::Negative)),
        Ordering::Greater => Ok(Operand::Infinity(Infinity::Positive)),
        Ordering::Equal => Err(undefined()),
    };
    let rhs_sign = match op {
        BinaryOp::Sub => sign(rhs).reverse(),
        _ => sign(rhs),
    };
    match op {
        BinaryOp::Add | BinaryOp::Sub => match (lhs, rhs) {
            (Operand::Infinity(_), Operand::Infinity(_)) if sign(lhs) != rhs_sign => {
                Err(undefined())
            }
            (Operand::Infinity(_), _) => infinity_of(sign(lhs)),
            _ => infinity_of(rhs_sign),
        },
        BinaryOp::Mul => infinity_of(match (sign(lhs), sign(rhs)) {
            (Ordering::Equal, _) | (_, Ordering::Equal) => Ordering::Equal,
            (a, b) if a == b => Ordering::Greater,
            _ => Ordering::Less,
        }),
        _ => Err(undefined()),
    }
}

/// How an infinity orders against any number: below it or above it.
fn beyond(infinity: Infinity) -> Ordering {
    match infinity {
        Infinity::Negative => Ordering::Less,
        Infinity::Positive => Ordering::Greater,
    }
}

fn kind_name(operand: &Operand) -> &'static str {
    match operand {
        Operand::Absent => "a missing value",
        Operand::Bool(_) => "a boolean",
        Operand::Bytes(_) => "a size",
        Operand::Infinity(_) => "infinity",
        Operand::Nanos(_) => "a duration",
        Operand::Number(_) => "a number",
        Operand::Other(_) => "a value without an order",
        Operand::Quantity(_) => "a quantity",
        Operand::String(_) => "a string",
        Operand::Unknown(_) => "a value not known yet",
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::syntax::parse_schema;
    use crate::value::{Format, Source, SourceMap};

    use super::*;

    /// Evaluates `src` as the predicate of field `x`, with `it` bound to `it`.
    fn eval(src: &str, it: &str) -> Result<Truth, EvalError> {
        let mut sources = SourceMap::new();
        let schema_text = format!("x: Any where {src}");
        let schema_id = sources.add(Source::new("s", Format::Darl, &*schema_text));
        let schema = parse_schema(schema_id, &schema_text).unwrap();
        let data_text = format!("x = {it}\nflag = true\nlimits {{ max = 10 }}\nnodes = ${{NODES}}");
        let data_id = sources.add(Source::new("d", Format::Darl, &*data_text));
        let document = crate::syntax::parse(data_id, &data_text).unwrap();
        let root = document.into_value();
        let ValueKind::Object(object) = &root.kind else {
            unreachable!()
        };
        let it = object.get("x").map(|member| &member.value);
        let env = Env {
            it,
            scope: Some(FieldScope {
                failed: &[],
                record_path: &[],
                root: &root,
            }),
            units: None,
        };
        let predicate = schema.root.fields["x"].predicate.clone().unwrap();
        Evaluator::new(env).holds(&predicate)
    }

    #[test]
    fn test_holds_compares_exactly_across_kinds_of_number() {
        assert_eq!(eval("it == 1.0", "1"), Ok(Truth::Known(true)));
        assert_eq!(eval("it + 0.2 == 0.3", "0.1"), Ok(Truth::Known(true)));
        assert_eq!(eval("1 <= it <= 65535", "70000"), Ok(Truth::Known(false)));
        assert_eq!(eval("it % 64 == 0", "4096"), Ok(Truth::Known(true)));
    }

    #[test]
    fn test_holds_normalizes_durations_and_sizes() {
        assert_eq!(eval("it > 90s", "2m"), Ok(Truth::Known(true)));
        assert_eq!(eval("it == 1024B * 4", "4KiB"), Ok(Truth::Known(true)));
        assert_eq!(eval("it + 1s < 1m", "59s"), Ok(Truth::Known(false)));
    }

    #[test]
    fn test_holds_compares_anything_with_null_for_equality() {
        assert_eq!(eval("it == null", "1"), Ok(Truth::Known(false)));
        assert_eq!(eval("it != null", "\"a\""), Ok(Truth::Known(true)));
        assert_eq!(eval("it == null", "null"), Ok(Truth::Known(true)));
        assert!(eval("it > null", "1").is_err());
    }

    #[test]
    fn test_holds_quantifies_over_items_and_values() {
        let holds = |src: &str, it: &str| eval(src, it).unwrap();
        assert_eq!(
            holds("all(p in it: p > 1024)", "[2048, 4096]"),
            Truth::Known(true)
        );
        assert_eq!(
            holds("all(p in it: p > 1024)", "[80, 4096]"),
            Truth::Known(false)
        );
        assert_eq!(
            holds("any(p in it: p > 1024)", "[80, 4096]"),
            Truth::Known(true)
        );
        assert_eq!(
            holds("count(p in it: p > 100) == 1", "[80, 4096]"),
            Truth::Known(true)
        );
        assert_eq!(holds("all(v in limits: v > 5)", "1"), Truth::Known(true));
        assert_eq!(
            holds("all(p in it: p > 0) && !any(p in it: p > 0)", "[]"),
            Truth::Known(true)
        );
        assert_eq!(
            holds("all(flag in it: flag > 0)", "[1]"),
            Truth::Known(true),
            "the item shadows the field"
        );
        assert_eq!(
            holds("all(p in it: p > 1)", "[${A}, 0]"),
            Truth::Known(false)
        );
        assert_eq!(
            holds("all(p in it: p > 1)", "[${A}, 5]"),
            Truth::Unknown(vec!["A".to_owned()])
        );
    }

    #[test]
    fn test_holds_aggregates_numbers_durations_and_sizes() {
        let holds = |src: &str, it: &str| eval(src, it).unwrap();
        assert_eq!(
            holds(
                "sum(it) == 10 && min(it) == 1 && max(it) == 4",
                "[3, 1, 4, 2]"
            ),
            Truth::Known(true)
        );
        assert_eq!(
            holds("sum(it) == 90s && max(it) == 1m", "[30s, 1m]"),
            Truth::Known(true)
        );
        assert_eq!(
            holds("sum(it) == 0 && !present(max(it))", "[]"),
            Truth::Known(true)
        );
        assert!(eval("sum(it) > 0", "[1, \"a\"]").is_err());
    }

    #[test]
    fn test_holds_searches_strings_with_patterns() {
        assert_eq!(
            eval(r#"it =~ r"^v\d+""#, "\"v12-rc\""),
            Ok(Truth::Known(true))
        );
        assert_eq!(
            eval(r#"it =~ r"\d$""#, "\"v12-rc\""),
            Ok(Truth::Known(false))
        );
        assert_eq!(eval(r#"nothing =~ "a""#, "1"), Ok(Truth::Known(false)));
        assert!(
            eval(r#"it =~ "a""#, "1").is_err(),
            "a number is not searched"
        );
    }

    #[test]
    fn test_holds_treats_missing_fields_as_false_in_comparisons() {
        assert_eq!(eval("nothing > 1", "1"), Ok(Truth::Known(false)));
        assert_eq!(eval("!present(nothing)", "1"), Ok(Truth::Known(true)));
        assert_eq!(eval("flag ==> it > 0", "1"), Ok(Truth::Known(true)));
        assert_eq!(eval("limits.max >= it", "11"), Ok(Truth::Known(false)));
    }

    #[test]
    fn test_holds_leaves_a_hole_unknown() {
        let unknown = || Ok(Truth::Unknown(vec!["NODES".to_owned()]));
        assert_eq!(eval("nodes > 1", "1"), unknown());
        assert_eq!(eval("it * nodes == 8 && it > 0", "1"), unknown());
    }

    #[test]
    fn test_holds_decides_around_unknown_values_when_it_can() {
        assert_eq!(eval("it > 5 && nodes > 1", "1"), Ok(Truth::Known(false)));
        assert_eq!(eval("it < 5 || nodes > 1", "1"), Ok(Truth::Known(true)));
        assert_eq!(eval("it > 5 ==> nodes > 1", "1"), Ok(Truth::Known(true)));
        assert_eq!(eval("present(nodes)", "1"), Ok(Truth::Known(true)));
        let unknown = Ok(Truth::Unknown(vec!["NODES".to_owned()]));
        assert_eq!(eval("!(nodes > 1) || it > 5", "1"), unknown);
    }

    #[test]
    fn test_holds_reports_predicates_it_cannot_evaluate() {
        assert!(eval("it / 0 == 1", "1").is_err());
        assert!(eval("it < \"a\"", "1").is_err());
        assert!(eval("it", "1").is_err());
        assert!(eval("it + 1s > 0", "1").is_err());
    }

    #[test]
    fn test_infinity_orders_beyond_every_number() {
        for holds in [
            "inf > 10000000000000000000000",
            "-inf < -10000000000000000000000",
            "inf == inf && -inf != inf",
            "-inf < inf",
        ] {
            assert_eq!(eval(holds, "1"), Ok(Truth::Known(true)), "{holds}");
        }
    }

    #[test]
    fn test_infinity_arithmetic_follows_signs_and_refuses_undefined_results() {
        for holds in [
            "inf + 1 == inf",
            "1 - inf == -inf",
            "-2 * inf == -inf",
            "inf * inf == inf",
            "inf - -inf == inf",
        ] {
            assert_eq!(eval(holds, "1"), Ok(Truth::Known(true)), "{holds}");
        }
        for undefined in [
            "inf - inf == 0",
            "0 * inf == 0",
            "1 / inf == 0",
            "inf % 2 == 0",
        ] {
            assert!(eval(undefined, "1").is_err(), "{undefined}");
        }
    }

    #[test]
    fn test_every_item_reads_into_each_skips_missing_keys_and_flattens() {
        let items = "[{ port = 1 }, { name = \"a\" }, { port = 3 }]";
        for holds in [
            "all(p in it[*].port: p > 0)",
            "len(it[*].port) == 2",
            "sum(it[*].port) == 4",
        ] {
            assert_eq!(eval(holds, items), Ok(Truth::Known(true)), "{holds}");
        }
        let nested = "[{ ports = [1, 2] }, { ports = [3] }]";
        assert_eq!(
            eval("sum(it[*].ports[*]) == 6", nested),
            Ok(Truth::Known(true))
        );
        assert_eq!(
            eval("len(it[*].ports) == 2", nested),
            Ok(Truth::Known(true))
        );
        assert_eq!(eval("len(it[*].port) == 0", "5"), Ok(Truth::Known(true)));
    }
}
