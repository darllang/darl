//! Exact arithmetic for predicates: integers and decimals as a mantissa and
//! a power of ten, compared and combined without rounding.

use std::cmp::Ordering;

use crate::value::{BigInt, Decimal};

// ========================================================================
// Constants
// ========================================================================

/// Adding numbers whose exponents differ by more than this would build a
/// mantissa with that many digits, so it is refused.
const MAX_ALIGN_DIGITS: u64 = 10_000;

const DECIMAL_BASE: u32 = 10;

// ========================================================================
// Data Structures
// ========================================================================

/// `mantissa × 10^exponent`; `is_integer` is true for values that came from
/// Int and for sums, differences, and products of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Number {
    exponent: i64,
    is_integer: bool,
    mantissa: BigInt,
}

// ========================================================================
// Number
// ========================================================================

impl Number {
    pub fn from_int(int: BigInt) -> Self {
        Self {
            exponent: 0,
            is_integer: true,
            mantissa: int,
        }
    }

    pub fn from_decimal(decimal: &Decimal) -> Self {
        Self {
            exponent: decimal.exponent(),
            is_integer: false,
            mantissa: decimal.mantissa().clone(),
        }
    }

    /// Exact ordering; never builds a mantissa longer than the inputs need.
    pub fn compare(&self, other: &Self) -> Ordering {
        let sign_order = sign_rank(&self.mantissa).cmp(&sign_rank(&other.mantissa));
        if sign_order != Ordering::Equal || self.mantissa == BigInt::ZERO {
            return sign_order;
        }
        let magnitude_order = self.compare_magnitude(other);
        if self.mantissa < BigInt::ZERO {
            magnitude_order.reverse()
        } else {
            magnitude_order
        }
    }

    pub fn add(&self, other: &Self) -> Result<Self, String> {
        let (lhs, rhs, exponent) = self.align(other)?;
        Ok(Self {
            exponent,
            is_integer: self.is_integer && other.is_integer,
            mantissa: lhs + rhs,
        })
    }

    pub fn sub(&self, other: &Self) -> Result<Self, String> {
        self.add(&other.neg())
    }

    pub fn mul(&self, other: &Self) -> Result<Self, String> {
        let exponent = self
            .exponent
            .checked_add(other.exponent)
            .ok_or_else(|| "product is too large to compute exactly".to_owned())?;
        Ok(Self {
            exponent,
            is_integer: self.is_integer && other.is_integer,
            mantissa: &self.mantissa * &other.mantissa,
        })
    }

    /// Integer division, truncating toward zero.
    pub fn div(&self, other: &Self) -> Result<Self, String> {
        let (lhs, rhs) = self.integer_operands(other, "/")?;
        Ok(Self::from_int(lhs / rhs))
    }

    /// The remainder of truncating division; it takes the sign of `self`.
    pub fn rem(&self, other: &Self) -> Result<Self, String> {
        let (lhs, rhs) = self.integer_operands(other, "%")?;
        Ok(Self::from_int(lhs % rhs))
    }

    /// The value without its sign.
    pub fn magnitude(&self) -> Self {
        Self {
            mantissa: BigInt::from(self.mantissa.magnitude().clone()),
            ..self.clone()
        }
    }

    pub fn neg(&self) -> Self {
        Self {
            mantissa: -&self.mantissa,
            ..self.clone()
        }
    }

    /// The value as an exact decimal, at its current scale.
    pub fn to_decimal(&self) -> Decimal {
        Decimal::new(self.mantissa.clone(), self.exponent)
    }

    /// The value as an integer, when it is one; used for `*` on durations and sizes.
    pub fn as_integer(&self) -> Option<BigInt> {
        (self.is_integer && self.exponent == 0).then(|| self.mantissa.clone())
    }

    fn compare_magnitude(&self, other: &Self) -> Ordering {
        let self_top = adjusted_exponent(&self.mantissa, self.exponent);
        let other_top = adjusted_exponent(&other.mantissa, other.exponent);
        if self_top != other_top {
            return self_top.cmp(&other_top);
        }
        // Equal leading powers of ten mean the exponents differ by at most the
        // longer mantissa's digit count, so aligning builds no mantissa longer
        // than twice the inputs and needs no cap.
        let exponent = self.exponent.min(other.exponent);
        self.scaled_to(exponent)
            .magnitude()
            .cmp(other.scaled_to(exponent).magnitude())
    }

