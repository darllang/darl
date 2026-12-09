//! Calendar values in RFC 3339 shapes: dates, wall-clock times, UTC offsets,
//! and datetimes, each parsed and printed exactly as written.

use std::cmp::Ordering;
use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

use super::error::InvalidLiteral;

// ========================================================================
// Constants
// ========================================================================

const HOURS_IN_DAY: u8 = 24;
const MINUTES_IN_HOUR: u8 = 60;
const SECONDS_IN_MINUTE: u8 = 60;

const MONTHS_IN_YEAR: u8 = 12;
const SECONDS_IN_DAY: i64 = 86_400;
const SECONDS_IN_HOUR: i64 = 3_600;
const SECONDS_IN_MINUTE_I64: i64 = 60;
/// Days from 0000-03-01 to 1970-01-01 in the proleptic Gregorian calendar.
const UNIX_EPOCH_DAYS: i64 = 719_468;
const DAYS_IN_ERA: i64 = 146_097;
const YEARS_IN_ERA: i64 = 400;
const FEBRUARY: u8 = 2;
const LEAP_CYCLE: u16 = 4;
const CENTURY: u16 = 100;
const LEAP_CENTURY_CYCLE: u16 = 400;
const DAYS_IN_MONTH: [u8; MONTHS_IN_YEAR as usize] =
    [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

const DATE_LEN: usize = 10;
const DATE_SEPARATOR_POSITIONS: [usize; 2] = [4, 7];
const TIME_LEN: usize = 8;
const TIME_SEPARATOR_POSITIONS: [usize; 2] = [2, 5];
const OFFSET_LEN: usize = 6;
const OFFSET_SEPARATOR_POSITION: usize = 3;
const MAX_OFFSET_MINUTES: u16 = 24 * 60 - 1;

const DATE_TIME_SEPARATOR: char = 'T';
const UTC_DESIGNATOR: &str = "Z";
const UNKNOWN_LOCAL_OFFSET: &str = "-00:00";

const DATE_KIND: &str = "date";
const DATE_TIME_KIND: &str = "datetime";
const OFFSET_KIND: &str = "UTC offset";
const TIME_KIND: &str = "time";

// ========================================================================
// Data Structures
// ========================================================================

/// A local date and time; `offset` is `None` for a datetime without a zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateTime {
    date: Date,
    offset: Option<UtcOffset>,
    time: Time,
}

/// A proleptic Gregorian calendar date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Date {
    day: u8,
    month: u8,
    year: u16,
}

/// A wall-clock time; the fractional-second digits are kept exactly as
/// written, so `.500` and `.5` stay distinct and no precision is lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Time {
    fraction: Option<String>,
    hour: u8,
    minute: u8,
    second: u8,
}

/// The three offset spellings RFC 3339 distinguishes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UtcOffset {
    /// `+hh:mm` or `-hh:mm`, in minutes, strictly within one day; `+00:00` is `Fixed(0)`.
    Fixed(i16),
    /// `-00:00`: the time is UTC but the local offset is unknown.
    UnknownLocal,
    /// `Z`.
    Utc,
}

// ========================================================================
// Date
// ========================================================================

impl Date {
    /// Rejects days that do not exist, such as February 29 outside leap years.
    pub fn new(year: u16, month: u8, day: u8) -> Option<Self> {
        let is_valid =
            (1..=MONTHS_IN_YEAR).contains(&month) && day >= 1 && day <= days_in_month(year, month);
        is_valid.then_some(Self { day, month, year })
    }

    /// Calendar order.
    pub fn cmp_chronologically(&self, other: &Self) -> Ordering {
        (self.year, self.month, self.day).cmp(&(other.year, other.month, other.day))
    }

