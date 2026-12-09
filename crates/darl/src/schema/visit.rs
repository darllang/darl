//! Visiting a schema's types and predicates: a visitor says what to do at
//! the parts it cares about, and the walk reaches every type nested inside
//! another and every expression inside a predicate, so a pass over every
//! form is written once, here.

use super::expr::{ApplyExpr, CallExpr, Expr, ExprKind};
use super::types::{AnnotatedType, Field, RecordType, TypeExpr, TypeKind};

// ========================================================================
// Traits
// ========================================================================

/// A pass over type expressions. Each method's default visits what is
/// inside; an override that still wants that calls the matching `walk_`
/// function.
pub trait VisitType<'a> {
    /// A type expression; by default, the types and records inside it.
    fn visit_type(&mut self, ty: &'a TypeExpr) {
        walk_type(self, ty);
    }

    /// A record type; by default, each field and the rest type.
    fn visit_record(&mut self, record: &'a RecordType) {
        walk_record(self, record);
    }

    /// The field `name` of `record`; by default, its type.
    fn visit_field(&mut self, record: &'a RecordType, name: &'a str, field: &'a Field) {
        let _ = (record, name);
        self.visit_type(&field.ty);
    }

    /// The `where` clause of a refinement; by default, nothing.
    fn visit_refinement(&mut self, predicate: &'a Expr) {
        let _ = predicate;
    }
}

/// A pass over predicate expressions. `visit_expr`'s default visits the
/// expressions inside; an override that still wants that calls `walk_expr`.
pub trait VisitExpr<'a> {
    /// An expression; by default, the expressions inside it.
    fn visit_expr(&mut self, expr: &'a Expr) {
        walk_expr(self, expr);
    }
}

// ========================================================================
// Walking
// ========================================================================

/// Visits every expression directly inside `expr`: operands, arguments, a
/// quantifier's items and body, and the base of `[*]`.
pub fn walk_expr<'a, V: VisitExpr<'a> + ?Sized>(visitor: &mut V, expr: &'a Expr) {
    match &expr.kind {
        ExprKind::Apply(ApplyExpr { args, .. }) | ExprKind::Call(CallExpr { args, .. }) => {
            for arg in args {
                visitor.visit_expr(arg);
            }
        }
        ExprKind::Binary(binary) => {
            visitor.visit_expr(&binary.lhs);
            visitor.visit_expr(&binary.rhs);
        }
        ExprKind::Every(every) => visitor.visit_expr(&every.base),
        ExprKind::Quantified(quantified) => {
            visitor.visit_expr(&quantified.items);
            visitor.visit_expr(&quantified.body);
        }
        ExprKind::Unary(unary) => visitor.visit_expr(&unary.operand),
        ExprKind::It | ExprKind::Literal(_) | ExprKind::Reference(_) => {}
    }
}

/// Visits every type, record, and refinement directly inside `ty`.
pub fn walk_type<'a, V: VisitType<'a> + ?Sized>(visitor: &mut V, ty: &'a TypeExpr) {
    match &ty.kind {
        TypeKind::Annotated(AnnotatedType { ty: inner, .. })
        | TypeKind::List(inner)
        | TypeKind::Optional(inner) => visitor.visit_type(inner),
        TypeKind::Map(map) => {
            visitor.visit_type(&map.key);
            visitor.visit_type(&map.value);
        }
        TypeKind::Record(record) => visitor.visit_record(record),
        TypeKind::Refined(refined) => {
            visitor.visit_type(&refined.base);
            visitor.visit_refinement(&refined.predicate);
        }
        TypeKind::Union(alternatives) => {
            for alternative in alternatives {
                visitor.visit_type(alternative);
            }
        }
        TypeKind::Builtin(_) | TypeKind::Enum(_) | TypeKind::Measure(_) | TypeKind::Named(_) => {}
    }
}

