//! Layering: configurations from several sources merged into one, in
//! precedence order. Objects merge key by key; any other pair is replaced
//! whole by the higher layer, so lists are never appended and `null` is a
//! value, not a deletion. Every replacement is recorded.

use super::path::PathSegment;
use super::tree::{Member, Object, Value, ValueKind};

// ========================================================================
// Data Structures
// ========================================================================

/// The merged configuration and every replacement made to build it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    /// Replacements in the order they happened, lowest layer first.
    pub overrides: Vec<Override>,
    pub value: Value,
}

/// A value a higher layer replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Override {
    pub path: Vec<PathSegment>,
    /// The value that was there before, with its own provenance.
    pub replaced: Value,
    /// The value that replaced it, with its own provenance.
    pub winner: Value,
}

// ========================================================================
// Entry Point
// ========================================================================

/// Merges `layers`, lowest precedence first; `None` when there are none.
pub fn merge_layers(layers: impl IntoIterator<Item = Value>) -> Option<Merged> {
    let mut layers = layers.into_iter();
    let mut value = layers.next()?;
    let mut overrides = Vec::new();
    for layer in layers {
        value = merge_value(value, layer, &mut Vec::new(), &mut overrides);
    }
    Some(Merged { overrides, value })
}

// ========================================================================
// Merging
// ========================================================================

fn merge_value(
    lower: Value,
    higher: Value,
    path: &mut Vec<PathSegment>,
    overrides: &mut Vec<Override>,
) -> Value {
    match (lower.kind, higher.kind) {
        (ValueKind::Object(lower_object), ValueKind::Object(higher_object)) => {
            let object = merge_objects(lower_object, higher_object, path, overrides);
            Value::new(ValueKind::Object(object), lower.provenance)
        }
        (lower_kind, higher_kind) => {
            let winner = Value::new(higher_kind, higher.provenance);
            overrides.push(Override {
                path: path.clone(),
                replaced: Value::new(lower_kind, lower.provenance),
                winner: winner.clone(),
            });
            winner
        }
    }
}

/// Keys keep the lower layer's order; keys only the higher layer has follow.
fn merge_objects(
    lower: Object,
    higher: Object,
    path: &mut Vec<PathSegment>,
    overrides: &mut Vec<Override>,
) -> Object {
    let mut members: Vec<(String, Member)> = lower
        .iter()
        .map(|(key, member)| (key.to_owned(), member.clone()))
        .collect();
    for (key, member) in higher.iter() {
        let Some(index) = members.iter().position(|(existing, _)| existing == key) else {
            members.push((key.to_owned(), member.clone()));
            continue;
        };
        path.push(PathSegment::Key(key.to_owned()));
        let lower_value = members[index].1.value.clone();
        members[index].1.value = merge_value(lower_value, member.value.clone(), path, overrides);
        path.pop();
    }
    members.into_iter().collect()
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
    use super::*;

    fn int(n: i64, at: Provenance) -> Value {
        Value::new(ValueKind::Int(n.into()), at)
    }

    fn object(members: Vec<(&str, Value)>, at: Provenance) -> Value {
        let object = members
            .into_iter()
            .map(|(key, value)| (key.to_owned(), Member::new(at, value)))
            .collect();
        Value::new(ValueKind::Object(object), at)
    }

    #[test]
    fn test_merge_layers_merges_objects_and_replaces_everything_else() {
        let mut sources = SourceMap::new();
        let rule = RuleId::new(Format::Json, 1);
        let base = Provenance::new(
            sources.add(Source::new("a", Format::Json, "")),
            Span::default(),
            rule,
        );
        let prod = Provenance::new(
            sources.add(Source::new("b", Format::Json, "")),
            Span::default(),
            rule,
        );
        let lower = object(
            vec![
                (
                    "server",
                    object(vec![("port", int(80, base)), ("host", int(1, base))], base),
                ),
                (
                    "tags",
                    Value::new(ValueKind::List(vec![int(1, base)]), base),
                ),
            ],
            base,
        );
        let higher = object(
            vec![
                ("server", object(vec![("port", int(8080, prod))], prod)),
                ("tags", Value::new(ValueKind::List(vec![]), prod)),
                ("debug", Value::new(ValueKind::Null, prod)),
            ],
            prod,
        );
        let merged = merge_layers([lower, higher]).unwrap();
        let ValueKind::Object(root) = &merged.value.kind else {
            panic!("an object");
        };
        assert_eq!(
            root.iter().map(|(key, _)| key).collect::<Vec<_>>(),
            ["server", "tags", "debug"]
        );
        let ValueKind::Object(server) = &root.get("server").unwrap().value.kind else {
            panic!("server merges key by key");
        };
        assert_eq!(server.get("port").unwrap().value, int(8080, prod));
        assert_eq!(server.get("host").unwrap().value, int(1, base));
        assert_eq!(
            root.get("tags").unwrap().value.kind,
            ValueKind::List(vec![])
        );
        let paths: Vec<String> = merged
            .overrides
            .iter()
            .map(|o| Path::from_segments(o.path.clone()).unwrap().to_string())
            .collect();
        assert_eq!(paths, ["server.port", "tags"]);
        assert_eq!(merged.overrides[0].replaced, int(80, base));
        assert_eq!(merged.overrides[0].winner.provenance, prod);
    }
}