    /// Days since 1970-01-01, negative before it.
    fn days_since_epoch(&self) -> i64 {
        // Counts from March, so a leap day ends its year (Hinnant's civil-day algorithm).
        let is_early = self.month <= FEBRUARY;
        let year = i64::from(self.year) - i64::from(is_early);
        let era = year.div_euclid(YEARS_IN_ERA);
        let year_of_era = year.rem_euclid(YEARS_IN_ERA);
        let month = i64::from(self.month);
        let shifted_month = if is_early { month + 9 } else { month - 3 };
        let day_of_year = (153 * shifted_month + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * DAYS_IN_ERA + day_of_era - UNIX_EPOCH_DAYS
    }
}

impl Display for Date {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Reads `YYYY-MM-DD`.
impl FromStr for Date {
    type Err = InvalidLiteral;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidLiteral::new(DATE_KIND, s);
        if s.len() != DATE_LEN || !has_separators(s, b'-', &DATE_SEPARATOR_POSITIONS) {
            return Err(invalid());
        }
        let [first, second] = DATE_SEPARATOR_POSITIONS;
        let year = parse_fixed_digits(&s[..first]).ok_or_else(invalid)?;
        let month = parse_fixed_digits(&s[first + 1..second]).ok_or_else(invalid)?;
        let day = parse_fixed_digits(&s[second + 1..]).ok_or_else(invalid)?;
        let fields = (year.try_into(), month.try_into(), day.try_into());
        let (Ok(year), Ok(month), Ok(day)) = fields else {
            return Err(invalid());
        };
        Self::new(year, month, day).ok_or_else(invalid)
    }
}

fn days_in_month(year: u16, month: u8) -> u8 {
    let is_leap = (year.is_multiple_of(LEAP_CYCLE) && !year.is_multiple_of(CENTURY))
        || year.is_multiple_of(LEAP_CENTURY_CYCLE);
    let days = DAYS_IN_MONTH[usize::from(month - 1)];
    if month == FEBRUARY && is_leap {
        days + 1
    } else {
        days
    }
}

// ========================================================================
// DateTime
// ========================================================================

impl DateTime {
    /// A `None` offset is a local datetime.
    pub fn new(date: Date, time: Time, offset: Option<UtcOffset>) -> Self {
        Self { date, offset, time }
    }

    /// Datetimes with offsets compare as instants, local ones as wall-clock
    /// times; a local datetime and one with an offset do not compare.
    pub fn cmp_chronologically(&self, other: &Self) -> Option<Ordering> {
        match (self.offset, other.offset) {
            (None, None) => Some(
                self.date
                    .cmp_chronologically(&other.date)
                    .then_with(|| self.time.cmp_chronologically(&other.time)),
            ),
            (Some(lhs), Some(rhs)) => {
                let seconds = |datetime: &Self, offset: UtcOffset| {
                    datetime.date.days_since_epoch() * SECONDS_IN_DAY + datetime.time.seconds()
                        - i64::from(offset.minutes()) * SECONDS_IN_MINUTE_I64
                };
                Some(
                    seconds(self, lhs)
                        .cmp(&seconds(other, rhs))
                        .then_with(|| compare_fractions(&self.time, &other.time)),
                )
            }
            (None, Some(_)) | (Some(_), None) => None,
        }
    }
}

impl Display for DateTime {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}{DATE_TIME_SEPARATOR}{}", self.date, self.time)?;
        match self.offset {
            Some(offset) => write!(f, "{offset}"),
            None => Ok(()),
        }
    }
}

/// Reads `<date>T<time>`, optionally followed by `Z`, `-00:00`, or `+hh:mm`.
impl FromStr for DateTime {
    type Err = InvalidLiteral;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidLiteral::new(DATE_TIME_KIND, s);
        let (date, rest) = s.split_once(DATE_TIME_SEPARATOR).ok_or_else(invalid)?;
        let (time, offset) = split_offset(rest);
        let offset = offset.map(str::parse).transpose().map_err(|_| invalid())?;
        let date = date.parse().map_err(|_| invalid())?;
        let time = time.parse().map_err(|_| invalid())?;
        Ok(Self::new(date, time, offset))
    }
}

/// Splits a trailing offset spelling from a time; no suffix means local time.
fn split_offset(rest: &str) -> (&str, Option<&str>) {
    if let Some(time) = rest.strip_suffix(UTC_DESIGNATOR) {
        return (time, Some(UTC_DESIGNATOR));
    }
    let Some(split) = rest.len().checked_sub(OFFSET_LEN) else {
        return (rest, None);
    };
    match rest.split_at_checked(split) {
        Some((time, offset)) if offset.starts_with(['+', '-']) => (time, Some(offset)),
        Some(_) | None => (rest, None),
    }
}

// ========================================================================
// Time
// ========================================================================

impl Time {
    /// Rejects out-of-range fields, including leap seconds, and a fraction
    /// that is empty or not all digits.
    pub fn new(hour: u8, minute: u8, second: u8, fraction: Option<&str>) -> Option<Self> {
        let is_valid_fraction = fraction.is_none_or(is_digits);
        let is_valid = hour < HOURS_IN_DAY
            && minute < MINUTES_IN_HOUR
            && second < SECONDS_IN_MINUTE
            && is_valid_fraction;
        is_valid.then(|| Self {
            fraction: fraction.map(str::to_owned),
            hour,
            minute,
            second,
        })
    }

    /// Clock order, by value: `12:00:00.5` and `12:00:00.500` are the same time.
    pub fn cmp_chronologically(&self, other: &Self) -> Ordering {
        self.seconds()
            .cmp(&other.seconds())
            .then_with(|| compare_fractions(self, other))
    }

