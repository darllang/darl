//! Hover, completion, and definitions: the schema's answer for the place
//! the cursor is, found by following the context's keys through the
//! schema's types, or by a type name in a schema.

use darl::schema::{
    BuiltinType, Field, RecordType, Schema, TypeDecl, TypeExpr, TypeKind, prelude_names,
    prelude_type,
};
use darl::syntax::{print_field_line, print_type_expr};
use darl::value::Format;
use lsp_types::{
    CompletionItem, CompletionItemKind, CompletionItemLabelDetails, Hover, HoverContents, Location,
    MarkupContent, MarkupKind,
};

use super::analysis::{Loaded, location_of};
use super::context::{Context, Step};

// ========================================================================
// Constants
// ========================================================================

const BOOLEANS: [&str; 2] = ["true", "false"];
const CODE_FENCE: &str = "```";
const SCHEMA_LANGUAGE: &str = "darl";
const REQUIRED_DETAIL: &str = "required";
const BUILTIN_DETAIL: &str = "builtin type";
const PRELUDE_DETAIL: &str = "prelude type";

// ========================================================================
// Data Structures
// ========================================================================

/// A place in a configuration the schema gives a type: a field, or a map
/// value, list item, or key a record's rest clause allows.
struct Slot<'a> {
    field: Option<(&'a str, &'a Field)>,
    ty: &'a TypeExpr,
}

// ========================================================================
// Entry Points
// ========================================================================

/// The field or type the cursor's line writes a value for, with its
/// default and `where` clause, and the declarations of the types it names.
pub(super) fn hover(schema: &Schema, context: &Context) -> Option<Hover> {
    if context.key.is_empty() {
        return None;
    }
    let slot = slot_at(schema, &full_path(context))?;
    let mut lines = vec![match slot.field {
        Some((name, field)) => print_field_line(name, field),
        None => print_type_expr(slot.ty),
    }];
    let mut named = Vec::new();
    names_in(slot.ty, &mut named);
    for name in named {
        if let Some(decl) = declaration(schema, name) {
            lines.push(format!("type {name} = {}", print_type_expr(&decl.ty)));
        }
    }
    Some(code_hover(&lines))
}

/// The type `name` in a schema: its declaration, or that it is builtin.
/// Without a schema, which happens while it has errors, only builtin and
/// prelude types are known.
pub(super) fn type_hover(schema: Option<&Schema>, name: &str) -> Option<Hover> {
    if BuiltinType::from_name(name).is_some() {
        return Some(code_hover(&[format!("{name}  # {BUILTIN_DETAIL}")]));
    }
    let decl = schema
        .and_then(|schema| schema.types.get(name))
        .or_else(|| prelude_type(name))?;
    Some(code_hover(&[format!(
        "type {name} = {}",
        print_type_expr(&decl.ty)
    )]))
}

/// The keys the cursor's object may have, or, after a key, the values its
/// type lists: enum members and booleans.
pub(super) fn completions(
    schema: &Schema,
    context: &Context,
    format: Format,
) -> Vec<CompletionItem> {
    if context.in_value {
        return slot_at(schema, &full_path(context))
            .map(|slot| value_completions(schema, slot.ty, format))
            .unwrap_or_default();
    }
    let records = match context.path.as_slice() {
        [] => vec![&schema.root],
        path => slot_at(schema, path)
            .map(|slot| records_in(schema, slot.ty))
            .unwrap_or_default(),
    };
    records
        .into_iter()
        .flat_map(|record| &record.fields)
        .map(|(name, field)| key_completion(schema, name, field, format))
        .collect()
}

