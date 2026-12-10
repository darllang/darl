//! `darl`: checks configurations against Darl schemas.
//!
//! # Architecture
//!
//! - `check_config`: the `check-config` command
//! - `check_schema`: the `check-schema` command
//! - `check_compat`: the `check-compat` command
//! - `convert`: the `convert` command
//! - `explain`: the `explain` command, and every code `darl` reports
//! - `export`: the `export` command
//! - `fmt`: the `fmt` command
//! - `infer_schema`: the `infer-schema` command
//! - `json_schema`: the `json-schema` command
//! - `lsp`: the `lsp` command, a language server
//! - `compat`: whether a new schema accepts every configuration an old one does
//! - `inference`: a schema inferred from sample configurations
//! - `output`: printing diagnostics for people or machines
//! - `prover`: what decides deferred constraints, and external provers
//! - `files`: writing command output

// Commands
mod check_compat;
mod check_config;
mod check_schema;
mod convert;
mod explain;
mod export;
mod fmt;
mod infer_schema;
mod json_schema;
mod lsp;

// Schema authoring
mod compat;
mod inference;

// Input and output
mod files;
mod output;
mod prover;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};
use color_eyre::eyre;

// ========================================================================
// Constants
// ========================================================================

const DEFAULT_PROVER_TIMEOUT_SECS: u64 = 10;
/// Flag names, which diagnostics show as the source of what the flags give.
const BIND_FLAG: &str = "--bind";
const SET_FLAG: &str = "--set";
const TYPE_FLAG: &str = "--type";

// ========================================================================
// Data Structures
// ========================================================================

pub type Result<T, E = eyre::Report> = eyre::Result<T, E>;

#[derive(Debug, Parser)]
#[command(name = "darl", version, about = "Typed configuration checking")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check a configuration against a schema.
    CheckConfig(CheckConfigArgs),
    /// Check a schema on its own: its syntax, types, imports, and defaults.
    CheckSchema(CheckSchemaArgs),
    /// Check that a new schema accepts every configuration an old one does.
    CheckCompat(CheckCompatArgs),
    /// Convert a configuration to Darl.
    Convert(ConvertArgs),
    /// Print what a diagnostic code means.
    Explain(ExplainArgs),
    /// Check a configuration and write it, defaults included, for an
    /// application to read.
    Export(ExportArgs),
    /// Rewrite Darl configurations and schemas in the standard layout.
    Fmt(FmtArgs),
    /// Infer a schema from sample configurations, for review.
    InferSchema(InferSchemaArgs),
    /// Write a schema as JSON Schema, for editors and validators of JSON
    /// and YAML.
    JsonSchema(JsonSchemaArgs),
    /// Run a language server on standard input and output, for editors.
    Lsp,
}

#[derive(Debug, Args)]
struct CheckConfigArgs {
    #[command(flatten)]
    config: ConfigArgs,
    /// Write the constraints deferred until more is bound, as JSON.
    #[arg(long, value_name = "FILE")]
    contracts: Option<PathBuf>,
    /// Write each deferred constraint as an SMT-LIB 2 script for an external
    /// solver, `contract-<n>.smt2` in this directory, numbered as in
    /// `--contracts`.
    #[arg(long, value_name = "DIR")]
    smt: Option<PathBuf>,
    /// Decide the deferred constraints that ranges cannot with an external
    /// prover, such as `darl-knight prove`: a program that reads each
    /// residual as a JSON line and answers with a verdict, as
    /// `docs/guide.md` describes.
    #[arg(long, value_name = "COMMAND")]
    prover: Option<String>,
    /// How long the prover may take for one constraint.
    #[arg(long, value_name = "SECONDS", default_value_t = DEFAULT_PROVER_TIMEOUT_SECS)]
    prover_timeout: u64,
    /// How to print diagnostics.
    #[arg(long, value_enum, default_value_t = OutputFormat::Human)]
    format: OutputFormat,
}

/// A configuration to check: its files, schema, and the bindings and
/// overrides layered on top.
#[derive(Debug, Args)]
struct ConfigArgs {
    /// The configuration: `.json`, `.toml`, `.yaml`, `.kdl`, or `.darl` files, merged in
    /// order so later files override earlier ones. Each document of a lone YAML
    /// stream is checked on its own.
    #[arg(required = true)]
    configs: Vec<PathBuf>,
    /// The schema; defaults to the configuration's `#:schema` line.
    #[arg(long)]
    schema: Option<PathBuf>,
    /// Check the whole document against this type from the schema, such as
    /// `User` or `[User]`, in place of the schema's top-level fields.
    #[arg(long = "type", value_name = "TYPE", conflicts_with = "env")]
    document_type: Option<String>,
    /// Read `${NAME}` and `${root.path}` in JSON, TOML, YAML, and KDL strings as holes, with
    /// `$$` for a literal `$`.
    #[arg(long)]
    template: bool,
    /// Read the environment variables the schema claims with `@env` and
    /// `env_prefix`, between the files and `--set`.
    #[arg(long)]
    env: bool,
    /// Override a value in the configuration, such as `server.port=80`;
    /// the value is Darl, or else a string. Takes precedence over files.
    #[arg(long = "set", value_name = "PATH=VALUE")]
    sets: Vec<String>,
    /// Fill the `${NAME}` holes named `NAME`; the value is Darl, or else
    /// a string. Takes precedence over `--bind-file`.
    #[arg(long = "bind", value_name = "NAME=VALUE")]
    binds: Vec<String>,
    /// Fill holes from the top-level keys of a file.
    #[arg(long = "bind-file", value_name = "FILE")]
    bind_file: Option<PathBuf>,
    /// Leave out the warnings with this code, such as `DRL3003`, or name,
    /// such as `plain-secret`; may repeat.
    #[arg(long = "allow", value_name = "CODE")]
    allow: Vec<String>,
}

