//! Network address ranges in CIDR notation.

use std::fmt::{self, Display, Formatter};
use std::net::IpAddr;
use std::str::FromStr;

use super::error::InvalidLiteral;

// ========================================================================
// Constants
// ========================================================================

const MAX_IPV4_PREFIX: u8 = 32;
const MAX_IPV6_PREFIX: u8 = 128;
const CIDR_KIND: &str = "CIDR";

// ========================================================================
// Data Structures
// ========================================================================

/// An address with a prefix length valid for its address family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    addr: IpAddr,
    prefix: u8,
}

// ========================================================================
// Cidr
// ========================================================================

impl Cidr {
    /// Rejects prefixes longer than the address family allows.
    pub fn new(addr: IpAddr, prefix: u8) -> Option<Self> {
        let max_prefix = match addr {
            IpAddr::V4(_) => MAX_IPV4_PREFIX,
            IpAddr::V6(_) => MAX_IPV6_PREFIX,
        };
        (prefix <= max_prefix).then_some(Self { addr, prefix })
    }

    /// Whether the base address is IPv6.
    pub fn is_ipv6(&self) -> bool {
        self.addr.is_ipv6()
    }
}

impl Display for Cidr {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.addr, self.prefix)
    }
}

/// Reads `<address>/<prefix>`; the prefix is plain digits.
impl FromStr for Cidr {
    type Err = InvalidLiteral;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidLiteral::new(CIDR_KIND, s);
        let (addr, prefix) = s.split_once('/').ok_or_else(invalid)?;
        let is_digits = !prefix.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit());
        if !is_digits {
            return Err(invalid());
        }
        let addr = addr.parse().map_err(|_| invalid())?;
        let prefix = prefix.parse().map_err(|_| invalid())?;
        Self::new(addr, prefix).ok_or_else(invalid)
    }
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cidr_rejects_prefix_past_family_width() {
        assert!("10.0.0.0/32".parse::<Cidr>().is_ok());
        assert!("10.0.0.0/33".parse::<Cidr>().is_err());
        assert!("fd00::/128".parse::<Cidr>().is_ok());
        assert!("fd00::/129".parse::<Cidr>().is_err());
        for invalid in ["10.0.0.0", "10.0.0.0/", "10.0.0.0/+8", "10.0.0/8", "/8"] {
            assert!(
                invalid.parse::<Cidr>().is_err(),
                "`{invalid}` should be rejected"
            );
        }
    }
}
