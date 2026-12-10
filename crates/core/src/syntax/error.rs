//! Syntax errors, each anchored to the span of the offending source text.

use std::fmt::{self, Display, Formatter};

use thiserror::Error;

use crate::diagnostic::codes::{NESTING_TOO_DEEP, NUMBER_TOO_LONG, WRONG_ARGUMENT_COUNT};
use crate::diagnostic::{Code, Diagnostic, Label, Severity};
use crate::value::{SourceId, Span};

use super::codes::{
    BLOCK_IN_INLINE_OBJECT, BUILTIN_REDECLARED, DECLARATION_NOT_AT_TOP, DEFAULT_ON_OPTIONAL_FIELD,
    DUPLICATE_KEY, EMPTY_SCHEMA_DIRECTIVE, HOLE_IN_KEY, INVALID_ESCAPE, INVALID_HOLE,
    INVALID_LITERAL, INVALID_SCHEMA_VERSION, INVALID_UNIT, INVALID_UNIT_FACTOR, INVALID_VERSION,
    MISPLACED_SCHEMA_DIRECTIVE, MISPLACED_VERSION_DIRECTIVE, MULTILINE_STRING_INDENT,
    MULTILINE_STRING_START, NUMBER_OUT_OF_RANGE, TYPE_IN_LIST, TYPE_IN_TYPED_VALUE,
    UNEXPECTED_CHAR, UNEXPECTED_TOKEN, UNINFERABLE_DEFAULT, UNKNOWN_ANNOTATION, UNKNOWN_DIRECTIVE,
    UNSUPPORTED_VERSION, UNTERMINATED_HOLE, UNTERMINATED_STRING,
};

// ========================================================================
// Data Structures
// ========================================================================

/// A rejected input, with the span of the text that caused it.
#[derive(Debug, Clone, PartialEq, Error)]
#[error("{kind}")]
pub struct SyntaxError {
    pub kind: SyntaxErrorKind,
    pub span: Span,
}

/// What went wrong, independent of where.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum SyntaxErrorKind {
    #[error("blocks are not allowed inside inline objects")]
    BlockInInlineObject,
    #[error("`{0}` is builtin and cannot be redeclared")]
    BuiltinRedeclared(String),
    #[error("`{0}` declarations are only allowed at the top of a schema")]
    DeclarationNotAtTop(String),
    #[error("an optional field cannot also have a default; drop the `?` or the default")]
    DefaultOnOptionalField,
    #[error("duplicate key `{0}`")]
    DuplicateKey(String),
    #[error("`#:schema` needs a path")]
    EmptySchemaDirective,
    #[error("holes are not allowed in keys or dotted paths")]
    HoleInKey,
    #[error("invalid escape sequence `{0}`")]
    InvalidEscape(String),
    #[error("invalid hole `{0}`; expected `${{NAME}}` or `${{root.path}}`")]
    InvalidHole(String),
    #[error(
        "`{0}` is not a number or a quantity; quote it if it is text, such as an address, version, or date"
    )]
    InvalidLiteral(String),
    #[error("`{0}` is not a unit; units are letters, `%`, or `\"\"` for a bare number")]
    InvalidUnit(String),
    #[error("a unit's factor must be a positive number")]
    InvalidUnitFactor,
    #[error("`#:schema` must appear before any item")]
    MisplacedSchemaDirective,
    #[error("`#:darl` must come first, before `#:schema` and any item")]
    MisplacedVersionDirective,
    #[error("a line in a multi-line string is indented less than its closing `\"\"\"`")]
    MultilineStringIndent,
    #[error("text after an opening `\"\"\"` must start on the next line")]
    MultilineStringStart,
    #[error("nesting is deeper than {0} levels")]
    NestingTooDeep(usize),
    #[error("`{0}` is not a version; write `#:darl` with major.minor, such as `#:darl 0.0`")]
    InvalidVersion(String),
    #[error("`{0}` is not a schema version; write a SemVer version, such as `version \"1.2.0\"`")]
    InvalidSchemaVersion(String),
    #[error("this file needs Darl {0}; this tool reads Darl up to {1}")]
    UnsupportedVersion(String, String),
    #[error("unknown directive `#:{0}`; the directives are `#:darl` and `#:schema`")]
    UnknownDirective(String),
    #[error("number `{0}` is out of range")]
    NumberOutOfRange(String),
    #[error("number has more than {0} digits")]
    NumberTooLong(usize),
    #[error(
        "unexpected character `{0}`; text that is not an identifier, number, or typed literal must be quoted"
    )]
    UnexpectedChar(char),
    #[error("{0}")]
    UnexpectedToken(UnexpectedToken),
    #[error("a path has no spaces around `.`; write it as `server.port`")]
    SpaceInPath,
    #[error("a type can be written only on entries outside lists")]
    TypeInList,
    #[error("a type cannot be written inside a typed entry's value; its type describes the value")]
    TypeInTypedValue,
    #[error("cannot infer a type from this default: {0}; write the type, as in `name: T = value`")]
    UninferableDefault(String),
    #[error("unterminated hole; expected `}}` on the same line")]
    UnterminatedHole,
    #[error("unknown annotation `@{0}`; the only annotation is `@env(\"NAME\")`")]
    UnknownAnnotation(String),
    #[error("unterminated string")]
    UnterminatedString,
    #[error("{0}")]
    WrongArgumentCount(WrongArgumentCount),
}

