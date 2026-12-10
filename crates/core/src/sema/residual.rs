//! Residual constraints: what is left of a constraint once every known
//! value is written in. Each parameter or hole not bound yet is a variable,
//! `v1`, `v2`, with the kind of value it holds and the constraints its
//! declared types put on it, so the residual is closed: it can be printed,
//! read back with `parse_predicate`, and decided by a tool that has neither
//! the configuration nor the schema, such as a prover.

use std::collections::HashMap;

use indexmap::IndexMap;

use crate::schema::{
    BinaryExpr, BinaryOp, BuiltinType, CallExpr, Expr, ExprKind, Function, MeasureType, Reference,
    ReferenceBase, Schema, TypeExpr, TypeKind, UnaryExpr, UnaryOp, VisitExpr, walk_expr,
};
use crate::value::{Quantity, Span, TypedKind, TypedValue, ValueKind};

use super::eval::{Env, Evaluator, Operand, Unknown};
use super::units::read_quantity;

// ========================================================================
// Constants
// ========================================================================

/// The prefix of a variable's name, as in `v1`.
const VARIABLE_PREFIX: &str = "v";
/// The name a refinement comparison gives the value both refinements read.
const IT_HOLE: &str = "it";
pub(super) const NANOS_UNIT: &str = "ns";
pub(super) const BYTES_UNIT: &str = "B";

// ========================================================================
// Data Structures
// ========================================================================

/// A constraint with every known value written in: it holds once each
/// variable is bound, and decides nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Residual {
    /// The constraint, reading only variables and literals.
    pub condition: Expr,
    /// The variables `condition` reads, in the order it first reads them.
    pub variables: Vec<Variable>,
}

/// A parameter or hole a residual waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variable {
    /// What its declared types say about it, each reading only this
    /// variable and literals.
    pub constraints: Vec<Expr>,
    /// The parameter or hole as the configuration writes it: `gpus`,
    /// `PORT`, `root.a.b`; `it` for the value two refinements compare.
    pub hole: String,
    pub kind: VariableKind,
    /// As the residual names it: `v1`.
    pub name: String,
}

/// What deciding a residual found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// A binding that breaks the constraint: each hole's name and its
    /// value as Darl text, such as `("T", "120000000001ns")`.
    Fails(Vec<(String, String)>),
    /// The constraint holds for every binding.
    Holds,
    /// No answer, and why.
    Unknown(String),
}

/// The kind of value a variable holds. Durations count nanoseconds and
/// sizes bytes; a quantity of a schema's own units counts its base unit,
/// as a Decimal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableKind {
    Bool,
    Decimal,
    Duration,
    Int,
    Size,
    String,
}

/// Builds residuals of one schema's constraints.
pub(crate) struct ResidualBuilder<'a> {
    /// Every declared type of each parameter or hole, by name.
    hole_types: HashMap<String, Vec<&'a TypeExpr>>,
    schema: &'a Schema,
    /// Each parameter or hole read so far, with its variable's name.
    variables: IndexMap<String, String>,
}

/// What a part of a constraint is once known values are written in: a
/// missing value, or an expression.
enum Part {
    Absent,
    Expr(Expr),
}

/// Writes known values into one expression.
struct Residualizer<'e, 'v, 'b, 'a> {
    builder: &'b mut ResidualBuilder<'a>,
    evaluator: &'e mut Evaluator<'v>,
    /// The variable `it` stands for, in a type's own constraint.
    it: Option<Expr>,
}

/// Whether an expression reads `it`.
struct ReadsIt(bool);

// ========================================================================
// VariableKind
// ========================================================================

impl VariableKind {
    const ALL: [Self; 6] = [
        Self::Bool,
        Self::Decimal,
        Self::Duration,
        Self::Int,
        Self::Size,
        Self::String,
    ];

    /// The kind as residuals name it: `Int`, `Duration`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Bool => "Bool",
            Self::Decimal => "Decimal",
            Self::Duration => "Duration",
            Self::Int => "Int",
            Self::Size => "Size",
            Self::String => "String",
        }
    }

    /// The kind [`VariableKind::name`] names, if any.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

// ========================================================================
// ResidualBuilder
// ========================================================================

impl<'a> ResidualBuilder<'a> {
    pub(crate) fn new(schema: &'a Schema, hole_types: HashMap<String, Vec<&'a TypeExpr>>) -> Self {
        Self {
            hole_types,
            schema,
            variables: IndexMap::new(),
        }
    }

