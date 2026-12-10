//! The syntax codes, `DRL00nn`: one per kind of malformed text. The
//! resource limits and the argument count the parser shares with the
//! checker are in `diagnostic::codes`.

use crate::diagnostic::Code;

/// A block inside an inline object.
pub const BLOCK_IN_INLINE_OBJECT: Code = Code::new(1, "block-in-inline-object");
/// A duplicate key, label, declaration, unit, rest clause, or `env_prefix`.
pub const DUPLICATE_KEY: Code = Code::new(2, "duplicate-key");
/// `#:schema` without a path.
pub const EMPTY_SCHEMA_DIRECTIVE: Code = Code::new(3, "empty-schema-directive");
/// A hole in a key or dotted path.
pub const HOLE_IN_KEY: Code = Code::new(4, "hole-in-key");
/// An invalid escape sequence.
pub const INVALID_ESCAPE: Code = Code::new(5, "invalid-escape");
/// An invalid hole, neither `${NAME}` nor `${root.path}`.
pub const INVALID_HOLE: Code = Code::new(6, "invalid-hole");
/// A literal word that is not a number or quantity; quote text.
pub const INVALID_LITERAL: Code = Code::new(7, "invalid-literal");
/// `#:schema` after the first item.
pub const MISPLACED_SCHEMA_DIRECTIVE: Code = Code::new(8, "misplaced-schema-directive");
/// A multi-line string line indented less than its closing `"""`.
pub const MULTILINE_STRING_INDENT: Code = Code::new(9, "multiline-string-indent");
/// Text after an opening `"""` on the same line.
pub const MULTILINE_STRING_START: Code = Code::new(10, "multiline-string-start");
/// A number whose exponent is out of range.
pub const NUMBER_OUT_OF_RANGE: Code = Code::new(11, "number-out-of-range");
/// An unexpected character; unquoted text must be an identifier or literal.
pub const UNEXPECTED_CHAR: Code = Code::new(12, "unexpected-char");
/// A token that does not fit the grammar at its position.
pub const UNEXPECTED_TOKEN: Code = Code::new(13, "unexpected-token");
/// A hole without `}` on the same line.
pub const UNTERMINATED_HOLE: Code = Code::new(14, "unterminated-hole");
/// An unterminated string.
pub const UNTERMINATED_STRING: Code = Code::new(15, "unterminated-string");
/// A builtin type redeclared.
pub const BUILTIN_REDECLARED: Code = Code::new(16, "builtin-redeclared");
/// An optional field with a default.
pub const DEFAULT_ON_OPTIONAL_FIELD: Code = Code::new(17, "default-on-optional-field");
/// A `type` or `def` declaration below the top level.
pub const DECLARATION_NOT_AT_TOP: Code = Code::new(18, "declaration-not-at-top");
/// An invalid unit in `Quantity units`.
pub const INVALID_UNIT: Code = Code::new(21, "invalid-unit");
/// A unit factor that is not a positive number.
pub const INVALID_UNIT_FACTOR: Code = Code::new(22, "invalid-unit-factor");
/// An annotation other than `@env`.
pub const UNKNOWN_ANNOTATION: Code = Code::new(23, "unknown-annotation");
/// A default from which no type can be inferred.
pub const UNINFERABLE_DEFAULT: Code = Code::new(24, "uninferable-default");
/// A `#:darl` version that is not `major.minor`.
pub const INVALID_VERSION: Code = Code::new(25, "invalid-version");
/// A `#:darl` version newer than the tool reads.
pub const UNSUPPORTED_VERSION: Code = Code::new(26, "unsupported-version");
/// A `#:darl` directive after `#:schema` or an item.
pub const MISPLACED_VERSION_DIRECTIVE: Code = Code::new(27, "misplaced-version-directive");
/// An unknown `#:name` directive before the first item (warning).
pub const UNKNOWN_DIRECTIVE: Code = Code::new(28, "unknown-directive");
/// A typed entry inside a list.
pub const TYPE_IN_LIST: Code = Code::new(29, "type-in-list");
/// A typed entry inside a typed entry's value.
pub const TYPE_IN_TYPED_VALUE: Code = Code::new(30, "type-in-typed-value");
/// A schema `version` that is not a SemVer version.
pub const INVALID_SCHEMA_VERSION: Code = Code::new(31, "invalid-schema-version");

/// Every syntax code, in order.
pub const CODES: &[Code] = &[
    BLOCK_IN_INLINE_OBJECT,
    DUPLICATE_KEY,
    EMPTY_SCHEMA_DIRECTIVE,
    HOLE_IN_KEY,
    INVALID_ESCAPE,
    INVALID_HOLE,
    INVALID_LITERAL,
    MISPLACED_SCHEMA_DIRECTIVE,
    MULTILINE_STRING_INDENT,
    MULTILINE_STRING_START,
    NUMBER_OUT_OF_RANGE,
    UNEXPECTED_CHAR,
    UNEXPECTED_TOKEN,
    UNTERMINATED_HOLE,
    UNTERMINATED_STRING,
    BUILTIN_REDECLARED,
    DEFAULT_ON_OPTIONAL_FIELD,
    DECLARATION_NOT_AT_TOP,
    INVALID_UNIT,
    INVALID_UNIT_FACTOR,
    UNKNOWN_ANNOTATION,
    UNINFERABLE_DEFAULT,
    INVALID_VERSION,
    UNSUPPORTED_VERSION,
    MISPLACED_VERSION_DIRECTIVE,
    UNKNOWN_DIRECTIVE,
    TYPE_IN_LIST,
    TYPE_IN_TYPED_VALUE,
    INVALID_SCHEMA_VERSION,
];
