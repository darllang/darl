//! The `fmt` command: rewrite Darl files, configurations and schemas, in
//! the printer's layout. A file is rewritten only when its new text means
//! the same, formats as itself, and keeps every comment; a file without a
//! `#:darl` header gets one naming the current version.

use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use color_eyre::eyre::{WrapErr, bail};
use darl::diagnostic::Diagnostic;
use darl::syntax::{
    CURRENT_VERSION, Document, PrintOptions, SchemaFile, collect_comments, collect_schema_comments,
    parse, parse_schema_file, print_document, print_schema, scan_comments,
};
use darl::value::{Format, Source, SourceId, SourceMap};

use super::load::{load_document, load_schema_file};
use super::output::report;
use super::{FmtArgs, OutputFormat, Result};

// ========================================================================
// Constants
// ========================================================================

/// The end of a schema file's stem, as in `server.schema.darl`.
const SCHEMA_STEM_SUFFIX: &str = ".schema";
const FORMATTED_NAME: &str = "formatted";

// ========================================================================
// Data Structures
// ========================================================================

/// What formatting one file comes to.
enum Outcome {
    /// The file's text in the printer's layout.
    Changed(String),
    /// Problems, reported already, that leave the file as is.
    Failed,
    /// The file is formatted already.
    Unchanged,
}

// ========================================================================
// Command
// ========================================================================

