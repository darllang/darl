//! What every Darl binding shares: one call, `load`, that takes a JSON
//! request naming a configuration and its schema and returns a JSON result
//! holding the checked configuration or the diagnostics that stopped it.
//! Each language binding sends this request and decodes the result, so
//! they all check exactly as the `darl` command does.
//!
//! A request is an object:
//!
//! - `config`: `{"path": "app.toml"}`, or `{"text": "...", "format": "toml",
//!   "name": "app.toml"}`; `format` defaults to the one `name`'s extension
//!   names, else Darl.
//! - `schema`, optional: `{"path": "app.schema.darl"}` or `{"text": "...",
//!   "name": "app.schema.darl"}`; without it, the configuration's
//!   `#:schema` line or its own types.
//! - `bindings`, optional: hole names to strings, numbers, booleans, or
//!   `null`.
//! - `env`, optional: read the environment variables the schema claims.
//! - `template`, optional: read `${...}` in JSON, TOML, YAML, and KDL
//!   strings as holes.
//! - `protocol`, optional: `1`, the version this crate reads.
//!
//! The result is `{"ok": true, "value": ..., "warnings": [...]}`, with
//! defaults filled in and typed values such as `30s` as their canonical
//! strings, or `{"ok": false, "error": "...", "diagnostics": [...]}`.

use std::error::Error;
use std::path::{Path, PathBuf};

use darl::load::{
    ConfigSource, ConfigText, Evaluation, Request, SchemaSource, SchemaText, diagnostic_json,
    evaluate, has_errors,
};
use darl_core::diagnostic::{Diagnostic, render_human};
use darl_core::sema::describe_path;
use darl_core::syntax::quote_string;
use darl_core::value::{Format, SourceMap};
use darl_json::write_json;
use serde_json::{Map, Value as JsonValue, json};

// ========================================================================
// Constants
// ========================================================================

/// The request format this crate reads.
pub const PROTOCOL_VERSION: u64 = 1;

const BINDINGS_KEY: &str = "bindings";
const CONFIG_KEY: &str = "config";
const ENV_KEY: &str = "env";
const FORMAT_KEY: &str = "format";
const NAME_KEY: &str = "name";
const PATH_KEY: &str = "path";
const PROTOCOL_KEY: &str = "protocol";
const SCHEMA_KEY: &str = "schema";
const TEMPLATE_KEY: &str = "template";
const TEXT_KEY: &str = "text";

const REQUEST_KEYS: &[&str] = &[
    BINDINGS_KEY,
    CONFIG_KEY,
    ENV_KEY,
    PROTOCOL_KEY,
    SCHEMA_KEY,
    TEMPLATE_KEY,
];
const SOURCE_KEYS: &[&str] = &[FORMAT_KEY, NAME_KEY, PATH_KEY, TEXT_KEY];

/// The names diagnostics show for text given without one.
const CONFIG_TEXT_NAME: &str = "<config>";
const SCHEMA_TEXT_NAME: &str = "<schema>";

// ========================================================================
// Loading
// ========================================================================

/// Carries out the JSON `request` and returns the JSON result; never
/// fails, since a request that cannot be carried out is itself a result.
pub fn load(request: &str) -> String {
    let result = match read_request(request) {
        Ok(request) => check(&request),
        Err(message) => refusal(&message, Vec::new()),
    };
    result.to_string()
}

/// The JSON result refusing a request with `message`, for a binding that
/// cannot pass the request on at all, such as one that is not UTF-8.
pub fn refuse(message: &str) -> String {
    refusal(message, Vec::new()).to_string()
}

/// Checks the configuration `request` names and writes it as JSON.
fn check(request: &Request) -> JsonValue {
    let mut sources = SourceMap::new();
    let checked = match evaluate(&mut sources, request) {
        Ok(Evaluation::Checked(checked)) => checked,
        Ok(Evaluation::Stopped(diagnostics)) => return failure(&diagnostics, &sources),
        Err(error) => return refusal(&error_chain(&error), Vec::new()),
    };
    let outcome = checked.outcome;
    let diagnostics: Vec<Diagnostic> = checked
        .warnings
        .into_iter()
        .chain(outcome.diagnostics)
        .collect();
    if has_errors(&diagnostics) {
        return failure(&diagnostics, &sources);
    }
    let reported = diagnostics_json(&diagnostics, &sources);
    if !outcome.contracts.is_empty() {
        let mut needs: Vec<String> = outcome
            .contracts
            .iter()
            .flat_map(|contract| contract.needs.iter().map(|name| format!("`{name}`")))
            .collect();
        needs.sort();
        needs.dedup();
        let message = format!(
            "{} constraint(s) wait for {}; bind them",
            outcome.contracts.len(),
            needs.join(", ")
        );
        return refusal(&message, reported);
    }
    let value = match checked.values.as_slice() {
        [Some(value)] => value,
        [None] => {
            return refusal(
                "a configuration without errors has no checked value",
                reported,
            );
        }
        values => {
            let message = format!(
                "this YAML stream holds {} documents; load one at a time",
                values.len()
            );
            return refusal(&message, reported);
        }
    };
    let text = match write_json(value) {
        Ok(text) => text,
        Err(refused) => {
            let message = format!(
                "{}: {}, so this configuration has no JSON form",
                describe_path(&refused.path),
                refused.reason
            );
            return refusal(&message, reported);
        }
    };
    let value: JsonValue = serde_json::from_str(&text).expect("write_json writes JSON");
    json!({ "ok": true, "value": value, "warnings": reported })
}

