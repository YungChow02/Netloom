//! IPv6: direcciones fijas y SLAAC, descubrimiento de vecinos (NS/NA), anuncios de router
//! (RS/RA), reenvío con límite de saltos, errores ICMPv6 y ping.
//!
//! Simplificaciones: sin detección de direcciones duplicadas (DAD), sin redirecciones y sin
//! caducidad de los prefijos anunciados. Los routers anuncian en cuanto una interfaz con
//! prefijo se activa y después cada 200 s; los equipos piden un anuncio (RS) al activarse.

use std::net::{IpAddr, Ipv6Addr};

use crate::addr::MacAddr;
use crate::addr6::{
    ALL_NODES, ALL_OSPF6, ALL_ROUTERS, Iface6, Origin6, Prefix6, eui64, is_link_local,
    multicast_mac, solicited_node,
};
use crate::api::{Direction, Iface6Row, Nd6Row, RouteRow};
use crate::core::{Core, Ev, PingOutcome};
use crate::device::{ARP_TTL, NdEntry, Pending6, Role};
use crate::packet::{Frame, L3};
use crate::packet5::{Icmp6, Ip6Payload, Ipv6, Quoted6};
use crate::{Priority, SimTime};

pub const ND_RETRY: SimTime = SimTime::from_secs(1);
pub const ND_ATTEMPTS: u8 = 3;
pub const RA_INTERVAL: SimTime = SimTime::from_secs(200);
pub const RS_RETRY: SimTime = SimTime::from_secs(4);
pub const RS_ATTEMPTS: u8 = 3;
/// Vida como router por defecto que anuncian los routers.
pub const RA_LIFETIME_S: u16 = 1800;
pub const HOP_LIMIT: u8 = 64;

/// Ruta IPv6 aprendida por OSPFv3.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynRoute6 {
    pub prefix: Prefix6,
    pub next_hop: Ipv6Addr,
    pub iface: usize,
    pub metric: u32,
    pub inter: bool,
}

