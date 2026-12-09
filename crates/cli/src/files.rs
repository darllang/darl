//! Command output: written to a file or standard output, never over an
//! existing file unless asked; or nothing written, with the reasons.

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use color_eyre::eyre::{WrapErr, bail};
use darl::diagnostic::Diagnostic;
use darl::value::SourceMap;

use super::output::report;
use super::{OutputFormat, Result};

// ========================================================================
// Writing
// ========================================================================

/// Writes `text` to `path`, or to standard output when there is none; an
/// existing file is replaced only with `force`.
pub(crate) fn write_output(path: Option<&Path>, text: &str, force: bool) -> Result<()> {
    let Some(path) = path else {
        io::stdout().write_all(text.as_bytes())?;
        return Ok(());
    };
    if path.exists() && !force {
        bail!(
            "{} already exists; pass `--force` to overwrite it",
            path.display()
        );
    }
    fs::write(path, text).wrap_err_with(|| format!("cannot write {}", path.display()))?;
    eprintln!("wrote {}", path.display());
    Ok(())
}

/// Reports why a command wrote nothing, and fails.
pub(crate) fn fail(diagnostics: &[Diagnostic], sources: &SourceMap) -> ExitCode {
    let errors = report(diagnostics, sources, OutputFormat::Human);
    eprintln!("error: {errors} problem(s) found; nothing was written");
    ExitCode::FAILURE
}
