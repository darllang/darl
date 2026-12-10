//! Closed predicate expressions as SMT-LIB terms: a residual reads only
//! its variables and literals, so each variable becomes its constant and
//! each literal its value.

use std::collections::HashMap;

use crate::schema::{BinaryOp, CallExpr, Expr, ExprKind, Function, UnaryOp};
use crate::value::{BigInt, Quantity, ValueKind};

use super::super::eval::{Operand, magnitude_operand, operand_of_kind};
use super::super::number::Number;
use super::terms::{Smt, Sort, Term, int_literal, int_literal_value, real_literal, string_literal};

// ========================================================================
// Data Structures
// ========================================================================

pub(super) struct ExprEncoder<'q> {
    /// Each variable's constant, by the name the residual gives it.
    pub(super) variables: &'q HashMap<String, Smt>,
}

// ========================================================================
// ExprEncoder
// ========================================================================

impl ExprEncoder<'_> {
    /// `expr` as an SMT-LIB condition.
    pub(super) fn condition(&self, expr: &Expr) -> Result<String, String> {
        let term = self.term(expr)?;
        truth(&term)
    }

    fn term(&self, expr: &Expr) -> Result<Term, String> {
        match &expr.kind {
            ExprKind::Apply(apply) => Err(format!("`{}` is not expanded", apply.name)),
            ExprKind::Binary(binary) => self.binary(binary.op, &binary.lhs, &binary.rhs),
            ExprKind::Call(call) => self.call(call),
            ExprKind::Every(_) | ExprKind::It | ExprKind::Quantified(_) => {
                Err("a residual reads only its variables and literals".to_owned())
            }
            ExprKind::Literal(kind) => self.operand_term(operand_of_kind(kind)),
            ExprKind::Reference(reference) => {
                let variable = match reference.fields.as_slice() {
                    [name] => self.variables.get(name),
                    _ => None,
                };
                variable.map(|smt| Term::Smt(smt.clone())).ok_or_else(|| {
                    format!(
                        "`{}` is not a variable of the residual",
                        reference.fields.join(".")
                    )
                })
            }
            ExprKind::Unary(unary) => {
                let operand = self.term(&unary.operand)?;
                match unary.op {
                    UnaryOp::Neg => negate(operand),
                    UnaryOp::Not => Ok(Term::Smt(Smt::condition(format!(
                        "(not {})",
                        truth(&operand)?
                    )))),
                }
            }
        }
    }

    fn operand_term(&self, operand: Operand) -> Result<Term, String> {
        Ok(match operand {
            Operand::Absent => Term::Absent,
            Operand::Bool(b) => Term::Smt(Smt::condition(b.to_string())),
            Operand::Bytes(bytes) => Term::Smt(Smt::new(Sort::Bytes, int_literal(&bytes))),
            Operand::Infinity(_) => {
                return Err("it reads infinity, which SMT-LIB has no number for".to_owned());
            }
            Operand::Nanos(nanos) => Term::Smt(Smt::new(Sort::Nanos, int_literal(&nanos))),
            Operand::Number(number) => Term::Smt(number_term(&number)),
            Operand::Other(kind) => Term::Other(kind),
            Operand::Quantity(quantity) => Term::Quantity(quantity),
            Operand::String(text) => Term::Smt(Smt::new(Sort::String, string_literal(&text)?)),
            Operand::Unknown(_) => {
                return Err("a residual's literals hold no holes".to_owned());
            }
        })
    }

    // --------------------------------------------------------------
    // Operators
    // --------------------------------------------------------------

    fn binary(&self, op: BinaryOp, lhs: &Expr, rhs: &Expr) -> Result<Term, String> {
        let connective = match op {
            BinaryOp::And => Some("and"),
            BinaryOp::Implies => Some("=>"),
            BinaryOp::Or => Some("or"),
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
            | BinaryOp::Sub => None,
        };
        if let Some(connective) = connective {
            let lhs = self.condition(lhs)?;
            let rhs = self.condition(rhs)?;
            return Ok(Term::Smt(Smt::condition(format!(
                "({connective} {lhs} {rhs})"
            ))));
        }
        if op == BinaryOp::Matches {
            return Err("`=~` has no SMT-LIB form yet".to_owned());
        }
        let lhs = self.term(lhs)?;
        let rhs = self.term(rhs)?;
        if matches!(lhs, Term::Absent) || matches!(rhs, Term::Absent) {
            return Ok(absent_result(op, &lhs, &rhs));
        }
        let lhs = self.resolve_quantity(lhs, &rhs)?;
        let rhs = self.resolve_quantity(rhs, &lhs)?;
        if is_comparison(op) {
            return compare(op, &lhs, &rhs).map(|text| Term::Smt(Smt::condition(text)));
        }
        arithmetic(op, &lhs, &rhs).map(Term::Smt)
    }

    fn call(&self, call: &CallExpr) -> Result<Term, String> {
        match call.function {
            Function::Present => {
                let is_present = !matches!(self.term(&call.args[0])?, Term::Absent);
                Ok(Term::Smt(Smt::condition(is_present.to_string())))
            }
            Function::Max | Function::Min | Function::Sum => Err(format!(
                "`{}` over values not known yet has no SMT-LIB form",
                call.function
            )),
            Function::Len => match self.term(&call.args[0])? {
                Term::Absent => Ok(Term::Absent),
                Term::Smt(Smt {
                    sort: Sort::String,
                    text,
                }) => Ok(Term::Smt(Smt::new(Sort::Int, format!("(str.len {text})")))),
                Term::Other(ValueKind::List(items)) => Ok(count_term(items.len())),
                Term::Other(ValueKind::Object(object)) => Ok(count_term(object.iter().count())),
                Term::Other(_) | Term::Quantity(_) | Term::Smt(_) => {
                    Err("`len` needs a list, an object, or a string".to_owned())
                }
            },
        }
    }

    /// Gives a quantity literal the meaning of the other side: a duration,
    /// a size, or else its default units. A residual has already written a
    /// quantity of a schema's own units as a number.
    fn resolve_quantity(&self, term: Term, other: &Term) -> Result<Term, String> {
        let Term::Quantity(quantity) = term else {
            return Ok(term);
        };
        let mismatch = |what: &str| format!("`{quantity}` cannot be read as {what}");
        let sort = match other {
            Term::Smt(smt) => Some(smt.sort),
            Term::Absent | Term::Other(_) | Term::Quantity(_) => None,
        };
        match sort {
            Some(Sort::Nanos) => {
                let duration = quantity
                    .to_duration()
                    .ok_or_else(|| mismatch("a duration"))?;
                let nanos = BigInt::from(duration.as_nanos());
                Ok(Term::Smt(Smt::new(Sort::Nanos, int_literal(&nanos))))
            }
            Some(Sort::Bytes) => {
                let size = quantity.to_size().ok_or_else(|| mismatch("a size"))?;
                let bytes = BigInt::from(size.as_bytes());
                Ok(Term::Smt(Smt::new(Sort::Bytes, int_literal(&bytes))))
            }
            Some(Sort::Bool | Sort::Int | Sort::Real | Sort::String) | None => {
                self.default_units(&quantity)
            }
        }
    }

    fn default_units(&self, quantity: &Quantity) -> Result<Term, String> {
        let kind = ValueKind::Quantity(quantity.clone());
        self.operand_term(magnitude_operand(quantity.magnitude(), &kind))
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// A term as a condition: a missing value is false.
fn truth(term: &Term) -> Result<String, String> {
    match term {
        Term::Absent => Ok(false.to_string()),
        Term::Smt(Smt {
            sort: Sort::Bool,
            text,
        }) => Ok(text.clone()),
        Term::Other(_) | Term::Quantity(_) | Term::Smt(_) => {
            Err("expected a true or false condition".to_owned())
        }
    }
}

fn number_term(number: &Number) -> Smt {
    match number.as_integer() {
        Some(int) => Smt::new(Sort::Int, int_literal(&int)),
        None => Smt::new(Sort::Real, real_literal(&number.to_decimal())),
    }
}

fn count_term(count: usize) -> Term {
    Term::Smt(Smt::new(Sort::Int, int_literal(&BigInt::from(count))))
}

/// A missing value equals only another missing value, makes every ordering
/// false, and stays missing through arithmetic.
fn absent_result(op: BinaryOp, lhs: &Term, rhs: &Term) -> Term {
    let both_absent = matches!((lhs, rhs), (Term::Absent, Term::Absent));
    let holds = match op {
        BinaryOp::Eq => both_absent,
        BinaryOp::Ne => !both_absent,
        _ if is_comparison(op) => false,
        _ => return Term::Absent,
    };
    Term::Smt(Smt::condition(holds.to_string()))
}

fn negate(term: Term) -> Result<Term, String> {
    match term {
        Term::Absent => Ok(Term::Absent),
        Term::Smt(smt) if smt.sort != Sort::Bool && smt.sort != Sort::String => {
            Ok(Term::Smt(Smt::new(smt.sort, format!("(- {})", smt.text))))
        }
        Term::Other(_) | Term::Quantity(_) | Term::Smt(_) => {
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

/// Numbers compare across Int and Real; durations, sizes, strings, and
/// booleans only with their own kind.
fn compare(op: BinaryOp, lhs: &Term, rhs: &Term) -> Result<String, String> {
    let is_equality = matches!(op, BinaryOp::Eq | BinaryOp::Ne);
    let (Term::Smt(a), Term::Smt(b)) = (lhs, rhs) else {
        if let (Term::Other(a), Term::Other(b)) = (lhs, rhs)
            && is_equality
        {
            return Ok((a.same_data(b) == (op == BinaryOp::Eq)).to_string());
        }
        // A constant is a value, so it is never `null`.
        if let (Term::Other(ValueKind::Null), Term::Smt(_))
        | (Term::Smt(_), Term::Other(ValueKind::Null)) = (lhs, rhs)
            && is_equality
        {
            return Ok((op == BinaryOp::Ne).to_string());
        }
        return Err(format!("`{}` cannot compare these values", op.text()));
    };
    let (a, b) = coerce(a, b);
    let is_ordered = match (a.sort, b.sort) {
        (Sort::Int | Sort::Real, Sort::Int | Sort::Real)
        | (Sort::Nanos, Sort::Nanos)
        | (Sort::Bytes, Sort::Bytes) => true,
        (Sort::String, Sort::String) => {
            return Ok(match op {
                BinaryOp::Lt => format!("(str.< {} {})", a.text, b.text),
                BinaryOp::Le => format!("(str.<= {} {})", a.text, b.text),
                BinaryOp::Gt => format!("(str.< {} {})", b.text, a.text),
                BinaryOp::Ge => format!("(str.<= {} {})", b.text, a.text),
                _ => equality(op, &a.text, &b.text),
            });
        }
        (Sort::Bool, Sort::Bool) => false,
        _ => return Err(format!("`{}` cannot compare these values", op.text())),
    };
    if is_equality {
        return Ok(equality(op, &a.text, &b.text));
    }
    if !is_ordered {
        return Err(format!("`{}` cannot order booleans", op.text()));
    }
    Ok(format!("({} {} {})", op.text(), a.text, b.text))
}

fn equality(op: BinaryOp, lhs: &str, rhs: &str) -> String {
    let equal = format!("(= {lhs} {rhs})");
    if op == BinaryOp::Eq {
        equal
    } else {
        format!("(not {equal})")
    }
}

/// Both sides as Reals when one is.
fn coerce(a: &Smt, b: &Smt) -> (Smt, Smt) {
    let to_real = |smt: &Smt| Smt::new(Sort::Real, format!("(to_real {})", smt.text));
    match (a.sort, b.sort) {
        (Sort::Int, Sort::Real) => (to_real(a), b.clone()),
        (Sort::Real, Sort::Int) => (a.clone(), to_real(b)),
        _ => (a.clone(), b.clone()),
    }
}

/// `+`, `-`, and `*` on numbers; `+` and `-` on durations and sizes, which
/// `*` scales by an integer; `/` and `%` on integers, by a known divisor.
fn arithmetic(op: BinaryOp, lhs: &Term, rhs: &Term) -> Result<Smt, String> {
    let unsupported = || format!("`{}` does not apply to these values", op.text());
    let (Term::Smt(a), Term::Smt(b)) = (lhs, rhs) else {
        return Err(unsupported());
    };
    let symbol = match op {
        BinaryOp::Add => "+",
        BinaryOp::Mul => "*",
        BinaryOp::Sub => "-",
        BinaryOp::Div | BinaryOp::Rem => return truncating(op, a, b),
        _ => return Err(unsupported()),
    };
    let sort = match (a.sort, b.sort) {
        (Sort::Int, Sort::Int) => Sort::Int,
        (Sort::Int | Sort::Real, Sort::Int | Sort::Real) => Sort::Real,
        (Sort::Nanos, Sort::Nanos) | (Sort::Bytes, Sort::Bytes) if op != BinaryOp::Mul => a.sort,
        (Sort::Nanos | Sort::Bytes, Sort::Int) if op == BinaryOp::Mul => a.sort,
        (Sort::Int, Sort::Nanos | Sort::Bytes) if op == BinaryOp::Mul => b.sort,
        _ => return Err(unsupported()),
    };
    let (a, b) = coerce(a, b);
    Ok(Smt::new(sort, format!("({symbol} {} {})", a.text, b.text)))
}

/// `/` and `%` truncate toward zero, which SMT-LIB's `div` and `mod` do
/// not, so the quotient is built from the divisor's magnitude.
fn truncating(op: BinaryOp, a: &Smt, b: &Smt) -> Result<Smt, String> {
    if (a.sort, b.sort) != (Sort::Int, Sort::Int) {
        return Err(format!("`{}` needs integer operands", op.text()));
    }
    let divisor = int_literal_value(&b.text)
        .ok_or_else(|| format!("`{}` needs a divisor known before binding", op.text()))?;
    if divisor == BigInt::ZERO {
        return Err("division by zero".to_owned());
    }
    let magnitude = if divisor < BigInt::ZERO {
        -&divisor
    } else {
        divisor.clone()
    };
    let magnitude = int_literal(&magnitude);
    let dividend = &a.text;
    let toward_zero = format!(
        "(ite (>= {dividend} 0) (div {dividend} {magnitude}) (- (div (- {dividend}) {magnitude})))"
    );
    let quotient = if divisor < BigInt::ZERO {
        format!("(- {toward_zero})")
    } else {
        toward_zero
    };
    let text = if op == BinaryOp::Div {
        quotient
    } else {
        format!("(- {dividend} (* {} {quotient}))", b.text)
    };
    Ok(Smt::new(Sort::Int, text))
}
