//! The `check-config` command: load a configuration and its schema, validate the
//! schema, check the configuration, and report every diagnostic and every
//! constraint deferred until more is bound.

use std::fs;
use std::mem;
use std::process::ExitCode;
use std::time::Duration;

use color_eyre::eyre::{WrapErr, bail};
use darl::diagnostic::{Code, Diagnostic, Label, Severity};
use darl::schema::Schema;
use darl::sema::codes::DEFERRED;
use darl::sema::{
    CheckOutcome, Condition, Contract, Inline, Verdict, check_with, decide_by_bounds, load_schema,
    validate_schema,
};
use darl::syntax::InlineTypes;
use darl::value::{SourceMap, Value};
use darl_kdl::apply_schema;

use super::explain::find_code;
use super::load::{
    Assignments, ReadOptions, load_bindings, load_files, merge_with_overrides, read_files,
};
use super::output::{contracts_json, report, write_smt_scripts};
use super::prover::{ExternalProver, describe_binding, prover_for};
use super::{BIND_FLAG, CheckConfigArgs, ConfigArgs, OutputFormat, Result, SET_FLAG, TYPE_FLAG};

// ========================================================================
// Data Structures
// ========================================================================

/// A checked configuration, or the problems that stopped it being checked.
pub(crate) enum Evaluation {
    Checked(CheckedConfig),
    Stopped(Vec<Diagnostic>),
}

/// How configuration files are read before checking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    /// Report each value a reader rejects, and check the rest.
    PastRejections,
    /// Stop at the first value a reader rejects.
    Strict,
}

pub(crate) struct CheckedConfig {
    /// What every schema found, combined.
    pub(crate) outcome: CheckOutcome,
    /// Each configuration as the first schema elaborates it, defaults
    /// included: one, or one per document of a YAML stream; `None` for one
    /// with errors.
    pub(crate) values: Vec<Option<Value>>,
    /// Problems that do not stop the check: an unknown directive, or a
    /// value a reader rejected and read past.
    pub(crate) warnings: Vec<Diagnostic>,
}

// ========================================================================
// Command
// ========================================================================

/// Exits with failure when any error is reported.
pub(crate) fn run(args: &CheckConfigArgs) -> Result<ExitCode> {
    let mut sources = SourceMap::new();
    let checked = match evaluate(&mut sources, &args.config, Reading::PastRejections)? {
        Evaluation::Checked(checked) => checked,
        Evaluation::Stopped(diagnostics) => {
            return Ok(finish(&diagnostics, &sources, args.format, ""));
        }
    };
    let mut outcome = checked.outcome;
    let timeout = Duration::from_secs(args.prover_timeout);
    let mut prover = prover_for(args.prover.as_deref(), timeout)?;
    settle(prover.as_mut(), &mut outcome);
    if let Some(path) = &args.contracts {
        let text = serde_json::to_string_pretty(&contracts_json(&outcome.contracts))?;
        fs::write(path, text + "\n")
            .wrap_err_with(|| format!("cannot write {}", path.display()))?;
    }
    if let Some(dir) = &args.smt {
        write_smt_scripts(dir, &outcome.contracts, &sources)?;
    }
    let summary = summarize(&outcome);
    let diagnostics: Vec<Diagnostic> = checked
        .warnings
        .into_iter()
        .chain(outcome.diagnostics)
        .collect();
    Ok(finish(&diagnostics, &sources, args.format, &summary))
}

