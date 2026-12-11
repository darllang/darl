//! The Darl printer: turns any IR into Darl text. Objects under keys
//! print as blocks, objects that dotted paths created print under dotted heads
//! again, and kinds without a literal form print as their canonical string,
//! so the text parses back to the value's surface form. Predicate
//! expressions print as schema text, in `expr`.

mod comments;
mod expr;
mod kdl;
mod schema;

pub use self::comments::{
    Comment, CommentLine, Comments, MemberComments, collect_comments, collect_schema_comments,
    scan_comments,
};
pub use self::expr::print_expr;
pub use self::schema::{print_field_line, print_schema, print_type_expr};

use std::collections::HashSet;
use std::convert::Infallible;

use crate::value::{
    BigInt, Decimal, MapValue, Member, Object, Origin, Provenance, Quantity, SourceId, Span,
    Template, TemplatePart, TypedValue, Value, ValueKind, is_bare_key, map_children,
};

use self::schema::print_type;
use super::document::{DARL_RULE, InlineTypes};
use super::parser::{ENTRY_SIGN, MINUS};
use super::version::LanguageVersion;

// ========================================================================
// Constants
// ========================================================================

const DEFAULT_WIDTH: usize = 80;
const INDENT: &str = "    ";
const MULTILINE_QUOTE: &str = "\"\"\"";
const COMMENT_MARK: &str = "#";
/// The sign before an annotation's name, as in `@Ref`.
pub(crate) const ANNOTATION_SIGN: char = '@';

// ========================================================================
// Data Structures
// ========================================================================

#[derive(Debug, Clone)]
pub struct PrintOptions {
    /// Comments to print with the items they belong to.
    pub comments: Comments,
    /// Written as a `#:schema` line at the top when set.
    pub schema: Option<String>,
    /// Written as a `#:darl` line first when set.
    pub version: Option<LanguageVersion>,
    /// The document's own types, printed as declarations and typed entries.
    pub inline: Option<InlineTypes>,
    /// Lists and inline objects longer than this spread over several lines.
    pub width: usize,
}

struct Printer<'a> {
    /// Keys whose comments are printed already; a YAML alias's copy shares
    /// its original's keys and prints them once.
    commented: HashSet<(SourceId, usize)>,
    options: &'a PrintOptions,
    out: String,
    /// The source of the types being printed, which their comments are
    /// found by: a schema's, or a document's own.
    types_source: Option<SourceId>,
}

// ========================================================================
// Entry Point
// ========================================================================

/// Prints `root` as a Darl document: an object as items, any other
/// value as itself.
pub fn print_document(root: &Value, options: &PrintOptions) -> String {
    let mut printer = Printer::new(options);
    if let Some(version) = options.version {
        printer.out.push_str(&format!("#:darl {version}\n"));
    }
    if let Some(schema) = &options.schema {
        printer.out.push_str(&format!("#:schema {schema}\n"));
    }
    if !printer.out.is_empty() {
        printer.out.push('\n');
    }
    let declarations = options.inline.as_ref().map(|inline| &inline.types);
    if let Some(declarations) = declarations.filter(|types| !types.is_empty()) {
        for (name, decl) in declarations {
            let ty = print_type(&printer, &decl.ty, 0);
            let line = format!("type {name} = {ty}\n");
            let line = with_comments(printer.comments_at(decl.name_span), "", &line);
            printer.out.push_str(&line);
        }
        printer.out.push('\n');
    }
    if let ValueKind::Object(object) = &root.kind {
        printer.print_members(object, 0);
    } else {
        let value = format!("{}\n", printer.render_value(root, 0, 0));
        let comments = options.comments.of_item(root.provenance);
        printer.out.push_str(&with_comments(comments, "", &value));
    }
    if !options.comments.end.is_empty() {
        printer.out.push('\n');
        printer.out.push_str(&end_lines(&options.comments.end));
    }
    printer.out
}

/// `# text` lines at the end of a document.
fn end_lines(lines: &[String]) -> String {
    lines
        .iter()
        .map(|line| format!("{}\n", comment_line(line)))
        .collect()
}

