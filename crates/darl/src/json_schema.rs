//! The `json-schema` command: a Darl schema written as JSON Schema 2020-12,
//! so editors and validators that read JSON Schema check configurations
//! written as JSON or YAML. JSON Schema says less than a Darl schema: a
//! `where` clause it has no keyword for is kept as a `$comment`, and
//! `darl check-config` stays the full check.

use std::mem;
use std::process::ExitCode;

use darl::schema::{
    BinaryExpr, BinaryOp, BuiltinType, CallExpr, Expr, ExprKind, Field, Function, MapType,
    MeasureType, RecordType, RefinedType, Schema, TypeExpr, TypeKind, prelude_type,
};
use darl::syntax::print_expr;
use darl::value::{SourceMap, TypedKind, TypedValue, Value, ValueKind};
use darl_json::to_json;
use serde_json::{Map, Value as Json, json};

use super::check_schema::load_valid;
use super::files::write_output;
use super::{JsonSchemaArgs, Result};

// ========================================================================
// Constants
// ========================================================================

const DIALECT: &str = "https://json-schema.org/draft/2020-12/schema";
const DEFS_POINTER: &str = "#/$defs/";
/// What a `$comment` holding a `where` clause begins with.
const WHERE_COMMENT: &str = "darl: where ";
const STDOUT_PATH: &str = "-";

/// The grammars of section 2.7 of the specification that JSON Schema's
/// `format` keywords do not match exactly.
const IDENT_PATTERN: &str = "^[A-Za-z_][A-Za-z0-9_-]*$";
const TIME_PATTERN: &str = r"^[0-9]{2}:[0-9]{2}:[0-9]{2}(\.[0-9]+)?$";
const DATE_TIME_PATTERN: &str =
    r"^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(\.[0-9]+)?(Z|[+-][0-9]{2}:[0-9]{2})?$";
const CIDR_PATTERN: &str = r"^[0-9A-Fa-f:.]+/[0-9]{1,3}$";
/// The regular expression semver.org gives for a version.
const SEMVER_PATTERN: &str = r"^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-((?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*)(?:\.(?:0|[1-9]\d*|\d*[a-zA-Z-][0-9a-zA-Z-]*))*))?(?:\+([0-9a-zA-Z-]+(?:\.[0-9a-zA-Z-]+)*))?$";
/// A quantity's amount, as section 1.8.3 writes it.
const AMOUNT_PATTERN: &str = "(0|[1-9][0-9]*)";
/// Any unit a quantity may have.
const ANY_UNIT_PATTERN: &str = "([A-Za-z]+|%)";
/// A number written as a string, which a quantity type with the unit `""`
/// reads.
const NUMBER_TEXT_PATTERN: &str = r"^-?(0|[1-9][0-9]*)(\.[0-9]+)?$";
const DURATION_UNITS: [&str; 7] = ["ns", "us", "ms", "s", "m", "h", "d"];
const SIZE_UNITS: [&str; 9] = ["B", "kB", "MB", "GB", "TB", "KiB", "MiB", "GiB", "TiB"];
/// The unit that lets a bare number stand for that many base units.
const BARE_UNIT: &str = "";

// ========================================================================
// Data Structures
// ========================================================================

/// What a refinement constrains, which decides the keywords its predicate
/// becomes: `len(it)` is `minLength` for a string but `minItems` for a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    List,
    Number,
    Object,
    Other,
    String,
}

/// The keywords one predicate becomes, and whether they say all of it.
struct Keywords {
    complete: bool,
    sets: Vec<Map<String, Json>>,
}

/// Writes one schema, gathering the prelude types it names on the way.
struct Writer<'a> {
    prelude: Vec<String>,
    schema: &'a Schema,
}

// ========================================================================
// Command
// ========================================================================

/// Fails, writing nothing, when the schema has an error.
pub(crate) fn run(args: &JsonSchemaArgs) -> Result<ExitCode> {
    let mut sources = SourceMap::new();
    let Some(schema) = load_valid(&mut sources, &args.schema)? else {
        return Ok(ExitCode::FAILURE);
    };
    let document = Writer::new(&schema).document();
    let text = serde_json::to_string_pretty(&document).expect("a JSON value serializes") + "\n";
    let output = args
        .output
        .as_deref()
        .filter(|path| path.as_os_str() != STDOUT_PATH);
    write_output(output, &text, args.force)?;
    Ok(ExitCode::SUCCESS)
}

// ========================================================================
// Keywords
// ========================================================================

