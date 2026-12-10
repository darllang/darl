//! YAML front-end (YAML 1.2): translates YAML text into the IR under rules
//! Y1 to Y17. Plain scalars resolve under the 1.2 core schema; the forms
//! YAML 1.1 read differently, such as `no` and `0755`, stay strings. The
//! tree is built from the parser's events, so scalar styles, duplicate
//! keys, anchors, and positions all survive.
//!
//! The mapping rules are specified in `docs/spec.md`.
//!
//! # Architecture
//!
//! - this module: translation by rule
//! - `lint`: the YAML 1.1 readings worth a warning
//! - `write`: the IR back out as YAML

// Checks
mod lint;

// Output
mod write;

// Re-exports for consumers
pub use lint::{YAML_11_SCALAR_CODE, lint_yaml};
pub use write::write_yaml;

use std::cell::RefCell;

use darl_core::diagnostic::codes::NESTING_TOO_DEEP;
use darl_core::diagnostic::{Code, Diagnostic, Label, Read};
use darl_core::value::limits::{MAX_ALIAS_NODES, MAX_NESTING_DEPTH};
use darl_core::value::{
    Annotated, BigInt, Decimal, Format, Infinity, Member, Object, Provenance, RuleId, SourceId,
    Span, TypedKind, TypedValue, Value, ValueKind, is_identifier, read_templates,
};
use indexmap::IndexMap;
use yaml_rust2::parser::{Event, Parser, Tag};
use yaml_rust2::scanner::{Marker, TScalarStyle};

// ========================================================================
// Constants
// ========================================================================

/// Rule Y1: mapping to Object.
pub const Y1_MAPPING: RuleId = RuleId::new(Format::Yaml, 1);
/// Rule Y2: sequence to List.
pub const Y2_SEQUENCE: RuleId = RuleId::new(Format::Yaml, 2);
/// Rule Y3: quoted or block scalar to String.
pub const Y3_QUOTED: RuleId = RuleId::new(Format::Yaml, 3);
/// Rule Y4: plain scalar the core schema reads as null, bool, or number.
pub const Y4_CORE: RuleId = RuleId::new(Format::Yaml, 4);
/// Rule Y5: any other plain scalar, to String.
pub const Y5_PLAIN: RuleId = RuleId::new(Format::Yaml, 5);
/// Rule Y6: a YAML 1.1 boolean such as `yes`, kept as a String.
pub const Y6_OLD_BOOL: RuleId = RuleId::new(Format::Yaml, 6);
/// Rule Y7: a YAML 1.1 number such as `0755` or `1:30`, kept as a String.
pub const Y7_OLD_NUMBER: RuleId = RuleId::new(Format::Yaml, 7);
/// Rule Y8: alias, to a copy of the anchored value.
pub const Y8_ALIAS: RuleId = RuleId::new(Format::Yaml, 8);
/// Rule Y9: merge key `<<`, to the merged Object.
pub const Y9_MERGE: RuleId = RuleId::new(Format::Yaml, 9);
/// Rule Y10: a mapping, sequence, or alias used as a key: rejected.
pub const Y10_KEY_NOT_STRING: RuleId = RuleId::new(Format::Yaml, 10);
/// Rule Y11: `!!binary` and other tags with no Darl form: rejected.
pub const Y11_TAG: RuleId = RuleId::new(Format::Yaml, 11);
/// Rule Y12: `.nan`: rejected.
pub const Y12_NOT_A_NUMBER: RuleId = RuleId::new(Format::Yaml, 12);
/// Rule Y13: duplicate key in one mapping: rejected.
pub const Y13_DUPLICATE_KEY: RuleId = RuleId::new(Format::Yaml, 13);
/// Rule Y14: a scalar containing `${`, in template mode, to Hole or Template.
pub const Y14_TEMPLATE: RuleId = RuleId::new(Format::Yaml, 14);
/// Rule Y15: each document of a multi-document stream, to its own root.
pub const Y15_DOCUMENT: RuleId = RuleId::new(Format::Yaml, 15);
/// Rule Y16: `.inf`, `+.inf`, and `-.inf` to Infinity.
pub const Y16_INFINITY: RuleId = RuleId::new(Format::Yaml, 16);
/// Rule Y17: a local tag `!Name` on any value, to the annotation `@Name`.
pub const Y17_LOCAL_TAG: RuleId = RuleId::new(Format::Yaml, 17);
/// Rule Y18: a plain key the core schema reads as a number, boolean, or
/// null, such as `200:`, to the key spelled as written; lossy.
pub const Y18_SCALAR_KEY: RuleId = RuleId::new(Format::Yaml, 18);
/// Rule Y19: `!!timestamp` on a scalar, to DateTime or Date.
pub const Y19_TIMESTAMP: RuleId = RuleId::new(Format::Yaml, 19);
/// Rule Y20: `!!binary` on a scalar, to the annotation `@binary` on its
/// base64 text.
pub const Y20_BINARY: RuleId = RuleId::new(Format::Yaml, 20);