// ========================================================================
// Requests
// ========================================================================

/// The request `text` describes, or why it describes none.
fn read_request(text: &str) -> Result<Request, String> {
    let root: JsonValue =
        serde_json::from_str(text).map_err(|error| format!("the request is not JSON: {error}"))?;
    let object = root
        .as_object()
        .ok_or("the request must be a JSON object")?;
    refuse_unknown_keys(object, REQUEST_KEYS, "the request")?;
    if let Some(version) = object.get(PROTOCOL_KEY)
        && version.as_u64() != Some(PROTOCOL_VERSION)
    {
        return Err(format!(
            "this library reads protocol {PROTOCOL_VERSION}, not {version}"
        ));
    }
    let config = object.get(CONFIG_KEY).ok_or("the request needs `config`")?;
    let schema = match object.get(SCHEMA_KEY) {
        None | Some(JsonValue::Null) => None,
        Some(schema) => Some(read_schema(schema)?),
    };
    Ok(Request {
        binds: read_bindings(object.get(BINDINGS_KEY))?,
        configs: vec![read_config(config)?],
        env: read_flag(object, ENV_KEY)?,
        schema,
        template: read_flag(object, TEMPLATE_KEY)?,
        ..Request::default()
    })
}

/// `config`: a file by its path, or text in a format.
fn read_config(config: &JsonValue) -> Result<ConfigSource, String> {
    let object = source_object(config, CONFIG_KEY)?;
    match (string_at(object, PATH_KEY)?, string_at(object, TEXT_KEY)?) {
        (Some(path), None) => Ok(ConfigSource::File(PathBuf::from(path))),
        (None, Some(text)) => {
            let name = string_at(object, NAME_KEY)?;
            let format = match string_at(object, FORMAT_KEY)? {
                Some(format) => {
                    Format::from_extension(format).ok_or_else(|| unknown_format(format))?
                }
                None => name.and_then(format_of_name).unwrap_or(Format::Darl),
            };
            Ok(ConfigSource::Text(ConfigText {
                format,
                name: name.unwrap_or(CONFIG_TEXT_NAME).to_owned(),
                text: text.to_owned(),
            }))
        }
        _ => Err("`config` needs either `path` or `text`".to_owned()),
    }
}

/// `schema`: a file by its path, or Darl text.
fn read_schema(schema: &JsonValue) -> Result<SchemaSource, String> {
    let object = source_object(schema, SCHEMA_KEY)?;
    if object.contains_key(FORMAT_KEY) {
        return Err("`schema` is always Darl, so it takes no `format`".to_owned());
    }
    match (string_at(object, PATH_KEY)?, string_at(object, TEXT_KEY)?) {
        (Some(path), None) => Ok(SchemaSource::File(PathBuf::from(path))),
        (None, Some(text)) => Ok(SchemaSource::Text(SchemaText {
            name: string_at(object, NAME_KEY)?
                .unwrap_or(SCHEMA_TEXT_NAME)
                .to_owned(),
            text: text.to_owned(),
        })),
        _ => Err("`schema` needs either `path` or `text`".to_owned()),
    }
}

/// `bindings` as `NAME=VALUE` assignments, each value written in Darl so a
/// string stays a string.
fn read_bindings(bindings: Option<&JsonValue>) -> Result<Vec<String>, String> {
    let object = match bindings {
        None | Some(JsonValue::Null) => return Ok(Vec::new()),
        Some(JsonValue::Object(object)) => object,
        Some(_) => return Err("`bindings` must be an object".to_owned()),
    };
    object
        .iter()
        .map(|(name, value)| {
            let text = match value {
                JsonValue::Null => "null".to_owned(),
                JsonValue::Bool(flag) => flag.to_string(),
                JsonValue::Number(number) => number.to_string(),
                JsonValue::String(text) => quote_string(text),
                JsonValue::Array(_) | JsonValue::Object(_) => {
                    return Err(format!(
                        "binding `{name}` must be a string, number, boolean, or null"
                    ));
                }
            };
            Ok(format!("{name}={text}"))
        })
        .collect()
}

fn read_flag(object: &Map<String, JsonValue>, key: &str) -> Result<bool, String> {
    match object.get(key) {
        None | Some(JsonValue::Null) => Ok(false),
        Some(JsonValue::Bool(flag)) => Ok(*flag),
        Some(_) => Err(format!("`{key}` must be true or false")),
    }
}

fn source_object<'v>(
    value: &'v JsonValue,
    key: &str,
) -> Result<&'v Map<String, JsonValue>, String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("`{key}` must be an object"))?;
    refuse_unknown_keys(object, SOURCE_KEYS, &format!("`{key}`"))?;
    Ok(object)
}