/// `body` with its comments: the lines above it, and those at the end of
/// its first and last lines.
fn with_comments(comments: Option<&MemberComments>, pad: &str, body: &str) -> String {
    let Some(comments) = comments else {
        return body.to_owned();
    };
    let (body, newline) = match body.strip_suffix('\n') {
        Some(body) => (body, "\n"),
        None => (body, ""),
    };
    let mut lines: Vec<String> = body.split('\n').map(str::to_owned).collect();
    let ends = [
        (0, comments.after.as_deref()),
        (lines.len() - 1, comments.after_last.as_deref()),
    ];
    for (index, comment) in ends {
        if let Some(comment) = comment {
            lines[index].push_str(&format!("  {}", comment_line(comment)));
        }
    }
    let above = comment_lines(&comments.above, pad);
    format!("{above}{}{newline}", lines.join("\n"))
}

/// Each comment line indented by `pad`, ending in a newline.
fn comment_lines(lines: &[CommentLine], pad: &str) -> String {
    lines
        .iter()
        .map(|line| match line {
            CommentLine::Blank => "\n".to_owned(),
            CommentLine::Text(text) => format!("{pad}{}\n", comment_line(text)),
        })
        .collect()
}

/// `# text`, always with the space, so no comment reads as a directive.
fn comment_line(text: &str) -> String {
    if text.is_empty() {
        COMMENT_MARK.to_owned()
    } else {
        format!("{COMMENT_MARK} {text}")
    }
}

// ========================================================================
// PrintOptions
// ========================================================================

impl Default for PrintOptions {
    fn default() -> Self {
        Self {
            comments: Comments::default(),
            inline: None,
            schema: None,
            version: None,
            width: DEFAULT_WIDTH,
        }
    }
}

// ========================================================================
// Printer
// ========================================================================

impl<'a> Printer<'a> {
    fn new(options: &'a PrintOptions) -> Self {
        Self {
            commented: HashSet::new(),
            options,
            out: String::new(),
            types_source: options.inline.as_ref().map(|inline| inline.source),
        }
    }

    /// The comments of the schema item whose name is at `name`.
    fn comments_at(&self, name: Span) -> Option<&MemberComments> {
        let source = self.types_source?;
        self.options
            .comments
            .of(Provenance::new(source, name, DARL_RULE))
    }

    /// The comment lines before the `}` of the record type at `record`.
    fn closing_at(&self, record: Span) -> &[CommentLine] {
        self.types_source.map_or(&[], |source| {
            self.options
                .comments
                .closing(Provenance::new(source, record, DARL_RULE))
        })
    }

    // --------------------------------------------------------------
    // Blocks and entries
    // --------------------------------------------------------------

    /// At the top level, blocks are set off from their neighbors by a blank line.
    fn print_members(&mut self, object: &Object, depth: usize) {
        let mut was_block = false;
        for (index, (key, member)) in object.iter().enumerate() {
            let is_typed = self
                .options
                .inline
                .as_ref()
                .is_some_and(|inline| inline.entry_at(member.key_provenance).is_some());
            let is_block =
                matches!(member.value.kind, ValueKind::Object(_)) && is_bare_key(key) && !is_typed;
            if depth == 0 && index > 0 && (is_block || was_block) {
                self.out.push('\n');
            }
            self.print_member(key, member, depth);
            was_block = is_block;
        }
    }

    /// Prints a member with its comments: the lines above it, and the one
    /// at the end of its first line.
    fn print_member(&mut self, key: &str, member: &Member, depth: usize) {
        if member.value.provenance.origin == Origin::LabelGroup {
            self.print_member_body(key, member, depth);
            return;
        }
        let comments = self.take_comments(member.key_provenance);
        self.print_commented(comments.as_ref(), depth, |printer| {
            printer.print_member_body(key, member, depth)
        });
    }

    /// The comments of the key at `key`, the first time they are asked for.
    fn take_comments(&mut self, key: Provenance) -> Option<MemberComments> {
        let comments = self.options.comments.of(key)?;
        self.commented
            .insert((key.source, key.span.start))
            .then(|| comments.clone())
    }

    fn print_commented(
        &mut self,
        comments: Option<&MemberComments>,
        depth: usize,
        print: impl FnOnce(&mut Self),
    ) {
        let start = self.out.len();
        print(self);
        let body = self.out.split_off(start);
        self.out
            .push_str(&with_comments(comments, &INDENT.repeat(depth), &body));
    }

