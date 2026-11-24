//! NAT de origen: estática (con o sin puertos), dinámica con pool y PAT (`overload`)
//! sobre un pool o la IP de una interfaz.
//!
//! - De dentro a fuera se traduce el origen después de enrutar; de fuera a dentro, el
//!   destino antes de enrutar.
//! - En PAT, el "puerto" de un eco ICMP es su identificador.
//! - El router responde a ARP en la interfaz exterior por las direcciones globales.
//! - Las traducciones dinámicas caducan: ICMP a los 60 s, UDP a los 300 s, TCP y sin
//!   puertos a las 24 h.

use std::net::Ipv4Addr;

use netsim_schema::{DeviceConfig, NatProtocol};

use crate::SimTime;
use crate::addr::parse_ipv4;
use crate::api::{Direction, NatRow};
use crate::core::Core;
use crate::packet::{Frame, Icmp, IpPayload, Ipv4};

const PAT_FIRST_PORT: u16 = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Proto {
    Icmp,
    Tcp,
    Udp,
}

impl Proto {
    fn name(self) -> &'static str {
        match self {
            Self::Icmp => "icmp",
            Self::Tcp => "tcp",
            Self::Udp => "udp",
        }
    }

    fn timeout(self) -> SimTime {
        match self {
            Self::Icmp => SimTime::from_secs(60),
            Self::Udp => SimTime::from_secs(300),
            Self::Tcp => SimTime::from_secs(86_400),
        }
    }
}

/// Una traducción. Sin `proto` es de dirección a dirección (estática o dinámica sin PAT).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NatEntry {
    pub proto: Option<Proto>,
    pub local: (Ipv4Addr, Option<u16>),
    pub global: (Ipv4Addr, Option<u16>),
    /// Último destino exterior visto (solo informativo).
    pub outside: Option<(Ipv4Addr, Option<u16>)>,
    pub fixed: bool,
    pub last: SimTime,
}

#[derive(Clone, Debug)]
pub struct DynamicRt {
    pub acl: String,
    pub pool: Option<String>,
    pub iface: Option<String>,
    pub overload: bool,
}

#[derive(Clone, Debug)]
pub struct NatRt {
    pub pools: Vec<(String, Ipv4Addr, Ipv4Addr)>,
    pub dynamics: Vec<DynamicRt>,
    pub table: Vec<NatEntry>,
}

impl NatRt {
    pub fn from_config(cfg: &DeviceConfig, prev: Option<Self>) -> Option<Self> {
        let n = &cfg.nat;
        if n.statics.is_empty() && n.dynamics.is_empty() {
            return None;
        }
        let mut table: Vec<NatEntry> = n
            .statics
            .iter()
            .filter_map(|s| {
                let local = parse_ipv4(&s.local)?;
                let global = parse_ipv4(&s.global)?;
                let proto = s.protocol.map(|p| match p {
                    NatProtocol::Tcp => Proto::Tcp,
                    NatProtocol::Udp => Proto::Udp,
                });
                let (lp, gp) = if proto.is_some() {
                    (s.local_port, s.global_port)
                } else {
                    (None, None)
                };
                Some(NatEntry {
                    proto,
                    local: (local, lp),
                    global: (global, gp),
                    outside: None,
                    fixed: true,
                    last: SimTime::ZERO,
                })
            })
            .collect();
        let pools = n
            .pools
            .iter()
            .filter_map(|p| Some((p.name.clone(), parse_ipv4(&p.start)?, parse_ipv4(&p.end)?)))
            .collect();
        let dynamics = n
            .dynamics
            .iter()
            .map(|d| DynamicRt {
                acl: d.acl.clone(),
                pool: d.pool.clone(),
                iface: d.interface.clone(),
                overload: d.overload,
            })
            .collect();
        if let Some(p) = prev {
            table.extend(p.table.into_iter().filter(|e| !e.fixed));
        }
        Some(Self {
            pools,
            dynamics,
            table,
        })
    }

    fn expire(&mut self, now: SimTime) {
        self.table.retain(|e| {
            let life = e.proto.map_or(SimTime::from_secs(86_400), Proto::timeout);
            e.fixed || now.saturating_sub(e.last) < life
        });
    }

    fn global_in_use(&self, ip: Ipv4Addr, proto: Option<Proto>, port: Option<u16>) -> bool {
        self.table.iter().any(|e| {
            e.global.0 == ip && (e.proto.is_none() || (e.proto == proto && e.global.1 == port))
        })
    }

    /// ¿Es `ip` una dirección global de este NAT? (para responder a ARP).
    pub fn owns(&self, ip: Ipv4Addr) -> bool {
        self.table.iter().any(|e| e.global.0 == ip)
            || self
                .pools
                .iter()
                .any(|(_, a, b)| (u32::from(*a)..=u32::from(*b)).contains(&u32::from(ip)))
    }
}