    /// Whole seconds since midnight.
    fn seconds(&self) -> i64 {
        i64::from(self.hour) * SECONDS_IN_HOUR
            + i64::from(self.minute) * SECONDS_IN_MINUTE_I64
            + i64::from(self.second)
    }
}

impl Display for Time {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}:{:02}", self.hour, self.minute, self.second)?;
        match &self.fraction {
            Some(digits) => write!(f, ".{digits}"),
            None => Ok(()),
        }
    }
}

/// Reads `hh:mm:ss` with an optional fraction of any length.
impl FromStr for Time {
    type Err = InvalidLiteral;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidLiteral::new(TIME_KIND, s);
        let (clock, fraction) = match s.split_once('.') {
            Some((clock, fraction)) => (clock, Some(fraction)),
            None => (s, None),
        };
        if clock.len() != TIME_LEN || !has_separators(clock, b':', &TIME_SEPARATOR_POSITIONS) {
            return Err(invalid());
        }
        let [first, second] = TIME_SEPARATOR_POSITIONS;
        let hour = parse_fixed_digits(&clock[..first]).ok_or_else(invalid)?;
        let minute = parse_fixed_digits(&clock[first + 1..second]).ok_or_else(invalid)?;
        let second = parse_fixed_digits(&clock[second + 1..]).ok_or_else(invalid)?;
        let fields = (hour.try_into(), minute.try_into(), second.try_into());
        let (Ok(hour), Ok(minute), Ok(second)) = fields else {
            return Err(invalid());
        };
        Self::new(hour, minute, second, fraction).ok_or_else(invalid)
    }
}

// ========================================================================
// UtcOffset
// ========================================================================

impl UtcOffset {
    /// Minutes ahead of UTC; `-00:00` is UTC with the local offset unknown.
    fn minutes(self) -> i16 {
        match self {
            Self::Fixed(minutes) => minutes,
            Self::UnknownLocal | Self::Utc => 0,
        }
    }

    /// Rejects offsets of a full day or more.
    pub fn fixed(minutes: i16) -> Option<Self> {
        (minutes.unsigned_abs() <= MAX_OFFSET_MINUTES).then_some(Self::Fixed(minutes))
    }
}

impl Display for UtcOffset {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let minutes = match self {
            Self::Fixed(minutes) => *minutes,
            Self::UnknownLocal => return f.write_str(UNKNOWN_LOCAL_OFFSET),
            Self::Utc => return f.write_str(UTC_DESIGNATOR),
        };
        let sign = if minutes < 0 { '-' } else { '+' };
        let minutes = minutes.unsigned_abs();
        let minutes_per_hour = u16::from(MINUTES_IN_HOUR);
        write!(
            f,
            "{sign}{:02}:{:02}",
            minutes / minutes_per_hour,
            minutes % minutes_per_hour
        )
    }
}

/// Reads `Z`, `-00:00`, or `+hh:mm` / `-hh:mm`.
impl FromStr for UtcOffset {
    type Err = InvalidLiteral;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidLiteral::new(OFFSET_KIND, s);
        if s == UTC_DESIGNATOR {
            return Ok(Self::Utc);
        }
        if s == UNKNOWN_LOCAL_OFFSET {
            return Ok(Self::UnknownLocal);
        }
        let sign = match s.as_bytes().first() {
            Some(b'+') => 1,
            Some(b'-') => -1,
            Some(_) | None => return Err(invalid()),
        };
        if s.len() != OFFSET_LEN || !has_separators(s, b':', &[OFFSET_SEPARATOR_POSITION]) {
            return Err(invalid());
        }
        let hours = parse_fixed_digits(&s[1..OFFSET_SEPARATOR_POSITION]).ok_or_else(invalid)?;
        let minutes =
            parse_fixed_digits(&s[OFFSET_SEPARATOR_POSITION + 1..]).ok_or_else(invalid)?;
        if minutes >= u32::from(MINUTES_IN_HOUR) {
            return Err(invalid());
        }
        let total = hours * u32::from(MINUTES_IN_HOUR) + minutes;
        let total = i16::try_from(total).map_err(|_| invalid())?;
        Self::fixed(sign * total).ok_or_else(invalid)
    }
}

// ========================================================================
// Helpers
// ========================================================================

/// The fractional seconds of two times, by value: the shorter is padded
/// with zeros.
fn compare_fractions(lhs: &Time, rhs: &Time) -> Ordering {
    let lhs = lhs.fraction.as_deref().unwrap_or_default();
    let rhs = rhs.fraction.as_deref().unwrap_or_default();
    let width = lhs.len().max(rhs.len());
    let pad = |digits: &str| format!("{digits:0<width$}");
    pad(lhs).cmp(&pad(rhs))
}

