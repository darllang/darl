//! Semantic analysis of configurations against schemas: schema validation,
//! then checking types, defaults, closed records, and `where` clauses, all
//! reported as diagnostics pointing at the source.
//!
//! # Architecture
//!
//! - `load`: reading a schema with every file it imports, linked into one
//! - `lint`: warnings every configuration gets, schema or not
//! - `link`: joining an imported schema's declarations to the importer's
//! - `validate`: problems in the schema itself, found before any data is read
//! - `check`: checking a configuration, from binding its holes to deferring
//!   what cannot be decided yet
//! - `eval`: predicate evaluation
//! - `residual`: deferred constraints with every known value written in
//! - `bounds`: clauses as ranges, and residuals decided by them
//! - `smt`: residuals as SMT-LIB 2 queries for external solvers
//! - `number`: exact arithmetic for predicates
//! - `units`: reading values with a schema's quantity units
//! - `describe`, `suggest`: wording for diagnostics
//! - `labels`: labels for schema spans in any linked file
//! - `codes`: the diagnostic codes semantic analysis reports

// Analysis
mod bounds;
mod check;
mod eval;
mod link;
mod lint;
mod load;
mod number;
mod residual;
mod smt;
mod units;
mod validate;

// Diagnostics
pub mod codes;
mod describe;
mod labels;
mod suggest;

// Re-exports for consumers
pub use bounds::{Measure, Range, decide_by_bounds, range_of};
pub use check::{Bindings, CheckOutcome, Condition, Contract, HoleType, check, check_with};
pub use codes::{KIND_CHANGED, PLAIN_SECRET, ROUNDED_DECIMAL, SAME_VALUE, UNSAFE_INTEGER};
pub use lint::{lint_layers, lint_value};
pub use load::{ImportError, Inline, load_schema, load_schema_text};
pub use residual::{Residual, Variable, VariableKind, Verdict, refinement_residual};
pub use smt::{SmtConstant, SmtQuery, residual_query};
pub use validate::validate_schema;

// Re-exports for tools built on the checker, such as `darl check-compat`
pub use check::{at as describe_path, describe_type};
pub use labels::schema_label;
pub use number::Number;
