//! Definitions: `def name(a, b) = expr` names an expression, and a call
//! `name(x, y)` stands for its body with each parameter replaced by its
//! argument. Expanding a schema replaces every call by what it stands for,
//! so checking and solving see only builtin predicates.

use std::collections::HashMap;

use indexmap::IndexMap;

use crate::value::Span;

use super::expr::{ApplyExpr, Expr, ExprKind, Reference, ReferenceBase};
use super::types::{AnnotatedType, DefDecl, Field, RecordType, Schema, TypeExpr, TypeKind};
use super::visit::{VisitExpr, walk_expr};

// ========================================================================
// Data Structures
// ========================================================================

/// A call that cannot be expanded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpandError {
    pub kind: ExpandErrorKind,
    /// The call, or the argument that cannot take the path the body adds.
    pub span: Span,
}

/// Why a call cannot be expanded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpandErrorKind {
    /// A path into an argument that is neither `it` nor a name or path:
    /// the definition, and the parameter.
    NoPath(String, String),
    /// A definition that uses itself: the definitions on the way, from the
    /// first use of the name to its use again.
    Recursive(Vec<String>),
    /// A name that is neither a builtin function nor a definition.
    Unknown(String),
    /// A call with a different number of arguments than parameters.
    WrongArgumentCount(WrongArity),
}

/// A call of `name` with `found` arguments, where it has `expected` parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrongArity {
    pub expected: usize,
    pub found: usize,
    pub name: String,
}

struct Expander<'a> {
    /// The definitions being expanded, innermost last.
    active: Vec<String>,
    defs: &'a IndexMap<String, DefDecl>,
    errors: Vec<ExpandError>,
}

// ========================================================================
// Entry Point
// ========================================================================

impl Schema {
    /// This schema with every call of a definition replaced by what it
    /// stands for, and the calls that cannot be: each problem once, in the
    /// order found. A call that cannot be expanded is left as written.
    pub fn expand_defs(&self) -> (Schema, Vec<ExpandError>) {
        let mut schema = self.clone();
        let mut expander = Expander {
            active: Vec::new(),
            defs: &self.defs,
            errors: Vec::new(),
        };
        // Each body on its own, so a definition no field calls is checked too.
        for (name, decl) in &self.defs {
            expander.active.push(name.clone());
            expander.expr(&mut decl.body.clone());
            expander.active.pop();
        }
        for decl in schema.types.values_mut() {
            expander.ty(&mut decl.ty);
        }
        if let Some(document) = &mut schema.document {
            expander.ty(document);
        }
        expander.record(&mut schema.root);
        let mut errors: Vec<ExpandError> = Vec::new();
        for error in expander.errors {
            if !errors.contains(&error) {
                errors.push(error);
            }
        }
        (schema, errors)
    }
}

// ========================================================================
// Expander
// ========================================================================

