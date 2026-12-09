//! What predicate expressions become in SMT-LIB: sorts, terms, and the
//! literals and symbols that spell them.

use crate::value::{BigInt, Decimal, Quantity, ValueKind};

// ========================================================================
// Constants
// ========================================================================

/// The last character SMT-LIB 2.6 strings can hold.
const MAX_STRING_CHAR: u32 = 0x2FFFF;
const DECIMAL_POINT: char = '.';
const NANOS_UNIT: &str = "ns";
const BYTES_UNIT: &str = "B";

// ========================================================================
// Data Structures
// ========================================================================

/// What an SMT-LIB term denotes. Durations and sizes are integers, in
/// nanoseconds and bytes, kept apart so they never mix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sort {
    Bool,
    Bytes,
    Int,
    Nanos,
    Real,
    String,
}

/// A predicate expression on its way to SMT-LIB.
#[derive(Debug, Clone)]
pub(super) enum Term {
    /// A field the configuration does not have.
    Absent,
    /// A known value only `==` and `!=` apply to, such as a date.
    Other(ValueKind),
    /// A quantity whose meaning comes from what it is compared with.
    Quantity(Quantity),
    Smt(Smt),
}

/// An SMT-LIB term and what it denotes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Smt {
    pub(super) sort: Sort,
    pub(super) text: String,
}

// ========================================================================
// Sort
// ========================================================================

impl Sort {
    /// The SMT-LIB sort that holds it.
    pub(super) fn smt_name(self) -> &'static str {
        match self {
            Self::Bool => "Bool",
            Self::Bytes | Self::Int | Self::Nanos => "Int",
            Self::Real => "Real",
            Self::String => "String",
        }
    }

    /// The Darl unit an integer of this sort counts.
    pub(super) fn unit(self) -> Option<&'static str> {
        match self {
            Self::Bytes => Some(BYTES_UNIT),
            Self::Nanos => Some(NANOS_UNIT),
            Self::Bool | Self::Int | Self::Real | Self::String => None,
        }
    }
}

// ========================================================================
// Smt
// ========================================================================

impl Smt {
    pub(super) fn new(sort: Sort, text: impl Into<String>) -> Self {
        Self {
            sort,
            text: text.into(),
        }
    }

    pub(super) fn condition(text: impl Into<String>) -> Self {
        Self::new(Sort::Bool, text)
    }
}

// ========================================================================
// Literals
// ========================================================================

pub(super) fn int_literal(value: &BigInt) -> String {
    if *value < BigInt::ZERO {
        format!("(- {})", -value)
    } else {
        value.to_string()
    }
}

/// `value` as a decimal numeral, which SMT-LIB reads as a Real.
pub(super) fn real_literal(value: &Decimal) -> String {
    let mantissa = value.mantissa();
    let digits = if *mantissa < BigInt::ZERO {
        (-mantissa).to_string()
    } else {
        mantissa.to_string()
    };
    let numeral = match usize::try_from(-value.exponent()) {
        Ok(scale) if scale > 0 => {
            let digits = format!("{digits:0>width$}", width = scale + 1);
            let (whole, fraction) = digits.split_at(digits.len() - scale);
            format!("{whole}{DECIMAL_POINT}{fraction}")
        }
        _ => {
            let zeros = "0".repeat(usize::try_from(value.exponent()).unwrap_or_default());
            format!("{digits}{zeros}{DECIMAL_POINT}0")
        }
    };
    if *mantissa < BigInt::ZERO {
        format!("(- {numeral})")
    } else {
        numeral
    }
}

/// `text` as an SMT-LIB string literal, or why it cannot be one.
pub(super) fn string_literal(text: &str) -> Result<String, String> {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\"\""),
            ' '..='~' if c != '\\' => out.push(c),
            c if u32::from(c) <= MAX_STRING_CHAR => {
                out.push_str(&format!("\\u{{{:x}}}", u32::from(c)));
            }
            c => {
                return Err(format!(
                    "`{}` is beyond the characters SMT-LIB strings hold",
                    c.escape_unicode()
                ));
            }
        }
    }
    out.push('"');
    Ok(out)
}

/// `name` as a quoted SMT-LIB symbol, `|PORT|`, or why it cannot be one.
pub(super) fn symbol(name: &str) -> Result<String, String> {
    if name.contains(['|', '\\']) {
        return Err(format!("`{name}` cannot be an SMT-LIB symbol"));
    }
    Ok(format!("|{name}|"))
}

/// The value of an integer literal, as [`int_literal`] writes them.
pub(super) fn int_literal_value(text: &str) -> Option<BigInt> {
    match text
        .strip_prefix("(- ")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        Some(digits) => digits.parse::<BigInt>().ok().map(|value| -value),
        None => text.parse().ok(),
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_real_literal_keeps_every_digit() {
        let cases = [
            ("1.25", "1.25"),
            ("-0.005", "(- 0.005)"),
            ("12e3", "12000.0"),
        ];
        for (written, expected) in cases {
            let decimal: Decimal = written.parse().unwrap();
            assert_eq!(real_literal(&decimal), expected, "{written}");
        }
    }

    #[test]
    fn test_string_literal_escapes_quotes_backslashes_and_non_ascii() {
        assert_eq!(
            string_literal("a\"b\\c é").unwrap(),
            "\"a\"\"b\\u{5c}c \\u{e9}\""
        );
    }

    #[test]
    fn test_int_literal_value_reads_negative_literals_back() {
        let value: BigInt = "-42".parse().unwrap();
        assert_eq!(int_literal_value(&int_literal(&value)), Some(value));
    }
}
