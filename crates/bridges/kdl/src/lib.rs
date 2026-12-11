//! KDL front-end (KDL 2.0): translates KDL text into the IR under rules K1
//! to K21. A node's shape decides its form: one argument is an entry, a
//! block holds properties and children, string arguments label a block,
//! and any other shape keeps its arguments under `@args`. Decimals are read
//! from their written text, so no digit is lost to `f64`.
//!
//! The mapping rules are specified in `docs/spec.md`.
//!
//! # Architecture
//!
//! - this module: translation by written shape
//! - `guide`: shapes a schema settles, rules K1, K2, K5, and K7
//! - `write`: the IR back out as KDL

// Schema guidance
mod guide;

// Output
mod write;

// Re-exports for consumers
pub use guide::apply_schema;
pub use write::write_kdl;

use std::cell::RefCell;

use darl_core::diagnostic::{Code, Diagnostic, Label, Read};
use darl_core::value::{
    Annotated, BigInt, Decimal, Format, Infinity, Member, Object, Origin, Provenance, RuleId,
    SourceId, Span, TypedKind, TypedValue, Value, ValueKind, is_identifier, read_templates,
};
use indexmap::IndexMap;
use indexmap::map::Entry;
use kdl::{KdlDocument, KdlEntry, KdlNode, KdlValue};
use miette::SourceSpan;

// ========================================================================
// Constants
// ========================================================================

/// Rule K1: a node with one argument only, to an entry `name = value`.
pub const K1_ONE_ARGUMENT: RuleId = RuleId::new(Format::Kdl, 1);
/// Rule K2: a node with two or more arguments only, to `name = [values]`.
pub const K2_ARGUMENTS: RuleId = RuleId::new(Format::Kdl, 2);
/// Rule K3: a node with properties or children and no arguments, to a block.
pub const K3_BLOCK: RuleId = RuleId::new(Format::Kdl, 3);
/// Rule K4: string arguments plus properties or children, to a labelled block.
pub const K4_LABELLED_BLOCK: RuleId = RuleId::new(Format::Kdl, 4);
/// Rule K5: a node with nothing but its name, to an empty Object.
pub const K5_EMPTY: RuleId = RuleId::new(Format::Kdl, 5);
/// Rule K6: any other shape, to `name { "@args" = [...], ... }`.
pub const K6_GENERAL: RuleId = RuleId::new(Format::Kdl, 6);
/// Rule K7: siblings repeating a name, unlabelled; an error without a schema.
pub const K7_REPEATED: RuleId = RuleId::new(Format::Kdl, 7);
/// Rule K8: a property repeated on one node; the rightmost value wins.
pub const K8_REPEATED_PROPERTY: RuleId = RuleId::new(Format::Kdl, 8);
/// Rule K9: a property and a child with the same name: rejected.
pub const K9_PROPERTY_AND_CHILD: RuleId = RuleId::new(Format::Kdl, 9);
/// Rule K10: a string in any form, to String.
pub const K10_STRING: RuleId = RuleId::new(Format::Kdl, 10);
/// Rule K11: an integer in any radix, to Int.
pub const K11_INTEGER: RuleId = RuleId::new(Format::Kdl, 11);
/// Rule K12: a decimal number, to Decimal as written.
pub const K12_DECIMAL: RuleId = RuleId::new(Format::Kdl, 12);
/// Rule K13: `#true`, `#false`, and `#null`, to Bool and Null.
pub const K13_KEYWORD: RuleId = RuleId::new(Format::Kdl, 13);
/// Rule K14: `#nan`: rejected.
pub const K14_NOT_A_NUMBER: RuleId = RuleId::new(Format::Kdl, 14);
/// Rule K15: an annotation naming a Darl type, to that typed value.
pub const K15_TYPED: RuleId = RuleId::new(Format::Kdl, 15);
/// Rule K16: a type annotation KDL reserves, such as `(u8)`, or one whose
/// name is not an identifier; the value is kept and the annotation lost.
pub const K16_OTHER_ANNOTATION: RuleId = RuleId::new(Format::Kdl, 16);
/// Rule K17: slashdash `/-`; what it marks is dropped.
pub const K17_SLASHDASH: RuleId = RuleId::new(Format::Kdl, 17);
/// Rule K18: a string containing `${`, in template mode, to Hole or Template.
pub const K18_TEMPLATE: RuleId = RuleId::new(Format::Kdl, 18);
/// Rule K19: a KDL 1.x document, read with the 1.x syntax.
pub const K19_VERSION_ONE: RuleId = RuleId::new(Format::Kdl, 19);
/// Rule K20: `#inf` and `#-inf` to Infinity.
pub const K20_INFINITY: RuleId = RuleId::new(Format::Kdl, 20);
/// Rule K21: any other annotation `(Name)`, on a value or a node, to the
/// annotation `@Name`.
pub const K21_ANNOTATION: RuleId = RuleId::new(Format::Kdl, 21);

