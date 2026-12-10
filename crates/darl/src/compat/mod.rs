//! Schema compatibility: whether every configuration an old schema accepts,
//! a new one accepts too. Fields, records, enums, lists, maps, unions, and
//! units compare by structure; a `where` clause holds when it is unchanged
//! or when its range holds the old one. A change is breaking only with a
//! configuration that passes the old schema and fails the new one, checked
//! against both; a change it cannot decide is reported as not proven.
//!
//! # Architecture
//!
//! - `sample`: the smallest values types accept, for counterexamples

mod sample;

use std::collections::HashSet;
use std::slice;

use darl::diagnostic::{Diagnostic, Severity};
use darl::schema::{
    BuiltinType, Expr, ExprKind, Field, MeasureType, RecordType, Schema, TypeExpr, TypeKind,
};
use darl::sema::codes::{BREAKING_CHANGE, UNPROVEN_CHANGE};
use darl::sema::{
    Range, Residual, check, describe_path, describe_type, range_of, refinement_residual,
    schema_label,
};
use darl::syntax::print_expr;
use darl::value::{
    Annotated, PathSegment, SourceId, Span, Value, ValueKind, is_identifier, path_text,
};

use self::sample::Sampler;

// ========================================================================
// Constants
// ========================================================================

/// The key a sample map or open record gets, for a value under it.
const SAMPLE_KEY: &str = "example";

// ========================================================================
// Data Structures
// ========================================================================

/// A configuration the old schema accepts that the new one may not.
#[derive(Debug, Clone)]
pub struct Incompatibility {
    pub diagnostic: Diagnostic,
    /// A configuration the old schema accepts and the new one rejects,
    /// checked against both; only breaking changes have one.
    pub example: Option<Value>,
    /// The refinement change nothing decided, for a prover to try.
    pub undecided: Option<RefinementChange>,
}

/// A changed `where` clause nothing decided: whether every value the old
/// clauses accept, the new one accepts too.
#[derive(Debug, Clone)]
pub struct RefinementChange {
    pub new: String,
    pub old: Vec<String>,
    /// Where the clause applies, as `limits.gpus`; nothing at the root.
    pub path: Option<String>,
    /// The question as a residual over the value both read, `it`, or why
    /// it has none.
    pub residual: Result<Residual, String>,
    /// Whether a prover was asked and gave no answer.
    pub was_asked: bool,
}

/// What the comparison found at one place, before it is checked.
struct Finding {
    /// The refinement change, when nothing decided it.
    change: Option<RefinementChange>,
    is_breaking: bool,
    message: String,
    new_span: Option<Span>,
    old_span: Option<Span>,
    path: Vec<PathSegment>,
    /// A value of the old type at `path`'s root that the new type may reject.
    witness: Option<Value>,
}

struct Comparator<'a> {
    /// Decides the refinement changes ranges cannot, when a prover is given.
    decider: Option<&'a mut dyn Decide>,
    new: &'a Schema,
    old: &'a Schema,
    samples: Sampler<'a>,
    /// Pairs of named types being compared, so recursive types end.
    visiting: HashSet<(String, String)>,
}

/// Decides whether new refinements accept every value old ones accept.
pub(crate) trait Decide {
    /// Whether every value of `base` that all of `old` accept, all of `new`
    /// accept too; parameters take their types from `schema`.
    fn decide(
        &mut self,
        schema: &Schema,
        base: &TypeExpr,
        old: &[&Expr],
        new: &[&Expr],
    ) -> Decision;
}

/// What a decider found about a refinement change.
pub(crate) enum Decision {
    /// Every old value is still accepted.
    Holds,
    /// A value the old refinements accept and the new ones reject, when it
    /// can be written as a value of the base type.
    Fails(Option<Value>),
    /// No answer.
    Unknown,
}

/// A type with its names resolved and its refinements gathered.
struct Unfolded<'t> {
    base: &'t TypeExpr,
    predicates: Vec<&'t Expr>,
}

