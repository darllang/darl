//! Environment variables, rules E1 to E4: the schema decides which
//! variables belong to the configuration. A field claims one with
//! `@env("NAME")`, and a record with `env_prefix "P_"` claims every
//! variable with the prefix, each field by its name in upper case.
//!
//! The mapping rules are specified in `docs/env.md`.
//!
//! Variables are read from an environment snapshot: one `NAME=VALUE` line
//! per relevant variable, with `\\` and `\n` escapes in values, so
//! diagnostics can point at a line.

use darl_core::diagnostic::{Code, Diagnostic, Label};
use darl_core::schema::{RecordType, Schema, TypeExpr, TypeKind, prelude_type};
use darl_core::value::{
    Format, Member, Object, Provenance, RuleId, SourceId, Span, Value, ValueKind, merge_layers,
};

// ========================================================================
// Constants
// ========================================================================

/// Rule E1: a variable a schema field claims, as a String at that path.
pub const E1_CLAIMED: RuleId = RuleId::new(Format::Env, 1);
/// Rule E4: a variable set to the empty string, as the String `""`.
pub const E4_EMPTY: RuleId = RuleId::new(Format::Env, 4);

/// Reported under rule E2.
pub const UNCLAIMED_UNDER_PREFIX_CODE: Code = Code::new(1402, "env-unclaimed-under-prefix");
/// A snapshot line without `=`.
pub const SYNTAX_CODE: Code = Code::new(1400, "env-syntax");

/// Every code this crate reports, in order.
pub const ENV_CODES: &[Code] = &[SYNTAX_CODE, UNCLAIMED_UNDER_PREFIX_CODE];

const ASSIGNMENT: char = '=';
const ESCAPE: char = '\\';
const WORD_SEPARATOR: char = '_';
const KEY_WORD_SEPARATOR: char = '-';

// ========================================================================
// Data Structures
// ========================================================================

/// The variables a schema claims, and the prefixes it claims them under.
#[derive(Debug, Clone, Default)]
pub struct EnvClaims {
    claims: Vec<Claim>,
    prefixes: Vec<String>,
}

#[derive(Debug, Clone)]
struct Claim {
    name: String,
    path: Vec<String>,
}

// ========================================================================
// EnvClaims
// ========================================================================

impl EnvClaims {
    /// Every claim in `schema`, through nested records but not through
    /// lists, maps, or unions, whose paths depend on the data.
    pub fn from_schema(schema: &Schema) -> Self {
        let mut claims = Self::default();
        claims.collect(schema, &schema.root, &mut Vec::new(), &mut Vec::new());
        claims
    }

    /// Whether `name` is claimed or falls under a claimed prefix.
    pub fn is_relevant(&self, name: &str) -> bool {
        self.claims_of(name).next().is_some() || self.prefix_of(name).is_some()
    }

    /// Every claim on `name`; several fields may read one variable.
    fn claims_of<'c>(&'c self, name: &'c str) -> impl Iterator<Item = &'c Claim> {
        self.claims.iter().filter(move |claim| claim.name == name)
    }

    fn prefix_of(&self, name: &str) -> Option<&str> {
        self.prefixes
            .iter()
            .find(|prefix| name.starts_with(prefix.as_str()))
            .map(String::as_str)
    }

    /// `visiting` holds the named types on the way down, so a record that
    /// contains itself is walked once.
    fn collect<'s>(
        &mut self,
        schema: &'s Schema,
        record: &'s RecordType,
        path: &mut Vec<String>,
        visiting: &mut Vec<&'s str>,
    ) {
        if let Some(prefix) = &record.env_prefix {
            self.prefixes.push(prefix.name.clone());
        }
        for (key, field) in &record.fields {
            path.push(key.clone());
            let nested = record_of(schema, &field.ty, visiting);
            if let Some(env) = &field.env {
                self.claims.push(Claim {
                    name: env.name.clone(),
                    path: path.clone(),
                });
            } else if let (Some(prefix), None) = (&record.env_prefix, &nested) {
                self.claims.push(Claim {
                    name: format!("{}{}", prefix.name, variable_word(key)),
                    path: path.clone(),
                });
            }
            if let Some((inner, name)) = nested {
                visiting.extend(name);
                self.collect(schema, inner, path, visiting);
                if name.is_some() {
                    visiting.pop();
                }
            }
            path.pop();
        }
    }
}