/// Every rule this front-end implements, checked against the rule table.
pub const RULES: [RuleId; 21] = [
    K1_ONE_ARGUMENT,
    K2_ARGUMENTS,
    K3_BLOCK,
    K4_LABELLED_BLOCK,
    K5_EMPTY,
    K6_GENERAL,
    K7_REPEATED,
    K8_REPEATED_PROPERTY,
    K9_PROPERTY_AND_CHILD,
    K10_STRING,
    K11_INTEGER,
    K12_DECIMAL,
    K13_KEYWORD,
    K14_NOT_A_NUMBER,
    K15_TYPED,
    K16_OTHER_ANNOTATION,
    K17_SLASHDASH,
    K18_TEMPLATE,
    K19_VERSION_ONE,
    K20_INFINITY,
    K21_ANNOTATION,
];

/// Malformed KDL that no translation rule covers.
pub const SYNTAX_CODE: Code = Code::new(1600, "kdl-syntax");
/// Reported under rule K7.
pub const REPEATED_CODE: Code = Code::new(1607, "kdl-repeated");
/// Reported under rule K9.
pub const PROPERTY_AND_CHILD_CODE: Code = Code::new(1609, "kdl-property-and-child");
/// Reported under rule K14.
pub const NOT_A_NUMBER_CODE: Code = Code::new(1614, "kdl-not-a-number");
/// Reported under rule K15, for a value its annotation cannot read.
pub const TYPED_CODE: Code = Code::new(1615, "kdl-typed-value");
/// Reported under rule K18, for a malformed hole.
pub const TEMPLATE_CODE: Code = Code::new(1618, "kdl-template");

/// Every code this crate reports, in order.
pub const CODES: &[Code] = &[
    SYNTAX_CODE,
    REPEATED_CODE,
    PROPERTY_AND_CHILD_CODE,
    NOT_A_NUMBER_CODE,
    TYPED_CODE,
    TEMPLATE_CODE,
];

/// The key holding a general-form node's arguments.
const ARGUMENTS_KEY: &str = "@args";

/// The type annotations KDL 2.0 reserves, which describe a value's type
/// rather than mark it for its reader, rule K16.
const RESERVED_ANNOTATIONS: [&str; 39] = [
    "i8",
    "i16",
    "i32",
    "i64",
    "i128",
    "u8",
    "u16",
    "u32",
    "u64",
    "u128",
    "isize",
    "usize",
    "f32",
    "f64",
    "decimal64",
    "decimal128",
    "date-time",
    "time",
    "date",
    "duration",
    "decimal",
    "currency",
    "country-2",
    "country-3",
    "country-subdivision",
    "email",
    "idn-email",
    "hostname",
    "idn-hostname",
    "ipv4",
    "ipv6",
    "url",
    "url-reference",
    "irl",
    "irl-reference",
    "url-template",
    "uuid",
    "regex",
    "base64",
];

/// Annotations naming Darl types, rule K15.
const TYPED_ANNOTATIONS: [(&str, TypedKind); 5] = [
    ("date", TypedKind::Date),
    ("time", TypedKind::Time),
    ("date-time", TypedKind::DateTime),
    ("ipv4", TypedKind::Ipv4),
    ("ipv6", TypedKind::Ipv6),
];

// ========================================================================
// Data Structures
// ========================================================================

