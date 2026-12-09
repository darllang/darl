//! Classification of bare literal words: a word that starts with a digit or
//! a sign is a number or a quantity. Every other typed value is written as
//! a string and read by the schema, so no other shape is accepted here.

use crate::value::limits::MAX_NUMBER_DIGITS;
use crate::value::{BigInt, Decimal, Quantity, ValueKind};

use super::error::SyntaxErrorKind;

// ========================================================================
// Classification
// ========================================================================

/// Reads a bare word that starts with a digit or a sign.
pub(crate) fn classify_word(word: &str) -> Result<ValueKind, SyntaxErrorKind> {
    if let Ok(quantity) = word.parse::<Quantity>() {
        return Ok(ValueKind::Quantity(quantity));
    }
    parse_number(word)
}

// ========================================================================
// Numbers
// ========================================================================

fn parse_number(word: &str) -> Result<ValueKind, SyntaxErrorKind> {
    let invalid = || SyntaxErrorKind::InvalidLiteral(word.to_owned());
    let out_of_range = || SyntaxErrorKind::NumberOutOfRange(word.to_owned());
    let digits = strip_digit_separators(word).ok_or_else(invalid)?;
    if digits.bytes().filter(u8::is_ascii_digit).count() > MAX_NUMBER_DIGITS {
        return Err(SyntaxErrorKind::NumberTooLong(MAX_NUMBER_DIGITS));
    }
    if is_integer(&digits) {
        return digits
            .parse::<BigInt>()
            .map(ValueKind::Int)
            .map_err(|_| invalid());
    }
    if is_float(&digits) {
        // The shape is already valid, so a failure here is an exponent too large to store.
        return digits
            .parse::<Decimal>()
            .map(ValueKind::Decimal)
            .map_err(|_| out_of_range());
    }
    Err(invalid())
}

/// Removes `_` separators, each of which must sit between two digits.
fn strip_digit_separators(word: &str) -> Option<String> {
    let bytes = word.as_bytes();
    let is_digit_at =
        |i: Option<usize>| i.and_then(|i| bytes.get(i)).is_some_and(u8::is_ascii_digit);
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'_' && !(is_digit_at(i.checked_sub(1)) && is_digit_at(Some(i + 1))) {
            return None;
        }
    }
    Some(word.replace('_', ""))
}

/// Optional sign, then `0` or a digit run without a leading zero.
fn is_integer(s: &str) -> bool {
    let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
    is_digits(unsigned) && (unsigned == "0" || !unsigned.starts_with('0'))
}

/// An integer part followed by a fraction, an exponent, or both.
fn is_float(s: &str) -> bool {
    let (mantissa, exponent) = match s.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (s, None),
    };
    let (integer, fraction) = match mantissa.split_once('.') {
        Some((integer, fraction)) => (integer, Some(fraction)),
        None => (mantissa, None),
    };
    let has_valid_fraction = fraction.is_none_or(is_digits);
    let has_valid_exponent =
        exponent.is_none_or(|e| is_digits(e.strip_prefix(['+', '-']).unwrap_or(e)));
    let has_suffix = fraction.is_some() || exponent.is_some();
    is_integer(integer) && has_valid_fraction && has_valid_exponent && has_suffix
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn kind_of(word: &str) -> &'static str {
        match classify_word(word).unwrap_or_else(|e| panic!("`{word}` failed: {e}")) {
            ValueKind::Decimal(_) => "decimal",
            ValueKind::Int(_) => "int",
            ValueKind::Quantity(_) => "quantity",
            other => panic!("`{word}` read as {other:?}"),
        }
    }

    #[test]
    fn test_classify_word_reads_numbers_and_quantities() {
        let cases = [
            ("8080", "int"),
            ("-42", "int"),
            ("1_000_000", "int"),
            ("9223372036854775808", "int"),
            ("1.5", "decimal"),
            ("1.0", "decimal"),
            ("6.02e23", "decimal"),
            ("1e-5", "decimal"),
            ("1e400", "decimal"),
            ("30s", "quantity"),
            ("500m", "quantity"),
            ("512MiB", "quantity"),
            ("1Gi", "quantity"),
            ("25%", "quantity"),
        ];
        for (word, expected) in cases {
            assert_eq!(kind_of(word), expected, "word `{word}`");
        }
    }

    #[test]
    fn test_classify_word_rejects_values_that_must_be_quoted() {
        let must_quote = [
            "10.0.0.1",
            "10.0.0.0/8",
            "1.4.0",
            "2026-11-28",
            "12:30:00",
            "2026-11-28T12:30:00Z",
        ];
        for word in must_quote {
            let error = classify_word(word).unwrap_err();
            assert_eq!(error, SyntaxErrorKind::InvalidLiteral(word.to_owned()));
            assert!(error.to_string().contains("quote it"), "{error}");
        }
    }

    #[test]
    fn test_classify_word_rejects_malformed_numbers() {
        for word in [
            "007", "007s", "1__0", "_1", "1_", "1.", "1.5s", "-30s", "0x10", "5m%",
        ] {
            assert!(classify_word(word).is_err(), "`{word}` should be rejected");
        }
    }

    #[test]
    fn test_classify_word_keeps_numbers_exact() {
        let big = "123456789012345678901234567890";
        let ValueKind::Int(int) = classify_word(big).unwrap() else {
            panic!("expected int");
        };
        assert_eq!(int.to_string(), big);
        let ValueKind::Decimal(decimal) = classify_word("0.1").unwrap() else {
            panic!("expected decimal");
        };
        assert_eq!(decimal.to_string(), "0.1");
        assert!(matches!(
            classify_word("1e99999999999999999999"),
            Err(SyntaxErrorKind::NumberOutOfRange(_))
        ));
    }

    #[test]
    fn test_classify_word_limits_number_digits() {
        let longest = "9".repeat(MAX_NUMBER_DIGITS);
        assert!(matches!(classify_word(&longest), Ok(ValueKind::Int(_))));
        let expected = SyntaxErrorKind::NumberTooLong(MAX_NUMBER_DIGITS);
        assert_eq!(classify_word(&format!("{longest}9")), Err(expected.clone()));
        assert_eq!(classify_word(&format!("1.{longest}")), Err(expected));
    }
}
