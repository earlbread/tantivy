use std::net::{AddrParseError, IpAddr, Ipv4Addr, Ipv6Addr};
use std::ops::BitOr;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use super::flags::{FastFlag, IndexedFlag, SchemaFlagList, StoredFlag};

/// Trait to convert into an Ipv6Addr.
pub trait IntoIpv6Addr {
    /// Consumes the object and returns an Ipv6Addr.
    fn into_ipv6_addr(self) -> Ipv6Addr;
}

impl IntoIpv6Addr for IpAddr {
    fn into_ipv6_addr(self) -> Ipv6Addr {
        match self {
            IpAddr::V4(addr) => addr.to_ipv6_mapped(),
            IpAddr::V6(addr) => addr,
        }
    }
}

/// Define how an ip field should be handled by tantivy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct IpAddrOptions {
    fast: bool,
    stored: bool,
    indexed: bool,
    fieldnorms: bool,
}

impl IpAddrOptions {
    /// Returns true iff the value is a fast field.
    #[inline]
    pub fn is_fast(&self) -> bool {
        self.fast
    }

    /// Returns `true` if the ip address should be stored in the doc store.
    #[inline]
    pub fn is_stored(&self) -> bool {
        self.stored
    }

    /// Returns true iff the value is indexed and therefore searchable.
    #[inline]
    pub fn is_indexed(&self) -> bool {
        self.indexed
    }

    /// Returns true if and only if the value is normed.
    #[inline]
    pub fn fieldnorms(&self) -> bool {
        self.fieldnorms
    }

    /// Set the field as normed.
    ///
    /// Setting an integer as normed will generate
    /// the fieldnorm data for it.
    #[must_use]
    pub fn set_fieldnorms(mut self) -> Self {
        self.fieldnorms = true;
        self
    }

    /// Sets the field as stored
    #[must_use]
    pub fn set_stored(mut self) -> Self {
        self.stored = true;
        self
    }

    /// Set the field as indexed.
    ///
    /// Setting an ip address as indexed will generate
    /// a posting list for each value taken by the ip address.
    /// Ips are normalized to IpV6.
    ///
    /// This is required for the field to be searchable.
    #[must_use]
    pub fn set_indexed(mut self) -> Self {
        self.indexed = true;
        self
    }

    /// Set the field as a fast field.
    ///
    /// Fast fields are designed for random access.
    #[must_use]
    pub fn set_fast(mut self) -> Self {
        self.fast = true;
        self
    }
}

impl From<()> for IpAddrOptions {
    fn from(_: ()) -> IpAddrOptions {
        IpAddrOptions::default()
    }
}

impl From<FastFlag> for IpAddrOptions {
    fn from(_: FastFlag) -> Self {
        IpAddrOptions {
            fieldnorms: false,
            indexed: false,
            stored: false,
            fast: true,
        }
    }
}

impl From<StoredFlag> for IpAddrOptions {
    fn from(_: StoredFlag) -> Self {
        IpAddrOptions {
            fieldnorms: false,
            indexed: false,
            stored: true,
            fast: false,
        }
    }
}

impl From<IndexedFlag> for IpAddrOptions {
    fn from(_: IndexedFlag) -> Self {
        IpAddrOptions {
            fieldnorms: true,
            indexed: true,
            stored: false,
            fast: false,
        }
    }
}

impl<T: Into<IpAddrOptions>> BitOr<T> for IpAddrOptions {
    type Output = IpAddrOptions;

    fn bitor(self, other: T) -> IpAddrOptions {
        let other = other.into();
        IpAddrOptions {
            fieldnorms: self.fieldnorms | other.fieldnorms,
            indexed: self.indexed | other.indexed,
            stored: self.stored | other.stored,
            fast: self.fast | other.fast,
        }
    }
}

impl<Head, Tail> From<SchemaFlagList<Head, Tail>> for IpAddrOptions
where
    Head: Clone,
    Tail: Clone,
    Self: BitOr<Output = Self> + From<Head> + From<Tail>,
{
    fn from(head_tail: SchemaFlagList<Head, Tail>) -> Self {
        Self::from(head_tail.head) | Self::from(head_tail.tail)
    }
}

/// Error type for IP pattern parsing
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IpPatternError {
    /// Invalid CIDR notation
    InvalidCidr(String),
    /// Invalid wildcard pattern
    InvalidWildcard(String),
    /// Invalid IP address format
    InvalidIpAddr(AddrParseError),
    /// Invalid prefix length
    InvalidPrefixLength(String),
}

