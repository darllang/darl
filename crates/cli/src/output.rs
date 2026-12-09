//! Printing diagnostics: rustc-style text for people, JSON lines for tools,
//! and a SARIF log for code scanning;
//! and deferred contracts as JSON for loaders and as SMT-LIB 2 scripts for
//! external solvers.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path as FilePath;

use color_eyre::eyre::WrapErr;
use darl::diagnostic::{Code, Diagnostic, Label, Severity, render_human};
use darl::protocol::residual_json;
use darl::sema::{Condition, Contract, residual_query};
use darl::syntax::print_expr;
use darl::value::{SourceMap, path_text};
use darl_json::to_json;
use serde_json::{Map, Value as JsonValue, json};

use super::explain::meaning;
use super::{OutputFormat, Result};

// ========================================================================
// Constants
// ========================================================================

const SARIF_SCHEMA: &str = "https://json.schemastore.org/sarif-2.1.0.json";
const SARIF_VERSION: &str = "2.1.0";
const SARIF_COLUMN_KIND: &str = "unicodeCodePoints";
const TOOL_NAME: &str = "darl";
/// Where each code's section is, from the repository's root, as a link.
const CODES_PAGE_PATH: &str = "blob/main/crates/cli/docs/codes.md";

// ========================================================================
// Reporting
// ========================================================================

/// Prints every diagnostic and returns how many are errors.
pub(crate) fn report(
    diagnostics: &[Diagnostic],
    sources: &SourceMap,
    format: OutputFormat,
) -> usize {
    match format {
        OutputFormat::Human => {
            for diagnostic in diagnostics {
                eprintln!("{}", render_human(diagnostic, sources));
            }
        }
        OutputFormat::Json => {
            for diagnostic in diagnostics {
                println!("{}", diagnostic_json(diagnostic, sources));
            }
        }
        OutputFormat::Sarif => {
            let log = sarif_log(diagnostics, sources);
            println!(
                "{}",
                serde_json::to_string_pretty(&log).expect("a JSON value serializes")
            );
        }
    }
    diagnostics
        .iter()
        .filter(|diagnostic| diagnostic.severity == Severity::Error)
        .count()
}

fn diagnostic_json(diagnostic: &Diagnostic, sources: &SourceMap) -> JsonValue {
    let labels: Vec<JsonValue> = diagnostic
        .labels
        .iter()
        .map(|label| label_json(label, sources))
        .collect();
    json!({
        "severity": diagnostic.severity.to_string(),
        "code": diagnostic.code.to_string(),
        "name": diagnostic.code.name(),
        "message": diagnostic.message,
        "labels": labels,
        "notes": diagnostic.notes,
    })
}

fn label_json(label: &Label, sources: &SourceMap) -> JsonValue {
    let source = sources.get(label.source);
    let start = source.locate(label.span.start);
    let end = source.locate(label.span.end);
    json!({
        "file": source.name(),
        "line": start.line,
        "column": start.column,
        "end_line": end.line,
        "end_column": end.column,
        "message": label.message,
    })
}

// ========================================================================
// SARIF
// ========================================================================

/// One SARIF 2.1.0 run: a rule for each code reported, with its meaning
/// and a link to its section of `docs/codes.md`, and a result for each
/// diagnostic. Columns count Unicode characters, as diagnostics do.
fn sarif_log(diagnostics: &[Diagnostic], sources: &SourceMap) -> JsonValue {
    let codes: BTreeSet<Code> = diagnostics
        .iter()
        .map(|diagnostic| diagnostic.code)
        .collect();
    let rules: Vec<JsonValue> = codes.iter().map(|code| sarif_rule(*code)).collect();
    let results: Vec<JsonValue> = diagnostics
        .iter()
        .map(|diagnostic| sarif_result(diagnostic, sources))
        .collect();
    json!({
        "$schema": SARIF_SCHEMA,
        "version": SARIF_VERSION,
        "runs": [{
            "tool": {
                "driver": {
                    "name": TOOL_NAME,
                    "version": env!("CARGO_PKG_VERSION"),
                    "informationUri": env!("CARGO_PKG_REPOSITORY"),
                    "rules": rules,
                },
            },
            "columnKind": SARIF_COLUMN_KIND,
            "results": results,
        }],
    })
}

