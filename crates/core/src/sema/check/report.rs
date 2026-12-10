//! Diagnostics the checker reports, each pointing at the value and, where
//! one applies, the schema text that rejected it.

use crate::diagnostic::{Code, Diagnostic, Label, Severity};
use crate::schema::{Expr, Field, RecordType, TypeExpr};
use crate::value::{Member, PathSegment, Provenance, Span, Value};

use super::super::codes::{
    CONSTRAINT_VIOLATED, DEFERRED, MISSING_FIELD, PREDICATE_ERROR, TYPE_MISMATCH, UNKNOWN_KEY,
    UNUSED_BINDING,
};
use super::super::describe::describe_kind;
use super::super::labels::schema_label;
use super::super::suggest::closest;
use super::contracts::{Condition, Contract};
use super::{Checked, Checker, at, child_path};

// ========================================================================
// Checker: Diagnostics
// ========================================================================

impl<'a> Checker<'a> {
    /// The notice that a contract was deferred, pointing at the value and,
    /// for a `where` clause, at the clause.
    pub(super) fn deferral(&self, contract: &Contract) -> Diagnostic {
        let needs: Vec<String> = contract
            .needs
            .iter()
            .map(|name| format!("`{name}`"))
            .collect();
        let what = match &contract.condition {
            Condition::Predicate(_) => "constraint".to_owned(),
            Condition::Type(hole_type) => format!("type {}", hole_type.name),
        };
        let message = format!(
            "{}: {what} deferred until {} is bound",
            at(&contract.path),
            needs.join(", ")
        );
        let diagnostic = Diagnostic::new(Severity::Info, DEFERRED, message)
            .with_label(Label::at(contract.location));
        match &contract.condition {
            Condition::Predicate(predicate) => diagnostic.with_label(
                schema_label(self.schema, predicate.span).with_message("checked once bound"),
            ),
            Condition::Type(_) => diagnostic,
        }
    }

    pub(super) fn container_mismatch(
        &self,
        expected: &str,
        value: &Value,
        ty: &TypeExpr,
        path: &[PathSegment],
    ) -> Checked<'a> {
        let message = format!(
            "{}: expected {expected}, found {}",
            at(path),
            describe_kind(&value.kind)
        );
        Checked::failed(
            value,
            path,
            self.mismatch(TYPE_MISMATCH, message, value, ty),
        )
    }

    pub(super) fn mismatch(
        &self,
        code: Code,
        message: String,
        value: &Value,
        ty: &TypeExpr,
    ) -> Diagnostic {
        let diagnostic = Diagnostic::error(code, message).with_label(Label::at(value.provenance));
        if ty.span == Span::default() {
            return diagnostic;
        }
        let type_label = schema_label(self.schema, ty.span).with_message("expected by this type");
        diagnostic.with_label(type_label)
    }

    pub(super) fn violation(
        &self,
        message: String,
        location: Provenance,
        predicate: &Expr,
    ) -> Diagnostic {
        let clause_label =
            schema_label(self.schema, predicate.span).with_message("this condition is false");
        Diagnostic::error(CONSTRAINT_VIOLATED, message)
            .with_label(Label::at(location))
            .with_label(clause_label)
    }

    pub(super) fn predicate_error(&self, message: &str, span: Span) -> Diagnostic {
        Diagnostic::error(
            PREDICATE_ERROR,
            format!("cannot evaluate `where` clause: {message}"),
        )
        .with_label(schema_label(self.schema, span))
    }

    pub(super) fn unknown_key(
        &self,
        key: &str,
        member: &Member,
        record: &RecordType,
        path: &[PathSegment],
    ) -> Diagnostic {
        let key_path = child_path(path, PathSegment::Key(key.to_owned()));
        let mut diagnostic =
            Diagnostic::error(UNKNOWN_KEY, format!("{}: unknown key", at(&key_path)))
                .with_label(Label::at(member.key_provenance).with_message("not in the schema"));
        if let Some(suggestion) = closest(key, record.fields.keys().map(String::as_str)) {
            diagnostic = diagnostic.with_note(format!("did you mean `{suggestion}`?"));
        }
        diagnostic
    }

    /// A binding no `${NAME}` hole reads; `holes` are the names they read.
    pub(super) fn unused_binding(&self, name: &str, member: &Member, holes: &[&str]) -> Diagnostic {
        let mut diagnostic = Diagnostic::error(
            UNUSED_BINDING,
            format!("`{name}` is bound, but no hole reads it"),
        )
        .with_label(Label::at(member.key_provenance).with_message("bound here"));
        if let Some(suggestion) = closest(name, holes.iter().copied()) {
            diagnostic = diagnostic.with_note(format!("did you mean `{suggestion}`?"));
        }
        diagnostic
    }

    pub(super) fn missing_field(
        &self,
        name: &str,
        field: &Field,
        value: &Value,
        path: &[PathSegment],
    ) -> Diagnostic {
        let field_path = child_path(path, PathSegment::Key(name.to_owned()));
        let field_label = schema_label(self.schema, field.name_span).with_message("required here");
        Diagnostic::error(
            MISSING_FIELD,
            format!("{}: required field is missing", at(&field_path)),
        )
        .with_label(Label::at(value.provenance).with_message(format!("needs `{name}`")))
        .with_label(field_label)
    }
}