impl Expander<'_> {
    fn ty(&mut self, ty: &mut TypeExpr) {
        match &mut ty.kind {
            TypeKind::Annotated(AnnotatedType { ty: inner, .. })
            | TypeKind::List(inner)
            | TypeKind::Optional(inner) => self.ty(inner),
            TypeKind::Map(map) => {
                self.ty(&mut map.key);
                self.ty(&mut map.value);
            }
            TypeKind::Record(record) => self.record(record),
            TypeKind::Refined(refined) => {
                self.ty(&mut refined.base);
                self.expr(&mut refined.predicate);
            }
            TypeKind::Union(alternatives) => alternatives
                .iter_mut()
                .for_each(|alternative| self.ty(alternative)),
            TypeKind::Builtin(_)
            | TypeKind::Enum(_)
            | TypeKind::Measure(_)
            | TypeKind::Named(_) => {}
        }
    }

    fn record(&mut self, record: &mut RecordType) {
        record
            .fields
            .values_mut()
            .for_each(|field| self.field(field));
        if let Some(rest) = &mut record.rest {
            self.ty(rest);
        }
    }

    fn field(&mut self, field: &mut Field) {
        self.ty(&mut field.ty);
        if let Some(predicate) = &mut field.predicate {
            self.expr(predicate);
        }
    }

    /// Expands every call inside `expr`, arguments first.
    fn expr(&mut self, expr: &mut Expr) {
        for_each_child(expr, &mut |child| self.expr(child));
        let ExprKind::Apply(apply) = &expr.kind else {
            return;
        };
        if let Some(body) = self.call(apply, expr.span) {
            *expr = body;
        }
    }

    /// What `apply` stands for, written at `span`, or `None` with the reason.
    fn call(&mut self, apply: &ApplyExpr, span: Span) -> Option<Expr> {
        let fail = |kind| ExpandError { kind, span };
        let Some(decl) = self.defs.get(&apply.name) else {
            self.errors
                .push(fail(ExpandErrorKind::Unknown(apply.name.clone())));
            return None;
        };
        if decl.params.len() != apply.args.len() {
            let arity = WrongArity {
                expected: decl.params.len(),
                found: apply.args.len(),
                name: apply.name.clone(),
            };
            self.errors
                .push(fail(ExpandErrorKind::WrongArgumentCount(arity)));
            return None;
        }
        if let Some(first) = self.active.iter().position(|name| *name == apply.name) {
            let mut cycle = self.active[first..].to_vec();
            cycle.push(apply.name.clone());
            self.errors.push(fail(ExpandErrorKind::Recursive(cycle)));
            return None;
        }
        self.active.push(apply.name.clone());
        let mut body = decl.body.clone();
        self.expr(&mut body);
        self.active.pop();
        let args: HashMap<&str, &Expr> = decl
            .params
            .iter()
            .map(String::as_str)
            .zip(&apply.args)
            .collect();
        let mut substitution = Substitution {
            args,
            def: &apply.name,
            errors: Vec::new(),
        };
        substitution.expr(&mut body);
        self.errors.extend(substitution.errors);
        body.span = span;
        Some(body)
    }
}

// ========================================================================
// Substitution
// ========================================================================

/// Puts each argument in place of its parameter in a body.
struct Substitution<'a> {
    args: HashMap<&'a str, &'a Expr>,
    def: &'a str,
    errors: Vec<ExpandError>,
}

impl Substitution<'_> {
    fn expr(&mut self, expr: &mut Expr) {
        match &mut expr.kind {
            ExprKind::Reference(reference) => {
                if let Some(replaced) = self.reference(reference) {
                    *expr = replaced;
                }
            }
            ExprKind::Every(every) => {
                if let ExprKind::Reference(reference) = &every.base.kind
                    && let Some(replaced) = self.reference(reference)
                {
                    if matches!(replaced.kind, ExprKind::It | ExprKind::Reference(_)) {
                        *every.base = replaced;
                    } else {
                        self.no_path(&reference.fields[0], replaced.span);
                    }
                }
            }
            ExprKind::Quantified(quantified) => {
                self.expr(&mut quantified.items);
                // The quantifier's name hides a parameter of the same name,
                // and is renamed when an argument would be taken for it.
                let hidden = self.args.remove_entry(quantified.var.as_str());
                if self.args.values().any(|arg| mentions(arg, &quantified.var)) {
                    let fresh = fresh_name(&quantified.var, |name| {
                        mentions(&quantified.body, name)
                            || self.args.values().any(|arg| mentions(arg, name))
                    });
                    rename(&mut quantified.body, &quantified.var, &fresh);
                    quantified.var = fresh;
                }
                self.expr(&mut quantified.body);
                if let Some((name, arg)) = hidden {
                    self.args.insert(name, arg);
                }
            }
            _ => for_each_child(expr, &mut |child| self.expr(child)),
        }
    }

    /// The argument a reference to a parameter reads, with the reference's
    /// path after it; `None` for any other reference.
    fn reference(&mut self, reference: &Reference) -> Option<Expr> {
        if reference.base != ReferenceBase::Record(0) {
            return None;
        }
        let (param, path) = reference.fields.split_first()?;
        let arg = *self.args.get(param.as_str())?;
        if path.is_empty() {
            return Some(arg.clone());
        }
        let ExprKind::Reference(target) = &arg.kind else {
            self.no_path(param, arg.span);
            return None;
        };
        let mut fields = target.fields.clone();
        fields.extend(path.iter().cloned());
        let reference = Reference {
            base: target.base,
            fields,
        };
        Some(Expr::new(ExprKind::Reference(reference), arg.span))
    }

    fn no_path(&mut self, param: &str, span: Span) {
        let kind = ExpandErrorKind::NoPath(self.def.to_owned(), param.to_owned());
        self.errors.push(ExpandError { kind, span });
    }
}

