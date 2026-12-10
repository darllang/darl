//! Schema validation, run once before any configuration is checked: every
//! named type exists, no type refers to itself without a value in between,
//! every field a `where` clause names exists, every `=~` pattern is a
//! regular expression, and every call of a definition expands.

use std::mem;

use regex::Regex;

use crate::diagnostic::codes::WRONG_ARGUMENT_COUNT;
use crate::diagnostic::{Diagnostic, Label, Severity};
use crate::schema::{
    BinaryOp, BuiltinType, DefDecl, ExpandError, ExpandErrorKind, Expr, ExprKind, Field, Function,
    Quantifier, RecordType, Reference, ReferenceBase, Schema, TypeExpr, TypeKind, VisitExpr,
    VisitType, prelude_names, prelude_type, walk_expr, walk_type,
};
use crate::value::{Member, Span, Value, ValueKind};

use super::check::check;
use super::codes::{
    BAD_PATTERN, DEF_READS_CALL_SITE, DEF_RECURSIVE, DEFAULT_MISMATCH, HYPHENATED_NAME,
    MAP_KEY_NOT_STRING, TYPE_CYCLE, UNKNOWN_FUNCTION, UNKNOWN_PREDICATE_FIELD, UNKNOWN_TYPE,
};
use super::labels::schema_label;
use super::suggest::closest;

// ========================================================================
// Constants
// ========================================================================

/// The key a default is checked under, alone in a record of its own.
const DEFAULT_PROBE_KEY: &str = "default";

// ========================================================================
// Data Structures
// ========================================================================

struct Validator<'a> {
    /// Fields with defaults, checked once the rest of the schema is valid:
    /// checking a default runs the checker, which needs known, acyclic types.
    defaults: Vec<(String, Field)>,
    diagnostics: Vec<Diagnostic>,
    schema: &'a Schema,
}

// ========================================================================
// Entry Point
// ========================================================================

/// Problems in the schema itself; a schema with any cannot check configurations.
pub fn validate_schema(schema: &Schema) -> Vec<Diagnostic> {
    let mut validator = Validator {
        defaults: Vec::new(),
        diagnostics: Vec::new(),
        schema,
    };
    for decl in schema.types.values() {
        validator.check_type(&decl.ty);
    }
    validator.check_record(&schema.root);
    if let Some(document) = &schema.document {
        validator.check_type(document);
    }
    for name in schema.types.keys() {
        validator.check_cycle(name);
    }
    for (name, decl) in &schema.defs {
        validator.check_def(name, decl);
    }
    let mut cycles: Vec<Vec<&String>> = Vec::new();
    let errors = schema.expand_defs().1;
    for error in &errors {
        // A cycle is found from each definition on it; it is reported once.
        if let ExpandErrorKind::Recursive(cycle) = &error.kind {
            let mut members: Vec<&String> = cycle.iter().collect();
            members.sort();
            members.dedup();
            if cycles.contains(&members) {
                continue;
            }
            cycles.push(members);
        }
        validator.report_expansion(error.clone());
    }
    let valid = !validator
        .diagnostics
        .iter()
        .any(|diagnostic| diagnostic.severity == Severity::Error);
    if valid {
        for (name, field) in mem::take(&mut validator.defaults) {
            if let Some(default) = &field.default {
                validator.check_default(&name, &field, default);
            }
        }
    }
    validator.diagnostics
}

// ========================================================================
// Validator
// ========================================================================