/// Every rule this front-end implements, checked against the rule table.
pub const RULES: [RuleId; 20] = [
    Y1_MAPPING,
    Y2_SEQUENCE,
    Y3_QUOTED,
    Y4_CORE,
    Y5_PLAIN,
    Y6_OLD_BOOL,
    Y7_OLD_NUMBER,
    Y8_ALIAS,
    Y9_MERGE,
    Y10_KEY_NOT_STRING,
    Y11_TAG,
    Y12_NOT_A_NUMBER,
    Y13_DUPLICATE_KEY,
    Y14_TEMPLATE,
    Y15_DOCUMENT,
    Y16_INFINITY,
    Y17_LOCAL_TAG,
    Y18_SCALAR_KEY,
    Y19_TIMESTAMP,
    Y20_BINARY,
];

/// Malformed YAML that no translation rule covers.
pub const SYNTAX_CODE: Code = Code::new(1300, "yaml-syntax");
/// Reported under rule Y9, for a merge of something other than mappings.
pub const MERGE_CODE: Code = Code::new(1309, "yaml-merge");
/// Reported under rule Y10.
pub const KEY_NOT_STRING_CODE: Code = Code::new(1310, "yaml-key-not-string");
/// Reported under rule Y11.
pub const TAG_CODE: Code = Code::new(1311, "yaml-unknown-tag");
/// Reported under rule Y12.
pub const NOT_A_NUMBER_CODE: Code = Code::new(1312, "yaml-not-a-number");
/// Reported under rule Y13.
pub const DUPLICATE_KEY_CODE: Code = Code::new(1313, "yaml-duplicate-key");
/// Reported under rule Y14, for a malformed hole.
pub const TEMPLATE_CODE: Code = Code::new(1314, "yaml-template");
/// Reported under rule Y15, when one document was expected and there are more.
pub const DOCUMENTS_CODE: Code = Code::new(1315, "yaml-several-documents");
/// Alias expansion produced more nodes than the limit allows.
pub const ALIAS_EXPANSION_CODE: Code = Code::new(4003, "yaml-alias-expansion");

/// Every code this crate reports, in order.
pub const CODES: &[Code] = &[
    SYNTAX_CODE,
    MERGE_CODE,
    KEY_NOT_STRING_CODE,
    TAG_CODE,
    NOT_A_NUMBER_CODE,
    DUPLICATE_KEY_CODE,
    TEMPLATE_CODE,
    DOCUMENTS_CODE,
    YAML_11_SCALAR_CODE,
    ALIAS_EXPANSION_CODE,
];

const MERGE_KEY: &str = "<<";
/// The core-schema tag handle, as in `!!str`.
const CORE_TAG_HANDLE: &str = "tag:yaml.org,2002:";
const SECONDARY_TAG_HANDLE: &str = "!!";
/// The handle of a local tag, such as `!Ref`, which names an annotation.
const LOCAL_TAG_HANDLE: &str = "!";
/// Core-schema tags that only restate what the value already is.
const PLAIN_TAGS: [&str; 7] = ["str", "int", "float", "bool", "null", "map", "seq"];
const STRING_TAG: &str = "str";
/// The length of a date, `2026-01-31`, at the start of a timestamp.
const DATE_LEN: usize = 10;
const TIMESTAMP_TAG: &str = "timestamp";
const BINARY_TAG: &str = "binary";
/// The annotation `!!binary` becomes, marking the base64 text.
const BINARY_ANNOTATION: &str = "binary";

const NULL_WORDS: [&str; 4] = ["null", "Null", "NULL", "~"];
const TRUE_WORDS: [&str; 3] = ["true", "True", "TRUE"];
const FALSE_WORDS: [&str; 3] = ["false", "False", "FALSE"];
const OLD_BOOL_WORDS: [&str; 16] = [
    "y", "Y", "yes", "Yes", "YES", "n", "N", "no", "No", "NO", "on", "On", "ON", "off", "Off",
    "OFF",
];
const NOT_A_NUMBER_WORDS: [&str; 3] = [".nan", ".NaN", ".NAN"];
const POSITIVE_INFINITY_WORDS: [&str; 6] = [".inf", ".Inf", ".INF", "+.inf", "+.Inf", "+.INF"];
const NEGATIVE_INFINITY_WORDS: [&str; 3] = ["-.inf", "-.Inf", "-.INF"];