// ========================================================================
// Names
// ========================================================================

/// Applies `f` to every expression directly inside `expr`.
fn for_each_child(expr: &mut Expr, f: &mut impl FnMut(&mut Expr)) {
    match &mut expr.kind {
        ExprKind::Apply(ApplyExpr { args, .. }) => args.iter_mut().for_each(&mut *f),
        ExprKind::Call(call) => call.args.iter_mut().for_each(&mut *f),
        ExprKind::Binary(binary) => {
            f(&mut binary.lhs);
            f(&mut binary.rhs);
        }
        ExprKind::Every(every) => f(&mut every.base),
        ExprKind::Quantified(quantified) => {
            f(&mut quantified.items);
            f(&mut quantified.body);
        }
        ExprKind::Unary(unary) => f(&mut unary.operand),
        ExprKind::It | ExprKind::Literal(_) | ExprKind::Reference(_) => {}
    }
}

/// Whether `expr` reads a bare name `name`, as a field, parameter, or item.
fn mentions(expr: &Expr, name: &str) -> bool {
    let mut finder = NameFinder { found: false, name };
    finder.visit_expr(expr);
    finder.found
}

/// Looks for a reference to a bare name.
struct NameFinder<'a> {
    found: bool,
    name: &'a str,
}

impl VisitExpr<'_> for NameFinder<'_> {
    fn visit_expr(&mut self, expr: &Expr) {
        match &expr.kind {
            ExprKind::Reference(reference) if reference.base == ReferenceBase::Record(0) => {
                self.found |= reference.fields[0] == self.name;
            }
            _ => walk_expr(self, expr),
        }
    }
}

/// `name` with a number after it, `x_1`, `x_2`, and so on: the first that
/// `is_taken` does not claim.
fn fresh_name(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    (1..)
        .map(|number| format!("{name}_{number}"))
        .find(|candidate| !is_taken(candidate))
        .expect("some number is free")
}