impl std::fmt::Display for IpPatternError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IpPatternError::InvalidCidr(msg) => write!(f, "Invalid CIDR notation: {}", msg),
            IpPatternError::InvalidWildcard(msg) => write!(f, "Invalid wildcard pattern: {}", msg),
            IpPatternError::InvalidIpAddr(e) => write!(f, "Invalid IP address: {}", e),
            IpPatternError::InvalidPrefixLength(msg) => {
                write!(f, "Invalid prefix length: {}", msg)
            }
        }
    }
}

impl std::error::Error for IpPatternError {}

impl From<AddrParseError> for IpPatternError {
    fn from(e: AddrParseError) -> Self {
        IpPatternError::InvalidIpAddr(e)
    }
}

/// Parse a CIDR notation string and return the start and end IP addresses.
///
/// # Examples
/// ```
/// use tantivy::schema::ip_options::parse_cidr;
/// let (start, end) = parse_cidr("192.168.1.0/24").unwrap();
/// ```
pub fn parse_cidr(cidr: &str) -> Result<(Ipv6Addr, Ipv6Addr), IpPatternError> {
    let parts: Vec<&str> = cidr.split('/').collect();
    if parts.len() != 2 {
        return Err(IpPatternError::InvalidCidr(
            "CIDR notation must contain exactly one '/'".to_string(),
        ));
    }

    let ip_str = parts[0];
    let prefix_len_str = parts[1];

    let prefix_len: u32 = prefix_len_str.parse().map_err(|_| {
        IpPatternError::InvalidPrefixLength(format!("Cannot parse '{}' as number", prefix_len_str))
    })?;

    let ip = IpAddr::from_str(ip_str)?;

    match ip {
        IpAddr::V4(ipv4) => {
            if prefix_len > 32 {
                return Err(IpPatternError::InvalidPrefixLength(
                    "IPv4 prefix length must be <= 32".to_string(),
                ));
            }
            let (start, end) = ipv4_cidr_to_range(ipv4, prefix_len as u8);
            Ok((start.to_ipv6_mapped(), end.to_ipv6_mapped()))
        }
        IpAddr::V6(ipv6) => {
            if prefix_len > 128 {
                return Err(IpPatternError::InvalidPrefixLength(
                    "IPv6 prefix length must be <= 128".to_string(),
                ));
            }
            let (start, end) = ipv6_cidr_to_range(ipv6, prefix_len as u8);
            Ok((start, end))
        }
    }
}

/// Parse an IP wildcard pattern and return the start and end IP addresses.
///
/// # Examples
/// ```
/// use tantivy::schema::ip_options::parse_ip_wildcard;
/// let (start, end) = parse_ip_wildcard("192.168.1.*").unwrap();
/// ```
pub fn parse_ip_wildcard(pattern: &str) -> Result<(Ipv6Addr, Ipv6Addr), IpPatternError> {
    // Check if it looks like IPv4 or IPv6
    if pattern.contains('.') {
        parse_ipv4_wildcard(pattern)
    } else if pattern.contains(':') {
        parse_ipv6_wildcard(pattern)
    } else {
        Err(IpPatternError::InvalidWildcard(
            "Pattern must contain '.' (IPv4) or ':' (IPv6)".to_string(),
        ))
    }
}

fn parse_ipv4_wildcard(pattern: &str) -> Result<(Ipv6Addr, Ipv6Addr), IpPatternError> {
    let parts: Vec<&str> = pattern.split('.').collect();
    if parts.len() != 4 {
        return Err(IpPatternError::InvalidWildcard(
            "IPv4 wildcard must have exactly 4 octets".to_string(),
        ));
    }

    let mut start_octets = [0u8; 4];
    let mut end_octets = [0u8; 4];

    for (i, part) in parts.iter().enumerate() {
        if *part == "*" {
            start_octets[i] = 0;
            end_octets[i] = 255;
        } else {
            let octet: u8 = part.parse().map_err(|_| {
                IpPatternError::InvalidWildcard(format!("Invalid octet: {}", part))
            })?;
            start_octets[i] = octet;
            end_octets[i] = octet;
        }
    }

    let start = Ipv4Addr::new(start_octets[0], start_octets[1], start_octets[2], start_octets[3]);
    let end = Ipv4Addr::new(end_octets[0], end_octets[1], end_octets[2], end_octets[3]);

    Ok((start.to_ipv6_mapped(), end.to_ipv6_mapped()))
}

fn parse_ipv6_wildcard(pattern: &str) -> Result<(Ipv6Addr, Ipv6Addr), IpPatternError> {
    // For IPv6 wildcards, we replace * with 0 for start and ffff for end
    // This is a simplified implementation
    let start_pattern = pattern.replace('*', "0");
    let end_pattern = pattern.replace('*', "ffff");

    let start = Ipv6Addr::from_str(&start_pattern).map_err(|e| {
        IpPatternError::InvalidWildcard(format!("Cannot parse IPv6 wildcard start: {}", e))
    })?;

    let end = Ipv6Addr::from_str(&end_pattern).map_err(|e| {
        IpPatternError::InvalidWildcard(format!("Cannot parse IPv6 wildcard end: {}", e))
    })?;

    Ok((start, end))
}

