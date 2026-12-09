//! Codes more than one part reports, such as the parser and the checker,
//! or the language and the format readers; a code only one part reports
//! lives with it, such as `sema::codes` or a reader's crate.

use super::model::Code;

/// A call with a different number of arguments than its function or
/// definition has parameters; the parser and the checker both find these.
pub const WRONG_ARGUMENT_COUNT: Code = Code::new(20, "wrong-argument-count");

/// Input nests deeper than the nesting limit.
pub const NESTING_TOO_DEEP: Code = Code::new(4001, "nesting-too-deep");

/// A number has more digits than the digit limit.
pub const NUMBER_TOO_LONG: Code = Code::new(4002, "number-too-long");

/// Every code this crate reports, in order.
pub const CODES: &[Code] = &[WRONG_ARGUMENT_COUNT, NESTING_TOO_DEEP, NUMBER_TOO_LONG];
