//! Imports: `import "./net.schema.darl"` names a schema whose types and
//! definitions this one uses. A schema linked from several
//! files moves each file's spans past every span before them, so a span
//! still names one place, and [`Schema::locate`] finds the file it is in.

use crate::value::{SourceId, Span};

use super::expr::{ApplyExpr, CallExpr, Expr, ExprKind};
use super::types::{AnnotatedType, Field, RecordType, Schema, TypeExpr, TypeKind};

// ========================================================================
// Data Structures
// ========================================================================

/// `import "path"`, as written; the path is relative to the importing file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub path: String,
    /// Where the path is written.
    pub span: Span,
}

/// Where a linked file's spans begin: spans from `base` on, up to the next
/// origin's base, are written in `source`, `base` bytes earlier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpanOrigin {
    pub base: usize,
    pub source: SourceId,
}

// ========================================================================
// Schema
// ========================================================================

impl Schema {
    /// The source `span` is written in, and the span within it.
    pub fn locate(&self, span: Span) -> (SourceId, Span) {
        self.origins
            .iter()
            .filter(|origin| origin.base <= span.start)
            .max_by_key(|origin| origin.base)
            .map_or((self.source, span), |origin| {
                let local = Span::new(span.start - origin.base, span.end - origin.base);
                (origin.source, local)
            })
    }

    /// Makes `ty`, parsed from its own `source`, the type a whole document
    /// must match; its spans move to start at `base`, past every span of
    /// the schema, so [`Schema::locate`] still finds them.
    pub(crate) fn link_document_type(&mut self, mut ty: TypeExpr, source: SourceId, base: usize) {
        ty.move_spans(base);
        self.origins.push(SpanOrigin { base, source });
        self.document = Some(ty);
    }

    /// Moves every span of this schema, parsed from its own file, to start
    /// at `base`, ready to be linked into another.
    pub(crate) fn move_spans(&mut self, base: usize) {
        self.origins = vec![SpanOrigin {
            base,
            source: self.source,
        }];
        for import in &mut self.imports {
            import.span = moved(import.span, base);
        }
        if let Some(version) = &mut self.version {
            version.span = moved(version.span, base);
        }
        for decl in self.types.values_mut() {
            decl.name_span = moved(decl.name_span, base);
            decl.ty.move_spans(base);
        }
        for decl in self.defs.values_mut() {
            decl.name_span = moved(decl.name_span, base);
            decl.body.move_spans(base);
        }
        self.root.move_spans(base);
    }
}

// ========================================================================
// Moving spans
// ========================================================================

impl TypeExpr {
    fn move_spans(&mut self, base: usize) {
        self.span = moved(self.span, base);
        match &mut self.kind {
            TypeKind::Annotated(AnnotatedType { ty: element, .. })
            | TypeKind::List(element)
            | TypeKind::Optional(element) => element.move_spans(base),
            TypeKind::Map(map) => {
                map.key.move_spans(base);
                map.value.move_spans(base);
            }
            TypeKind::Record(record) => record.move_spans(base),
            TypeKind::Refined(refined) => {
                refined.base.move_spans(base);
                refined.predicate.move_spans(base);
            }
            TypeKind::Union(alternatives) => alternatives
                .iter_mut()
                .for_each(|alternative| alternative.move_spans(base)),
            TypeKind::Builtin(_)
            | TypeKind::Enum(_)
            | TypeKind::Measure(_)
            | TypeKind::Named(_) => {}
        }
    }
}

impl RecordType {
    fn move_spans(&mut self, base: usize) {
        if let Some(prefix) = &mut self.env_prefix {
            prefix.span = moved(prefix.span, base);
        }
        self.fields
            .values_mut()
            .for_each(|field| field.move_spans(base));
        if let Some(rest) = &mut self.rest {
            rest.move_spans(base);
        }
    }
}

impl Field {
    /// A default keeps its own provenance, which names its source already.
    fn move_spans(&mut self, base: usize) {
        self.name_span = moved(self.name_span, base);
        self.ty.move_spans(base);
        if let Some(env) = &mut self.env {
            env.span = moved(env.span, base);
        }
        if let Some(predicate) = &mut self.predicate {
            predicate.move_spans(base);
        }
    }
}

impl Expr {
    fn move_spans(&mut self, base: usize) {
        self.span = moved(self.span, base);
        match &mut self.kind {
            ExprKind::Binary(binary) => {
                binary.lhs.move_spans(base);
                binary.rhs.move_spans(base);
            }
            ExprKind::Apply(ApplyExpr { args, .. }) | ExprKind::Call(CallExpr { args, .. }) => {
                args.iter_mut().for_each(|arg| arg.move_spans(base))
            }
            ExprKind::Quantified(quantified) => {
                quantified.items.move_spans(base);
                quantified.body.move_spans(base);
            }
            ExprKind::Unary(unary) => unary.operand.move_spans(base),
            ExprKind::Every(every) => every.base.move_spans(base),
            ExprKind::It | ExprKind::Literal(_) | ExprKind::Reference(_) => {}
        }
    }
}

fn moved(span: Span, base: usize) -> Span {
    Span::new(span.start + base, span.end + base)
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use crate::value::{Format, Source, SourceMap};

    use super::*;

    #[test]
    fn test_locate_finds_the_file_a_span_is_in() {
        let mut sources = SourceMap::new();
        let mut add = |name: &str| sources.add(Source::new(name, Format::Darl, ""));
        let (main, net, disk) = (add("main"), add("net"), add("disk"));
        let mut schema = Schema::new(main);
        schema.origins = vec![
            SpanOrigin {
                base: 100,
                source: net,
            },
            SpanOrigin {
                base: 300,
                source: disk,
            },
        ];
        assert_eq!(schema.locate(Span::new(5, 9)), (main, Span::new(5, 9)));
        assert_eq!(schema.locate(Span::new(120, 124)), (net, Span::new(20, 24)));
        assert_eq!(schema.locate(Span::new(300, 301)), (disk, Span::new(0, 1)));
    }
}