    fn print_member_body(&mut self, key: &str, member: &Member, depth: usize) {
        let pad = INDENT.repeat(depth);
        let typed = self
            .options
            .inline
            .as_ref()
            .and_then(|inline| inline.entry_at(member.key_provenance));
        if let Some(entry) = typed {
            let ty = print_type(self, &entry.ty, depth);
            let prefix = format!("{pad}{}: {ty} {ENTRY_SIGN} ", render_key(key));
            let mut line = format!(
                "{prefix}{}",
                self.render_value(&member.value, depth, prefix.len())
            );
            if let Some(predicate) = &entry.predicate {
                line.push_str(&format!(" where {}", print_expr(predicate)));
            }
            self.out.push_str(&format!("{line}\n"));
            return;
        }
        let block_object = match &member.value.kind {
            ValueKind::Object(object) if is_bare_key(key) => Some(object),
            _ => None,
        };
        let Some(object) = block_object else {
            let prefix = format!("{pad}{} {ENTRY_SIGN} ", render_key(key));
            let value = self.render_value(&member.value, depth, prefix.len());
            self.out.push_str(&format!("{prefix}{value}\n"));
            return;
        };
        if member.value.provenance.origin == Origin::LabelGroup && is_label_tree(object) {
            self.print_labelled(key, &mut Vec::new(), object, depth);
        } else {
            let head = format!("{pad}{}", render_key(key));
            self.print_block(&head, object, member.value.provenance, depth);
        }
    }

    /// Prints each body under a group as `name."label"... { body }`.
    fn print_labelled<'o>(
        &mut self,
        name: &str,
        labels: &mut Vec<&'o str>,
        group: &'o Object,
        depth: usize,
    ) {
        for (label, member) in group.iter() {
            labels.push(label);
            let ValueKind::Object(object) = &member.value.kind else {
                unreachable!("label trees hold only objects");
            };
            if member.value.provenance.origin == Origin::LabelGroup {
                self.print_labelled(name, labels, object, depth);
            } else {
                let rendered: String = labels
                    .iter()
                    .map(|label| format!(".{}", render_key(label)))
                    .collect();
                let head = format!("{}{}{rendered}", INDENT.repeat(depth), render_key(name));
                let comments = self.take_comments(member.key_provenance);
                self.print_commented(comments.as_ref(), depth, |printer| {
                    printer.print_block(&head, object, member.value.provenance, depth)
                });
            }
            labels.pop();
        }
    }

    /// `at` is where the block's object is written, for the comments
    /// before its closing brace.
    fn print_block(&mut self, head: &str, object: &Object, at: Provenance, depth: usize) {
        let closing = self.options.comments.closing(at);
        if object.iter().next().is_none() && closing.is_empty() {
            self.out.push_str(&format!("{head} {{}}\n"));
            return;
        }
        self.out.push_str(&format!("{head} {{\n"));
        self.print_members(object, depth + 1);
        self.out
            .push_str(&comment_lines(closing, &INDENT.repeat(depth + 1)));
        self.out.push_str(&format!("{}}}\n", INDENT.repeat(depth)));
    }

    // --------------------------------------------------------------
    // Values
    // --------------------------------------------------------------

    /// Renders a value that starts at `column` of a line indented `depth` levels.
    fn render_value(&self, value: &Value, depth: usize, column: usize) -> String {
        match &value.kind {
            ValueKind::Annotated(annotated) => {
                let mark = format!("{ANNOTATION_SIGN}{} ", annotated.name);
                let inner = self.render_value(&annotated.value, depth, column + mark.len());
                format!("{mark}{inner}")
            }
            ValueKind::List(items) => self.render_list(items, value.provenance, depth, column),
            ValueKind::Object(object) => {
                self.render_inline_object(object, value.provenance, depth, column)
            }
            ValueKind::String(text) => render_string(text, depth),
            ValueKind::Symbol(name) => render_symbol(name),
            ValueKind::Template(template) => render_template(template),
            ValueKind::Typed(typed) if typed.kind().is_quantity() => typed.to_string(),
            // Infinity is the symbol `inf` or `-inf`; the string "inf" is text.
            ValueKind::Typed(TypedValue::Infinity(infinity)) => infinity.to_string(),
            ValueKind::Typed(typed) => quote_string(&typed.to_string()),
            ValueKind::Bool(_)
            | ValueKind::Decimal(_)
            | ValueKind::Hole(_)
            | ValueKind::Int(_)
            | ValueKind::Null
            | ValueKind::Quantity(_) => render_scalar(&value.kind),
        }
    }

    /// A list with comments spreads over lines, one item per line, so
    /// each comment keeps its place.
    fn render_list(&self, items: &[Value], at: Provenance, depth: usize, column: usize) -> String {
        let comments = &self.options.comments;
        let closing = comments.closing(at);
        let has_comments = !closing.is_empty()
            || items
                .iter()
                .any(|item| comments.of_item(item.provenance).is_some());
        if items.is_empty() && !has_comments {
            return "[]".to_owned();
        }
        if !has_comments {
            let inline: Vec<String> = items
                .iter()
                .map(|item| self.render_value(item, depth + 1, column))
                .collect();
            let one_line = format!("[{}]", inline.join(", "));
            if fits(&one_line, column, self.options.width) {
                return one_line;
            }
        }
        let pad = INDENT.repeat(depth + 1);
        let lines: String = items
            .iter()
            .map(|item| {
                let body = format!("{pad}{}", self.render_value(item, depth + 1, pad.len()));
                with_comments(comments.of_item(item.provenance), &pad, &body) + "\n"
            })
            .collect();
        let closing = comment_lines(closing, &pad);
        format!("[\n{lines}{closing}{}]", INDENT.repeat(depth))
    }

    /// An inline object with comments spreads over lines, one entry per line.
    fn render_inline_object(
        &self,
        object: &Object,
        at: Provenance,
        depth: usize,
        column: usize,
    ) -> String {
        let comments = &self.options.comments;
        let closing = comments.closing(at);
        let has_comments = !closing.is_empty()
            || object
                .iter()
                .any(|(_, member)| comments.of(member.key_provenance).is_some());
        if object.iter().next().is_none() && !has_comments {
            return "{}".to_owned();
        }
        if !has_comments {
            let entries: Vec<String> = object
                .iter()
                .map(|(key, member)| {
                    let key = format!("{} {ENTRY_SIGN} ", render_key(key));
                    format!(
                        "{key}{}",
                        self.render_value(&member.value, depth + 1, column + key.len())
                    )
                })
                .collect();
            let one_line = format!("{{ {} }}", entries.join(", "));
            if fits(&one_line, column, self.options.width) {
                return one_line;
            }
        }
        let pad = INDENT.repeat(depth + 1);
        let lines: String = object
            .iter()
            .map(|(key, member)| {
                let prefix = format!("{pad}{} {ENTRY_SIGN} ", render_key(key));
                let value = self.render_value(&member.value, depth + 1, prefix.len());
                let body = format!("{prefix}{value}");
                with_comments(comments.of(member.key_provenance), &pad, &body) + "\n"
            })
            .collect();
        let closing = comment_lines(closing, &pad);
        format!("{{\n{lines}{closing}{}}}", INDENT.repeat(depth))
    }
}