/// How `parse_kdl_with` reads a document.
#[derive(Debug, Clone, Copy, Default)]
pub struct KdlOptions {
    /// Repeated unlabelled siblings become a list under rule K7, for a
    /// schema to settle with `apply_schema`; otherwise they are an error.
    pub repeats_as_lists: bool,
    /// `${NAME}` and `${root.path}` in strings are holes (rule K18).
    pub template: bool,
}

struct Translator {
    /// Problems read past, each leaving the first node of a name, the child
    /// of a clashing property, or a placeholder.
    problems: RefCell<Vec<Diagnostic>>,
    repeats_as_lists: bool,
    source: SourceId,
}

/// A member being built: a value, or a group that labelled blocks share,
/// such as `route` in `route "/a" { ... }` and `route "/b" { ... }`.
enum Slot {
    Group(Group),
    Value(Member),
}

struct Group {
    key: Provenance,
    members: IndexMap<String, Slot>,
}

// ========================================================================
// Entry Points
// ========================================================================

/// Translates a KDL 2.0 document; the first problem found is returned as a
/// diagnostic. Repeated unlabelled siblings are an error (rule K7).
pub fn parse_kdl(source: SourceId, text: &str) -> Result<Value, Diagnostic> {
    parse_kdl_with(source, text, KdlOptions::default())
}

/// Like `parse_kdl`, in template mode: `${NAME}` and `${root.path}` in strings
/// are holes and `$$` is a literal `$` (rule K18).
pub fn parse_kdl_template(source: SourceId, text: &str) -> Result<Value, Diagnostic> {
    read_kdl_template(source, text)?.into_strict()
}

/// Like `parse_kdl`, reading past what `read_kdl_with` does.
pub fn read_kdl(source: SourceId, text: &str) -> Result<Read<Value>, Diagnostic> {
    read_kdl_with(source, text, KdlOptions::default())
}

/// Like `read_kdl`, in template mode (rule K18).
pub fn read_kdl_template(source: SourceId, text: &str) -> Result<Read<Value>, Diagnostic> {
    let options = KdlOptions {
        template: true,
        ..KdlOptions::default()
    };
    read_kdl_with(source, text, options)
}

/// Translates a KDL 2.0 document as `options` say.
pub fn parse_kdl_with(
    source: SourceId,
    text: &str,
    options: KdlOptions,
) -> Result<Value, Diagnostic> {
    read_kdl_with(source, text, options)?.into_strict()
}

/// Like `parse_kdl_with`, reading past what rules K7, K9, K14, and K15
/// reject: a repeated node keeps its first, a property clashing with a
/// child gives way to the child, and a `#nan` or a value its annotation
/// cannot read leaves a placeholder. Only malformed KDL stops it.
pub fn read_kdl_with(
    source: SourceId,
    text: &str,
    options: KdlOptions,
) -> Result<Read<Value>, Diagnostic> {
    // A document that is not KDL 2.0 but reads as 1.x is a 1.x document
    // (rule K19); otherwise the 2.0 error is the one to report.
    let (document, root_rule) = match KdlDocument::parse_v2(text) {
        Ok(document) => (document, K3_BLOCK),
        Err(error) => match KdlDocument::parse_v1(text) {
            Ok(document) => (document, K19_VERSION_ONE),
            Err(_) => {
                let diagnostic = error.diagnostics.first();
                let span = diagnostic.map_or(Span::new(0, 0), |d| span_of(d.span));
                let message = diagnostic
                    .and_then(|d| d.message.clone())
                    .unwrap_or_else(|| "invalid KDL".to_owned());
                return Err(
                    Diagnostic::error(SYNTAX_CODE, message).with_label(Label::new(source, span))
                );
            }
        },
    };
    let translator = Translator {
        problems: RefCell::new(Vec::new()),
        repeats_as_lists: options.repeats_as_lists,
        source,
    };
    let members = translator.translate_nodes(document.nodes())?;
    let root = translator.provenance(Span::new(0, text.len()), root_rule);
    let mut value = Value::new(ValueKind::Object(into_object(members)), root);
    if options.template {
        value = read_templates(&value, K18_TEMPLATE).map_err(|error| {
            Diagnostic::error(TEMPLATE_CODE, format!("invalid template string: {error}"))
                .with_label(Label::at(error.provenance))
        })?;
    }
    Ok(Read {
        problems: translator.problems.into_inner(),
        value,
    })
}

