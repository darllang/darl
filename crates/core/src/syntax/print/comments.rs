//! Comments carried from a source into printed Darl: the comment lines
//! above a key, with a blank line between them or before the key kept, and a
//! comment at the end of the key's line. Each is found by the position of
//! the key it belongs to, so it follows its item wherever the item prints.
//! KDL's block and slashdash comments become one line comment per line, or
//! join the end-of-line comment when they sit inside a node's line.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::schema::{
    AnnotatedType, Field, RecordType, Schema, TypeExpr, TypeKind, VisitType, walk_type,
};
use crate::value::{
    Format, Object, Origin, Provenance, Source, SourceId, SourceMap, Span, Value, ValueKind,
};

use super::super::document::{DARL_RULE, InlineTypes};
use super::super::error::SyntaxError;
use super::super::lexer::{BYTE_ORDER_MARK, comment_spans};
use super::COMMENT_MARK;
use super::kdl::{line_comments, line_start, own_line_comments};

// ========================================================================
// Constants
// ========================================================================

/// Text that may come between a key and its line's comment: the rest of a
/// TOML header, a colon, an opening brace.
const KEY_LINE_PUNCTUATION: &[char] = &[']', '[', '{', ':', '=', ',', ' ', '\t'];
/// What ends a list or an object written with brackets.
const CLOSING_BRACKETS: [char; 2] = ['}', ']'];
/// Between the comments of one KDL line, which print as one.
const KDL_PIECE_SEPARATOR: &str = "; ";
/// What follows `#` in Darl's directives, `#:schema` and `#:darl`.
const DIRECTIVES: [&str; 2] = [":schema", ":darl"];

// ========================================================================
// Data Structures
// ========================================================================

/// Comments to print with a document.
#[derive(Debug, Clone, Default)]
pub struct Comments {
    /// By the source position of the key each belongs to.
    by_key: HashMap<(SourceId, usize), MemberComments>,
    /// By the source position of the list item each belongs to.
    by_item: HashMap<(SourceId, usize), MemberComments>,
    /// Comment lines after a list's or object's last item, before its
    /// closing bracket, by the source position of the list or object.
    closing: HashMap<(SourceId, usize), Vec<CommentLine>>,
    /// Comment lines after the last item, printed at the end.
    pub end: Vec<String>,
}

/// A plain comment in Darl text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    /// Where it is written, `#` included.
    pub span: Span,
    /// Its words, as [`MemberComments`] holds them.
    pub text: String,
}

/// The comments of one member or list item: lines above it, a comment at the end of its first line, and one after the
/// closing bracket of a value that spans several lines.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemberComments {
    pub above: Vec<CommentLine>,
    pub after: Option<String>,
    pub after_last: Option<String>,
}

/// A line among the comments above an item or before a closing bracket.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentLine {
    Blank,
    /// A comment's words; empty for a bare comment mark.
    Text(String),
}

/// Comment lines read from a source, and the source lines they span.
#[derive(Clone)]
struct CommentRun {
    end: usize,
    lines: Vec<CommentLine>,
    start: usize,
}

struct Collector<'a> {
    /// Lines whose end-of-line comment an item has taken.
    ended: HashSet<(SourceId, usize)>,
    /// Lines whose comments above an item has taken.
    claimed: HashSet<(SourceId, usize)>,
    /// The comments on lines of their own in each KDL source, scanned once.
    kdl_runs: RefCell<HashMap<SourceId, Rc<[CommentRun]>>>,
    comments: Comments,
    sources: &'a SourceMap,
}

// ========================================================================
// Comments
// ========================================================================

impl Comments {
    /// The comments of the member whose key is at `key`.
    pub fn of(&self, key: Provenance) -> Option<&MemberComments> {
        self.by_key.get(&(key.source, key.span.start))
    }

    /// The comments of the list item at `item`.
    pub fn of_item(&self, item: Provenance) -> Option<&MemberComments> {
        self.by_item.get(&(item.source, item.span.start))
    }

    /// The comment lines before the closing bracket of the list or object
    /// at `container`.
    pub fn closing(&self, container: Provenance) -> &[CommentLine] {
        self.closing
            .get(&(container.source, container.span.start))
            .map_or(&[], Vec::as_slice)
    }

    /// Adds a line above the member whose key is at `key`.
    pub fn add_above(&mut self, key: Provenance, line: impl Into<String>) {
        self.by_key
            .entry((key.source, key.span.start))
            .or_default()
            .above
            .push(CommentLine::Text(line.into()));
    }
}