impl Keywords {
    fn complete(set: Map<String, Json>) -> Self {
        Self {
            complete: true,
            sets: vec![set],
        }
    }

    fn none() -> Self {
        Self {
            complete: false,
            sets: Vec::new(),
        }
    }
}

// ========================================================================
// Writer
// ========================================================================

impl<'a> Writer<'a> {
    fn new(schema: &'a Schema) -> Self {
        Self {
            prelude: Vec::new(),
            schema,
        }
    }

    /// The whole JSON Schema: the root record, then every declared type,
    /// and every prelude type the others name, under `$defs`.
    fn document(mut self) -> Json {
        let mut document = Map::from_iter([("$schema".to_owned(), json!(DIALECT))]);
        document.extend(self.record(&self.schema.root));
        let mut defs: Map<String, Json> = self
            .schema
            .types
            .iter()
            .map(|(name, decl)| (name.clone(), self.ty(&decl.ty)))
            .collect();
        // A prelude type names no other type, so one pass gathers them all.
        for name in mem::take(&mut self.prelude) {
            let decl = prelude_type(&name).expect("only prelude names are gathered");
            defs.insert(name, self.ty(&decl.ty));
        }
        if !defs.is_empty() {
            document.insert("$defs".to_owned(), Json::Object(defs));
        }
        Json::Object(document)
    }

    /// An object with the record's fields: required unless optional or
    /// defaulted, and closed unless the record has a rest clause.
    fn record(&mut self, record: &RecordType) -> Map<String, Json> {
        let properties: Map<String, Json> = record
            .fields
            .iter()
            .map(|(name, field)| (name.clone(), self.field(field)))
            .collect();
        let required: Vec<Json> = record
            .fields
            .iter()
            .filter(|(_, field)| !field.ty.is_optional() && field.default.is_none())
            .map(|(name, _)| json!(name))
            .collect();
        let mut object = Map::from_iter([("type".to_owned(), json!("object"))]);
        object.insert("properties".to_owned(), Json::Object(properties));
        if !required.is_empty() {
            object.insert("required".to_owned(), Json::Array(required));
        }
        let rest = match record.rest.as_deref() {
            None => Json::Bool(false),
            Some(rest) => self.ty(rest),
        };
        if rest != Json::Bool(true) {
            object.insert("additionalProperties".to_owned(), rest);
        }
        object
    }

    /// A field's type, with its default where JSON can write one, and the
    /// keywords its `where` clause becomes.
    fn field(&mut self, field: &Field) -> Json {
        let mut schema = self.ty(&field.ty);
        if let Some(default) = field.default.as_ref().filter(|value| writable(value)) {
            insert(&mut schema, "default", to_json(default));
        }
        if let Some(predicate) = &field.predicate {
            self.constrain(&mut schema, predicate, &field.ty);
        }
        schema
    }

    /// Adds the keywords `predicate` becomes for a value of `ty`, keeping
    /// the clause as a comment when they do not say all of it, as when it
    /// names another field.
    fn constrain(&self, schema: &mut Json, predicate: &Expr, ty: &TypeExpr) {
        let keywords = keywords(predicate, self.target(ty));
        for set in keywords.sets {
            merge(schema, set);
        }
        if !keywords.complete {
            add_comment(schema, predicate);
        }
    }

    fn ty(&mut self, ty: &TypeExpr) -> Json {
        match &ty.kind {
            // JSON has no annotations, so only the value they mark is checked.
            TypeKind::Annotated(annotated) => self.ty(&annotated.ty),
            TypeKind::Builtin(builtin) => builtin_schema(*builtin),
            TypeKind::Enum(members) => json!({ "enum": members }),
            TypeKind::List(item) => json!({ "type": "array", "items": self.ty(item) }),
            TypeKind::Map(map) => self.map(map),
            TypeKind::Measure(measure) => measure_schema(measure),
            TypeKind::Named(name) => self.named(name),
            // Whether the key may be missing is the record's `required`.
            TypeKind::Optional(inner) => self.ty(inner),
            TypeKind::Record(record) => Json::Object(self.record(record)),
            TypeKind::Refined(refined) => self.refined(refined),
            TypeKind::Union(members) => {
                let members: Vec<Json> = members.iter().map(|member| self.ty(member)).collect();
                json!({ "anyOf": members })
            }
        }
    }

    fn map(&mut self, map: &MapType) -> Json {
        let mut object = Map::from_iter([("type".to_owned(), json!("object"))]);
        object.insert("propertyNames".to_owned(), self.ty(&map.key));
        object.insert("additionalProperties".to_owned(), self.ty(&map.value));
        Json::Object(object)
    }