/// Formats each file in turn; fails when any file has problems, or, with
/// `--check`, is not formatted.
pub(crate) fn run(args: &FmtArgs) -> Result<ExitCode> {
    let mut sources = SourceMap::new();
    let mut is_clean = true;
    for path in &args.files {
        match format_file(&mut sources, path)? {
            Outcome::Changed(_) if args.check => {
                eprintln!("{} is not formatted", path.display());
                is_clean = false;
            }
            Outcome::Changed(text) => {
                fs::write(path, text)
                    .wrap_err_with(|| format!("cannot write {}", path.display()))?;
                eprintln!("formatted {}", path.display());
            }
            Outcome::Failed => is_clean = false,
            Outcome::Unchanged => {}
        }
    }
    Ok(if is_clean {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Schema files are named `<name>.schema.darl`.
fn is_schema(path: &Path) -> bool {
    path.file_stem()
        .is_some_and(|stem| stem.to_string_lossy().ends_with(SCHEMA_STEM_SUFFIX))
}

fn format_file(sources: &mut SourceMap, path: &Path) -> Result<Outcome> {
    let formatted = if is_schema(path) {
        format_schema(sources, path)?
    } else {
        format_config(sources, path)?
    };
    let (id, text) = match formatted {
        Ok(formatted) => formatted,
        Err(diagnostics) => {
            report(&diagnostics, sources, OutputFormat::Human);
            return Ok(Outcome::Failed);
        }
    };
    let source = sources.get(id);
    if !keeps_comments(source, &text)? {
        return Ok(Outcome::Failed);
    }
    Ok(if text == source.text() {
        Outcome::Unchanged
    } else {
        Outcome::Changed(text)
    })
}

/// A configuration's source and new text; the inner error is a problem in
/// the file.
fn format_config(
    sources: &mut SourceMap,
    path: &Path,
) -> Result<Result<(SourceId, String), Vec<Diagnostic>>> {
    let document = match load_document(sources, path)? {
        Ok(document) => document,
        Err(diagnostic) => return Ok(Err(vec![diagnostic])),
    };
    report(
        &document.warning_diagnostics(),
        sources,
        OutputFormat::Human,
    );
    let text = print_config(&document, sources);
    verify_config(&document, &text)
        .wrap_err_with(|| format!("{} was left as is", path.display()))?;
    Ok(Ok((document.source, text)))
}

/// A schema's source and new text; the inner error is a problem in the file.
fn format_schema(
    sources: &mut SourceMap,
    path: &Path,
) -> Result<Result<(SourceId, String), Vec<Diagnostic>>> {
    let file = match load_schema_file(sources, path)? {
        Ok(file) => file,
        Err(diagnostic) => return Ok(Err(vec![diagnostic])),
    };
    let text = print_schema_file(&file, sources);
    verify_schema(&file, &text).wrap_err_with(|| format!("{} was left as is", path.display()))?;
    Ok(Ok((file.schema.source, text)))
}

/// The document in the printer's layout, with its comments, header lines,
/// and own types.
fn print_config(document: &Document, sources: &SourceMap) -> String {
    let value = document.clone().into_value();
    let options = PrintOptions {
        comments: collect_comments(&value, Some(&document.inline), sources),
        inline: Some(document.inline.clone()),
        schema: document.schema.as_ref().map(|schema| schema.path.clone()),
        version: Some(document.version.unwrap_or(CURRENT_VERSION)),
        ..PrintOptions::default()
    };
    print_document(&document.root, &options)
}

/// The schema in the printer's layout, with its comments and header.
fn print_schema_file(file: &SchemaFile, sources: &SourceMap) -> String {
    let options = PrintOptions {
        comments: collect_schema_comments(&file.schema, sources),
        version: Some(file.version.unwrap_or(CURRENT_VERSION)),
        ..PrintOptions::default()
    };
    print_schema(&file.schema, &options)
}

// ========================================================================
// Verification
// ========================================================================

/// Fails unless `text` parses back to the document's data and formats as
/// itself, which also keeps the document's own types.
fn verify_config(document: &Document, text: &str) -> Result<()> {
    let mut sources = SourceMap::new();
    let id = sources.add(Source::new(FORMATTED_NAME, Format::Darl, text));
    let reparsed = parse(id, text).wrap_err("internal error: the formatted text does not parse")?;
    let original = document.clone().into_value();
    if !reparsed.clone().into_value().same_data(&original) {
        bail!("internal error: the formatted text holds different data");
    }
    if print_config(&reparsed, &sources) != text {
        bail!("internal error: formatting the formatted text changes it again");
    }
    Ok(())
}

/// Fails unless `text` parses back to a schema that prints as the original
/// does, and formats as itself.
fn verify_schema(file: &SchemaFile, text: &str) -> Result<()> {
    let mut sources = SourceMap::new();
    let id = sources.add(Source::new(FORMATTED_NAME, Format::Darl, text));
    let reparsed = parse_schema_file(id, text)
        .wrap_err("internal error: the formatted text does not parse")?;
    let plain = PrintOptions::default();
    if print_schema(&reparsed.schema, &plain) != print_schema(&file.schema, &plain) {
        bail!("internal error: the formatted text holds a different schema");
    }
    if print_schema_file(&reparsed, &sources) != text {
        bail!("internal error: formatting the formatted text changes it again");
    }
    Ok(())
}

/// Whether `text` still holds every comment in `source`; reports each one
/// it lacks, in case a comment sits where the printer cannot place it.
fn keeps_comments(source: &Source, text: &str) -> Result<bool> {
    let mut printed: HashMap<String, usize> = HashMap::new();
    for comment in
        scan_comments(text).wrap_err("internal error: the formatted text does not lex")?
    {
        *printed.entry(comment.text).or_default() += 1;
    }
    let mut is_kept = true;
    for comment in scan_comments(source.text())? {
        match printed.get_mut(&comment.text) {
            Some(count) if *count > 0 => *count -= 1,
            Some(_) | None => {
                let at = source.locate(comment.span.start);
                eprintln!(
                    "error: {}:{}:{}: `fmt` cannot keep this comment in place yet, so the file was left as is",
                    source.name(),
                    at.line,
                    at.column
                );
                is_kept = false;
            }
        }
    }
    Ok(is_kept)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn keeps(original: &str, text: &str) -> bool {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("t.darl", Format::Darl, original));
        keeps_comments(sources.get(id), text).unwrap()
    }

    #[test]
    fn test_keeps_comments_counts_each_copy_and_ignores_the_mark_spacing() {
        assert!(keeps("#a\nx: 1  #  b\n", "# a\nx: 1  #  b\n"));
        assert!(!keeps("# a\n# a\nx: 1\n", "# a\nx: 1\n"));
        assert!(!keeps("x: 1  # gone\n", "x: 1\n"));
    }
}
