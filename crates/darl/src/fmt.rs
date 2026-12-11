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
use darl::value::{Format, Source, SourceMap};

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
pub(crate) enum Outcome {
    /// The file's text in the printer's layout.
    Changed(String),
    /// Problems that leave the file as is; a comment the printer cannot
    /// place is reported already, and adds none.
    Failed(Vec<Diagnostic>),
    /// The file is formatted already.
    Unchanged,
}

/// What formatting one text comes to, with the warnings parsing it found.
pub(crate) struct Formatted {
    pub(crate) outcome: Outcome,
    pub(crate) warnings: Vec<Diagnostic>,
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
        let formatted = format_file(&mut sources, path)?;
        report(&formatted.warnings, &sources, OutputFormat::Human);
        match formatted.outcome {
            Outcome::Changed(_) if args.check => {
                eprintln!("{} is not formatted", path.display());
                is_clean = false;
            }
            Outcome::Changed(text) => {
                fs::write(path, text)
                    .wrap_err_with(|| format!("cannot write {}", path.display()))?;
                eprintln!("formatted {}", path.display());
            }
            Outcome::Failed(diagnostics) => {
                report(&diagnostics, &sources, OutputFormat::Human);
                is_clean = false;
            }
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
pub(crate) fn is_schema(path: &Path) -> bool {
    path.file_stem()
        .is_some_and(|stem| stem.to_string_lossy().ends_with(SCHEMA_STEM_SUFFIX))
}

fn format_file(sources: &mut SourceMap, path: &Path) -> Result<Formatted> {
    let darl = path
        .extension()
        .and_then(|extension| Format::from_extension(&extension.to_string_lossy()))
        == Some(Format::Darl);
    if !darl {
        bail!("{} is not a Darl file", path.display());
    }
    let text =
        fs::read_to_string(path).wrap_err_with(|| format!("cannot read {}", path.display()))?;
    format_text(sources, &path.display().to_string(), &text, is_schema(path))
}

/// `text`, a schema when `schema`, in the printer's layout. The text is
/// registered under `name`, which diagnostics show.
pub(crate) fn format_text(
    sources: &mut SourceMap,
    name: &str,
    text: &str,
    schema: bool,
) -> Result<Formatted> {
    let id = sources.add(Source::new(name, Format::Darl, text));
    let printed = if schema {
        parse_schema_file(id, text).map(|file| {
            let printed = print_schema_file(&file, sources);
            (verify_schema(&file, &printed), printed, Vec::new())
        })
    } else {
        parse(id, text).map(|document| {
            let printed = print_config(&document, sources);
            let warnings = document.warning_diagnostics();
            (verify_config(&document, &printed), printed, warnings)
        })
    };
    let (verified, printed, warnings) = match printed {
        Ok(printed) => printed,
        Err(error) => {
            return Ok(Formatted {
                outcome: Outcome::Failed(vec![error.to_diagnostic(id)]),
                warnings: Vec::new(),
            });
        }
    };
    verified.wrap_err_with(|| format!("{name} was left as is"))?;
    let outcome = if !keeps_comments(sources.get(id), &printed)? {
        Outcome::Failed(Vec::new())
    } else if printed == text {
        Outcome::Unchanged
    } else {
        Outcome::Changed(printed)
    };
    Ok(Formatted { outcome, warnings })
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
        assert!(keeps("#a\nx = 1  #  b\n", "# a\nx = 1  #  b\n"));
        assert!(!keeps("# a\n# a\nx = 1\n", "# a\nx = 1\n"));
        assert!(!keeps("x = 1  # gone\n", "x = 1\n"));
    }
}
