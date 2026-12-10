//! What the server knows about one open file: its kind, its schema, and
//! its diagnostics, from the text the editor holds rather than the file
//! on disk.

use std::error::Error;
use std::path::{Path, PathBuf};

use darl::diagnostic::{Diagnostic, Severity};
use darl::schema::Schema;
use darl::sema::{Inline, load_schema, load_schema_text, validate_schema};
use darl::value::{Format, SourceMap};
use darl_load::{
    ConfigSource, ConfigText, Evaluation, LoadError, Reading, Request, SchemaSource, evaluate,
};
use globset::{Glob, GlobSet, GlobSetBuilder};
use lsp_types::{Diagnostic as LspDiagnostic, DiagnosticSeverity, NumberOrString, Range};
use serde_json::Value as Json;

use super::position::range_of;
use crate::fmt::is_schema;

// ========================================================================
// Constants
// ========================================================================

/// The name diagnostics give as their source.
const SOURCE: &str = "darl";
const SCHEMA_DIRECTIVE: &str = "#:schema";
const COMMENT_MARK: &str = "#";
/// The settings key mapping schema files to the files they check.
const SCHEMAS_SETTING: &str = "schemas";

// ========================================================================
// Data Structures
// ========================================================================

/// What an open file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Config(Format),
    Schema,
}

/// The client's settings: which schema checks the JSON, TOML, YAML, and
/// KDL files that cannot name one themselves.
#[derive(Default)]
pub(super) struct Settings {
    /// Where relative schema paths and patterns start.
    root: Option<PathBuf>,
    schemas: Vec<(PathBuf, GlobSet)>,
}

// ========================================================================
// Kinds
// ========================================================================

/// The kind of the file at `path`, from its name; `None` for a file the
/// server does not read.
pub(super) fn kind_of(path: &Path) -> Option<Kind> {
    let format = Format::from_extension(&path.extension()?.to_string_lossy())?;
    Some(if format == Format::Darl && is_schema(path) {
        Kind::Schema
    } else {
        Kind::Config(format)
    })
}

// ========================================================================
// Settings
// ========================================================================

impl Settings {
    /// Settings from `{"schemas": {"app.schema.darl": ["deploy/*.yaml"]}}`,
    /// where a schema may map to one pattern or a list; a schema with a
    /// pattern that does not parse is left out.
    pub(super) fn new(root: Option<PathBuf>, value: Option<&Json>) -> Self {
        let mapping = value
            .and_then(|value| value.get(SCHEMAS_SETTING))
            .and_then(Json::as_object);
        let schemas = mapping
            .into_iter()
            .flatten()
            .filter_map(|(schema, patterns)| {
                let patterns = match patterns {
                    Json::String(pattern) => vec![pattern.as_str()],
                    Json::Array(items) => items.iter().filter_map(Json::as_str).collect(),
                    Json::Bool(_) | Json::Null | Json::Number(_) | Json::Object(_) => return None,
                };
                let mut set = GlobSetBuilder::new();
                for pattern in patterns {
                    set.add(Glob::new(pattern).ok()?);
                }
                let path = match &root {
                    Some(root) => root.join(schema),
                    None => PathBuf::from(schema),
                };
                Some((path, set.build().ok()?))
            })
            .collect();
        Self { root, schemas }
    }

    /// The schema a pattern assigns to `path`, matched relative to the root.
    fn schema_for(&self, path: &Path) -> Option<&Path> {
        let relative = self
            .root
            .as_deref()
            .and_then(|root| path.strip_prefix(root).ok())
            .unwrap_or(path);
        self.schemas
            .iter()
            .find(|(_, patterns)| patterns.is_match(relative))
            .map(|(schema, _)| schema.as_path())
    }
}

// ========================================================================
// Schemas
// ========================================================================

/// The schema that checks the configuration `text` at `path`: the one its
/// `#:schema` line names, or the settings assign. A schema with errors
/// gives none.
pub(super) fn schema_of(
    path: &Path,
    text: &str,
    format: Format,
    settings: &Settings,
) -> Option<Schema> {
    let schema_path = schema_path(path, text, format, settings)?;
    let mut sources = SourceMap::new();
    load_schema(&mut sources, &schema_path, None).ok()?.ok()
}

fn schema_path(path: &Path, text: &str, format: Format, settings: &Settings) -> Option<PathBuf> {
    if format != Format::Darl {
        return settings.schema_for(path).map(Path::to_owned);
    }
    // Read from the text, which may not parse while it is being typed.
    let written = text
        .lines()
        .map(str::trim)
        .take_while(|line| line.is_empty() || line.starts_with(COMMENT_MARK))
        .find_map(|line| line.strip_prefix(SCHEMA_DIRECTIVE))?
        .trim();
    let directory = path.parent().unwrap_or(Path::new(""));
    Some(directory.join(written))
}

// ========================================================================
// Diagnostics
// ========================================================================