    /// `predicate`, read by `evaluator`, as a residual; the error says why
    /// it has none.
    pub(crate) fn build(
        mut self,
        evaluator: &mut Evaluator<'_>,
        predicate: &Expr,
    ) -> Result<Residual, String> {
        let condition = Residualizer {
            builder: &mut self,
            evaluator,
            it: None,
        }
        .condition(predicate)?;
        self.finish(condition)
    }

    /// The residual of `condition`, once each variable read is given its
    /// kind and constraints.
    fn finish(self, condition: Expr) -> Result<Residual, String> {
        let variables = self
            .variables
            .iter()
            .map(|(hole, name)| self.variable(hole, name))
            .collect::<Result<_, String>>()?;
        Ok(Residual {
            condition,
            variables,
        })
    }

    /// The variable for `hole`, with what its declared types say.
    fn variable(&self, hole: &str, name: &str) -> Result<Variable, String> {
        let types = self
            .hole_types
            .get(hole)
            .filter(|types| !types.is_empty())
            .ok_or_else(|| format!("`{hole}` has no declared type"))?;
        let mut kinds = types.iter().map(|ty| self.kind_of(ty));
        let kind = kinds.next().expect("a variable has a type")?;
        if kinds.any(|other| other.as_ref() != Ok(&kind)) {
            return Err(format!("`{hole}` has types of different kinds"));
        }
        let variable = reference_to(name, Span::default());
        let mut constraints = Vec::new();
        for ty in types {
            self.constrain(ty, &variable, &mut constraints)?;
        }
        Ok(Variable {
            constraints,
            hole: hole.to_owned(),
            kind,
            name: name.to_owned(),
        })
    }

    /// The variable for the parameter or hole `hole`, named on first read.
    fn name_of(&mut self, hole: &str) -> String {
        let next = format!("{VARIABLE_PREFIX}{}", self.variables.len() + 1);
        self.variables
            .entry(hole.to_owned())
            .or_insert(next)
            .clone()
    }

    fn resolve(&self, name: &str) -> Result<&'a TypeExpr, String> {
        self.schema
            .types
            .get(name)
            .map(|decl| &decl.ty)
            .ok_or_else(|| format!("the type `{name}` is not declared"))
    }

    // --------------------------------------------------------------
    // Types
    // --------------------------------------------------------------

    /// The kind of value `ty` holds, when a residual can hold it.
    fn kind_of(&self, ty: &TypeExpr) -> Result<VariableKind, String> {
        let none = |what: &str| Err(format!("{what} has no residual form"));
        match &ty.kind {
            TypeKind::Builtin(builtin) => match builtin {
                BuiltinType::Bool => Ok(VariableKind::Bool),
                BuiltinType::Decimal | BuiltinType::Typed(TypedKind::Measure) => {
                    Ok(VariableKind::Decimal)
                }
                BuiltinType::Ident | BuiltinType::String => Ok(VariableKind::String),
                BuiltinType::Int => Ok(VariableKind::Int),
                BuiltinType::Typed(TypedKind::Duration) => Ok(VariableKind::Duration),
                BuiltinType::Typed(TypedKind::Size) => Ok(VariableKind::Size),
                BuiltinType::Any | BuiltinType::Null | BuiltinType::Typed(_) => {
                    none(&format!("`{}`", builtin.name()))
                }
            },
            TypeKind::Enum(_) => Ok(VariableKind::String),
            TypeKind::Measure(_) => Ok(VariableKind::Decimal),
            TypeKind::Named(name) => self.kind_of(self.resolve(name)?),
            TypeKind::Refined(refined) => self.kind_of(&refined.base),
            TypeKind::List(_) => none("a list"),
            TypeKind::Map(_) => none("a map"),
            TypeKind::Optional(_) => none("an optional value"),
            TypeKind::Record(_) => none("a record"),
            TypeKind::Union(_) => none("a union"),
            TypeKind::Annotated(_) => none("an annotated value"),
        }
    }

    /// Adds what `ty` says about `variable` to `constraints`: an enum's
    /// members, and each refinement with known values written in.
    fn constrain(
        &self,
        ty: &'a TypeExpr,
        variable: &Expr,
        constraints: &mut Vec<Expr>,
    ) -> Result<(), String> {
        match &ty.kind {
            TypeKind::Enum(members) => {
                let equalities = members.iter().map(|member| {
                    let literal = literal(ValueKind::String(member.clone()), ty.span);
                    binary_expr(BinaryOp::Eq, variable.clone(), literal, ty.span)
                });
                let any = equalities
                    .reduce(|either, or| binary_expr(BinaryOp::Or, either, or, ty.span))
                    .unwrap_or_else(|| literal(ValueKind::Bool(false), ty.span));
                constraints.push(any);
            }
            TypeKind::Named(name) => self.constrain(self.resolve(name)?, variable, constraints)?,
            TypeKind::Refined(refined) => {
                self.constrain(&refined.base, variable, constraints)?;
                let units = self.measure_units(&refined.base);
                constraints.push(self.with_it(&refined.predicate, variable, units)?);
            }
            TypeKind::Annotated(_)
            | TypeKind::Builtin(_)
            | TypeKind::List(_)
            | TypeKind::Map(_)
            | TypeKind::Measure(_)
            | TypeKind::Optional(_)
            | TypeKind::Record(_)
            | TypeKind::Union(_) => {}
        }
        Ok(())
    }

    /// `predicate` with `it` standing for `variable`, read in `units`.
    fn with_it(
        &self,
        predicate: &Expr,
        variable: &Expr,
        units: Option<&'a MeasureType>,
    ) -> Result<Expr, String> {
        let env = Env {
            it: None,
            scope: None,
            units,
        };
        let mut evaluator = Evaluator::new(env);
        // A type's constraint reads only `it`, so it names no new variable.
        let mut builder = ResidualBuilder::new(self.schema, HashMap::new());
        Residualizer {
            builder: &mut builder,
            evaluator: &mut evaluator,
            it: Some(variable.clone()),
        }
        .condition(predicate)
    }

    /// The units of a quantity type, which give quantity literals compared
    /// with its values their meaning.
    fn measure_units(&self, ty: &'a TypeExpr) -> Option<&'a MeasureType> {
        match &ty.kind {
            TypeKind::Measure(units) => Some(units),
            TypeKind::Named(name) => self.measure_units(self.resolve(name).ok()?),
            TypeKind::Refined(refined) => self.measure_units(&refined.base),
            TypeKind::Annotated(_)
            | TypeKind::Builtin(_)
            | TypeKind::Enum(_)
            | TypeKind::List(_)
            | TypeKind::Map(_)
            | TypeKind::Optional(_)
            | TypeKind::Record(_)
            | TypeKind::Union(_) => None,
        }
    }
}

