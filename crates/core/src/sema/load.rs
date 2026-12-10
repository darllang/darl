//! Reading a schema with every schema it imports, linked into one: each
//! file's spans are moved past the files before it, so a diagnostic can
//! tell which file a span is in.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::{fs, io};

use thiserror::Error;

use crate::diagnostic::{Diagnostic, Label};
use crate::schema::{Import, Schema};
use crate::syntax::{parse_schema, parse_type};
use crate::value::{Format, Source, SourceId, SourceMap};

use super::codes::IMPORT_CYCLE;
use super::link::link;

// ========================================================================
// Data Structures
// ========================================================================

/// A schema file that could not be read, as opposed to a problem in it.
#[derive(Debug, Error)]
pub enum ImportError {
    /// A schema imports a file that cannot be read.
    #[error("{importer} imports {target}")]
    Import {
        importer: PathBuf,
        target: PathBuf,
        #[source]
        source: Box<ImportError>,
    },
    #[error("cannot read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// The result of reading schema files; the error is about a file, not its
/// content.
type Result<T, E = ImportError> = std::result::Result<T, E>;

/// Text given directly rather than in a file, such as a command-line
/// argument, with the name diagnostics show for it.
#[derive(Debug, Clone, Copy)]
pub struct Inline<'a> {
    pub origin: &'a str,
    pub text: &'a str,
}

/// Links imported schemas into one, giving each file its own range of spans.
#[derive(Default)]
struct Linker {
    /// The files linked so far, so a file imported twice is linked once.
    linked: HashSet<PathBuf>,
    /// Where the next file's spans begin, past every span before it.
    next_base: usize,
    problems: Vec<Diagnostic>,
}

// ========================================================================
// Loading
// ========================================================================

/// Reads a schema and every schema it imports, linked into one, with
/// `document_type` as the type a whole document must match when given, such
/// as `[User]`; the inner errors are problems in those files or that type.
pub fn load_schema(
    sources: &mut SourceMap,
    path: &Path,
    document_type: Option<Inline<'_>>,
) -> Result<Result<Schema, Vec<Diagnostic>>> {
    let (id, text) = read_source(sources, path)?;
    let stack = vec![canonical(path)?];
    link_schema(sources, id, &text, path, stack, document_type)
}

/// Like `load_schema`, for a schema held as text rather than in a file,
/// such as one an application embeds. Its imports are read from files,
/// relative to the directory `schema.origin` names, if any.
pub fn load_schema_text(
    sources: &mut SourceMap,
    schema: Inline<'_>,
    document_type: Option<Inline<'_>>,
) -> Result<Result<Schema, Vec<Diagnostic>>> {
    let id = sources.add(Source::new(schema.origin, Format::Darl, schema.text));
    let path = Path::new(schema.origin);
    link_schema(sources, id, schema.text, path, Vec::new(), document_type)
}

/// Parses the schema `text`, registered as `id`, and links what it imports,
/// relative to `path`; `stack` holds the files already on the way here.
fn link_schema(
    sources: &mut SourceMap,
    id: SourceId,
    text: &str,
    path: &Path,
    mut stack: Vec<PathBuf>,
    document_type: Option<Inline<'_>>,
) -> Result<Result<Schema, Vec<Diagnostic>>> {
    let mut linker = Linker {
        next_base: text.len() + 1,
        ..Linker::default()
    };
    let mut schema = match parse_schema(id, text) {
        Ok(schema) => schema,
        Err(error) => return Ok(Err(vec![error.to_diagnostic(id)])),
    };
    let imports = schema.imports.clone();
    linker.link_imports(sources, &mut schema, &imports, path, &mut stack)?;
    if let Some(Inline { origin, text }) = document_type {
        let id = sources.add(Source::new(origin, Format::Darl, text));
        match parse_type(id, text) {
            Ok(ty) => schema.link_document_type(ty, id, linker.next_base),
            Err(error) => linker.problems.push(error.to_diagnostic(id)),
        }
    }
    Ok(if linker.problems.is_empty() {
        Ok(schema)
    } else {
        Err(linker.problems)
    })
}

// ========================================================================
// Linker
// ========================================================================

impl Linker {
    /// Links `imports`, written in the file at `path`, and what they import
    /// in turn, into `root`; `stack` holds the files on the way here.
    fn link_imports(
        &mut self,
        sources: &mut SourceMap,
        root: &mut Schema,
        imports: &[Import],
        path: &Path,
        stack: &mut Vec<PathBuf>,
    ) -> Result<()> {
        let directory = path.parent().unwrap_or(Path::new(""));
        for import in imports {
            let target: PathBuf = directory
                .join(&import.path)
                .components()
                .filter(|component| *component != Component::CurDir)
                .collect();
            let file = canonical(&target).map_err(|source| ImportError::Import {
                importer: path.to_owned(),
                target: target.clone(),
                source: Box::new(source),
            })?;
            if stack.contains(&file) {
                let message = format!("importing `{}` leads back to this file", import.path);
                let (source, span) = root.locate(import.span);
                self.problems.push(
                    Diagnostic::error(IMPORT_CYCLE, message).with_label(Label::new(source, span)),
                );
                continue;
            }
            if !self.linked.insert(file.clone()) {
                continue;
            }
            let Some(imported) = self.parse(sources, root, &target)? else {
                continue;
            };
            let nested = imported.imports.clone();
            stack.push(file);
            self.link_imports(sources, root, &nested, &target, stack)?;
            stack.pop();
            self.problems.extend(link(root, imported, import.span));
        }
        Ok(())
    }

    /// Parses the schema at `path` with its spans moved past every file
    /// before it, so `root` can locate them; a syntax error is recorded.
    fn parse(
        &mut self,
        sources: &mut SourceMap,
        root: &mut Schema,
        path: &Path,
    ) -> Result<Option<Schema>> {
        let (id, text) = read_source(sources, path)?;
        let base = self.next_base;
        self.next_base += text.len() + 1;
        match parse_schema(id, &text) {
            Ok(mut schema) => {
                schema.move_spans(base);
                root.origins.extend(schema.origins.iter().copied());
                Ok(Some(schema))
            }
            Err(error) => {
                self.problems.push(error.to_diagnostic(id));
                Ok(None)
            }
        }
    }
}

// ========================================================================
// Helpers
// ========================================================================

fn canonical(path: &Path) -> Result<PathBuf> {
    fs::canonicalize(path).map_err(|source| read_error(path, source))
}

/// Reads the schema file at `path` into `sources`.
fn read_source(sources: &mut SourceMap, path: &Path) -> Result<(SourceId, String)> {
    sources
        .add_file(path, Format::Darl)
        .map_err(|source| read_error(path, source))
}

fn read_error(path: &Path, source: io::Error) -> ImportError {
    ImportError::Read {
        path: path.to_owned(),
        source,
    }
}
