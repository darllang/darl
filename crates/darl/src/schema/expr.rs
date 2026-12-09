//! The predicate language of `where` clauses: comparisons, boolean logic,
//! exact arithmetic, references to other fields, and a few functions.

use std::fmt::{self, Display, Formatter};

use crate::value::{Span, ValueKind};

// ========================================================================
// Data Structures
// ========================================================================

/// A predicate expression and its span in the schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

/// The forms a predicate expression takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind {
    /// `name(args)` for a definition, which stands for its body.
    Apply(ApplyExpr),
    Binary(BinaryExpr),
    Call(CallExpr),
    /// The value being constrained.
    It,
    /// A Darl literal: number, string, duration, size, and so on.
    Literal(ValueKind),
    /// `xs[*].port`: every value a path reaches through each item.
    Every(EveryExpr),
    Quantified(QuantifiedExpr),
    Reference(Reference),
    Unary(UnaryExpr),
}

/// A call of a definition: its name and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyExpr {
    pub args: Vec<Expr>,
    pub name: String,
}

/// `base[*]` and the steps after it: every item of `base`, read into by
/// `steps`, gathered into one list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EveryExpr {
    /// `it` or a reference.
    pub base: Box<Expr>,
    /// The steps after the first `[*]`.
    pub steps: Vec<EveryStep>,
}

/// One step of a path after `[*]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EveryStep {
    /// `[*]`: each item of a list, or each value of an object.
    Each,
    /// `.name`: the member `name` of each object.
    Field(String),
}

/// `lhs op rhs`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinaryExpr {
    pub lhs: Box<Expr>,
    pub op: BinaryOp,
    pub rhs: Box<Expr>,
}

/// Infix operators; chained comparisons are already expanded into `and`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    And,
    Div,
    Eq,
    Ge,
    Gt,
    Implies,
    Le,
    Lt,
    /// `text =~ "pattern"`: the pattern, a regular expression, is found
    /// somewhere in the text.
    Matches,
    Mul,
    Ne,
    Or,
    Rem,
    Sub,
}

/// `op operand`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnaryExpr {
    pub op: UnaryOp,
    pub operand: Box<Expr>,
}

/// Prefix operators: `-` and `not`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

/// A function call with its arguments, already checked for count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallExpr {
    pub args: Vec<Expr>,
    pub function: Function,
}

/// Functions predicates may call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Function {
    /// Length of a list, object, or string.
    Len,
    /// The largest item of a list of numbers, durations, or sizes.
    Max,
    /// The smallest item of a list of numbers, durations, or sizes.
    Min,
    /// Whether an optional field is there.
    Present,
    /// The total of a list of numbers, durations, or sizes.
    Sum,
}

/// `all(x in xs: body)`, `any(...)`, or `count(...)`: `body` with `x`
/// standing for each item of a list, or each value of an object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuantifiedExpr {
    pub body: Box<Expr>,
    /// The list or object whose items `var` stands for.
    pub items: Box<Expr>,
    pub quantifier: Quantifier,
    pub var: String,
}

/// What a quantified expression says of its items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantifier {
    /// The body holds for every item.
    All,
    /// The body holds for some item.
    Any,
    /// How many items the body holds for.
    Count,
}

/// A path to another field: `name`, `parent.name`, or `root.a.b`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub base: ReferenceBase,
    pub fields: Vec<String>,
}

/// Where a reference starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReferenceBase {
    /// The record holding the field, after this many `parent.` steps.
    Record(usize),
    /// The top of the configuration.
    Root,
}

// ========================================================================
// BinaryOp
// ========================================================================

impl BinaryOp {
    /// The operator as written in a schema.
    pub fn text(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::And => "&&",
            Self::Div => "/",
            Self::Eq => "==",
            Self::Ge => ">=",
            Self::Gt => ">",
            Self::Implies => "==>",
            Self::Le => "<=",
            Self::Lt => "<",
            Self::Matches => "=~",
            Self::Mul => "*",
            Self::Ne => "!=",
            Self::Or => "||",
            Self::Rem => "%",
            Self::Sub => "-",
        }
    }
}

// ========================================================================
// Expr
// ========================================================================

impl Expr {
    /// An expression of `kind` written at `span`.
    pub fn new(kind: ExprKind, span: Span) -> Self {
        Self { kind, span }
    }
}

// ========================================================================
// Function
// ========================================================================

impl Function {
    pub const ALL: [Self; 5] = [Self::Len, Self::Max, Self::Min, Self::Present, Self::Sum];

    /// The function a schema calls `name`, if any.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|function| function.name() == name)
    }

    /// The name schemas call the function by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Len => "len",
            Self::Max => "max",
            Self::Min => "min",
            Self::Present => "present",
            Self::Sum => "sum",
        }
    }

    /// How many arguments a call takes.
    pub fn arity(self) -> usize {
        match self {
            Self::Len | Self::Max | Self::Min | Self::Present | Self::Sum => 1,
        }
    }
}

impl Display for Function {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

// ========================================================================
// Quantifier
// ========================================================================

impl Quantifier {
    pub const ALL: [Self; 3] = [Self::All, Self::Any, Self::Count];

    /// The quantifier a schema writes as `name(`, if any.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|quantifier| quantifier.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Any => "any",
            Self::Count => "count",
        }
    }
}
