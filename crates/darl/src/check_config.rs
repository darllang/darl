//! The `check-config` command: load a configuration and its schema, validate the
//! schema, check the configuration, and report every diagnostic and every
//! constraint deferred until more is bound.

use std::fs;
use std::mem;
use std::process::ExitCode;
use std::time::Duration;

use color_eyre::eyre::{WrapErr, bail};
use darl::diagnostic::{Code, Diagnostic, Label};
use darl::load::{ConfigSource, Evaluation, LoadError, Origins, Reading, Request, SchemaSource};
use darl::sema::codes::DEFERRED;
use darl::sema::{CheckOutcome, Condition, Contract, Verdict, decide_by_bounds};
use darl::value::SourceMap;

use super::explain::find_code;
use super::output::{contracts_json, report, write_smt_scripts};
use super::prover::{ExternalProver, describe_binding, prover_for};
use super::{BIND_FLAG, CheckConfigArgs, ConfigArgs, OutputFormat, Result, SET_FLAG, TYPE_FLAG};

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

/// Loads the configuration the flags name, with its schemas, and checks
/// it; `Stopped` when a problem in a file or a schema comes before any
/// check.
pub(crate) fn evaluate(
    sources: &mut SourceMap,
    args: &ConfigArgs,
    reading: Reading,
) -> Result<Evaluation> {
    let allowed: Vec<Code> = args
        .allow
        .iter()
        .map(|text| find_code(text))
        .collect::<Result<_>>()?;
    let request = Request {
        allowed,
        bind_file: args.bind_file.clone(),
        binds: args.binds.clone(),
        configs: args
            .configs
            .iter()
            .cloned()
            .map(ConfigSource::File)
            .collect(),
        document_type: args.document_type.clone(),
        env: args.env,
        origins: Origins {
            binds: BIND_FLAG,
            document_type: TYPE_FLAG,
            sets: SET_FLAG,
        },
        reading,
        schema: args.schema.clone().map(SchemaSource::File),
        sets: args.sets.clone(),
        template: args.template,
    };
    match darl::load::evaluate(sources, &request) {
        Err(LoadError::NoSchema) => bail!(
            "no schema: pass `--schema <file>`, add a `#:schema` line, or write types in the file"
        ),
        Err(LoadError::TypeWithoutSchema) => bail!(
            "`--type` names a type from a schema: pass `--schema <file>` or add a `#:schema` line"
        ),
        evaluation => Ok(evaluation?),
    }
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