fn has_separators(s: &str, separator: u8, positions: &[usize]) -> bool {
    positions
        .iter()
        .all(|&i| s.as_bytes().get(i) == Some(&separator))
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn parse_fixed_digits(s: &str) -> Option<u32> {
    if is_digits(s) { s.parse().ok() } else { None }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cmp_chronologically_orders_dates_times_and_instants() {
        let date = |s: &str| s.parse::<Date>().unwrap();
        let time = |s: &str| s.parse::<Time>().unwrap();
        let datetime = |s: &str| s.parse::<DateTime>().unwrap();
        assert_eq!(
            date("2026-01-31").cmp_chronologically(&date("2026-02-01")),
            Ordering::Less
        );
        assert_eq!(date("1970-01-01").days_since_epoch(), 0);
        assert_eq!(date("2000-03-01").days_since_epoch(), 11_017);
        assert_eq!(date("1969-12-31").days_since_epoch(), -1);
        assert_eq!(
            time("12:00:00.5").cmp_chronologically(&time("12:00:00.500")),
            Ordering::Equal
        );
        assert_eq!(
            time("12:00:00.49").cmp_chronologically(&time("12:00:00.5")),
            Ordering::Less
        );
        let instant = datetime("2026-01-01T10:00:00+02:00");
        assert_eq!(
            instant.cmp_chronologically(&datetime("2026-01-01T08:00:00Z")),
            Some(Ordering::Equal)
        );
        assert_eq!(
            instant.cmp_chronologically(&datetime("2025-12-31T23:59:59-09:00")),
            Some(Ordering::Less)
        );
        assert_eq!(
            instant.cmp_chronologically(&datetime("2026-01-01T10:00:00")),
            None
        );
    }

    #[test]
    fn test_date_new_applies_leap_year_rules() {
        assert!(Date::new(2024, 2, 29).is_some());
        assert!(Date::new(2026, 2, 29).is_none());
        assert!(Date::new(1900, 2, 29).is_none());
        assert!(Date::new(2000, 2, 29).is_some());
        assert!(Date::new(2026, 4, 31).is_none());
        assert!(Date::new(2026, 13, 1).is_none());
        assert!(Date::new(2026, 1, 0).is_none());
    }

    #[test]
    fn test_time_keeps_fraction_digits_as_written() {
        let millis: Time = "12:30:00.500".parse().unwrap();
        let picos: Time = "00:00:01.000000000007".parse().unwrap();
        assert_eq!(millis.to_string(), "12:30:00.500");
        assert_eq!(picos.to_string(), "00:00:01.000000000007");
        assert_ne!(millis, "12:30:00.5".parse::<Time>().unwrap());
        for invalid in [
            "12:30:00.",
            "12:30:00.5x",
            "24:00:00",
            "12:60:00",
            "12:30",
            "1:30:00",
        ] {
            assert!(
                invalid.parse::<Time>().is_err(),
                "`{invalid}` should be rejected"
            );
        }
    }

    #[test]
    fn test_utc_offset_keeps_each_zero_spelling() {
        assert_eq!("Z".parse(), Ok(UtcOffset::Utc));
        assert_eq!("+00:00".parse(), Ok(UtcOffset::Fixed(0)));
        assert_eq!("-00:00".parse(), Ok(UtcOffset::UnknownLocal));
        assert_eq!("-07:30".parse(), Ok(UtcOffset::Fixed(-450)));
        assert_eq!(UtcOffset::Fixed(0).to_string(), "+00:00");
        assert!(UtcOffset::fixed(24 * 60).is_none());
        assert!(UtcOffset::fixed(i16::MIN).is_none());
        for invalid in ["+7:00", "+07:60", "+0700", "07:00", "z"] {
            assert!(
                invalid.parse::<UtcOffset>().is_err(),
                "`{invalid}` should be rejected"
            );
        }
    }

    #[test]
    fn test_datetime_round_trips_as_written() {
        let cases = [
            "2026-11-28T12:30:00.500-07:30",
            "2026-11-28T12:30:00.123456789012Z",
            "2026-11-28T12:30:00+00:00",
            "2026-11-28T12:30:00-00:00",
            "2026-11-28T12:30:00",
        ];
        for text in cases {
            assert_eq!(text.parse::<DateTime>().unwrap().to_string(), text);
        }
        for invalid in [
            "2026-11-28 12:30:00",
            "2026-11-28T12:30:00+7:00",
            "2026-02-30T00:00:00",
        ] {
            assert!(
                invalid.parse::<DateTime>().is_err(),
                "`{invalid}` should be rejected"
            );
        }
    }
}