impl Validator<'_> {
    fn check_type(&mut self, ty: &TypeExpr) {
        self.visit_type(ty);
    }

    fn check_record(&mut self, record: &RecordType) {
        self.visit_record(record);
    }

    /// A definition's body reads only its parameters and the items its
    /// quantifiers name.
    fn check_def(&mut self, name: &str, decl: &DefDecl) {
        self.check_patterns(&decl.body);
        let mut reader = CallSiteReads {
            bound: decl.params.clone(),
            found: Vec::new(),
        };
        reader.visit_expr(&decl.body);
        for (what, span) in reader.found {
            let diagnostic = Diagnostic::error(
                DEF_READS_CALL_SITE,
                format!("definition `{name}` reads {what}, which only a call has"),
            )
            .with_label(schema_label(self.schema, span))
            .with_note("pass it as an argument instead");
            self.diagnostics.push(diagnostic);
        }
    }

    fn report_expansion(&mut self, error: ExpandError) {
        let label = schema_label(self.schema, error.span);
        let diagnostic = match error.kind {
            ExpandErrorKind::NoPath(def, param) => Diagnostic::error(
                DEF_READS_CALL_SITE,
                format!(
                    "`{def}` reads into its parameter `{param}`, so the argument must be a name or a path"
                ),
            ),
            ExpandErrorKind::Recursive(cycle) => Diagnostic::error(
                DEF_RECURSIVE,
                format!("`{}` uses itself: {}", cycle[0], cycle.join(" -> ")),
            ),
            ExpandErrorKind::Unknown(name) => {
                let candidates: Vec<&str> = self
                    .schema
                    .defs
                    .keys()
                    .map(String::as_str)
                    .chain(Function::ALL.map(Function::name))
                    .chain(Quantifier::ALL.map(Quantifier::name))
                    .collect();
                let diagnostic =
                    Diagnostic::error(UNKNOWN_FUNCTION, format!("unknown function `{name}`"));
                match closest(&name, candidates) {
                    Some(suggestion) => {
                        diagnostic.with_note(format!("did you mean `{suggestion}`?"))
                    }
                    None => diagnostic,
                }
            }
            ExpandErrorKind::WrongArgumentCount(arity) => Diagnostic::error(
                WRONG_ARGUMENT_COUNT,
                format!(
                    "`{}` takes {} argument(s), found {}",
                    arity.name, arity.expected, arity.found
                ),
            ),
        };
        self.diagnostics.push(diagnostic.with_label(label));
    }

    fn check_named(&mut self, name: &str, ty: &TypeExpr) {
        if self.schema.types.contains_key(name) || prelude_type(name).is_some() {
            return;
        }
        let candidates: Vec<String> = self
            .schema
            .types
            .keys()
            .cloned()
            .chain(BuiltinType::all().map(|builtin| builtin.name().to_owned()))
            .chain(prelude_names().map(str::to_owned))
            .collect();
        let mut diagnostic = Diagnostic::error(UNKNOWN_TYPE, format!("unknown type `{name}`"))
            .with_label(schema_label(self.schema, ty.span));
        if let Some(suggestion) = closest(name, candidates.iter().map(String::as_str)) {
            diagnostic = diagnostic.with_note(format!("did you mean `{suggestion}`?"));
        }
        self.diagnostics.push(diagnostic);
    }

    /// Field `where` clauses may name sibling fields; `parent`
    /// and `root` references are checked against the data instead.
    fn check_field_predicate(&mut self, predicate: &Expr, record: &RecordType) {
        self.check_patterns(predicate);
        let mut unknown = Vec::new();
        let mut hyphenated = Vec::new();
        let names_a_field = |name: &str| record.fields.contains_key(name);
        visit_references(predicate, &mut |reference, span| {
            if reference.base != ReferenceBase::Record(0) {
                return;
            }
            let first = &reference.fields[0];
            let is_known = names_a_field(first) || record.rest.is_some();
            if !is_known {
                unknown.push((first.clone(), span));
            } else if subtraction(first, names_a_field).is_some() {
                hyphenated.push((first.clone(), span));
            }
        });
        for (name, span) in hyphenated {
            let subtraction = subtraction(&name, names_a_field).expect("checked above");
            let diagnostic = Diagnostic::warning(
                HYPHENATED_NAME,
                format!("`{name}` names the field `{name}`, not a subtraction"),
            )
            .with_label(schema_label(self.schema, span))
            .with_note(format!(
                "to subtract, write `{subtraction}`; to name the field without this warning, write its path from `root`"
            ));
            self.diagnostics.push(diagnostic);
        }
        for (name, span) in unknown {
            let fields = record.fields.keys().map(String::as_str);
            let mut diagnostic = Diagnostic::error(
                UNKNOWN_PREDICATE_FIELD,
                format!("`where` clause names `{name}`, which is not a field of this record"),
            )
            .with_label(schema_label(self.schema, span));
            if let Some(subtraction) = subtraction(&name, names_a_field) {
                diagnostic = diagnostic.with_note(format!(
                    "a `-` inside a name is part of it; to subtract, write `{subtraction}`"
                ));
            } else if let Some(suggestion) = closest(&name, fields) {
                diagnostic = diagnostic.with_note(format!("did you mean `{suggestion}`?"));
            }
            self.diagnostics.push(diagnostic);
        }
    }

    /// Type `where` clauses may use `it`, but no fields.
    fn check_type_predicate(&mut self, predicate: &Expr) {
        self.check_patterns(predicate);
        let mut spans = Vec::new();
        visit_references(predicate, &mut |_, span| spans.push(span));
        for span in spans {
            let diagnostic = Diagnostic::error(
                UNKNOWN_PREDICATE_FIELD,
                "a `where` clause on a type may only use `it`; move this check to a field",
            )
            .with_label(schema_label(self.schema, span));
            self.diagnostics.push(diagnostic);
        }
    }

    /// Whether every value of `ty` is a string, as map keys are.
    fn is_string_type(&self, ty: &TypeExpr, seen: &mut Vec<String>) -> bool {
        match &ty.kind {
            TypeKind::Builtin(builtin) => {
                matches!(builtin, BuiltinType::Ident | BuiltinType::String)
            }
            TypeKind::Enum(_) => true,
            TypeKind::Named(name) => {
                if seen.contains(name) {
                    return true;
                }
                seen.push(name.clone());
                let declared = self.schema.types.get(name).or_else(|| prelude_type(name));
                declared.is_none_or(|decl| self.is_string_type(&decl.ty, seen))
            }
            TypeKind::Refined(refined) => self.is_string_type(&refined.base, seen),
            TypeKind::Union(alternatives) => alternatives
                .iter()
                .all(|alternative| self.is_string_type(alternative, seen)),
            TypeKind::Annotated(_)
            | TypeKind::List(_)
            | TypeKind::Map(_)
            | TypeKind::Measure(_)
            | TypeKind::Optional(_)
            | TypeKind::Record(_) => false,
        }
    }

    /// A default fits its field's type, checked once here rather than in
    /// every configuration that leaves the field out. The field's own
    /// `where` clause may read siblings, so it waits for a configuration.
    fn check_default(&mut self, name: &str, field: &Field, default: &Value) {
        let mut probe = self.schema.clone();
        let mut record = RecordType::default();
        let probe_field = Field {
            default: None,
            env: None,
            name_span: field.name_span,
            predicate: None,
            ty: field.ty.clone(),
            ty_inferred: false,
        };
        record
            .fields
            .insert(DEFAULT_PROBE_KEY.to_owned(), probe_field);
        probe.root = record;
        // The probe is checked as a record, whatever type a whole document
        // was given, such as `--type Int`.
        probe.document = None;
        let member = Member::new(default.provenance, default.clone());
        let config = Value::new(
            ValueKind::Object(
                [(DEFAULT_PROBE_KEY.to_owned(), member)]
                    .into_iter()
                    .collect(),
            ),
            default.provenance,
        );
        let problems: Vec<String> = check(&config, &probe)
            .diagnostics
            .into_iter()
            .filter(|diagnostic| diagnostic.severity == Severity::Error)
            .map(|diagnostic| diagnostic.message)
            .collect();
        if problems.is_empty() {
            return;
        }
        let mut diagnostic = Diagnostic::error(
            DEFAULT_MISMATCH,
            format!("the default of `{name}` does not fit its type"),
        )
        .with_label(Label::at(default.provenance))
        .with_label(schema_label(self.schema, field.ty.span).with_message("the type"));
        for problem in problems {
            diagnostic = diagnostic.with_note(problem);
        }
        self.diagnostics.push(diagnostic);
    }

    /// Every `=~` pattern is a string literal that reads as a regular
    /// expression, so a bad pattern shows before any configuration is read.
    fn check_patterns(&mut self, expr: &Expr) {
        let mut patterns = Patterns(Vec::new());
        patterns.visit_expr(expr);
        for pattern in patterns.0 {
            self.check_pattern(pattern);
        }
    }

    fn check_pattern(&mut self, pattern: &Expr) {
        let problem = match &pattern.kind {
            ExprKind::Literal(ValueKind::String(text)) => Regex::new(text)
                .err()
                .map(|error| format!("not a regular expression: {error}")),
            _ => Some("the pattern of `=~` must be a string literal".to_owned()),
        };
        if let Some(message) = problem {
            let diagnostic = Diagnostic::error(BAD_PATTERN, message)
                .with_label(schema_label(self.schema, pattern.span));
            self.diagnostics.push(diagnostic);
        }
    }

    /// Reports `name` when it reaches itself through names, unions,
    /// optionals, and refinements alone, which would never consume a value.
    fn check_cycle(&mut self, name: &str) {
        let mut stack = vec![name.to_owned()];
        if self.reaches(name, &mut stack) {
            let decl = &self.schema.types[name];
            let message = format!("type `{name}` refers to itself: {}", stack.join(" -> "));
            self.diagnostics.push(
                Diagnostic::error(TYPE_CYCLE, message)
                    .with_label(schema_label(self.schema, decl.name_span)),
            );
        }
    }

    fn reaches(&self, target: &str, stack: &mut Vec<String>) -> bool {
        let current = stack.last().expect("stack starts non-empty").clone();
        let Some(decl) = self.schema.types.get(&current) else {
            return false;
        };
        let mut heads = Vec::new();
        head_names(&decl.ty, &mut heads);
        for head in heads {
            if head == target {
                stack.push(head.to_owned());
                return true;
            }
            if stack.iter().any(|seen| seen == head) {
                continue;
            }
            stack.push(head.to_owned());
            if self.reaches(target, stack) {
                return true;
            }
            stack.pop();
        }
        false
    }
}