    /// A reference to a declared type, or to a prelude type gathered into
    /// `$defs`; the schema's own declarations take precedence.
    fn named(&mut self, name: &str) -> Json {
        let declared = self.schema.types.contains_key(name);
        if !declared && prelude_type(name).is_some() && !self.prelude.iter().any(|n| n == name) {
            self.prelude.push(name.to_owned());
        }
        json!({ "$ref": format!("{DEFS_POINTER}{name}") })
    }

    fn refined(&mut self, refined: &RefinedType) -> Json {
        let mut schema = self.ty(&refined.base);
        self.constrain(&mut schema, &refined.predicate, &refined.base);
        schema
    }

    /// What values of `ty` are, looking through names and wrappers.
    fn target(&self, ty: &TypeExpr) -> Target {
        match &ty.kind {
            TypeKind::Annotated(annotated) => self.target(&annotated.ty),
            TypeKind::Builtin(BuiltinType::Int | BuiltinType::Decimal) => Target::Number,
            TypeKind::Builtin(BuiltinType::String | BuiltinType::Ident) => Target::String,
            TypeKind::List(_) => Target::List,
            TypeKind::Map(_) | TypeKind::Record(_) => Target::Object,
            TypeKind::Named(name) => self
                .schema
                .types
                .get(name)
                .or_else(|| prelude_type(name))
                .map_or(Target::Other, |decl| self.target(&decl.ty)),
            TypeKind::Optional(inner) => self.target(inner),
            TypeKind::Refined(refined) => self.target(&refined.base),
            TypeKind::Builtin(_)
            | TypeKind::Enum(_)
            | TypeKind::Measure(_)
            | TypeKind::Union(_) => Target::Other,
        }
    }
}

// ========================================================================
// Types
// ========================================================================

fn builtin_schema(builtin: BuiltinType) -> Json {
    match builtin {
        BuiltinType::Any => Json::Bool(true),
        BuiltinType::Bool => json!({ "type": "boolean" }),
        BuiltinType::Decimal => json!({ "type": "number" }),
        BuiltinType::Ident => json!({ "type": "string", "pattern": IDENT_PATTERN }),
        BuiltinType::Int => json!({ "type": "integer" }),
        BuiltinType::Null => json!({ "type": "null" }),
        BuiltinType::String => json!({ "type": "string" }),
        BuiltinType::Typed(kind) => typed_schema(kind),
    }
}

/// A typed kind as JSON writes it: a string in the kind's grammar.
fn typed_schema(kind: TypedKind) -> Json {
    match kind {
        TypedKind::Cidr => json!({ "type": "string", "pattern": CIDR_PATTERN }),
        TypedKind::Date => json!({ "type": "string", "format": "date" }),
        TypedKind::DateTime => json!({ "type": "string", "pattern": DATE_TIME_PATTERN }),
        TypedKind::Duration => quantity_string(&DURATION_UNITS),
        // Infinity is a symbol, and JSON has none: no JSON value is one.
        TypedKind::Infinity => Json::Bool(false),
        TypedKind::Ipv4 => json!({ "type": "string", "format": "ipv4" }),
        TypedKind::Ipv6 => json!({ "type": "string", "format": "ipv6" }),
        TypedKind::Measure => json!({
            "type": "string",
            "pattern": format!("^{AMOUNT_PATTERN}{ANY_UNIT_PATTERN}$"),
        }),
        TypedKind::SemVer => json!({ "type": "string", "pattern": SEMVER_PATTERN }),
        TypedKind::Size => quantity_string(&SIZE_UNITS),
        TypedKind::Time => json!({ "type": "string", "pattern": TIME_PATTERN }),
    }
}

/// A quantity type: a string holding a quantity in one of its units, and,
/// with the unit `""`, a number or a string holding one.
fn measure_schema(measure: &MeasureType) -> Json {
    let units: Vec<&str> = measure
        .units
        .keys()
        .map(String::as_str)
        .filter(|unit| *unit != BARE_UNIT)
        .collect();
    let quantity = quantity_string(&units);
    if !measure.units.contains_key(BARE_UNIT) {
        return quantity;
    }
    let number_text = json!({ "type": "string", "pattern": NUMBER_TEXT_PATTERN });
    json!({ "anyOf": [{ "type": "number" }, quantity, number_text] })
}