// ========================================================================
// Data Structures
// ========================================================================

/// What a plain scalar is under the core schema.
enum Plain {
    Kind(ValueKind, RuleId),
    NotANumber,
}

/// A collection being built while its events arrive.
enum Frame {
    Mapping(MappingFrame),
    Sequence(SequenceFrame),
}

struct MappingFrame {
    /// The annotation a local tag on the mapping names (rule Y17).
    annotation: Option<String>,
    anchor: usize,
    key: Option<PendingKey>,
    members: IndexMap<String, Member>,
    /// Mappings merged in with `<<`, earliest first.
    merged: Vec<Object>,
    start: usize,
}

enum PendingKey {
    /// A key already in the mapping (rule Y13), whose value is dropped.
    Discard,
    Merge,
    Named(String, Provenance),
}

struct SequenceFrame {
    /// The annotation a local tag on the sequence names (rule Y17).
    annotation: Option<String>,
    anchor: usize,
    items: Vec<Value>,
    start: usize,
}

struct Builder<'t> {
    anchors: IndexMap<usize, Value>,
    /// Byte offsets by character index: the parser counts characters, spans count bytes.
    byte_offsets: Vec<usize>,
    /// Nodes produced by alias expansion so far.
    expanded: usize,
    /// Problems read past, each leaving a placeholder, the first value of a
    /// key, or a value read without its tag.
    problems: RefCell<Vec<Diagnostic>>,
    source: SourceId,
    stack: Vec<Frame>,
    text: &'t str,
}

// ========================================================================
// Entry Points
// ========================================================================

/// Translates a YAML document; a stream with more than one document is an
/// error, since only `read_yaml_documents` gives each its own root.
pub fn parse_yaml(source: SourceId, text: &str) -> Result<Value, Diagnostic> {
    read_yaml(source, text)?.into_strict()
}

/// Like `parse_yaml`, reading past the values rules Y9, Y11, Y12, Y13, and
/// Y19 reject. Only malformed YAML, a complex key (Y10), a stream of
/// several documents, or too many aliases stops it.
pub fn read_yaml(source: SourceId, text: &str) -> Result<Read<Value>, Diagnostic> {
    let Read {
        problems,
        value: mut documents,
    } = read_yaml_documents(source, text)?;
    if documents.len() > 1 {
        let second = documents[1].provenance;
        let message = format!(
            "the stream holds {} documents; one was expected",
            documents.len()
        );
        return Err(Diagnostic::error(DOCUMENTS_CODE, message)
            .with_label(Label::at(second).with_message("the second starts here"))
            .with_note("`darl convert --split` writes each document to its own file"));
    }
    let value = documents
        .pop()
        .expect("a stream reads as at least one document");
    Ok(Read { problems, value })
}

/// Like `parse_yaml`, in template mode: `${NAME}` and `${root.path}` in scalars
/// are holes and `$$` is a literal `$` (rule Y14).
pub fn parse_yaml_template(source: SourceId, text: &str) -> Result<Value, Diagnostic> {
    read_yaml_template(source, text)?.into_strict()
}

/// Like `read_yaml`, in template mode (rule Y14).
pub fn read_yaml_template(source: SourceId, text: &str) -> Result<Read<Value>, Diagnostic> {
    let read = read_yaml(source, text)?;
    let value = read_template_mode(&read.value)?;
    Ok(read.map(|_| value))
}

/// Like `read_yaml_documents`, in template mode (rule Y14).
pub fn read_yaml_documents_template(
    source: SourceId,
    text: &str,
) -> Result<Read<Vec<Value>>, Diagnostic> {
    let read = read_yaml_documents(source, text)?;
    let documents = read
        .value
        .iter()
        .map(read_template_mode)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(read.map(|_| documents))
}