/// The problems in `text`, the editor's copy of the file at `path`.
pub(super) fn diagnostics(
    path: &Path,
    text: &str,
    kind: Kind,
    settings: &Settings,
) -> Vec<LspDiagnostic> {
    let name = path.display().to_string();
    let mut sources = SourceMap::new();
    let found = match kind {
        Kind::Schema => schema_problems(&mut sources, &name, text),
        Kind::Config(format) => config_problems(&mut sources, path, &name, text, format, settings),
    };
    match found {
        Ok(found) => found
            .iter()
            .map(|diagnostic| to_lsp(diagnostic, &sources, &name, text))
            .collect(),
        Err(error) => vec![LspDiagnostic {
            message: error_chain(&error),
            severity: Some(DiagnosticSeverity::ERROR),
            source: Some(SOURCE.to_owned()),
            ..LspDiagnostic::default()
        }],
    }
}

fn schema_problems(
    sources: &mut SourceMap,
    name: &str,
    text: &str,
) -> Result<Vec<Diagnostic>, LoadError> {
    let inline = Inline { origin: name, text };
    Ok(match load_schema_text(sources, inline, None)? {
        Ok(schema) => validate_schema(&schema),
        Err(diagnostics) => diagnostics,
    })
}

fn config_problems(
    sources: &mut SourceMap,
    path: &Path,
    name: &str,
    text: &str,
    format: Format,
    settings: &Settings,
) -> Result<Vec<Diagnostic>, LoadError> {
    // A Darl file names its own schema. Another file is left alone unless
    // the settings give it one, since most JSON and YAML files in a
    // workspace are not Darl configurations.
    let schema = match format {
        Format::Darl => None,
        Format::Env | Format::Json | Format::Kdl | Format::Toml | Format::Yaml => {
            match settings.schema_for(path) {
                Some(schema) => Some(SchemaSource::File(schema.to_owned())),
                None => return Ok(Vec::new()),
            }
        }
    };
    let request = Request {
        configs: vec![ConfigSource::Text(ConfigText {
            format,
            name: name.to_owned(),
            text: text.to_owned(),
        })],
        reading: Reading::PastRejections,
        schema,
        ..Request::default()
    };
    match evaluate(sources, &request) {
        Ok(Evaluation::Checked(checked)) => {
            let mut found = checked.warnings;
            found.extend(checked.outcome.diagnostics);
            Ok(found)
        }
        Ok(Evaluation::Stopped(diagnostics)) => Ok(diagnostics),
        Err(LoadError::NoSchema) => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// `diagnostic` placed at its first label in the file; labels elsewhere,
/// such as in the schema, and notes join the message.
fn to_lsp(diagnostic: &Diagnostic, sources: &SourceMap, name: &str, text: &str) -> LspDiagnostic {
    let own = diagnostic
        .labels
        .iter()
        .find(|label| sources.get(label.source).name() == name);
    let mut message = diagnostic.message.clone();
    if let Some(label_message) = own.and_then(|label| label.message.as_ref()) {
        message.push_str(&format!("\n{label_message}"));
    }
    for label in &diagnostic.labels {
        let source = sources.get(label.source);
        if source.name() == name {
            continue;
        }
        let at = source.locate(label.span.start);
        let note = label.message.as_deref().unwrap_or_default();
        message.push_str(&format!(
            "\n{}:{}:{}: {note}",
            source.name(),
            at.line,
            at.column
        ));
    }
    for note in &diagnostic.notes {
        message.push_str(&format!("\nnote: {note}"));
    }
    LspDiagnostic {
        code: Some(NumberOrString::String(diagnostic.code.to_string())),
        message,
        range: own.map_or(Range::default(), |label| {
            range_of(text, label.span.start, label.span.end)
        }),
        severity: Some(match diagnostic.severity {
            Severity::Error => DiagnosticSeverity::ERROR,
            Severity::Info => DiagnosticSeverity::INFORMATION,
            Severity::Warning => DiagnosticSeverity::WARNING,
        }),
        source: Some(SOURCE.to_owned()),
        ..LspDiagnostic::default()
    }
}

/// `error` and each error that caused it, as `cannot read x: not found`.
fn error_chain(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        text.push_str(&format!(": {error}"));
        cause = error.source();
    }
    text
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;

    #[test]
    fn test_diagnostics_check_only_the_files_a_schema_is_assigned_to() {
        let root = std::env::temp_dir().join(format!("darl-lsp-analysis-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("app.schema.darl"), "port: Int\n").unwrap();
        let config = root.join("deploy").join("app.json");
        let kind = kind_of(&config).unwrap();
        let text = "{\"port\": \"80\"}";
        let unassigned = Settings::new(Some(root.clone()), None);
        assert!(diagnostics(&config, text, kind, &unassigned).is_empty());
        let mapping = json!({ "schemas": { "app.schema.darl": "deploy/*.json" } });
        let assigned = Settings::new(Some(root.clone()), Some(&mapping));
        let found = diagnostics(&config, text, kind, &assigned);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            found[0].code,
            Some(NumberOrString::String("DRL2002".to_owned()))
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
