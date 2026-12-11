//! Schemas back to schema text: declarations, then the root record's items,
//! with record-typed fields as blocks.

use crate::schema::{
    BuiltinType, DefDecl, Field, RecordType, Schema, TypeDecl, TypeExpr, TypeKind,
};
use crate::value::Span;

use super::{
    ANNOTATION_SIGN, ENTRY_SIGN, INDENT, PrintOptions, Printer, comment_lines, end_lines,
    print_expr, quote_string, render_key, with_comments,
};

// ========================================================================
// Constants
// ========================================================================

const REST: &str = "...";

// ========================================================================
// Entry Point
// ========================================================================

/// `schema` as schema text that parses back to the same schema, with the
/// comments and the `#:darl` line `options` give.
pub fn print_schema(schema: &Schema, options: &PrintOptions) -> String {
    let mut printer = Printer::new(options);
    printer.types_source = Some(schema.source);
    let line = |text: String, span: Span| with_comments(printer.comments_at(span), "", &text);
    let version = schema.version.iter().map(|version| {
        line(
            format!("version {}\n", quote_string(&version.text)),
            version.span,
        )
    });
    let imports = schema.imports.iter().map(|import| {
        line(
            format!("import {}\n", quote_string(&import.path)),
            import.span,
        )
    });
    let types = schema
        .types
        .iter()
        .map(|(name, TypeDecl { name_span, ty })| {
            let text = format!("type {name} = {}\n", print_type(&printer, ty, 0));
            line(text, *name_span)
        });
    let defs = schema.defs.iter().map(
        |(
            name,
            DefDecl {
                body,
                name_span,
                params,
            },
        )| {
            let text = format!("def {name}({}) = {}\n", params.join(", "), print_expr(body));
            line(text, *name_span)
        },
    );
    // Each group is set off from the next by a blank line.
    let groups: Vec<String> = [
        version.collect::<String>(),
        imports.collect(),
        types.collect(),
        defs.collect(),
        print_items(&printer, &schema.root, 0),
    ]
    .into_iter()
    .filter(|group| !group.is_empty())
    .collect();
    let mut out = String::new();
    if let Some(version) = options.version {
        out.push_str(&format!("#:darl {version}\n\n"));
    }
    out.push_str(&groups.join("\n"));
    if !options.comments.end.is_empty() {
        out.push('\n');
        out.push_str(&end_lines(&options.comments.end));
    }
    out
}

// ========================================================================
// Records
// ========================================================================

/// One line per item at `depth`, with blank lines around blocks.
fn print_items(printer: &Printer<'_>, record: &RecordType, depth: usize) -> String {
    let pad = INDENT.repeat(depth);
    let mut out = String::new();
    if let Some(prefix) = &record.env_prefix {
        let line = format!("{pad}env_prefix {}\n", quote_string(&prefix.name));
        out.push_str(&with_comments(
            printer.comments_at(prefix.span),
            &pad,
            &line,
        ));
    }
    let mut after_block = false;
    for (name, field) in &record.fields {
        let block = print_block(printer, name, field, depth);
        if (block.is_some() || after_block) && !out.is_empty() {
            out.push('\n');
        }
        after_block = block.is_some();
        let text =
            block.unwrap_or_else(|| format!("{pad}{}\n", print_field(printer, name, field, depth)));
        out.push_str(&with_comments(
            printer.comments_at(field.name_span),
            &pad,
            &text,
        ));
    }
    if let Some(rest) = &record.rest {
        let line = if matches!(rest.kind, TypeKind::Builtin(BuiltinType::Any)) {
            REST.to_owned()
        } else {
            format!("{REST}: {}", print_type(printer, rest, depth))
        };
        let line = format!("{pad}{line}\n");
        out.push_str(&with_comments(printer.comments_at(rest.span), &pad, &line));
    }
    out
}

/// `name { ... }` or `name? { ... }` for a field that is only a record.
fn print_block(printer: &Printer<'_>, name: &str, field: &Field, depth: usize) -> Option<String> {
    let is_plain = field.default.is_none() && field.predicate.is_none() && field.env.is_none();
    if !is_plain {
        return None;
    }
    let (record_ty, record, marker) = if let TypeKind::Record(record) = &field.ty.kind {
        (&field.ty, record, "")
    } else if let TypeKind::Optional(inner) = &field.ty.kind
        && let TypeKind::Record(record) = &inner.kind
    {
        (&**inner, record, "?")
    } else {
        return None;
    };
    let pad = INDENT.repeat(depth);
    let items = print_items(printer, record, depth + 1);
    let closing = comment_lines(
        printer.closing_at(record_ty.span),
        &INDENT.repeat(depth + 1),
    );
    Some(format!(
        "{pad}{}{marker} {{\n{items}{closing}{pad}}}\n",
        render_key(name)
    ))
}