/// Every document of a stream, each with its own root (rule Y15), reading
/// past the values `read_yaml` does; an empty stream is one empty document.
pub fn read_yaml_documents(source: SourceId, text: &str) -> Result<Read<Vec<Value>>, Diagnostic> {
    let byte_offsets: Vec<usize> = text
        .char_indices()
        .map(|(offset, _)| offset)
        .chain([text.len()])
        .collect();
    let mut builder = Builder {
        anchors: IndexMap::new(),
        byte_offsets,
        expanded: 0,
        problems: RefCell::new(Vec::new()),
        source,
        stack: Vec::new(),
        text,
    };
    let mut parser = Parser::new_from_str(text);
    let mut documents = Vec::new();
    let mut document_start = 0;
    loop {
        let (event, marker) = parser.next_token().map_err(|error| {
            let span = builder.point(error.marker());
            Diagnostic::error(SYNTAX_CODE, error.info().to_owned())
                .with_label(Label::new(source, span))
        })?;
        match event {
            Event::StreamEnd => {
                if documents.is_empty() {
                    documents.push(empty_document(source));
                }
                return Ok(Read {
                    problems: builder.problems.into_inner(),
                    value: documents,
                });
            }
            Event::DocumentStart => {
                document_start = builder.byte(&marker);
                builder.anchors.clear();
            }
            Event::DocumentEnd | Event::Nothing | Event::StreamStart => {}
            event => {
                if let Some(root) = builder.on_event(event, &marker)? {
                    let provenance = Provenance {
                        rule: Y15_DOCUMENT,
                        ..root.provenance
                    };
                    let start = document_start.min(root.provenance.span.start);
                    let span = Span::new(start, root.provenance.span.end.max(start));
                    documents.push(Value::new(root.kind, Provenance { span, ..provenance }));
                }
            }
        }
    }
}

// ========================================================================
// Builder
// ========================================================================