/// The record `ty` stands for, looking through names, optionals, and
/// refinements, with the type name it was reached through; `None` for a
/// name already being visited.
fn record_of<'s>(
    schema: &'s Schema,
    ty: &'s TypeExpr,
    visiting: &[&str],
) -> Option<(&'s RecordType, Option<&'s str>)> {
    match &ty.kind {
        TypeKind::Record(record) => Some((record, None)),
        TypeKind::Optional(inner) => record_of(schema, inner, visiting),
        TypeKind::Refined(refined) => record_of(schema, &refined.base, visiting),
        TypeKind::Named(name) => {
            if visiting.contains(&name.as_str()) {
                return None;
            }
            let decl = schema.types.get(name).or_else(|| prelude_type(name))?;
            let (record, _) = record_of(schema, &decl.ty, visiting)?;
            Some((record, Some(name)))
        }
        TypeKind::Annotated(_)
        | TypeKind::Builtin(_)
        | TypeKind::Enum(_)
        | TypeKind::List(_)
        | TypeKind::Map(_)
        | TypeKind::Measure(_)
        | TypeKind::Union(_) => None,
    }
}

/// A field name as a variable word: `ib-disable` becomes `IB_DISABLE`.
fn variable_word(key: &str) -> String {
    key.to_uppercase()
        .replace(KEY_WORD_SEPARATOR, &WORD_SEPARATOR.to_string())
}

// ========================================================================
// Snapshot
// ========================================================================

/// The relevant variables as a snapshot, sorted by name.
pub fn render_env(
    variables: impl IntoIterator<Item = (String, String)>,
    claims: &EnvClaims,
) -> String {
    let mut relevant: Vec<(String, String)> = variables
        .into_iter()
        .filter(|(name, _)| claims.is_relevant(name))
        .collect();
    relevant.sort();
    relevant
        .iter()
        .map(|(name, value)| format!("{name}{ASSIGNMENT}{}\n", escape(value)))
        .collect()
}

/// Translates a snapshot into one layer: each claimed variable is a String
/// at its field's path. Every variable under a prefix that no field claims
/// is reported.
pub fn parse_env(
    source: SourceId,
    text: &str,
    claims: &EnvClaims,
) -> Result<Value, Vec<Diagnostic>> {
    let mut layers = vec![Value::new(
        ValueKind::Object(Object::default()),
        Provenance::new(source, Span::default(), E1_CLAIMED),
    )];
    let mut errors = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let line = line.trim_end_matches('\n');
        if line.is_empty() {
            continue;
        }
        let line_span = Span::new(start, start + line.len());
        let Some((name, raw)) = line.split_once(ASSIGNMENT) else {
            let message = format!("expected `NAME=VALUE`, found `{line}`");
            errors.push(
                Diagnostic::error(SYNTAX_CODE, message).with_label(Label::new(source, line_span)),
            );
            continue;
        };
        let mut claimed = claims.claims_of(name).peekable();
        if claimed.peek().is_some() {
            let name_span = Span::new(start, start + name.len());
            let value_start = start + name.len() + ASSIGNMENT.len_utf8();
            let value_span = Span::new(value_start, start + line.len());
            let value = unescape(raw);
            let rule = if value.is_empty() {
                E4_EMPTY
            } else {
                E1_CLAIMED
            };
            let leaf = Value::new(
                ValueKind::String(value),
                Provenance::new(source, value_span, rule),
            );
            for claim in claimed {
                layers.push(nest(
                    &claim.path,
                    leaf.clone(),
                    Provenance::new(source, name_span, rule),
                ));
            }
        } else if let Some(prefix) = claims.prefix_of(name) {
            errors.push(unclaimed(source, line_span, name, prefix, claims));
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    Ok(merge_layers(layers)
        .expect("the empty layer is always there")
        .value)
}

fn unclaimed(
    source: SourceId,
    span: Span,
    name: &str,
    prefix: &str,
    claims: &EnvClaims,
) -> Diagnostic {
    let message =
        format!("`{name}` is under the claimed prefix `{prefix}`, but no field claims it");
    let candidates: Vec<&str> = claims
        .claims
        .iter()
        .map(|claim| claim.name.as_str())
        .filter(|candidate| candidate.starts_with(prefix))
        .collect();
    let diagnostic = Diagnostic::error(UNCLAIMED_UNDER_PREFIX_CODE, message)
        .with_label(Label::new(source, span).with_message("not in the schema"));
    if candidates.is_empty() {
        return diagnostic;
    }
    diagnostic.with_note(format!("the schema claims {}", candidates.join(", ")))
}

/// `leaf` under objects named by `path`, each key pointing at the variable name.
fn nest(path: &[String], leaf: Value, key: Provenance) -> Value {
    path.iter().rev().fold(leaf, |inner, segment| {
        let object = [(segment.clone(), Member::new(key, inner))]
            .into_iter()
            .collect();
        Value::new(ValueKind::Object(object), key)
    })
}

fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            ESCAPE => escaped.push_str("\\\\"),
            '\n' => escaped.push_str("\\n"),
            c => escaped.push(c),
        }
    }
    escaped
}