// ========================================================================
// Entry Point
// ========================================================================

/// The comments in the sources `value` was read from, and on the types a
/// Darl file writes for itself, `inline`.
pub fn collect_comments(
    value: &Value,
    inline: Option<&InlineTypes>,
    sources: &SourceMap,
) -> Comments {
    let mut collector = Collector::new(sources);
    if let Some(inline) = inline {
        for decl in inline.types.values() {
            collector.walk_decl(inline.source, decl.name_span, &decl.ty);
        }
        for entry in &inline.entries {
            collector.walk_type(inline.source, &entry.ty);
        }
    }
    // A root that is not an object has no key; it takes comments as an item.
    if !matches!(value.kind, ValueKind::Object(_)) {
        collector.attach_item(value.provenance, value.provenance, inner_end(value));
    }
    collector.walk(value);
    collector.comments.end = collector.trailing_lines(value.provenance.source);
    collector.comments
}

/// The comments in a schema's source.
pub fn collect_schema_comments(schema: &Schema, sources: &SourceMap) -> Comments {
    let mut collector = Collector::new(sources);
    if let Some(version) = &schema.version {
        let at = schema_provenance(schema.source, version.span);
        collector.attach_key(at, at, false);
    }
    for import in &schema.imports {
        let at = schema_provenance(schema.source, import.span);
        collector.attach_key(at, at, false);
    }
    for decl in schema.types.values() {
        collector.walk_decl(schema.source, decl.name_span, &decl.ty);
    }
    for decl in schema.defs.values() {
        let name = schema_provenance(schema.source, decl.name_span);
        let end = schema_provenance(schema.source, decl.body.span);
        collector.attach_key(name, end, false);
    }
    collector.walk_record(schema.source, &schema.root);
    collector.comments.end = collector.trailing_lines(schema.source);
    collector.comments
}

/// The plain comments in Darl `text`, in order; directives are not comments.
pub fn scan_comments(text: &str) -> Result<Vec<Comment>, SyntaxError> {
    let spans = comment_spans(text)?;
    Ok(spans
        .into_iter()
        .map(|span| Comment {
            span,
            text: comment_text(&text[span.start + COMMENT_MARK.len()..span.end]),
        })
        .collect())
}

// ========================================================================
// Collector
// ========================================================================

impl<'a> Collector<'a> {
    fn new(sources: &'a SourceMap) -> Self {
        Self {
            claimed: HashSet::new(),
            comments: Comments::default(),
            ended: HashSet::new(),
            kdl_runs: RefCell::new(HashMap::new()),
            sources,
        }
    }

    // --------------------------------------------------------------
    // Values
    // --------------------------------------------------------------

    fn walk(&mut self, value: &Value) {
        match &value.kind {
            ValueKind::Annotated(annotated) => self.walk(&annotated.value),
            ValueKind::Object(object) => self.walk_members(object),
            ValueKind::List(items) => self.walk_items(items),
            ValueKind::Bool(_)
            | ValueKind::Decimal(_)
            | ValueKind::Hole(_)
            | ValueKind::Int(_)
            | ValueKind::Null
            | ValueKind::Quantity(_)
            | ValueKind::String(_)
            | ValueKind::Symbol(_)
            | ValueKind::Template(_)
            | ValueKind::Typed(_) => return,
        }
        self.attach_closing(value.provenance, inner_end(value));
    }

    /// A label group prints as its labelled blocks, so the blocks' own keys
    /// take the comments.
    fn walk_members(&mut self, object: &Object) {
        for (_, member) in object.iter() {
            if member.value.provenance.origin != Origin::LabelGroup {
                let end = member.value.provenance;
                let closes_alone = self.closes_alone(end, inner_end(&member.value));
                self.attach_key(member.key_provenance, end, closes_alone);
            }
            self.walk(&member.value);
        }
    }

    /// Items that share a line share its comments, which go to the first.
    fn walk_items(&mut self, items: &[Value]) {
        let mut index = 0;
        while index < items.len() {
            let first = &items[index];
            let line = self.line_of(first.provenance);
            let mut last = index;
            while let Some(next) = items.get(last + 1)
                && next.provenance.source == first.provenance.source
                && self.line_of(next.provenance) == line
            {
                last += 1;
            }
            let end = items[last].provenance;
            self.attach_item(first.provenance, end, inner_end(&items[last]));
            items[index..=last].iter().for_each(|item| self.walk(item));
            index = last + 1;
        }
    }

