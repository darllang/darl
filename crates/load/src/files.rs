//! Reading configuration files: picks the front-end by the file's
//! extension and registers every file in the source map, so diagnostics can
//! quote it.

use std::path::{Path, PathBuf};

use darl_core::diagnostic::{Diagnostic, Read};
use darl_core::sema::{lint_layers, lint_value};
use darl_core::syntax::{Document, InlineTypes, SchemaFile, parse, parse_schema_file};
use darl_core::value::{Format, Source, SourceId, SourceMap, Value};
use darl_json::{read_json, read_json_template};
use darl_kdl::{KdlOptions, read_kdl_with};
use darl_toml::{read_toml, read_toml_template};
use darl_yaml::{
    lint_yaml, read_yaml, read_yaml_documents, read_yaml_documents_template, read_yaml_template,
};

use super::error::{LoadError, Result};

// ========================================================================
// Data Structures
// ========================================================================

/// A format's translation into the IR, reading past the values its rules
/// reject.
type ReadFn = fn(SourceId, &str) -> Result<Read<Value>, Diagnostic>;

/// A configuration to read: a file, or text held in memory.
#[derive(Debug, Clone)]
pub enum ConfigSource {
    /// A file, read in the format its extension names.
    File(PathBuf),
    Text(ConfigText),
}

/// Configuration text held in memory, such as one an application embeds.
#[derive(Debug, Clone)]
pub struct ConfigText {
    pub format: Format,
    /// The name diagnostics show for it, such as `app.json`; a Darl
    /// text's `#:schema` path is relative to its directory.
    pub name: String,
    pub text: String,
}

/// How configuration files are read.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReadOptions {
    /// A schema will settle KDL shapes afterwards, with `apply_schema`, so
    /// repeated KDL nodes may be read as lists.
    pub guided: bool,
    /// `${...}` in JSON, TOML, and KDL strings are holes.
    pub template: bool,
}

/// Configuration files in the IR, lowest precedence first, with the schema
/// path the first `#:schema` line names.
pub struct Files {
    /// Each Darl file's own types.
    pub inline: Vec<InlineTypes>,
    pub layers: Vec<Value>,
    pub schema_path: Option<PathBuf>,
    /// The layers are the documents of one YAML stream, each a whole
    /// configuration of its own rather than a layer to merge (rule Y15).
    pub stream: bool,
    /// Problems the readers reported but read past; each rejected value
    /// stands in the layers as a placeholder.
    pub problems: Vec<Diagnostic>,
    pub warnings: Vec<Diagnostic>,
}

/// A configuration registered in the source map, ready to parse.
struct Registered {
    format: Format,
    id: SourceId,
    /// Where a Darl file's `#:schema` path is relative to.
    path: PathBuf,
    text: String,
}

/// A configuration in the IR, with the schema path its `#:schema` line names.
pub struct Config {
    pub schema_path: Option<PathBuf>,
    pub value: Value,
    /// The types a Darl file writes for itself.
    pub inline: Option<InlineTypes>,
    /// Errors the reader reported but read past, such as a duplicate key;
    /// each rejected value stands in `value` as a placeholder.
    pub problems: Vec<Diagnostic>,
    /// Problems that do not stop reading, such as an unknown directive.
    pub warnings: Vec<Diagnostic>,
}

// ========================================================================
// Config
// ========================================================================

impl Config {
    /// A configuration with no schema link and nothing to warn about.
    pub fn of(value: Value) -> Self {
        Self::read(Read {
            problems: Vec::new(),
            value,
        })
    }

    /// A configuration a reader read to the end, past `read.problems`.
    fn read(read: Read<Value>) -> Self {
        Self {
            inline: None,
            problems: read.problems,
            schema_path: None,
            value: read.value,
            warnings: Vec::new(),
        }
    }

    /// A Darl file at `path`, with its `#:schema` link, inline types, and
    /// the warnings parsing found.
    fn darl(document: Document, path: &Path) -> Self {
        let directory = path.parent().unwrap_or(Path::new(""));
        Self {
            inline: Some(document.inline.clone()),
            problems: Vec::new(),
            schema_path: document.schema_path(directory),
            warnings: document.warning_diagnostics(),
            value: document.into_value(),
        }
    }