// ========================================================================
// Residualizer
// ========================================================================

impl Residualizer<'_, '_, '_, '_> {
    /// `expr` as a condition: a missing value is false.
    fn condition(&mut self, expr: &Expr) -> Result<Expr, String> {
        Ok(match self.part(expr)? {
            Part::Absent => literal(ValueKind::Bool(false), expr.span),
            Part::Expr(expr) => expr,
        })
    }

    /// `expr` with what is known written in; a part known whole becomes
    /// its literal.
    fn part(&mut self, expr: &Expr) -> Result<Part, String> {
        if let (ExprKind::It, Some(it)) = (&expr.kind, &self.it) {
            return Ok(Part::Expr(it.clone()));
        }
        // With `it` a variable, the evaluator would read it as missing.
        if self.it.is_none() || !reads_it(expr) {
            match self.evaluator.eval(expr).map_err(|error| error.message)? {
                Operand::Unknown(unknown) => {
                    if matches!(expr.kind, ExprKind::It | ExprKind::Reference(_)) {
                        return self.unknown(unknown, expr.span);
                    }
                }
                operand => return operand_part(operand, expr.span),
            }
        }
        match &expr.kind {
            ExprKind::Apply(apply) => Err(format!("`{}` is not expanded", apply.name)),
            ExprKind::Binary(binary) => self.binary(binary, expr.span),
            ExprKind::Call(call) => self.call(call, expr.span),
            ExprKind::Every(_) => Err(not_closed("`[*]`")),
            ExprKind::Quantified(quantified) => {
                Err(not_closed(&format!("`{}`", quantified.quantifier.name())))
            }
            ExprKind::It | ExprKind::Literal(_) | ExprKind::Reference(_) => {
                unreachable!("a value is known, or a parameter or hole")
            }
            ExprKind::Unary(unary) => {
                let operand = match unary.op {
                    UnaryOp::Not => Part::Expr(self.condition(&unary.operand)?),
                    UnaryOp::Neg => self.part(&unary.operand)?,
                };
                let Part::Expr(operand) = operand else {
                    return Ok(Part::Absent);
                };
                let unary = UnaryExpr {
                    op: unary.op,
                    operand: Box::new(operand),
                };
                Ok(Part::Expr(Expr::new(ExprKind::Unary(unary), expr.span)))
            }
        }
    }