/// Reverses `escape`; a backslash before anything else stays as written.
fn unescape(raw: &str) -> String {
    let mut value = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, chars.peek()) {
            (ESCAPE, Some('n')) => {
                chars.next();
                value.push('\n');
            }
            (ESCAPE, Some(&ESCAPE)) => {
                chars.next();
                value.push(ESCAPE);
            }
            (c, _) => value.push(c),
        }
    }
    value
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use darl_core::syntax::parse_schema;
    use darl_core::value::{Source, SourceMap};

    use super::*;

    const SCHEMA: &str = r#"
port: Int @env("PORT")
nccl {
  env_prefix "NCCL_"
  debug: String
  ib-disable: Bool
  socket { ifname: String @env("NCCL_SOCKET_IFNAME") }
}
type Node = { next: Node? }
node: Node?
"#;

    fn claims(schema: &str) -> EnvClaims {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("s", Format::Darl, schema));
        EnvClaims::from_schema(&parse_schema(id, schema).unwrap())
    }

    fn translate(variables: &[(&str, &str)]) -> Result<Value, Vec<Diagnostic>> {
        translate_with(SCHEMA, variables)
    }

    fn translate_with(schema: &str, variables: &[(&str, &str)]) -> Result<Value, Vec<Diagnostic>> {
        let claims = claims(schema);
        let owned = variables
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
        let text = render_env(owned, &claims);
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("env", Format::Env, &*text));
        parse_env(id, &text, &claims)
    }

    fn at<'v>(value: &'v Value, path: &[&str]) -> &'v Value {
        path.iter().fold(value, |value, key| {
            let ValueKind::Object(object) = &value.kind else {
                panic!("`{key}` is under an object");
            };
            &object.get(key).unwrap().value
        })
    }

    #[test]
    fn test_parse_env_places_claimed_variables_at_their_fields() {
        let value = translate(&[
            ("PORT", "8080"),
            ("NCCL_DEBUG", "INFO"),
            ("NCCL_IB_DISABLE", ""),
            ("NCCL_SOCKET_IFNAME", "eth0\nx\\y"),
            ("HOME", "/root"),
        ])
        .unwrap();
        let port = at(&value, &["port"]);
        assert_eq!(port.kind, ValueKind::String("8080".to_owned()));
        assert_eq!(port.provenance.rule, E1_CLAIMED);
        let ib = at(&value, &["nccl", "ib-disable"]);
        assert_eq!(ib.provenance.rule, E4_EMPTY);
        let ifname = at(&value, &["nccl", "socket", "ifname"]);
        assert_eq!(ifname.kind, ValueKind::String("eth0\nx\\y".to_owned()));
        let ValueKind::Object(root) = &value.kind else {
            panic!("an object");
        };
        assert_eq!(root.iter().count(), 2, "HOME is ignored under rule E3");
    }

    #[test]
    fn test_parse_env_rejects_unclaimed_variables_under_a_prefix() {
        let errors = translate(&[("NCCL_DEBUGG", "INFO"), ("PORT", "1")]).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, UNCLAIMED_UNDER_PREFIX_CODE);
        assert!(
            errors[0].notes[0].contains("NCCL_DEBUG"),
            "{:?}",
            errors[0].notes
        );
    }

    #[test]
    fn test_parse_env_fills_every_field_that_claims_a_variable() {
        let schema = "a: String @env(\"XV\")\nb { c: String @env(\"XV\") }\n";
        let value = translate_with(schema, &[("XV", "hi")]).unwrap();
        for path in [&["a"][..], &["b", "c"]] {
            assert_eq!(at(&value, path).kind, ValueKind::String("hi".to_owned()));
        }
    }
}