/// `name: <type> @env("NAME") = <default> where <predicate>`, or
/// `name = <default> where <predicate>` when the type was not written.
fn print_field(printer: &Printer<'_>, name: &str, field: &Field, depth: usize) -> String {
    let mut line = if field.ty_inferred {
        render_key(name)
    } else {
        format!(
            "{}: {}",
            render_key(name),
            print_type(printer, &field.ty, depth)
        )
    };
    if let Some(env) = &field.env {
        line.push_str(&format!(" @env({})", quote_string(&env.name)));
    }
    if let Some(default) = &field.default {
        line.push_str(&format!(
            " = {}",
            printer.render_value(default, depth, line.len())
        ));
    }
    if let Some(predicate) = &field.predicate {
        line.push_str(&format!(" where {}", print_expr(predicate)));
    }
    line
}

/// `ty` as schema text on one line where it fits; an inline record
/// spreads over indented lines, as in a schema file.
pub fn print_type_expr(ty: &TypeExpr) -> String {
    let options = PrintOptions::default();
    print_type(&Printer::new(&options), ty, 0)
}

/// The field `name` as a schema file writes it, with its type, default,
/// and `where` clause.
pub fn print_field_line(name: &str, field: &Field) -> String {
    let options = PrintOptions::default();
    print_field(&Printer::new(&options), name, field, 0)
}

// ========================================================================
// Types
// ========================================================================

/// A type expression; an inline record spreads over lines indented from `depth`.
pub(super) fn print_type(printer: &Printer<'_>, ty: &TypeExpr, depth: usize) -> String {
    let nested = |ty: &TypeExpr| print_type(printer, ty, depth);
    match &ty.kind {
        TypeKind::Annotated(annotated) => {
            let inner = &annotated.ty;
            if matches!(inner.kind, TypeKind::Union(_) | TypeKind::Optional(_)) {
                format!("{ANNOTATION_SIGN}{} ({})", annotated.name, nested(inner))
            } else {
                format!("{ANNOTATION_SIGN}{} {}", annotated.name, nested(inner))
            }
        }
        TypeKind::Builtin(builtin) => builtin.name().to_owned(),
        TypeKind::Named(name) => name.clone(),
        TypeKind::Enum(members) => {
            let members: Vec<String> = members.iter().map(|member| render_key(member)).collect();
            format!("enum {{ {} }}", members.join(", "))
        }
        TypeKind::List(element) => format!("[{}]", nested(element)),
        TypeKind::Map(map) => format!("{{[{}]: {}}}", nested(&map.key), nested(&map.value)),
        TypeKind::Optional(inner) => {
            if matches!(inner.kind, TypeKind::Union(_)) {
                format!("({})?", nested(inner))
            } else {
                format!("{}?", nested(inner))
            }
        }
        TypeKind::Union(alternatives) => alternatives
            .iter()
            .map(nested)
            .collect::<Vec<_>>()
            .join(" | "),
        TypeKind::Refined(refined) => format!(
            "{} where {}",
            nested(&refined.base),
            print_expr(&refined.predicate)
        ),
        TypeKind::Measure(measure) => {
            let units: Vec<String> = measure
                .units
                .iter()
                .map(|(unit, factor)| format!("{} {ENTRY_SIGN} {factor}", render_key(unit)))
                .collect();
            format!("Quantity units {{ {} }}", units.join(", "))
        }
        TypeKind::Record(record) => {
            let items = print_items(printer, record, depth + 1);
            let closing = printer.closing_at(ty.span);
            let has_comments = !closing.is_empty() || has_item_comments(printer, record);
            let lines: Vec<&str> = items.lines().map(str::trim).collect();
            let one_line = format!("{{ {} }}", lines.join(", "));
            let is_flat = record.fields.values().all(|field| !is_block_field(field));
            let fits = !lines.is_empty() && one_line.len() <= printer.options.width / 2;
            if is_flat && fits && !has_comments {
                one_line
            } else {
                let closing = comment_lines(closing, &INDENT.repeat(depth + 1));
                format!("{{\n{items}{closing}{}}}", INDENT.repeat(depth))
            }
        }
    }
}

