//! The edits: set a value, remove an entry, push an item onto a list.

use crate::value::{Format, Path, PathSegment, Source, SourceMap, Span, Value, is_bare_key};

use super::super::error::SyntaxError;
use super::super::parser::{ENTRY_SIGN, parse};
use super::super::print::quote_string;
use super::error::EditError;
use super::locate::{Container, Found, Kind, locate};
use super::splice::{indent_at, indented, line_end, line_start, removal};

// ========================================================================
// Constants
// ========================================================================

/// What an entry written inside a block is indented by beyond the block,
/// when the block has no entry to copy it from.
const INDENT: &str = "  ";

// ========================================================================
// Functions
// ========================================================================

/// `text` with the value at `path` set to `fragment`, Darl text such as
/// `true` or `[1, 2]`: the value replaced in place when the document holds
/// it, else written as a new entry after the last one of the object it
/// goes in, the objects on the way added as a dotted key.
pub fn set(text: &str, path: &Path, fragment: &str) -> Result<String, EditError> {
    let root = read(text)?;
    check_fragment(fragment)?;
    let edited = match locate(text, &root, path)? {
        Found::Here(located) => {
            let indent = indent_at(text, located.entry.start);
            let value = indented(fragment, indent);
            let block = located
                .key_end
                .is_some_and(|end| !text[end..located.value.start].contains(ENTRY_SIGN));
            match (block, fragment.trim_start().starts_with('{')) {
                (true, false) => {
                    let key_end = located.key_end.expect("a block has a key");
                    replace(
                        text,
                        Span::new(key_end, located.value.end),
                        &format!(" {ENTRY_SIGN} {value}"),
                    )
                }
                _ => replace(text, located.value, &value),
            }
        }
        Found::Missing {
            container,
            prefix,
            rest,
        } => {
            let key = dotted_key(path, &prefix, &rest)?;
            add_entry(text, container, &key, fragment)
        }
    };
    checked(edited, path)
}

/// `text` without the entry at `path`, a member or a list item; an entry
/// alone on its lines goes with those lines and the comments just above.
pub fn remove(text: &str, path: &Path) -> Result<String, EditError> {
    let root = read(text)?;
    let Found::Here(located) = locate(text, &root, path)? else {
        return Err(EditError::NotFound(path.clone()));
    };
    checked(replace(text, removal(text, located.entry), ""), path)
}

/// `text` with `fragment` added as the last item of the list at `path`, the
/// list made when the document has none there.
pub fn push(text: &str, path: &Path, fragment: &str) -> Result<String, EditError> {
    let root = read(text)?;
    check_fragment(fragment)?;
    let located = match locate(text, &root, path)? {
        Found::Here(located) => located,
        Found::Missing { .. } => return set(text, path, &format!("[{}]", fragment.trim())),
    };
    let Kind::List { last_end, len } = located.kind else {
        return Err(EditError::NotAList(path.clone()));
    };
    let list = located.value;
    let edited = match (len, last_end) {
        (0, _) | (_, None) => replace(text, list, &format!("[{}]", fragment.trim())),
        (_, Some(_)) if text[list.start..list.end].contains('\n') => {
            let indent = inner_indent(text, list);
            let item = indented(fragment, &indent);
            insert(
                text,
                line_start(text, list.end - 1),
                &format!("{indent}{item}\n"),
            )
        }
        (_, Some(last)) => insert(text, last, &format!(", {}", fragment.trim())),
    };
    checked(edited, path)
}

/// Parses `text`, refusing a document whose spans cannot be trusted.
fn read(text: &str) -> Result<Value, EditError> {
    parse_text(text).map_err(EditError::Document)
}

/// Parses `text` as a whole document.
fn parse_text(text: &str) -> Result<Value, SyntaxError> {
    let mut sources = SourceMap::new();
    let id = sources.add(Source::new("edited", Format::Darl, text));
    parse(id, text).map(|document| document.into_value())
}

/// Refuses `fragment` unless it is one Darl value on its own.
fn check_fragment(fragment: &str) -> Result<(), EditError> {
    parse_text(&format!("value {ENTRY_SIGN} {}\n", fragment.trim()))
        .map(|_| ())
        .map_err(|error| EditError::Fragment {
            error,
            fragment: fragment.to_string(),
        })
}

/// `edited`, unless it no longer reads.
fn checked(edited: String, path: &Path) -> Result<String, EditError> {
    match parse_text(&edited) {
        Ok(_) => Ok(edited),
        Err(error) => Err(EditError::Result {
            error,
            path: path.clone(),
        }),
    }
}

/// The key a new entry is written under: the dotted `prefix` from the
/// object it goes in, then the keys of the path the document lacks.
fn dotted_key(path: &Path, prefix: &[String], rest: &[PathSegment]) -> Result<String, EditError> {
    let mut keys: Vec<String> = prefix.to_vec();
    for segment in rest {
        match segment {
            PathSegment::Key(key) => keys.push(key.clone()),
            PathSegment::Index(_) => return Err(EditError::NoItem(path.clone())),
        }
    }
    Ok(keys
        .iter()
        .map(|key| match is_bare_key(key) {
            true => key.clone(),
            false => quote_string(key),
        })
        .collect::<Vec<_>>()
        .join("."))
}

/// `text` with the entry `key` holding `fragment` added to `container`
/// after its last entry, in the container's own layout.
fn add_entry(text: &str, container: Container, key: &str, fragment: &str) -> String {
    let fragment = fragment.trim();
    let block = container.holds_blocks && fragment.starts_with('{');
    let entry = |indent: &str| {
        let value = indented(fragment, indent);
        match block {
            true => format!("{key} {value}"),
            false => format!("{key} {ENTRY_SIGN} {value}"),
        }
    };
    let span = container.span;
    if container.root {
        let at = container
            .last_end
            .map_or(text.len(), |last| line_end(text, last));
        let lead = match at > 0 && !text[..at].ends_with('\n') {
            true => "\n",
            false => "",
        };
        return insert(text, at, &format!("{lead}{}\n", entry("")));
    }
    let multiline = text[span.start..span.end].contains('\n');
    match (container.last_end, multiline) {
        (Some(_), true) => {
            let indent = inner_indent(text, span);
            insert(
                text,
                line_start(text, span.end - 1),
                &format!("{indent}{}\n", entry(&indent)),
            )
        }
        (Some(last), false) => insert(text, last, &format!(", {}", entry(""))),
        (None, _) if container.holds_blocks => {
            let outer = indent_at(text, span.start);
            let indent = format!("{outer}{INDENT}");
            replace(
                text,
                span,
                &format!("{{\n{indent}{}\n{outer}}}", entry(&indent)),
            )
        }
        (None, _) => replace(text, span, &format!("{{ {} }}", entry(""))),
    }
}

/// The indent of the entries inside the bracketed `span` spread over
/// lines: the first entry's, else the closing bracket's and one step more.
fn inner_indent(text: &str, span: Span) -> String {
    let first = line_end(text, span.start);
    let close = line_start(text, span.end - 1);
    match first < close {
        true => indent_at(text, first).to_string(),
        false => format!("{}{INDENT}", indent_at(text, span.end - 1)),
    }
}

/// `text` with `span` replaced by `with`.
fn replace(text: &str, span: Span, with: &str) -> String {
    format!("{}{with}{}", &text[..span.start], &text[span.end..])
}

/// `text` with `with` put in at `at`.
fn insert(text: &str, at: usize, with: &str) -> String {
    replace(text, Span::new(at, at), with)
}
