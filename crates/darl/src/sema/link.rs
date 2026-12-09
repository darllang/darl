//! Linking: an imported schema's types and definitions join the schema
//! that imports it. An imported file declares only those, and a
//! name may be declared once across every linked file.

use crate::diagnostic::Diagnostic;
use crate::schema::Schema;
use crate::value::Span;

use super::codes::{IMPORT_DECLARES_FIELDS, IMPORT_NAME_CLASH};
use super::labels::schema_label;

// ========================================================================
// Entry Point
// ========================================================================

/// Adds `imported`'s declarations to `schema`; `imported` has its spans
/// moved past `schema`'s already, and `import` is where `schema`, or a
/// file it links, names it. Nothing is added when there are problems.
pub(crate) fn link(schema: &mut Schema, imported: Schema, import: Span) -> Vec<Diagnostic> {
    let mut problems = Vec::new();
    let root = &imported.root;
    let first_item = root
        .fields
        .values()
        .map(|field| field.name_span)
        .chain(root.env_prefix.iter().map(|prefix| prefix.span))
        .chain(root.rest.iter().map(|rest| rest.span))
        .min_by_key(|span| span.start);
    if let Some(span) = first_item {
        let message = "an imported schema may declare only types and definitions";
        problems.push(
            Diagnostic::error(IMPORT_DECLARES_FIELDS, message)
                .with_label(schema_label(&imported, span).with_message("not a declaration"))
                .with_label(schema_label(schema, import).with_message("imported here")),
        );
    }
    let declared = imported
        .types
        .iter()
        .map(|(name, decl)| (name, decl.name_span))
        .chain(
            imported
                .defs
                .iter()
                .map(|(name, decl)| (name, decl.name_span)),
        );
    for (name, span) in declared {
        let earlier = schema
            .types
            .get(name)
            .map(|decl| decl.name_span)
            .or_else(|| schema.defs.get(name).map(|decl| decl.name_span));
        if let Some(earlier) = earlier {
            let message = format!("`{name}` is declared by two linked files");
            problems.push(
                Diagnostic::error(IMPORT_NAME_CLASH, message)
                    .with_label(schema_label(&imported, span).with_message("declared here"))
                    .with_label(schema_label(schema, earlier).with_message("and here")),
            );
        }
    }
    if problems.is_empty() {
        schema.types.extend(imported.types);
        schema.defs.extend(imported.defs);
        for origin in imported.origins {
            if !schema.origins.contains(&origin) {
                schema.origins.push(origin);
            }
        }
    }
    problems
}