/// Named types checked against the same value as `ty`, without descending
/// into lists, maps, or records.
fn head_names<'a>(ty: &'a TypeExpr, out: &mut Vec<&'a str>) {
    match &ty.kind {
        TypeKind::Named(name) => out.push(name),
        TypeKind::Optional(inner) => head_names(inner, out),
        TypeKind::Refined(refined) => head_names(&refined.base, out),
        TypeKind::Union(alternatives) => alternatives.iter().for_each(|alt| head_names(alt, out)),
        // An annotation marks a value of its own, as a list holds its items.
        TypeKind::Annotated(_)
        | TypeKind::Builtin(_)
        | TypeKind::Enum(_)
        | TypeKind::List(_)
        | TypeKind::Map(_)
        | TypeKind::Measure(_)
        | TypeKind::Record(_) => {}
    }
}

/// `a - b` for a hyphenated name `a-b` whose every part names a field or
/// parameter, which a reader may have meant as a subtraction.
fn subtraction(name: &str, names_a_field: impl Fn(&str) -> bool) -> Option<String> {
    let parts: Vec<&str> = name.split('-').collect();
    let is_subtraction = parts.len() > 1 && parts.iter().all(|part| names_a_field(part));
    is_subtraction.then(|| parts.join(" - "))
}

/// Calls `visit` on every reference in `expr`, with the reference's span,
/// except those naming an item an enclosing `all`, `any`, or `count` binds.
fn visit_references(expr: &Expr, visit: &mut impl FnMut(&Reference, Span)) {
    visit_free_references(expr, &mut Vec::new(), visit);
}

