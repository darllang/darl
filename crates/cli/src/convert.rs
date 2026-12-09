//! The `convert` command: translate a configuration into Darl text. With
//! a schema, strings the schema types print as typed literals; defaults the
//! schema would add are left out, so the output holds the source's data.
//! Every conversion re-parses its own output and refuses to write if the
//! data changed.

use std::convert::Infallible;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use color_eyre::eyre::{WrapErr, bail};
use darl::diagnostic::{Diagnostic, Severity};
use darl::schema::Schema;
use darl::sema::{check, load_schema, validate_schema};
use darl::syntax::{
    CURRENT_VERSION, Comments, PrintOptions, collect_comments, parse, print_document, surface_form,
};
use darl::value::{
    Format, MapValue, Member, Object, Origin, Source, SourceMap, Value, ValueKind, map_children,
};
use darl_kdl::apply_schema;
use darl_yaml::Y8_ALIAS;

use super::files::{fail, write_output};
use super::load::{Config, ReadOptions, load_config, load_documents};
use super::output::report;
use super::{ConvertArgs, OutputFormat, Result};

// ========================================================================
// Constants
// ========================================================================

const OUTPUT_EXTENSION: &str = "darl";
const STDOUT_PATH: &str = "-";
const ALIAS_NOTE: &str = "expanded from a YAML alias";

// ========================================================================
// Command
// ========================================================================

/// Exits with failure, writing nothing, when the input or schema has errors.
pub(crate) fn run(args: &ConvertArgs) -> Result<ExitCode> {
    let mut sources = SourceMap::new();
    if args.split {
        return run_split(&mut sources, args);
    }
    let config = match load_config(&mut sources, &args.input, read_options(args))? {
        Ok(config) => config,
        Err(diagnostic) => return Ok(fail(&[diagnostic], &sources)),
    };
    report(&config.warnings, &sources, OutputFormat::Human);
    let output = output_path(args);
    match render(&mut sources, &config, output.as_deref(), args)? {
        Ok(text) => {
            write_output(output.as_deref(), &text, args.force)?;
            Ok(ExitCode::SUCCESS)
        }
        Err(diagnostics) => Ok(fail(&diagnostics, &sources)),
    }
}

/// `--split`: each document of a YAML stream to `<name>.<n>.darl` next to
/// the input. Nothing is written unless every document converts.
fn run_split(sources: &mut SourceMap, args: &ConvertArgs) -> Result<ExitCode> {
    if args.output.is_some() {
        bail!("`--split` writes `<name>.<n>.darl` next to the input; leave out `-o`");
    }
    let documents = match load_documents(sources, &args.input, args.template)
        .wrap_err("`--split` reads YAML streams")?
    {
        Ok(documents) => documents,
        Err(diagnostic) => return Ok(fail(&[diagnostic], sources)),
    };
    let stem = args
        .input
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut outputs = Vec::new();
    for (index, value) in documents.into_iter().enumerate() {
        let name = format!("{stem}.{}.{OUTPUT_EXTENSION}", index + 1);
        let output = args.input.with_file_name(name);
        let config = Config::of(value);
        match render(sources, &config, Some(&output), args)? {
            Ok(text) => outputs.push((output, text)),
            Err(diagnostics) => return Ok(fail(&diagnostics, sources)),
        }
    }
    if !args.force
        && let Some((existing, _)) = outputs.iter().find(|(output, _)| output.exists())
    {
        bail!(
            "{} already exists; pass `--force` to overwrite it",
            existing.display()
        );
    }
    for (output, text) in &outputs {
        write_output(Some(output), text, args.force)?;
    }
    Ok(ExitCode::SUCCESS)
}

/// The configuration as Darl text for `output`, checked by parsing it
/// back; the inner error is a problem in the input or the schema.
fn render(
    sources: &mut SourceMap,
    config: &Config,
    output: Option<&Path>,
    args: &ConvertArgs,
) -> Result<Result<String, Vec<Diagnostic>>> {
    let schema_path = args.schema.clone().or_else(|| config.schema_path.clone());
    let (value, schema) = match &schema_path {
        Some(path) => match typed_value(sources, path, config)? {
            Ok((value, schema)) => (value, Some(schema)),
            Err(diagnostics) => return Ok(Err(diagnostics)),
        },
        None => (config.value.clone(), None),
    };
    let mut comments = collect_comments(&config.value, config.inline.as_ref(), sources);
    note_aliases(&config.value, &mut comments);
    let options = PrintOptions {
        comments,
        inline: config.inline.clone(),
        version: Some(CURRENT_VERSION),
        schema: schema_path
            .as_deref()
            .map(|schema| schema_reference(schema, output)),
        ..PrintOptions::default()
    };
    let text = print_document(&value, &options);
    let reparsed = verify_surface(&value, &text)?;
    match &schema {
        Some(schema) => verify_typed(&value, &reparsed, schema)?,
        None => warn_untyped(&value),
    }
    Ok(Ok(text))
}

/// A note above each member a YAML alias copied, since the copy prints in
/// full where the source wrote only `*name`.
fn note_aliases(value: &Value, comments: &mut Comments) {
    let members = match &value.kind {
        ValueKind::Object(object) => object.iter().map(|(_, member)| member).collect(),
        ValueKind::List(items) => {
            items.iter().for_each(|item| note_aliases(item, comments));
            Vec::new()
        }
        ValueKind::Annotated(annotated) => return note_aliases(&annotated.value, comments),
        ValueKind::Bool(_)
        | ValueKind::Decimal(_)
        | ValueKind::Hole(_)
        | ValueKind::Int(_)
        | ValueKind::Null
        | ValueKind::Quantity(_)
        | ValueKind::String(_)
        | ValueKind::Symbol(_)
        | ValueKind::Template(_)
        | ValueKind::Typed(_) => Vec::new(),
    };
    for member in members {
        if member.value.provenance.rule == Y8_ALIAS {
            comments.add_above(member.key_provenance, ALIAS_NOTE);
        }
        note_aliases(&member.value, comments);
    }
}