fn ipv4_cidr_to_range(ip: Ipv4Addr, prefix_len: u8) -> (Ipv4Addr, Ipv4Addr) {
    let ip_u32 = u32::from(ip);
    let mask = if prefix_len == 0 {
        0u32
    } else {
        !0u32 << (32 - prefix_len)
    };

    let network = ip_u32 & mask;
    let broadcast = network | !mask;

    (Ipv4Addr::from(network), Ipv4Addr::from(broadcast))
}

fn ipv6_cidr_to_range(ip: Ipv6Addr, prefix_len: u8) -> (Ipv6Addr, Ipv6Addr) {
    let ip_u128 = u128::from(ip);
    let mask = if prefix_len == 0 {
        0u128
    } else {
        !0u128 << (128 - prefix_len)
    };

    let network = ip_u128 & mask;
    let broadcast = network | !mask;

    (Ipv6Addr::from(network), Ipv6Addr::from(broadcast))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_cidr_ipv4() {
        let (start, end) = parse_cidr("192.168.1.0/24").unwrap();
        assert_eq!(start, Ipv4Addr::new(192, 168, 1, 0).to_ipv6_mapped());
        assert_eq!(end, Ipv4Addr::new(192, 168, 1, 255).to_ipv6_mapped());
    }

    #[test]
    fn test_parse_cidr_ipv4_slash_16() {
        let (start, end) = parse_cidr("172.16.0.0/16").unwrap();
        assert_eq!(start, Ipv4Addr::new(172, 16, 0, 0).to_ipv6_mapped());
        assert_eq!(end, Ipv4Addr::new(172, 16, 255, 255).to_ipv6_mapped());
    }

    #[test]
    fn test_parse_cidr_ipv4_slash_8() {
        let (start, end) = parse_cidr("10.0.0.0/8").unwrap();
        assert_eq!(start, Ipv4Addr::new(10, 0, 0, 0).to_ipv6_mapped());
        assert_eq!(end, Ipv4Addr::new(10, 255, 255, 255).to_ipv6_mapped());
    }

    #[test]
    fn test_parse_cidr_ipv6() {
        let (start, end) = parse_cidr("2001:db8::/32").unwrap();
        assert_eq!(start, Ipv6Addr::from_str("2001:db8::").unwrap());
        assert_eq!(
            end,
            Ipv6Addr::from_str("2001:db8:ffff:ffff:ffff:ffff:ffff:ffff").unwrap()
        );
    }

    #[test]
    fn test_parse_wildcard_ipv4_single() {
        let (start, end) = parse_ip_wildcard("192.168.1.*").unwrap();
        assert_eq!(start, Ipv4Addr::new(192, 168, 1, 0).to_ipv6_mapped());
        assert_eq!(end, Ipv4Addr::new(192, 168, 1, 255).to_ipv6_mapped());
    }

    #[test]
    fn test_parse_wildcard_ipv4_double() {
        let (start, end) = parse_ip_wildcard("192.168.*.*").unwrap();
        assert_eq!(start, Ipv4Addr::new(192, 168, 0, 0).to_ipv6_mapped());
        assert_eq!(end, Ipv4Addr::new(192, 168, 255, 255).to_ipv6_mapped());
    }

    #[test]
    fn test_parse_wildcard_ipv4_all() {
        let (start, end) = parse_ip_wildcard("10.*.*.*").unwrap();
        assert_eq!(start, Ipv4Addr::new(10, 0, 0, 0).to_ipv6_mapped());
        assert_eq!(end, Ipv4Addr::new(10, 255, 255, 255).to_ipv6_mapped());
    }

    #[test]
    fn test_parse_wildcard_ipv6() {
        let (start, end) = parse_ip_wildcard("2001:db8:*::*").unwrap();
        assert_eq!(start, Ipv6Addr::from_str("2001:db8:0::0").unwrap());
        assert_eq!(end, Ipv6Addr::from_str("2001:db8:ffff::ffff").unwrap());
    }

    #[test]
    fn test_invalid_cidr_no_slash() {
        let result = parse_cidr("192.168.1.0");
        assert!(result.is_err());
    }

    #[test]
    fn test_invalid_cidr_prefix_too_large() {
        let result = parse_cidr("192.168.1.0/33");
        assert!(result.is_err());
    }

    #[test]
    fn test_invalid_wildcard_wrong_octets() {
        let result = parse_ip_wildcard("192.168.1");
        assert!(result.is_err());
    }
}