fn string_at<'v>(object: &'v Map<String, JsonValue>, key: &str) -> Result<Option<&'v str>, String> {
    match object.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::String(text)) => Ok(Some(text)),
        Some(_) => Err(format!("`{key}` must be a string")),
    }
}

fn refuse_unknown_keys(
    object: &Map<String, JsonValue>,
    known: &[&str],
    what: &str,
) -> Result<(), String> {
    match object.keys().find(|key| !known.contains(&key.as_str())) {
        Some(key) => Err(format!("{what} has an unknown key `{key}`")),
        None => Ok(()),
    }
}

/// The format `name`'s extension names, such as TOML for `app.toml`.
fn format_of_name(name: &str) -> Option<Format> {
    Format::from_extension(Path::new(name).extension()?.to_str()?)
}

fn unknown_format(format: &str) -> String {
    format!("unknown format `{format}`; use `darl`, `json`, `toml`, `yaml`, or `kdl`")
}

// ========================================================================
// Results
// ========================================================================

/// A result for diagnostics that stop the configuration, with their text
/// as the error message.
fn failure(diagnostics: &[Diagnostic], sources: &SourceMap) -> JsonValue {
    let message: Vec<String> = diagnostics
        .iter()
        .map(|diagnostic| render_human(diagnostic, sources))
        .collect();
    refusal(&message.join("\n"), diagnostics_json(diagnostics, sources))
}

fn refusal(message: &str, diagnostics: Vec<JsonValue>) -> JsonValue {
    json!({ "ok": false, "error": message, "diagnostics": diagnostics })
}

fn diagnostics_json(diagnostics: &[Diagnostic], sources: &SourceMap) -> Vec<JsonValue> {
    diagnostics
        .iter()
        .map(|diagnostic| diagnostic_json(diagnostic, sources))
        .collect()
}

/// `error` and each error that caused it, such as `cannot read app.toml: No
/// such file or directory`.
fn error_chain(error: &dyn Error) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(next) = cause {
        message.push_str(&format!(": {next}"));
        cause = next.source();
    }
    message
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = "port: Int where 1 <= it <= 65535\nmode: enum { fast, safe } = safe\n";

    fn run(request: JsonValue) -> JsonValue {
        serde_json::from_str(&load(&request.to_string())).unwrap()
    }

    #[test]
    fn test_load_fills_defaults_from_a_text_schema() {
        let result = run(json!({
            "config": { "text": "{\"port\": 80}", "format": "json" },
            "schema": { "text": SCHEMA },
        }));
        assert_eq!(result["ok"], true, "{result}");
        assert_eq!(result["value"], json!({ "port": 80, "mode": "safe" }));
    }

    #[test]
    fn test_load_reports_a_violation_with_its_line() {
        let result = run(json!({
            "config": { "text": "mode = \"fast\"\nport = 70000\n", "name": "app.toml" },
            "schema": { "text": SCHEMA },
        }));
        assert_eq!(result["ok"], false);
        let diagnostic = &result["diagnostics"][0];
        assert_eq!(diagnostic["code"], "DRL2001", "{result}");
        assert_eq!(diagnostic["labels"][0]["file"], "app.toml");
        assert_eq!(diagnostic["labels"][0]["line"], 2);
        assert!(result["error"].as_str().unwrap().contains("70000"));
    }

    #[test]
    fn test_load_keeps_a_string_binding_a_string() {
        let schema = "name: String = ${NAME}\ncount: Int = ${COUNT}\n";
        let result = run(json!({
            "config": { "text": "{}", "format": "json" },
            "schema": { "text": schema },
            "bindings": { "NAME": "8", "COUNT": 8 },
        }));
        assert_eq!(
            result["value"],
            json!({ "name": "8", "count": 8 }),
            "{result}"
        );
    }

    #[test]
    fn test_load_refuses_a_constraint_waiting_for_a_hole() {
        let schema = "gpus: Int = ${GPUS} where it >= 1\n";
        let result = run(json!({
            "config": { "text": "{}", "format": "json" },
            "schema": { "text": schema },
        }));
        assert_eq!(result["ok"], false);
        assert!(
            result["error"].as_str().unwrap().contains("`GPUS`"),
            "{result}"
        );
    }

    #[test]
    fn test_load_explains_a_missing_file() {
        let result = run(json!({ "config": { "path": "no/such/app.json" } }));
        let error = result["error"].as_str().unwrap();
        assert!(
            error.starts_with("cannot read no/such/app.json: "),
            "{error}"
        );
    }

    #[test]
    fn test_load_refuses_a_malformed_request() {
        let result = run(json!({ "config": { "text": "", "path": "a.json" } }));
        assert_eq!(result["error"], "`config` needs either `path` or `text`");
        let result = run(json!({ "config": { "text": "" }, "extra": 1 }));
        assert_eq!(result["error"], "the request has an unknown key `extra`");
        let result = run(json!({ "protocol": 2, "config": { "text": "" } }));
        assert_eq!(result["error"], "this library reads protocol 1, not 2");
    }
}
