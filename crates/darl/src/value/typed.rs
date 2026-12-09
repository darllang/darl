//! Typed scalars: every value kind beyond the core JSON-like kinds, behind
//! one interface, so generic code (printing, JSON, diagnostics, comparison)
//! handles all of them at once and adding a type touches only this module.

use std::cmp::Ordering;
use std::fmt::{self, Display, Formatter};
use std::net::{Ipv4Addr, Ipv6Addr};
use std::str::FromStr;

use semver::Version;

use super::calendar::{Date, DateTime, Time};
use super::network::Cidr;
use super::number::Decimal;
use super::quantity::{Duration, Size};

// ========================================================================
// Data Structures
// ========================================================================

/// A value of one of the typed scalar kinds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypedValue {
    Cidr(Cidr),
    Date(Date),
    DateTime(DateTime),
    Duration(Duration),
    Infinity(Infinity),
    Ipv4(Ipv4Addr),
    Ipv6(Ipv6Addr),
    /// A quantity read with a schema's own units, such as Kubernetes CPU.
    Measure(Measure),
    SemVer(Version),
    Size(Size),
    Time(Time),
}

/// Positive or negative infinity, which configurations use for "no limit".
/// Negative orders first, as `-inf < inf`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Infinity {
    Negative,
    Positive,
}

/// A number or quantity as written, such as `500m`, with its exact value in
/// the base unit of the type that read it, such as `0.5`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measure {
    magnitude: Decimal,
    written: String,
}

/// The typed scalar kinds, as schemas name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypedKind {
    Cidr,
    Date,
    DateTime,
    Duration,
    /// Named `Inf` in schemas; read from the symbols `inf` and `-inf`.
    Infinity,
    Ipv4,
    Ipv6,
    /// Named `Quantity` in schemas; its units come from the schema.
    Measure,
    SemVer,
    Size,
    Time,
}

/// An exact, normalized magnitude for ordering; values of different
/// magnitude kinds never compare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Magnitude {
    Bytes(u128),
    Nanos(u128),
    /// In the base unit of a schema's quantity type.
    Number(Decimal),
}

// ========================================================================
// Infinity
// ========================================================================

impl Infinity {
    const NEGATIVE_TEXT: &str = "-inf";
    const POSITIVE_TEXT: &str = "inf";

    /// The infinity `text` spells, `inf` or `-inf`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            Self::POSITIVE_TEXT => Some(Self::Positive),
            Self::NEGATIVE_TEXT => Some(Self::Negative),
            _ => None,
        }
    }

    /// The infinity of the other sign.
    pub fn negated(self) -> Self {
        match self {
            Self::Negative => Self::Positive,
            Self::Positive => Self::Negative,
        }
    }
}

impl Display for Infinity {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Negative => Self::NEGATIVE_TEXT,
            Self::Positive => Self::POSITIVE_TEXT,
        })
    }
}

// ========================================================================
// Measure
// ========================================================================

impl Measure {
    /// `written` is the number or quantity as the source wrote it.
    pub fn new(magnitude: Decimal, written: impl Into<String>) -> Self {
        Self {
            magnitude,
            written: written.into(),
        }
    }

    pub fn magnitude(&self) -> &Decimal {
        &self.magnitude
    }

    pub fn written(&self) -> &str {
        &self.written
    }
}

// ========================================================================
// TypedKind
// ========================================================================

impl TypedKind {
    const ALL: [Self; 11] = [
        Self::Cidr,
        Self::Date,
        Self::DateTime,
        Self::Duration,
        Self::Infinity,
        Self::Ipv4,
        Self::Ipv6,
        Self::Measure,
        Self::SemVer,
        Self::Size,
        Self::Time,
    ];

    /// Every typed kind, in name order.
    pub fn all() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter()
    }

    /// The name schemas use for the kind.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cidr => "CIDR",
            Self::Date => "Date",
            Self::DateTime => "DateTime",
            Self::Duration => "Duration",
            Self::Infinity => "Inf",
            Self::Ipv4 => "IPv4",
            Self::Ipv6 => "IPv6",
            Self::Measure => "Quantity",
            Self::SemVer => "SemVer",
            Self::Size => "Size",
            Self::Time => "Time",
        }
    }

    /// Whether the kind is written as a quantity, such as `30s`, rather than
    /// as a string.
    pub fn is_quantity(self) -> bool {
        matches!(self, Self::Duration | Self::Measure | Self::Size)
    }
}

// ========================================================================
// TypedValue
// ========================================================================

impl TypedValue {
    /// Reads `text` with the kind's own grammar; the one entry point that
    /// schemas and every front-end share. A measure needs its type's units,
    /// so it is never read from text alone.
    pub fn parse(kind: TypedKind, text: &str) -> Option<Self> {
        match kind {
            TypedKind::Cidr => Cidr::from_str(text).ok().map(Self::Cidr),
            TypedKind::Date => Date::from_str(text).ok().map(Self::Date),
            TypedKind::DateTime => DateTime::from_str(text).ok().map(Self::DateTime),
            TypedKind::Duration => Duration::from_str(text).ok().map(Self::Duration),
            TypedKind::Infinity => Infinity::parse(text).map(Self::Infinity),
            TypedKind::Ipv4 => Ipv4Addr::from_str(text).ok().map(Self::Ipv4),
            TypedKind::Ipv6 => Ipv6Addr::from_str(text).ok().map(Self::Ipv6),
            TypedKind::Measure => None,
            TypedKind::SemVer => Version::parse(text).ok().map(Self::SemVer),
            TypedKind::Size => Size::from_str(text).ok().map(Self::Size),
            TypedKind::Time => Time::from_str(text).ok().map(Self::Time),
        }
    }

