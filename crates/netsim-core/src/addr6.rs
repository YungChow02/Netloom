//! Direcciones y prefijos IPv6: EUI-64, enlace local, multidifusión de nodo solicitado.

use std::fmt;
use std::net::Ipv6Addr;
use std::str::FromStr;

use crate::addr::{MacAddr, Prefix};

/// Todos los nodos del enlace.
pub const ALL_NODES: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 1);
/// Todos los routers del enlace.
pub const ALL_ROUTERS: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 2);
/// Todos los routers OSPFv3.
pub const ALL_OSPF6: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 5);

/// IPv6 en cualquiera de sus formas textuales (sin longitud de prefijo).
pub fn parse_ipv6(s: &str) -> Option<Ipv6Addr> {
    Ipv6Addr::from_str(s.trim()).ok()
}

pub fn is_link_local(ip: Ipv6Addr) -> bool {
    ip.segments()[0] & 0xffc0 == 0xfe80
}

/// Identificador de interfaz EUI-64: la MAC con `ff:fe` en medio y el bit U/L invertido.
pub fn interface_id(mac: MacAddr) -> [u8; 8] {
    let m = mac.0;
    [m[0] ^ 0x02, m[1], m[2], 0xff, 0xfe, m[3], m[4], m[5]]
}

/// Los 64 bits altos de `prefix` con el identificador EUI-64 de `mac`.
pub fn eui64(prefix: Ipv6Addr, mac: MacAddr) -> Ipv6Addr {
    let mut o = prefix.octets();
    o[8..].copy_from_slice(&interface_id(mac));
    Ipv6Addr::from(o)
}

/// Dirección de enlace local (`fe80::/64` + EUI-64).
pub fn link_local(mac: MacAddr) -> Ipv6Addr {
    eui64(Ipv6Addr::new(0xfe80, 0, 0, 0, 0, 0, 0, 0), mac)
}

/// Grupo de nodo solicitado: `ff02::1:ff` + los 24 bits bajos.
pub fn solicited_node(ip: Ipv6Addr) -> Ipv6Addr {
    let o = ip.octets();
    Ipv6Addr::from([
        0xff, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01, 0xff, o[13], o[14], o[15],
    ])
}

/// MAC de multidifusión IPv6 (`33:33` + los 32 bits bajos).
pub fn multicast_mac(ip: Ipv6Addr) -> MacAddr {
    let o = ip.octets();
    MacAddr([0x33, 0x33, o[12], o[13], o[14], o[15]])
}

fn mask(len: u8) -> u128 {
    let len = u32::from(len.min(128));
    u128::MAX.checked_shl(128 - len).unwrap_or(0)
}

/// Red IPv6 normalizada.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Prefix6 {
    pub network: Ipv6Addr,
    pub len: u8,
}

impl Prefix6 {
    pub fn new(addr: Ipv6Addr, len: u8) -> Self {
        let len = len.min(128);
        Self {
            network: Ipv6Addr::from(u128::from(addr) & mask(len)),
            len,
        }
    }

    pub fn contains(self, ip: Ipv6Addr) -> bool {
        u128::from(ip) & mask(self.len) == u128::from(self.network)
    }

    /// `2001:db8::/32`.
    pub fn parse_cidr(s: &str) -> Option<Self> {
        let (a, l) = s.trim().split_once('/')?;
        let len: u8 = l.parse().ok().filter(|l| *l <= 128)?;
        Some(Self::new(parse_ipv6(a)?, len))
    }
}

impl fmt::Display for Prefix6 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.network, self.len)
    }
}

/// Origen de una dirección IPv6 de interfaz.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin6 {
    LinkLocal,
    Manual,
    Eui64,
    Slaac,
}

impl Origin6 {
    pub fn name(self) -> &'static str {
        match self {
            Self::LinkLocal => "link-local",
            Self::Manual => "manual",
            Self::Eui64 => "eui-64",
            Self::Slaac => "slaac",
        }
    }
}

/// Dirección IPv6 de una interfaz.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Iface6 {
    pub ip: Ipv6Addr,
    pub len: u8,
    pub origin: Origin6,
}

impl Iface6 {
    pub fn prefix(self) -> Prefix6 {
        Prefix6::new(self.ip, self.len)
    }
}

/// Prefijo de cualquier familia, para el estado de enlace compartido por OSPFv2 y OSPFv3.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum NetPrefix {
    V4(Prefix),
    V6(Prefix6),
}

impl fmt::Display for NetPrefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::V4(p) => p.fmt(f),
            Self::V6(p) => p.fmt(f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eui64_and_link_local() {
        let mac = MacAddr::parse("02:00:5e:10:00:0a").expect("mac");
        assert_eq!(link_local(mac).to_string(), "fe80::5eff:fe10:a");
        let p = parse_ipv6("2001:db8:1::").expect("ip");
        assert_eq!(eui64(p, mac).to_string(), "2001:db8:1::5eff:fe10:a");
        assert!(is_link_local(link_local(mac)));
        assert!(!is_link_local(p));
    }

    #[test]
    fn multicast_groups() {
        let ip = parse_ipv6("2001:db8::1:2:3").expect("ip");
        assert_eq!(solicited_node(ip).to_string(), "ff02::1:ff02:3");
        assert_eq!(multicast_mac(ALL_NODES).to_string(), "33:33:00:00:00:01");
        assert!(multicast_mac(ALL_NODES).is_multicast());
    }

    #[test]
    fn prefixes() {
        let p = Prefix6::parse_cidr("2001:db8:1::77/64").expect("p");
        assert_eq!(p.to_string(), "2001:db8:1::/64");
        assert!(p.contains(parse_ipv6("2001:db8:1::1").expect("ip")));
        assert!(!p.contains(parse_ipv6("2001:db8:2::1").expect("ip")));
        assert!(Prefix6::parse_cidr("::/0").expect("p").contains(ALL_NODES));
        assert_eq!(Prefix6::parse_cidr("::1/129"), None);
        assert_eq!(Prefix6::parse_cidr("::1"), None);
        assert_eq!(parse_ipv6("2001:db8::/64"), None);
        assert_eq!(NetPrefix::V6(p).to_string(), "2001:db8:1::/64");
    }
}