// ========================================================================
// Translator
// ========================================================================

impl Translator {
    // --------------------------------------------------------------
    // Nodes
    // --------------------------------------------------------------

    fn translate_nodes(&self, nodes: &[KdlNode]) -> Result<IndexMap<String, Slot>, Diagnostic> {
        let mut members = IndexMap::new();
        for node in nodes {
            let name = node.name().value();
            let key = self.provenance(span_of(node.name().span()), K3_BLOCK);
            let arguments: Vec<&KdlEntry> = node
                .entries()
                .iter()
                .filter(|e| e.name().is_none())
                .collect();
            let labels: Option<Vec<(String, Provenance)>> = arguments
                .iter()
                .map(|entry| {
                    let text = entry.value().as_string()?;
                    let span = span_of(entry.span());
                    Some((text.to_owned(), self.provenance(span, K4_LABELLED_BLOCK)))
                })
                .collect();
            let has_body = node.entries().len() > arguments.len() || node.children().is_some();
            match labels {
                Some(labels) if !labels.is_empty() && has_body => {
                    let block = self.translate_block(node, &[], K4_LABELLED_BLOCK)?;
                    let mut path = vec![(name.to_owned(), key)];
                    path.extend(labels);
                    if let Err(key) = insert_labelled(&mut members, &path, block) {
                        self.report(self.repeated(name, key));
                    }
                }
                Some(_) | None => {
                    let value = self.translate_node(node, &arguments, has_body)?;
                    match members.entry(name.to_owned()) {
                        Entry::Occupied(mut slot) => match slot.get_mut() {
                            Slot::Value(existing) if self.repeats_as_lists => {
                                existing.value = append_repeat(&existing.value, value);
                            }
                            _ => self.report(self.repeated(name, key)),
                        },
                        Entry::Vacant(slot) => {
                            slot.insert(Slot::Value(Member::new(key, value)));
                        }
                    }
                }
            }
        }
        Ok(members)
    }

    /// Any node but a labelled block: an entry, a list, a block, or the
    /// general form, by its shape.
    fn translate_node(
        &self,
        node: &KdlNode,
        arguments: &[&KdlEntry],
        has_body: bool,
    ) -> Result<Value, Diagnostic> {
        let span = span_of(node.span());
        let value = match (arguments, has_body) {
            ([], false) => Value::new(
                ValueKind::Object(Object::default()),
                self.provenance(span, K5_EMPTY),
            ),
            ([argument], false) => {
                let value = self.translate_value(argument)?;
                let is_annotated = [K15_TYPED, K16_OTHER_ANNOTATION, K21_ANNOTATION]
                    .contains(&value.provenance.rule);
                let rule = if is_annotated {
                    value.provenance.rule
                } else {
                    K1_ONE_ARGUMENT
                };
                Value::new(value.kind, self.provenance(span_of(argument.span()), rule))
            }
            (_, false) => {
                let items = arguments
                    .iter()
                    .map(|argument| self.translate_value(argument))
                    .collect::<Result<_, _>>()?;
                Value::new(ValueKind::List(items), self.provenance(span, K2_ARGUMENTS))
            }
            ([], true) => self.translate_block(node, &[], K3_BLOCK)?,
            (_, true) => self.translate_block(node, arguments, K6_GENERAL)?,
        };
        let Some(annotation) = node.ty() else {
            return Ok(value);
        };
        if !is_reader_annotation(annotation.value()) {
            return Ok(Value::new(
                value.kind,
                Provenance {
                    rule: K16_OTHER_ANNOTATION,
                    ..value.provenance
                },
            ));
        }
        let provenance = Provenance {
            rule: K21_ANNOTATION,
            ..value.provenance
        };
        let annotated = Annotated {
            name: annotation.value().to_owned(),
            value: Box::new(value),
        };
        Ok(Value::new(ValueKind::Annotated(annotated), provenance))
    }

