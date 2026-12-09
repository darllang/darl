//! Quantities with units. A written quantity keeps its amount and unit text
//! until a type gives it a meaning; durations and byte sizes are the two
//! meanings every schema knows, kept in the unit they were written in.

use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

use super::error::InvalidLiteral;
use super::typed::Magnitude;

// ========================================================================
// Constants
// ========================================================================

const NANOS_PER_MICRO: u128 = 1_000;
const NANOS_PER_MILLI: u128 = 1_000_000;
const NANOS_PER_SECOND: u128 = 1_000_000_000;
const SECONDS_PER_MINUTE: u128 = 60;
const MINUTES_PER_HOUR: u128 = 60;
const HOURS_PER_DAY: u128 = 24;

const DECIMAL_STEP: u128 = 1_000;
const BINARY_STEP: u128 = 1_024;

const DURATION_KIND: &str = "duration";
const SIZE_KIND: &str = "size";
const QUANTITY_KIND: &str = "quantity";
const PERCENT_UNIT: &str = "%";

// ========================================================================
// Data Structures
// ========================================================================

/// An amount written directly before a unit, such as `500m`, whose meaning
/// depends on the type it is checked against.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Quantity {
    amount: u64,
    unit: String,
}

/// A duration kept in the unit it was written in, so `90s` stays `90s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Duration {
    amount: u64,
    unit: DurationUnit,
}

/// Units a duration literal may use, from nanoseconds to days.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DurationUnit {
    Days,
    Hours,
    Microseconds,
    Milliseconds,
    Minutes,
    Nanoseconds,
    Seconds,
}

/// A byte size kept in the unit it was written in, so `512MiB` stays `512MiB`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    amount: u64,
    unit: SizeUnit,
}

/// Decimal (SI) and binary (IEC) byte multiples; `kB` is 1000, `KiB` is 1024.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeUnit {
    Bytes,
    Gibibytes,
    Gigabytes,
    Kibibytes,
    Kilobytes,
    Mebibytes,
    Megabytes,
    Tebibytes,
    Terabytes,
}

// ========================================================================
// Duration
// ========================================================================

impl Duration {
    /// Keeps the written unit so the canonical form matches the source.
    pub fn new(amount: u64, unit: DurationUnit) -> Self {
        Self { amount, unit }
    }

    /// Normalized magnitude, used to compare durations written in different units.
    pub fn as_nanos(&self) -> u128 {
        u128::from(self.amount) * self.unit.nanos()
    }
}

impl Display for Duration {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.amount, self.unit.suffix())
    }
}

/// Reads `<digits><unit>`, such as `30s`; fractional and signed amounts are rejected.
impl FromStr for Duration {
    type Err = InvalidLiteral;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidLiteral::new(DURATION_KIND, s);
        let (amount, suffix) = split_quantity(s).ok_or_else(invalid)?;
        let unit = DurationUnit::from_suffix(suffix).ok_or_else(invalid)?;
        Ok(Self::new(amount, unit))
    }
}

// ========================================================================
// DurationUnit
// ========================================================================

impl DurationUnit {
    const ALL: [Self; 7] = [
        Self::Days,
        Self::Hours,
        Self::Microseconds,
        Self::Milliseconds,
        Self::Minutes,
        Self::Nanoseconds,
        Self::Seconds,
    ];

    /// The unit written as `suffix`, which is case-sensitive.
    pub fn from_suffix(suffix: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|unit| unit.suffix() == suffix)
    }

    /// The unit's spelling in a literal.
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Days => "d",
            Self::Hours => "h",
            Self::Microseconds => "us",
            Self::Milliseconds => "ms",
            Self::Minutes => "m",
            Self::Nanoseconds => "ns",
            Self::Seconds => "s",
        }
    }

    fn nanos(self) -> u128 {
        let minute = NANOS_PER_SECOND * SECONDS_PER_MINUTE;
        let hour = minute * MINUTES_PER_HOUR;
        match self {
            Self::Days => hour * HOURS_PER_DAY,
            Self::Hours => hour,
            Self::Microseconds => NANOS_PER_MICRO,
            Self::Milliseconds => NANOS_PER_MILLI,
            Self::Minutes => minute,
            Self::Nanoseconds => 1,
            Self::Seconds => NANOS_PER_SECOND,
        }
    }
}

// ========================================================================
// Quantity
// ========================================================================

impl Quantity {
    /// `unit` is one or more ASCII letters, or `%`.
    pub fn new(amount: u64, unit: impl Into<String>) -> Option<Self> {
        let unit = unit.into();
        is_unit(&unit).then_some(Self { amount, unit })
    }

    pub fn amount(&self) -> u64 {
        self.amount
    }

    pub fn unit(&self) -> &str {
        &self.unit
    }

    /// The quantity as a duration, when its unit is a duration unit.
    pub fn to_duration(&self) -> Option<Duration> {
        DurationUnit::from_suffix(&self.unit).map(|unit| Duration::new(self.amount, unit))
    }

    /// The magnitude under the default units: a duration unit, then a size
    /// unit; `None` for any other unit.
    pub fn magnitude(&self) -> Option<Magnitude> {
        self.to_duration()
            .map(|duration| Magnitude::Nanos(duration.as_nanos()))
            .or_else(|| self.to_size().map(|size| Magnitude::Bytes(size.as_bytes())))
    }

    /// The quantity as a byte size, when its unit is a size unit.
    pub fn to_size(&self) -> Option<Size> {
        SizeUnit::from_suffix(&self.unit).map(|unit| Size::new(self.amount, unit))
    }
}

impl Display for Quantity {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.amount, self.unit)
    }
}

