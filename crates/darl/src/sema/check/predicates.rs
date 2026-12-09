//! The predicate pass: type refinements and field `where` clauses, each
//! held, violated, or deferred as a residual contract.

use std::collections::HashMap;

use crate::diagnostic::Diagnostic;
use crate::schema::{
    Expr, ExprKind, MeasureType, RefinedType, TypeExpr, TypeKind, VisitExpr, walk_expr,
};
use crate::value::{PathSegment, Value, ValueKind};

use super::super::describe::describe_value;
use super::super::eval::{Env, Evaluator, FieldScope, Truth, hole_names};
use super::super::residual::ResidualBuilder;
use super::contracts::{Condition, Contract};
use super::{Checked, Checker, Findings, PendingPredicate, at, child_path, lookup};

// ========================================================================
// Checker: Predicates
// ========================================================================

impl<'a> Checker<'a> {
    /// Takes a checked tree's type errors and deferrals, then evaluates its
    /// field `where` clauses against it.
    pub(super) fn finish_checked(&self, checked: &Checked<'_>, findings: &mut Findings) {
        findings.diagnostics.extend(checked.errors.iter().cloned());
        findings.contracts.extend(checked.deferred.iter().cloned());
        findings.proved += checked.proved;
        let refined = refined_hole_types(checked);
        let typed = hole_types(&checked.deferred);
        for pending in &checked.pending {
            // A clause assumes the others, never itself.
            let mut hole_types = typed.clone();
            for (hole, ty) in &refined {
                let TypeKind::Refined(refinement) = &ty.kind else {
                    continue;
                };
                if refinement.predicate != *pending.predicate {
                    hole_types.entry(hole.clone()).or_default().push(ty);
                }
            }
            self.evaluate_pending(
                pending,
                &checked.value,
                &checked.failed,
                &hole_types,
                findings,
            );
        }
    }

    /// Type `where` clauses see only `it` and parameters, so they run during
    /// the first pass. `Ok(None)` when the clause holds, and a contract when it reads a
    /// parameter that has no value yet.
    pub(super) fn check_refinement(
        &self,
        predicate: &Expr,
        value: &Value,
        units: Option<&MeasureType>,
        path: &[PathSegment],
    ) -> Result<Option<Contract>, Diagnostic> {
        let env = Env {
            it: Some(value),
            scope: None,
            units,
        };
        let mut evaluator = Evaluator::new(env);
        match evaluator.holds(predicate) {
            Ok(Truth::Known(true)) => Ok(None),
            Ok(Truth::Unknown(needs)) => {
                let values = [("it".to_owned(), value.clone())]
                    .into_iter()
                    .chain(evaluator.known.clone())
                    .collect();
                let residual = ResidualBuilder::new(self.schema, HashMap::new())
                    .build(&mut evaluator, predicate);
                Ok(Some(Contract {
                    condition: Condition::Predicate(predicate.clone()),
                    location: value.provenance,
                    needs,
                    path: path.to_vec(),
                    residual: Some(residual),
                    values,
                }))
            }
            Ok(Truth::Known(false)) => {
                let message = format!(
                    "{}: {} violates a constraint",
                    at(path),
                    describe_value(value)
                );
                Err(self.violation(message, value.provenance, predicate))
            }
            Err(error) => Err(self.predicate_error(&error.message, error.span)),
        }
    }

