//! The `check-compat` command: whether a new schema accepts every configuration
//! an old one accepts. A breaking change needs a new major version, or a
//! new minor version before 1.0, as Cargo reads SemVer.

use std::fs;
use std::process::ExitCode;
use std::slice;
use std::time::Duration;

use color_eyre::eyre::{WrapErr, bail};
use darl::protocol::residual_json;
use darl::schema::{Expr, Schema, TypeExpr};
use darl::sema::{Verdict, refinement_residual};
use darl::syntax::{ENTRY_SIGN, PrintOptions, parse, print_document};
use darl::value::{Format, Source, SourceMap, TypedKind, TypedValue, Value, ValueKind};
use serde_json::{Value as JsonValue, json};

use super::check_schema::load_valid;
use super::compat::{
    Decide, Decision, RefinementChange, compare_schemas, compare_schemas_deciding,
};
use super::output::report;
use super::prover::{ExternalProver, prover_for};
use super::{CheckCompatArgs, OutputFormat, Result};

// ========================================================================
// Constants
// ========================================================================

const EXAMPLE_SOURCE_NAME: &str = "example";
const EXAMPLE_INDENT: &str = "    ";
/// The hole a refinement residual names the constrained value by.
const IT_CONSTANT: &str = "it";

// ========================================================================
// Command
// ========================================================================

/// Fails when the new schema rejects a configuration the old one accepts,
/// unless the versions allow a breaking change.
pub(crate) fn run(args: &CheckCompatArgs) -> Result<ExitCode> {
    let mut sources = SourceMap::new();
    let Some(old) = load_valid(&mut sources, &args.against)? else {
        return Ok(ExitCode::FAILURE);
    };
    let Some(new) = load_valid(&mut sources, &args.new)? else {
        return Ok(ExitCode::FAILURE);
    };
    // Compared by what calls of definitions stand for, so a changed body
    // is a changed constraint.
    let (old, new) = (old.expand_defs().0, new.expand_defs().0);
    let examples = sources.add(Source::new(EXAMPLE_SOURCE_NAME, Format::Darl, ""));
    let timeout = Duration::from_secs(args.prover_timeout);
    let incompatibilities = match prover_for(args.prover.as_deref(), timeout)? {
        Some(prover) => {
            compare_schemas_deciding(&old, &new, examples, &mut ProverDecider { prover })
        }
        None => compare_schemas(&old, &new, examples),
    };
    if let Some(path) = &args.undecided {
        let changes: Vec<JsonValue> = incompatibilities
            .iter()
            .filter_map(|incompatibility| incompatibility.undecided.as_ref())
            .map(change_json)
            .collect();
        let text = serde_json::to_string_pretty(&changes)?;
        fs::write(path, text + "\n")
            .wrap_err_with(|| format!("cannot write {}", path.display()))?;
    }
    for incompatibility in &incompatibilities {
        report(
            slice::from_ref(&incompatibility.diagnostic),
            &sources,
            OutputFormat::Human,
        );
        if let Some(example) = &incompatibility.example {
            eprintln!("  for example, the old schema accepts this and the new one does not:");
            for line in print_document(example, &PrintOptions::default()).lines() {
                if line.is_empty() {
                    eprintln!();
                } else {
                    eprintln!("{EXAMPLE_INDENT}{line}");
                }
            }
            eprintln!();
        }
    }
    let count = incompatibilities.len();
    if count == 0 {
        eprintln!(
            "ok: {} accepts every configuration {} accepts",
            args.new.display(),
            args.against.display()
        );
        return Ok(ExitCode::SUCCESS);
    }
    match (version_of(&old)?, version_of(&new)?) {
        (Some(before), Some(after)) if allows_breaking(&before, &after) => {
            eprintln!(
                "note: {count} breaking change(s), allowed by the version going from {before} to {after}"
            );
            Ok(ExitCode::SUCCESS)
        }
        (Some(before), Some(after)) => {
            eprintln!(
                "error: {count} breaking change(s) need a new major version; the version goes from {before} to {after}"
            );
            Ok(ExitCode::FAILURE)
        }
        _ => {
            eprintln!(
                "error: {count} breaking change(s); declare `version` in both schemas to allow them with a new major version"
            );
            Ok(ExitCode::FAILURE)
        }
    }
}

/// An undecided change as JSON: where it applies, the old and new
/// clauses, and the residual a prover would decide.
fn change_json(change: &RefinementChange) -> JsonValue {
    let mut json = json!({
        "path": change.path,
        "old": change.old,
        "new": change.new,
        "asked": change.was_asked,
    });
    match &change.residual {
        Ok(residual) => json["residual"] = residual_json(residual),
        Err(reason) => json["no_residual"] = JsonValue::from(reason.as_str()),
    }
    json
}

fn version_of(schema: &Schema) -> Result<Option<semver::Version>> {
    let Some(version) = &schema.version else {
        return Ok(None);
    };
    match TypedValue::parse(TypedKind::SemVer, &version.text) {
        Some(TypedValue::SemVer(version)) => Ok(Some(version)),
        _ => bail!("`{}` is not a SemVer version", version.text),
    }
}

/// A new major version, or before 1.0 a new minor version.
fn allows_breaking(before: &semver::Version, after: &semver::Version) -> bool {
    after.major > before.major
        || (before.major == 0 && after.major == 0 && after.minor > before.minor)
}

// ========================================================================
// Prover
// ========================================================================

/// Decides refinement changes with an external prover.
struct ProverDecider {
    prover: ExternalProver,
}

impl Decide for ProverDecider {
    fn decide(
        &mut self,
        schema: &Schema,
        base: &TypeExpr,
        old: &[&Expr],
        new: &[&Expr],
    ) -> Decision {
        let Ok(residual) = refinement_residual(schema, base, old, new) else {
            return Decision::Unknown;
        };
        match self.prover.prove(&residual) {
            Verdict::Holds => Decision::Holds,
            Verdict::Fails(binding) => {
                let value = binding
                    .iter()
                    .find(|(name, _)| name == IT_CONSTANT)
                    .and_then(|(_, text)| read_value(text));
                Decision::Fails(value)
            }
            Verdict::Unknown(_) => Decision::Unknown,
        }
    }
}

/// A model value, written as Darl text, read back as a value.
fn read_value(text: &str) -> Option<Value> {
    let line = format!("{IT_CONSTANT} {ENTRY_SIGN} {text}");
    let mut sources = SourceMap::new();
    let id = sources.add(Source::new(EXAMPLE_SOURCE_NAME, Format::Darl, &*line));
    let document = parse(id, &line).ok()?;
    let ValueKind::Object(object) = document.into_value().kind else {
        return None;
    };
    object.get(IT_CONSTANT).map(|member| member.value.clone())
}