/// (protocolo, puerto de origen, puerto de destino). En los ecos, el identificador.
fn flow(ip: &Ipv4) -> Option<(Proto, u16, u16)> {
    match &ip.payload {
        IpPayload::Tcp(t) => Some((Proto::Tcp, t.src_port, t.dst_port)),
        IpPayload::Udp(u) => Some((Proto::Udp, u.src_port, u.dst_port)),
        IpPayload::Icmp(Icmp::EchoRequest { ident, .. } | Icmp::EchoReply { ident, .. }) => {
            Some((Proto::Icmp, *ident, *ident))
        }
        _ => None,
    }
}

fn set_src_port(ip: &mut Ipv4, port: u16) {
    match &mut ip.payload {
        IpPayload::Tcp(t) => t.src_port = port,
        IpPayload::Udp(u) => u.src_port = port,
        IpPayload::Icmp(Icmp::EchoRequest { ident, .. } | Icmp::EchoReply { ident, .. }) => {
            *ident = port;
        }
        _ => {}
    }
}

fn set_dst_port(ip: &mut Ipv4, port: u16) {
    match &mut ip.payload {
        IpPayload::Tcp(t) => t.dst_port = port,
        IpPayload::Udp(u) => u.dst_port = port,
        IpPayload::Icmp(Icmp::EchoRequest { ident, .. } | Icmp::EchoReply { ident, .. }) => {
            *ident = port;
        }
        _ => {}
    }
}

fn endpoint(e: (Ipv4Addr, Option<u16>)) -> String {
    e.1.map_or_else(|| e.0.to_string(), |p| format!("{}:{p}", e.0))
}

/// Resultado de traducir de dentro a fuera.
pub enum Outbound {
    /// No aplica ninguna regla: sale sin traducir.
    Untouched(Ipv4),
    Translated(Ipv4),
    /// Coincide con una regla dinámica pero no quedan direcciones.
    Exhausted,
}

