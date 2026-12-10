//! Typed value model shared by every Darl front-end and checker.
//!
//! # Architecture
//!
//! - `span`: byte ranges into the original source
//! - `source`: source texts, formats, and line lookup
//! - `provenance`: where each value came from and how
//! - `path`: names for locations in a value tree
//! - `ident`: identifier and keyword grammar
//! - `number`: exact decimals
//! - `calendar`, `quantity`, `network`: typed scalar literals, each with its
//!   own grammar so every front-end parses them the same way
//! - `error`: the shared literal parse error
//! - `typed`: every typed scalar behind one interface
//! - `hole`: values supplied after parsing, and string templates
//! - `template_mode`: reading holes from other formats' strings
//! - `tree`: the value tree carrying a span on every node
//! - `walk`: finding values by path, and visiting every value in a tree
//! - `map`: rebuilding a value tree one value at a time
//! - `merge`: layering several value trees into one
//! - `unwritable`: a value an output format has no form for
//! - `limits`: default resource limits

// Source locations
mod path;
mod provenance;
mod source;
mod span;

// Typed literals
mod calendar;
mod error;
mod network;
mod number;
mod quantity;
mod typed;

// Value tree
mod hole;
mod ident;
mod map;
mod template_mode;
mod tree;
mod walk;

// Layering
mod merge;

// Output
mod unwritable;

// Limits
pub mod limits;

// Re-exports for consumers
pub use calendar::{Date, DateTime, Time, UtcOffset};
pub use error::InvalidLiteral;
pub use hole::{Hole, HoleName, InvalidHole, Template, TemplatePart};
pub use ident::{is_bare_key, is_ident_char, is_ident_start, is_identifier, parse_keyword};
pub use map::{MapValue, map_children};
pub use merge::{Merged, Override, merge_layers};
pub use network::Cidr;
pub use num_bigint::BigInt;
pub use number::{Decimal, InvalidDecimal};
pub use path::{InvalidPath, Path, PathSegment, path_text};
pub use provenance::{Origin, Provenance, RuleId};
pub use quantity::{Duration, DurationUnit, Quantity, Size, SizeUnit};
pub use source::{Format, LineColumn, Source, SourceId, SourceMap};
pub use span::Span;
pub use template_mode::{TemplateError, TemplateErrorKind, read_template_text, read_templates};
pub use tree::{Annotated, Member, Object, Value, ValueKind};
pub use typed::{Infinity, Magnitude, Measure, TypedKind, TypedValue};
pub use unwritable::Unwritable;