fn visit_free_references<'e>(
    expr: &'e Expr,
    bound: &mut Vec<&'e str>,
    visit: &mut impl FnMut(&Reference, Span),
) {
    FreeReferences { bound, visit }.visit_expr(expr);
}

/// The pattern of every `=~` in a predicate.
struct Patterns<'e>(Vec<&'e Expr>);

impl<'e> VisitExpr<'e> for Patterns<'e> {
    fn visit_expr(&mut self, expr: &'e Expr) {
        if let ExprKind::Binary(binary) = &expr.kind
            && binary.op == BinaryOp::Matches
        {
            self.0.push(&binary.rhs);
        }
        walk_expr(self, expr);
    }
}

/// What a definition's body reads that only a call has: `it`, `parent`,
/// `root`, or a name that is not a parameter, each with where it is read.
struct CallSiteReads {
    /// Its parameters, then the items of the quantifiers around.
    bound: Vec<String>,
    found: Vec<(String, Span)>,
}

impl VisitExpr<'_> for CallSiteReads {
    fn visit_expr(&mut self, expr: &Expr) {
        match &expr.kind {
            ExprKind::It => self.found.push(("`it`".to_owned(), expr.span)),
            ExprKind::Reference(reference) => {
                let what = match reference.base {
                    ReferenceBase::Root => "`root`".to_owned(),
                    ReferenceBase::Record(0) => {
                        let first = &reference.fields[0];
                        if self.bound.contains(first) {
                            return;
                        }
                        format!("the field `{first}`")
                    }
                    ReferenceBase::Record(_) => "`parent`".to_owned(),
                };
                self.found.push((what, expr.span));
            }
            ExprKind::Quantified(quantified) => {
                self.visit_expr(&quantified.items);
                self.bound.push(quantified.var.clone());
                self.visit_expr(&quantified.body);
                self.bound.pop();
            }
            _ => walk_expr(self, expr),
        }
    }
}