    /// Both mantissas scaled to the smaller exponent.
    fn align(&self, other: &Self) -> Result<(BigInt, BigInt, i64), String> {
        let exponent = self.exponent.min(other.exponent);
        let too_far = |number: &Self| number.exponent.abs_diff(exponent) > MAX_ALIGN_DIGITS;
        if too_far(self) || too_far(other) {
            return Err("numbers differ too much in size to combine exactly".to_owned());
        }
        Ok((
            self.scaled_to(exponent),
            other.scaled_to(exponent),
            exponent,
        ))
    }

    /// The mantissa for `exponent`, which is at most this number's own.
    fn scaled_to(&self, exponent: i64) -> BigInt {
        let shift = u32::try_from(self.exponent.abs_diff(exponent))
            .expect("a shift fits in u32: callers bound it by a digit count or MAX_ALIGN_DIGITS");
        &self.mantissa * BigInt::from(DECIMAL_BASE).pow(shift)
    }

    fn integer_operands(&self, other: &Self, op: &str) -> Result<(BigInt, BigInt), String> {
        let (Some(lhs), Some(rhs)) = (self.as_integer(), other.as_integer()) else {
            return Err(format!("`{op}` needs integer operands"));
        };
        if rhs == BigInt::ZERO {
            return Err("division by zero".to_owned());
        }
        Ok((lhs, rhs))
    }
}

/// -1, 0, or 1 by sign, for ordering numbers of different signs.
fn sign_rank(mantissa: &BigInt) -> i8 {
    match mantissa.cmp(&BigInt::ZERO) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// The power of ten of the leading digit.
fn adjusted_exponent(mantissa: &BigInt, exponent: i64) -> i128 {
    let digits = mantissa.magnitude().to_string().len();
    i128::from(exponent) + i128::try_from(digits).unwrap_or(i128::MAX) - 1
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn number(text: &str) -> Number {
        if let Ok(int) = text.parse::<BigInt>() {
            return Number::from_int(int);
        }
        Number::from_decimal(&text.parse().unwrap())
    }

    #[test]
    fn test_compare_is_exact_across_scales_and_signs() {
        assert_eq!(number("1").compare(&number("1.0")), Ordering::Equal);
        assert_eq!(
            number("0.1").compare(&number("0.10000000000000000001")),
            Ordering::Less
        );
        assert_eq!(number("-2").compare(&number("1e-400")), Ordering::Less);
        assert_eq!(number("-1e400").compare(&number("-1e399")), Ordering::Less);
        assert_eq!(
            number("1e999999999").compare(&number("2")),
            Ordering::Greater
        );
        assert_eq!(number("0").compare(&number("-0.0")), Ordering::Equal);
    }

    #[test]
    fn test_compare_handles_long_mantissas_with_far_apart_exponents() {
        // Both lead with 10^10001, but their exponents are 10,001 apart.
        let long = Number::from_int(BigInt::from(DECIMAL_BASE).pow(10_001) + 1);
        let short = number("1e10001");
        assert_eq!(short.exponent, 10_001, "the test needs exponents far apart");
        assert_eq!(long.compare(&short), Ordering::Greater);
        assert_eq!(short.compare(&long), Ordering::Less);
    }

    #[test]
    fn test_arithmetic_is_exact() {
        let sum = number("0.1").add(&number("0.2")).unwrap();
        assert_eq!(sum.compare(&number("0.3")), Ordering::Equal);
        assert_eq!(
            number("6").mul(&number("7")).unwrap().as_integer(),
            Some(42.into())
        );
        assert_eq!(
            number("-7").div(&number("2")).unwrap().as_integer(),
            Some((-3).into())
        );
        assert_eq!(
            number("-7").rem(&number("2")).unwrap().as_integer(),
            Some((-1).into())
        );
        let product = number("2.5").mul(&number("4")).unwrap();
        assert_eq!(product.compare(&number("10")), Ordering::Equal);
        assert_eq!(product.as_integer(), None);
    }

    #[test]
    fn test_arithmetic_refuses_what_it_cannot_do_exactly() {
        assert!(number("1").div(&number("0")).is_err());
        assert!(number("1.5").rem(&number("1")).is_err());
        assert!(number("1e99999").add(&number("1")).is_err());
    }
}