    /// Records whether the clause held, was violated, or waits for
    /// unbound values; a clause reading a value that failed its type
    /// cannot be judged and records nothing.
    fn evaluate_pending(
        &self,
        pending: &PendingPredicate<'_>,
        root: &Value,
        failed: &[Vec<PathSegment>],
        hole_types: &HashMap<String, Vec<&TypeExpr>>,
        findings: &mut Findings,
    ) {
        let field_path = child_path(
            &pending.record_path,
            PathSegment::Key(pending.field.clone()),
        );
        let is_inside_failure = |path: &Vec<PathSegment>| field_path.starts_with(path);
        if failed.iter().any(is_inside_failure) {
            return;
        }
        let Some(record) = lookup(root, &pending.record_path) else {
            return;
        };
        let ValueKind::Object(object) = &record.kind else {
            return;
        };
        let it = object.get(&pending.field).map(|member| &member.value);
        let env = Env {
            it,
            scope: Some(FieldScope {
                failed,
                record_path: &pending.record_path,
                root,
            }),
            units: pending.units,
        };
        let mut evaluator = Evaluator::new(env);
        let result = evaluator.holds(pending.predicate);
        if evaluator.has_read_failed {
            return;
        }
        let location = it.unwrap_or(record).provenance;
        match result {
            Ok(Truth::Known(true)) => findings.proved += 1,
            Ok(Truth::Known(false)) => {
                let shown = it.map_or_else(|| "missing".to_owned(), describe_value);
                let message = format!("{}: constraint violated", at(&field_path));
                let diagnostic = self
                    .violation(message, location, pending.predicate)
                    .with_note(format!("`{}` is {shown}", pending.field));
                findings.diagnostics.push(
                    evaluator
                        .observations
                        .into_iter()
                        .fold(diagnostic, Diagnostic::with_note),
                );
            }
            Ok(Truth::Unknown(needs)) => {
                let known_it = it.filter(|value| hole_names(&value.kind).is_empty());
                let values = known_it
                    .map(|value| ("it".to_owned(), value.clone()))
                    .into_iter()
                    .chain(evaluator.known.clone())
                    .collect();
                let residual = ResidualBuilder::new(self.schema, hole_types.clone())
                    .build(&mut evaluator, pending.predicate);
                findings.contracts.push(Contract {
                    condition: Condition::Predicate(pending.predicate.clone()),
                    location,
                    needs,
                    path: field_path,
                    residual: Some(residual),
                    values,
                });
            }
            Err(error) => findings
                .diagnostics
                .push(self.predicate_error(&error.message, error.span)),
        }
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// The `where` clause of each field holding one hole, as a type the hole
/// must have: the field's type refined by the clause, when the clause reads
/// only `it`. The clause is checked as a contract of its own; other
/// contracts may assume it.
fn refined_hole_types(checked: &Checked<'_>) -> Vec<(String, TypeExpr)> {
    let typed = hole_types(&checked.deferred);
    let mut refined = Vec::new();
    for pending in &checked.pending {
        let path = child_path(
            &pending.record_path,
            PathSegment::Key(pending.field.clone()),
        );
        let Some(Value {
            kind: ValueKind::Hole(hole),
            ..
        }) = lookup(&checked.value, &path)
        else {
            continue;
        };
        let name = hole.body();
        let Some(base) = typed.get(&name).and_then(|types| types.first()) else {
            continue;
        };
        if reads_only_it(pending.predicate) {
            let refinement = RefinedType {
                base: Box::new((*base).clone()),
                predicate: pending.predicate.clone(),
            };
            let span = pending.predicate.span;
            refined.push((name, TypeExpr::new(TypeKind::Refined(refinement), span)));
        }
    }
    refined
}

/// Whether `expr` reads no field, parameter of a definition, or item: only `it`.
fn reads_only_it(expr: &Expr) -> bool {
    struct References(bool);
    impl VisitExpr<'_> for References {
        fn visit_expr(&mut self, expr: &Expr) {
            match &expr.kind {
                ExprKind::Reference(_) | ExprKind::Quantified(_) => self.0 = true,
                _ => walk_expr(self, expr),
            }
        }
    }
    let mut references = References(false);
    references.visit_expr(expr);
    !references.0
}

/// Every type each lone hole must have, from the holes the type pass deferred.
fn hole_types(deferred: &[Contract]) -> HashMap<String, Vec<&TypeExpr>> {
    let mut types: HashMap<String, Vec<&TypeExpr>> = HashMap::new();
    for contract in deferred {
        if let Condition::Type(hole_type) = &contract.condition
            && let Some(hole) = &hole_type.hole
        {
            types.entry(hole.clone()).or_default().push(&hole_type.ty);
        }
    }
    types
}