    /// A parameter or hole as its variable; a value built from holes, such
    /// as a template, has none.
    fn unknown(&mut self, unknown: Unknown, span: Span) -> Result<Part, String> {
        match unknown.name {
            Some(hole) => {
                let name = self.builder.name_of(&hole);
                Ok(Part::Expr(reference_to(&name, span)))
            }
            None => Err(format!(
                "it reads a value built from {}, such as a template",
                unknown.needs.join(", ")
            )),
        }
    }

    fn binary(&mut self, binary: &BinaryExpr, span: Span) -> Result<Part, String> {
        if matches!(binary.op, BinaryOp::And | BinaryOp::Implies | BinaryOp::Or) {
            let lhs = self.condition(&binary.lhs)?;
            let rhs = self.condition(&binary.rhs)?;
            return Ok(Part::Expr(connect(binary.op, lhs, rhs, span)));
        }
        let lhs = self.part(&binary.lhs)?;
        let rhs = self.part(&binary.rhs)?;
        let (lhs, rhs) = match (lhs, rhs) {
            (Part::Expr(lhs), Part::Expr(rhs)) => (lhs, rhs),
            (lhs, rhs) => return Ok(absent_result(binary.op, &lhs, &rhs, span)),
        };
        let lhs = self.in_units(lhs);
        let rhs = self.in_units(rhs);
        Ok(Part::Expr(binary_expr(binary.op, lhs, rhs, span)))
    }

    fn call(&mut self, call: &CallExpr, span: Span) -> Result<Part, String> {
        match call.function {
            // A parameter or hole has a value once bound, so it is present.
            Function::Present => {
                let is_present = !matches!(self.part(&call.args[0])?, Part::Absent);
                Ok(Part::Expr(literal(ValueKind::Bool(is_present), span)))
            }
            Function::Len => match self.part(&call.args[0])? {
                Part::Absent => Ok(Part::Absent),
                Part::Expr(arg) => {
                    let call = CallExpr {
                        args: vec![arg],
                        function: Function::Len,
                    };
                    Ok(Part::Expr(Expr::new(ExprKind::Call(call), span)))
                }
            },
            Function::Max | Function::Min | Function::Sum => {
                Err(not_closed(&format!("`{}`", call.function.name())))
            }
        }
    }

    /// A quantity literal as a number of its base unit, when `it`'s type
    /// has units that read it, as the evaluator reads it there.
    fn in_units(&self, expr: Expr) -> Expr {
        let ExprKind::Literal(ValueKind::Quantity(quantity)) = &expr.kind else {
            return expr;
        };
        let measure = self
            .evaluator
            .env()
            .units
            .and_then(|units| read_quantity(units, quantity));
        match measure {
            Some(measure) => literal(ValueKind::Decimal(measure.magnitude().clone()), expr.span),
            None => expr,
        }
    }
}

// ========================================================================
// ReadsIt
// ========================================================================

impl<'a> VisitExpr<'a> for ReadsIt {
    fn visit_expr(&mut self, expr: &'a Expr) {
        if matches!(expr.kind, ExprKind::It) {
            self.0 = true;
        }
        walk_expr(self, expr);
    }
}

// ========================================================================
// Refinements
// ========================================================================

/// Whether every value of `base` that all of `old` accept, all of `new`
/// accept too, as a residual over one variable, the value both read: it
/// holds for every binding exactly when the new refinements accept every
/// old value.
pub fn refinement_residual(
    schema: &Schema,
    base: &TypeExpr,
    old: &[&Expr],
    new: &[&Expr],
) -> Result<Residual, String> {
    let builder = ResidualBuilder::new(schema, HashMap::new());
    let name = format!("{VARIABLE_PREFIX}1");
    let variable = reference_to(&name, base.span);
    let units = builder.measure_units(base);
    let mut constraints = Vec::new();
    builder.constrain(base, &variable, &mut constraints)?;
    for predicate in old {
        constraints.push(builder.with_it(predicate, &variable, units)?);
    }
    let goals = new
        .iter()
        .map(|predicate| builder.with_it(predicate, &variable, units))
        .collect::<Result<Vec<_>, _>>()?;
    let condition = goals
        .into_iter()
        .reduce(|both, and| binary_expr(BinaryOp::And, both, and, base.span))
        .unwrap_or_else(|| literal(ValueKind::Bool(true), base.span));
    Ok(Residual {
        condition,
        variables: vec![Variable {
            constraints,
            hole: IT_HOLE.to_owned(),
            kind: builder.kind_of(base)?,
            name,
        }],
    })
}