// ========================================================================
// Surface form
// ========================================================================

/// What `value` becomes once printed and parsed again: kinds without a
/// literal become their canonical string, durations and sizes become
/// quantities. A schema reads them back into the original kinds.
pub fn surface_form(value: &Value) -> Value {
    let Ok(surfaced) = Surfacer.map_value(value);
    surfaced
}

/// Writes each typed value as the literal it prints as.
struct Surfacer;

impl MapValue for Surfacer {
    type Error = Infallible;

    fn map_value(&mut self, value: &Value) -> Result<Value, Infallible> {
        let ValueKind::Typed(typed) = &value.kind else {
            return map_children(self, value);
        };
        let kind = match typed {
            typed if typed.kind().is_quantity() => literal_kind(&typed.to_string()),
            TypedValue::Infinity(infinity) => ValueKind::Symbol(infinity.to_string()),
            typed => ValueKind::String(typed.to_string()),
        };
        Ok(Value::new(kind, value.provenance))
    }
}

/// The literal a quantity-like value is written as: a quantity, or a bare
/// number for a measure written without a unit, such as `cpu = 2`.
fn literal_kind(text: &str) -> ValueKind {
    if let Ok(quantity) = text.parse::<Quantity>() {
        return ValueKind::Quantity(quantity);
    }
    if let Ok(int) = text.parse::<BigInt>() {
        return ValueKind::Int(int);
    }
    ValueKind::Decimal(
        text.parse::<Decimal>()
            .expect("measures are written as numbers || quantities"),
    )
}