impl Builder<'_> {
    /// Takes one event; returns a document's root once it is complete.
    fn on_event(&mut self, event: Event, marker: &Marker) -> Result<Option<Value>, Diagnostic> {
        let at = self.byte(marker);
        let value = match event {
            Event::MappingStart(anchor, tag) => {
                self.check_collection_tag(tag.as_ref(), at)?;
                self.reject_complex_key(at)?;
                self.push(Frame::Mapping(MappingFrame {
                    annotation: local_tag(tag.as_ref()),
                    anchor,
                    key: None,
                    members: IndexMap::new(),
                    merged: Vec::new(),
                    start: at,
                }))?;
                return Ok(None);
            }
            Event::SequenceStart(anchor, tag) => {
                self.check_collection_tag(tag.as_ref(), at)?;
                self.reject_complex_key(at)?;
                self.push(Frame::Sequence(SequenceFrame {
                    annotation: local_tag(tag.as_ref()),
                    anchor,
                    items: Vec::new(),
                    start: at,
                }))?;
                return Ok(None);
            }
            Event::MappingEnd => {
                let Some(Frame::Mapping(frame)) = self.stack.pop() else {
                    unreachable!("the parser balances mapping events");
                };
                self.finish_mapping(frame, at)
            }
            Event::SequenceEnd => {
                let Some(Frame::Sequence(frame)) = self.stack.pop() else {
                    unreachable!("the parser balances sequence events");
                };
                let span = Span::new(frame.start, at.max(frame.start));
                let value = Value::new(
                    ValueKind::List(frame.items),
                    self.provenance(span, Y2_SEQUENCE),
                );
                let value = self.annotate(frame.annotation, value);
                self.remember(frame.anchor, &value);
                value
            }
            Event::Scalar(text, style, anchor, tag) => {
                if self.is_awaiting_key() {
                    self.take_key(&text, style, at)?;
                    return Ok(None);
                }
                let value = self.scalar(text, style, tag.as_ref(), at)?;
                self.remember(anchor, &value);
                value
            }
            Event::Alias(anchor) => {
                self.reject_complex_key(at)?;
                let Some(target) = self.anchors.get(&anchor) else {
                    let message = "an alias to an anchor that is not defined yet".to_owned();
                    return Err(self.error(SYNTAX_CODE, message, self.point(marker)));
                };
                self.expanded += count_nodes(target);
                if self.expanded > MAX_ALIAS_NODES {
                    let message = format!("aliases expand to more than {MAX_ALIAS_NODES} nodes");
                    return Err(self.error(ALIAS_EXPANSION_CODE, message, self.point(marker)));
                }
                let span = Span::new(at, at + 1);
                Value::new(target.kind.clone(), self.provenance(span, Y8_ALIAS))
            }
            Event::DocumentEnd
            | Event::DocumentStart
            | Event::Nothing
            | Event::StreamEnd
            | Event::StreamStart => {
                return Ok(None);
            }
        };
        self.attach(value)
    }

    // --------------------------------------------------------------
    // Collections
    // --------------------------------------------------------------

    fn push(&mut self, frame: Frame) -> Result<(), Diagnostic> {
        if self.stack.len() >= MAX_NESTING_DEPTH {
            let at = match &frame {
                Frame::Mapping(frame) => frame.start,
                Frame::Sequence(frame) => frame.start,
            };
            let message = format!("nesting is deeper than {MAX_NESTING_DEPTH} levels");
            return Err(self.error(NESTING_TOO_DEEP, message, Span::new(at, at + 1)));
        }
        self.stack.push(frame);
        Ok(())
    }

    /// Puts a finished value into the collection around it, or returns it
    /// as the document's root.
    fn attach(&mut self, value: Value) -> Result<Option<Value>, Diagnostic> {
        match self.stack.last_mut() {
            None => Ok(Some(value)),
            Some(Frame::Sequence(frame)) => {
                frame.items.push(value);
                Ok(None)
            }
            Some(Frame::Mapping(frame)) => {
                match frame.key.take() {
                    Some(PendingKey::Named(key, key_provenance)) => {
                        frame
                            .members
                            .insert(key, Member::new(key_provenance, value));
                    }
                    Some(PendingKey::Merge) => match merged_objects(&value) {
                        Some(merged) => frame.merged.extend(merged),
                        None => {
                            let message = "`<<` merges a mapping or a list of mappings".to_owned();
                            self.problems.borrow_mut().push(
                                Diagnostic::error(MERGE_CODE, message)
                                    .with_label(Label::at(value.provenance)),
                            );
                        }
                    },
                    Some(PendingKey::Discard) => {}
                    None => unreachable!("scalar keys are taken before values arrive"),
                }
                Ok(None)
            }
        }
    }

    /// Explicit keys come first and win; merged keys follow, earlier merges
    /// winning over later ones, as the merge-key spec says.
    fn finish_mapping(&mut self, frame: MappingFrame, end: usize) -> Value {
        let mut members = frame.members;
        for object in frame.merged {
            for (key, member) in object.iter() {
                if !members.contains_key(key) {
                    let value = Value::new(
                        member.value.kind.clone(),
                        Provenance {
                            rule: Y9_MERGE,
                            ..member.value.provenance
                        },
                    );
                    members.insert(key.to_owned(), Member::new(member.key_provenance, value));
                }
            }
        }
        let span = Span::new(frame.start, end.max(frame.start));
        let object: Object = members.into_iter().collect();
        let value = Value::new(ValueKind::Object(object), self.provenance(span, Y1_MAPPING));
        let value = self.annotate(frame.annotation, value);
        self.remember(frame.anchor, &value);
        value
    }

    /// `value` marked with the annotation a local tag named, if any.
    fn annotate(&self, annotation: Option<String>, value: Value) -> Value {
        let Some(name) = annotation else {
            return value;
        };
        let provenance = Provenance {
            rule: Y17_LOCAL_TAG,
            ..value.provenance
        };
        let annotated = Annotated {
            name,
            value: Box::new(value),
        };
        Value::new(ValueKind::Annotated(annotated), provenance)
    }

    // --------------------------------------------------------------
    // Keys
    // --------------------------------------------------------------

    fn is_awaiting_key(&self) -> bool {
        matches!(self.stack.last(), Some(Frame::Mapping(frame)) if frame.key.is_none())
    }

    /// A mapping or sequence where a key belongs.
    fn reject_complex_key(&self, at: usize) -> Result<(), Diagnostic> {
        if !self.is_awaiting_key() {
            return Ok(());
        }
        let message =
            "a mapping key must be a string, not a mapping, sequence, or alias".to_owned();
        Err(self.error(KEY_NOT_STRING_CODE, message, Span::new(at, at + 1)))
    }

    fn take_key(&mut self, text: &str, style: TScalarStyle, at: usize) -> Result<(), Diagnostic> {
        let span = self.scalar_span(text, style, at);
        let key = if style == TScalarStyle::Plain && text == MERGE_KEY {
            PendingKey::Merge
        } else {
            // A key such as `200:` is kept as written, as JSON tools read it.
            let is_scalar_key = style == TScalarStyle::Plain
                && matches!(resolve_plain(text), Some(Plain::Kind(kind, _)) if !matches!(kind, ValueKind::String(_)));
            let rule = if is_scalar_key {
                Y18_SCALAR_KEY
            } else {
                Y1_MAPPING
            };
            let Some(Frame::Mapping(frame)) = self.stack.last() else {
                unreachable!("keys are taken inside mappings");
            };
            if frame.members.contains_key(text) {
                let message = format!("duplicate key `{text}`");
                let problem = self
                    .error(DUPLICATE_KEY_CODE, message, span)
                    .with_note("rule Y13: the first value is kept");
                self.problems.borrow_mut().push(problem);
                PendingKey::Discard
            } else {
                PendingKey::Named(text.to_owned(), self.provenance(span, rule))
            }
        };
        let Some(Frame::Mapping(frame)) = self.stack.last_mut() else {
            unreachable!("keys are taken inside mappings");
        };
        frame.key = Some(key);
        Ok(())
    }

    // --------------------------------------------------------------
    // Scalars
    // --------------------------------------------------------------

    fn scalar(
        &self,
        text: String,
        style: TScalarStyle,
        tag: Option<&Tag>,
        at: usize,
    ) -> Result<Value, Diagnostic> {
        let span = self.scalar_span(&text, style, at);
        let tag_name = self.check_tag(tag, span)?;
        // A tagged scalar's content is text for the tag's reader to interpret.
        if let Some(name) = local_tag(tag) {
            let rule = if style == TScalarStyle::Plain {
                Y5_PLAIN
            } else {
                Y3_QUOTED
            };
            let text = Value::new(ValueKind::String(text), self.provenance(span, rule));
            return Ok(self.annotate(Some(name), text));
        }
        if tag_name == Some(TIMESTAMP_TAG) {
            let Some(typed) = read_timestamp(&text) else {
                let message = format!("`{text}` is not a YAML timestamp Darl can read");
                self.problems
                    .borrow_mut()
                    .push(self.error(TAG_CODE, message, span));
                return Ok(Value::rejected(self.provenance(span, Y19_TIMESTAMP)));
            };
            return Ok(Value::new(
                ValueKind::Typed(typed),
                self.provenance(span, Y19_TIMESTAMP),
            ));
        }
        if tag_name == Some(BINARY_TAG) {
            let encoded: String = text.split_whitespace().collect();
            let inner = Value::new(ValueKind::String(encoded), self.provenance(span, Y3_QUOTED));
            let annotated = Annotated {
                name: BINARY_ANNOTATION.to_owned(),
                value: Box::new(inner),
            };
            return Ok(Value::new(
                ValueKind::Annotated(annotated),
                self.provenance(span, Y20_BINARY),
            ));
        }
        if style != TScalarStyle::Plain || tag_name == Some(STRING_TAG) {
            return Ok(Value::new(
                ValueKind::String(text),
                self.provenance(span, Y3_QUOTED),
            ));
        }
        match resolve_plain(&text) {
            Some(Plain::Kind(kind, rule)) => Ok(Value::new(kind, self.provenance(span, rule))),
            Some(Plain::NotANumber) => {
                let message = format!("`{text}` has no Darl form");
                self.problems
                    .borrow_mut()
                    .push(self.error(NOT_A_NUMBER_CODE, message, span));
                Ok(Value::rejected(self.provenance(span, Y12_NOT_A_NUMBER)))
            }
            None => Ok(Value::new(
                ValueKind::String(text),
                self.provenance(span, Y5_PLAIN),
            )),
        }
    }

    /// The core-schema tag's name, such as `str`. Any other tag is reported
    /// (rule Y11), and the value is read as if it had none.
    fn check_tag<'t>(
        &self,
        tag: Option<&'t Tag>,
        span: Span,
    ) -> Result<Option<&'t str>, Diagnostic> {
        let Some(tag) = tag else {
            return Ok(None);
        };
        if local_tag(Some(tag)).is_some() {
            return Ok(None);
        }
        let is_core = tag.handle == CORE_TAG_HANDLE || tag.handle == SECONDARY_TAG_HANDLE;
        let suffix = tag.suffix.as_str();
        if is_core
            && (PLAIN_TAGS.contains(&suffix) || [TIMESTAMP_TAG, BINARY_TAG].contains(&suffix))
        {
            return Ok(Some(suffix));
        }
        let message = format!("the tag `{}{}` has no Darl form", tag.handle, tag.suffix);
        let problem = self
            .error(TAG_CODE, message, span)
            .with_note("rule Y11: the value is read without the tag");
        self.problems.borrow_mut().push(problem);
        Ok(None)
    }

    fn check_collection_tag(&self, tag: Option<&Tag>, at: usize) -> Result<(), Diagnostic> {
        self.check_tag(tag, Span::new(at, at + 1)).map(|_| ())
    }

    /// The scalar's text in the source: its value, plus quotes when quoted.
    fn scalar_span(&self, text: &str, style: TScalarStyle, at: usize) -> Span {
        let quotes = match style {
            TScalarStyle::DoubleQuoted | TScalarStyle::SingleQuoted => 2,
            TScalarStyle::Folded | TScalarStyle::Literal | TScalarStyle::Plain => 0,
        };
        let end = (at + text.len() + quotes).min(self.text.len());
        Span::new(at, end.max(at))
    }

    // --------------------------------------------------------------
    // Helpers
    // --------------------------------------------------------------

    /// The byte offset of a parser position.
    fn byte(&self, marker: &Marker) -> usize {
        let last = self.byte_offsets.len() - 1;
        self.byte_offsets[marker.index().min(last)]
    }

    fn point(&self, marker: &Marker) -> Span {
        let at = self.byte(marker);
        Span::new(at, at)
    }

    fn remember(&mut self, anchor: usize, value: &Value) {
        if anchor != 0 {
            self.anchors.insert(anchor, value.clone());
        }
    }

    fn provenance(&self, span: Span, rule: RuleId) -> Provenance {
        Provenance::new(self.source, span, rule)
    }

    fn error(&self, code: Code, message: String, span: Span) -> Diagnostic {
        Diagnostic::error(code, message).with_label(Label::new(self.source, span))
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// A plain scalar under the YAML 1.2 core schema: `None` for ordinary text.
fn resolve_plain(text: &str) -> Option<Plain> {
    if text.is_empty() || NULL_WORDS.contains(&text) {
        return Some(Plain::Kind(ValueKind::Null, Y4_CORE));
    }
    if TRUE_WORDS.contains(&text) {
        return Some(Plain::Kind(ValueKind::Bool(true), Y4_CORE));
    }
    if FALSE_WORDS.contains(&text) {
        return Some(Plain::Kind(ValueKind::Bool(false), Y4_CORE));
    }
    for (words, infinity) in [
        (&POSITIVE_INFINITY_WORDS[..], Infinity::Positive),
        (&NEGATIVE_INFINITY_WORDS[..], Infinity::Negative),
    ] {
        if words.contains(&text) {
            let kind = ValueKind::Typed(TypedValue::Infinity(infinity));
            return Some(Plain::Kind(kind, Y16_INFINITY));
        }
    }
    if NOT_A_NUMBER_WORDS.contains(&text) {
        return Some(Plain::NotANumber);
    }
    if let Some(int) = core_integer(text) {
        return Some(Plain::Kind(ValueKind::Int(int), Y4_CORE));
    }
    if is_old_number(text) {
        return Some(Plain::Kind(
            ValueKind::String(text.to_owned()),
            Y7_OLD_NUMBER,
        ));
    }
    if let Some(decimal) = core_decimal(text) {
        return Some(Plain::Kind(ValueKind::Decimal(decimal), Y4_CORE));
    }
    if OLD_BOOL_WORDS.contains(&text) {
        return Some(Plain::Kind(ValueKind::String(text.to_owned()), Y6_OLD_BOOL));
    }
    None
}

/// `[-+]?[0-9]+`, `0o[0-7]+`, or `0x[0-9a-fA-F]+`; a decimal with a leading
/// zero is a YAML 1.1 octal instead.
fn core_integer(text: &str) -> Option<BigInt> {
    if let Some(octal) = text.strip_prefix("0o") {
        return BigInt::parse_bytes(octal.as_bytes(), 8);
    }
    if let Some(hex) = text.strip_prefix("0x") {
        return BigInt::parse_bytes(hex.as_bytes(), 16);
    }
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let is_decimal = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    let has_leading_zero = digits.len() > 1 && digits.starts_with('0');
    if !is_decimal || has_leading_zero {
        return None;
    }
    text.strip_prefix('+').unwrap_or(text).parse().ok()
}

/// `0755`, `0b101`, and sexagesimal `1:30`, which YAML 1.1 read as numbers.
fn is_old_number(text: &str) -> bool {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    let is_octal =
        digits.len() > 1 && digits.starts_with('0') && digits.bytes().all(|b| b.is_ascii_digit());
    let is_binary = digits
        .strip_prefix("0b")
        .is_some_and(|bits| !bits.is_empty() && bits.bytes().all(|b| b == b'0' || b == b'1'));
    let is_sexagesimal = digits.contains(':')
        && digits
            .split(':')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    is_octal || is_binary || is_sexagesimal
}

/// `[-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?`, read exactly.
fn core_decimal(text: &str) -> Option<Decimal> {
    let unsigned = text.strip_prefix('+').unwrap_or(text);
    let (sign, body) = match unsigned.strip_prefix('-') {
        Some(body) => ("-", body),
        None => ("", unsigned),
    };
    let (mantissa, exponent) = match body.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, format!("e{exponent}")),
        None => (body, String::new()),
    };
    let mantissa = match mantissa.split_once('.') {
        Some(("", fraction)) => format!("0.{fraction}"),
        Some((integer, "")) => format!("{integer}.0"),
        Some(_) | None => mantissa.to_owned(),
    };
    format!("{sign}{mantissa}{exponent}").parse().ok()
}

