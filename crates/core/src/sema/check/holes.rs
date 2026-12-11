//! Hole binding, before any type is checked: `${NAME}` takes the value its
//! name is bound to, `${root.path}` takes the value at that location, and a
//! template whose holes are all bound becomes a plain string. Holes left
//! unbound stay in the tree.

use std::convert::Infallible;

use crate::diagnostic::{Diagnostic, Label};
use crate::value::{
    Hole, HoleName, MapValue, Origin, Path, Provenance, Template, TemplatePart, Value, ValueKind,
    map_children,
};

use super::super::codes::{HOLE_CYCLE, HOLE_NOT_SCALAR, HOLE_TARGET_MISSING};
use super::super::describe::describe_kind;
use super::bindings::Bindings;
use super::lookup;

// ========================================================================
// Data Structures
// ========================================================================

/// A configuration with its holes bound, and the problems binding found.
pub(crate) struct Bound {
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) value: Value,
}

struct Binder<'a> {
    /// References being followed, outermost first, to find cycles.
    active: Vec<Path>,
    bindings: &'a Bindings,
    diagnostics: Vec<Diagnostic>,
    /// Each cycle once, however many of its locations reach it.
    reported_cycles: Vec<Vec<Path>>,
}

// ========================================================================
// Entry Point
// ========================================================================

/// Binds external holes from `bindings`, then references against the result.
pub(crate) fn bind_holes(value: &Value, bindings: &Bindings) -> Bound {
    let mut binder = Binder {
        active: Vec::new(),
        bindings,
        diagnostics: Vec::new(),
        reported_cycles: Vec::new(),
    };
    let filled = binder.fill_external(value);
    let value = binder.resolve_references(&filled, &filled);
    Bound {
        diagnostics: binder.diagnostics,
        value,
    }
}

/// The name of every `${NAME}` hole, whole or inside a template.
pub(crate) fn external_names(value: &Value) -> Vec<&HoleName> {
    let mut names = Vec::new();
    collect_external_names(value, &mut names);
    names
}

fn collect_external_names<'v>(value: &'v Value, names: &mut Vec<&'v HoleName>) {
    match &value.kind {
        ValueKind::Hole(Hole::External(name)) => names.push(name),
        ValueKind::Template(template) => {
            for part in template.parts() {
                if let TemplatePart::Hole(Hole::External(name)) = part {
                    names.push(name);
                }
            }
        }
        ValueKind::List(items) => items
            .iter()
            .for_each(|item| collect_external_names(item, names)),
        ValueKind::Object(object) => object
            .iter()
            .for_each(|(_, member)| collect_external_names(&member.value, names)),
        ValueKind::Annotated(annotated) => collect_external_names(&annotated.value, names),
        ValueKind::Bool(_)
        | ValueKind::Decimal(_)
        | ValueKind::Hole(Hole::Reference(_))
        | ValueKind::Int(_)
        | ValueKind::Null
        | ValueKind::Quantity(_)
        | ValueKind::String(_)
        | ValueKind::Symbol(_)
        | ValueKind::Typed(_) => {}
    }
}

// ========================================================================
// Binder
// ========================================================================