/// The configuration checked against the schema, with schema defaults removed.
fn typed_value(
    sources: &mut SourceMap,
    schema_path: &Path,
    config: &Config,
) -> Result<Result<(Value, Schema), Vec<Diagnostic>>> {
    let schema = match load_schema(sources, schema_path, None)? {
        Ok(schema) => schema,
        Err(diagnostics) => return Ok(Err(diagnostics)),
    };
    let problems = validate_schema(&schema);
    if problems
        .iter()
        .any(|problem| problem.severity == Severity::Error)
    {
        return Ok(Err(problems));
    }
    report(&problems, sources, OutputFormat::Human);
    let settled = match apply_schema(&config.value, &schema) {
        Ok(settled) => settled,
        Err(diagnostic) => return Ok(Err(vec![diagnostic])),
    };
    let outcome = check(&settled, &schema);
    Ok(match outcome.value {
        Some(value) => Ok((without_defaults(&value), schema)),
        None => Err(outcome.diagnostics),
    })
}

/// KDL shapes are settled by the schema when there is one.
fn read_options(args: &ConvertArgs) -> ReadOptions {
    ReadOptions {
        guided: args.schema.is_some(),
        template: args.template,
    }
}

fn without_defaults(value: &Value) -> Value {
    let Ok(value) = DefaultRemover.map_value(value);
    value
}

/// Drops members a schema default supplied, wherever they are.
struct DefaultRemover;

impl MapValue for DefaultRemover {
    type Error = Infallible;

    fn map_value(&mut self, value: &Value) -> std::result::Result<Value, Infallible> {
        let ValueKind::Object(object) = &value.kind else {
            return map_children(self, value);
        };
        let mut members = Vec::new();
        for (key, member) in object.iter() {
            if member.value.provenance.origin != Origin::Default {
                let kept = self.map_value(&member.value)?;
                members.push((key.to_owned(), Member::new(member.key_provenance, kept)));
            }
        }
        let object: Object = members.into_iter().collect();
        Ok(Value::new(ValueKind::Object(object), value.provenance))
    }
}

/// Fails unless `text` parses back to `value` as Darl text writes it.
fn verify_surface(value: &Value, text: &str) -> Result<Value> {
    let mut sources = SourceMap::new();
    let id = sources.add(Source::new("converted", Format::Darl, text));
    let reparsed = parse(id, text)
        .wrap_err("internal error: the converted text does not parse")?
        .into_value();
    if !surface_form(value).same_data(&reparsed) {
        bail!("internal error: the converted text holds different data; nothing was written");
    }
    Ok(reparsed)
}

/// Fails unless the schema reads the converted text back into exactly the
/// typed values the source had.
fn verify_typed(value: &Value, reparsed: &Value, schema: &Schema) -> Result<()> {
    let rechecked = check(reparsed, schema)
        .value
        .map(|value| without_defaults(&value));
    if !rechecked.is_some_and(|rechecked| rechecked.same_data(value)) {
        bail!(
            "internal error: the schema reads the converted text differently; nothing was written"
        );
    }
    Ok(())
}

/// Without a schema, values whose kind has no Darl literal lose their type:
/// a TOML datetime is written as a string, and an infinity as a symbol.
fn warn_untyped(value: &Value) {
    let lost = count_changed(value, &surface_form(value));
    if lost > 0 {
        eprintln!(
            "warning: {lost} value(s) such as dates, addresses, or infinities lose their type, written as strings or symbols; pass `--schema` to keep it"
        );
    }
}

fn count_changed(original: &Value, surfaced: &Value) -> usize {
    match (&original.kind, &surfaced.kind) {
        (ValueKind::List(a), ValueKind::List(b)) => {
            a.iter().zip(b).map(|(x, y)| count_changed(x, y)).sum()
        }
        (ValueKind::Annotated(a), ValueKind::Annotated(b)) => count_changed(&a.value, &b.value),
        (ValueKind::Object(a), ValueKind::Object(b)) => a
            .iter()
            .zip(b.iter())
            .map(|((_, x), (_, y))| count_changed(&x.value, &y.value))
            .sum(),
        (a, b) => usize::from(a != b),
    }
}

// ========================================================================
// Output
// ========================================================================

/// `None` means standard output.
fn output_path(args: &ConvertArgs) -> Option<PathBuf> {
    match &args.output {
        Some(path) if path.as_os_str() == STDOUT_PATH => None,
        Some(path) => Some(path.clone()),
        None => Some(args.input.with_extension(OUTPUT_EXTENSION)),
    }
}

/// The schema path as the output should name it: as given for standard
/// output, next to the output file when they share a directory, absolute
/// otherwise.
fn schema_reference(schema: &Path, output: Option<&Path>) -> String {
    let Some(output) = output else {
        return schema.display().to_string();
    };
    match schema.file_name() {
        Some(name) if output.parent() == schema.parent() => {
            format!("./{}", name.to_string_lossy())
        }
        _ => fs::canonicalize(schema)
            .unwrap_or_else(|_| schema.to_path_buf())
            .display()
            .to_string(),
    }
}
