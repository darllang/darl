//! Labels for schema spans, which may come from any file the schema links.

use crate::diagnostic::Label;
use crate::schema::Schema;
use crate::value::Span;

/// A label at `span`, in the file of `schema` it is written in.
pub fn schema_label(schema: &Schema, span: Span) -> Label {
    let (source, span) = schema.locate(span);
    Label::new(source, span)
}