/// Reads `<digits><unit>`, such as `500m` or `25%`.
impl FromStr for Quantity {
    type Err = InvalidLiteral;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidLiteral::new(QUANTITY_KIND, s);
        let (amount, unit) = split_quantity(s).ok_or_else(invalid)?;
        Self::new(amount, unit).ok_or_else(invalid)
    }
}

// ========================================================================
// Size
// ========================================================================

impl Size {
    /// Keeps the written unit so the canonical form matches the source.
    pub fn new(amount: u64, unit: SizeUnit) -> Self {
        Self { amount, unit }
    }

    /// Normalized magnitude, used to compare sizes written in different units.
    pub fn as_bytes(&self) -> u128 {
        u128::from(self.amount) * self.unit.bytes()
    }
}

impl Display for Size {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.amount, self.unit.suffix())
    }
}

/// Reads `<digits><unit>`, such as `512MiB`; fractional and signed amounts are rejected.
impl FromStr for Size {
    type Err = InvalidLiteral;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidLiteral::new(SIZE_KIND, s);
        let (amount, suffix) = split_quantity(s).ok_or_else(invalid)?;
        let unit = SizeUnit::from_suffix(suffix).ok_or_else(invalid)?;
        Ok(Self::new(amount, unit))
    }
}

// ========================================================================
// SizeUnit
// ========================================================================

impl SizeUnit {
    const ALL: [Self; 9] = [
        Self::Bytes,
        Self::Gibibytes,
        Self::Gigabytes,
        Self::Kibibytes,
        Self::Kilobytes,
        Self::Mebibytes,
        Self::Megabytes,
        Self::Tebibytes,
        Self::Terabytes,
    ];

    /// The unit written as `suffix`, which is case-sensitive.
    pub fn from_suffix(suffix: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|unit| unit.suffix() == suffix)
    }

    /// The unit's spelling in a literal.
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Bytes => "B",
            Self::Gibibytes => "GiB",
            Self::Gigabytes => "GB",
            Self::Kibibytes => "KiB",
            Self::Kilobytes => "kB",
            Self::Mebibytes => "MiB",
            Self::Megabytes => "MB",
            Self::Tebibytes => "TiB",
            Self::Terabytes => "TB",
        }
    }

    fn bytes(self) -> u128 {
        match self {
            Self::Bytes => 1,
            Self::Gibibytes => BINARY_STEP.pow(3),
            Self::Gigabytes => DECIMAL_STEP.pow(3),
            Self::Kibibytes => BINARY_STEP,
            Self::Kilobytes => DECIMAL_STEP,
            Self::Mebibytes => BINARY_STEP.pow(2),
            Self::Megabytes => DECIMAL_STEP.pow(2),
            Self::Tebibytes => BINARY_STEP.pow(4),
            Self::Terabytes => DECIMAL_STEP.pow(4),
        }
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// Whether `unit` can follow an amount: ASCII letters, or `%`.
fn is_unit(unit: &str) -> bool {
    unit == PERCENT_UNIT || (!unit.is_empty() && unit.bytes().all(|b| b.is_ascii_alphabetic()))
}

/// Splits `30s` into `30` and `s`; the amount must be plain digits.
fn split_quantity(s: &str) -> Option<(u64, &str)> {
    let split = s.find(|c: char| !c.is_ascii_digit())?;
    let (amount, suffix) = s.split_at(split);
    let is_digits = !amount.is_empty() && amount.bytes().all(|b| b.is_ascii_digit());
    let is_canonical = amount == "0" || !amount.starts_with('0');
    if !is_digits || !is_canonical {
        return None;
    }
    Some((amount.parse().ok()?, suffix))
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_duration_as_nanos_normalizes_units() {
        let minutes: Duration = "2m".parse().unwrap();
        let seconds: Duration = "120s".parse().unwrap();
        assert_eq!(minutes.as_nanos(), seconds.as_nanos());
        assert_eq!(
            "1d".parse::<Duration>().unwrap().as_nanos(),
            86_400_000_000_000
        );
    }

    #[test]
    fn test_size_as_bytes_distinguishes_si_and_iec() {
        assert_eq!("1kB".parse::<Size>().unwrap().as_bytes(), 1_000);
        assert_eq!("1KiB".parse::<Size>().unwrap().as_bytes(), 1_024);
        assert_eq!(
            "4GiB".parse::<Size>().unwrap().as_bytes(),
            4 * 1_024 * 1_024 * 1_024
        );
    }

    #[test]
    fn test_quantity_keeps_any_unit_and_converts_known_ones() {
        let cpu: Quantity = "500m".parse().unwrap();
        assert_eq!((cpu.amount(), cpu.unit()), (500, "m"));
        assert_eq!(
            cpu.to_duration(),
            Some(Duration::new(500, DurationUnit::Minutes))
        );
        assert_eq!(cpu.to_size(), None);
        let memory: Quantity = "1Gi".parse().unwrap();
        assert_eq!((memory.to_duration(), memory.to_size()), (None, None));
        assert_eq!("25%".parse::<Quantity>().unwrap().to_string(), "25%");
        for invalid in ["30", "m", "1.5m", "-1m", "5m%", "5 m", "5é", "007s"] {
            assert!(
                invalid.parse::<Quantity>().is_err(),
                "`{invalid}` should be rejected"
            );
        }
    }

    #[test]
    fn test_duration_and_size_parsing_reject_other_shapes() {
        for invalid in [
            "30", "s", "1.5s", "-30s", "+30s", "30sec", "30S", "30 s", "512mib",
        ] {
            assert!(
                invalid.parse::<Duration>().is_err(),
                "`{invalid}` as duration"
            );
            assert!(invalid.parse::<Size>().is_err(), "`{invalid}` as size");
        }
        assert!("30s".parse::<Size>().is_err());
        assert!("30MB".parse::<Duration>().is_err());
    }
}
