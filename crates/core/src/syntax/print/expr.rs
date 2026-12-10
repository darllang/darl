//! Predicate expressions back to schema text, with parentheses only where
//! precedence needs them.

use crate::schema::{BinaryOp, EveryStep, Expr, ExprKind, Reference, ReferenceBase, UnaryOp};
use crate::value::{TypedValue, ValueKind, is_identifier};

use super::{quote_string, render_scalar, render_template};

// ========================================================================
// Constants
// ========================================================================

/// Binding strength of a comparison.
const COMPARISON_PRECEDENCE: u8 = 5;
/// Binding strength of an expression that is not an operator application.
const ATOM_PRECEDENCE: u8 = 9;
const NEG_PRECEDENCE: u8 = 8;

// ========================================================================
// Data Structures
// ========================================================================

/// A chained comparison: `operands[i] ops[i] operands[i + 1]` for each `i`.
struct Chain<'a> {
    operands: Vec<&'a Expr>,
    ops: Vec<BinaryOp>,
}

// ========================================================================
// Printing
// ========================================================================

/// `expr` as schema text, with parentheses only where precedence needs them.
pub fn print_expr(expr: &Expr) -> String {
    if let Some(chain) = comparison_chain(expr).filter(|chain| chain.ops.len() > 1) {
        return print_chain(&chain);
    }
    match &expr.kind {
        ExprKind::Binary(binary) => {
            let own = precedence(expr);
            let (lhs_min, rhs_min) = match binary.op {
                BinaryOp::Implies => (own + 1, own),
                BinaryOp::Eq
                | BinaryOp::Ge
                | BinaryOp::Gt
                | BinaryOp::Le
                | BinaryOp::Lt
                | BinaryOp::Matches
                | BinaryOp::Ne => (own + 1, own + 1),
                BinaryOp::Add
                | BinaryOp::And
                | BinaryOp::Div
                | BinaryOp::Mul
                | BinaryOp::Or
                | BinaryOp::Rem
                | BinaryOp::Sub => (own, own + 1),
            };
            format!(
                "{} {} {}",
                print_operand(&binary.lhs, lhs_min),
                binary.op.text(),
                print_operand(&binary.rhs, rhs_min)
            )
        }
        ExprKind::Apply(apply) => {
            let args: Vec<String> = apply.args.iter().map(print_expr).collect();
            format!("{}({})", apply.name, args.join(", "))
        }
        ExprKind::Call(call) => {
            let args: Vec<String> = call.args.iter().map(print_expr).collect();
            format!("{}({})", call.function, args.join(", "))
        }
        ExprKind::It => "it".to_owned(),
        ExprKind::Literal(kind) => print_literal(kind),
        ExprKind::Quantified(quantified) => format!(
            "{}({} in {}: {})",
            quantified.quantifier.name(),
            quantified.var,
            print_expr(&quantified.items),
            print_expr(&quantified.body)
        ),
        ExprKind::Reference(reference) => print_reference(reference),
        ExprKind::Every(every) => {
            let mut out = format!("{}[*]", print_expr(&every.base));
            for step in &every.steps {
                match step {
                    EveryStep::Each => out.push_str("[*]"),
                    EveryStep::Field(field) if is_identifier(field) => {
                        out.push_str(&format!(".{field}"));
                    }
                    EveryStep::Field(field) => out.push_str(&format!(".{}", quote_string(field))),
                }
            }
            out
        }
        ExprKind::Unary(unary) => match unary.op {
            UnaryOp::Not => format!("!{}", print_operand(&unary.operand, NEG_PRECEDENCE)),
            UnaryOp::Neg => {
                let operand = print_operand(&unary.operand, NEG_PRECEDENCE);
                let gap = if operand.starts_with('-') { " " } else { "" };
                format!("-{gap}{operand}")
            }
        },
    }
}

/// `a < b <= c`, as written.
fn print_chain(chain: &Chain<'_>) -> String {
    let mut out = print_operand(chain.operands[0], COMPARISON_PRECEDENCE + 1);
    for (op, operand) in chain.ops.iter().zip(&chain.operands[1..]) {
        let operand = print_operand(operand, COMPARISON_PRECEDENCE + 1);
        out.push_str(&format!(" {} {operand}", op.text()));
    }
    out
}

/// The comparisons in `expr` when it reads as a chain: the parser expands
/// `a < b <= c` into `a < b and b <= c` with the very same `b`, span and
/// all, which a written `and` of two comparisons never has.
fn comparison_chain(expr: &Expr) -> Option<Chain<'_>> {
    let ExprKind::Binary(binary) = &expr.kind else {
        return None;
    };
    if is_comparison(binary.op) {
        return Some(Chain {
            operands: vec![&binary.lhs, &binary.rhs],
            ops: vec![binary.op],
        });
    }
    if binary.op != BinaryOp::And {
        return None;
    }
    let mut chain = comparison_chain(&binary.lhs)?;
    let ExprKind::Binary(last) = &binary.rhs.kind else {
        return None;
    };
    if !is_comparison(last.op) || **chain.operands.last()? != *last.lhs {
        return None;
    }
    chain.operands.push(&last.rhs);
    chain.ops.push(last.op);
    Some(chain)
}

