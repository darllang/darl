//! Finding values in a tree: by path, or by visiting every value with the
//! path that leads to it, so a checker can read any configuration without
//! writing its own recursion.

use super::path::PathSegment;
use super::tree::{Value, ValueKind};

// ========================================================================
// Value
// ========================================================================

impl Value {
    /// The value `path` leads to from this one, or `None` when a key or an
    /// index on the way is missing. The empty path leads to this value. A
    /// path passes through annotations to the values they mark.
    pub fn get(&self, path: &[PathSegment]) -> Option<&Value> {
        path.iter().try_fold(self, |value, segment| {
            match (&unannotated(value).kind, segment) {
                (ValueKind::Object(object), PathSegment::Key(key)) => {
                    object.get(key).map(|member| &member.value)
                }
                (ValueKind::List(items), PathSegment::Index(index)) => items.get(*index),
                _ => None,
            }
        })
    }

    /// Calls `visit` on this value and every value inside it, each with the
    /// path that leads to it from this one: a parent before its children,
    /// and siblings in the order the source writes them. An annotated value
    /// is visited, then the value it marks, at the same path.
    pub fn walk<'v>(&'v self, mut visit: impl FnMut(&[PathSegment], &'v Value)) {
        let mut path = Vec::new();
        walk_from(self, &mut path, &mut visit);
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// The value `value` marks, through any annotation.
fn unannotated(value: &Value) -> &Value {
    match &value.kind {
        ValueKind::Annotated(annotated) => unannotated(&annotated.value),
        _ => value,
    }
}

/// `walk` below `value`, with `path` leading to it; `path` is as it was on return.
fn walk_from<'v>(
    value: &'v Value,
    path: &mut Vec<PathSegment>,
    visit: &mut impl FnMut(&[PathSegment], &'v Value),
) {
    visit(path, value);
    match &value.kind {
        ValueKind::Annotated(annotated) => walk_from(&annotated.value, path, visit),
        ValueKind::Object(object) => {
            for (key, member) in object.iter() {
                path.push(PathSegment::Key(key.to_owned()));
                walk_from(&member.value, path, visit);
                path.pop();
            }
        }
        ValueKind::List(items) => {
            for (index, item) in items.iter().enumerate() {
                path.push(PathSegment::Index(index));
                walk_from(item, path, visit);
                path.pop();
            }
        }
        _ => {}
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::super::path::Path;
    use super::super::provenance::{Provenance, RuleId};
    use super::super::source::{Format, Source, SourceMap};
    use super::super::span::Span;
    use super::super::tree::Member;
    use super::*;

    /// `{ server = { ports = [80, 443] }, name = "api" }`
    fn config() -> Value {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("c", Format::Json, ""));
        let at = Provenance::new(id, Span::default(), RuleId::new(Format::Json, 1));
        let value = |kind| Value::new(kind, at);
        let object = |members: Vec<(&str, Value)>| {
            let object = members
                .into_iter()
                .map(|(key, value)| (key.to_owned(), Member::new(at, value)))
                .collect();
            value(ValueKind::Object(object))
        };
        let ports = value(ValueKind::List(vec![
            value(ValueKind::Int(80.into())),
            value(ValueKind::Int(443.into())),
        ]));
        object(vec![
            ("server", object(vec![("ports", ports)])),
            ("name", value(ValueKind::String("api".to_owned()))),
        ])
    }

    fn path(text: &str) -> Path {
        text.parse().unwrap()
    }

    #[test]
    fn test_get_follows_keys_and_indices() {
        let config = config();
        let port = config.get(path("server.ports[1]").segments()).unwrap();
        assert_eq!(port.kind, ValueKind::Int(443.into()));
        assert_eq!(config.get(&[]), Some(&config));
        for missing in [
            "server.ports[2]",
            "server.port",
            "name[0]",
            "server.ports.x",
        ] {
            assert_eq!(config.get(path(missing).segments()), None, "{missing}");
        }
    }

    #[test]
    fn test_walk_visits_parents_first_in_source_order() {
        let mut seen = Vec::new();
        config().walk(|at, _| {
            let shown =
                Path::from_segments(at.to_vec()).map_or_else(String::new, |p| p.to_string());
            seen.push(shown);
        });
        assert_eq!(
            seen,
            [
                "",
                "server",
                "server.ports",
                "server.ports[0]",
                "server.ports[1]",
                "name"
            ]
        );
    }
}
