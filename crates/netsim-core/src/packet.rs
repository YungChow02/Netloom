//! Tramas y paquetes que circulan por la simulación.

use std::net::Ipv4Addr;

use serde::Serialize;

use crate::addr::MacAddr;

pub const ETHERTYPE_IPV4: u16 = 0x0800;
pub const ETHERTYPE_ARP: u16 = 0x0806;
pub const IPPROTO_ICMP: u8 = 1;
/// Bytes de datos de un eco ICMP, como el ping de escritorio habitual.
pub const ECHO_DATA_BYTES: u16 = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub src: MacAddr,
    pub dst: MacAddr,
    pub payload: L3,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum L3 {
    Arp(Arp),
    Ipv4(Ipv4),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArpOp {
    Request,
    Reply,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arp {
    pub op: ArpOp,
    pub sender_mac: MacAddr,
    pub sender_ip: Ipv4Addr,
    pub target_mac: MacAddr,
    pub target_ip: Ipv4Addr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ipv4 {
    pub src: Ipv4Addr,
    pub dst: Ipv4Addr,
    pub ttl: u8,
    pub id: u16,
    pub icmp: Icmp,
}

/// Datos mínimos del paquete original que viajan dentro de un error ICMP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quoted {
    pub src: Ipv4Addr,
    pub dst: Ipv4Addr,
    pub ident: u16,
    pub seq: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreachable {
    Net = 0,
    Host = 1,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Icmp {
    EchoRequest { ident: u16, seq: u16 },
    EchoReply { ident: u16, seq: u16 },
    DestUnreachable { code: Unreachable, quoted: Quoted },
    TimeExceeded { quoted: Quoted },
}

/// Protocolo visible en la línea de tiempo y en los filtros.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Arp,
    Icmp,
}

/// Una capa del inspector. Las claves de campo son estables: la UI las traduce.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Layer {
    pub osi: u8,
    pub name: &'static str,
    pub fields: Vec<(&'static str, String)>,
}

impl Frame {
    pub fn protocol(&self) -> Protocol {
        match self.payload {
            L3::Arp(_) => Protocol::Arp,
            L3::Ipv4(_) => Protocol::Icmp,
        }
    }

    pub fn ethertype(&self) -> u16 {
        match self.payload {
            L3::Arp(_) => ETHERTYPE_ARP,
            L3::Ipv4(_) => ETHERTYPE_IPV4,
        }
    }

    /// Tamaño en bytes en el cable (cabecera Ethernet + carga, mínimo 64).
    pub fn wire_len(&self) -> u16 {
        let payload = match &self.payload {
            L3::Arp(_) => 28,
            L3::Ipv4(ip) => 20 + ip.icmp.len(),
        };
        (14 + payload + 4).max(64)
    }

    /// Desglose por capas OSI para el inspector.
    pub fn layers(&self) -> Vec<Layer> {
        let mut out = vec![Layer {
            osi: 2,
            name: "Ethernet II",
            fields: vec![
                ("dstMac", self.dst.to_string()),
                ("srcMac", self.src.to_string()),
                ("etherType", format!("0x{:04x}", self.ethertype())),
                ("length", self.wire_len().to_string()),
            ],
        }];
        match &self.payload {
            L3::Arp(a) => out.push(Layer {
                osi: 3,
                name: "ARP",
                fields: vec![
                    (
                        "operation",
                        match a.op {
                            ArpOp::Request => "request".into(),
                            ArpOp::Reply => "reply".into(),
                        },
                    ),
                    ("senderMac", a.sender_mac.to_string()),
                    ("senderIp", a.sender_ip.to_string()),
                    ("targetMac", a.target_mac.to_string()),
                    ("targetIp", a.target_ip.to_string()),
                ],
            }),
            L3::Ipv4(ip) => {
                out.push(Layer {
                    osi: 3,
                    name: "IPv4",
                    fields: vec![
                        ("srcIp", ip.src.to_string()),
                        ("dstIp", ip.dst.to_string()),
                        ("ttl", ip.ttl.to_string()),
                        ("protocol", format!("{IPPROTO_ICMP} (ICMP)")),
                        ("id", ip.id.to_string()),
                    ],
                });
                out.push(ip.icmp.layer());
            }
        }
        out
    }
}

impl Icmp {
    fn len(&self) -> u16 {
        match self {
            Self::EchoRequest { .. } | Self::EchoReply { .. } => 8 + ECHO_DATA_BYTES,
            Self::DestUnreachable { .. } | Self::TimeExceeded { .. } => 8 + 28,
        }
    }

    pub fn type_code(&self) -> (u8, u8) {
        match self {
            Self::EchoReply { .. } => (0, 0),
            Self::DestUnreachable { code, .. } => (3, *code as u8),
            Self::EchoRequest { .. } => (8, 0),
            Self::TimeExceeded { .. } => (11, 0),
        }
    }

    fn layer(&self) -> Layer {
        let (t, c) = self.type_code();
        let kind = match self {
            Self::EchoRequest { .. } => "echo-request",
            Self::EchoReply { .. } => "echo-reply",
            Self::DestUnreachable { .. } => "dest-unreachable",
            Self::TimeExceeded { .. } => "time-exceeded",
        };
        let mut fields = vec![
            ("icmpType", format!("{t} ({kind})")),
            ("icmpCode", c.to_string()),
        ];
        match self {
            Self::EchoRequest { ident, seq } | Self::EchoReply { ident, seq } => {
                fields.push(("ident", ident.to_string()));
                fields.push(("seq", seq.to_string()));
            }
            Self::DestUnreachable { quoted, .. } | Self::TimeExceeded { quoted } => {
                fields.push(("quotedSrc", quoted.src.to_string()));
                fields.push(("quotedDst", quoted.dst.to_string()));
            }
        }
        Layer {
            osi: 3,
            name: "ICMP",
            fields,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Ipv4Addr {
        s.parse().expect("ip")
    }

    #[test]
    fn arp_layers() {
        let f = Frame {
            src: MacAddr([2, 0, 0, 0, 0, 1]),
            dst: MacAddr::BROADCAST,
            payload: L3::Arp(Arp {
                op: ArpOp::Request,
                sender_mac: MacAddr([2, 0, 0, 0, 0, 1]),
                sender_ip: ip("10.0.0.1"),
                target_mac: MacAddr::ZERO,
                target_ip: ip("10.0.0.2"),
            }),
        };
        assert_eq!(f.protocol(), Protocol::Arp);
        assert_eq!(f.wire_len(), 64);
        let l = f.layers();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].fields[2].1, "0x0806");
        assert_eq!(l[1].fields[0].1, "request");
    }

    #[test]
    fn icmp_layers_and_codes() {
        let echo = Frame {
            src: MacAddr::ZERO,
            dst: MacAddr::ZERO,
            payload: L3::Ipv4(Ipv4 {
                src: ip("1.1.1.1"),
                dst: ip("2.2.2.2"),
                ttl: 128,
                id: 7,
                icmp: Icmp::EchoRequest { ident: 1, seq: 2 },
            }),
        };
        assert_eq!(echo.protocol(), Protocol::Icmp);
        assert_eq!(echo.wire_len(), 14 + 20 + 40 + 4);
        let l = echo.layers();
        assert_eq!(l.len(), 3);
        assert_eq!(l[2].fields[0].1, "8 (echo-request)");
        let q = Quoted {
            src: ip("1.1.1.1"),
            dst: ip("2.2.2.2"),
            ident: 1,
            seq: 2,
        };
        assert_eq!(
            Icmp::DestUnreachable {
                code: Unreachable::Host,
                quoted: q
            }
            .type_code(),
            (3, 1)
        );
        assert_eq!(Icmp::TimeExceeded { quoted: q }.type_code(), (11, 0));
        assert_eq!(Icmp::EchoReply { ident: 0, seq: 0 }.type_code(), (0, 0));
        let te = Icmp::TimeExceeded { quoted: q }.layer();
        assert_eq!(te.fields[2].1, "1.1.1.1");
    }
}