    /// The configuration, or the first problem read past, for a caller that
    /// stops at the first problem.
    fn into_strict(self) -> std::result::Result<Self, Diagnostic> {
        match self.problems.first() {
            Some(problem) => Err(problem.clone()),
            None => Ok(self),
        }
    }
}

// ========================================================================
// Loading
// ========================================================================

/// Reads a configuration; the inner error is a problem in the file's
/// content. Darl has holes of its own whatever `options` say.
pub fn load_config(
    sources: &mut SourceMap,
    path: &Path,
    options: ReadOptions,
) -> Result<Result<Config, Diagnostic>> {
    Ok(read_config(sources, path, options)?.and_then(Config::into_strict))
}

/// Like `load_config`, reading past the values the format's rules reject:
/// each is a problem in `Config::problems` and a placeholder in the value.
pub fn read_config(
    sources: &mut SourceMap,
    path: &Path,
    options: ReadOptions,
) -> Result<Result<Config, Diagnostic>> {
    let format = format_of(path)?;
    let (id, text) = read_source(sources, path, format)?;
    Ok(parse_config(id, &text, format, path, options))
}

/// The configuration `text` in `format`, registered as `id`; `path` is
/// where a Darl file's `#:schema` path is relative to.
fn parse_config(
    id: SourceId,
    text: &str,
    format: Format,
    path: &Path,
    options: ReadOptions,
) -> Result<Config, Diagnostic> {
    let (json, toml, yaml): (ReadFn, ReadFn, ReadFn) = if options.template {
        (read_json_template, read_toml_template, read_yaml_template)
    } else {
        (read_json, read_toml, read_yaml)
    };
    let kdl_options = KdlOptions {
        repeats_as_lists: options.guided,
        template: options.template,
    };
    match format {
        Format::Json => json(id, text).map(Config::read),
        Format::Darl => parse(id, text)
            .map(|document| Config::darl(document, path))
            .map_err(|error| error.to_diagnostic(id)),
        Format::Toml => toml(id, text).map(Config::read),
        Format::Kdl => read_kdl_with(id, text, kdl_options).map(Config::read),
        Format::Yaml => yaml(id, text).map(Config::read),
        Format::Env => unreachable!("registering a source refuses the environment format"),
    }
}

/// Every document of a YAML stream, each a value of its own (rule Y15).
pub fn load_documents(
    sources: &mut SourceMap,
    path: &Path,
    template: bool,
) -> Result<Result<Vec<Value>, Diagnostic>> {
    Ok(read_documents(sources, path, template)?.and_then(Read::into_strict))
}

/// Like `load_documents`, reading past the values YAML's rules reject.
pub fn read_documents(
    sources: &mut SourceMap,
    path: &Path,
    template: bool,
) -> Result<Result<Read<Vec<Value>>, Diagnostic>> {
    if format_of(path)? != Format::Yaml {
        return Err(LoadError::NotFormat {
            path: path.to_owned(),
            expected: "YAML",
        });
    }
    let (id, text) = read_source(sources, path, Format::Yaml)?;
    Ok(if template {
        read_yaml_documents_template(id, &text)
    } else {
        read_yaml_documents(id, &text)
    })
}

/// Reads a Darl file as a document, with its comments' spans and
/// directives; the inner error is a syntax problem in it.
pub fn load_document(sources: &mut SourceMap, path: &Path) -> Result<Result<Document, Diagnostic>> {
    if format_of(path)? != Format::Darl {
        return Err(LoadError::NotFormat {
            path: path.to_owned(),
            expected: "a Darl file",
        });
    }
    let (id, text) = read_source(sources, path, Format::Darl)?;
    Ok(parse(id, &text).map_err(|error| error.to_diagnostic(id)))
}

/// Reads a schema file with its header, without following its imports;
/// the inner error is a syntax problem in it.
pub fn load_schema_file(
    sources: &mut SourceMap,
    path: &Path,
) -> Result<Result<SchemaFile, Diagnostic>> {
    let (id, text) = read_source(sources, path, Format::Darl)?;
    Ok(parse_schema_file(id, &text).map_err(|error| error.to_diagnostic(id)))
}