/// A token that does not fit the grammar at its position.
#[derive(Debug, Clone, PartialEq)]
pub struct UnexpectedToken {
    pub expected: String,
    pub found: String,
}

/// A function called with the wrong number of arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct WrongArgumentCount {
    pub expected: usize,
    pub found: usize,
    pub function: String,
}

// ========================================================================
// SyntaxError
// ========================================================================

impl SyntaxError {
    /// Anchors an error to the source range that caused it.
    pub fn new(kind: SyntaxErrorKind, span: Span) -> Self {
        Self { kind, span }
    }

    /// The error as a diagnostic located in `source`.
    pub fn to_diagnostic(&self, source: SourceId) -> Diagnostic {
        Diagnostic::error(self.kind.code(), self.kind.to_string())
            .with_label(Label::new(source, self.span))
    }

    /// The problem as a warning located in `source`, for those that do not
    /// stop parsing.
    pub fn to_warning(&self, source: SourceId) -> Diagnostic {
        Diagnostic::new(Severity::Warning, self.kind.code(), self.kind.to_string())
            .with_label(Label::new(source, self.span))
    }
}

// ========================================================================
// SyntaxErrorKind
// ========================================================================

impl SyntaxErrorKind {
    /// The stable code: `DRL00nn` for syntax, `DRL40nn` for resource limits;
    /// codes the checker shares come from `diagnostic::codes`.
    pub fn code(&self) -> Code {
        match self {
            Self::NestingTooDeep(_) => NESTING_TOO_DEEP,
            Self::NumberTooLong(_) => NUMBER_TOO_LONG,
            Self::WrongArgumentCount(_) => WRONG_ARGUMENT_COUNT,
            Self::BlockInInlineObject => BLOCK_IN_INLINE_OBJECT,
            Self::DuplicateKey(_) => DUPLICATE_KEY,
            Self::EmptySchemaDirective => EMPTY_SCHEMA_DIRECTIVE,
            Self::HoleInKey => HOLE_IN_KEY,
            Self::InvalidEscape(_) => INVALID_ESCAPE,
            Self::InvalidHole(_) => INVALID_HOLE,
            Self::InvalidLiteral(_) => INVALID_LITERAL,
            Self::MisplacedSchemaDirective => MISPLACED_SCHEMA_DIRECTIVE,
            Self::MultilineStringIndent => MULTILINE_STRING_INDENT,
            Self::MultilineStringStart => MULTILINE_STRING_START,
            Self::NumberOutOfRange(_) => NUMBER_OUT_OF_RANGE,
            Self::UnexpectedChar(_) => UNEXPECTED_CHAR,
            Self::UnexpectedToken(_) | Self::SpaceInPath => UNEXPECTED_TOKEN,
            Self::UnterminatedHole => UNTERMINATED_HOLE,
            Self::UnterminatedString => UNTERMINATED_STRING,
            Self::BuiltinRedeclared(_) => BUILTIN_REDECLARED,
            Self::DefaultOnOptionalField => DEFAULT_ON_OPTIONAL_FIELD,
            Self::DeclarationNotAtTop(_) => DECLARATION_NOT_AT_TOP,
            Self::InvalidUnit(_) => INVALID_UNIT,
            Self::InvalidUnitFactor => INVALID_UNIT_FACTOR,
            Self::UnknownAnnotation(_) => UNKNOWN_ANNOTATION,
            Self::UninferableDefault(_) => UNINFERABLE_DEFAULT,
            Self::InvalidVersion(_) => INVALID_VERSION,
            Self::UnsupportedVersion(..) => UNSUPPORTED_VERSION,
            Self::MisplacedVersionDirective => MISPLACED_VERSION_DIRECTIVE,
            Self::UnknownDirective(_) => UNKNOWN_DIRECTIVE,
            Self::TypeInList => TYPE_IN_LIST,
            Self::TypeInTypedValue => TYPE_IN_TYPED_VALUE,
            Self::InvalidSchemaVersion(_) => INVALID_SCHEMA_VERSION,
        }
    }
}

// ========================================================================
// UnexpectedToken
// ========================================================================

impl Display for UnexpectedToken {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "expected {}, found {}", self.expected, self.found)
    }
}

// ========================================================================
// WrongArgumentCount
// ========================================================================

impl Display for WrongArgumentCount {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` takes {} argument(s), found {}",
            self.function, self.expected, self.found
        )
    }
}