/// A YAML timestamp as a Date or DateTime: the forms YAML allows, such as
/// a space or `t` before the time, `z`, a space before the offset, and an
/// offset of hours only, are written in Darl's single spelling first.
fn read_timestamp(text: &str) -> Option<TypedValue> {
    let text = text.trim();
    if let Some(date) = TypedValue::parse(TypedKind::Date, text) {
        return Some(date);
    }
    let (date, rest) = text.split_at_checked(DATE_LEN)?;
    let rest = rest.strip_prefix(['T', 't', ' ']).map(str::trim_start)?;
    let offset_at = rest.find(['Z', 'z', '+', '-']).unwrap_or(rest.len());
    let (time, offset) = rest.split_at(offset_at);
    let offset = match offset {
        "" => String::new(),
        "Z" | "z" => "Z".to_owned(),
        _ => {
            let (sign, digits) = offset.split_at(1);
            let (hours, minutes) = digits.split_once(':').unwrap_or((digits, "00"));
            format!("{sign}{hours:0>2}:{minutes:0>2}")
        }
    };
    let canonical = format!("{date}T{}{offset}", time.trim_end());
    TypedValue::parse(TypedKind::DateTime, &canonical)
}

/// The annotation a local tag names: `!Ref` names `Ref`. Other tags, and
/// local tags whose name is not an identifier, name none.
fn local_tag(tag: Option<&Tag>) -> Option<String> {
    let tag = tag?;
    (tag.handle == LOCAL_TAG_HANDLE && is_identifier(&tag.suffix)).then(|| tag.suffix.clone())
}