    /// Properties then children, with `arguments` under `@args` for the
    /// general form.
    fn translate_block(
        &self,
        node: &KdlNode,
        arguments: &[&KdlEntry],
        rule: RuleId,
    ) -> Result<Value, Diagnostic> {
        let span = span_of(node.span());
        let mut members: IndexMap<String, Slot> = match node.children() {
            Some(children) => self.translate_nodes(children.nodes())?,
            None => IndexMap::new(),
        };
        let mut properties: IndexMap<String, Member> = IndexMap::new();
        if !arguments.is_empty() {
            let items = arguments
                .iter()
                .map(|argument| self.translate_value(argument))
                .collect::<Result<_, _>>()?;
            let key = self.provenance(span, K6_GENERAL);
            properties.insert(
                ARGUMENTS_KEY.to_owned(),
                Member::new(key, Value::new(ValueKind::List(items), key)),
            );
        }
        for entry in node.entries() {
            let Some(name) = entry.name() else {
                continue;
            };
            let key = self.provenance(span_of(name.span()), K3_BLOCK);
            let mut value = self.translate_value(entry)?;
            if properties.contains_key(name.value()) {
                value = Value::new(
                    value.kind,
                    Provenance {
                        rule: K8_REPEATED_PROPERTY,
                        ..value.provenance
                    },
                );
            }
            properties.insert(name.value().to_owned(), Member::new(key, value));
        }
        for (name, member) in properties.into_iter().rev() {
            if members.contains_key(&name) {
                let message = format!(
                    "`{name}` is both a property and a child of `{}`",
                    node.name().value()
                );
                self.report(
                    Diagnostic::error(PROPERTY_AND_CHILD_CODE, message)
                        .with_label(Label::at(member.key_provenance))
                        .with_note("rule K9: the child is kept"),
                );
                continue;
            }
            members.shift_insert(0, name, Slot::Value(member));
        }
        Ok(Value::new(
            ValueKind::Object(into_object(members)),
            self.provenance(span, rule),
        ))
    }

    // --------------------------------------------------------------
    // Values
    // --------------------------------------------------------------

    fn translate_value(&self, entry: &KdlEntry) -> Result<Value, Diagnostic> {
        let span = span_of(entry.span());
        // A value the rules reject leaves a placeholder under that rule.
        let fail = |code, message: String, rule| {
            self.report(Diagnostic::error(code, message).with_label(Label::new(self.source, span)));
            Ok(Value::rejected(self.provenance(span, rule)))
        };
        let (kind, rule) = match entry.value() {
            KdlValue::String(text) => (ValueKind::String(text.clone()), K10_STRING),
            KdlValue::Integer(int) => (ValueKind::Int(BigInt::from(*int)), K11_INTEGER),
            KdlValue::Float(float) if float.is_nan() => {
                return fail(
                    NOT_A_NUMBER_CODE,
                    "`#nan` has no Darl form: NaN is neither ordered nor equal to itself"
                        .to_owned(),
                    K14_NOT_A_NUMBER,
                );
            }
            KdlValue::Float(float) if float.is_infinite() => {
                let infinity = if float.is_sign_negative() {
                    Infinity::Negative
                } else {
                    Infinity::Positive
                };
                (
                    ValueKind::Typed(TypedValue::Infinity(infinity)),
                    K20_INFINITY,
                )
            }
            KdlValue::Float(_) => {
                let written = entry
                    .format()
                    .map(|format| format.value_repr.as_str())
                    .unwrap_or_default();
                let cleaned: String = written.chars().filter(|c| *c != '_').collect();
                let digits = cleaned.strip_prefix('+').unwrap_or(&cleaned);
                match digits.parse::<Decimal>() {
                    Ok(decimal) => (ValueKind::Decimal(decimal), K12_DECIMAL),
                    Err(_) => {
                        let message = format!("cannot read `{written}` as a decimal");
                        return Err(Diagnostic::error(SYNTAX_CODE, message)
                            .with_label(Label::new(self.source, span)));
                    }
                }
            }
            KdlValue::Bool(b) => (ValueKind::Bool(*b), K13_KEYWORD),
            KdlValue::Null => (ValueKind::Null, K13_KEYWORD),
        };
        let Some(annotation) = entry.ty() else {
            return Ok(Value::new(kind, self.provenance(span, rule)));
        };
        let typed = TYPED_ANNOTATIONS
            .iter()
            .find(|(name, _)| *name == annotation.value());
        let Some((name, typed_kind)) = typed else {
            let name = annotation.value();
            if !is_reader_annotation(name) {
                return Ok(Value::new(
                    kind,
                    self.provenance(span, K16_OTHER_ANNOTATION),
                ));
            }
            let annotated = Annotated {
                name: name.to_owned(),
                value: Box::new(Value::new(kind, self.provenance(span, rule))),
            };
            return Ok(Value::new(
                ValueKind::Annotated(annotated),
                self.provenance(span, K21_ANNOTATION),
            ));
        };
        let read = match &kind {
            ValueKind::String(text) => TypedValue::parse(*typed_kind, text),
            _ => None,
        };
        match read {
            Some(typed) => Ok(Value::new(
                ValueKind::Typed(typed),
                self.provenance(span, K15_TYPED),
            )),
            None => fail(
                TYPED_CODE,
                format!("`({name})` needs a string in its grammar"),
                K15_TYPED,
            ),
        }
    }

