//! Darl surface syntax: parses source text into a spanned, typed value tree.
//!
//! # Architecture
//!
//! - `lexer`: tokens, with typed literals recognized at lexing
//! - `literal`: disambiguation of digit-led literal words
//! - `parser`: recursive descent over tokens
//! - `builder`: object assembly and labelled-block merging
//! - `document`: the parse result
//! - `print`: IR, predicates, and schemas back to Darl text
//! - `assign`: `PATH=VALUE` assignments as values
//! - `edit`: edits by path that keep a document's comments and layout
//! - `error`: span-anchored syntax errors
//! - `version`: language versions named by a `#:darl` header
//! - `conformance`: rule-table checks for the format crates' tests, behind
//!   the `conformance` feature

// Lexing
mod lexer;
mod literal;

// Parsing
mod builder;
mod document;
mod parser;

// Printing
mod print;

// Editing
mod assign;
pub mod edit;

// Diagnostics
pub mod codes;
mod error;

// Versions
mod version;

// Testing the format crates
#[cfg(feature = "conformance")]
pub mod conformance;

// Re-exports for consumers
pub use assign::{AssignError, parse_assignments};
pub use document::{Document, InlineTypes, SchemaFile, SchemaRef, TypedEntry};
pub use error::{SyntaxError, SyntaxErrorKind, UnexpectedToken, WrongArgumentCount};
pub use parser::{ENTRY_SIGN, parse, parse_predicate, parse_schema, parse_schema_file, parse_type};
pub use print::{
    Comment, CommentLine, Comments, MemberComments, PrintOptions, collect_comments,
    collect_schema_comments, print_document, print_expr, print_field_line, print_schema,
    print_type_expr, quote_string, scan_comments, surface_form,
};
pub use version::{CURRENT_VERSION, LanguageVersion};
