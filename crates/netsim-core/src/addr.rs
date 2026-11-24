//! Direcciones MAC e IPv4, prefijos y máscaras.

use std::fmt;
use std::net::Ipv4Addr;
use std::str::FromStr;

use serde::{Serialize, Serializer};

/// Dirección MAC de 48 bits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct MacAddr(pub [u8; 6]);

impl MacAddr {
    pub const BROADCAST: Self = Self([0xff; 6]);
    pub const ZERO: Self = Self([0; 6]);

    pub fn is_broadcast(self) -> bool {
        self == Self::BROADCAST
    }

    /// Bit de grupo: difusión y multidifusión.
    pub fn is_multicast(self) -> bool {
        self.0[0] & 1 == 1
    }

    /// MAC de multidifusión IPv4 (01:00:5e + 23 bits bajos de la IP).
    pub fn for_multicast(ip: std::net::Ipv4Addr) -> Self {
        let o = ip.octets();
        Self([0x01, 0x00, 0x5e, o[1] & 0x7f, o[2], o[3]])
    }

    /// Acepta `aa:bb:cc:dd:ee:ff`, `aa-bb-cc-dd-ee-ff` y `aabb.ccdd.eeff`.
    pub fn parse(s: &str) -> Option<Self> {
        let hex: String = s.chars().filter(char::is_ascii_hexdigit).collect();
        let seps = s.chars().filter(|c| !c.is_ascii_hexdigit()).count();
        if hex.len() != 12 || !(seps == 5 || seps == 2 || seps == 0) {
            return None;
        }
        let mut out = [0u8; 6];
        for (i, b) in out.iter_mut().enumerate() {
            *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self(out))
    }
}

impl fmt::Display for MacAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let m = self.0;
        write!(
            f,
            "{:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            m[0], m[1], m[2], m[3], m[4], m[5]
        )
    }
}

impl fmt::Debug for MacAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl Serialize for MacAddr {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// IPv4 estricta: cuatro octetos decimales sin ceros a la izquierda.
pub fn parse_ipv4(s: &str) -> Option<Ipv4Addr> {
    Ipv4Addr::from_str(s.trim()).ok()
}

/// Longitud de prefijo de una máscara contigua (`255.255.255.0` → 24).
pub fn mask_to_len(mask: Ipv4Addr) -> Option<u8> {
    let m = u32::from(mask);
    let len = m.leading_ones();
    // Contigua si, tras los unos, todo son ceros.
    if m.checked_shl(len).unwrap_or(0) == 0 {
        u8::try_from(len).ok()
    } else {
        None
    }
}

pub fn len_to_mask(len: u8) -> Ipv4Addr {
    let len = u32::from(len.min(32));
    Ipv4Addr::from(u32::MAX.checked_shl(32 - len).unwrap_or(0))
}

/// Red IPv4 normalizada (los bits de host a cero).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Prefix {
    pub network: Ipv4Addr,
    pub len: u8,
}

impl Prefix {
    pub fn new(addr: Ipv4Addr, len: u8) -> Self {
        let len = len.min(32);
        let mask = u32::from(len_to_mask(len));
        Self {
            network: Ipv4Addr::from(u32::from(addr) & mask),
            len,
        }
    }

    pub fn contains(self, ip: Ipv4Addr) -> bool {
        let mask = u32::from(len_to_mask(self.len));
        u32::from(ip) & mask == u32::from(self.network)
    }

    pub fn mask(self) -> Ipv4Addr {
        len_to_mask(self.len)
    }

    /// Dirección de difusión dirigida de la red.
    pub fn broadcast(self) -> Ipv4Addr {
        Ipv4Addr::from(u32::from(self.network) | !u32::from(self.mask()))
    }

    /// Hosts utilizables, en orden (sin red ni difusión salvo en /31 y /32).
    pub fn hosts(self) -> impl Iterator<Item = Ipv4Addr> {
        let net = u32::from(self.network);
        let bcast = u32::from(self.broadcast());
        let (first, last) = if self.len >= 31 {
            (net, bcast)
        } else {
            (net + 1, bcast - 1)
        };
        (first..=last).map(Ipv4Addr::from)
    }

    /// `10.0.0.0/8`.
    pub fn parse_cidr(s: &str) -> Option<Self> {
        let (a, l) = s.trim().split_once('/')?;
        let len: u8 = l.parse().ok().filter(|l| *l <= 32)?;
        Some(Self::new(parse_ipv4(a)?, len))
    }
}