// ========================================================================
// Helpers
// ========================================================================

fn reads_it(expr: &Expr) -> bool {
    let mut reads = ReadsIt(false);
    reads.visit_expr(expr);
    reads.0
}

/// A known operand as its literal.
fn operand_part(operand: Operand, span: Span) -> Result<Part, String> {
    let kind = match operand {
        Operand::Absent => return Ok(Part::Absent),
        Operand::Bool(b) => ValueKind::Bool(b),
        Operand::Bytes(bytes) => ValueKind::Quantity(quantity(&format!("{bytes}{BYTES_UNIT}"))?),
        Operand::Infinity(infinity) => ValueKind::Typed(TypedValue::Infinity(infinity)),
        Operand::Nanos(nanos) => ValueKind::Quantity(quantity(&format!("{nanos}{NANOS_UNIT}"))?),
        Operand::Number(number) => match number.as_integer() {
            Some(int) => ValueKind::Int(int),
            None => ValueKind::Decimal(number.to_decimal()),
        },
        Operand::Other(kind @ (ValueKind::Null | ValueKind::Typed(_))) => kind,
        Operand::Other(_) => return Err("a list or object has no residual form".to_owned()),
        Operand::Quantity(quantity) => ValueKind::Quantity(quantity),
        Operand::String(text) => ValueKind::String(text),
        Operand::Unknown(_) => unreachable!("an unknown operand is a variable"),
    };
    Ok(Part::Expr(literal(kind, span)))
}

fn quantity(text: &str) -> Result<Quantity, String> {
    text.parse()
        .map_err(|_| format!("`{text}` has no residual form"))
}

/// A missing value equals only another missing value, makes every ordering
/// false, and stays missing through arithmetic.
fn absent_result(op: BinaryOp, lhs: &Part, rhs: &Part, span: Span) -> Part {
    let both_absent = matches!((lhs, rhs), (Part::Absent, Part::Absent));
    let holds = match op {
        BinaryOp::Eq => both_absent,
        BinaryOp::Ne => !both_absent,
        BinaryOp::Ge | BinaryOp::Gt | BinaryOp::Le | BinaryOp::Lt | BinaryOp::Matches => false,
        BinaryOp::Add
        | BinaryOp::And
        | BinaryOp::Div
        | BinaryOp::Implies
        | BinaryOp::Mul
        | BinaryOp::Or
        | BinaryOp::Rem
        | BinaryOp::Sub => return Part::Absent,
    };
    Part::Expr(literal(ValueKind::Bool(holds), span))
}

/// `lhs op rhs` for a connective, without a known side that decides
/// nothing: `true and x` is `x`, and `false or x` is `x`.
fn connect(op: BinaryOp, lhs: Expr, rhs: Expr, span: Span) -> Expr {
    let known = |expr: &Expr| match expr.kind {
        ExprKind::Literal(ValueKind::Bool(b)) => Some(b),
        _ => None,
    };
    let decided = |b: bool| literal(ValueKind::Bool(b), span);
    match (op, known(&lhs), known(&rhs)) {
        (BinaryOp::And, Some(true), _) | (BinaryOp::Or, Some(false), _) => rhs,
        (BinaryOp::And, _, Some(true)) | (BinaryOp::Or, _, Some(false)) => lhs,
        (BinaryOp::And, Some(false), _) | (BinaryOp::And, _, Some(false)) => decided(false),
        (BinaryOp::Or, Some(true), _) | (BinaryOp::Or, _, Some(true)) => decided(true),
        (BinaryOp::Implies, Some(true), _) => rhs,
        (BinaryOp::Implies, Some(false), _) | (BinaryOp::Implies, _, Some(true)) => decided(true),
        _ => binary_expr(op, lhs, rhs, span),
    }
}

fn not_closed(what: &str) -> String {
    format!("{what} over values not known yet has no residual form")
}

fn reference_to(name: &str, span: Span) -> Expr {
    let reference = Reference {
        base: ReferenceBase::Record(0),
        fields: vec![name.to_owned()],
    };
    Expr::new(ExprKind::Reference(reference), span)
}

fn literal(kind: ValueKind, span: Span) -> Expr {
    Expr::new(ExprKind::Literal(kind), span)
}

fn binary_expr(op: BinaryOp, lhs: Expr, rhs: Expr, span: Span) -> Expr {
    let binary = BinaryExpr {
        lhs: Box::new(lhs),
        op,
        rhs: Box::new(rhs),
    };
    Expr::new(ExprKind::Binary(binary), span)
}