    // --------------------------------------------------------------
    // Helpers
    // --------------------------------------------------------------

    fn provenance(&self, span: Span, rule: RuleId) -> Provenance {
        Provenance::new(self.source, span, rule)
    }

    fn report(&self, problem: Diagnostic) {
        self.problems.borrow_mut().push(problem);
    }

    fn repeated(&self, name: &str, key: Provenance) -> Diagnostic {
        let message = format!("`{name}` repeats; a list of nodes needs a schema that says so");
        Diagnostic::error(REPEATED_CODE, message)
            .with_label(Label::at(key))
            .with_note("label each node, as in `name \"first\" { ... }`, or check with a schema whose field is a list")
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// Puts `block` at `path` under groups, merging with groups already there;
/// the first path key that is already taken by a value is returned.
fn insert_labelled(
    members: &mut IndexMap<String, Slot>,
    path: &[(String, Provenance)],
    block: Value,
) -> Result<(), Provenance> {
    let ((key, key_provenance), rest) = path.split_first().expect("a path has a name");
    if rest.is_empty() {
        return match members.entry(key.clone()) {
            Entry::Occupied(_) => Err(*key_provenance),
            Entry::Vacant(slot) => {
                slot.insert(Slot::Value(Member::new(*key_provenance, block)));
                Ok(())
            }
        };
    }
    let slot = members.entry(key.clone()).or_insert_with(|| {
        Slot::Group(Group {
            key: key_provenance.with_origin(Origin::LabelGroup),
            members: IndexMap::new(),
        })
    });
    match slot {
        Slot::Group(group) => insert_labelled(&mut group.members, rest, block),
        Slot::Value(_) => Err(*key_provenance),
    }
}

/// `repeat` added to the K7 list of earlier repeats, starting one when
/// `earlier` is the first occurrence.
fn append_repeat(earlier: &Value, repeat: Value) -> Value {
    let mut items = if let ValueKind::List(items) = &earlier.kind
        && earlier.provenance.rule == K7_REPEATED
    {
        items.clone()
    } else {
        vec![earlier.clone()]
    };
    items.push(repeat);
    let provenance = Provenance {
        rule: K7_REPEATED,
        ..earlier.provenance
    };
    Value::new(ValueKind::List(items), provenance)
}

fn into_object(members: IndexMap<String, Slot>) -> Object {
    members
        .into_iter()
        .map(|(key, slot)| {
            let member = match slot {
                Slot::Value(member) => member,
                Slot::Group(group) => {
                    let value =
                        Value::new(ValueKind::Object(into_object(group.members)), group.key);
                    Member::new(group.key, value)
                }
            };
            (key, member)
        })
        .collect()
}

/// Whether an annotation marks a value for its reader (rule K21): any name
/// that is an identifier and not a type annotation KDL reserves or one
/// naming a Darl type.
fn is_reader_annotation(name: &str) -> bool {
    is_identifier(name)
        && !RESERVED_ANNOTATIONS.contains(&name)
        && !TYPED_ANNOTATIONS.iter().any(|(typed, _)| *typed == name)
}

fn span_of(span: SourceSpan) -> Span {
    Span::new(span.offset(), span.offset() + span.len())
}
