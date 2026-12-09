//! Schemas, records, fields, and type expressions. Every node keeps its
//! span in the schema source, so diagnostics can quote the schema.

use indexmap::IndexMap;

use crate::value::{Decimal, SourceId, Span, TypedKind, Value};

use super::expr::Expr;
use super::imports::{Import, SpanOrigin};

// ========================================================================
// Data Structures
// ========================================================================

/// A parsed schema: the record the whole configuration must match, plus
/// named types declared with `type` and definitions declared with `def`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schema {
    /// `def name(a, b) = expr`: names for expressions predicates use.
    pub defs: IndexMap<String, DefDecl>,
    /// The type a whole document must match in place of `root`, chosen
    /// when checking rather than written in the schema.
    pub document: Option<TypeExpr>,
    /// The schemas whose declarations this one uses, as written.
    pub imports: Vec<Import>,
    /// Where the spans of linked files begin; empty for a schema from one file.
    pub origins: Vec<SpanOrigin>,
    pub root: RecordType,
    /// The file the schema is written in; [`Schema::locate`] finds the file
    /// of a span from a linked one.
    pub source: SourceId,
    pub types: IndexMap<String, TypeDecl>,
    /// `version "1.2.0"`: the schema's own version, which a compatibility
    /// check compares.
    pub version: Option<SchemaVersion>,
}

/// A schema's `version` declaration: a SemVer version, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchemaVersion {
    pub span: Span,
    pub text: String,
}

/// `def name(a, b) = <expr>`: a name for an expression, which a call
/// stands for with its arguments in place of the parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefDecl {
    pub body: Expr,
    pub name_span: Span,
    pub params: Vec<String>,
}

/// `type Name = <type>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeDecl {
    pub name_span: Span,
    pub ty: TypeExpr,
}

/// A record's fields; closed unless `rest` allows other keys.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordType {
    /// `env_prefix "NCCL_"`: claims every environment variable with the
    /// prefix, each field by its name in upper case.
    pub env_prefix: Option<EnvName>,
    pub fields: IndexMap<String, Field>,
    /// The type of keys the record does not list: set by `...` (any type)
    /// or `...: T`.
    pub rest: Option<Box<TypeExpr>>,
}

/// `name: <type> @env("NAME") = <default> where <predicate>`; the
/// annotation, default, and predicate are optional.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub default: Option<Value>,
    /// The environment variable `@env("NAME")` claims for this field.
    pub env: Option<EnvName>,
    pub name_span: Span,
    /// May refer to sibling fields; checked after the whole record.
    pub predicate: Option<Expr>,
    pub ty: TypeExpr,
    /// The type was not written: it is the type of `default`, as in
    /// `retries = 3`, so a printer writes the field back without one.
    pub ty_inferred: bool,
}

/// An environment variable name or prefix, as written in the schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvName {
    pub name: String,
    pub span: Span,
}

/// A type expression and its span in the schema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeExpr {
    pub kind: TypeKind,
    pub span: Span,
}

/// The forms a type expression takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeKind {
    /// `@Name T`: a value annotated `@Name` whose value is a `T`.
    Annotated(AnnotatedType),
    Builtin(BuiltinType),
    /// `enum { A, B }`: a string spelled as one of the identifiers.
    Enum(Vec<String>),
    List(Box<TypeExpr>),
    Map(MapType),
    /// `Quantity units { ... }`: a number or quantity read with these units.
    Measure(MeasureType),
    /// A type declared with `type`, resolved when checking.
    Named(String),
    /// `T?`: the key may be missing.
    Optional(Box<TypeExpr>),
    Record(RecordType),
    Refined(RefinedType),
    Union(Vec<TypeExpr>),
}

/// `@Name T`: the annotation a value must carry, and the type of the value
/// it marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnotatedType {
    /// The name after `@`, such as `Ref`.
    pub name: String,
    pub ty: Box<TypeExpr>,
}

/// `{[K]: V}`: an object whose keys have type `K` and values type `V`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapType {
    pub key: Box<TypeExpr>,
    pub value: Box<TypeExpr>,
}

/// A quantity type's units, each an exact multiple of the base unit. The
/// unit `""` lets a bare number stand for that many base units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasureType {
    pub units: IndexMap<String, Decimal>,
}

/// `<type> where <predicate>`, with `it` bound to the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefinedType {
    pub base: Box<TypeExpr>,
    pub predicate: Expr,
}

/// Types every schema can name without declaring them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BuiltinType {
    Any,
    Bool,
    Decimal,
    /// A string with identifier shape.
    Ident,
    Int,
    Null,
    String,
    /// A typed scalar kind, such as `IPv4` or `Duration`.
    Typed(TypedKind),
}

// ========================================================================
// BuiltinType
// ========================================================================

impl BuiltinType {
    const CORE: [Self; 7] = [
        Self::Any,
        Self::Bool,
        Self::Decimal,
        Self::Ident,
        Self::Int,
        Self::Null,
        Self::String,
    ];

    /// Every builtin type: the core types, then each typed kind.
    pub fn all() -> impl Iterator<Item = Self> {
        Self::CORE
            .into_iter()
            .chain(TypedKind::all().map(Self::Typed))
    }

    /// The builtin a schema names `name`, if any.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::all().find(|builtin| builtin.name() == name)
    }

    /// The name schemas use for this type.
    pub fn name(self) -> &'static str {
        match self {
            Self::Any => "Any",
            Self::Bool => "Bool",
            Self::Decimal => "Decimal",
            Self::Ident => "Ident",
            Self::Int => "Int",
            Self::Null => "Null",
            Self::String => "String",
            Self::Typed(kind) => kind.name(),
        }
    }
}

// ========================================================================
// Schema
// ========================================================================

impl Schema {
    /// A schema with nothing in it yet, written in `source`.
    pub fn new(source: SourceId) -> Self {
        Self {
            defs: IndexMap::new(),
            document: None,
            imports: Vec::new(),
            origins: Vec::new(),
            root: RecordType::default(),
            source,
            types: IndexMap::new(),
            version: None,
        }
    }
}

// ========================================================================
// TypeExpr
// ========================================================================

impl TypeExpr {
    /// A type of `kind` written at `span`.
    pub fn new(kind: TypeKind, span: Span) -> Self {
        Self { kind, span }
    }

    /// Whether the key may be missing, looking through refinements.
    pub fn is_optional(&self) -> bool {
        match &self.kind {
            TypeKind::Optional(_) => true,
            TypeKind::Refined(refined) => refined.base.is_optional(),
            TypeKind::Annotated(_)
            | TypeKind::Builtin(_)
            | TypeKind::Enum(_)
            | TypeKind::List(_)
            | TypeKind::Map(_)
            | TypeKind::Measure(_)
            | TypeKind::Named(_)
            | TypeKind::Record(_)
            | TypeKind::Union(_) => false,
        }
    }
}