/// Renames the bare name `from` to `to` in `expr`, except where a
/// quantifier inside binds `from` again.
fn rename(expr: &mut Expr, from: &str, to: &str) {
    match &mut expr.kind {
        ExprKind::Reference(reference) if reference.base == ReferenceBase::Record(0) => {
            if reference.fields[0] == from {
                reference.fields[0] = to.to_owned();
            }
        }
        ExprKind::Quantified(quantified) if quantified.var == from => {
            rename(&mut quantified.items, from, to);
        }
        _ => for_each_child(expr, &mut |child| rename(child, from, to)),
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::slice;

    use crate::value::{Format, Source, SourceMap};

    use super::super::expr::{BinaryExpr, BinaryOp, EveryExpr, QuantifiedExpr, Quantifier};
    use super::super::types::BuiltinType;
    use super::*;

    fn name(text: &str) -> Expr {
        let fields = text.split('.').map(str::to_owned).collect();
        let reference = Reference {
            base: ReferenceBase::Record(0),
            fields,
        };
        Expr::new(ExprKind::Reference(reference), Span::default())
    }

    fn it() -> Expr {
        Expr::new(ExprKind::It, Span::default())
    }

    fn less(lhs: Expr, rhs: Expr) -> Expr {
        let binary = BinaryExpr {
            lhs: Box::new(lhs),
            op: BinaryOp::Lt,
            rhs: Box::new(rhs),
        };
        Expr::new(ExprKind::Binary(binary), Span::default())
    }

    fn apply(name: &str, args: Vec<Expr>) -> Expr {
        let apply = ApplyExpr {
            args,
            name: name.to_owned(),
        };
        Expr::new(ExprKind::Apply(apply), Span::default())
    }

    fn all(var: &str, items: Expr, body: Expr) -> Expr {
        let quantified = QuantifiedExpr {
            body: Box::new(body),
            items: Box::new(items),
            quantifier: Quantifier::All,
            var: var.to_owned(),
        };
        Expr::new(ExprKind::Quantified(quantified), Span::default())
    }

    fn schema_with(defs: &[(&str, &[&str], Expr)], predicate: Expr) -> Schema {
        let source = SourceMap::new().add(Source::new("s", Format::Darl, ""));
        let mut schema = Schema::new(source);
        for (name, params, body) in defs {
            let decl = DefDecl {
                body: body.clone(),
                name_span: Span::default(),
                params: params.iter().map(|param| (*param).to_owned()).collect(),
            };
            schema.defs.insert((*name).to_owned(), decl);
        }
        let ty = TypeExpr::new(TypeKind::Builtin(BuiltinType::Int), Span::default());
        schema.root.fields.insert(
            "x".to_owned(),
            Field {
                default: None,
                env: None,
                name_span: Span::default(),
                predicate: Some(predicate),
                ty,
                ty_inferred: false,
            },
        );
        schema
    }

    fn expanded(schema: &Schema) -> (Expr, Vec<ExpandErrorKind>) {
        let (expanded, errors) = schema.expand_defs();
        let predicate = expanded.root.fields["x"].predicate.clone().unwrap();
        (
            predicate,
            errors.into_iter().map(|error| error.kind).collect(),
        )
    }

    #[test]
    fn test_expand_defs_puts_arguments_in_place_of_parameters() {
        let small = ("small", &["n", "limit"][..], less(name("n"), name("limit")));
        let schema = schema_with(&[small], apply("small", vec![it(), name("cap")]));
        let (predicate, errors) = expanded(&schema);
        assert_eq!(predicate.kind, less(it(), name("cap")).kind);
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn test_expand_defs_extends_a_path_argument_with_the_body_path() {
        let fast = ("fast", &["r"][..], less(name("r.timeout"), name("cap")));
        let schema = schema_with(slice::from_ref(&fast), apply("fast", vec![name("server")]));
        let (predicate, _) = expanded(&schema);
        assert_eq!(
            predicate.kind,
            less(name("server.timeout"), name("cap")).kind
        );
        let schema = schema_with(&[fast], apply("fast", vec![it()]));
        let (_, errors) = expanded(&schema);
        assert_eq!(
            errors,
            [ExpandErrorKind::NoPath("fast".to_owned(), "r".to_owned())]
        );
    }

    #[test]
    fn test_expand_defs_keeps_quantified_names_apart_from_arguments() {
        // def below(xs, n) = all(x in xs: x < n), called with `x` for `n`.
        let below = (
            "below",
            &["xs", "n"][..],
            all("x", name("xs"), less(name("x"), name("n"))),
        );
        let schema = schema_with(&[below], apply("below", vec![it(), name("x")]));
        let (predicate, _) = expanded(&schema);
        assert_eq!(
            predicate.kind,
            all("x_1", it(), less(name("x_1"), name("x"))).kind
        );
    }

    #[test]
    fn test_expand_defs_reports_calls_it_cannot_expand() {
        let even = ("even", &["n"][..], less(name("n"), name("n")));
        let looping = ("looping", &["n"][..], apply("looping", vec![name("n")]));
        let schema = schema_with(
            &[even, looping],
            less(apply("odd", vec![it()]), apply("even", vec![])),
        );
        let (_, errors) = expanded(&schema);
        let arity = WrongArity {
            expected: 1,
            found: 0,
            name: "even".to_owned(),
        };
        assert_eq!(
            errors,
            [
                ExpandErrorKind::Recursive(vec!["looping".to_owned(), "looping".to_owned()]),
                ExpandErrorKind::Unknown("odd".to_owned()),
                ExpandErrorKind::WrongArgumentCount(arity),
            ]
        );
    }

    #[test]
    fn test_expand_defs_reads_every_items_of_an_argument() {
        let every = |base: Expr| {
            let every = EveryExpr {
                base: Box::new(base),
                steps: Vec::new(),
            };
            Expr::new(ExprKind::Every(every), Span::default())
        };
        let each = ("each", &["xs"][..], less(every(name("xs")), name("cap")));
        let schema = schema_with(&[each], apply("each", vec![it()]));
        let (predicate, errors) = expanded(&schema);
        assert_eq!(predicate.kind, less(every(it()), name("cap")).kind);
        assert!(errors.is_empty(), "{errors:?}");
    }
}
