//! Residual constraints as SMT-LIB 2 queries, for an external solver. Each
//! variable of a residual is a constant of the sort its kind gives, its
//! constraints are assumptions, and the query asks for a binding that
//! breaks the residual: `unsat` means it holds for every binding, and a
//! model of `sat` is a binding that breaks it. A query is built from the
//! residual alone, without the configuration or the schema.
//!
//! # Architecture
//!
//! - `terms`: sorts, terms, and SMT-LIB literals
//! - `encode`: closed predicate expressions as SMT-LIB terms

mod encode;
mod terms;

use std::collections::HashMap;

use self::encode::ExprEncoder;
use self::terms::{Smt, Sort, symbol};
use super::residual::{Residual, VariableKind};

// ========================================================================
// Data Structures
// ========================================================================

/// A constraint as an SMT-LIB 2 query; see [`SmtQuery::script`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtQuery {
    /// What the declared types of the constants say about them.
    assumptions: Vec<String>,
    constants: Vec<SmtConstant>,
    /// The constraint, which the script asserts does not hold.
    goal: String,
}

/// A parameter or hole a query names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtConstant {
    /// As the configuration writes it: `gpus`, `PORT`, `root.a.b`.
    pub name: String,
    /// The Darl unit its value counts, `ns` or `B`, for a duration or a size.
    pub unit: Option<&'static str>,
    sort: &'static str,
    /// The quoted SMT-LIB symbol, `|PORT|`.
    symbol: String,
}

// ========================================================================
// SmtQuery
// ========================================================================

impl SmtQuery {
    /// The query as an SMT-LIB 2 script: `unsat` means the constraint holds
    /// for every binding the declared types allow, and a model of `sat` is
    /// a binding that breaks it.
    pub fn script(&self) -> String {
        format!("{}{}(check-sat)\n", Self::PREAMBLE, self.assertions())
    }

    /// What a script or a solver session states once, before any query.
    pub const PREAMBLE: &str = "(set-option :produce-models true)\n(set-logic ALL)\n";

    /// The query's declarations and assertions, without the preamble or
    /// `(check-sat)`, for a solver session to ask between `push` and `pop`.
    pub fn assertions(&self) -> String {
        let mut out = String::new();
        for constant in &self.constants {
            out.push_str(&format!(
                "(declare-const {} {})\n",
                constant.symbol, constant.sort
            ));
        }
        for assumption in &self.assumptions {
            out.push_str(&format!("(assert {assumption})\n"));
        }
        out.push_str(&format!("(assert (not {}))\n", self.goal));
        out
    }

    /// The holes the query names, in the order it declares them.
    pub fn constants(&self) -> &[SmtConstant] {
        &self.constants
    }
}

// ========================================================================
// Queries
// ========================================================================

/// `residual` as a query; the error says why it has no SMT-LIB form.
pub fn residual_query(residual: &Residual) -> Result<SmtQuery, String> {
    let mut variables = HashMap::new();
    let mut constants = Vec::new();
    let mut assumptions = Vec::new();
    for variable in &residual.variables {
        let sort = sort_of(variable.kind);
        let symbol = symbol(&variable.hole)?;
        // Durations and sizes are counts of nanoseconds and bytes.
        if matches!(sort, Sort::Nanos | Sort::Bytes) {
            assumptions.push(format!("(>= {symbol} 0)"));
        }
        variables.insert(variable.name.clone(), Smt::new(sort, symbol.clone()));
        constants.push(SmtConstant {
            name: variable.hole.clone(),
            unit: sort.unit(),
            sort: sort.smt_name(),
            symbol,
        });
    }
    let encoder = ExprEncoder {
        variables: &variables,
    };
    for variable in &residual.variables {
        for constraint in &variable.constraints {
            assumptions.push(encoder.condition(constraint)?);
        }
    }
    Ok(SmtQuery {
        assumptions,
        constants,
        goal: encoder.condition(&residual.condition)?,
    })
}

fn sort_of(kind: VariableKind) -> Sort {
    match kind {
        VariableKind::Bool => Sort::Bool,
        VariableKind::Decimal => Sort::Real,
        VariableKind::Duration => Sort::Nanos,
        VariableKind::Int => Sort::Int,
        VariableKind::Size => Sort::Bytes,
        VariableKind::String => Sort::String,
    }
}
