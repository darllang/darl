//! A parsed Darl file: its root value and optional schema link.

use std::path::{Path, PathBuf};

use indexmap::IndexMap;

use crate::diagnostic::Diagnostic;
use crate::schema::{BuiltinType, Expr, Field, RecordType, Schema, TypeDecl, TypeExpr, TypeKind};
use crate::value::{Format, Object, Provenance, RuleId, SourceId, Span, Value, ValueKind};

use super::error::SyntaxError;
use super::version::LanguageVersion;

// ========================================================================
// Constants
// ========================================================================

/// Darl has a single translation rule: every construct maps as parsed.
pub(crate) const DARL_RULE: RuleId = RuleId::new(Format::Darl, 1);

// ========================================================================
// Data Structures
// ========================================================================

/// A parsed file; block syntax is already desugared into nested objects.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    /// The value the file denotes: an object for a file of items, or the
    /// single value the file holds.
    pub root: Value,
    pub schema: Option<SchemaRef>,
    pub source: SourceId,
    /// The whole source text, which a root object spans.
    pub span: Span,
    /// The version a `#:darl` header names, if the file has one.
    pub version: Option<LanguageVersion>,
    /// The types the file writes for itself.
    pub inline: InlineTypes,
    /// Problems that do not stop parsing, such as an unknown directive.
    pub warnings: Vec<SyntaxError>,
}

/// The types a data file writes for itself: `type` declarations, and
/// entries written `key: Type = value`.
#[derive(Debug, Clone, PartialEq)]
pub struct InlineTypes {
    /// Typed entries in document order.
    pub entries: Vec<TypedEntry>,
    pub source: SourceId,
    pub types: IndexMap<String, TypeDecl>,
}

/// An entry written with a type: `port: Port = 8080 where it > 1000`.
#[derive(Debug, Clone, PartialEq)]
pub struct TypedEntry {
    /// Where the entry's key is written.
    pub key: Provenance,
    /// Keys and labels from the top of the document to the entry.
    pub path: Vec<String>,
    pub predicate: Option<Expr>,
    pub ty: TypeExpr,
}

/// A parsed schema file: the schema, and the version its `#:darl`
/// header names, if it has one.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaFile {
    pub schema: Schema,
    pub version: Option<LanguageVersion>,
}

/// The path from a `#:schema` header, as written; resolving it is the caller's job.
#[derive(Debug, Clone, PartialEq)]
pub struct SchemaRef {
    pub path: String,
    pub span: Span,
}

// ========================================================================
// Document
// ========================================================================

impl Document {
    /// Pairs the root value with the schema link, if the file has one.
    pub fn new(source: SourceId, span: Span, root: Value, schema: Option<SchemaRef>) -> Self {
        Self {
            root,
            schema,
            source,
            span,
            inline: InlineTypes::new(source),
            version: None,
            warnings: Vec::new(),
        }
    }

    /// The root's members, when the root is an object.
    pub fn root_object(&self) -> Option<&Object> {
        let ValueKind::Object(object) = &self.root.kind else {
            return None;
        };
        Some(object)
    }

    /// The schema file the `#:schema` line names, read from `directory`,
    /// the directory the document is in.
    pub fn schema_path(&self, directory: &Path) -> Option<PathBuf> {
        self.schema
            .as_ref()
            .map(|schema| directory.join(&schema.path))
    }

    /// The problems that did not stop parsing, as warnings.
    pub fn warning_diagnostics(&self) -> Vec<Diagnostic> {
        self.warnings
            .iter()
            .map(|warning| warning.to_warning(self.source))
            .collect()
    }

    /// The root value; a root object spans the whole document.
    pub fn into_value(self) -> Value {
        match self.root.kind {
            ValueKind::Object(object) => {
                let provenance = Provenance::new(self.source, self.span, DARL_RULE);
                Value::new(ValueKind::Object(object), provenance)
            }
            kind => Value::new(kind, self.root.provenance),
        }
    }
}

// ========================================================================
// SchemaRef
// ========================================================================

impl SchemaRef {
    /// Records the path as written, without resolving it.
    pub fn new(path: String, span: Span) -> Self {
        Self { path, span }
    }
}

// ========================================================================
// InlineTypes
// ========================================================================

impl InlineTypes {
    /// No types yet, for a file read from `source`.
    pub fn new(source: SourceId) -> Self {
        Self {
            entries: Vec::new(),
            source,
            types: IndexMap::new(),
        }
    }

    /// The entry whose key is at `key`, if it is typed.
    pub fn entry_at(&self, key: Provenance) -> Option<&TypedEntry> {
        self.entries.iter().find(|entry| entry.key == key)
    }

    /// The schema the file's own types make, if it writes any: its `type`
    /// declarations, and a field for each typed entry. Every record in it is
    /// open, so entries written without a type are left unchecked.
    pub fn schema(&self) -> Option<Schema> {
        if self.entries.is_empty() && self.types.is_empty() {
            return None;
        }
        let mut root = open_record();
        for entry in &self.entries {
            let (name, outer) = entry.path.split_last().expect("an entry has a key");
            let record = outer.iter().fold(&mut root, |record, key| {
                let field = record.fields.entry(key.clone()).or_insert_with(|| Field {
                    default: None,
                    env: None,
                    name_span: entry.key.span,
                    predicate: None,
                    ty: TypeExpr::new(TypeKind::Record(open_record()), entry.key.span),
                    ty_inferred: false,
                });
                let TypeKind::Record(record) = &mut field.ty.kind else {
                    unreachable!("the path to a typed entry runs through blocks");
                };
                record
            });
            let field = Field {
                default: None,
                env: None,
                name_span: entry.key.span,
                predicate: entry.predicate.clone(),
                ty: entry.ty.clone(),
                ty_inferred: false,
            };
            record.fields.insert(name.clone(), field);
        }
        let mut schema = Schema::new(self.source);
        schema.root = root;
        schema.types = self.types.clone();
        Some(schema)
    }
}

/// A record that accepts any key it does not list.
fn open_record() -> RecordType {
    RecordType {
        rest: Some(Box::new(TypeExpr::new(
            TypeKind::Builtin(BuiltinType::Any),
            Span::default(),
        ))),
        ..RecordType::default()
    }
}
