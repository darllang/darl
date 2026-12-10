//! Checking a configuration: reads it and its schemas, layers it with the
//! environment and assignments, binds its holes, and checks it against
//! every schema that applies.

use std::mem;
use std::path::PathBuf;

use darl_core::diagnostic::{Code, Diagnostic, Severity};
use darl_core::schema::Schema;
use darl_core::sema::{
    CheckOutcome, Inline, check_with, load_schema, load_schema_text, validate_schema,
};
use darl_core::syntax::InlineTypes;
use darl_core::value::{SourceMap, Value};
use darl_kdl::apply_schema;

use super::error::{LoadError, Result};
use super::files::{ConfigSource, ReadOptions, load_files, read_files};
use super::layers::{Assignments, load_bindings, merge_with_overrides};

// ========================================================================
// Constants
// ========================================================================

const BINDS_ORIGIN: &str = "bind";
const DOCUMENT_TYPE_ORIGIN: &str = "type";
const SETS_ORIGIN: &str = "set";

// ========================================================================
// Data Structures
// ========================================================================

/// A configuration to check, with its schema and what to layer and bind.
#[derive(Debug, Clone, Default)]
pub struct Request {
    /// Warnings with these codes are left out.
    pub allowed: Vec<Code>,
    /// A file whose top-level keys fill holes, below `binds`.
    pub bind_file: Option<PathBuf>,
    /// `NAME=VALUE` fills the holes named `NAME`; the value is Darl, or
    /// else a string.
    pub binds: Vec<String>,
    /// The configuration, lowest precedence first. Each document of a lone
    /// YAML stream is checked on its own.
    pub configs: Vec<ConfigSource>,
    /// A type from the schema the whole document must match, such as
    /// `[User]`, in place of the schema's top-level fields.
    pub document_type: Option<String>,
    /// Layer the environment variables the schema claims between the
    /// configuration and `sets`.
    pub env: bool,
    pub origins: Origins,
    pub reading: Reading,
    /// The schema; when `None`, the configuration's `#:schema` line.
    pub schema: Option<SchemaSource>,
    /// `PATH=VALUE` overrides on top of the configuration, such as
    /// `server.port=80`.
    pub sets: Vec<String>,
    /// `${...}` in JSON, TOML, YAML, and KDL strings are holes.
    pub template: bool,
}

/// The names diagnostics show for text a request gives directly, such as
/// a command-line flag.
#[derive(Debug, Clone, Copy)]
pub struct Origins {
    pub binds: &'static str,
    pub document_type: &'static str,
    pub sets: &'static str,
}

/// How configuration files are read before checking.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reading {
    /// Report each value a reader rejects, and check the rest.
    PastRejections,
    /// Stop at the first value a reader rejects.
    #[default]
    Strict,
}

/// A schema to check against: a file, or text held in memory.
#[derive(Debug, Clone)]
pub enum SchemaSource {
    File(PathBuf),
    Text(SchemaText),
}

/// Schema text held in memory; its imports are read from files relative
/// to the directory `name` names.
#[derive(Debug, Clone)]
pub struct SchemaText {
    /// The name diagnostics show for it, such as `app.schema.darl`.
    pub name: String,
    pub text: String,
}

/// A checked configuration, or the problems that stopped it being checked.
pub enum Evaluation {
    Checked(CheckedConfig),
    Stopped(Vec<Diagnostic>),
}

pub struct CheckedConfig {
    /// What every schema found, combined.
    pub outcome: CheckOutcome,
    /// Each configuration as the first schema elaborates it, defaults
    /// included: one, or one per document of a YAML stream; `None` for one
    /// with errors.
    pub values: Vec<Option<Value>>,
    /// Problems that do not stop the check: an unknown directive, or a
    /// value a reader rejected and read past.
    pub warnings: Vec<Diagnostic>,
}

// ========================================================================
// Origins
// ========================================================================

impl Default for Origins {
    fn default() -> Self {
        Self {
            binds: BINDS_ORIGIN,
            document_type: DOCUMENT_TYPE_ORIGIN,
            sets: SETS_ORIGIN,
        }
    }
}

// ========================================================================
// Evaluation
// ========================================================================

/// Loads the configuration and its schemas and checks it; `Stopped` when a
/// problem in a file or a schema comes before any check.
pub fn evaluate(sources: &mut SourceMap, request: &Request) -> Result<Evaluation> {
    let options = ReadOptions {
        guided: true,
        template: request.template,
    };
    let files = match request.reading {
        Reading::PastRejections => read_files(sources, &request.configs, options)?,
        Reading::Strict => load_files(sources, &request.configs, options)?,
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
    let schema_source = request
        .schema
        .clone()
        .or_else(|| files.schema_path.clone().map(SchemaSource::File));
    if schema_source.is_none() && request.document_type.is_some() {
        return Err(LoadError::TypeWithoutSchema);
    }
    if schema_source.is_none() && inline.is_empty() {
        return Err(LoadError::NoSchema);
    }
    let document_type = request.document_type.as_deref().map(|text| Inline {
        origin: request.origins.document_type,
        text,
    });
    let loaded = match &schema_source {
        Some(SchemaSource::File(path)) => Some(load_schema(sources, path, document_type)?),
        Some(SchemaSource::Text(schema)) => Some(load_schema_text(
            sources,
            Inline {
                origin: &schema.name,
                text: &schema.text,
            },
            document_type,
        )?),
        None => None,
    };
    let schema = match loaded {
        Some(Ok(schema)) => Some(schema),
        Some(Err(diagnostics)) => return Ok(Evaluation::Stopped(diagnostics)),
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
    // The KDL guide follows the top-level fields, which a document type
    // replaces.
    if let Some(schema) = schema.as_ref().filter(|schema| schema.document.is_none()) {
        let settled: Result<Vec<Value>, Diagnostic> = files
            .layers
            .iter()
            .map(|layer| apply_schema(layer, schema))
            .collect();
        files.layers = match settled {
            Ok(layers) => layers,
            Err(diagnostic) => return Ok(Evaluation::Stopped(vec![diagnostic])),
        };
    }
    let env_schema = schema.as_ref().filter(|_| request.env);
    // Each document of a YAML stream is a configuration of its own.
    let groups = if files.stream {
        files.layers.into_iter().map(|layer| vec![layer]).collect()
    } else {
        vec![files.layers]
    };
    let mut configs = Vec::new();
    for layers in groups {
        let sets = Assignments {
            items: &request.sets,
            origin: request.origins.sets,
        };
        match merge_with_overrides(sources, layers, env_schema, sets)? {
            Ok(config) => configs.push(config),
            Err(diagnostics) => return Ok(Evaluation::Stopped(diagnostics)),
        }
    }
    let binds = Assignments {
        items: &request.binds,
        origin: request.origins.binds,
    };
    let bindings = match load_bindings(sources, binds, request.bind_file.as_deref())? {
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
        diagnostic.severity == Severity::Warning && request.allowed.contains(&diagnostic.code)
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

/// Whether any of `diagnostics` is an error.
pub fn has_errors(diagnostics: &[Diagnostic]) -> bool {
    diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error)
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