impl fmt::Display for Prefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.network, self.len)
    }
}

/// Dirección de una interfaz: IP de host más longitud de prefijo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct IfaceAddr {
    pub ip: Ipv4Addr,
    pub len: u8,
}

impl IfaceAddr {
    pub fn prefix(self) -> Prefix {
        Prefix::new(self.ip, self.len)
    }

    /// Para prefijos de /30 o menos, la dirección de red y la de difusión no son hosts.
    pub fn is_valid_host(self) -> bool {
        if self.len > 30 {
            return self.len == 31;
        }
        let p = self.prefix();
        let host_bits = !u32::from(p.mask());
        let ip = u32::from(self.ip);
        let net = u32::from(p.network);
        ip != net && ip != (net | host_bits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn mac_parse_and_display() {
        let m = MacAddr::parse("02:00:5E:10:00:0a").expect("mac");
        assert_eq!(m.to_string(), "02:00:5e:10:00:0a");
        assert_eq!(MacAddr::parse("0200.5e10.000a"), Some(m));
        assert_eq!(MacAddr::parse("02-00-5e-10-00-0a"), Some(m));
        assert_eq!(MacAddr::parse("02:00:5e:10:00"), None);
        assert_eq!(MacAddr::parse("zz:00:5e:10:00:0a"), None);
        assert!(MacAddr::BROADCAST.is_broadcast());
        assert_eq!(
            serde_json::to_string(&m).expect("json"),
            "\"02:00:5e:10:00:0a\""
        );
        assert_eq!(format!("{m:?}"), "02:00:5e:10:00:0a");
    }

    #[test]
    fn masks() {
        let m = |s| parse_ipv4(s).expect("ip");
        assert_eq!(mask_to_len(m("255.255.255.0")), Some(24));
        assert_eq!(mask_to_len(m("255.255.255.255")), Some(32));
        assert_eq!(mask_to_len(m("0.0.0.0")), Some(0));
        assert_eq!(mask_to_len(m("255.0.255.0")), None);
        assert_eq!(len_to_mask(20), m("255.255.240.0"));
        assert_eq!(len_to_mask(0), m("0.0.0.0"));
        assert_eq!(parse_ipv4("10.0.0.256"), None);
    }

    #[test]
    fn prefixes() {
        let p = Prefix::parse_cidr("192.168.1.77/24").expect("p");
        assert_eq!(p.to_string(), "192.168.1.0/24");
        assert!(p.contains(parse_ipv4("192.168.1.200").expect("ip")));
        assert!(!p.contains(parse_ipv4("192.168.2.1").expect("ip")));
        assert!(
            Prefix::parse_cidr("0.0.0.0/0")
                .expect("p")
                .contains(Ipv4Addr::BROADCAST)
        );
        assert_eq!(Prefix::parse_cidr("1.2.3.4/33"), None);
        assert_eq!(Prefix::parse_cidr("1.2.3.4"), None);
        assert_eq!(p.mask(), parse_ipv4("255.255.255.0").expect("ip"));
    }

    #[test]
    fn host_validity() {
        let a = |s: &str, len| IfaceAddr {
            ip: parse_ipv4(s).expect("ip"),
            len,
        };
        assert!(a("10.0.0.1", 24).is_valid_host());
        assert!(!a("10.0.0.0", 24).is_valid_host());
        assert!(!a("10.0.0.255", 24).is_valid_host());
        assert!(a("10.0.0.0", 31).is_valid_host());
        assert!(!a("10.0.0.1", 32).is_valid_host());
    }

    proptest! {
        #[test]
        fn mask_roundtrip(len in 0u8..=32) {
            prop_assert_eq!(mask_to_len(len_to_mask(len)), Some(len));
        }

        #[test]
        fn prefix_contains_its_addresses(ip: u32, len in 0u8..=32) {
            let ip = Ipv4Addr::from(ip);
            prop_assert!(Prefix::new(ip, len).contains(ip));
        }

        #[test]
        fn mac_display_roundtrip(bytes: [u8; 6]) {
            let m = MacAddr(bytes);
            prop_assert_eq!(MacAddr::parse(&m.to_string()), Some(m));
        }
    }
}