// ========================================================================
// Scalars and strings
// ========================================================================

/// A literal scalar's text, which the lexer reads back as the same kind.
fn render_scalar(kind: &ValueKind) -> String {
    match kind {
        ValueKind::Bool(b) => b.to_string(),
        ValueKind::Decimal(decimal) => decimal.to_string(),
        ValueKind::Hole(hole) => hole.to_string(),
        ValueKind::Int(int) => int.to_string(),
        ValueKind::Null => "null".to_owned(),
        ValueKind::Quantity(quantity) => quantity.to_string(),
        ValueKind::Annotated(_)
        | ValueKind::List(_)
        | ValueKind::Object(_)
        | ValueKind::String(_)
        | ValueKind::Symbol(_)
        | ValueKind::Template(_)
        | ValueKind::Typed(_) => unreachable!("rendered by the printer"),
    }
}

fn render_key(key: &str) -> String {
    if is_bare_key(key) {
        key.to_owned()
    } else {
        quote_string(key)
    }
}

/// A symbol bare; a name that would not read back as one, such as a
/// keyword, is quoted, which reads back as the string it spells.
/// A symbol bare when it reads back as one: an identifier, or `-` and an
/// identifier, as in `-inf`.
fn render_symbol(name: &str) -> String {
    let unsigned = name.strip_prefix(MINUS).unwrap_or(name);
    if is_bare_key(unsigned) {
        name.to_owned()
    } else {
        quote_string(name)
    }
}

/// Text with line breaks as a multi-line string, text with backslashes as
/// a raw string, and anything else quoted; a string is never bare.
fn render_string(text: &str, depth: usize) -> String {
    if text.contains('\n') && fits_multiline(text) {
        return render_multiline(text, depth + 1);
    }
    let is_raw_safe = !text.contains('"') && !text.chars().any(char::is_control);
    if text.contains('\\') && is_raw_safe {
        return format!("r\"{text}\"");
    }
    quote_string(text)
}

/// A multi-line string cannot hold a carriage return, other control
/// characters, or a line that would read as its closing delimiter.
fn fits_multiline(text: &str) -> bool {
    let has_bad_char = text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t');
    let has_closing_line = text.split('\n').any(|line| {
        line.trim_start_matches([' ', '\t'])
            .ends_with(MULTILINE_QUOTE)
    });
    !has_bad_char && !has_closing_line
}

fn render_multiline(text: &str, depth: usize) -> String {
    let pad = INDENT.repeat(depth);
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            if line.is_empty() {
                String::new()
            } else {
                format!("{pad}{}", escape_body(line, false))
            }
        })
        .collect();
    format!(
        "{MULTILINE_QUOTE}\n{}\n{pad}{MULTILINE_QUOTE}",
        lines.join("\n")
    )
}

fn render_template(template: &Template) -> String {
    let body: String = template
        .parts()
        .iter()
        .map(|part| match part {
            TemplatePart::Hole(hole) => hole.to_string(),
            TemplatePart::Text(text) => escape_body(text, true),
        })
        .collect();
    format!("\"{body}\"")
}

/// `text` as a one-line quoted Darl string.
pub fn quote_string(text: &str) -> String {
    format!("\"{}\"", escape_body(text, true))
}