/// Calls `visit` on each reference outside the items quantifiers bind.
struct FreeReferences<'b, 'e, F> {
    bound: &'b mut Vec<&'e str>,
    visit: &'b mut F,
}

impl<'e, F: FnMut(&Reference, Span)> VisitExpr<'e> for FreeReferences<'_, 'e, F> {
    fn visit_expr(&mut self, expr: &'e Expr) {
        match &expr.kind {
            ExprKind::Quantified(quantified) => {
                self.visit_expr(&quantified.items);
                self.bound.push(&quantified.var);
                self.visit_expr(&quantified.body);
                self.bound.pop();
            }
            ExprKind::Reference(reference) => {
                let is_bound = reference.base == ReferenceBase::Record(0)
                    && self.bound.contains(&reference.fields[0].as_str());
                if !is_bound {
                    (self.visit)(reference, expr.span);
                }
            }
            _ => walk_expr(self, expr),
        }
    }
}

// ========================================================================
// Visiting
// ========================================================================

impl<'a> VisitType<'a> for Validator<'_> {
    fn visit_type(&mut self, ty: &'a TypeExpr) {
        match &ty.kind {
            TypeKind::Map(map) if !self.is_string_type(&map.key, &mut Vec::new()) => {
                let message = "a map's keys are strings; its key type must be `String`, `Ident`, an enum, or a refinement of one";
                self.diagnostics.push(
                    Diagnostic::error(MAP_KEY_NOT_STRING, message)
                        .with_label(schema_label(self.schema, map.key.span)),
                );
            }
            TypeKind::Named(name) => self.check_named(name, ty),
            _ => {}
        }
        walk_type(self, ty);
    }

    fn visit_refinement(&mut self, predicate: &'a Expr) {
        self.check_type_predicate(predicate);
    }

    fn visit_field(&mut self, record: &'a RecordType, name: &'a str, field: &'a Field) {
        self.visit_type(&field.ty);
        if let Some(predicate) = &field.predicate {
            self.check_field_predicate(predicate, record);
        }
        if field.default.is_some() {
            self.defaults.push((name.to_owned(), field.clone()));
        }
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::syntax::parse_schema;
    use crate::value::{Format, Source, SourceMap};

    use super::*;

    fn codes(src: &str) -> Vec<String> {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("s", Format::Darl, src));
        let schema = parse_schema(id, src).unwrap();
        validate_schema(&schema)
            .iter()
            .map(|d| d.code.to_string())
            .collect()
    }

    #[test]
    fn test_validate_schema_reports_unknown_types_and_fields() {
        assert_eq!(codes("port: Prot\ntype Port = Int"), ["DRL2101"]);
        assert_eq!(
            codes("tls: Bool\ncert: String? where tsl ==> present(it)"),
            ["DRL2103"]
        );
        assert_eq!(codes("type P = Int where it > other\nx: P"), ["DRL2103"]);
        assert!(codes("a: Int where parent.b > 0\n...").is_empty());
    }

    #[test]
    fn test_validate_schema_keeps_type_clauses_to_it() {
        assert!(codes("n: Int\nx: Int where it <= n").is_empty());
        assert_eq!(
            codes("n: Int\ntype Small = Int where it < n\nx: Small"),
            ["DRL2103"]
        );
    }

    #[test]
    fn test_validate_schema_warns_about_names_that_read_as_subtraction() {
        let schema = "max-min: Int\nmax: Int\nmin: Int\nx: Int where it <= max-min";
        assert_eq!(codes(schema), ["DRL2111"]);
        assert_eq!(
            codes("max: Int\nmin: Int\nx: Int where it <= max-min"),
            ["DRL2103"]
        );
        assert!(codes("max-min: Int\nx: Int where it <= max-min").is_empty());
    }

    #[test]
    fn test_validate_schema_checks_map_keys_and_defaults() {
        assert!(codes("m: {[String]: Int}\nn: {[enum { a, b }]: Int}").is_empty());
        assert_eq!(codes("m: {[Int]: Int}"), ["DRL2109"]);
        assert!(codes("port: Int = 8080\nt: Duration = 30s").is_empty());
        assert_eq!(codes("port: Int = \"a\""), ["DRL2110"]);
        assert_eq!(
            codes("type Port = Int where it >= 1\nport: Port = 0"),
            ["DRL2110"]
        );
        assert!(
            codes("port: Int = ${PORT}").is_empty(),
            "a hole waits for its binding"
        );
    }

    #[test]
    fn test_validate_schema_checks_defaults_only_once_their_types_are_valid() {
        assert_eq!(codes("port: Prot = 80"), ["DRL2101"]);
        assert_eq!(codes("type A = A\na: A = 1"), ["DRL2102"]);
    }

    #[test]
    fn test_validate_schema_knows_the_names_quantifiers_bind() {
        assert!(codes("ports: [Int] where all(p in it: p > 1024)").is_empty());
        assert!(codes("type Ports = [Int] where all(p in it: p > 1024)\nx: Ports").is_empty());
        assert_eq!(
            codes("ports: [Int] where all(p in it: p < limit)"),
            ["DRL2103"]
        );
        assert_eq!(
            codes("ports: [Int] where all(p in it: true) && p > 0"),
            ["DRL2103"]
        );
    }

    #[test]
    fn test_validate_schema_checks_patterns_before_any_data() {
        assert!(codes(r#"name: String where it =~ r"^[a-z]+\d*$""#).is_empty());
        assert_eq!(codes(r#"name: String where it =~ "(""#), ["DRL2108"]);
        assert_eq!(
            codes("name: String\nb: String where b =~ name"),
            ["DRL2108"]
        );
    }

    #[test]
    fn test_validate_schema_finds_cycles_that_consume_no_value() {
        assert_eq!(codes("type A = B\ntype B = A?"), ["DRL2102", "DRL2102"]);
        assert_eq!(codes("type A = A | Int"), ["DRL2102"]);
        assert!(codes("type Tree = { children: [Tree] }\nroot: Tree").is_empty());
    }

    #[test]
    fn test_validate_schema_checks_definitions_and_their_calls() {
        let fits = "def fits(part, whole) = part > 0 && whole % part == 0\n";
        assert!(codes(&format!("{fits}n = 8\nx: Int where fits(it, n)")).is_empty());
        assert_eq!(codes("x: Int where evn(it)"), ["DRL0019"]);
        assert_eq!(codes(&format!("{fits}x: Int where fits(it)")), ["DRL0020"]);
        // A body reads only its parameters and the items it names.
        assert!(codes("def ok(xs, cap) = all(x in xs: x < cap)").is_empty());
        assert_eq!(codes("def bad(n) = n < it"), ["DRL2112"]);
        assert_eq!(codes("def bad(n) = n < parent.cap"), ["DRL2112"]);
        assert_eq!(codes("cap = 1\ndef bad(n) = n < cap"), ["DRL2112"]);
        // A path into a parameter needs a name or a path as the argument.
        let fast = "def fast(r) = r.timeout < 5s\nserver { timeout: Duration }\n";
        assert!(codes(&format!("{fast}x: Int where fast(server)")).is_empty());
        assert_eq!(codes(&format!("{fast}x: Int where fast(it)")), ["DRL2112"]);
        // A cycle is reported once, however many definitions are on it.
        assert_eq!(codes("def a(n) = b(n)\ndef b(n) = a(n)"), ["DRL2113"]);
    }
}