/// Every type a schema may name: builtin, prelude, and its own.
pub(super) fn type_completions(schema: Option<&Schema>) -> Vec<CompletionItem> {
    let item = |label: &str, detail: String| CompletionItem {
        label: label.to_owned(),
        kind: Some(CompletionItemKind::CLASS),
        detail: Some(detail),
        ..CompletionItem::default()
    };
    let builtins =
        BuiltinType::all().map(|builtin| item(builtin.name(), BUILTIN_DETAIL.to_owned()));
    let prelude = prelude_names().map(|name| item(name, PRELUDE_DETAIL.to_owned()));
    let declared = schema
        .into_iter()
        .flat_map(|schema| &schema.types)
        .map(|(name, decl)| item(name, print_type_expr(&decl.ty)));
    builtins.chain(prelude).chain(declared).collect()
}

/// Where the schema declares the field the cursor's line writes.
pub(super) fn definition(loaded: &Loaded, context: &Context) -> Option<Location> {
    if context.key.is_empty() {
        return None;
    }
    let (_, field) = slot_at(&loaded.schema, &full_path(context))?.field?;
    location_of(loaded, field.name_span)
}

/// Where the schema declares the type `name`; builtin and prelude types
/// are declared in no file.
pub(super) fn type_definition(loaded: &Loaded, name: &str) -> Option<Location> {
    location_of(loaded, loaded.schema.types.get(name)?.name_span)
}

// ========================================================================
// Lookup
// ========================================================================

/// The slot `path` leads to from the schema's top-level fields.
fn slot_at<'a>(schema: &'a Schema, path: &[Step]) -> Option<Slot<'a>> {
    let (first, rest) = path.split_first()?;
    let mut slot = step_into_record(&schema.root, first)?;
    for step in rest {
        slot = step_into(schema, slot.ty, step)?;
    }
    Some(slot)
}

/// The slot one step into a value of `ty`; for a union, into the first
/// member the step fits.
fn step_into<'a>(schema: &'a Schema, ty: &'a TypeExpr, step: &Step) -> Option<Slot<'a>> {
    let ty = expand(schema, ty)?;
    match (&ty.kind, step) {
        (TypeKind::Record(record), _) => step_into_record(record, step),
        (TypeKind::Map(map), Step::Key(_)) => Some(Slot {
            field: None,
            ty: &map.value,
        }),
        (TypeKind::List(item), Step::Item) => Some(Slot {
            field: None,
            ty: item,
        }),
        (TypeKind::Union(members), _) => members
            .iter()
            .find_map(|member| step_into(schema, member, step)),
        _ => None,
    }
}

fn step_into_record<'a>(record: &'a RecordType, step: &Step) -> Option<Slot<'a>> {
    let Step::Key(key) = step else {
        return None;
    };
    match record.fields.get_key_value(key) {
        Some((name, field)) => Some(Slot {
            field: Some((name, field)),
            ty: &field.ty,
        }),
        None => record.rest.as_deref().map(|ty| Slot { field: None, ty }),
    }
}

/// `ty` with names resolved and wrappers that do not change what values
/// look like removed: optional, annotated, and refined types.
fn expand<'a>(schema: &'a Schema, ty: &'a TypeExpr) -> Option<&'a TypeExpr> {
    let mut ty = ty;
    // Each name resolves to a declaration, so a bound on the steps stops
    // a cycle of names, which a valid schema does not have.
    for _ in 0..=schema.types.len() + 1 {
        ty = match &ty.kind {
            TypeKind::Annotated(annotated) => &annotated.ty,
            TypeKind::Named(name) => &declaration(schema, name)?.ty,
            TypeKind::Optional(inner) => inner,
            TypeKind::Refined(refined) => &refined.base,
            TypeKind::Builtin(_)
            | TypeKind::Enum(_)
            | TypeKind::List(_)
            | TypeKind::Map(_)
            | TypeKind::Measure(_)
            | TypeKind::Record(_)
            | TypeKind::Union(_) => return Some(ty),
        };
    }
    None
}

/// The keys from the top of the configuration to the cursor line's value.
fn full_path(context: &Context) -> Vec<Step> {
    context.path.iter().chain(&context.key).cloned().collect()
}

fn declaration<'a>(schema: &'a Schema, name: &str) -> Option<&'a TypeDecl> {
    schema.types.get(name).or_else(|| prelude_type(name))
}