/// Escapes text for a string body; `is_quoted` adds the escapes a one-line
/// quoted string needs beyond a multi-line one.
fn escape_body(text: &str, is_quoted: bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str(r"\\"),
            '$' if chars.peek() == Some(&'{') => out.push_str(r"\$"),
            '"' if is_quoted => out.push_str("\\\""),
            '\n' if is_quoted => out.push_str(r"\n"),
            '\t' if is_quoted => out.push_str(r"\t"),
            '\r' => out.push_str(r"\r"),
            c if c.is_control() && c != '\t' && c != '\n' => {
                out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out
}

/// Whether every value under `group` is an object, so it can print as
/// blocks under dotted heads.
fn is_label_tree(group: &Object) -> bool {
    group.iter().all(|(_, member)| match &member.value.kind {
        ValueKind::Object(object) => {
            member.value.provenance.origin != Origin::LabelGroup || is_label_tree(object)
        }
        _ => false,
    })
}

fn fits(rendered: &str, column: usize, width: usize) -> bool {
    !rendered.contains('\n') && column + rendered.chars().count() <= width
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::value::{Format, Source, SourceMap};

    use super::super::parser::parse;
    use super::*;

    fn reprint(src: &str) -> String {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("t.darl", Format::Darl, src));
        let document = parse(id, src).unwrap_or_else(|e| panic!("{e}: {src}"));
        print_document(&document.root, &PrintOptions::default())
    }

    fn assert_round_trips(src: &str) {
        let printed = reprint(src);
        let mut sources = SourceMap::new();
        let first_id = sources.add(Source::new("a", Format::Darl, src));
        let second_id = sources.add(Source::new("b", Format::Darl, &*printed));
        let first = parse(first_id, src).unwrap().into_value();
        let second = parse(second_id, &printed)
            .unwrap_or_else(|e| panic!("printed text does !parse: {e}\n{printed}"))
            .into_value();
        assert!(
            first.same_data(&second),
            "data changed:\n{src}\n---\n{printed}"
        );
        assert_eq!(reprint(&printed), printed, "printing is !idempotent");
    }

    #[test]
    fn test_print_restores_dotted_block_heads() {
        let src = "route.\"/users\" { handler = \"users\" }\nresource.aws.web { size = 1 }\nresource.aws.db {}\n";
        let expected = "route.\"/users\" {\n    handler = \"users\"\n}\n\nresource.aws.web {\n    size = 1\n}\nresource.aws.db {}\n";
        assert_eq!(reprint(src), expected);
    }

    #[test]
    fn test_print_keeps_every_string_quoted() {
        let text = "a = \"30s\"\nb = 30s\nc = \"true\"\nd = \"users\"\ne = \"two words\"\n";
        assert_eq!(reprint(text), text);
    }

    #[test]
    fn test_print_chooses_string_forms() {
        let printed =
            reprint("a = \"C:\\\\x\"\nb = \"line one\\nline two\"\nc = \"say \\\"hi\\\" \\${x}\"");
        let expected = "a = r\"C:\\x\"\nb = \"\"\"\n    line one\n    line two\n    \"\"\"\nc = \"say \\\"hi\\\" \\${x}\"\n";
        assert_eq!(printed, expected);
    }

    #[test]
    fn test_print_wraps_long_lists() {
        let items: Vec<String> = (0..30).map(|i| format!("\"item{i}\"")).collect();
        let printed = reprint(&format!("xs = [{}]", items.join(", ")));
        assert!(
            printed.starts_with("xs = [\n    \"item0\"\n    \"item1\"\n"),
            "{printed}"
        );
        assert!(printed.ends_with("  \"item29\"\n]\n"), "{printed}");
    }

    #[test]
    fn test_print_round_trips_every_construct() {
        let cases = [
            "a = 1, b = -2.50, c = 6.02e23, d = 123456789012345678901234567890",
            "q = [500m, 1Gi, 25%, 30s, 512MiB], t = \"12:30:00.500\"",
            "n = null, f = [true, false]",
            "h = ${PORT}, r = ${root.server.port}, s = \"http://${HOST}:${root.port}/v1\"",
            "text = \"\"\"\n  a\n\n    b\n  ends with quote \"\n  \"\"\"",
            "odd = \"\\r\\u{1}\\ttab\", key = { \"with space\" = [{ x = 1 }, []] }",
            "\"true\" = 1, \"\" = 2, \"a b\" = { c = {} }, x-y { z = 1 }",
            "group.\"a b\" { c = 1 }",
            "server.api { route.\"/a\" { x = 1 }, route.\"/b\" {} }",
        ];
        for src in cases {
            assert_round_trips(src);
        }
    }

    #[test]
    fn test_print_document_keeps_a_files_own_types() {
        let src = "\
#:darl 0.1

type Port = Int where 1 <= it && it <= 65535

name = \"api\"
port: Port = 8080
limits: { rps: Int } = { rps = 10 }

server {
    workers: Int = 8 where it >= 1
}
";
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("t.darl", Format::Darl, src));
        let document = parse(id, src).unwrap();
        let options = PrintOptions {
            inline: Some(document.inline.clone()),
            version: document.version,
            ..PrintOptions::default()
        };
        assert_eq!(print_document(&document.root, &options), src);
    }
}
