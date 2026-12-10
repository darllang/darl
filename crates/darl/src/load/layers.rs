//! Layering a configuration: its files, then the environment variables its
//! schema claims, then assignments on top; and the bindings for its holes.

use std::env;
use std::path::Path;

use darl_core::diagnostic::Diagnostic;
use darl_core::schema::Schema;
use darl_core::sema::Bindings;
use darl_core::syntax::parse_assignments;
use darl_core::value::{Format, Source, SourceMap, Value, merge_layers};

use super::env::{EnvClaims, parse_env, render_env};
use super::error::{LoadError, Result};
use super::files::{ReadOptions, load_config};

// ========================================================================
// Constants
// ========================================================================

const ENV_SOURCE_NAME: &str = "environment";

// ========================================================================
// Data Structures
// ========================================================================

/// `PATH=VALUE` assignments, such as `server.port=80`, with the name
/// diagnostics show for where they were given, such as `--set`.
#[derive(Debug, Clone, Copy)]
pub struct Assignments<'a> {
    pub items: &'a [String],
    pub origin: &'a str,
}

// ========================================================================
// Layering
// ========================================================================

/// Merges the files with the process environment, when `env_schema` is
/// given to say which variables it claims, and then `sets` on top.
pub fn merge_with_overrides(
    sources: &mut SourceMap,
    files: Vec<Value>,
    env_schema: Option<&Schema>,
    sets: Assignments<'_>,
) -> Result<Result<Value, Vec<Diagnostic>>> {
    let mut layers = files;
    if let Some(schema) = env_schema {
        let claims = EnvClaims::from_schema(schema);
        let variables = env::vars_os().filter_map(|(name, value)| {
            Some((name.into_string().ok()?, value.into_string().ok()?))
        });
        let text = render_env(variables, &claims);
        let id = sources.add(Source::new(ENV_SOURCE_NAME, Format::Env, &*text));
        match parse_env(id, &text, &claims) {
            Ok(layer) => layers.push(layer),
            Err(diagnostics) => return Ok(Err(diagnostics)),
        }
    }
    match parse_assignments(sources, sets.origin, sets.items)? {
        Ok(assignments) => layers.extend(assignments),
        Err(diagnostic) => return Ok(Err(vec![diagnostic])),
    }
    let merged = merge_layers(layers).ok_or(LoadError::NoConfiguration)?;
    Ok(Ok(merged.value))
}

/// Reads hole bindings: `binds`, highest precedence, and the top-level
/// keys of `bind_file`; the inner error is a problem in a value or in the
/// file.
pub fn load_bindings(
    sources: &mut SourceMap,
    binds: Assignments<'_>,
    bind_file: Option<&Path>,
) -> Result<Result<Bindings, Diagnostic>> {
    let mut layers = match parse_assignments(sources, binds.origin, binds.items)? {
        Ok(layers) => layers,
        Err(diagnostic) => return Ok(Err(diagnostic)),
    };
    if let Some(path) = bind_file {
        match load_config(sources, path, ReadOptions::default())? {
            Ok(config) => layers.push(config.value),
            Err(diagnostic) => return Ok(Err(diagnostic)),
        }
    }
    Ok(Ok(Bindings::new(layers)))
}
