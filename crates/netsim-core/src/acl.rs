//! Listas de control de acceso estándar y extendidas.
//!
//! - Las entradas se evalúan en orden; la primera que coincide decide. Al final hay un
//!   `deny any` implícito.
//! - Una interfaz que apunta a una ACL inexistente deja pasar todo, como en el hardware
//!   habitual.
//! - Se aplican al tráfico unicast que atraviesa o llega al router. Las difusiones y los
//!   grupos de los protocolos de enrutamiento no se filtran.
//! - Las ACL de salida no filtran lo que origina el propio router.

use std::net::Ipv4Addr;

use netsim_schema::{Acl, AclAction, AclKind, AclProtocol, PortMatch, PortOp};

use crate::addr::parse_ipv4;
use crate::packet::{Icmp, IpPayload, Ipv4};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AclRt {
    pub name: String,
    pub kind: AclKind,
    pub entries: Vec<EntryRt>,
    /// Coincidencias por entrada (y la última, el `deny` implícito).
    pub hits: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryRt {
    pub permit: bool,
    pub protocol: AclProtocol,
    pub src: (u32, u32),
    pub src_port: Option<PortMatch>,
    pub dst: (u32, u32),
    pub dst_port: Option<PortMatch>,
    pub icmp_type: Option<u8>,
    /// Texto para `show access-lists`.
    pub text: String,
}

/// Tipo ICMP por nombre.
pub fn icmp_type_code(name: &str) -> Option<u8> {
    match name {
        "echo" => Some(8),
        "echo-reply" => Some(0),
        "unreachable" => Some(3),
        "time-exceeded" => Some(11),
        _ => None,
    }
}

fn addr(a: &netsim_schema::AclAddress) -> (u32, u32) {
    let w = parse_ipv4(&a.wildcard).map_or(u32::MAX, u32::from);
    let ip = parse_ipv4(&a.address).map_or(0, u32::from);
    (ip & !w, w)
}

fn addr_text(a: (u32, u32)) -> String {
    match a.1 {
        u32::MAX => "any".to_owned(),
        0 => format!("host {}", Ipv4Addr::from(a.0)),
        w => format!("{} {}", Ipv4Addr::from(a.0), Ipv4Addr::from(w)),
    }
}

fn port_text(p: Option<&PortMatch>) -> String {
    let Some(p) = p else {
        return String::new();
    };
    match p.op {
        PortOp::Eq => format!(" eq {}", p.port),
        PortOp::Neq => format!(" neq {}", p.port),
        PortOp::Gt => format!(" gt {}", p.port),
        PortOp::Lt => format!(" lt {}", p.port),
        PortOp::Range => format!(" range {} {}", p.port, p.port_end.unwrap_or(p.port)),
    }
}

fn port_ok(m: Option<&PortMatch>, port: Option<u16>) -> bool {
    let Some(m) = m else {
        return true;
    };
    let Some(p) = port else {
        return false;
    };
    match m.op {
        PortOp::Eq => p == m.port,
        PortOp::Neq => p != m.port,
        PortOp::Gt => p > m.port,
        PortOp::Lt => p < m.port,
        PortOp::Range => p >= m.port && p <= m.port_end.unwrap_or(m.port),
    }
}

fn icmp_type_of(i: &Icmp) -> u8 {
    match i {
        Icmp::EchoRequest { .. } => 8,
        Icmp::EchoReply { .. } => 0,
        Icmp::DestUnreachable { .. } => 3,
        Icmp::TimeExceeded { .. } => 11,
    }
}

impl AclRt {
    pub fn from_schema(a: &Acl, prev: Option<&Self>) -> Self {
        let entries: Vec<EntryRt> = a
            .entries
            .iter()
            .map(|e| {
                let src = addr(&e.source);
                let dst = e.destination.as_ref().map_or((0, u32::MAX), addr);
                let icmp_type = e.icmp_type.as_deref().and_then(icmp_type_code);
                let action = match e.action {
                    AclAction::Permit => "permit",
                    AclAction::Deny => "deny",
                };
                let text = match a.kind {
                    AclKind::Standard => format!("{action} {}", addr_text(src)),
                    AclKind::Extended => {
                        let proto = match e.protocol {
                            AclProtocol::Ip => "ip",
                            AclProtocol::Icmp => "icmp",
                            AclProtocol::Tcp => "tcp",
                            AclProtocol::Udp => "udp",
                        };
                        let icmp = e.icmp_type.as_deref().map_or_default(|t| format!(" {t}"));
                        format!(
                            "{action} {proto} {}{} {}{}{icmp}",
                            addr_text(src),
                            port_text(e.source_port.as_ref()),
                            addr_text(dst),
                            port_text(e.destination_port.as_ref()),
                        )
                    }
                };
                EntryRt {
                    permit: e.action == AclAction::Permit,
                    protocol: match a.kind {
                        AclKind::Standard => AclProtocol::Ip,
                        AclKind::Extended => e.protocol,
                    },
                    src,
                    src_port: e.source_port.clone(),
                    dst,
                    dst_port: e.destination_port.clone(),
                    icmp_type,
                    text,
                }
            })
            .collect();
        let hits = match prev {
            Some(p) if p.entries == entries && p.kind == a.kind => p.hits.clone(),
            _ => vec![0; entries.len() + 1],
        };
        Self {
            name: a.name.clone(),
            kind: a.kind,
            entries,
            hits,
        }
    }

    /// Índice de la entrada que decide (`entries.len()` = `deny` implícito) y si permite.
    pub fn evaluate(&self, ip: &Ipv4) -> (usize, bool) {
        let src = u32::from(ip.src);
        let dst = u32::from(ip.dst);
        let (sport, dport) = match &ip.payload {
            IpPayload::Tcp(t) => (Some(t.src_port), Some(t.dst_port)),
            IpPayload::Udp(u) => (Some(u.src_port), Some(u.dst_port)),
            _ => (None, None),
        };
        for (i, e) in self.entries.iter().enumerate() {
            if src & !e.src.1 != e.src.0 || dst & !e.dst.1 != e.dst.0 {
                continue;
            }
            let proto = match (e.protocol, &ip.payload) {
                (AclProtocol::Ip, _)
                | (AclProtocol::Tcp, IpPayload::Tcp(_))
                | (AclProtocol::Udp, IpPayload::Udp(_)) => true,
                (AclProtocol::Icmp, IpPayload::Icmp(icmp)) => {
                    e.icmp_type.is_none_or(|t| t == icmp_type_of(icmp))
                }
                _ => false,
            };
            if !proto {
                continue;
            }
            if !port_ok(e.src_port.as_ref(), sport) || !port_ok(e.dst_port.as_ref(), dport) {
                continue;
            }
            return (i, e.permit);
        }
        (self.entries.len(), false)
    }
}
