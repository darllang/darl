//! The `check-schema` command: load a schema and the schemas it imports,
//! and report every problem in them, before any configuration is read.

use std::path::Path;
use std::process::ExitCode;

use darl::diagnostic::{Diagnostic, Severity};
use darl::schema::Schema;
use darl::sema::{load_schema, validate_schema};
use darl::value::SourceMap;

use super::output::report;
use super::{CheckSchemaArgs, OutputFormat, Result};

// ========================================================================
// Command
// ========================================================================

/// Fails when the schema, or a schema it imports, has an error.
pub(crate) fn run(args: &CheckSchemaArgs) -> Result<ExitCode> {
    let mut sources = SourceMap::new();
    if load_valid(&mut sources, &args.schema)?.is_none() {
        return Ok(ExitCode::FAILURE);
    }
    eprintln!("ok: {} is a valid schema", args.schema.display());
    Ok(ExitCode::SUCCESS)
}

// ========================================================================
// Loading
// ========================================================================

/// A linked, validated schema; `None` once its problems are reported.
/// Warnings are reported either way.
pub(crate) fn load_valid(sources: &mut SourceMap, path: &Path) -> Result<Option<Schema>> {
    let schema = match load_schema(sources, path, None)? {
        Ok(schema) => schema,
        Err(diagnostics) => {
            report_problems(&diagnostics, sources, path);
            return Ok(None);
        }
    };
    let problems = validate_schema(&schema);
    if problems
        .iter()
        .any(|problem| problem.severity == Severity::Error)
    {
        report_problems(&problems, sources, path);
        return Ok(None);
    }
    report(&problems, sources, OutputFormat::Human);
    Ok(Some(schema))
}

fn report_problems(diagnostics: &[Diagnostic], sources: &SourceMap, path: &Path) {
    let errors = report(diagnostics, sources, OutputFormat::Human);
    eprintln!("error: {errors} problem(s) in {}", path.display());
}