/// Loads the configuration and its schemas and checks it; `Stopped` when a
/// problem in a file or a schema comes before any check. Read past
/// rejections, a value a reader rejects is reported and the rest checked.
pub(crate) fn evaluate(
    sources: &mut SourceMap,
    args: &ConfigArgs,
    reading: Reading,
) -> Result<Evaluation> {
    let allowed_codes: Vec<Code> = args
        .allow
        .iter()
        .map(|text| find_code(text))
        .collect::<Result<_>>()?;
    let options = ReadOptions {
        guided: true,
        template: args.template,
    };
    let files = match reading {
        Reading::PastRejections => read_files(sources, &args.configs, options)?,
        Reading::Strict => load_files(sources, &args.configs, options)?,
    };
    let mut files = match files {
        Ok(files) => files,
        Err(diagnostic) => return Ok(Evaluation::Stopped(vec![diagnostic])),
    };
    let mut warnings = mem::take(&mut files.problems);
    warnings.append(&mut files.warnings);
    let inline: Vec<Schema> = files
        .inline
        .iter()
        .filter_map(InlineTypes::schema)
        .collect();
    let schema_path = args.schema.clone().or_else(|| files.schema_path.clone());
    if schema_path.is_none() && args.document_type.is_some() {
        bail!(
            "`--type` names a type from a schema: pass `--schema <file>` or add a `#:schema` line"
        );
    }
    if schema_path.is_none() && inline.is_empty() {
        bail!(
            "no schema: pass `--schema <file>`, add a `#:schema` line, or write types in the file"
        );
    }
    let schema = match &schema_path {
        Some(path) => match load_schema(
            sources,
            path,
            args.document_type.as_deref().map(|text| Inline {
                origin: TYPE_FLAG,
                text,
            }),
        )? {
            Ok(schema) => Some(schema),
            Err(diagnostics) => return Ok(Evaluation::Stopped(diagnostics)),
        },
        None => None,
    };
    let schema_problems: Vec<Diagnostic> = schema
        .iter()
        .chain(&inline)
        .flat_map(validate_schema)
        .collect();
    if has_errors(&schema_problems) {
        return Ok(Evaluation::Stopped(schema_problems));
    }
    warnings.extend(schema_problems);
    // The KDL guide follows the top-level fields, which `--type` replaces.
    if let Some(schema) = schema.as_ref().filter(|schema| schema.document.is_none()) {
        let settled: Result<Vec<_>, _> = files
            .layers
            .iter()
            .map(|layer| apply_schema(layer, schema))
            .collect();
        files.layers = match settled {
            Ok(layers) => layers,
            Err(diagnostic) => return Ok(Evaluation::Stopped(vec![diagnostic])),
        };
    }
    let env_schema = schema.as_ref().filter(|_| args.env);
    // Each document of a YAML stream is a configuration of its own.
    let groups = if files.stream {
        files.layers.into_iter().map(|layer| vec![layer]).collect()
    } else {
        vec![files.layers]
    };
    let mut configs = Vec::new();
    for layers in groups {
        match merge_with_overrides(
            sources,
            layers,
            env_schema,
            Assignments {
                items: &args.sets,
                origin: SET_FLAG,
            },
        )? {
            Ok(config) => configs.push(config),
            Err(diagnostics) => return Ok(Evaluation::Stopped(diagnostics)),
        }
    }
    let bindings = match load_bindings(
        sources,
        Assignments {
            items: &args.binds,
            origin: BIND_FLAG,
        },
        args.bind_file.as_deref(),
    )? {
        Ok(bindings) => bindings,
        Err(diagnostic) => return Ok(Evaluation::Stopped(vec![diagnostic])),
    };
    let mut outcomes = Vec::new();
    let mut values = Vec::new();
    for config in &configs {
        let checked: Vec<CheckOutcome> = schema
            .iter()
            .chain(&inline)
            .map(|schema| check_with(config, schema, &bindings))
            .collect();
        values.push(checked.first().and_then(|outcome| outcome.value.clone()));
        outcomes.extend(checked);
    }
    let mut outcome = combine(outcomes);
    let allowed = |diagnostic: &Diagnostic| {
        diagnostic.severity == Severity::Warning && allowed_codes.contains(&diagnostic.code)
    };
    warnings.retain(|diagnostic| !allowed(diagnostic));
    outcome
        .diagnostics
        .retain(|diagnostic| !allowed(diagnostic));
    Ok(Evaluation::Checked(CheckedConfig {
        outcome,
        values,
        warnings,
    }))
}

fn has_errors(diagnostics: &[Diagnostic]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
}