    // --------------------------------------------------------------
    // Schemas
    // --------------------------------------------------------------

    /// A `type` declaration whose name is at `name`.
    fn walk_decl(&mut self, source: SourceId, name: Span, ty: &TypeExpr) {
        let end = schema_provenance(source, ty.span);
        let closes_alone = self.closes_alone(end, type_inner_end(ty));
        self.attach_key(schema_provenance(source, name), end, closes_alone);
        self.walk_type(source, ty);
    }

    fn walk_record(&mut self, source: SourceId, record: &RecordType) {
        TypeComments {
            collector: self,
            source,
        }
        .visit_record(record);
    }

    /// Records inside `ty` hold fields, and comments before their `}`.
    fn walk_type(&mut self, source: SourceId, ty: &TypeExpr) {
        TypeComments {
            collector: self,
            source,
        }
        .visit_type(ty);
    }

    // --------------------------------------------------------------
    // Lines
    // --------------------------------------------------------------

    /// Records the comments of the member whose key is at `key`.
    /// Attaches comments to the list item, or root value, that starts at
    /// `item` and ends at `end`.
    fn attach_item(&mut self, item: Provenance, end: Provenance, inner_end: Option<usize>) {
        let closes_alone = self.closes_alone(end, inner_end);
        if let Some(comments) = self.attach(item, end, closes_alone) {
            self.comments
                .by_item
                .insert((item.source, item.span.start), comments);
        }
    }

    fn attach_key(&mut self, key: Provenance, end: Provenance, closes_alone: bool) {
        if let Some(comments) = self.attach(key, end, closes_alone) {
            self.comments
                .by_key
                .insert((key.source, key.span.start), comments);
        }
    }

    /// The comments of the item that starts at `key` and ends at `end`,
    /// leaving out those an earlier item took; `closes_alone` says `end` is
    /// a closing bracket on a line of its own.
    fn attach(
        &mut self,
        key: Provenance,
        end: Provenance,
        closes_alone: bool,
    ) -> Option<MemberComments> {
        let source = self.sources.get(key.source);
        let marker = comment_marker(source.format())?;
        let line = source.locate(key.span.start).line;
        let runs = self.runs(key.source);
        let mut above = Vec::new();
        let mut top = line;
        let mut next = line - 1;
        while next > 0 {
            let Some(run) = comment_ending_at(source, marker, next, &runs) else {
                break;
            };
            if (run.start..=run.end).any(|line| self.claimed.contains(&(key.source, line))) {
                break;
            }
            if run.lines != [CommentLine::Blank] {
                top = run.start;
            }
            above.extend(run.lines.into_iter().rev());
            next = run.start - 1;
        }
        (top..line).for_each(|line| {
            self.claimed.insert((key.source, line));
        });
        while above.last() == Some(&CommentLine::Blank) {
            above.pop();
        }
        above.reverse();
        above.dedup_by(|a, b| *a == CommentLine::Blank && *b == CommentLine::Blank);
        let same_line = source.locate(end.span.end).line == line && end.source == key.source;
        // A list item is its own key, and may open a bracket its line ends after.
        let line_end = if same_line {
            end.span.end.max(key.span.end)
        } else if source.locate(key.span.end).line > line {
            key.span.start
        } else {
            key.span.end
        };
        // A KDL line may hold comments anywhere, so all of it is read.
        let after_from = if source.format() == Format::Kdl {
            line_start(source.text(), key.span.start)
        } else {
            line_end
        };
        let after = self.take_line_end(key.source, line, after_from, marker);
        let after_last = if same_line || !closes_alone {
            None
        } else {
            let last = source.locate(end.span.end).line;
            self.take_line_end(key.source, last, end.span.end, marker)
        };
        self.claimed.insert((key.source, line));
        let comments = MemberComments {
            above,
            after,
            after_last,
        };
        (comments != MemberComments::default()).then_some(comments)
    }

    /// The comment that ends `line` after `offset`, unless an item took it.
    fn take_line_end(
        &mut self,
        id: SourceId,
        line: usize,
        offset: usize,
        marker: &str,
    ) -> Option<String> {
        if self.ended.contains(&(id, line)) {
            return None;
        }
        let source = self.sources.get(id);
        let comment = if source.format() == Format::Kdl {
            let pieces = line_comments(source.text(), offset);
            (!pieces.is_empty()).then(|| pieces.join(KDL_PIECE_SEPARATOR))
        } else {
            let rest = source.text().get(offset..).unwrap_or_default();
            rest[..rest.find('\n').unwrap_or(rest.len())]
                .trim_start_matches(KEY_LINE_PUNCTUATION)
                .strip_prefix(marker)
                .map(comment_text)
        }?;
        self.ended.insert((id, line));
        Some(comment)
    }

