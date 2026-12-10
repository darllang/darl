//! Checks a configuration against a schema. Defaults are inserted and
//! holes bound first; then the type pass walks the value and its type
//! together, and the predicate pass evaluates field `where` clauses against
//! the finished tree, skipping any that read a failed value.
//!
//! # Architecture
//!
//! - `bindings`: values supplied from outside the configuration, for holes
//! - `defaults`, `holes`: building the tree that gets checked
//! - `types`: the type pass
//! - `predicates`: the predicate pass, and the `contracts` it defers
//! - `report`: wording of the checker's diagnostics

// Building the tree
mod bindings;
mod defaults;
mod holes;

// Passes
mod contracts;
mod predicates;
mod report;
mod types;

// Re-exports for consumers
pub use self::bindings::Bindings;
pub use self::contracts::{Condition, Contract, HoleType};
pub use self::types::describe_type;

use crate::diagnostic::{Diagnostic, Severity};
use crate::schema::{Expr, MeasureType, Schema, TypeExpr, TypeKind};
use crate::value::{Origin, PathSegment, Span, Value, ValueKind, path_text};

use self::holes::{bind_holes, external_names};

// ========================================================================
// Data Structures
// ========================================================================

/// The result of checking: every diagnostic, the constraints deferred until
/// more is bound, and the checked configuration when nothing failed its type.
#[derive(Debug, Clone)]
pub struct CheckOutcome {
    pub contracts: Vec<Contract>,
    pub diagnostics: Vec<Diagnostic>,
    /// How many `where` clauses held, on fields and on types.
    pub proved: usize,
    pub value: Option<Value>,
}

struct Checker<'a> {
    schema: &'a Schema,
}

/// A checked value. When `errors` is not empty, the parts that failed are
/// kept as written and their paths are in `failed`.
struct Checked<'a> {
    deferred: Vec<Contract>,
    errors: Vec<Diagnostic>,
    failed: Vec<Vec<PathSegment>>,
    pending: Vec<PendingPredicate<'a>>,
    /// How many type `where` clauses held while checking this value.
    proved: usize,
    value: Value,
}

/// A field `where` clause, evaluated once the whole tree is checked.
struct PendingPredicate<'a> {
    field: String,
    predicate: &'a Expr,
    record_path: Vec<PathSegment>,
    /// The field's quantity units, which give literals compared with it a meaning.
    units: Option<&'a MeasureType>,
}

/// Results of checking a container's children, merged so one run reports
/// every problem.
#[derive(Default)]
struct Gathered<'a> {
    deferred: Vec<Contract>,
    errors: Vec<Diagnostic>,
    failed: Vec<Vec<PathSegment>>,
    pending: Vec<PendingPredicate<'a>>,
    proved: usize,
}

/// What the predicate pass finds, gathered across parameters and the configuration.
#[derive(Default)]
struct Findings {
    contracts: Vec<Contract>,
    diagnostics: Vec<Diagnostic>,
    proved: usize,
}

// ========================================================================
// Entry Point
// ========================================================================

/// Checks `value` against `schema`, which should already pass schema
/// validation, with no parameters bound.
pub fn check(value: &Value, schema: &Schema) -> CheckOutcome {
    check_with(value, schema, &Bindings::default())
}

