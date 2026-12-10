//! Exact decimals, kept digit for digit as written so validation never sees
//! a rounded value.

use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

use num_bigint::{BigInt, Sign};
use thiserror::Error;

// ========================================================================
// Constants
// ========================================================================

/// Small fractions print as `0.000001`; anything with more leading zeros
/// switches to scientific notation.
const MAX_LEADING_ZEROS: usize = 6;

const TEN: u8 = 10;

// ========================================================================
// Data Structures
// ========================================================================

/// `mantissa × 10^exponent`. The written scale is kept, so `1.50` has
/// mantissa 150 and exponent -2, and differs from `1.5`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Decimal {
    exponent: i64,
    mantissa: BigInt,
}

/// Text that is not a decimal literal, or whose exponent does not fit.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("invalid decimal `{0}`")]
pub struct InvalidDecimal(String);

// ========================================================================
// Decimal
// ========================================================================

impl Decimal {
    /// The value `mantissa × 10^exponent`, at exactly that scale.
    pub fn new(mantissa: BigInt, exponent: i64) -> Self {
        Self { exponent, mantissa }
    }

    /// All written digits, as one integer.
    pub fn mantissa(&self) -> &BigInt {
        &self.mantissa
    }

    /// The power of ten the mantissa is scaled by.
    pub fn exponent(&self) -> i64 {
        self.exponent
    }

    /// Whether a reader holding numbers as 64-bit floats keeps this value:
    /// the nearest double is finite and prints as the same number, as for
    /// `0.1` but not `0.1000000000000000055`, `1e400`, or `1e-400`.
    pub fn survives_f64(&self) -> bool {
        let Ok(float) = self.to_string().parse::<f64>() else {
            return false;
        };
        let back = format!("{float:e}").parse::<Self>();
        float.is_finite() && back.is_ok_and(|back| back.normalized() == self.normalized())
    }

    /// The same value at the largest scale, so `1.50` and `1.5` are equal.
    fn normalized(&self) -> Self {
        let ten = BigInt::from(TEN);
        let (mut mantissa, mut exponent) = (self.mantissa.clone(), self.exponent);
        if mantissa.sign() == Sign::NoSign {
            return Self::new(mantissa, 0);
        }
        while (&mantissa % &ten).sign() == Sign::NoSign {
            mantissa /= &ten;
            exponent += 1;
        }
        Self::new(mantissa, exponent)
    }
}

/// Reads `-12.50`, `6.02e23`, or `1E-5`: an integer part, then a fraction,
/// an exponent, or both.
impl FromStr for Decimal {
    type Err = InvalidDecimal;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidDecimal(s.to_owned());
        let (mantissa_text, exponent) = match s.split_once(['e', 'E']) {
            Some((mantissa, exponent)) => (mantissa, Some(exponent)),
            None => (s, None),
        };
        let (integer, fraction) = match mantissa_text.split_once('.') {
            Some((integer, fraction)) => (integer, Some(fraction)),
            None => (mantissa_text, None),
        };
        let unsigned = integer.strip_prefix(['+', '-']).unwrap_or(integer);
        let has_valid_parts = is_digits(unsigned)
            && fraction.is_none_or(is_digits)
            && exponent.is_none_or(|e| is_digits(e.strip_prefix(['+', '-']).unwrap_or(e)))
            && (fraction.is_some() || exponent.is_some());
        if !has_valid_parts {
            return Err(invalid());
        }
        let fraction = fraction.unwrap_or_default();
        let mantissa: BigInt = format!("{integer}{fraction}")
            .parse()
            .map_err(|_| invalid())?;
        let written_exponent: i64 = exponent.map_or(Ok(0), str::parse).map_err(|_| invalid())?;
        let scale = i64::try_from(fraction.len()).map_err(|_| invalid())?;
        let exponent = written_exponent.checked_sub(scale).ok_or_else(invalid)?;
        Ok(Self::new(mantissa, exponent))
    }
}

/// Plain notation when the value has a fraction and few leading zeros,
/// scientific notation otherwise; every digit of the mantissa is printed.
impl Display for Decimal {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.mantissa.sign() == Sign::Minus {
            f.write_str("-")?;
        }
        let digits = self.mantissa.magnitude().to_string();
        let scale = usize::try_from(self.exponent.unsigned_abs()).unwrap_or(usize::MAX);
        if self.exponent < 0 && scale < digits.len() {
            let (integer, fraction) = digits.split_at(digits.len() - scale);
            return write!(f, "{integer}.{fraction}");
        }
        if self.exponent < 0 && scale - digits.len() <= MAX_LEADING_ZEROS {
            return write!(f, "0.{}{digits}", "0".repeat(scale - digits.len()));
        }
        let (first, rest) = digits.split_at(1);
        let exponent = i128::from(self.exponent) + i128::try_from(rest.len()).unwrap_or(i128::MAX);
        if rest.is_empty() {
            write!(f, "{first}e{exponent}")
        } else {
            write!(f, "{first}.{rest}e{exponent}")
        }
    }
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

    fn decimal(s: &str) -> Decimal {
        s.parse().unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn test_decimal_keeps_every_written_digit() {
        let tenth = decimal("0.1");
        assert_eq!(
            (tenth.mantissa().clone(), tenth.exponent()),
            (BigInt::from(1), -1)
        );
        let long = "3.14159265358979323846264338327950288419716939937510";
        assert_eq!(decimal(long).to_string(), long);
        assert_ne!(decimal("1.50"), decimal("1.5"));
    }

    #[test]
    fn test_decimal_display_round_trips_through_parsing() {
        let cases = [
            ("1.50", "1.50"),
            ("-12.25", "-12.25"),
            ("6.02e23", "6.02e23"),
            ("1e5", "1e5"),
            ("1E+5", "1e5"),
            ("-1e-5", "-0.00001"),
            ("1e-10", "1e-10"),
            ("0.00", "0.00"),
            ("12.5e-3", "0.0125"),
        ];
        for (src, expected) in cases {
            let shown = decimal(src).to_string();
            assert_eq!(shown, expected, "display of `{src}`");
            assert_eq!(decimal(&shown), decimal(src), "re-parse of `{shown}`");
        }
    }

    #[test]
    fn test_survives_f64_keeps_what_a_double_prints_back() {
        for kept in ["0.1", "0.10", "1e300", "-2.5", "0.0", "123456789012345.6"] {
            assert!(decimal(kept).survives_f64(), "{kept}");
        }
        for changed in [
            "0.1000000000000000055",
            "1e400",
            "1e-400",
            "9007199254740993.0",
        ] {
            assert!(!decimal(changed).survives_f64(), "{changed}");
        }
    }

    #[test]
    fn test_decimal_rejects_malformed_text() {
        for invalid in [
            "",
            "1",
            "1.",
            ".5",
            "1e",
            "1e+",
            "--1.0",
            "1.0.0",
            "1e99999999999999999999",
        ] {
            assert!(
                invalid.parse::<Decimal>().is_err(),
                "`{invalid}` should be rejected"
            );
        }
    }
}