/// Reads the configuration files, lowest precedence first. The schema
/// path is the first `#:schema` line among them. A lone YAML file is read
/// as a stream of documents.
pub fn load_files(
    sources: &mut SourceMap,
    configs: &[ConfigSource],
    options: ReadOptions,
) -> Result<Result<Files, Diagnostic>> {
    Ok(
        read_files(sources, configs, options)?.and_then(|files| match files.problems.first() {
            Some(problem) => Err(problem.clone()),
            None => Ok(files),
        }),
    )
}

/// Like `load_files`, reading past the values each format's rules reject:
/// every configuration is read to the end, and its problems gathered in
/// `Files::problems`.
pub fn read_files(
    sources: &mut SourceMap,
    configs: &[ConfigSource],
    options: ReadOptions,
) -> Result<Result<Files, Diagnostic>> {
    let mut files = Files {
        inline: Vec::new(),
        layers: Vec::new(),
        problems: Vec::new(),
        schema_path: None,
        stream: false,
        warnings: Vec::new(),
    };
    let registered: Vec<Registered> = configs
        .iter()
        .map(|config| register(sources, config))
        .collect::<Result<_>>()?;
    if let [only] = registered.as_slice()
        && only.format == Format::Yaml
    {
        let read = if options.template {
            read_yaml_documents_template(only.id, &only.text)
        } else {
            read_yaml_documents(only.id, &only.text)
        };
        return Ok(read.map(|read| {
            files.warnings = read.value.iter().flat_map(lint_file).collect();
            files.layers = read.value;
            files.problems = read.problems;
            files.stream = true;
            files
        }));
    }
    for config in &registered {
        match parse_config(
            config.id,
            &config.text,
            config.format,
            &config.path,
            options,
        ) {
            Ok(config) => {
                files.schema_path = files.schema_path.or(config.schema_path);
                files.layers.push(config.value);
                files.problems.extend(config.problems);
                files.warnings.extend(config.warnings);
                files.inline.extend(config.inline);
            }
            Err(diagnostic) => return Ok(Err(diagnostic)),
        }
    }
    for layer in &files.layers {
        files.warnings.extend(lint_file(layer));
    }
    files.warnings.extend(lint_layers(&files.layers));
    Ok(Ok(files))
}

// ========================================================================
// Helpers
// ========================================================================

/// Registers `config` in `sources`: reads a file, or adds text as it is.
fn register(sources: &mut SourceMap, config: &ConfigSource) -> Result<Registered> {
    match config {
        ConfigSource::File(path) => {
            let format = format_of(path)?;
            let (id, text) = read_source(sources, path, format)?;
            Ok(Registered {
                format,
                id,
                path: path.clone(),
                text,
            })
        }
        ConfigSource::Text(config) => {
            if config.format == Format::Env {
                return Err(LoadError::NotFormat {
                    path: PathBuf::from(&config.name),
                    expected: "a configuration file format",
                });
            }
            let id = sources.add(Source::new(&*config.name, config.format, &*config.text));
            Ok(Registered {
                format: config.format,
                id,
                path: PathBuf::from(&config.name),
                text: config.text.clone(),
            })
        }
    }
}

/// The format `path`'s extension names.
fn format_of(path: &Path) -> Result<Format> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    Format::from_extension(extension).ok_or_else(|| LoadError::UnknownFormat {
        path: path.to_owned(),
    })
}

/// Reads `path` and registers it in `sources` as `format`.
fn read_source(sources: &mut SourceMap, path: &Path, format: Format) -> Result<(SourceId, String)> {
    sources
        .add_file(path, format)
        .map_err(|source| LoadError::Read {
            path: path.to_owned(),
            source,
        })
}

/// Warnings about one file's value, those any format gets and YAML's own,
/// in the order they appear in the file.
fn lint_file(value: &Value) -> Vec<Diagnostic> {
    let mut warnings = lint_value(value);
    warnings.extend(lint_yaml(value));
    warnings.sort_by_key(|warning| warning.labels.first().map(|label| label.span.start));
    warnings
}