/// A string holding an amount and one of `units`.
fn quantity_string(units: &[&str]) -> Json {
    let units: Vec<String> = units.iter().map(|unit| escape_regex(unit)).collect();
    json!({
        "type": "string",
        "pattern": format!("^{AMOUNT_PATTERN}({})$", units.join("|")),
    })
}

// ========================================================================
// Predicates
// ========================================================================

/// The keywords `predicate` becomes for a value of `target`. Comparisons
/// of `it` with a literal, `len(it)` with an integer, and `it =~ pattern`
/// have keywords; `&&` joins what its sides become.
fn keywords(predicate: &Expr, target: Target) -> Keywords {
    let ExprKind::Binary(binary) = &predicate.kind else {
        return Keywords::none();
    };
    if binary.op == BinaryOp::And {
        let mut lhs = keywords(&binary.lhs, target);
        let rhs = keywords(&binary.rhs, target);
        lhs.complete &= rhs.complete;
        lhs.sets.extend(rhs.sets);
        return lhs;
    }
    comparison(binary, target).map_or_else(Keywords::none, Keywords::complete)
}

/// One comparison as a keyword, with `it` or `len(it)` on either side.
fn comparison(binary: &BinaryExpr, target: Target) -> Option<Map<String, Json>> {
    let (subject, op, literal) = match (&binary.lhs.kind, &binary.rhs.kind) {
        (_, ExprKind::Literal(literal)) => (&*binary.lhs, binary.op, literal),
        (ExprKind::Literal(literal), _) => (&*binary.rhs, flip(binary.op)?, literal),
        _ => return None,
    };
    let keyword = match &subject.kind {
        ExprKind::It => it_keyword(op, literal, target)?,
        ExprKind::Call(call) if is_len_of_it(call) => len_keyword(op, literal, target)?,
        ExprKind::Apply(_)
        | ExprKind::Binary(_)
        | ExprKind::Call(_)
        | ExprKind::Every(_)
        | ExprKind::Literal(_)
        | ExprKind::Quantified(_)
        | ExprKind::Reference(_)
        | ExprKind::Unary(_) => return None,
    };
    Some(Map::from_iter(keyword))
}

/// `it op literal`.
fn it_keyword(op: BinaryOp, literal: &ValueKind, target: Target) -> Option<Vec<(String, Json)>> {
    if op == BinaryOp::Matches {
        let ValueKind::String(pattern) = literal else {
            return None;
        };
        return (target == Target::String).then(|| vec![keyword("pattern", json!(pattern))]);
    }
    let value = literal_json(literal)?;
    let bound = |name: &str| (target == Target::Number).then(|| vec![keyword(name, value.clone())]);
    match op {
        BinaryOp::Eq => Some(vec![keyword("const", value)]),
        BinaryOp::Ne => Some(vec![keyword("not", json!({ "const": value }))]),
        BinaryOp::Ge => bound("minimum"),
        BinaryOp::Gt => bound("exclusiveMinimum"),
        BinaryOp::Le => bound("maximum"),
        BinaryOp::Lt => bound("exclusiveMaximum"),
        BinaryOp::Add
        | BinaryOp::And
        | BinaryOp::Div
        | BinaryOp::Implies
        | BinaryOp::Matches
        | BinaryOp::Mul
        | BinaryOp::Or
        | BinaryOp::Rem
        | BinaryOp::Sub => None,
    }
}

/// `len(it) op n`: the bounds on a string's characters, a list's items, or
/// an object's keys.
fn len_keyword(op: BinaryOp, literal: &ValueKind, target: Target) -> Option<Vec<(String, Json)>> {
    let ValueKind::Int(int) = literal else {
        return None;
    };
    let n = u64::try_from(int).ok()?;
    let (min, max) = match target {
        Target::String => ("minLength", "maxLength"),
        Target::List => ("minItems", "maxItems"),
        Target::Object => ("minProperties", "maxProperties"),
        Target::Number | Target::Other => return None,
    };
    let keywords = match op {
        BinaryOp::Eq => vec![keyword(min, json!(n)), keyword(max, json!(n))],
        BinaryOp::Ge => vec![keyword(min, json!(n))],
        BinaryOp::Gt => vec![keyword(min, json!(n.checked_add(1)?))],
        BinaryOp::Le => vec![keyword(max, json!(n))],
        BinaryOp::Lt => vec![keyword(max, json!(n.checked_sub(1)?))],
        BinaryOp::Ne
        | BinaryOp::Add
        | BinaryOp::And
        | BinaryOp::Div
        | BinaryOp::Implies
        | BinaryOp::Matches
        | BinaryOp::Mul
        | BinaryOp::Or
        | BinaryOp::Rem
        | BinaryOp::Sub => return None,
    };
    Some(keywords)
}