impl Binder<'_> {
    // --------------------------------------------------------------
    // External holes
    // --------------------------------------------------------------

    fn fill_external(&mut self, value: &Value) -> Value {
        let Ok(filled) = ExternalFiller(self).map_value(value);
        filled
    }

    /// `value` with its external holes filled, when it is a hole or a
    /// template; `None` for any other value.
    fn fill_external_here(&mut self, value: &Value) -> Option<Value> {
        Some(match &value.kind {
            ValueKind::Hole(Hole::External(name)) => self
                .bindings
                .get(name.as_str())
                .map_or_else(|| value.clone(), filled),
            ValueKind::Template(template) => {
                let parts = template
                    .parts()
                    .iter()
                    .flat_map(|part| match part {
                        TemplatePart::Hole(hole @ Hole::External(name)) => {
                            let bound = self.bindings.get(name.as_str()).map(filled);
                            self.splice(hole, value.provenance, bound)
                        }
                        TemplatePart::Hole(Hole::Reference(_)) | TemplatePart::Text(_) => {
                            vec![part.clone()]
                        }
                    })
                    .collect::<Vec<_>>();
                template_value(parts, value.provenance)
            }
            _ => return None,
        })
    }

    // --------------------------------------------------------------
    // References
    // --------------------------------------------------------------

    fn resolve_references(&mut self, root: &Value, value: &Value) -> Value {
        let Ok(resolved) = ReferenceResolver { binder: self, root }.map_value(value);
        resolved
    }

    /// `value` with its references resolved, when it is a hole or a
    /// template; `None` for any other value.
    fn resolve_here(&mut self, root: &Value, value: &Value) -> Option<Value> {
        Some(match &value.kind {
            ValueKind::Hole(Hole::Reference(target)) => self
                .follow(root, target, value.provenance)
                .unwrap_or_else(|| value.clone()),
            ValueKind::Template(template) => {
                let parts = template
                    .parts()
                    .iter()
                    .flat_map(|part| match part {
                        TemplatePart::Hole(hole @ Hole::Reference(target)) => {
                            let resolved = self.follow(root, target, value.provenance);
                            self.splice(hole, value.provenance, resolved)
                        }
                        TemplatePart::Hole(Hole::External(_)) | TemplatePart::Text(_) => {
                            vec![part.clone()]
                        }
                    })
                    .collect::<Vec<_>>();
                template_value(parts, value.provenance)
            }
            _ => return None,
        })
    }

    /// The value at `target` with its own references resolved; `None`
    /// after reporting a missing target or a cycle.
    fn follow(&mut self, root: &Value, target: &Path, hole: Provenance) -> Option<Value> {
        if let Some(start) = self.active.iter().position(|path| path == target) {
            self.report_cycle(self.active[start..].to_vec(), hole);
            return None;
        }
        let Some(found) = lookup(root, target.segments()) else {
            let diagnostic = Diagnostic::error(
                HOLE_TARGET_MISSING,
                format!("`${{@{target}}}` names a location that does not exist"),
            )
            .with_label(Label::at(hole));
            self.diagnostics.push(diagnostic);
            return None;
        };
        self.active.push(target.clone());
        let resolved = self.resolve_references(root, found);
        self.active.pop();
        Some(filled(&resolved))
    }

    fn report_cycle(&mut self, mut cycle: Vec<Path>, hole: Provenance) {
        let names: Vec<String> = cycle.iter().map(|path| format!("`{path}`")).collect();
        let message = format!("references form a cycle: {}", names.join(" -> "));
        cycle.sort_by_key(ToString::to_string);
        if self.reported_cycles.contains(&cycle) {
            return;
        }
        self.reported_cycles.push(cycle);
        self.diagnostics
            .push(Diagnostic::error(HOLE_CYCLE, message).with_label(Label::at(hole)));
    }

    // --------------------------------------------------------------
    // Templates
    // --------------------------------------------------------------

    /// The parts a template hole becomes: its value's text when bound to a
    /// scalar, the parts of a template, or the hole itself when unbound.
    fn splice(
        &mut self,
        hole: &Hole,
        template: Provenance,
        value: Option<Value>,
    ) -> Vec<TemplatePart> {
        let Some(value) = value else {
            return vec![TemplatePart::Hole(hole.clone())];
        };
        let text = match &value.kind {
            ValueKind::Hole(inner) => return vec![TemplatePart::Hole(inner.clone())],
            ValueKind::Template(inner) => return inner.parts().to_vec(),
            ValueKind::Bool(b) => b.to_string(),
            ValueKind::Decimal(decimal) => decimal.to_string(),
            ValueKind::Int(int) => int.to_string(),
            ValueKind::Quantity(quantity) => quantity.to_string(),
            ValueKind::String(text) | ValueKind::Symbol(text) => text.clone(),
            ValueKind::Typed(typed) => typed.to_string(),
            ValueKind::Annotated(_)
            | ValueKind::List(_)
            | ValueKind::Null
            | ValueKind::Object(_) => {
                let message = format!(
                    "`{hole}` inside a string needs a scalar value, found {}",
                    describe_kind(&value.kind)
                );
                let diagnostic = Diagnostic::error(HOLE_NOT_SCALAR, message)
                    .with_label(Label::at(template))
                    .with_label(Label::at(value.provenance).with_message("bound here"));
                self.diagnostics.push(diagnostic);
                return vec![TemplatePart::Hole(hole.clone())];
            }
        };
        vec![TemplatePart::Text(text)]
    }
}