/// The records a value of `ty` may be.
fn records_in<'a>(schema: &'a Schema, ty: &'a TypeExpr) -> Vec<&'a RecordType> {
    match expand(schema, ty).map(|ty| &ty.kind) {
        Some(TypeKind::Record(record)) => vec![record],
        Some(TypeKind::Union(members)) => members
            .iter()
            .flat_map(|member| records_in(schema, member))
            .collect(),
        Some(
            TypeKind::Annotated(_)
            | TypeKind::Builtin(_)
            | TypeKind::Enum(_)
            | TypeKind::List(_)
            | TypeKind::Map(_)
            | TypeKind::Measure(_)
            | TypeKind::Named(_)
            | TypeKind::Optional(_)
            | TypeKind::Refined(_),
        )
        | None => Vec::new(),
    }
}

/// The names `ty` uses directly, each once, in order.
fn names_in<'a>(ty: &'a TypeExpr, names: &mut Vec<&'a str>) {
    match &ty.kind {
        TypeKind::Named(name) if !names.contains(&name.as_str()) => names.push(name),
        TypeKind::Annotated(annotated) => names_in(&annotated.ty, names),
        TypeKind::List(inner) | TypeKind::Optional(inner) => names_in(inner, names),
        TypeKind::Map(map) => {
            names_in(&map.key, names);
            names_in(&map.value, names);
        }
        TypeKind::Refined(refined) => names_in(&refined.base, names),
        TypeKind::Union(members) => members.iter().for_each(|member| names_in(member, names)),
        TypeKind::Builtin(_)
        | TypeKind::Enum(_)
        | TypeKind::Measure(_)
        | TypeKind::Named(_)
        | TypeKind::Record(_) => {}
    }
}

// ========================================================================
// Completion Items
// ========================================================================

/// A field's key as `format` writes it, ready for its value.
fn key_completion(schema: &Schema, name: &str, field: &Field, format: Format) -> CompletionItem {
    let record = !records_in(schema, &field.ty).is_empty();
    let insert = match format {
        Format::Darl if record => format!("{name} {{"),
        Format::Json => format!("\"{name}\": "),
        Format::Toml => format!("{name} = "),
        Format::Darl | Format::Env | Format::Kdl | Format::Yaml => format!("{name}: "),
    };
    let required = !field.ty.is_optional() && field.default.is_none();
    CompletionItem {
        label: name.to_owned(),
        kind: Some(CompletionItemKind::FIELD),
        detail: Some(print_type_expr(&field.ty)),
        label_details: required.then(|| CompletionItemLabelDetails {
            detail: None,
            description: Some(REQUIRED_DETAIL.to_owned()),
        }),
        insert_text: Some(insert),
        ..CompletionItem::default()
    }
}

/// The values `ty` lists, as `format` writes them.
fn value_completions(schema: &Schema, ty: &TypeExpr, format: Format) -> Vec<CompletionItem> {
    let Some(ty) = expand(schema, ty) else {
        return Vec::new();
    };
    match &ty.kind {
        TypeKind::Enum(members) => members
            .iter()
            .map(|member| {
                let quoted = matches!(format, Format::Json | Format::Toml);
                let insert = if quoted {
                    format!("\"{member}\"")
                } else {
                    member.clone()
                };
                value_item(member, insert, CompletionItemKind::ENUM_MEMBER)
            })
            .collect(),
        TypeKind::Builtin(BuiltinType::Bool) => BOOLEANS
            .iter()
            .map(|b| value_item(b, (*b).to_owned(), CompletionItemKind::VALUE))
            .collect(),
        TypeKind::Union(members) => members
            .iter()
            .flat_map(|member| value_completions(schema, member, format))
            .collect(),
        TypeKind::Annotated(_)
        | TypeKind::Builtin(_)
        | TypeKind::List(_)
        | TypeKind::Map(_)
        | TypeKind::Measure(_)
        | TypeKind::Named(_)
        | TypeKind::Optional(_)
        | TypeKind::Record(_)
        | TypeKind::Refined(_) => Vec::new(),
    }
}