/// Decides each deferred `where` clause that has a residual, by its ranges
/// when it compares holes with literals, else by the prover, if any. One
/// that holds for every binding is proved and no longer deferred; for the
/// others, the deferral notice says what was found.
fn settle(mut prover: Option<&mut ExternalProver>, outcome: &mut CheckOutcome) {
    let mut deferred = Vec::new();
    for contract in mem::take(&mut outcome.contracts) {
        let notice = outcome
            .diagnostics
            .iter()
            .position(|diagnostic| is_deferral_of(diagnostic, &contract));
        // The verdict, and the prover's name when the prover gave it.
        let decided = match &contract.residual {
            Some(Ok(residual)) => decide_by_bounds(residual)
                .map(|verdict| (verdict, None))
                .or_else(|| {
                    let prover = prover.as_deref_mut()?;
                    Some((prover.prove(residual), Some(prover.name().to_owned())))
                }),
            Some(Err(reason)) => prover.as_deref().map(|prover| {
                let verdict = Verdict::Unknown(format!("not asked, since {reason}"));
                (verdict, Some(prover.name().to_owned()))
            }),
            None => None,
        };
        let Some((verdict, source)) = decided else {
            deferred.push(contract);
            continue;
        };
        let finding = match verdict {
            Verdict::Holds => {
                outcome.proved += 1;
                if let Some(index) = notice {
                    outcome.diagnostics.remove(index);
                }
                continue;
            }
            Verdict::Fails(binding) => format!("fails when {}", describe_binding(&binding)),
            Verdict::Unknown(_)
                if prover
                    .as_deref()
                    .is_some_and(ExternalProver::is_unavailable) =>
            {
                deferred.push(contract);
                continue;
            }
            Verdict::Unknown(reason) => reason,
        };
        if let Some(index) = notice {
            let note = match source {
                Some(name) => format!("{name}: {finding}"),
                None => finding,
            };
            outcome.diagnostics[index].notes.push(note);
        }
        deferred.push(contract);
    }
    outcome.contracts = deferred;
}

/// Whether `diagnostic` is the notice that `contract`, a `where` clause,
/// was deferred: it points at the value, then at the clause.
fn is_deferral_of(diagnostic: &Diagnostic, contract: &Contract) -> bool {
    let Condition::Predicate(predicate) = &contract.condition else {
        return false;
    };
    diagnostic.code == DEFERRED
        && diagnostic.labels.first() == Some(&Label::at(contract.location))
        && diagnostic
            .labels
            .get(1)
            .is_some_and(|label| label.span == predicate.span)
}

/// One outcome for every schema that applied: the external one and each
/// file's own types. A diagnostic several of them report, such as a hole
/// that names nothing, is kept once.
fn combine(outcomes: Vec<CheckOutcome>) -> CheckOutcome {
    let mut combined = CheckOutcome {
        contracts: Vec::new(),
        diagnostics: Vec::new(),
        proved: 0,
        value: None,
    };
    for outcome in outcomes {
        combined.contracts.extend(outcome.contracts);
        combined.proved += outcome.proved;
        for diagnostic in outcome.diagnostics {
            if !combined.diagnostics.contains(&diagnostic) {
                combined.diagnostics.push(diagnostic);
            }
        }
    }
    combined
}

/// How many `where` clauses held and how many wait for bindings, such as
/// `; 4 constraints proved, 1 deferred`.
fn summarize(outcome: &CheckOutcome) -> String {
    let plural = |count: usize| if count == 1 { "" } else { "s" };
    let proved = outcome.proved;
    let mut summary = format!("; {proved} constraint{} proved", plural(proved));
    if !outcome.contracts.is_empty() {
        summary.push_str(&format!(", {} deferred", outcome.contracts.len()));
    }
    summary
}

/// Prints the diagnostics and, for people, a closing line ending in `summary`.
fn finish(
    diagnostics: &[Diagnostic],
    sources: &SourceMap,
    format: OutputFormat,
    summary: &str,
) -> ExitCode {
    let errors = report(diagnostics, sources, format);
    if format == OutputFormat::Human {
        match errors {
            0 => eprintln!("ok: no errors{summary}"),
            1 => eprintln!("error: 1 problem found"),
            count => eprintln!("error: {count} problems found"),
        }
    }
    if errors == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