impl Core {
    /// Traduce el origen de un paquete que sale de una interfaz interior a una exterior.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn nat_outbound(&mut self, dev: &str, out_iface: usize, mut ip: Ipv4) -> Outbound {
        let now = self.now();
        let Some(d) = self.devices.get(dev) else {
            return Outbound::Untouched(ip);
        };
        let Some(nat) = d.nat.as_ref() else {
            return Outbound::Untouched(ip);
        };
        let fl = flow(&ip);
        // 1. Traducción existente (o estática).
        let found = nat.table.iter().position(|e| {
            e.local.0 == ip.src
                && match (e.proto, fl) {
                    (None, _) => true,
                    (Some(p), Some((q, sport, _))) => p == q && e.local.1 == Some(sport),
                    (Some(_), None) => false,
                }
        });
        let idx = if let Some(i) = found {
            i
        } else {
            // 2. Regla dinámica cuya ACL permite el origen.
            let rule = nat
                .dynamics
                .iter()
                .find(|r| d.acls.get(&r.acl).is_some_and(|a| a.evaluate(&ip).1));
            let Some(rule) = rule.cloned() else {
                return Outbound::Untouched(ip);
            };
            let iface_ip = rule
                .iface
                .as_ref()
                .and_then(|n| d.resolve_l3(n))
                .and_then(|i| d.l3.get(i))
                .and_then(|x| x.addr)
                .map(|a| a.ip)
                .or_else(|| d.l3.get(out_iface).and_then(|x| x.addr).map(|a| a.ip));
            let pool = rule
                .pool
                .as_ref()
                .and_then(|p| nat.pools.iter().find(|(n, _, _)| n == p))
                .map(|(_, a, b)| (u32::from(*a), u32::from(*b)));
            let Some(nat) = self.devices.get_mut(dev).and_then(|d| d.nat.as_mut()) else {
                return Outbound::Untouched(ip);
            };
            nat.expire(now);
            let entry = if rule.overload {
                let Some((proto, sport, _)) = fl else {
                    return Outbound::Untouched(ip);
                };
                let global = match (pool, iface_ip) {
                    (Some((a, _)), _) => Ipv4Addr::from(a),
                    (None, Some(g)) => g,
                    (None, None) => return Outbound::Exhausted,
                };
                let mut port = sport;
                if nat.global_in_use(global, Some(proto), Some(port)) {
                    port = (PAT_FIRST_PORT..=u16::MAX)
                        .find(|p| !nat.global_in_use(global, Some(proto), Some(*p)))
                        .unwrap_or(0);
                    if port == 0 {
                        return Outbound::Exhausted;
                    }
                }
                NatEntry {
                    proto: Some(proto),
                    local: (ip.src, Some(sport)),
                    global: (global, Some(port)),
                    outside: None,
                    fixed: false,
                    last: now,
                }
            } else {
                let Some((a, b)) = pool else {
                    return Outbound::Exhausted;
                };
                let Some(g) = (a..=b)
                    .map(Ipv4Addr::from)
                    .find(|g| !nat.table.iter().any(|e| e.global.0 == *g))
                else {
                    return Outbound::Exhausted;
                };
                NatEntry {
                    proto: None,
                    local: (ip.src, None),
                    global: (g, None),
                    outside: None,
                    fixed: false,
                    last: now,
                }
            };
            nat.table.push(entry);
            nat.table.len() - 1
        };
        let Some(nat) = self.devices.get_mut(dev).and_then(|d| d.nat.as_mut()) else {
            return Outbound::Untouched(ip);
        };
        let e = &mut nat.table[idx];
        e.last = now;
        e.outside = Some((ip.dst, fl.map(|f| f.2)));
        ip.src = e.global.0;
        if let Some(p) = e.global.1 {
            set_src_port(&mut ip, p);
        }
        Outbound::Translated(ip)
    }

    /// Traduce el destino de un paquete que entra por una interfaz exterior.
    pub(crate) fn nat_inbound(&mut self, dev: &str, mut ip: Ipv4) -> (Ipv4, bool) {
        let now = self.now();
        let fl = flow(&ip);
        // Los errores ICMP se traducen por el paquete que citan.
        let quoted = match &ip.payload {
            IpPayload::Icmp(
                Icmp::DestUnreachable { quoted, .. } | Icmp::TimeExceeded { quoted },
            ) => Some(*quoted),
            _ => None,
        };
        let Some(nat) = self.devices.get_mut(dev).and_then(|d| d.nat.as_mut()) else {
            return (ip, false);
        };
        let pos = nat.table.iter().position(|e| {
            e.global.0 == ip.dst
                && match (e.proto, fl, quoted) {
                    (None, _, _) => true,
                    (Some(p), Some((q, _, dport)), _) => p == q && e.global.1 == Some(dport),
                    // Un error ICMP cita el puerto (o el identificador ICMP) traducido.
                    (Some(_), None, Some(qt)) => e.global.1 == Some(qt.ident),
                    _ => false,
                }
        });
        let Some(i) = pos else {
            return (ip, false);
        };
        let e = &mut nat.table[i];
        e.last = now;
        let (local, lport) = e.local;
        ip.dst = local;
        if let Some(p) = lport
            && fl.is_some()
        {
            set_dst_port(&mut ip, p);
        }
        if let IpPayload::Icmp(
            Icmp::DestUnreachable { quoted, .. } | Icmp::TimeExceeded { quoted },
        ) = &mut ip.payload
        {
            quoted.src = local;
            if let Some(p) = lport {
                quoted.ident = p;
            }
        }
        (ip, true)
    }

    /// El router responde a ARP por esta dirección en la interfaz `iface`.
    pub(crate) fn nat_owns(&self, dev: &str, iface: usize, ip: Ipv4Addr) -> bool {
        self.devices.get(dev).is_some_and(|d| {
            d.l3.get(iface)
                .is_some_and(|x| x.nat == Some(netsim_schema::NatSide::Outside))
                && d.nat.as_ref().is_some_and(|n| n.owns(ip))
        })
    }

    pub(crate) fn nat_trace(
        &mut self,
        dev: &str,
        iface: usize,
        frame: &Frame,
        from: &Ipv4,
        to: &Ipv4,
        inbound: bool,
    ) {
        let (code, a, b) = if inbound {
            ("nat-translate-in", from.dst, to.dst)
        } else {
            ("nat-translate-out", from.src, to.src)
        };
        let ports = |ip: &Ipv4, src: bool| flow(ip).map(|f| if src { f.1 } else { f.2 });
        let fa = endpoint((a, ports(from, !inbound)));
        let fb = endpoint((b, ports(to, !inbound)));
        self.trace_if(dev, iface, Direction::In, frame, code, vec![fa, fb]);
    }

    pub(crate) fn nat_rows(&self, dev: &str) -> Vec<NatRow> {
        let Some(n) = self.devices.get(dev).and_then(|d| d.nat.as_ref()) else {
            return Vec::new();
        };
        n.table
            .iter()
            .map(|e| NatRow {
                protocol: e.proto.map(Proto::name),
                inside_global: endpoint(e.global),
                inside_local: endpoint(e.local),
                outside: e.outside.map(endpoint),
                fixed: e.fixed,
            })
            .collect()
    }
}