fn is_len_of_it(call: &CallExpr) -> bool {
    call.function == Function::Len && matches!(&call.args[..], [arg] if arg.kind == ExprKind::It)
}

/// The operator with its sides swapped, as `5 <= it` is `it >= 5`.
fn flip(op: BinaryOp) -> Option<BinaryOp> {
    match op {
        BinaryOp::Eq | BinaryOp::Ne => Some(op),
        BinaryOp::Ge => Some(BinaryOp::Le),
        BinaryOp::Gt => Some(BinaryOp::Lt),
        BinaryOp::Le => Some(BinaryOp::Ge),
        BinaryOp::Lt => Some(BinaryOp::Gt),
        BinaryOp::Add
        | BinaryOp::And
        | BinaryOp::Div
        | BinaryOp::Implies
        | BinaryOp::Matches
        | BinaryOp::Mul
        | BinaryOp::Or
        | BinaryOp::Rem
        | BinaryOp::Sub => None,
    }
}

/// A literal JSON writes the same way a configuration does: a number,
/// string, or boolean. Quantities and typed literals compare by meaning,
/// which a JSON comparison of their text would not.
fn literal_json(literal: &ValueKind) -> Option<Json> {
    match literal {
        ValueKind::Bool(b) => Some(json!(b)),
        ValueKind::Decimal(decimal) => serde_json::from_str(&decimal.to_string()).ok(),
        ValueKind::Int(int) => serde_json::from_str(&int.to_string()).ok(),
        ValueKind::String(text) | ValueKind::Symbol(text) => Some(json!(text)),
        ValueKind::Annotated(_)
        | ValueKind::Hole(_)
        | ValueKind::List(_)
        | ValueKind::Null
        | ValueKind::Object(_)
        | ValueKind::Quantity(_)
        | ValueKind::Template(_)
        | ValueKind::Typed(_) => None,
    }
}

// ========================================================================
// Helpers
// ========================================================================

fn keyword(name: &str, value: Json) -> (String, Json) {
    (name.to_owned(), value)
}

/// Adds `set` to `schema`, under `allOf` where a keyword is already there.
fn merge(schema: &mut Json, set: Map<String, Json>) {
    let object = as_object(schema);
    if set.keys().any(|key| object.contains_key(key)) {
        let all_of = object
            .entry("allOf")
            .or_insert_with(|| Json::Array(Vec::new()));
        if let Json::Array(items) = all_of {
            items.push(Json::Object(set));
        }
    } else {
        object.extend(set);
    }
}

fn insert(schema: &mut Json, key: &str, value: Json) {
    as_object(schema).insert(key.to_owned(), value);
}

/// Records a `where` clause JSON Schema has no keywords for.
fn add_comment(schema: &mut Json, predicate: &Expr) {
    let comment = format!("{WHERE_COMMENT}{}", print_expr(predicate));
    let object = as_object(schema);
    let text = match object.get("$comment").and_then(Json::as_str) {
        Some(earlier) => format!("{earlier}; {comment}"),
        None => comment,
    };
    object.insert("$comment".to_owned(), json!(text));
}

/// `schema` as an object; `true` becomes `{}`, which accepts the same
/// values, and `false` becomes `{"not": {}}`.
fn as_object(schema: &mut Json) -> &mut Map<String, Json> {
    if let Json::Bool(accepts) = *schema {
        *schema = if accepts {
            json!({})
        } else {
            json!({ "not": {} })
        };
    }
    match schema {
        Json::Object(object) => object,
        Json::Array(_) | Json::Bool(_) | Json::Null | Json::Number(_) | Json::String(_) => {
            unreachable!("every schema written here is an object or a boolean")
        }
    }
}

/// Whether JSON writes `value` as a configuration would hold it: a default
/// that is a hole, a template, infinity, or annotated is left out.
fn writable(value: &Value) -> bool {
    let mut writable = true;
    value.walk(|_, value| {
        if matches!(
            value.kind,
            ValueKind::Hole(_)
                | ValueKind::Template(_)
                | ValueKind::Annotated(_)
                | ValueKind::Typed(TypedValue::Infinity(_))
        ) {
            writable = false;
        }
    });
    writable
}

fn escape_regex(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            let escape = "\\.+*?()|[]{}^$".contains(c).then_some('\\');
            escape.into_iter().chain([c])
        })
        .collect()
}
