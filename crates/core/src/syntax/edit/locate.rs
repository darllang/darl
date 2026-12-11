//! The text a path names, read from the spans the parser records.
//!
//! A dotted key such as `a.b.c = 1` makes objects with no text of their own
//! (`a` and `a.b`); an entry added under one is written beside the dotted
//! key, under the nearest object that has text, with the dotted path from
//! there as its key.

use crate::value::{Origin, Path, PathSegment, Span, Value, ValueKind};

use super::super::parser::ENTRY_SIGN;
use super::error::EditError;

// ========================================================================
// Data Structures
// ========================================================================

/// Where a path leads in a document.
pub(crate) enum Found {
    /// The path names a value the document holds.
    Here(Located),
    /// The path leaves the document after its first segments; the rest
    /// would go into `container`, under the dotted `prefix` of keys.
    Missing {
        container: Container,
        prefix: Vec<String>,
        rest: Vec<PathSegment>,
    },
}

/// A value the document holds, and the text of the entry it is.
pub(crate) struct Located {
    /// The whole entry: its key (dotted prefix and all) to the value's end,
    /// or the item of a list.
    pub entry: Span,
    /// Where the key ends, for a member; `None` for a list item.
    pub key_end: Option<usize>,
    /// The value itself.
    pub value: Span,
    /// The value, for what kind it is.
    pub kind: Kind,
}

/// The shape of a located value, as an edit needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A list, `len` items long, the last ending at `last_end`.
    List { last_end: Option<usize>, len: usize },
    /// An object written as a block or an inline object.
    Object,
    /// Any other value.
    Scalar,
}

/// An object entries can be added to: the root, a block, or an inline
/// object.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Container {
    /// Whether it may hold blocks: the root or a block, not an inline
    /// object.
    pub holds_blocks: bool,
    /// Where its last entry ends, when it has one.
    pub last_end: Option<usize>,
    /// Its text, braces and all; the whole document for the root.
    pub span: Span,
    /// Whether it is the document itself, with no braces.
    pub root: bool,
}

// ========================================================================
// Functions
// ========================================================================

/// Follows `path` through `root`, parsed from `text`.
pub(crate) fn locate(text: &str, root: &Value, path: &Path) -> Result<Found, EditError> {
    let mut container = Container {
        holds_blocks: true,
        last_end: last_entry_end(root),
        span: root.provenance.span,
        root: true,
    };
    let mut prefix: Vec<String> = Vec::new();
    let mut prefix_start: Option<usize> = None;
    let mut current = root;
    let mut located: Option<Located> = None;
    let segments = path.segments();
    for (at, segment) in segments.iter().enumerate() {
        let missing = |container, prefix: &Vec<String>| Found::Missing {
            container,
            prefix: prefix.clone(),
            rest: segments[at..].to_vec(),
        };
        match (segment, &current.kind) {
            (PathSegment::Key(key), ValueKind::Object(object)) => {
                let Some(member) = object.get(key) else {
                    return Ok(missing(container, &prefix));
                };
                let key_span = member.key_provenance.span;
                let start = prefix_start.unwrap_or(key_span.start);
                let value = &member.value;
                if value.provenance.origin == Origin::LabelGroup {
                    prefix_start.get_or_insert(key_span.start);
                    prefix.push(key.clone());
                } else {
                    prefix.clear();
                    prefix_start = None;
                    if let ValueKind::Object(_) = value.kind {
                        container = Container {
                            holds_blocks: container.holds_blocks
                                && !text[key_span.end..value.provenance.span.start]
                                    .contains(ENTRY_SIGN),
                            last_end: last_entry_end(value),
                            span: value.provenance.span,
                            root: false,
                        };
                    }
                }
                located = Some(Located {
                    entry: Span::new(start, value.provenance.span.end),
                    key_end: Some(key_span.end),
                    value: value.provenance.span,
                    kind: kind_of(value),
                });
                current = value;
            }
            (PathSegment::Index(index), ValueKind::List(items)) => {
                let Some(item) = items.get(*index) else {
                    return Err(EditError::NoItem(path.clone()));
                };
                if let ValueKind::Object(_) = item.kind {
                    container = Container {
                        holds_blocks: false,
                        last_end: last_entry_end(item),
                        span: item.provenance.span,
                        root: false,
                    };
                }
                located = Some(Located {
                    entry: item.provenance.span,
                    key_end: None,
                    value: item.provenance.span,
                    kind: kind_of(item),
                });
                current = item;
            }
            _ => return Err(EditError::NotAContainer(path.clone())),
        }
    }
    Ok(Found::Here(
        located.expect("a path has at least one segment"),
    ))
}

/// The shape of `value`, as an edit needs it.
fn kind_of(value: &Value) -> Kind {
    match &value.kind {
        ValueKind::List(items) => Kind::List {
            last_end: items.last().map(|item| item.provenance.span.end),
            len: items.len(),
        },
        ValueKind::Object(_) => Kind::Object,
        _ => Kind::Scalar,
    }
}

/// Where the last entry written in `object` ends, its dotted keys' values
/// included; `None` when it has none or is not an object.
fn last_entry_end(object: &Value) -> Option<usize> {
    let ValueKind::Object(members) = &object.kind else {
        return None;
    };
    members
        .iter()
        .map(|(_, member)| match member.value.provenance.origin {
            Origin::LabelGroup => last_entry_end(&member.value),
            _ => Some(member.value.provenance.span.end),
        })
        .max()
        .flatten()
}