fn sarif_rule(code: Code) -> JsonValue {
    let anchor = format!("{code}-{}", code.name()).to_lowercase();
    json!({
        "id": code.to_string(),
        "name": code.name(),
        "shortDescription": { "text": meaning(code).unwrap_or(code.name()) },
        "helpUri": format!("{}/{CODES_PAGE_PATH}#{anchor}", env!("CARGO_PKG_REPOSITORY")),
    })
}

fn sarif_result(diagnostic: &Diagnostic, sources: &SourceMap) -> JsonValue {
    let level = match diagnostic.severity {
        Severity::Error => "error",
        Severity::Info => "note",
        Severity::Warning => "warning",
    };
    let text = [diagnostic.message.as_str()]
        .into_iter()
        .chain(diagnostic.notes.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    let mut locations = diagnostic
        .labels
        .iter()
        .map(|label| sarif_location(label, sources));
    let primary: Vec<JsonValue> = locations.next().into_iter().collect();
    let related: Vec<JsonValue> = locations.collect();
    json!({
        "ruleId": diagnostic.code.to_string(),
        "level": level,
        "message": { "text": text },
        "locations": primary,
        "relatedLocations": related,
    })
}

fn sarif_location(label: &Label, sources: &SourceMap) -> JsonValue {
    let source = sources.get(label.source);
    let start = source.locate(label.span.start);
    let end = source.locate(label.span.end);
    let mut location = json!({
        "physicalLocation": {
            "artifactLocation": { "uri": source.name() },
            "region": {
                "startLine": start.line,
                "startColumn": start.column,
                "endLine": end.line,
                "endColumn": end.column,
            },
        },
    });
    if let Some(message) = &label.message {
        location["message"] = json!({ "text": message });
    }
    location
}

// ========================================================================
// Contracts
// ========================================================================

/// The deferred contracts as a JSON array: each one's path, condition, the
/// parameters and holes it needs, and the known values it reads.
pub(crate) fn contracts_json(contracts: &[Contract]) -> JsonValue {
    contracts.iter().map(contract_json).collect()
}

fn contract_json(contract: &Contract) -> JsonValue {
    let path = path_text(&contract.path);
    let condition = match &contract.condition {
        Condition::Predicate(predicate) => json!({ "where": print_expr(predicate) }),
        Condition::Type(hole_type) => json!({ "type": hole_type.name }),
    };
    let values: Map<String, JsonValue> = contract
        .values
        .iter()
        .map(|(name, value)| (name.clone(), to_json(value)))
        .collect();
    let mut json = json!({
        "path": path,
        "condition": condition,
        "needs": contract.needs,
        "values": values,
    });
    match &contract.residual {
        Some(Ok(residual)) => json["residual"] = residual_json(residual),
        Some(Err(reason)) => json["no_residual"] = JsonValue::from(reason.as_str()),
        None => {}
    }
    json
}

/// Each deferred `where` clause with an SMT-LIB form as
/// `contract-<n>.smt2` in `dir`, numbered as in the contracts JSON; the
/// others are named with the reason.
pub(crate) fn write_smt_scripts(
    dir: &FilePath,
    contracts: &[Contract],
    sources: &SourceMap,
) -> Result<()> {
    fs::create_dir_all(dir).wrap_err_with(|| format!("cannot create {}", dir.display()))?;
    for (index, contract) in contracts.iter().enumerate() {
        let number = index + 1;
        let path = path_text(&contract.path).unwrap_or_default();
        let query = contract.residual.as_ref().map(|residual| match residual {
            Ok(residual) => residual_query(residual),
            Err(reason) => Err(reason.clone()),
        });
        match query {
            Some(Ok(query)) => {
                let source = sources.get(contract.location.source);
                let at = source.locate(contract.location.span.start);
                let header = format!(
                    "; Darl contract {number}: `{path}` at {}:{}:{}, waiting for {}\n\
                     ; unsat: it holds for every binding; sat: a model is a binding that breaks it\n",
                    source.name(),
                    at.line,
                    at.column,
                    contract.needs.join(", ")
                );
                let file = dir.join(format!("contract-{number}.smt2"));
                fs::write(&file, header + &query.script())
                    .wrap_err_with(|| format!("cannot write {}", file.display()))?;
            }
            Some(Err(reason)) => {
                eprintln!("warning: contract {number} (`{path}`) has no SMT-LIB form: {reason}");
            }
            None => {}
        }
    }
    Ok(())
}
