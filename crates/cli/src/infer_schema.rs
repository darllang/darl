//! The `infer-schema` command: infer a schema from sample configurations.
//! The schema is parsed back, validated, and checked against every sample
//! before it is written, so it always accepts what it was inferred from.

use std::process::ExitCode;

use color_eyre::eyre::bail;
use darl::diagnostic::{Code, Severity};
use darl::sema::codes::{HOLE_CYCLE, HOLE_NOT_SCALAR, HOLE_TARGET_MISSING};
use darl::sema::{check, validate_schema};
use darl::syntax::{CURRENT_VERSION, PrintOptions, parse_schema, print_schema};
use darl::value::{Format, Source, SourceMap};

use super::files::{fail, write_output};
use super::inference::infer_schema;
use super::load::{ReadOptions, load_config};
use super::{InferSchemaArgs, Result};

// ========================================================================
// Constants
// ========================================================================

const INFERRED_SOURCE_NAME: &str = "inferred schema";
const STDOUT_PATH: &str = "-";

/// Problems with a sample's own holes, which no schema causes or cures; an
/// overlay such as `prod.darl` names locations only the merged files have.
const SAMPLE_HOLE_CODES: [Code; 3] = [HOLE_CYCLE, HOLE_NOT_SCALAR, HOLE_TARGET_MISSING];

// ========================================================================
// Command
// ========================================================================

/// Exits with failure, writing nothing, when a sample has errors.
pub(crate) fn run(args: &InferSchemaArgs) -> Result<ExitCode> {
    let mut sources = SourceMap::new();
    let mut samples = Vec::new();
    for path in &args.inputs {
        match load_config(
            &mut sources,
            path,
            // Repeated KDL nodes reach inference as lists, so it gives them list types.
            ReadOptions {
                guided: true,
                template: false,
            },
        )? {
            Ok(config) => samples.push(config.value),
            Err(diagnostic) => return Ok(fail(&[diagnostic], &sources)),
        }
    }
    let inferred_id = sources.add(Source::new(INFERRED_SOURCE_NAME, Format::Darl, ""));
    let schema = infer_schema(&samples, inferred_id);
    let header = format!(
        "#:darl {CURRENT_VERSION}\n# Inferred by `darl infer-schema` from {} file(s); review it before use.\n\n",
        samples.len()
    );
    let text = header + &print_schema(&schema, &PrintOptions::default());
    let reparsed_id = sources.add(Source::new(INFERRED_SOURCE_NAME, Format::Darl, &*text));
    let Ok(reparsed) = parse_schema(reparsed_id, &text) else {
        bail!("the inferred schema does not parse; this is a bug:\n{text}");
    };
    if !validate_schema(&reparsed).is_empty() {
        bail!("the inferred schema is not valid; this is a bug:\n{text}");
    }
    for (path, sample) in args.inputs.iter().zip(&samples) {
        let outcome = check(sample, &reparsed);
        let rejection = outcome.diagnostics.iter().find(|diagnostic| {
            diagnostic.severity == Severity::Error && !SAMPLE_HOLE_CODES.contains(&diagnostic.code)
        });
        if let Some(rejection) = rejection {
            bail!(
                "the inferred schema rejects {}, which it was inferred from; this is a bug: {}",
                path.display(),
                rejection.message
            );
        }
    }
    let output = args
        .output
        .as_deref()
        .filter(|path| path.as_os_str() != STDOUT_PATH);
    write_output(output, &text, args.force)?;
    Ok(ExitCode::SUCCESS)
}
