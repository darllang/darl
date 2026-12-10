//! The `export` command: check a configuration and write it, defaults
//! included, in a format an application reads. Nothing is written unless
//! the configuration conforms completely: an error, or a constraint that
//! still waits for a hole, stops it. Nor is a value the format has no form
//! for changed to fit: JSON has no infinity or annotations, TOML no null,
//! and KDL no integer beyond 128 bits, so a configuration holding one is
//! refused.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::ExitCode;

use clap::ValueEnum;
use color_eyre::eyre::bail;
use darl::diagnostic::{Diagnostic, Severity};
use darl::sema::describe_path;
use darl::value::{Format, SourceMap};
use darl_json::write_json;
use darl_kdl::write_kdl;
use darl_toml::write_toml;
use darl_yaml::write_yaml;

use darl::load::{Evaluation, Reading};

use super::check_config::evaluate;
use super::files::{fail, write_output};
use super::output::report;
use super::{ExportArgs, ExportFormat, OutputFormat, Result};

// ========================================================================
// Constants
// ========================================================================

const STDOUT_PATH: &str = "-";

// ========================================================================
// Command
// ========================================================================

/// Exits with failure, writing nothing, unless the configuration conforms.
pub(crate) fn run(args: &ExportArgs) -> Result<ExitCode> {
    let output = args
        .output
        .as_deref()
        .filter(|path| path.as_os_str() != STDOUT_PATH);
    let to = export_format(args.to, output)?;
    let mut sources = SourceMap::new();
    let checked = match evaluate(&mut sources, &args.config, Reading::Strict)? {
        Evaluation::Checked(checked) => checked,
        Evaluation::Stopped(diagnostics) => return Ok(fail(&diagnostics, &sources)),
    };
    let outcome = checked.outcome;
    let diagnostics: Vec<Diagnostic> = checked
        .warnings
        .into_iter()
        .chain(outcome.diagnostics)
        .collect();
    let has_errors = diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error);
    if has_errors {
        return Ok(fail(&diagnostics, &sources));
    }
    if !outcome.contracts.is_empty() {
        report(&diagnostics, &sources, OutputFormat::Human);
        let needs: BTreeSet<&str> = outcome
            .contracts
            .iter()
            .flat_map(|contract| contract.needs.iter().map(String::as_str))
            .collect();
        let needs: Vec<String> = needs.iter().map(|name| format!("`{name}`")).collect();
        eprintln!(
            "error: {} constraint(s) wait for {}; bind them with `--bind`, `--bind-file`, or `--env`; nothing was written",
            outcome.contracts.len(),
            needs.join(", ")
        );
        return Ok(ExitCode::FAILURE);
    }
    report(&diagnostics, &sources, OutputFormat::Human);
    let value = match checked.values.as_slice() {
        [Some(value)] => value,
        [None] => bail!("internal error: a configuration without errors has no checked value"),
        values => bail!(
            "this YAML stream holds {} documents; export one at a time, or split it with `darl convert --split`",
            values.len()
        ),
    };
    let (written, format) = match to {
        ExportFormat::Json => (write_json(value), "JSON"),
        ExportFormat::Kdl => (write_kdl(value), "KDL"),
        ExportFormat::Toml => (write_toml(value), "TOML"),
        ExportFormat::Yaml => (write_yaml(value), "YAML"),
    };
    let text = match written {
        Ok(text) => text,
        Err(refused) => bail!(
            "{}: {}, so this configuration cannot be exported as {format}",
            describe_path(&refused.path),
            refused.reason
        ),
    };
    write_output(output, &text, args.force)?;
    Ok(ExitCode::SUCCESS)
}

// ========================================================================
// Helpers
// ========================================================================

/// The format to write: `--to`, else the one `output`'s extension names,
/// else JSON. An extension naming another format than `--to` is an error,
/// as is one naming a format export does not write, such as `.darl`.
fn export_format(to: Option<ExportFormat>, output: Option<&Path>) -> Result<ExportFormat> {
    let extension = output.and_then(|path| path.extension()?.to_str());
    let from_name = match extension.and_then(Format::from_extension) {
        None => None,
        Some(Format::Json) => Some(ExportFormat::Json),
        Some(Format::Kdl) => Some(ExportFormat::Kdl),
        Some(Format::Toml) => Some(ExportFormat::Toml),
        Some(Format::Yaml) => Some(ExportFormat::Yaml),
        Some(_) => bail!(
            "export writes JSON, KDL, TOML, or YAML, not `.{}` files",
            extension.unwrap_or_default()
        ),
    };
    match (to, from_name) {
        (Some(to), Some(named)) if to != named => bail!(
            "`--to {}` disagrees with the output file `{}`",
            to.to_possible_value()
                .expect("every format has a name")
                .get_name(),
            output
                .expect("only an output file names a format")
                .display()
        ),
        (to, named) => Ok(to.or(named).unwrap_or(ExportFormat::Json)),
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn format(to: Option<ExportFormat>, output: Option<&str>) -> Result<ExportFormat> {
        export_format(to, output.map(Path::new))
    }

    #[test]
    fn test_export_format_follows_the_output_extension_unless_told() {
        assert_eq!(format(None, None).unwrap(), ExportFormat::Json);
        assert_eq!(format(None, Some("out.toml")).unwrap(), ExportFormat::Toml);
        assert_eq!(format(None, Some("out.yml")).unwrap(), ExportFormat::Yaml);
        assert_eq!(format(None, Some("out.conf")).unwrap(), ExportFormat::Json);
        let told = Some(ExportFormat::Yaml);
        assert_eq!(format(told, Some("out.conf")).unwrap(), ExportFormat::Yaml);
        assert_eq!(format(told, Some("out.yaml")).unwrap(), ExportFormat::Yaml);
    }

    #[test]
    fn test_export_format_rejects_a_name_that_disagrees() {
        let error = format(Some(ExportFormat::Toml), Some("out.json")).unwrap_err();
        assert!(error.to_string().contains("`--to toml`"), "{error}");
        let error = format(None, Some("out.darl")).unwrap_err();
        assert!(error.to_string().contains("`.darl`"), "{error}");
    }
}