// ========================================================================
// Passes
// ========================================================================

/// Fills external holes, the rest of the tree as it is.
struct ExternalFiller<'b, 'c>(&'b mut Binder<'c>);

impl MapValue for ExternalFiller<'_, '_> {
    type Error = Infallible;

    fn map_value(&mut self, value: &Value) -> Result<Value, Infallible> {
        match self.0.fill_external_here(value) {
            Some(filled) => Ok(filled),
            None => map_children(self, value),
        }
    }
}

/// Resolves references against `root`, the rest of the tree as it is.
struct ReferenceResolver<'b, 'c, 'r> {
    binder: &'b mut Binder<'c>,
    root: &'r Value,
}

impl MapValue for ReferenceResolver<'_, '_, '_> {
    type Error = Infallible;

    fn map_value(&mut self, value: &Value) -> Result<Value, Infallible> {
        match self.binder.resolve_here(self.root, value) {
            Some(resolved) => Ok(resolved),
            None => map_children(self, value),
        }
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// `value` as the content of a hole, marked as filled.
fn filled(value: &Value) -> Value {
    Value::new(
        value.kind.clone(),
        value.provenance.with_origin(Origin::Filled),
    )
}

/// A template of `parts`, or a plain string once no hole is left.
fn template_value(parts: Vec<TemplatePart>, provenance: Provenance) -> Value {
    let text: String = parts
        .iter()
        .filter_map(|part| match part {
            TemplatePart::Text(text) => Some(text.as_str()),
            TemplatePart::Hole(_) => None,
        })
        .collect();
    match Template::new(parts) {
        Some(template) => Value::new(ValueKind::Template(template), provenance),
        None => Value::new(
            ValueKind::String(text),
            provenance.with_origin(Origin::Filled),
        ),
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::syntax::parse;
    use crate::value::{Format, Source, SourceMap};

    use super::*;

    /// Binds the holes of Darl `data` with `bindings`, also Darl.
    fn bind(data: &str, bindings: &str) -> Bound {
        let mut sources = SourceMap::new();
        let data_id = sources.add(Source::new("d", Format::Darl, data));
        let binding_id = sources.add(Source::new("b", Format::Darl, bindings));
        let value = parse(data_id, data).unwrap().into_value();
        let layer = parse(binding_id, bindings).unwrap().into_value();
        bind_holes(&value, &Bindings::new(vec![layer]))
    }

    fn field<'v>(bound: &'v Bound, key: &str) -> &'v ValueKind {
        let ValueKind::Object(object) = &bound.value.kind else {
            panic!("the top level is an object");
        };
        &object.get(key).unwrap().value.kind
    }

    fn codes(bound: &Bound) -> Vec<String> {
        bound
            .diagnostics
            .iter()
            .map(|d| d.code.to_string())
            .collect()
    }

    #[test]
    fn test_bind_holes_fills_values_and_templates() {
        let data = r#"
port = ${PORT}
url = "http://${db.host}:${root.port}/v1"
backup = ${root.url}
left = "${MISSING}-${root.port}"
"#;
        let bound = bind(data, "PORT = 8080\ndb { host = \"10.0.0.1\" }");
        assert!(bound.diagnostics.is_empty(), "{:?}", bound.diagnostics);
        assert_eq!(*field(&bound, "port"), ValueKind::Int(8080.into()));
        let expected = ValueKind::String("http://10.0.0.1:8080/v1".to_owned());
        assert_eq!(*field(&bound, "url"), expected);
        assert_eq!(*field(&bound, "backup"), expected);
        let ValueKind::Template(left) = field(&bound, "left") else {
            panic!("an unbound hole keeps the template");
        };
        assert_eq!(left.to_string(), "${MISSING}-8080");
    }

    #[test]
    fn test_bind_holes_reports_bad_references_once() {
        let bound = bind("a = ${root.b}\nb = ${root.a}\nc = ${root.nowhere}", "");
        assert_eq!(codes(&bound), ["DRL5004", "DRL5003"]);
        assert!(matches!(field(&bound, "a"), ValueKind::Hole(_)));
    }

    #[test]
    fn test_bind_holes_rejects_containers_inside_strings() {
        let bound = bind("s = \"x${LIST}\"", "LIST = [1, 2]");
        assert_eq!(codes(&bound), ["DRL5005"]);
    }
}