// ========================================================================
// Entry Point
// ========================================================================

/// What `new` rejects that `old` accepts. `examples` is the source sample
/// configurations claim to be written in.
pub fn compare_schemas(old: &Schema, new: &Schema, examples: SourceId) -> Vec<Incompatibility> {
    compare(old, new, examples, None)
}

/// Like `compare_schemas`, deciding with `decider` the refinement changes
/// that are not comparisons of ranges.
pub(crate) fn compare_schemas_deciding(
    old: &Schema,
    new: &Schema,
    examples: SourceId,
    decider: &mut dyn Decide,
) -> Vec<Incompatibility> {
    compare(old, new, examples, Some(decider))
}

fn compare<'a>(
    old: &'a Schema,
    new: &'a Schema,
    examples: SourceId,
    decider: Option<&'a mut dyn Decide>,
) -> Vec<Incompatibility> {
    let mut comparator = Comparator {
        decider,
        new,
        old,
        samples: Sampler::new(old, examples),
        visiting: HashSet::new(),
    };
    let findings = comparator.compare_records(&old.root, &new.root);
    findings
        .into_iter()
        .map(|finding| comparator.settle(finding))
        .collect()
}

// ========================================================================
// Comparator
// ========================================================================

impl Comparator<'_> {
    /// A finding as a diagnostic: breaking when its witness passes the old
    /// schema and fails the new one, and not proven otherwise.
    fn settle(&self, finding: Finding) -> Incompatibility {
        let example = finding.witness.filter(|witness| {
            finding.is_breaking && !has_errors(witness, self.old) && has_errors(witness, self.new)
        });
        let (code, message) = if example.is_some() {
            (BREAKING_CHANGE, finding.message)
        } else {
            let message = format!("{}; not proven to accept every old value", finding.message);
            (UNPROVEN_CHANGE, message)
        };
        let mut diagnostic =
            Diagnostic::error(code, format!("{}: {message}", describe_path(&finding.path)));
        if let Some(span) = finding.new_span {
            diagnostic = diagnostic.with_label(schema_label(self.new, span).with_message("now"));
        }
        if let Some(span) = finding.old_span {
            diagnostic = diagnostic.with_label(schema_label(self.old, span).with_message("before"));
        }
        let undecided = finding
            .change
            .filter(|_| code == UNPROVEN_CHANGE)
            .map(|change| RefinementChange {
                path: path_text(&finding.path),
                ..change
            });
        Incompatibility {
            diagnostic,
            example,
            undecided,
        }
    }

    // --------------------------------------------------------------
    // Records
    // --------------------------------------------------------------

    fn compare_records(&mut self, old: &RecordType, new: &RecordType) -> Vec<Finding> {
        let mut findings = Vec::new();
        for (name, new_field) in &new.fields {
            let old_field = old.fields.get(name);
            let was_required = old_field.is_some_and(is_required);
            if is_required(new_field) && !was_required {
                let message = if old_field.is_some() {
                    format!("`{name}` is now required")
                } else {
                    format!("`{name}` is new and required")
                };
                findings.push(Finding {
                    change: None,
                    is_breaking: true,
                    message,
                    new_span: Some(new_field.name_span),
                    old_span: old_field.map(|field| field.name_span),
                    path: Vec::new(),
                    witness: self.samples.sample_record(old),
                });
            }
            let inner = match (old_field, &old.rest) {
                (Some(old_field), _) => self.compare_fields(old_field, new_field),
                (None, Some(rest)) => self.compare_types(rest, &new_field.ty),
                (None, None) => Vec::new(),
            };
            findings.extend(self.under_key(old, name, inner));
        }
        for (name, old_field) in &old.fields {
            if new.fields.contains_key(name) {
                continue;
            }
            let inner = match &new.rest {
                Some(rest) => self.compare_types(&old_field.ty, rest),
                None => vec![Finding {
                    change: None,
                    is_breaking: true,
                    message: "no longer accepted".to_owned(),
                    new_span: None,
                    old_span: Some(old_field.name_span),
                    path: Vec::new(),
                    witness: self.samples.sample(&old_field.ty),
                }],
            };
            findings.extend(self.under_key(old, name, inner));
        }
        if let Some(old_rest) = &old.rest {
            let inner = match &new.rest {
                Some(new_rest) => self.compare_types(old_rest, new_rest),
                None => vec![Finding {
                    change: None,
                    is_breaking: true,
                    message: "keys beyond the listed fields are no longer accepted".to_owned(),
                    new_span: None,
                    old_span: Some(old_rest.span),
                    path: Vec::new(),
                    witness: self.samples.sample(old_rest),
                }],
            };
            findings.extend(self.under_key(old, SAMPLE_KEY, inner));
        }
        findings
    }

    /// Findings under the field `key` of a record of type `record`: the
    /// path starts with the key, and a witness becomes a sample of the
    /// record with the witness under the key.
    fn under_key(&self, record: &RecordType, key: &str, findings: Vec<Finding>) -> Vec<Finding> {
        let base = self.samples.sample_record(record);
        findings
            .into_iter()
            .map(|mut finding| {
                finding.path.insert(0, PathSegment::Key(key.to_owned()));
                finding.witness = match (finding.witness, &base) {
                    (Some(witness), Some(base)) => {
                        Some(self.samples.with_member(base.clone(), key, witness))
                    }
                    _ => None,
                };
                finding
            })
            .collect()
    }

    /// A field's type, with its own `where` clause narrowing the type's.
    fn compare_fields(&mut self, old: &Field, new: &Field) -> Vec<Finding> {
        let old_unfolded = self.unfold(self.old, &old.ty);
        let new_unfolded = self.unfold(self.new, &new.ty);
        let mut findings = self.compare_bases(old_unfolded.base, new_unfolded.base);
        let mut old_predicates = old_unfolded.predicates;
        old_predicates.extend(old.predicate.as_ref());
        let mut new_predicates = new_unfolded.predicates;
        new_predicates.extend(new.predicate.as_ref());
        findings.extend(self.compare_predicates(
            old_unfolded.base,
            &old_predicates,
            &new_predicates,
        ));
        findings
    }

    // --------------------------------------------------------------
    // Types
    // --------------------------------------------------------------

    fn compare_types(&mut self, old: &TypeExpr, new: &TypeExpr) -> Vec<Finding> {
        let pair = (named(old), named(new));
        if let (Some(old_name), Some(new_name)) = &pair {
            let key = (old_name.clone(), new_name.clone());
            if !self.visiting.insert(key.clone()) {
                return Vec::new();
            }
            let findings = self.compare_unfolded(old, new);
            self.visiting.remove(&key);
            return findings;
        }
        self.compare_unfolded(old, new)
    }

    fn compare_unfolded(&mut self, old: &TypeExpr, new: &TypeExpr) -> Vec<Finding> {
        let old_unfolded = self.unfold(self.old, old);
        let new_unfolded = self.unfold(self.new, new);
        let mut findings = self.compare_bases(old_unfolded.base, new_unfolded.base);
        findings.extend(self.compare_predicates(
            old_unfolded.base,
            &old_unfolded.predicates,
            &new_unfolded.predicates,
        ));
        findings
    }

    fn compare_bases(&mut self, old: &TypeExpr, new: &TypeExpr) -> Vec<Finding> {
        match (&old.kind, &new.kind) {
            (_, TypeKind::Builtin(BuiltinType::Any)) => Vec::new(),
            (TypeKind::Union(alternatives), _) => alternatives
                .iter()
                .flat_map(|alternative| self.compare_types(alternative, new))
                .collect(),
            (_, TypeKind::Union(alternatives)) => {
                let mut best: Option<Vec<Finding>> = None;
                for alternative in alternatives {
                    let findings = self.compare_types(old, alternative);
                    if best.as_ref().is_none_or(|best| findings.len() < best.len()) {
                        best = Some(findings);
                    }
                }
                best.unwrap_or_else(|| vec![self.changed(old, new)])
            }
            (TypeKind::Builtin(a), TypeKind::Builtin(b)) if is_builtin_subtype(*a, *b) => {
                Vec::new()
            }
            // An enum's symbols fit `Ident`, and so do its strings when they are identifiers.
            (TypeKind::Enum(members), TypeKind::Builtin(BuiltinType::Ident))
                if members.iter().all(|member| is_identifier(member)) =>
            {
                Vec::new()
            }
            (TypeKind::Enum(old_members), TypeKind::Enum(new_members)) => {
                let removed: Vec<&String> = old_members
                    .iter()
                    .filter(|member| !new_members.contains(member))
                    .collect();
                match removed.first() {
                    None => Vec::new(),
                    Some(first) => vec![Finding {
                        change: None,
                        is_breaking: true,
                        message: format!(
                            "{} no longer allowed",
                            removed
                                .iter()
                                .map(|member| format!("`{member}`"))
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                        new_span: Some(new.span),
                        old_span: Some(old.span),
                        path: Vec::new(),
                        witness: Some(self.samples.value(ValueKind::String((*first).clone()))),
                    }],
                }
            }
            (TypeKind::Annotated(old_annotated), TypeKind::Annotated(new_annotated))
                if old_annotated.name == new_annotated.name =>
            {
                let mut findings = self.compare_types(&old_annotated.ty, &new_annotated.ty);
                for finding in &mut findings {
                    finding.witness = finding.witness.take().map(|witness| {
                        let kind = ValueKind::Annotated(Annotated {
                            name: old_annotated.name.clone(),
                            value: Box::new(witness),
                        });
                        self.samples.value(kind)
                    });
                }
                findings
            }
            (TypeKind::List(old_element), TypeKind::List(new_element)) => {
                let findings = self.compare_types(old_element, new_element);
                self.inside(findings, PathSegment::Index(0), |samples, witness| {
                    samples.value(ValueKind::List(vec![witness]))
                })
            }
            (TypeKind::Map(old_map), TypeKind::Map(new_map)) => {
                let mut findings = self.compare_types(&old_map.value, &new_map.value);
                findings = self.inside(
                    findings,
                    PathSegment::Key(SAMPLE_KEY.to_owned()),
                    |samples, witness| {
                        let empty = samples.value(ValueKind::Object(Default::default()));
                        samples.with_member(empty, SAMPLE_KEY, witness)
                    },
                );
                let key_findings = self.compare_types(&old_map.key, &new_map.key);
                let value = self.samples.sample(&old_map.value);
                findings.extend(key_findings.into_iter().map(|mut finding| {
                    finding.witness = match (finding.witness, &value) {
                        (
                            Some(Value {
                                kind: ValueKind::String(key),
                                ..
                            }),
                            Some(value),
                        ) => {
                            let empty = self.samples.value(ValueKind::Object(Default::default()));
                            Some(self.samples.with_member(empty, &key, value.clone()))
                        }
                        _ => None,
                    };
                    finding
                }));
                findings
            }
            (TypeKind::Measure(old_units), TypeKind::Measure(new_units)) => {
                self.compare_units(old_units, new_units, old.span, new.span)
            }
            (TypeKind::Record(old_record), TypeKind::Record(new_record)) => {
                self.compare_records(old_record, new_record)
            }
            _ => vec![self.changed(old, new)],
        }
    }

    /// Findings inside a list item or map value: the path goes through
    /// `segment`, and a witness is wrapped by `wrap`.
    fn inside(
        &self,
        findings: Vec<Finding>,
        segment: PathSegment,
        wrap: impl Fn(&Sampler<'_>, Value) -> Value,
    ) -> Vec<Finding> {
        findings
            .into_iter()
            .map(|mut finding| {
                finding.path.insert(0, segment.clone());
                finding.witness = finding.witness.map(|witness| wrap(&self.samples, witness));
                finding
            })
            .collect()
    }

    fn compare_units(
        &self,
        old: &MeasureType,
        new: &MeasureType,
        old_span: Span,
        new_span: Span,
    ) -> Vec<Finding> {
        old.units
            .iter()
            .filter(|(unit, factor)| new.units.get(*unit) != Some(*factor))
            .map(|(unit, _)| Finding {
                change: None,
                is_breaking: true,
                message: format!("the unit `{unit}` is no longer read the same way"),
                new_span: Some(new_span),
                old_span: Some(old_span),
                path: Vec::new(),
                witness: format!("1{unit}")
                    .parse()
                    .ok()
                    .map(|quantity| self.samples.value(ValueKind::Quantity(quantity))),
            })
            .collect()
    }

    /// The new type accepts a different kind of value.
    fn changed(&self, old: &TypeExpr, new: &TypeExpr) -> Finding {
        Finding {
            change: None,
            is_breaking: true,
            message: format!(
                "expected {} now, {} before",
                describe_type(new),
                describe_type(old)
            ),
            new_span: Some(new.span),
            old_span: Some(old.span),
            path: Vec::new(),
            witness: self.samples.sample(old),
        }
    }

    // --------------------------------------------------------------
    // Where clauses
    // --------------------------------------------------------------

    /// Each new clause holds when the old clauses have it word for word,
    /// or when its range holds the range the old ones allow.
    fn compare_predicates(
        &mut self,
        base: &TypeExpr,
        old: &[&Expr],
        new: &[&Expr],
    ) -> Vec<Finding> {
        let is_integer = !matches!(base.kind, TypeKind::Builtin(BuiltinType::Decimal));
        let old_range = old
            .iter()
            .filter_map(|predicate| range_of(predicate, &ExprKind::It))
            .try_fold(None, |range: Option<Range>, next| match range {
                None => Some(Some(next)),
                Some(range) => range.intersect(next).map(Some),
            })
            .flatten();
        let mut findings = Vec::new();
        for predicate in new {
            if old.iter().any(|old| same_expr(old, predicate)) {
                continue;
            }
            let new_range = range_of(predicate, &ExprKind::It);
            let mut undecided = None;
            let decided = match (&new_range, &old_range) {
                (Some(new_range), Some(old_range)) if new_range.contains(old_range) => continue,
                _ => self
                    .decider
                    .as_mut()
                    .map(|decider| decider.decide(self.new, base, old, slice::from_ref(predicate))),
            };
            let (is_breaking, witness) = match (decided, &new_range, &old_range) {
                (Some(Decision::Holds), _, _) => continue,
                (Some(Decision::Fails(witness)), new_range, old_range) => {
                    let ranged = new_range.as_ref().and_then(|new_range| {
                        escaping(new_range, old_range.as_ref(), is_integer, &self.samples)
                    });
                    (true, witness.or(ranged))
                }
                (decided, _, _) => match (&new_range, &old_range) {
                    (Some(new_range), old_range) => {
                        let old_range = old_range.clone();
                        let witness =
                            escaping(new_range, old_range.as_ref(), is_integer, &self.samples);
                        (true, witness)
                    }
                    (None, _) => {
                        undecided = Some(RefinementChange {
                            new: print_expr(predicate),
                            old: old.iter().map(|old| print_expr(old)).collect(),
                            path: None,
                            residual: refinement_residual(
                                self.new,
                                base,
                                old,
                                slice::from_ref(predicate),
                            ),
                            was_asked: decided.is_some(),
                        });
                        (false, None)
                    }
                },
            };
            findings.push(Finding {
                change: undecided,
                is_breaking,
                message: "the `where` clause rejects values the old schema accepted".to_owned(),
                new_span: Some(predicate.span),
                old_span: old.first().map(|old| old.span),
                path: Vec::new(),
                witness,
            });
        }
        findings
    }

    // --------------------------------------------------------------
    // Names
    // --------------------------------------------------------------

    /// `ty` with names resolved in `schema`, optionals dropped, and the
    /// refinements on the way gathered.
    fn unfold<'t>(&self, schema: &'t Schema, ty: &'t TypeExpr) -> Unfolded<'t> {
        let mut predicates = Vec::new();
        let mut current = ty;
        let mut seen = HashSet::new();
        loop {
            match &current.kind {
                TypeKind::Named(name) if seen.insert(name.clone()) => {
                    match schema.types.get(name) {
                        Some(decl) => current = &decl.ty,
                        None => break,
                    }
                }
                TypeKind::Optional(inner) => current = inner,
                TypeKind::Refined(refined) => {
                    predicates.push(&refined.predicate);
                    current = &refined.base;
                }
                TypeKind::Annotated(_)
                | TypeKind::Builtin(_)
                | TypeKind::Enum(_)
                | TypeKind::List(_)
                | TypeKind::Map(_)
                | TypeKind::Measure(_)
                | TypeKind::Named(_)
                | TypeKind::Record(_)
                | TypeKind::Union(_) => break,
            }
        }
        Unfolded {
            base: current,
            predicates,
        }
    }
}

// ========================================================================
// Helpers
// ========================================================================

fn has_errors(config: &Value, schema: &Schema) -> bool {
    check(config, schema)
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

/// Whether a configuration must have the field: not optional, no default.
fn is_required(field: &Field) -> bool {
    !matches!(field.ty.kind, TypeKind::Optional(_)) && field.default.is_none()
}

fn named(ty: &TypeExpr) -> Option<String> {
    if let TypeKind::Named(name) = &ty.kind {
        Some(name.clone())
    } else {
        None
    }
}

/// Values of `old` that `new` also accepts, by kind alone. `Ident` does not
/// widen to `String`, which rejects the symbols `Ident` accepts.
fn is_builtin_subtype(old: BuiltinType, new: BuiltinType) -> bool {
    old == new || (old, new) == (BuiltinType::Int, BuiltinType::Decimal)
}

/// A value the old range allows and the new one does not.
fn escaping(
    new: &Range,
    old: Option<&Range>,
    is_integer: bool,
    samples: &Sampler<'_>,
) -> Option<Value> {
    let candidates = match old {
        Some(old) => new.candidates(old),
        None => new.candidates(new),
    };
    candidates
        .iter()
        .filter(|candidate| old.is_none_or(|old| old.admits(candidate)) && !new.admits(candidate))
        .find_map(|candidate| samples.number(candidate, new.measure, is_integer))
}

/// Whether two predicates are the same, wherever each is written.
fn same_expr(a: &Expr, b: &Expr) -> bool {
    match (&a.kind, &b.kind) {
        (ExprKind::Binary(a), ExprKind::Binary(b)) => {
            a.op == b.op && same_expr(&a.lhs, &b.lhs) && same_expr(&a.rhs, &b.rhs)
        }
        (ExprKind::Call(a), ExprKind::Call(b)) => {
            a.function == b.function
                && a.args.len() == b.args.len()
                && a.args.iter().zip(&b.args).all(|(a, b)| same_expr(a, b))
        }
        (ExprKind::It, ExprKind::It) => true,
        (ExprKind::Literal(a), ExprKind::Literal(b)) => a.same_data(b),
        (ExprKind::Quantified(a), ExprKind::Quantified(b)) => {
            a.quantifier == b.quantifier
                && a.var == b.var
                && same_expr(&a.items, &b.items)
                && same_expr(&a.body, &b.body)
        }
        (ExprKind::Reference(a), ExprKind::Reference(b)) => a == b,
        (ExprKind::Every(a), ExprKind::Every(b)) => {
            a.steps == b.steps && same_expr(&a.base, &b.base)
        }
        (ExprKind::Unary(a), ExprKind::Unary(b)) => {
            a.op == b.op && same_expr(&a.operand, &b.operand)
        }
        _ => false,
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests;