    /// Whether the value at `at` ends with a bracket on a line after its
    /// last child, which ends at `inner_end`, so a comment after it belongs
    /// to it and not to that child.
    fn closes_alone(&self, at: Provenance, inner_end: Option<usize>) -> bool {
        let source = self.sources.get(at.source);
        let last_child_line = inner_end.map_or(0, |end| source.locate(end).line);
        is_bracketed(source, at) && source.locate(at.span.end).line > last_child_line
    }

    /// The comment lines between the end of the last child, `inner_end`,
    /// and the closing bracket of the list or object at `at`; nothing unless
    /// only comments and blank lines come between.
    fn attach_closing(&mut self, at: Provenance, inner_end: Option<usize>) {
        let source = self.sources.get(at.source);
        let Some(marker) = comment_marker(source.format()) else {
            return;
        };
        if !is_bracketed(source, at) {
            return;
        }
        let first = source.locate(inner_end.unwrap_or(at.span.start)).line + 1;
        let close = source.locate(at.span.end - 1).line;
        let runs = self.runs(at.source);
        let mut lines = Vec::new();
        let mut next = first;
        while next < close {
            let Some(run) = comment_starting_at(source, marker, next, &runs) else {
                return;
            };
            lines.extend(run.lines);
            next = run.end + 1;
        }
        if next > close {
            return;
        }
        (first..close).for_each(|line| {
            self.claimed.insert((at.source, line));
        });
        while lines.last() == Some(&CommentLine::Blank) {
            lines.pop();
        }
        let leading = lines
            .iter()
            .take_while(|line| **line == CommentLine::Blank)
            .count();
        lines.drain(..leading);
        lines.dedup_by(|a, b| *a == CommentLine::Blank && *b == CommentLine::Blank);
        if !lines.is_empty() {
            self.comments
                .closing
                .insert((at.source, at.span.start), lines);
        }
    }

    /// The comments on lines of their own in a KDL source; none elsewhere,
    /// where a line's text tells.
    fn runs(&self, id: SourceId) -> Rc<[CommentRun]> {
        let source = self.sources.get(id);
        if source.format() != Format::Kdl {
            return Rc::from([]);
        }
        let mut cache = self.kdl_runs.borrow_mut();
        let runs = cache.entry(id).or_insert_with(|| {
            own_line_comments(source.text())
                .into_iter()
                .map(|comment| CommentRun {
                    end: source.locate(comment.span.end).line,
                    lines: comment.lines.into_iter().map(CommentLine::Text).collect(),
                    start: source.locate(comment.span.start).line,
                })
                .collect()
        });
        Rc::clone(runs)
    }

    /// The line `at` starts on.
    fn line_of(&self, at: Provenance) -> usize {
        self.sources.get(at.source).locate(at.span.start).line
    }

    /// Comment lines after the last line with anything else on it.
    fn trailing_lines(&self, id: SourceId) -> Vec<String> {
        let source: &Source = self.sources.get(id);
        let Some(marker) = comment_marker(source.format()) else {
            return Vec::new();
        };
        let runs = self.runs(id);
        let mut lines: Vec<String> = Vec::new();
        let mut next = source.locate(source.text().len()).line;
        while next > 0 {
            let Some(run) = comment_ending_at(source, marker, next, &runs) else {
                break;
            };
            let texts = run.lines.into_iter().rev().filter_map(|line| match line {
                CommentLine::Blank => None,
                CommentLine::Text(text) => Some(text),
            });
            lines.extend(texts);
            next = run.start - 1;
        }
        lines.reverse();
        lines
    }
}

/// Comments on the fields of the records inside a schema type, from the
/// file `source`.
struct TypeComments<'c, 'a> {
    collector: &'c mut Collector<'a>,
    source: SourceId,
}

impl<'t> VisitType<'t> for TypeComments<'_, '_> {
    fn visit_type(&mut self, ty: &'t TypeExpr) {
        walk_type(self, ty);
        if matches!(ty.kind, TypeKind::Record(_)) {
            let at = schema_provenance(self.source, ty.span);
            self.collector.attach_closing(at, type_inner_end(ty));
        }
    }