/// Visits each field of `record`, then its rest type.
pub fn walk_record<'a, V: VisitType<'a> + ?Sized>(visitor: &mut V, record: &'a RecordType) {
    for (name, field) in &record.fields {
        visitor.visit_field(record, name, field);
    }
    if let Some(rest) = &record.rest {
        visitor.visit_type(rest);
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::value::Span;

    use super::super::expr::ExprKind;
    use super::*;

    /// Collects every named type and refinement it reaches.
    #[derive(Default)]
    struct Names(Vec<String>);

    impl<'a> VisitType<'a> for Names {
        fn visit_type(&mut self, ty: &'a TypeExpr) {
            if let TypeKind::Named(name) = &ty.kind {
                self.0.push(name.clone());
            }
            walk_type(self, ty);
        }

        fn visit_refinement(&mut self, _predicate: &'a Expr) {
            self.0.push("where".to_owned());
        }
    }

    fn ty(kind: TypeKind) -> TypeExpr {
        TypeExpr::new(kind, Span::default())
    }

    fn named(name: &str) -> TypeExpr {
        ty(TypeKind::Named(name.to_owned()))
    }

    /// Counts the references it reaches.
    #[derive(Default)]
    struct References(usize);

    impl<'a> VisitExpr<'a> for References {
        fn visit_expr(&mut self, expr: &'a Expr) {
            if let ExprKind::Reference(_) = expr.kind {
                self.0 += 1;
            }
            walk_expr(self, expr);
        }
    }

    #[test]
    fn test_walk_expr_reaches_operands_arguments_quantifiers_and_bases() {
        use super::super::expr::{
            BinaryExpr, BinaryOp, CallExpr, EveryExpr, Function, QuantifiedExpr, Quantifier,
            Reference, ReferenceBase, UnaryExpr, UnaryOp,
        };
        let expr = |kind| Expr::new(kind, Span::default());
        let reference = |name: &str| {
            expr(ExprKind::Reference(Reference {
                base: ReferenceBase::Record(0),
                fields: vec![name.to_owned()],
            }))
        };
        let every = expr(ExprKind::Every(EveryExpr {
            base: Box::new(reference("routes")),
            steps: Vec::new(),
        }));
        let body = expr(ExprKind::Unary(UnaryExpr {
            op: UnaryOp::Not,
            operand: Box::new(expr(ExprKind::Call(CallExpr {
                function: Function::Present,
                args: vec![reference("b")],
            }))),
        }));
        let quantified = expr(ExprKind::Quantified(QuantifiedExpr {
            body: Box::new(body),
            items: Box::new(every),
            quantifier: Quantifier::All,
            var: "r".to_owned(),
        }));
        let root = expr(ExprKind::Binary(BinaryExpr {
            lhs: Box::new(reference("a")),
            op: BinaryOp::And,
            rhs: Box::new(quantified),
        }));
        let mut references = References::default();
        references.visit_expr(&root);
        assert_eq!(references.0, 3);
    }

    #[test]
    fn test_walk_type_reaches_every_nested_type() {
        let mut record = RecordType::default();
        let field_type = ty(TypeKind::Refined(super::super::types::RefinedType {
            base: Box::new(named("C")),
            predicate: Expr::new(ExprKind::It, Span::default()),
        }));
        record.fields.insert(
            "f".to_owned(),
            Field {
                default: None,
                env: None,
                name_span: Span::default(),
                predicate: None,
                ty: field_type,
                ty_inferred: false,
            },
        );
        record.rest = Some(Box::new(named("D")));
        let annotated = ty(TypeKind::Annotated(AnnotatedType {
            name: "Ref".to_owned(),
            ty: Box::new(ty(TypeKind::Union(vec![named("A"), named("B")]))),
        }));
        let root = ty(TypeKind::List(Box::new(ty(TypeKind::Optional(Box::new(
            ty(TypeKind::Union(vec![
                annotated,
                ty(TypeKind::Record(record)),
            ])),
        ))))));

        let mut names = Names::default();
        names.visit_type(&root);
        assert_eq!(names.0, ["A", "B", "C", "where", "D"]);
    }
}