fn is_comparison(op: BinaryOp) -> bool {
    match op {
        BinaryOp::Eq | BinaryOp::Ge | BinaryOp::Gt | BinaryOp::Le | BinaryOp::Lt | BinaryOp::Ne => {
            true
        }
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

fn print_operand(expr: &Expr, min_precedence: u8) -> String {
    let text = print_expr(expr);
    if precedence(expr) < min_precedence {
        format!("({text})")
    } else {
        text
    }
}

/// How tightly an expression binds, loosest first: `==>`, `||`, `&&`,
/// comparisons and `=~`, sums, products, unary `-` and `!`, then atoms.
fn precedence(expr: &Expr) -> u8 {
    match &expr.kind {
        ExprKind::Binary(binary) => match binary.op {
            BinaryOp::Implies => 1,
            BinaryOp::Or => 2,
            BinaryOp::And => 3,
            BinaryOp::Eq
            | BinaryOp::Ge
            | BinaryOp::Gt
            | BinaryOp::Le
            | BinaryOp::Lt
            | BinaryOp::Matches
            | BinaryOp::Ne => COMPARISON_PRECEDENCE,
            BinaryOp::Add | BinaryOp::Sub => 6,
            BinaryOp::Div | BinaryOp::Mul | BinaryOp::Rem => 7,
        },
        ExprKind::Unary(unary) => match unary.op {
            UnaryOp::Neg => NEG_PRECEDENCE,
            UnaryOp::Not => NEG_PRECEDENCE,
        },
        ExprKind::Apply(_)
        | ExprKind::Call(_)
        | ExprKind::Every(_)
        | ExprKind::It
        | ExprKind::Literal(_)
        | ExprKind::Quantified(_)
        | ExprKind::Reference(_) => ATOM_PRECEDENCE,
    }
}

/// Strings are always quoted, since a bare word in a predicate is a reference.
fn print_literal(kind: &ValueKind) -> String {
    match kind {
        // A symbol equals the string that spells it, and a bare word here is a name.
        ValueKind::String(text) | ValueKind::Symbol(text) => quote_string(text),
        ValueKind::Template(template) => render_template(template),
        ValueKind::Typed(typed) if typed.kind().is_quantity() => typed.to_string(),
        // Written as the name `inf`; `-inf` is its negation.
        ValueKind::Typed(TypedValue::Infinity(infinity)) => infinity.to_string(),
        ValueKind::Typed(typed) => quote_string(&typed.to_string()),
        ValueKind::Bool(_)
        | ValueKind::Decimal(_)
        | ValueKind::Hole(_)
        | ValueKind::Int(_)
        | ValueKind::Null
        | ValueKind::Quantity(_) => render_scalar(kind),
        ValueKind::Annotated(_) | ValueKind::List(_) | ValueKind::Object(_) => {
            unreachable!("predicate literals are scalars")
        }
    }
}

fn print_reference(reference: &Reference) -> String {
    let mut segments: Vec<String> = match reference.base {
        ReferenceBase::Root => vec!["root".to_owned()],
        ReferenceBase::Record(parents) => vec!["parent".to_owned(); parents],
    };
    segments.extend(reference.fields.iter().map(|field| {
        if is_identifier(field) {
            field.clone()
        } else {
            quote_string(field)
        }
    }));
    segments.join(".")
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::syntax::parse_schema;
    use crate::value::{Format, Source, SourceMap};

    use super::*;

    #[test]
    fn test_print_expr_keeps_only_the_parentheses_precedence_needs() {
        let cases = [
            (
                "it == tensor * pipeline * data",
                "it == tensor * pipeline * data",
            ),
            (
                "(a + b) * c > 0 && !(x || y)",
                "(a + b) * c > 0 && !(x || y)",
            ),
            ("a - (b - c) == 1", "a - (b - c) == 1"),
            ("(a ==> b) ==> c", "(a ==> b) ==> c"),
            ("1 <= it <= 65535", "1 <= it <= 65535"),
            ("1 <= it && it <= 65535", "1 <= it && it <= 65535"),
            ("- -it > parent.root_x", "- -it > parent.root_x"),
            (
                r#"root."max-port" >= len(it) && it != "a\"b""#,
                r#"root.max-port >= len(it) && it != "a\"b""#,
            ),
            (r#"root."a b" == 1"#, r#"root."a b" == 1"#),
            ("timeout > 30s", "timeout > 30s"),
        ];
        let mut sources = SourceMap::new();
        for (src, expected) in cases {
            let text = format!("x: Any where {src}");
            let id = sources.add(Source::new("s", Format::Darl, &*text));
            let schema = parse_schema(id, &text).unwrap_or_else(|e| panic!("{src}: {e}"));
            let printed = print_expr(schema.root.fields["x"].predicate.as_ref().unwrap());
            assert_eq!(printed, expected, "`{src}`");
        }
    }
}
