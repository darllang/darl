//! Residual contracts: constraints a check could not decide because they
//! read parameters or holes that have no value yet. A loader, or a later
//! `darl check-config` with more bindings, evaluates them once the values exist.

use crate::schema::{Expr, TypeExpr};
use crate::value::{PathSegment, Provenance, Value};

use super::super::residual::Residual;

// ========================================================================
// Data Structures
// ========================================================================

/// A deferred constraint and everything needed to decide it later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contract {
    pub condition: Condition,
    /// The value constrained, or the record holding a missing field.
    pub location: Provenance,
    /// The parameters and holes it waits for, sorted: `gpus`, `PORT`, `root.a.b`.
    pub needs: Vec<String>,
    pub path: Vec<PathSegment>,
    /// A `where` clause with every known value written in, or why it has
    /// no residual; nothing for a type.
    pub residual: Option<Result<Residual, String>>,
    /// The known values the condition reads, by the name it uses, with
    /// `it` first when the constrained value itself is known.
    pub values: Vec<(String, Value)>,
}

/// What must hold once the contract's needs are bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Condition {
    /// A field `where` clause.
    Predicate(Expr),
    /// The type a hole's value must have.
    Type(HoleType),
}

/// The type a hole's value, or a template's text, must have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoleType {
    /// The hole the value is, when it is one hole rather than a template.
    pub hole: Option<String>,
    /// The type as a diagnostic names it.
    pub name: String,
    pub ty: TypeExpr,
}