    fn visit_record(&mut self, record: &'t RecordType) {
        if let Some(prefix) = &record.env_prefix {
            let at = schema_provenance(self.source, prefix.span);
            self.collector.attach_key(at, at, false);
        }
        for (name, field) in &record.fields {
            self.visit_field(record, name, field);
        }
        if let Some(rest) = &record.rest {
            let at = schema_provenance(self.source, rest.span);
            self.collector.attach_key(at, at, false);
            self.visit_type(rest);
        }
    }

    fn visit_field(&mut self, _record: &'t RecordType, _name: &'t str, field: &'t Field) {
        let source = self.source;
        let end = schema_provenance(source, Span::new(field.name_span.start, field_end(field)));
        let closes_alone = self.collector.closes_alone(end, type_inner_end(&field.ty));
        self.collector.attach_key(
            schema_provenance(source, field.name_span),
            end,
            closes_alone,
        );
        if !field.ty_inferred {
            self.visit_type(&field.ty);
        }
        if let Some(default) = &field.default {
            self.collector.walk(default);
        }
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// The comment or blank line at `line`, or the KDL comment that ends on it.
fn comment_ending_at(
    source: &Source,
    marker: &str,
    line: usize,
    runs: &[CommentRun],
) -> Option<CommentRun> {
    let run = runs.iter().find(|run| run.end == line).cloned();
    run.or_else(|| single_line(source, marker, line))
}

/// The comment or blank line at `line`, or the KDL comment that starts on it.
fn comment_starting_at(
    source: &Source,
    marker: &str,
    line: usize,
    runs: &[CommentRun],
) -> Option<CommentRun> {
    let run = runs.iter().find(|run| run.start == line).cloned();
    run.or_else(|| single_line(source, marker, line))
}

/// A blank line or a line comment at `line`; in KDL, where a `//` line may
/// sit inside a string, only the scan finds comments.
fn single_line(source: &Source, marker: &str, line: usize) -> Option<CommentRun> {
    let trimmed = line_text(source, line);
    let comment_line = if trimmed.is_empty() {
        CommentLine::Blank
    } else if source.format() == Format::Kdl {
        return None;
    } else {
        CommentLine::Text(comment_text(line_comment(
            trimmed,
            marker,
            source.format(),
        )?))
    };
    Some(CommentRun {
        end: line,
        lines: vec![comment_line],
        start: line,
    })
}

/// Where the last value directly inside a list or an object ends, among
/// those written in the same source.
fn inner_end(value: &Value) -> Option<usize> {
    let children: Vec<&Value> = match &value.kind {
        ValueKind::Annotated(annotated) => return inner_end(&annotated.value),
        ValueKind::Object(object) => object.iter().map(|(_, member)| &member.value).collect(),
        ValueKind::List(items) => items.iter().collect(),
        ValueKind::Bool(_)
        | ValueKind::Decimal(_)
        | ValueKind::Hole(_)
        | ValueKind::Int(_)
        | ValueKind::Null
        | ValueKind::Quantity(_)
        | ValueKind::String(_)
        | ValueKind::Symbol(_)
        | ValueKind::Template(_)
        | ValueKind::Typed(_) => Vec::new(),
    };
    children
        .iter()
        .filter(|child| child.provenance.source == value.provenance.source)
        .map(|child| child.provenance.span.end)
        .max()
}

/// The text of `line`, trimmed, without a byte order mark.
fn line_text(source: &Source, line: usize) -> &str {
    source
        .line_text(line)
        .trim_start_matches(BYTE_ORDER_MARK)
        .trim()
}

/// Where a schema item at `span` is written.
fn schema_provenance(source: SourceId, span: Span) -> Provenance {
    Provenance::new(source, span, DARL_RULE)
}

/// Where everything a field writes ends: its type, `@env`, default, and
/// predicate.
fn field_end(field: &Field) -> usize {
    [
        Some(field.ty.span.end),
        field.env.as_ref().map(|env| env.span.end),
        field
            .default
            .as_ref()
            .map(|default| default.provenance.span.end),
        field.predicate.as_ref().map(|predicate| predicate.span.end),
    ]
    .into_iter()
    .flatten()
    .max()
    .unwrap_or(field.name_span.end)
}

/// Where the last field of a record type ends, through `?`.
fn type_inner_end(ty: &TypeExpr) -> Option<usize> {
    match &ty.kind {
        TypeKind::Record(record) => record.fields.values().map(field_end).max(),
        TypeKind::Annotated(AnnotatedType { ty: inner, .. }) | TypeKind::Optional(inner) => {
            type_inner_end(inner)
        }
        TypeKind::Builtin(_)
        | TypeKind::Enum(_)
        | TypeKind::List(_)
        | TypeKind::Map(_)
        | TypeKind::Measure(_)
        | TypeKind::Named(_)
        | TypeKind::Refined(_)
        | TypeKind::Union(_) => None,
    }
}

/// Whether the value at `at` ends with a closing bracket.
fn is_bracketed(source: &Source, at: Provenance) -> bool {
    source
        .text()
        .get(..at.span.end)
        .is_some_and(|text| text.ends_with(CLOSING_BRACKETS))
}

/// How a format starts a line comment, if it has them.
fn comment_marker(format: Format) -> Option<&'static str> {
    match format {
        Format::Toml | Format::Darl | Format::Yaml => Some("#"),
        Format::Kdl => Some("//"),
        Format::Env | Format::Json => None,
    }
}

/// The comment a trimmed line holds, if it is one; a Darl directive
/// line is not a comment.
fn line_comment<'l>(trimmed: &'l str, marker: &str, format: Format) -> Option<&'l str> {
    let comment = trimmed.strip_prefix(marker)?;
    let is_directive = format == Format::Darl
        && DIRECTIVES
            .iter()
            .any(|directive| comment.starts_with(directive));
    (!is_directive).then_some(comment)
}