/// Fila de la tabla IPv6: (código, prefijo, interfaz, siguiente salto, distancia, métrica).
type Route6 = (&'static str, Prefix6, usize, Option<Ipv6Addr>, u8, u32);

impl Core {
    /// Interfaz utilizable para IPv6.
    pub(crate) fn iface6_up(&self, dev: &str, iface: usize) -> bool {
        self.devices
            .get(dev)
            .and_then(|d| d.l3.get(iface))
            .is_some_and(|x| x.v6_on)
            && self.iface_up(dev, iface)
    }

    /// Todas las rutas IPv6 del equipo, de mejor a peor dentro de cada prefijo.
    pub(crate) fn routes6(&self, dev: &str) -> Vec<Route6> {
        let Some(d) = self.devices.get(dev) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (i, x) in d.l3.iter().enumerate() {
            if !self.iface6_up(dev, i) {
                continue;
            }
            for a in x.globals6() {
                out.push(("C", a.prefix(), i, None, 0, 0));
            }
        }
        if d.ipv6_routing {
            for r in &d.routes6 {
                let resolved = match (r.exit, r.next_hop) {
                    (Some(i), nh) => self.iface6_up(dev, i).then_some((i, nh)),
                    (None, Some(nh)) => self.connected6(dev, nh).map(|i| (i, Some(nh))),
                    (None, None) => None,
                };
                if let Some((i, nh)) = resolved {
                    out.push(("S", r.prefix, i, nh, r.distance, 0));
                }
            }
            for r in &d.dyn_routes6 {
                if self.iface6_up(dev, r.iface) {
                    let code = if r.inter { "O IA" } else { "O" };
                    out.push((code, r.prefix, r.iface, Some(r.next_hop), 110, r.metric));
                }
            }
        }
        out.sort_by_key(|r| (r.1, r.4));
        out
    }

    /// Interfaz con una red propia que contiene `ip`.
    fn connected6(&self, dev: &str, ip: Ipv6Addr) -> Option<usize> {
        let d = self.devices.get(dev)?;
        d.l3.iter()
            .enumerate()
            .find(|(i, x)| self.iface6_up(dev, *i) && x.globals6().any(|a| a.prefix().contains(ip)))
            .map(|(i, _)| i)
    }

    /// Primera interfaz IPv6 activa (para la puerta de enlace de enlace local).
    fn first_iface6(&self, dev: &str) -> Option<usize> {
        let d = self.devices.get(dev)?;
        (0..d.l3.len()).find(|&i| self.iface6_up(dev, i))
    }

    /// Interfaz de salida y siguiente salto hacia `dst`.
    pub(crate) fn route6(&self, dev: &str, dst: Ipv6Addr) -> Option<(usize, Ipv6Addr)> {
        let d = self.devices.get(dev)?;
        if d.ipv6_routing {
            return self
                .routes6(dev)
                .into_iter()
                .filter(|r| r.1.contains(dst))
                .max_by_key(|r| (r.1.len, std::cmp::Reverse(r.4)))
                .map(|r| (r.2, r.3.unwrap_or(dst)));
        }
        if let Some(i) = self.connected6(dev, dst) {
            return Some((i, dst));
        }
        let gw = d.gateway6()?;
        if is_link_local(gw) {
            let i = d
                .ra_gateway
                .filter(|g| g.0 == gw && self.iface6_up(dev, g.1))
                .map(|g| g.1)
                .or_else(|| self.first_iface6(dev))?;
            return Some((i, gw));
        }
        self.connected6(dev, gw).map(|i| (i, gw))
    }

    /// Dirección de origen en `iface` para hablar con `dst`.
    fn source6(&self, dev: &str, iface: usize, dst: Ipv6Addr) -> Option<Ipv6Addr> {
        let d = self.devices.get(dev)?;
        let x = d.l3.get(iface)?;
        if is_link_local(dst) || dst.is_multicast() {
            return x.link_local();
        }
        // Una dirección global de la interfaz de salida; si no tiene (enlaces solo con
        // enlace local), la de otra interfaz activa del equipo: el destino no está en el
        // enlace y no podría responder a una de enlace local.
        x.globals6()
            .find(|a| a.prefix().contains(dst))
            .or_else(|| x.globals6().next())
            .or_else(|| {
                (0..d.l3.len())
                    .filter(|i| *i != iface && self.iface6_up(dev, *i))
                    .find_map(|i| d.l3[i].globals6().next())
            })
            .map(|a| a.ip)
            .or_else(|| x.link_local())
    }

    /// Envía un paquete por su ruta. `false` si no hay ruta.
    pub(crate) fn ip6_send(&mut self, dev: &str, pkt: Ipv6) -> bool {
        match self.route6(dev, pkt.dst) {
            Some((iface, nh)) => {
                self.resolve6_and_send(dev, iface, nh, pkt);
                true
            }
            None => false,
        }
    }

    /// Resuelve la MAC del siguiente salto (NS si hace falta) y envía.
    pub(crate) fn resolve6_and_send(&mut self, dev: &str, iface: usize, nh: Ipv6Addr, pkt: Ipv6) {
        let now = self.now();
        if pkt.dst.is_multicast() {
            self.l3_emit(dev, iface, multicast_mac(pkt.dst), L3::Ipv6(pkt));
            return;
        }
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        if let Some(e) =
            d.nd.get(&nh)
                .filter(|e| e.iface == iface && now.saturating_sub(e.learned) < ARP_TTL)
                .copied()
        {
            self.l3_emit(dev, iface, e.mac, L3::Ipv6(pkt));
            return;
        }
        let first = !d.pending6.contains_key(&nh);
        d.pending6
            .entry(nh)
            .or_insert(Pending6 {
                iface,
                packets: Vec::new(),
            })
            .packets
            .push(pkt);
        if first {
            self.send_ns(dev, iface, nh, 1);
        }
    }

    fn send_ns(&mut self, dev: &str, iface: usize, target: Ipv6Addr, attempt: u8) {
        let Some(src) = self.source6(dev, iface, target) else {
            return;
        };
        let dst = solicited_node(target);
        let pkt = Ipv6 {
            src,
            dst,
            hop_limit: 255,
            payload: Ip6Payload::Icmp6(Icmp6::NeighborSolicit { target }),
        };
        let frame = self.frame6(dev, iface, multicast_mac(dst), pkt.clone());
        let args = vec![target.to_string(), attempt.to_string()];
        self.trace_if(dev, iface, Direction::Out, &frame, "nd-ns-sent", args);
        self.l3_emit(dev, iface, frame.dst, L3::Ipv6(pkt));
        self.sched.schedule_in(
            ND_RETRY,
            Priority::Network,
            Ev::NdTimeout {
                dev: dev.to_owned(),
                ip: target,
                attempt,
            },
        );
    }

    pub(crate) fn on_nd_timeout(&mut self, dev: &str, ip: Ipv6Addr, attempt: u8) {
        let Some(p) = self.devices.get(dev).and_then(|d| d.pending6.get(&ip)) else {
            return;
        };
        let iface = p.iface;
        if attempt < ND_ATTEMPTS {
            self.send_ns(dev, iface, ip, attempt + 1);
            return;
        }
        let Some(p) = self
            .devices
            .get_mut(dev)
            .and_then(|d| d.pending6.remove(&ip))
        else {
            return;
        };
        if let Some(pkt) = p.packets.into_iter().next() {
            let f = self.frame6(dev, iface, MacAddr::ZERO, pkt);
            self.trace_if(
                dev,
                iface,
                Direction::Drop,
                &f,
                "nd-failed",
                vec![ip.to_string()],
            );
        }
    }

    fn frame6(&self, dev: &str, iface: usize, dst: MacAddr, pkt: Ipv6) -> Frame {
        let src = self
            .devices
            .get(dev)
            .and_then(|d| d.l3.get(iface))
            .map_or(MacAddr::ZERO, |x| x.mac);
        Frame {
            src,
            dst,
            vlan: None,
            payload: L3::Ipv6(pkt),
        }
    }

    fn learn_nd(&mut self, dev: &str, iface: usize, ip: Ipv6Addr, mac: MacAddr, router: bool) {
        let now = self.now();
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        d.nd.insert(
            ip,
            NdEntry {
                mac,
                iface,
                learned: now,
                router,
            },
        );
        let Some(p) = d.pending6.remove(&ip) else {
            return;
        };
        for pkt in p.packets {
            self.l3_emit(dev, p.iface, mac, L3::Ipv6(pkt));
        }
    }

    /// Paquete IPv6 recibido por una interfaz.
    pub(crate) fn l3_receive6(&mut self, dev: &str, iface: usize, frame: &Frame, ip: &Ipv6) {
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let Some(x) = d.l3.get(iface) else {
            return;
        };
        if !x.v6_on {
            self.trace_if(dev, iface, Direction::Drop, frame, "ipv6-off", vec![]);
            return;
        }
        if ip.dst.is_multicast() {
            let joined = ip.dst == ALL_NODES
                || (ip.dst == ALL_ROUTERS && d.ipv6_routing)
                || (ip.dst == ALL_OSPF6 && x.ospf6_area.is_some() && d.ospf3.is_some())
                || x.v6.iter().any(|a| solicited_node(a.ip) == ip.dst);
            if joined {
                self.deliver6(dev, iface, frame, ip);
            }
            return;
        }
        if d.owns_ip6(ip.dst) {
            self.deliver6(dev, iface, frame, ip);
        } else if d.ipv6_routing {
            self.forward6(dev, iface, frame, ip.clone());
        } else {
            let args = vec![ip.dst.to_string()];
            self.trace_if(dev, iface, Direction::Drop, frame, "ip-not-for-me", args);
        }
    }

    fn forward6(&mut self, dev: &str, in_iface: usize, frame: &Frame, mut ip: Ipv6) {
        if is_link_local(ip.dst) || is_link_local(ip.src) {
            let args = vec![ip.dst.to_string()];
            self.trace_if(
                dev,
                in_iface,
                Direction::Drop,
                frame,
                "ipv6-link-local-scope",
                args,
            );
            return;
        }
        if ip.hop_limit <= 1 {
            self.trace_if(dev, in_iface, Direction::Drop, frame, "ttl-expired", vec![]);
            self.icmp6_error(dev, in_iface, &ip, |quoted| Icmp6::TimeExceeded { quoted });
            return;
        }
        let Some((out, nh)) = self.route6(dev, ip.dst) else {
            let args = vec![ip.dst.to_string()];
            self.trace_if(dev, in_iface, Direction::Drop, frame, "no-route", args);
            self.icmp6_error(dev, in_iface, &ip, |quoted| Icmp6::DestUnreachable {
                code: 0,
                quoted,
            });
            return;
        };
        ip.hop_limit -= 1;
        let args = vec![
            ip.dst.to_string(),
            self.iface_name(dev, out),
            nh.to_string(),
        ];
        self.trace_if(dev, in_iface, Direction::In, frame, "ip6-forward", args);
        self.resolve6_and_send(dev, out, nh, ip);
    }

    fn icmp6_error(
        &mut self,
        dev: &str,
        in_iface: usize,
        orig: &Ipv6,
        make: impl Fn(Quoted6) -> Icmp6,
    ) {
        if let Ip6Payload::Icmp6(i) = &orig.payload
            && (i.is_error() || i.is_nd())
        {
            return;
        }
        let (ident, seq) = match &orig.payload {
            Ip6Payload::Icmp6(Icmp6::EchoRequest { ident, seq }) => (*ident, *seq),
            _ => (0, 0),
        };
        let Some(src) = self.source6(dev, in_iface, orig.src) else {
            return;
        };
        let pkt = Ipv6 {
            src,
            dst: orig.src,
            hop_limit: HOP_LIMIT,
            payload: Ip6Payload::Icmp6(make(Quoted6 {
                src: orig.src,
                dst: orig.dst,
                ident,
                seq,
            })),
        };
        self.ip6_send(dev, pkt);
    }

    fn deliver6(&mut self, dev: &str, iface: usize, frame: &Frame, ip: &Ipv6) {
        match &ip.payload {
            Ip6Payload::Ospf(o) => {
                let o = o.clone();
                self.on_ospf(dev, iface, frame, IpAddr::V6(ip.src), &o);
            }
            Ip6Payload::Icmp6(icmp) => self.deliver_icmp6(dev, iface, frame, ip, icmp),
        }
    }

    #[allow(clippy::too_many_lines)]
    fn deliver_icmp6(&mut self, dev: &str, iface: usize, frame: &Frame, ip: &Ipv6, icmp: &Icmp6) {
        let from = ip.src.to_string();
        match icmp.clone() {
            Icmp6::EchoRequest { ident, seq } => {
                self.trace_if(
                    dev,
                    iface,
                    Direction::In,
                    frame,
                    "echo-request-received",
                    vec![from],
                );
                let src = if self.devices.get(dev).is_some_and(|d| d.owns_ip6(ip.dst)) {
                    ip.dst
                } else {
                    self.source6(dev, iface, ip.src).unwrap_or(ip.dst)
                };
                let reply = Ipv6 {
                    src,
                    dst: ip.src,
                    hop_limit: HOP_LIMIT,
                    payload: Ip6Payload::Icmp6(Icmp6::EchoReply { ident, seq }),
                };
                if !self.ip6_send(dev, reply) {
                    let args = vec![ip.src.to_string()];
                    self.trace_if(dev, iface, Direction::Drop, frame, "no-route-back", args);
                }
            }
            Icmp6::EchoReply { ident, seq } => {
                self.trace_if(
                    dev,
                    iface,
                    Direction::In,
                    frame,
                    "echo-reply-received",
                    vec![from],
                );
                let sent = self
                    .devices
                    .get(dev)
                    .and_then(|d| d.ping.as_ref())
                    .filter(|j| j.ident == ident)
                    .and_then(|j| j.outstanding.get(&seq).copied());
                if let Some(sent) = sent {
                    let rtt_ns = self.now().saturating_sub(sent).as_nanos();
                    let outcome = PingOutcome::Reply {
                        from: IpAddr::V6(ip.src),
                        rtt_ns,
                        ttl: ip.hop_limit,
                    };
                    self.ping_resolved(dev, seq, outcome);
                }
            }
            Icmp6::DestUnreachable { quoted, .. } | Icmp6::TimeExceeded { quoted } => {
                let ttl = matches!(icmp, Icmp6::TimeExceeded { .. });
                let code = if ttl {
                    "ttl-exceeded-received"
                } else {
                    "unreachable-received"
                };
                self.trace_if(dev, iface, Direction::In, frame, code, vec![from]);
                let live = self
                    .devices
                    .get(dev)
                    .and_then(|d| d.ping.as_ref())
                    .is_some_and(|j| {
                        j.ident == quoted.ident && j.outstanding.contains_key(&quoted.seq)
                    });
                if live {
                    let from = IpAddr::V6(ip.src);
                    let outcome = if ttl {
                        PingOutcome::TtlExpired { from }
                    } else {
                        PingOutcome::Unreachable { from, admin: false }
                    };
                    self.ping_resolved(dev, quoted.seq, outcome);
                }
            }
            Icmp6::NeighborSolicit { target } => {
                let mine = self
                    .devices
                    .get(dev)
                    .and_then(|d| d.l3.get(iface))
                    .is_some_and(|x| x.v6.iter().any(|a| a.ip == target));
                if !mine {
                    return;
                }
                self.trace_if(
                    dev,
                    iface,
                    Direction::In,
                    frame,
                    "nd-ns-received",
                    vec![from],
                );
                if !ip.src.is_unspecified() {
                    self.learn_nd(dev, iface, ip.src, frame.src, false);
                }
                let router = self.devices.get(dev).is_some_and(|d| d.ipv6_routing);
                let na = Ipv6 {
                    src: target,
                    dst: ip.src,
                    hop_limit: 255,
                    payload: Ip6Payload::Icmp6(Icmp6::NeighborAdvert {
                        target,
                        router,
                        solicited: true,
                    }),
                };
                let f = self.frame6(dev, iface, frame.src, na.clone());
                self.trace_if(
                    dev,
                    iface,
                    Direction::Out,
                    &f,
                    "nd-na-sent",
                    vec![target.to_string()],
                );
                self.l3_emit(dev, iface, frame.src, L3::Ipv6(na));
            }
            Icmp6::NeighborAdvert { target, router, .. } => {
                self.trace_if(
                    dev,
                    iface,
                    Direction::In,
                    frame,
                    "nd-na-received",
                    vec![target.to_string()],
                );
                self.learn_nd(dev, iface, target, frame.src, router);
            }
            Icmp6::RouterSolicit => {
                if self.devices.get(dev).is_some_and(|d| d.ipv6_routing) {
                    self.trace_if(
                        dev,
                        iface,
                        Direction::In,
                        frame,
                        "nd-rs-received",
                        vec![from],
                    );
                    self.send_ra(dev, iface, Some((ip.src, frame.src)));
                }
            }
            Icmp6::RouterAdvert {
                prefixes,
                lifetime_s,
            } => self.on_ra(dev, iface, frame, ip, &prefixes, lifetime_s),
        }
    }

    fn on_ra(
        &mut self,
        dev: &str,
        iface: usize,
        frame: &Frame,
        ip: &Ipv6,
        prefixes: &[Prefix6],
        lifetime_s: u16,
    ) {
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        if d.ipv6_routing {
            return;
        }
        let Some(x) = d.l3.get(iface) else {
            return;
        };
        if !x.slaac {
            self.trace_if(dev, iface, Direction::Drop, frame, "nd-ra-ignored", vec![]);
            return;
        }
        let mac = x.mac;
        let mut learned = Vec::new();
        if let Some(x) = self.devices.get_mut(dev).and_then(|d| d.l3.get_mut(iface)) {
            for p in prefixes.iter().filter(|p| p.len == 64) {
                let addr = eui64(p.network, mac);
                if !x.v6.iter().any(|a| a.ip == addr) {
                    x.v6.push(Iface6 {
                        ip: addr,
                        len: 64,
                        origin: Origin6::Slaac,
                    });
                    learned.push(format!("{addr}/64"));
                }
            }
        }
        if let Some(d) = self.devices.get_mut(dev) {
            if lifetime_s > 0 {
                d.ra_gateway = Some((ip.src, iface));
            } else if d.ra_gateway.is_some_and(|g| g.0 == ip.src) {
                d.ra_gateway = None;
            }
        }
        self.learn_nd(dev, iface, ip.src, frame.src, true);
        let args = vec![ip.src.to_string(), learned.join(", ")];
        self.trace_if(dev, iface, Direction::In, frame, "nd-ra-received", args);
    }

    /// Anuncio de router por una interfaz (a un equipo concreto o a todos los nodos).
    fn send_ra(&mut self, dev: &str, iface: usize, to: Option<(Ipv6Addr, MacAddr)>) {
        let Some(x) = self.devices.get(dev).and_then(|d| d.l3.get(iface)) else {
            return;
        };
        let Some(src) = x.link_local() else {
            return;
        };
        let mut prefixes: Vec<Prefix6> = x.globals6().map(|a| a.prefix()).collect();
        prefixes.sort();
        prefixes.dedup();
        if prefixes.is_empty() {
            return;
        }
        let (dst, mac) = to.unwrap_or((ALL_NODES, multicast_mac(ALL_NODES)));
        let pkt = Ipv6 {
            src,
            dst,
            hop_limit: 255,
            payload: Ip6Payload::Icmp6(Icmp6::RouterAdvert {
                prefixes,
                lifetime_s: RA_LIFETIME_S,
            }),
        };
        let f = self.frame6(dev, iface, mac, pkt.clone());
        let name = self.iface_name(dev, iface);
        self.trace_if(dev, iface, Direction::Out, &f, "nd-ra-sent", vec![name]);
        self.l3_emit(dev, iface, mac, L3::Ipv6(pkt));
    }

    fn send_rs(&mut self, dev: &str, iface: usize, attempt: u8) {
        let Some(src) = self
            .devices
            .get(dev)
            .and_then(|d| d.l3.get(iface))
            .and_then(super::device::L3If::link_local)
        else {
            return;
        };
        let pkt = Ipv6 {
            src,
            dst: ALL_ROUTERS,
            hop_limit: 255,
            payload: Ip6Payload::Icmp6(Icmp6::RouterSolicit),
        };
        let mac = multicast_mac(ALL_ROUTERS);
        let f = self.frame6(dev, iface, mac, pkt.clone());
        let name = self.iface_name(dev, iface);
        self.trace_if(dev, iface, Direction::Out, &f, "nd-rs-sent", vec![name]);
        self.l3_emit(dev, iface, mac, L3::Ipv6(pkt));
        self.sched.schedule_in(
            RS_RETRY,
            Priority::Network,
            Ev::RsTimeout {
                dev: dev.to_owned(),
                iface,
                attempt,
            },
        );
    }

    pub(crate) fn on_rs_timeout(&mut self, dev: &str, iface: usize, attempt: u8) {
        let waiting = self.devices.get(dev).is_some_and(|d| {
            d.l3.get(iface)
                .is_some_and(|x| x.slaac && !x.v6.iter().any(|a| a.origin == Origin6::Slaac))
        });
        if waiting && attempt < RS_ATTEMPTS && self.iface6_up(dev, iface) {
            self.send_rs(dev, iface, attempt + 1);
        }
    }

    pub(crate) fn on_ra_tick(&mut self, dev: &str, generation: u64) {
        let Some(d) = self.devices.get(dev).filter(|d| d.ra_gen == generation) else {
            return;
        };
        let n = d.l3.len();
        for i in 0..n {
            if self.iface6_up(dev, i) {
                self.send_ra(dev, i, None);
            }
        }
        self.sched.schedule_in(
            RA_INTERVAL,
            Priority::Network,
            Ev::RaTick {
                dev: dev.to_owned(),
                generation,
            },
        );
    }

    /// Reacciona a los cambios de interfaces: anuncios de los routers y solicitudes de los
    /// equipos con SLAAC.
    pub(crate) fn ipv6_refresh(&mut self) {
        let devs: Vec<String> = self
            .devices
            .values()
            .filter(|d| d.l3.iter().any(|x| x.v6_on))
            .map(|d| d.id.clone())
            .collect();
        for dev in devs {
            let Some(d) = self.devices.get(&dev) else {
                continue;
            };
            let routing = d.ipv6_routing;
            let host = d.role == Role::Host;
            let n = d.l3.len();
            let now_up: Vec<(usize, Vec<Prefix6>)> = (0..n)
                .filter(|&i| self.iface6_up(&dev, i))
                .map(|i| {
                    // Las direcciones de SLAAC no cuentan: aprenderlas no es un cambio.
                    let mut p: Vec<Prefix6> = d.l3[i]
                        .globals6()
                        .filter(|a| a.origin != Origin6::Slaac)
                        .map(|a| a.prefix())
                        .collect();
                    p.sort();
                    (i, p)
                })
                .collect();
            let old = d.v6_seen.clone();
            if now_up == old {
                continue;
            }
            if let Some(d) = self.devices.get_mut(&dev) {
                d.v6_seen.clone_from(&now_up);
            }
            let fresh: Vec<usize> = now_up
                .iter()
                .filter(|c| !old.contains(c))
                .map(|c| c.0)
                .collect();
            if routing {
                if self.devices.get(&dev).is_some_and(|d| d.ra_gen == 0) {
                    let generation = self.fresh_gen();
                    if let Some(d) = self.devices.get_mut(&dev) {
                        d.ra_gen = generation;
                    }
                    self.sched.schedule_in(
                        RA_INTERVAL,
                        Priority::Network,
                        Ev::RaTick {
                            dev: dev.clone(),
                            generation,
                        },
                    );
                }
                for i in fresh {
                    self.send_ra(&dev, i, None);
                }
            } else if host {
                for i in fresh {
                    let wants = self
                        .devices
                        .get(&dev)
                        .and_then(|d| d.l3.get(i))
                        .is_some_and(|x| x.slaac);
                    if wants {
                        self.send_rs(&dev, i, 1);
                    }
                }
            }
        }
    }

    /// Envía un eco ICMPv6 del ping en curso.
    pub(crate) fn ping6_send(&mut self, dev: &str, seq: u16, ident: u16, target: Ipv6Addr) -> bool {
        let Some((iface, nh)) = self.route6(dev, target) else {
            return false;
        };
        let Some(src) = self.source6(dev, iface, target) else {
            return false;
        };
        let pkt = Ipv6 {
            src,
            dst: target,
            hop_limit: HOP_LIMIT,
            payload: Ip6Payload::Icmp6(Icmp6::EchoRequest { ident, seq }),
        };
        let preview = self.frame6(dev, iface, MacAddr::ZERO, pkt.clone());
        let args = vec![target.to_string(), seq.to_string()];
        self.trace_if(
            dev,
            iface,
            Direction::Out,
            &preview,
            "echo-request-sent",
            args,
        );
        self.resolve6_and_send(dev, iface, nh, pkt);
        true
    }

    /// Filas de la tabla IPv6 para el inspector y `show ipv6 route`.
    pub(crate) fn route6_rows(&self, dev: &str) -> Vec<RouteRow> {
        let Some(d) = self.devices.get(dev) else {
            return Vec::new();
        };
        self.routes6(dev)
            .into_iter()
            .map(|(code, prefix, iface, nh, dist, metric)| RouteRow {
                code,
                prefix: prefix.to_string(),
                next_hop: nh.map(|n| n.to_string()),
                port: d.l3.get(iface).map(|x| x.name.clone()),
                distance: (code != "C").then_some(dist),
                metric: code.starts_with('O').then_some(metric),
            })
            .collect()
    }

    pub(crate) fn iface6_rows(&self, dev: &str) -> Vec<Iface6Row> {
        let Some(d) = self.devices.get(dev) else {
            return Vec::new();
        };
        d.l3.iter()
            .enumerate()
            .filter(|(_, x)| x.v6_on)
            .map(|(i, x)| Iface6Row {
                name: x.name.clone(),
                addresses: x
                    .v6
                    .iter()
                    .map(|a| crate::api::Addr6Row {
                        address: a.ip.to_string(),
                        prefix_len: a.len,
                        origin: a.origin.name(),
                    })
                    .collect(),
                up: self.iface6_up(dev, i),
                slaac: x.slaac,
            })
            .collect()
    }

    pub(crate) fn nd_rows(&self, dev: &str) -> Vec<Nd6Row> {
        let now = self.now();
        let Some(d) = self.devices.get(dev) else {
            return Vec::new();
        };
        d.nd.iter()
            .filter(|(_, e)| now.saturating_sub(e.learned) < ARP_TTL)
            .map(|(ip, e)| Nd6Row {
                ip: ip.to_string(),
                mac: e.mac.to_string(),
                port: d.l3.get(e.iface).map_or_default(|x| x.name.clone()),
                router: e.router,
                age_s: now.saturating_sub(e.learned).as_nanos() / 1_000_000_000,
            })
            .collect()
    }
}
