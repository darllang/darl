//! What the server knows about one open file: its kind, its schema, and
//! its diagnostics, from the text the editor holds rather than the file
//! on disk, for the file and for any open schema it reads.

use std::collections::HashMap;
use std::error::Error;
use std::path::{Component, Path, PathBuf};

use darl::diagnostic::{Diagnostic, Severity};
use darl::load::{
    ConfigSource, ConfigText, Evaluation, LoadError, Reading, Request, SchemaSource, SchemaText,
    evaluate,
};
use darl::schema::Schema;
use darl::sema::{Inline, load_schema, load_schema_text, validate_schema};
use darl::value::{Format, SourceMap, Span};
use globset::{Glob, GlobSet, GlobSetBuilder};
use lsp_types::{
    Diagnostic as LspDiagnostic, DiagnosticSeverity, Location, NumberOrString, Range, Url,
};
use serde_json::{Value as Json, json};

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
/// The key of a diagnostic's data holding the text that fixes it.
pub(super) const REPLACEMENT_KEY: &str = "replacement";
/// The quotes a key or string may be written in; a fix keeps them.
const QUOTES: [char; 2] = ['"', '\''];

// ========================================================================
// Data Structures
// ========================================================================

/// What an open file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Config(Format),
    Schema,
}

/// A schema and the sources its spans point into.
pub(super) struct Loaded {
    pub(super) schema: Schema,
    pub(super) sources: SourceMap,
}

/// The client's settings: which schema checks the JSON, TOML, YAML, and
/// KDL files that cannot name one themselves.
#[derive(Default)]
pub(super) struct Settings {
    /// Where relative schema paths and patterns start.
    root: Option<PathBuf>,
    schemas: Vec<(PathBuf, GlobSet)>,
}

/// The editor's open files and the client's settings: what checking reads
/// in place of the disk.
#[derive(Default)]
pub(super) struct Workspace {
    /// The editor's text of each open file.
    pub(super) documents: HashMap<Url, String>,
    pub(super) settings: Settings,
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
                    Some(root) => normalize(&root.join(schema)),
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
// Workspace
// ========================================================================

impl Workspace {
    /// The editor's text of the file at `path`, when it is open.
    fn open_text(&self, path: &Path) -> Option<&str> {
        let uri = Url::from_file_path(path).ok()?;
        self.documents.get(&uri).map(String::as_str)
    }

    /// The schema at `path`, as the editor holds it when it is open.
    fn schema_source(&self, path: &Path) -> SchemaSource {
        match self.open_text(path) {
            Some(text) => SchemaSource::Text(SchemaText {
                name: path.display().to_string(),
                text: text.to_owned(),
            }),
            None => SchemaSource::File(path.to_owned()),
        }
    }

    /// The schema at `path`, from the editor's text when it is open; none
    /// while it has errors.
    fn load(&self, path: &Path) -> Option<Loaded> {
        match self.open_text(path) {
            Some(text) => parse_schema(path, text),
            None => {
                let mut sources = SourceMap::new();
                let schema = load_schema(&mut sources, path, None).ok()?.ok()?;
                Some(Loaded { schema, sources })
            }
        }
    }
}

// ========================================================================
// Schemas
// ========================================================================

/// The schema that checks the configuration `text` at `path`: the one its
/// `#:schema` line names, or the settings assign.
pub(super) fn schema_of(
    path: &Path,
    text: &str,
    format: Format,
    workspace: &Workspace,
) -> Option<Loaded> {
    workspace.load(&schema_path(path, text, format, &workspace.settings)?)
}

/// The schema file `text` at `path`; none while it has errors.
pub(super) fn parse_schema(path: &Path, text: &str) -> Option<Loaded> {
    let mut sources = SourceMap::new();
    let name = path.display().to_string();
    let inline = Inline {
        origin: &name,
        text,
    };
    let schema = load_schema_text(&mut sources, inline, None).ok()?.ok()?;
    Some(Loaded { schema, sources })
}

/// The path of the schema that checks the configuration `text` at `path`.
pub(super) fn schema_path(
    path: &Path,
    text: &str,
    format: Format,
    settings: &Settings,
) -> Option<PathBuf> {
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
    Some(normalize(&directory.join(written)))
}

/// Whether byte `offset` of `text` is on a `#:schema` line.
pub(super) fn on_schema_directive(text: &str, offset: usize) -> bool {
    let line_start = text[..offset].rfind('\n').map_or(0, |newline| newline + 1);
    text[line_start..]
        .trim_start()
        .starts_with(SCHEMA_DIRECTIVE)
}

/// Where `span` of the schema is, in whichever file of it holds the span.
pub(super) fn location_of(loaded: &Loaded, span: Span) -> Option<Location> {
    let (id, local) = loaded.schema.locate(span);
    let source = loaded.sources.get(id);
    Some(Location {
        uri: Url::from_file_path(source.name()).ok()?,
        range: range_of(source.text(), local.start, local.end),
    })
}

/// `path` with `.` and `..` resolved by name, as editors name open files.
fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir if normal.pop() => {}
            Component::ParentDir
            | Component::Normal(_)
            | Component::Prefix(_)
            | Component::RootDir => normal.push(component),
        }
    }
    normal
}