    pub fn kind(&self) -> TypedKind {
        match self {
            Self::Cidr(_) => TypedKind::Cidr,
            Self::Date(_) => TypedKind::Date,
            Self::DateTime(_) => TypedKind::DateTime,
            Self::Duration(_) => TypedKind::Duration,
            Self::Infinity(_) => TypedKind::Infinity,
            Self::Ipv4(_) => TypedKind::Ipv4,
            Self::Ipv6(_) => TypedKind::Ipv6,
            Self::Measure(_) => TypedKind::Measure,
            Self::SemVer(_) => TypedKind::SemVer,
            Self::Size(_) => TypedKind::Size,
            Self::Time(_) => TypedKind::Time,
        }
    }

    /// How two values of one kind without a magnitude order: dates and times
    /// in time, versions by SemVer precedence, which ignores build metadata.
    /// `None` for different kinds, for addresses and blocks, which only
    /// compare for equality, and for a local datetime against one with an
    /// offset.
    pub fn cmp_ordered(&self, other: &Self) -> Option<Ordering> {
        match (self, other) {
            (Self::Date(a), Self::Date(b)) => Some(a.cmp_chronologically(b)),
            (Self::DateTime(a), Self::DateTime(b)) => a.cmp_chronologically(b),
            (Self::SemVer(a), Self::SemVer(b)) => Some(a.cmp_precedence(b)),
            (Self::Time(a), Self::Time(b)) => Some(a.cmp_chronologically(b)),
            _ => None,
        }
    }

    /// The exact magnitude predicates order by; `None` for kinds that only
    /// support `==` and `!=`.
    pub fn magnitude(&self) -> Option<Magnitude> {
        match self {
            Self::Duration(duration) => Some(Magnitude::Nanos(duration.as_nanos())),
            Self::Measure(measure) => Some(Magnitude::Number(measure.magnitude.clone())),
            Self::Size(size) => Some(Magnitude::Bytes(size.as_bytes())),
            // Infinity orders against numbers, which predicates handle.
            Self::Cidr(_)
            | Self::Infinity(_)
            | Self::Date(_)
            | Self::DateTime(_)
            | Self::Ipv4(_)
            | Self::Ipv6(_)
            | Self::SemVer(_)
            | Self::Time(_) => None,
        }
    }
}

/// The canonical text, which `parse` reads back as the same value.
impl Display for TypedValue {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cidr(cidr) => write!(f, "{cidr}"),
            Self::Date(date) => write!(f, "{date}"),
            Self::DateTime(datetime) => write!(f, "{datetime}"),
            Self::Duration(duration) => write!(f, "{duration}"),
            Self::Infinity(infinity) => write!(f, "{infinity}"),
            Self::Ipv4(addr) => write!(f, "{addr}"),
            Self::Ipv6(addr) => write!(f, "{addr}"),
            Self::Measure(measure) => f.write_str(&measure.written),
            Self::SemVer(version) => write!(f, "{version}"),
            Self::Size(size) => write!(f, "{size}"),
            Self::Time(time) => write!(f, "{time}"),
        }
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_reads_back_the_canonical_text_of_every_kind() {
        let samples = [
            (TypedKind::Cidr, "10.0.0.0/8"),
            (TypedKind::Date, "2026-11-28"),
            (TypedKind::DateTime, "2026-11-28T12:30:00.500-00:00"),
            (TypedKind::Duration, "90s"),
            (TypedKind::Infinity, "-inf"),
            (TypedKind::Ipv4, "10.0.0.1"),
            (TypedKind::Ipv6, "fe80::1"),
            (TypedKind::SemVer, "2.0.0-rc.1"),
            (TypedKind::Size, "512MiB"),
            (TypedKind::Time, "12:30:00"),
        ];
        for (kind, text) in samples {
            let value =
                TypedValue::parse(kind, text).unwrap_or_else(|| panic!("{} `{text}`", kind.name()));
            assert_eq!(value.kind(), kind);
            assert_eq!(value.to_string(), text);
        }
        let readable = TypedKind::all().filter(|kind| *kind != TypedKind::Measure);
        assert_eq!(
            samples.len(),
            readable.count(),
            "every readable kind has a sample"
        );
        assert_eq!(TypedValue::parse(TypedKind::Measure, "500m"), None);
    }

    #[test]
    fn test_parse_rejects_text_of_another_kind() {
        assert_eq!(TypedValue::parse(TypedKind::Duration, "512MiB"), None);
        assert_eq!(TypedValue::parse(TypedKind::Ipv4, "fe80::1"), None);
        assert_eq!(TypedValue::parse(TypedKind::Date, "12:30:00"), None);
    }

    #[test]
    fn test_magnitude_normalizes_units_and_separates_dimensions() {
        let minutes = TypedValue::parse(TypedKind::Duration, "2m").unwrap();
        let seconds = TypedValue::parse(TypedKind::Duration, "120s").unwrap();
        assert_eq!(minutes.magnitude(), seconds.magnitude());
        let size = TypedValue::parse(TypedKind::Size, "1KiB").unwrap();
        assert_eq!(size.magnitude(), Some(Magnitude::Bytes(1024)));
        assert_eq!(
            TypedValue::parse(TypedKind::Date, "2026-11-28")
                .unwrap()
                .magnitude(),
            None
        );
    }
}
