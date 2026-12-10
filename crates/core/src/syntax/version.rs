//! Language versions, as a `#:darl 0.0` header names them: a major and a
//! minor number. A minor version only adds to the language, so a file
//! written for an older minor version means the same under a newer one.
//! The specification's patch number never changes the language, so a
//! header leaves it out.

use std::fmt::{self, Display, Formatter};
use std::str::FromStr;

// ========================================================================
// Constants
// ========================================================================

/// The newest version this implementation reads and writes.
pub const CURRENT_VERSION: LanguageVersion = LanguageVersion { major: 0, minor: 0 };

const SEPARATOR: char = '.';

// ========================================================================
// Data Structures
// ========================================================================

/// A Darl version as a header names it, such as `0.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LanguageVersion {
    pub major: u32,
    pub minor: u32,
}

// ========================================================================
// LanguageVersion
// ========================================================================

impl LanguageVersion {
    /// Whether a file written for this version can be read as `CURRENT_VERSION`.
    pub fn is_supported(self) -> bool {
        self.major == CURRENT_VERSION.major && self <= CURRENT_VERSION
    }
}

impl Display for LanguageVersion {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}{SEPARATOR}{}", self.major, self.minor)
    }
}

/// `major.minor`, each one or more digits.
impl FromStr for LanguageVersion {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (major, minor) = s.split_once(SEPARATOR).ok_or(())?;
        let number = |text: &str| -> Result<u32, ()> {
            if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
                return Err(());
            }
            text.parse().map_err(|_| ())
        };
        Ok(Self {
            major: number(major)?,
            minor: number(minor)?,
        })
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_language_version_reads_major_minor_and_checks_support() {
        let version: LanguageVersion = "0.0".parse().unwrap();
        assert_eq!(version, CURRENT_VERSION);
        assert_eq!(version.to_string(), "0.0");
        for invalid in ["", "1", "0.0.1", "a.b", "0.", ".1", "+0.1"] {
            assert!(invalid.parse::<LanguageVersion>().is_err(), "`{invalid}`");
        }
        assert!(!"0.1".parse::<LanguageVersion>().unwrap().is_supported());
        assert!(!"1.0".parse::<LanguageVersion>().unwrap().is_supported());
    }
}