/// A comment's words, without the marker and the one space after it.
pub(super) fn comment_text(comment: &str) -> String {
    comment
        .strip_prefix(' ')
        .unwrap_or(comment)
        .trim_end()
        .to_owned()
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::value::Source;

    use super::super::super::parser::parse;
    use super::super::{PrintOptions, print_document};
    use super::*;

    fn reprint(text: &str) -> String {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("c.darl", Format::Darl, text));
        let value = parse(id, text).unwrap().into_value();
        let options = PrintOptions {
            comments: collect_comments(&value, None, &sources),
            ..PrintOptions::default()
        };
        print_document(&value, &options)
    }

    #[test]
    fn test_collect_comments_keeps_them_with_their_items() {
        let text = "\
# Service settings.

# Shown in the UI.
title = \"Inventory\"  # display name
ratio = 0.75

server {  # the HTTP side
    # Every interface.
    host = \"0.0.0.0\"
}

route.\"/a\" {  # list items
    handler = \"list\"
}

# The end.
";
        assert_eq!(reprint(text), text);
    }

    #[test]
    fn test_collect_comments_never_prints_a_directive() {
        let text = "#:schema ./s.darl\n#:not a directive in the output\nx = 1\n";
        let printed = reprint(text);
        assert!(printed.starts_with("# :not a directive"), "{printed}");
        assert!(
            !printed.contains("#:schema"),
            "the directive is not a comment:\n{printed}"
        );
    }

    #[test]
    fn test_collect_comments_keeps_a_header_set_off_by_a_blank_line() {
        let text = "# The file.\n\n\nname = \"api\"\n";
        assert_eq!(reprint(text), "# The file.\n\nname = \"api\"\n");
    }

    #[test]
    fn test_collect_comments_keeps_them_in_lists_and_before_closing_brackets() {
        let text = "\
xs = [1,  # one
    # two next
    2, 3,  # a pair
    { a = 1  # inner
        b = 2 },
    # the end of the list
]  # after the list

server {
    port = 80
    # the end of the block
}  # after the block
";
        let expected = "\
xs = [
    1  # one
    # two next
    2  # a pair
    3
    {
        a = 1  # inner
        b = 2
    }
    # the end of the list
]  # after the list

server {
    port = 80
    # the end of the block
}  # after the block
";
        assert_eq!(reprint(text), expected);
        assert_eq!(reprint(expected), expected);
    }

    #[test]
    fn test_collect_comments_tells_an_empty_comment_from_a_blank_line() {
        let text = "# a\n#\n# b\n\nx = 1\n";
        assert_eq!(reprint(text), text);
    }

    #[test]
    fn test_scan_comments_skips_strings_and_directives() {
        let text = "#:darl 0.0\n#:other\na = \"# not one\"  #  kept  \n#\n";
        let texts: Vec<String> = scan_comments(text)
            .unwrap()
            .into_iter()
            .map(|comment| comment.text)
            .collect();
        assert_eq!(texts, [":other", " kept", ""]);
    }
}