/// Checks `value` against `schema`, filling holes from `bindings`.
pub fn check_with(value: &Value, schema: &Schema, bindings: &Bindings) -> CheckOutcome {
    // Calls of definitions stand for their bodies; validation reports any
    // that cannot be expanded.
    let expanded = (!schema.defs.is_empty()).then(|| schema.expand_defs().0);
    let schema = expanded.as_ref().unwrap_or(schema);
    let checker = Checker { schema };
    let root_type = schema
        .document
        .clone()
        .unwrap_or_else(|| TypeExpr::new(TypeKind::Record(schema.root.clone()), Span::default()));
    let defaulted = checker.insert_defaults(value, &root_type);
    // After defaults, so a hole in a schema default counts as a use.
    let hole_roots: Vec<&str> = external_names(&defaulted)
        .into_iter()
        .filter_map(|name| name.segments().next())
        .collect();
    let mut findings = Findings::default();
    for (name, member) in bindings.members() {
        if !hole_roots.contains(&name) {
            let unused = checker.unused_binding(name, member, &hole_roots);
            findings.diagnostics.push(unused);
        }
    }
    let bound = bind_holes(&defaulted, bindings);
    findings.diagnostics.extend(bound.diagnostics);
    let checked = checker.check_value(&bound.value, &root_type, &[]);
    checker.finish_checked(&checked, &mut findings);
    let has_errors = findings
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error);
    for contract in &findings.contracts {
        findings.diagnostics.push(checker.deferral(contract));
    }
    CheckOutcome {
        contracts: findings.contracts,
        diagnostics: findings.diagnostics,
        proved: findings.proved,
        value: (!has_errors).then_some(checked.value),
    }
}

// ========================================================================
// Checked
// ========================================================================

impl Checked<'_> {
    fn passed(value: Value) -> Self {
        Self {
            deferred: Vec::new(),
            errors: Vec::new(),
            failed: Vec::new(),
            pending: Vec::new(),
            proved: 0,
            value,
        }
    }

    /// `value` failed at `path`; it stays in the tree as written.
    fn failed(value: &Value, path: &[PathSegment], error: Diagnostic) -> Self {
        Self {
            errors: vec![error],
            failed: vec![path.to_vec()],
            ..Self::passed(value.clone())
        }
    }

    /// `value` stands where its reader rejected the source, which reported
    /// the problem; it fails at `path` with no error of its own, so neither
    /// a type error nor a `where` clause reading it adds to the report.
    fn rejected(value: &Value, path: &[PathSegment]) -> Self {
        Self {
            failed: vec![path.to_vec()],
            ..Self::passed(value.clone())
        }
    }

    fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }
}

// ========================================================================
// Gathered
// ========================================================================

impl<'a> Gathered<'a> {
    /// Merges a child's results and returns its value, checked or as written.
    fn take(&mut self, checked: Checked<'a>) -> Value {
        self.errors.extend(checked.errors);
        self.failed.extend(checked.failed);
        self.deferred.extend(checked.deferred);
        self.pending.extend(checked.pending);
        self.proved += checked.proved;
        checked.value
    }

    fn finish(self, value: Value) -> Checked<'a> {
        Checked {
            errors: self.errors,
            failed: self.failed,
            deferred: self.deferred,
            pending: self.pending,
            proved: self.proved,
            value,
        }
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// `value` read as `kind`; a schema default stays marked as one.
fn elaborated(value: &Value, kind: ValueKind) -> Value {
    let origin = if value.provenance.origin == Origin::Default {
        Origin::Default
    } else {
        Origin::Elaborated
    };
    Value::new(kind, value.provenance.with_origin(origin))
}

fn with_origin(value: &Value, origin: Origin) -> Value {
    Value::new(value.kind.clone(), value.provenance.with_origin(origin))
}

fn child_path(path: &[PathSegment], segment: PathSegment) -> Vec<PathSegment> {
    let mut child = path.to_vec();
    child.push(segment);
    child
}

/// Where a diagnostic applies, such as `` `server.port` ``, or `` `[1].id` ``
/// in a document that is a list.
pub fn at(path: &[PathSegment]) -> String {
    path_text(path).map_or_else(|| "top level".to_owned(), |text| format!("`{text}`"))
}

pub(crate) fn lookup<'v>(root: &'v Value, path: &[PathSegment]) -> Option<&'v Value> {
    path.iter()
        .try_fold(root, |value, segment| match (&value.kind, segment) {
            (ValueKind::Object(object), PathSegment::Key(key)) => {
                object.get(key).map(|member| &member.value)
            }
            (ValueKind::List(items), PathSegment::Index(index)) => items.get(*index),
            _ => None,
        })
}