/// The objects `<<` merges in: one mapping, or each mapping of a list.
fn merged_objects(value: &Value) -> Option<Vec<Object>> {
    match &value.kind {
        ValueKind::Object(object) => Some(vec![object.clone()]),
        ValueKind::List(items) => items
            .iter()
            .map(|item| match &item.kind {
                ValueKind::Object(object) => Some(object.clone()),
                ValueKind::Annotated(_)
                | ValueKind::Bool(_)
                | ValueKind::Decimal(_)
                | ValueKind::Hole(_)
                | ValueKind::Int(_)
                | ValueKind::List(_)
                | ValueKind::Null
                | ValueKind::Quantity(_)
                | ValueKind::String(_)
                | ValueKind::Symbol(_)
                | ValueKind::Template(_)
                | ValueKind::Typed(_) => None,
            })
            .collect(),
        ValueKind::Annotated(_)
        | ValueKind::Bool(_)
        | ValueKind::Decimal(_)
        | ValueKind::Hole(_)
        | ValueKind::Int(_)
        | ValueKind::Null
        | ValueKind::Quantity(_)
        | ValueKind::String(_)
        | ValueKind::Symbol(_)
        | ValueKind::Template(_)
        | ValueKind::Typed(_) => None,
    }
}

fn count_nodes(value: &Value) -> usize {
    1 + match &value.kind {
        ValueKind::Annotated(annotated) => count_nodes(&annotated.value),
        ValueKind::List(items) => items.iter().map(count_nodes).sum(),
        ValueKind::Object(object) => object
            .iter()
            .map(|(_, member)| count_nodes(&member.value))
            .sum(),
        ValueKind::Bool(_)
        | ValueKind::Decimal(_)
        | ValueKind::Hole(_)
        | ValueKind::Int(_)
        | ValueKind::Null
        | ValueKind::Quantity(_)
        | ValueKind::String(_)
        | ValueKind::Symbol(_)
        | ValueKind::Template(_)
        | ValueKind::Typed(_) => 0,
    }
}

fn read_template_mode(value: &Value) -> Result<Value, Diagnostic> {
    read_templates(value, Y14_TEMPLATE).map_err(|error| {
        Diagnostic::error(TEMPLATE_CODE, format!("invalid template string: {error}"))
            .with_label(Label::at(error.provenance))
    })
}

/// An empty stream reads as an empty document.
fn empty_document(source: SourceId) -> Value {
    Value::new(
        ValueKind::Object(Object::default()),
        Provenance::new(source, Span::new(0, 0), Y1_MAPPING),
    )
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use darl_core::value::{Source, SourceMap};

    use super::*;

    #[test]
    fn test_parse_yaml_gives_spans_in_bytes_after_wide_characters() {
        let text = "name: \"café ☃\"\nport: abc\n";
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("u.yaml", Format::Yaml, text));
        let value = parse_yaml(id, text).unwrap();
        let ValueKind::Object(object) = &value.kind else {
            panic!("a mapping");
        };
        let port = &object.get("port").unwrap().value;
        let span = port.provenance.span;
        assert_eq!(&text[span.start..span.end], "abc");
    }
}