/// `lines` of schema text as a hover.
fn code_hover(lines: &[String]) -> Hover {
    let value = format!(
        "{CODE_FENCE}{SCHEMA_LANGUAGE}\n{}\n{CODE_FENCE}",
        lines.join("\n")
    );
    Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range: None,
    }
}

fn value_item(label: &str, insert: String, kind: CompletionItemKind) -> CompletionItem {
    CompletionItem {
        label: label.to_owned(),
        kind: Some(kind),
        insert_text: Some(insert),
        ..CompletionItem::default()
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use darl::sema::{Inline, load_schema_text};
    use darl::value::SourceMap;

    use super::*;

    const SCHEMA: &str = "type Mode = enum { fast, safe }\n\
        type Job = { mode: Mode, retries: Int? }\n\
        server {\n    port: Int = 8080 where it > 0\n    jobs: [Job]\n    tags: {[String]: Bool}\n}\n";

    fn schema() -> Schema {
        let mut sources = SourceMap::new();
        let inline = Inline {
            origin: "t.schema.darl",
            text: SCHEMA,
        };
        load_schema_text(&mut sources, inline, None)
            .unwrap()
            .expect("the test schema is valid")
    }

    fn context(path: &[Step], key: &[&str], in_value: bool) -> Context {
        Context {
            key: key.iter().map(|k| Step::Key((*k).to_owned())).collect(),
            in_value,
            path: path.to_vec(),
        }
    }

    fn key(name: &str) -> Step {
        Step::Key(name.to_owned())
    }

    fn labels(items: &[CompletionItem]) -> Vec<&str> {
        items.iter().map(|item| item.label.as_str()).collect()
    }

    #[test]
    fn test_completions_follow_lists_and_names_into_records() {
        let schema = schema();
        let in_job = context(&[key("server"), key("jobs"), Step::Item], &[], false);
        let items = completions(&schema, &in_job, Format::Yaml);
        assert_eq!(labels(&items), ["mode", "retries"]);
        assert_eq!(items[0].insert_text.as_deref(), Some("mode: "));
        assert!(items[0].label_details.is_some(), "mode is required");
        assert!(items[1].label_details.is_none(), "retries is optional");
        let at_mode = context(&[key("server"), key("jobs"), Step::Item], &["mode"], true);
        let items = completions(&schema, &at_mode, Format::Json);
        assert_eq!(labels(&items), ["fast", "safe"]);
        assert_eq!(items[0].insert_text.as_deref(), Some("\"fast\""));
    }

    #[test]
    fn test_completions_offer_booleans_for_map_values_and_blocks_in_darl() {
        let schema = schema();
        let in_tags = context(&[key("server"), key("tags")], &["any"], true);
        assert_eq!(
            labels(&completions(&schema, &in_tags, Format::Darl)),
            BOOLEANS
        );
        let top = context(&[], &[], false);
        let items = completions(&schema, &top, Format::Darl);
        assert_eq!(items[0].insert_text.as_deref(), Some("server {"));
    }

    #[test]
    fn test_hover_shows_the_field_line_and_the_types_it_names() {
        let schema = schema();
        let port = context(&[key("server")], &["port"], false);
        let Some(Hover {
            contents: HoverContents::Markup(markup),
            ..
        }) = hover(&schema, &port)
        else {
            panic!("port has a hover");
        };
        assert!(
            markup.value.contains("port: Int = 8080 where it > 0"),
            "{}",
            markup.value
        );
        let jobs = context(&[key("server")], &["jobs"], false);
        let Some(Hover {
            contents: HoverContents::Markup(markup),
            ..
        }) = hover(&schema, &jobs)
        else {
            panic!("jobs has a hover");
        };
        assert!(markup.value.contains("type Job = "), "{}", markup.value);
        assert!(hover(&schema, &context(&[key("server")], &["nope"], false)).is_none());
    }
}