/// Whether any item of `record` has comments, so it prints one per line.
fn has_item_comments(printer: &Printer<'_>, record: &RecordType) -> bool {
    let names = record
        .fields
        .values()
        .map(|field| field.name_span)
        .chain(record.env_prefix.iter().map(|prefix| prefix.span))
        .chain(record.rest.iter().map(|rest| rest.span));
    names
        .into_iter()
        .any(|span| printer.comments_at(span).is_some())
}

/// Whether a field prints as a block of its own lines.
fn is_block_field(field: &Field) -> bool {
    matches!(&field.ty.kind, TypeKind::Record(_))
        || matches!(&field.ty.kind, TypeKind::Optional(inner) if matches!(inner.kind, TypeKind::Record(_)))
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::syntax::{collect_schema_comments, parse_schema, parse_schema_file};
    use crate::value::{Format, Source, SourceMap};

    use super::*;

    const EXAMPLES: [&str; 2] = [
        include_str!("../../../../../examples/training/training.schema.darl"),
        include_str!("../../../../../examples/service/service.schema.darl"),
    ];

    const EVERY_CONSTRUCT: &str = r#"
import "./net.schema.darl"
type Port = Int where 1 <= it <= 65535
type Cpu = Quantity units { "" = 1, m = 0.001 }
type Mode = enum { fast, safe, "1080p", "true" }
def even(n) = n % 2 == 0
def fits(part, whole) = part > 0 && even(whole) && whole % part == 0
def max_port() = 65535
name: String
shards: Int where fits(it, gpus) && it <= max_port()
"quoted key": [Port]
tags: {[String]: Int | String} where all(v in it: v != "") && count(k in it: true) <= 8
sizes: [Int] where sum(it) <= 100 && max(it) - min(it) < 10
maybe: (Int | Null)?
retries = 3 where it >= 0
port: Port @env("PORT") = 8080
limits? {
  env_prefix "LIMIT_"
  rps: Int
  ...: Int
}
routes: [{
  path: String
}]
"#;

    fn reprint(text: &str) -> String {
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("s", Format::Darl, text));
        let schema = parse_schema(id, text).unwrap_or_else(|e| panic!("{e}:\n{text}"));
        print_schema(&schema, &PrintOptions::default())
    }

    #[test]
    fn test_print_schema_is_stable_when_printed_again() {
        for text in EXAMPLES.into_iter().chain([EVERY_CONSTRUCT]) {
            let printed = reprint(text);
            assert_eq!(
                reprint(&printed),
                printed,
                "printing is not stable:\n{printed}"
            );
        }
    }

    #[test]
    fn test_print_schema_keeps_chains_as_written() {
        let printed = reprint("a: Int where 1 <= it < 10\nb: Int where 1 <= it && it < 10\n");
        assert_eq!(
            printed,
            "a: Int where 1 <= it < 10\nb: Int where 1 <= it && it < 10\n"
        );
    }

    #[test]
    fn test_print_schema_writes_no_type_where_none_was_written() {
        let text =
            "retries = 3 where it >= 0\nlimits = { rps = 10 }  # per second\nport: Int = 8080\n";
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("s", Format::Darl, text));
        let file = parse_schema_file(id, text).unwrap();
        let options = PrintOptions {
            comments: collect_schema_comments(&file.schema, &sources),
            ..PrintOptions::default()
        };
        assert_eq!(print_schema(&file.schema, &options), text);
    }

    #[test]
    fn test_print_schema_keeps_comments_with_their_items() {
        let text = "\
#:darl 0.1

# Ports.
type Port = Int

# Even numbers.
def even(n) = n % 2 == 0  # no remainder

server {  # the HTTP side
    # Where it listens.
    port: Port = 8080
    limits: {
        rps: Int  # per second
        # more later
    }
    # end of server
}  # done
...  # anything else

# The end.
";
        let mut sources = SourceMap::new();
        let id = sources.add(Source::new("s", Format::Darl, text));
        let file = parse_schema_file(id, text).unwrap();
        let options = PrintOptions {
            comments: collect_schema_comments(&file.schema, &sources),
            version: file.version,
            ..PrintOptions::default()
        };
        let expected = text.replace("limits: {", "limits {");
        let expected = expected.replace("8080\n    limits", "8080\n\n    limits");
        assert_eq!(print_schema(&file.schema, &options), expected);
    }
}