// ========================================================================
// Diagnostics
// ========================================================================

/// The problems in `text`, the editor's copy of the file at `path`.
pub(super) fn diagnostics(
    path: &Path,
    text: &str,
    kind: Kind,
    workspace: &Workspace,
) -> Vec<LspDiagnostic> {
    let name = path.display().to_string();
    let mut sources = SourceMap::new();
    let found = match kind {
        Kind::Schema => schema_problems(&mut sources, &name, text),
        Kind::Config(format) => config_problems(&mut sources, path, &name, text, format, workspace),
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
    workspace: &Workspace,
) -> Result<Vec<Diagnostic>, LoadError> {
    // A Darl file names its own schema. Another file is left alone unless
    // the settings give it one, since most JSON and YAML files in a
    // workspace are not Darl configurations.
    let schema_path = schema_path(path, text, format, &workspace.settings);
    if format != Format::Darl && schema_path.is_none() {
        return Ok(Vec::new());
    }
    let schema = schema_path.map(|schema| workspace.schema_source(&schema));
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
    // A suggestion replaces the text at the first label, so it is a fix
    // only when that label is in this file.
    let fix = diagnostic
        .suggestion
        .as_deref()
        .zip(
            diagnostic
                .labels
                .first()
                .filter(|label| Some(*label) == own),
        )
        .map(|(suggestion, label)| {
            let written = &text[label.span.start..label.span.end];
            json!({ REPLACEMENT_KEY: requote(written, suggestion) })
        });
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
        data: fix,
        ..LspDiagnostic::default()
    }
}

/// `replacement` in the quotes `written` has, if any, so a fix to a quoted
/// JSON key or YAML string stays quoted.
fn requote(written: &str, replacement: &str) -> String {
    let mut chars = written.chars();
    match (chars.next(), chars.next_back()) {
        (Some(open), Some(close)) if open == close && QUOTES.contains(&open) => {
            format!("{open}{replacement}{close}")
        }
        _ => replacement.to_owned(),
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

    use super::*;

    #[test]
    fn test_diagnostics_check_only_the_files_a_schema_is_assigned_to() {
        let root = std::env::temp_dir().join(format!("darl-lsp-analysis-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("app.schema.darl"), "port: Int\n").unwrap();
        let config = root.join("deploy").join("app.json");
        let kind = kind_of(&config).unwrap();
        let text = "{\"port\": \"80\"}";
        let unassigned = Workspace {
            settings: Settings::new(Some(root.clone()), None),
            ..Workspace::default()
        };
        assert!(diagnostics(&config, text, kind, &unassigned).is_empty());
        let mapping = json!({ "schemas": { "app.schema.darl": "deploy/*.json" } });
        let assigned = Workspace {
            settings: Settings::new(Some(root.clone()), Some(&mapping)),
            ..Workspace::default()
        };
        let found = diagnostics(&config, text, kind, &assigned);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(
            found[0].code,
            Some(NumberOrString::String("DRL2002".to_owned()))
        );
        fs::remove_dir_all(&root).unwrap();
    }
}
