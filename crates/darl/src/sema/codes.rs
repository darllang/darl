//! Diagnostic codes for checking: `DRL20nn` for configuration errors,
//! `DRL21nn` for schema errors, `DRL0019` for calls of unknown names,
//! `DRL50nn` for holes, parameters, and constraints that cannot be checked yet, and `DRL60nn` for comparing
//! schema versions, which the `darl` command's `check-compat` reports.

use crate::diagnostic::Code;

/// A call of a name that is neither a builtin function nor a definition.
pub const UNKNOWN_FUNCTION: Code = Code::new(19, "unknown-function");
/// A `where` clause is false.
pub const CONSTRAINT_VIOLATED: Code = Code::new(2001, "constraint-violated");
/// A value has a different kind than its type allows.
pub const TYPE_MISMATCH: Code = Code::new(2002, "type-mismatch");
/// A required field is missing and has no default.
pub const MISSING_FIELD: Code = Code::new(2003, "missing-field");
/// A key the record does not list.
pub const UNKNOWN_KEY: Code = Code::new(2004, "unknown-key");
/// A string that is not one of an enum's members.
pub const NOT_IN_ENUM: Code = Code::new(2005, "not-in-enum");
/// A value matching none of a union's alternatives.
pub const NO_ALTERNATIVE: Code = Code::new(2006, "no-alternative");
/// A string that does not spell a value of the expected literal type.
pub const UNREADABLE_STRING: Code = Code::new(2007, "unreadable-string");
/// A `where` clause that cannot be evaluated, such as one dividing by zero.
pub const PREDICATE_ERROR: Code = Code::new(2008, "predicate-error");
/// A plain number where a duration or size is expected.
pub const UNITLESS_QUANTITY: Code = Code::new(2009, "unitless-quantity");
/// A type name the schema does not declare.
pub const UNKNOWN_TYPE: Code = Code::new(2101, "unknown-type");
/// Types that refer to each other without any value in between.
pub const TYPE_CYCLE: Code = Code::new(2102, "type-cycle");
/// A `where` clause naming a field that does not exist.
pub const UNKNOWN_PREDICATE_FIELD: Code = Code::new(2103, "unknown-predicate-field");
/// An imported schema with fields, which only the importing schema may have.
pub const IMPORT_DECLARES_FIELDS: Code = Code::new(2105, "import-declares-fields");
/// A type or definition name declared by two linked files.
pub const IMPORT_NAME_CLASH: Code = Code::new(2106, "import-name-clash");
/// Imports that lead back to the file that started them.
pub const IMPORT_CYCLE: Code = Code::new(2107, "import-cycle");
/// A `=~` pattern that is not a string literal holding a regular expression.
pub const BAD_PATTERN: Code = Code::new(2108, "bad-pattern");
/// A map key type that is not a string type.
pub const MAP_KEY_NOT_STRING: Code = Code::new(2109, "map-key-not-string");
/// A field default that does not fit the field's type.
pub const DEFAULT_MISMATCH: Code = Code::new(2110, "default-mismatch");
/// A hyphenated name in a predicate that also reads as a subtraction of
/// fields; a warning.
pub const HYPHENATED_NAME: Code = Code::new(2111, "hyphenated-name");
/// A definition reading what only a call has, such as `it` or a field, or
/// reading into an argument that is not a name or a path.
pub const DEF_READS_CALL_SITE: Code = Code::new(2112, "def-reads-call-site");
/// Definitions that use themselves, directly or through others.
pub const DEF_RECURSIVE: Code = Code::new(2113, "def-recursive");
/// A constraint or type that waits for an unbound parameter or hole.
pub const DEFERRED: Code = Code::new(5001, "deferred");
/// A binding that no `${NAME}` hole reads.
pub const UNUSED_BINDING: Code = Code::new(5002, "unused-binding");
/// A `${root.path}` hole naming a location that does not exist.
pub const HOLE_TARGET_MISSING: Code = Code::new(5003, "hole-target-missing");
/// `${root.path}` holes that lead back to themselves.
pub const HOLE_CYCLE: Code = Code::new(5004, "hole-cycle");
/// A hole inside a string bound to a list, an object, or null.
pub const HOLE_NOT_SCALAR: Code = Code::new(5005, "hole-not-scalar");
/// A configuration the old schema accepts and the new one rejects.
pub const BREAKING_CHANGE: Code = Code::new(6001, "breaking-change");
/// A change the comparison cannot show keeps every old configuration valid.
pub const UNPROVEN_CHANGE: Code = Code::new(6002, "unproven-change");

// Warnings any configuration may get

/// An integer too large for readers that hold numbers as doubles, or, in
/// formats without that limit, as 64-bit integers.
pub const UNSAFE_INTEGER: Code = Code::new(3002, "unsafe-integer");
/// A secret written as plain text.
pub const PLAIN_SECRET: Code = Code::new(3003, "plain-secret");
/// A layer that replaces a value with one of another kind.
pub const KIND_CHANGED: Code = Code::new(3004, "kind-changed");
/// A layer that sets the value a lower layer already has.
pub const SAME_VALUE: Code = Code::new(3005, "same-value");
/// A decimal that readers holding numbers as doubles change.
pub const ROUNDED_DECIMAL: Code = Code::new(3006, "rounded-decimal");

/// Every code this crate reports, in order.
pub const CODES: &[Code] = &[
    UNKNOWN_FUNCTION,
    CONSTRAINT_VIOLATED,
    TYPE_MISMATCH,
    MISSING_FIELD,
    UNKNOWN_KEY,
    NOT_IN_ENUM,
    NO_ALTERNATIVE,
    UNREADABLE_STRING,
    PREDICATE_ERROR,
    UNITLESS_QUANTITY,
    UNKNOWN_TYPE,
    TYPE_CYCLE,
    UNKNOWN_PREDICATE_FIELD,
    IMPORT_DECLARES_FIELDS,
    IMPORT_NAME_CLASH,
    IMPORT_CYCLE,
    BAD_PATTERN,
    MAP_KEY_NOT_STRING,
    DEFAULT_MISMATCH,
    HYPHENATED_NAME,
    DEF_READS_CALL_SITE,
    DEF_RECURSIVE,
    UNSAFE_INTEGER,
    PLAIN_SECRET,
    KIND_CHANGED,
    SAME_VALUE,
    ROUNDED_DECIMAL,
    DEFERRED,
    UNUSED_BINDING,
    HOLE_TARGET_MISSING,
    HOLE_CYCLE,
    HOLE_NOT_SCALAR,
    BREAKING_CHANGE,
    UNPROVEN_CHANGE,
];