#[derive(Debug, Args)]
struct CheckSchemaArgs {
    /// The schema file, `<name>.schema.darl`.
    schema: PathBuf,
}

#[derive(Debug, Args)]
struct CheckCompatArgs {
    /// The schema as it is now.
    new: PathBuf,
    /// The schema as it was.
    #[arg(long, value_name = "OLD")]
    against: PathBuf,
    /// Decide changed `where` clauses that are not ranges with an external
    /// prover, as `--prover` does for `check-config`: a change it proves
    /// keeps every old value is not reported, and one it refutes shows a
    /// breaking example. Without one, such changes are not proven.
    #[arg(long, value_name = "COMMAND")]
    prover: Option<String>,
    /// Write each changed `where` clause nothing decided as JSON, with its
    /// residual, for a prover to try.
    #[arg(long, value_name = "FILE")]
    undecided: Option<PathBuf>,
    /// How long the prover may take for one change.
    #[arg(long, value_name = "SECONDS", default_value_t = DEFAULT_PROVER_TIMEOUT_SECS)]
    prover_timeout: u64,
}

#[derive(Debug, Args)]
struct ConvertArgs {
    /// The configuration: `.json`, `.toml`, `.yaml`, `.kdl`, or `.darl`.
    input: PathBuf,
    /// Type strings by this schema, so `"30s"` becomes `30s`.
    #[arg(long)]
    schema: Option<PathBuf>,
    /// Where to write; `-` for standard output. Defaults to the input with a
    /// `.darl` extension.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Overwrite the output file if it exists.
    #[arg(long)]
    force: bool,
    /// Read `${NAME}` and `${root.path}` in JSON, TOML, YAML, and KDL strings as holes, with
    /// `$$` for a literal `$`.
    #[arg(long)]
    template: bool,
    /// Write each document of a YAML stream to `<name>.<n>.darl`.
    #[arg(long)]
    split: bool,
}

#[derive(Debug, Args)]
struct ExplainArgs {
    /// A code such as `DRL2004`, or its name, such as `unknown-key`.
    code: String,
}

#[derive(Debug, Args)]
struct ExportArgs {
    #[command(flatten)]
    config: ConfigArgs,
    /// The format to write; by default the one the output file's extension
    /// names, or JSON.
    #[arg(long, value_enum)]
    to: Option<ExportFormat>,
    /// Where to write; `-` or nothing for standard output.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Overwrite the output file if it exists.
    #[arg(long)]
    force: bool,
}

#[derive(Debug, Args)]
struct FmtArgs {
    /// The `.darl` files, configurations or schemas, rewritten in place.
    #[arg(required = true)]
    files: Vec<PathBuf>,
    /// Write nothing; fail, naming each file that is not formatted.
    #[arg(long)]
    check: bool,
}

#[derive(Debug, Args)]
struct InferSchemaArgs {
    /// Sample configurations: `.json`, `.toml`, `.yaml`, `.kdl`, or `.darl`.
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    /// Where to write; `-` or nothing for standard output.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Overwrite the output file if it exists.
    #[arg(long)]
    force: bool,
}

#[derive(Debug, Args)]
struct JsonSchemaArgs {
    /// The schema file, `<name>.schema.darl`.
    schema: PathBuf,
    /// Where to write; `-` or nothing for standard output.
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Overwrite the output file if it exists.
    #[arg(long)]
    force: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ExportFormat {
    /// JSON, with every digit of every number and typed values as their
    /// canonical strings.
    Json,
    /// KDL 2.0, in the shapes its reader reads back with the same schema.
    Kdl,
    /// TOML, with dates and times as TOML's own; refuses null, a document
    /// that is not a table, and numbers TOML's 64-bit types would change.
    Toml,
    /// YAML 1.2, with every digit of every number, infinity as `.inf`, and
    /// annotations as local tags such as `!Ref`.
    Yaml,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    /// Messages with source snippets, on standard error.
    Human,
    /// One JSON object per diagnostic, on standard output.
    Json,
    /// One SARIF 2.1.0 log on standard output, for code scanning in CI.
    Sarif,
}

// ========================================================================
// Entry Point
// ========================================================================

fn main() -> Result<ExitCode> {
    color_eyre::install()?;
    match Cli::parse().command {
        Command::CheckConfig(args) => check_config::run(&args),
        Command::CheckSchema(args) => check_schema::run(&args),
        Command::CheckCompat(args) => check_compat::run(&args),
        Command::Convert(args) => convert::run(&args),
        Command::Explain(args) => explain::run(&args),
        Command::Export(args) => export::run(&args),
        Command::Fmt(args) => fmt::run(&args),
        Command::InferSchema(args) => infer_schema::run(&args),
        Command::JsonSchema(args) => json_schema::run(&args),
        Command::Lsp => lsp::run(),
    }
}
