//! Enrutamiento dinámico: `RIPv2` y OSPF de área única.
//!
//! `RIPv2`:
//! - Actualizaciones completas cada 30 s a 224.0.0.9 y actualizaciones disparadas cuando
//!   cambia algo. Horizonte dividido. Métrica en saltos; 16 es inalcanzable.
//! - Una ruta sin refrescar 180 s queda inválida (16) y se borra 60 s después.
//! - `network` con clase; se comporta siempre como `no auto-summary`.
//!
//! OSPF:
//! - Saludos cada 10 s a 224.0.0.5; un vecino que calla 40 s se da por perdido.
//! - Al verse mutuamente en los saludos, los dos routers pasan a adyacencia completa e
//!   intercambian toda la base de datos (sin las fases intermedias de la norma).
//! - Cada router anuncia un LSA de router con sus vecinos y sus redes. Dijkstra calcula
//!   las rutas comprobando que cada enlace exista en los dos sentidos.
//! - DR y BDR se eligen solo para mostrarlos: todos los routers del segmento son
//!   adyacentes entre sí.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;

use netsim_schema::{DeviceConfig, PortMedia};

use crate::addr::{IfaceAddr, MacAddr, Prefix, parse_ipv4};
use crate::api::{Direction, OspfNeighborRow, OspfTable};
use crate::core::{Core, Ev};
use crate::device::L3Kind;
use crate::packet::{
    App, Frame, IP_OSPF, IP_RIP, IpPayload, Ipv4, L3, Lsa, LsaLink, Ospf, OspfBody, PORT_RIP, Rip,
    RipCommand, RipRoute, Udp,
};
use crate::{Priority, SimTime};

pub const RIP_UPDATE: SimTime = SimTime::from_secs(30);
pub const RIP_INVALID: SimTime = SimTime::from_secs(180);
/// Tiempo que una ruta inválida sigue anunciándose como inalcanzable antes de borrarse.
pub const RIP_GARBAGE: SimTime = SimTime::from_secs(60);
pub const RIP_INFINITY: u8 = 16;
pub const OSPF_HELLO: SimTime = SimTime::from_secs(10);
pub const OSPF_DEAD: SimTime = SimTime::from_secs(40);
pub const AD_OSPF: u8 = 110;

/// Primer salto: interfaz de salida e IP del vecino.
type Hop = (usize, Ipv4Addr);
pub const AD_RIP: u8 = 120;
/// Ancho de banda de referencia de OSPF (Mbit/s).
const OSPF_REFERENCE_MBPS: u32 = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteSource {
    Rip,
    Ospf,
}

/// Ruta aprendida por un protocolo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynRoute {
    pub source: RouteSource,
    pub prefix: Prefix,
    pub next_hop: Ipv4Addr,
    pub iface: usize,
    pub metric: u32,
}

impl DynRoute {
    pub fn distance(&self) -> u8 {
        match self.source {
            RouteSource::Rip => AD_RIP,
            RouteSource::Ospf => AD_OSPF,
        }
    }

    pub fn code(&self) -> &'static str {
        match self.source {
            RouteSource::Rip => "R",
            RouteSource::Ospf => "O",
        }
    }
}

/// Red con clase que contiene `ip` (A /8, B /16, C /24).
pub fn classful(ip: Ipv4Addr) -> Prefix {
    let len = match ip.octets()[0] {
        0..=127 => 8,
        128..=191 => 16,
        _ => 24,
    };
    Prefix::new(ip, len)
}

#[derive(Clone, Debug)]
pub struct RipEntry {
    pub metric: u8,
    pub next_hop: Ipv4Addr,
    /// Interfaz por la que se aprendió (`None`: red propia retirada).
    pub iface: Option<usize>,
    pub updated: SimTime,
}

#[derive(Clone, Debug)]
pub struct RipRt {
    pub networks: Vec<Prefix>,
    pub passive: Vec<String>,
    /// Interfaces participantes que estaban activas en la última comprobación.
    pub active: Vec<(usize, IfaceAddr)>,
    pub db: BTreeMap<Prefix, RipEntry>,
    pub generation: u64,
    pub started: bool,
}

impl RipRt {
    pub fn from_config(cfg: &DeviceConfig, prev: Option<Self>) -> Option<Self> {
        let rc = cfg.rip.as_ref()?;
        let networks = rc
            .networks
            .iter()
            .filter_map(|n| parse_ipv4(n))
            .map(classful)
            .collect();
        let mut r = Self {
            networks,
            passive: rc.passive_interfaces.clone(),
            active: Vec::new(),
            db: BTreeMap::new(),
            generation: 0,
            started: false,
        };
        if let Some(p) = prev {
            r.active = p.active;
            r.db = p.db;
            r.generation = p.generation;
            r.started = p.started;
        }
        Some(r)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeighborState {
    Init,
    Full,
}

#[derive(Clone, Debug)]
pub struct Neighbor {
    pub ip: Ipv4Addr,
    pub state: NeighborState,
    pub last: SimTime,
}

#[derive(Clone, Debug)]
pub struct OspfRt {
    pub process_id: u16,
    pub configured_id: Option<Ipv4Addr>,
    pub router_id: Ipv4Addr,
    /// (dirección, comodín) de cada `network ... area 0`.
    pub networks: Vec<(u32, u32)>,
    pub passive: Vec<String>,
    pub active: Vec<(usize, IfaceAddr)>,
    /// Vecinos por (interfaz, router-id).
    pub neighbors: BTreeMap<(usize, Ipv4Addr), Neighbor>,
    pub lsdb: BTreeMap<Ipv4Addr, Lsa>,
    pub seq: u32,
    pub routes: Vec<DynRoute>,
    pub generation: u64,
    pub started: bool,
}

impl OspfRt {
    pub fn from_config(cfg: &DeviceConfig, prev: Option<Self>) -> Option<Self> {
        let oc = cfg.ospf.as_ref()?;
        let networks = oc
            .networks
            .iter()
            .filter(|n| n.area == 0)
            .filter_map(|n| {
                let a = u32::from(parse_ipv4(&n.address)?);
                let w = u32::from(parse_ipv4(&n.wildcard)?);
                Some((a & !w, w))
            })
            .collect();
        let configured_id = oc.router_id.as_deref().and_then(parse_ipv4);
        let mut o = Self {
            process_id: oc.process_id,
            configured_id,
            router_id: Ipv4Addr::UNSPECIFIED,
            networks,
            passive: oc.passive_interfaces.clone(),
            active: Vec::new(),
            neighbors: BTreeMap::new(),
            lsdb: BTreeMap::new(),
            seq: 0,
            routes: Vec::new(),
            generation: 0,
            started: false,
        };
        if let Some(p) = prev {
            o.generation = p.generation;
            o.started = p.started;
            o.seq = p.seq;
            if p.configured_id == configured_id && p.process_id == o.process_id {
                o.router_id = p.router_id;
                o.active = p.active;
                o.neighbors = p.neighbors;
                o.lsdb = p.lsdb;
                o.routes = p.routes;
            } else {
                // Cambió la identidad: el proceso arranca de cero (como `clear ip ospf`).
                o.started = false;
            }
        }
        Some(o)
    }

    fn covers(&self, ip: Ipv4Addr) -> bool {
        let ip = u32::from(ip);
        self.networks.iter().any(|&(a, w)| ip & !w == a)
    }
}

fn passive(list: &[String], name: &str) -> bool {
    list.iter().any(|p| p.eq_ignore_ascii_case(name))
}

impl Core {
    /// Arranca los protocolos de enrutamiento y les avisa de los cambios de interfaces.
    pub(crate) fn routing_refresh(&mut self) {
        let devs: Vec<String> = self
            .devices
            .values()
            .filter(|d| d.rip.is_some() || d.ospf.is_some())
            .map(|d| d.id.clone())
            .collect();
        for dev in devs {
            self.rip_refresh(&dev);
            self.ospf_refresh(&dev);
        }
    }

    /// Junta las rutas de los protocolos en la tabla del dispositivo.
    fn rebuild_dyn_routes(&mut self, dev: &str) {
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let mut routes = Vec::new();
        if let Some(r) = &d.rip {
            for (prefix, e) in &r.db {
                if let (true, Some(iface)) = (e.metric < RIP_INFINITY, e.iface) {
                    routes.push(DynRoute {
                        source: RouteSource::Rip,
                        prefix: *prefix,
                        next_hop: e.next_hop,
                        iface,
                        metric: u32::from(e.metric),
                    });
                }
            }
        }
        if let Some(o) = &d.ospf {
            routes.extend(o.routes.iter().cloned());
        }
        d.dyn_routes = routes;
    }

    fn up_ifaces(
        &self,
        dev: &str,
        filter: impl Fn(&str, IfaceAddr) -> bool,
    ) -> Vec<(usize, IfaceAddr)> {
        let Some(d) = self.devices.get(dev) else {
            return Vec::new();
        };
        d.l3.iter()
            .enumerate()
            .filter_map(|(i, x)| x.addr.map(|a| (i, x.name.as_str(), a)))
            .filter(|(i, name, a)| filter(name, *a) && self.iface_up(dev, *i))
            .map(|(i, _, a)| (i, a))
            .collect()
    }

    fn mcast_frame(&self, dev: &str, iface: usize, group: Ipv4Addr, pkt: Ipv4) -> Frame {
        let src = self
            .devices
            .get(dev)
            .and_then(|d| d.l3.get(iface))
            .map_or(MacAddr::ZERO, |x| x.mac);
        Frame {
            src,
            dst: MacAddr::for_multicast(group),
            vlan: None,
            payload: L3::Ipv4(pkt),
        }
    }

    fn connected_prefix(&self, dev: &str, p: Prefix) -> bool {
        self.devices.get(dev).is_some_and(|d| {
            d.l3.iter()
                .enumerate()
                .any(|(i, x)| x.addr.is_some_and(|a| a.prefix() == p) && self.iface_up(dev, i))
        })
    }

    // ------------------------------------------------------------------ RIP

    fn rip_refresh(&mut self, dev: &str) {
        let Some(r) = self.devices.get(dev).and_then(|d| d.rip.as_ref()) else {
            return;
        };
        let nets = r.networks.clone();
        let started = r.started;
        let old = r.active.clone();
        let cur = self.up_ifaces(dev, |_, a| nets.iter().any(|n| n.contains(a.ip)));
        if !started {
            let generation = self.fresh_gen();
            if let Some(r) = self.devices.get_mut(dev).and_then(|d| d.rip.as_mut()) {
                r.started = true;
                r.generation = generation;
            }
            self.sched.schedule_in(
                RIP_UPDATE,
                Priority::Network,
                Ev::RipUpdate {
                    dev: dev.to_owned(),
                    generation,
                },
            );
        }
        if cur == old {
            return;
        }
        let now = self.now();
        let cur_set: BTreeSet<usize> = cur.iter().map(|(i, _)| *i).collect();
        let mut lost = Vec::new();
        if let Some(r) = self.devices.get_mut(dev).and_then(|d| d.rip.as_mut()) {
            // Lo aprendido por interfaces caídas deja de valer; las redes propias que se
            // pierden se anuncian como inalcanzables.
            for e in r.db.values_mut() {
                if e.iface.is_some_and(|i| !cur_set.contains(&i)) && e.metric < RIP_INFINITY {
                    e.metric = RIP_INFINITY;
                    e.updated = now;
                }
            }
            for (i, a) in &old {
                if !cur.iter().any(|(j, b)| j == i && b == a) {
                    lost.push(*i);
                    r.db.insert(
                        a.prefix(),
                        RipEntry {
                            metric: RIP_INFINITY,
                            next_hop: Ipv4Addr::UNSPECIFIED,
                            iface: None,
                            updated: now,
                        },
                    );
                }
            }
            for (_, a) in &cur {
                r.db.remove(&a.prefix());
            }
            r.active.clone_from(&cur);
        }
        self.rebuild_dyn_routes(dev);
        for i in lost {
            if let Some(f) = self.rip_frame(dev, i, RipCommand::Request) {
                let name = self.iface_name(dev, i);
                self.trace_if(dev, i, Direction::Drop, &f, "rip-iface-down", vec![name]);
            }
        }
        let fresh: Vec<usize> = cur
            .iter()
            .filter(|(i, _)| !old.iter().any(|(j, _)| j == i))
            .map(|(i, _)| *i)
            .collect();
        // Las interfaces nuevas piden la tabla al vecino. Si se perdió una interfaz, se
        // pide a todos los que quedan para encontrar un camino alternativo sin esperar a
        // la siguiente actualización periódica.
        let ask: Vec<usize> =
            if old.len() > cur.len() || cur.iter().any(|c| !old.contains(c)) && !old.is_empty() {
                cur.iter().map(|(i, _)| *i).collect()
            } else {
                fresh
            };
        for i in ask {
            self.rip_send(dev, i, RipCommand::Request);
        }
        self.rip_send_all(dev);
    }

    pub(crate) fn on_rip_update(&mut self, dev: &str, generation: u64) {
        let now = self.now();
        let Some(r) = self.devices.get_mut(dev).and_then(|d| d.rip.as_mut()) else {
            return;
        };
        if r.generation != generation {
            return;
        }
        let mut changed = false;
        for e in r.db.values_mut() {
            if e.metric < RIP_INFINITY && now.saturating_sub(e.updated) >= RIP_INVALID {
                e.metric = RIP_INFINITY;
                e.updated = now;
                changed = true;
            }
        }
        r.db.retain(|_, e| e.metric < RIP_INFINITY || now.saturating_sub(e.updated) < RIP_GARBAGE);
        if changed {
            self.rebuild_dyn_routes(dev);
        }
        self.rip_send_all(dev);
        self.sched.schedule_in(
            RIP_UPDATE,
            Priority::Network,
            Ev::RipUpdate {
                dev: dev.to_owned(),
                generation,
            },
        );
    }

    fn rip_send_all(&mut self, dev: &str) {
        let ifaces: Vec<usize> = self
            .devices
            .get(dev)
            .and_then(|d| d.rip.as_ref())
            .map_or_default(|r| r.active.iter().map(|(i, _)| *i).collect());
        for i in ifaces {
            self.rip_send(dev, i, RipCommand::Response);
        }
    }

    /// Paquete RIP para una interfaz (con horizonte dividido). `None` si es pasiva.
    fn rip_frame(&self, dev: &str, iface: usize, command: RipCommand) -> Option<Frame> {
        let d = self.devices.get(dev)?;
        let r = d.rip.as_ref()?;
        let x = d.l3.get(iface)?;
        let addr = x.addr?;
        if passive(&r.passive, &x.name) {
            return None;
        }
        let mut routes = BTreeMap::new();
        if command == RipCommand::Response {
            for (prefix, e) in &r.db {
                if e.iface != Some(iface) {
                    routes.insert(*prefix, e.metric.min(RIP_INFINITY));
                }
            }
            for (i, a) in &r.active {
                if *i != iface {
                    routes.insert(a.prefix(), 0);
                }
            }
        }
        let routes = routes
            .into_iter()
            .map(|(prefix, metric)| RipRoute { prefix, metric })
            .collect();
        let pkt = Ipv4 {
            src: addr.ip,
            dst: IP_RIP,
            ttl: 1,
            id: 0,
            payload: IpPayload::Udp(Udp {
                src_port: PORT_RIP,
                dst_port: PORT_RIP,
                app: App::Rip(Rip { command, routes }),
            }),
        };
        Some(self.mcast_frame(dev, iface, IP_RIP, pkt))
    }

    fn rip_send(&mut self, dev: &str, iface: usize, command: RipCommand) {
        let Some(mut frame) = self.rip_frame(dev, iface, command) else {
            return;
        };
        if let (Some(d), L3::Ipv4(ip)) = (self.devices.get_mut(dev), &mut frame.payload) {
            ip.id = d.alloc_ip_id();
        }
        let n = match &frame.payload {
            L3::Ipv4(Ipv4 {
                payload:
                    IpPayload::Udp(Udp {
                        app: App::Rip(r), ..
                    }),
                ..
            }) => r.routes.len(),
            _ => 0,
        };
        let code = match command {
            RipCommand::Request => "rip-request-sent",
            RipCommand::Response => "rip-update-sent",
        };
        let name = self.iface_name(dev, iface);
        self.trace_if(
            dev,
            iface,
            Direction::Out,
            &frame,
            code,
            vec![name, n.to_string()],
        );
        let L3::Ipv4(pkt) = frame.payload else {
            return;
        };
        self.l3_emit(dev, iface, frame.dst, L3::Ipv4(pkt));
    }

    /// Mensaje RIP recibido. Devuelve `false` si el equipo no ejecuta RIP en la interfaz.
    pub(crate) fn on_rip(
        &mut self,
        dev: &str,
        iface: usize,
        frame: &Frame,
        ip: &Ipv4,
        rip: &Rip,
    ) -> bool {
        let now = self.now();
        let Some(d) = self.devices.get(dev) else {
            return false;
        };
        let Some(r) = d.rip.as_ref() else {
            return false;
        };
        let Some(&(_, addr)) = r.active.iter().find(|(i, _)| *i == iface) else {
            return false;
        };
        if !addr.prefix().contains(ip.src) || addr.ip == ip.src {
            self.trace_if(
                dev,
                iface,
                Direction::Drop,
                frame,
                "rip-foreign-source",
                vec![ip.src.to_string()],
            );
            return true;
        }
        if rip.command == RipCommand::Request {
            self.trace_if(
                dev,
                iface,
                Direction::In,
                frame,
                "rip-request-received",
                vec![ip.src.to_string()],
            );
            self.rip_send(dev, iface, RipCommand::Response);
            return true;
        }
        let connected: Vec<bool> = rip
            .routes
            .iter()
            .map(|rt| self.connected_prefix(dev, rt.prefix))
            .collect();
        let mut changed = 0usize;
        if let Some(r) = self.devices.get_mut(dev).and_then(|d| d.rip.as_mut()) {
            for (rt, conn) in rip.routes.iter().zip(connected) {
                if conn {
                    continue;
                }
                let metric = rt.metric.saturating_add(1).min(RIP_INFINITY);
                match r.db.get_mut(&rt.prefix) {
                    None if metric < RIP_INFINITY => {
                        r.db.insert(
                            rt.prefix,
                            RipEntry {
                                metric,
                                next_hop: ip.src,
                                iface: Some(iface),
                                updated: now,
                            },
                        );
                        changed += 1;
                    }
                    Some(e) if e.next_hop == ip.src && e.iface == Some(iface) => {
                        if metric < RIP_INFINITY || e.metric < RIP_INFINITY {
                            e.updated = now;
                        }
                        if e.metric != metric {
                            e.metric = metric;
                            changed += 1;
                        }
                    }
                    Some(e) if metric < e.metric => {
                        *e = RipEntry {
                            metric,
                            next_hop: ip.src,
                            iface: Some(iface),
                            updated: now,
                        };
                        changed += 1;
                    }
                    None | Some(_) => {}
                }
            }
        }
        let args = vec![
            ip.src.to_string(),
            rip.routes.len().to_string(),
            changed.to_string(),
        ];
        self.trace_if(
            dev,
            iface,
            Direction::In,
            frame,
            "rip-update-received",
            args,
        );
        if changed > 0 {
            self.rebuild_dyn_routes(dev);
            // Actualización disparada.
            self.rip_send_all(dev);
        }
        true
    }

    // ----------------------------------------------------------------- OSPF

    /// Coste OSPF de una interfaz: `ip ospf cost` o 100 Mbit/s entre el ancho de banda.
    fn ospf_cost(&self, dev: &str, iface: usize) -> u32 {
        let Some(d) = self.devices.get(dev) else {
            return 1;
        };
        let Some(x) = d.l3.get(iface) else {
            return 1;
        };
        let port = match x.kind {
            L3Kind::Phys(p) | L3Kind::Sub { port: p, .. } => Some(p),
            L3Kind::Svi(_) => None,
        };
        let cfg = match x.kind {
            L3Kind::Phys(p) => d
                .ports
                .get(p)
                .and_then(|p| d.config().interfaces.get(&p.id))
                .and_then(|c| c.ospf_cost),
            _ => None,
        };
        if let Some(c) = cfg {
            return c.max(1);
        }
        let Some(p) = port.and_then(|p| d.schema.ports.get(p)) else {
            return 1;
        };
        if p.media == PortMedia::Serial {
            return 64;
        }
        (OSPF_REFERENCE_MBPS / p.speed_mbps.max(1)).max(1)
    }

    fn ospf_refresh(&mut self, dev: &str) {
        let Some(o) = self.devices.get(dev).and_then(|d| d.ospf.as_ref()) else {
            return;
        };
        let started = o.started;
        let old = o.active.clone();
        let probe = o.clone();
        let cur = self.up_ifaces(dev, |_, a| probe.covers(a.ip));
        if !started {
            let generation = self.fresh_gen();
            let rid = probe.configured_id.unwrap_or_else(|| {
                self.devices
                    .get(dev)
                    .and_then(|d| d.l3.iter().filter_map(|x| x.addr.map(|a| a.ip)).max())
                    .unwrap_or(Ipv4Addr::UNSPECIFIED)
            });
            if let Some(o) = self.devices.get_mut(dev).and_then(|d| d.ospf.as_mut()) {
                o.started = true;
                o.generation = generation;
                o.router_id = rid;
            }
            self.sched.schedule_in(
                SimTime::ZERO,
                Priority::Network,
                Ev::OspfHello {
                    dev: dev.to_owned(),
                    generation,
                },
            );
        }
        if cur == old {
            return;
        }
        let cur_set: BTreeSet<usize> = cur.iter().map(|(i, _)| *i).collect();
        let mut dropped = Vec::new();
        if let Some(o) = self.devices.get_mut(dev).and_then(|d| d.ospf.as_mut()) {
            o.neighbors.retain(|(i, rid), _| {
                let keep = cur_set.contains(i);
                if !keep {
                    dropped.push((*i, *rid));
                }
                keep
            });
            o.active.clone_from(&cur);
        }
        for (i, rid) in &dropped {
            if let Some(f) = self.ospf_hello_frame(dev, *i) {
                let name = self.iface_name(dev, *i);
                self.trace_if(
                    dev,
                    *i,
                    Direction::Drop,
                    &f,
                    "ospf-neighbor-down",
                    vec![rid.to_string(), name],
                );
            }
        }
        self.ospf_originate(dev);
        self.ospf_spf(dev, cur.first().map(|(i, _)| *i));
        if started {
            for (i, _) in &cur {
                if !old.iter().any(|(j, _)| j == i) {
                    self.ospf_send_hello(dev, *i);
                }
            }
        }
    }

    pub(crate) fn on_ospf_dead(&mut self, dev: &str, iface: usize, rid: Ipv4Addr, heard: SimTime) {
        let Some(o) = self.devices.get_mut(dev).and_then(|d| d.ospf.as_mut()) else {
            return;
        };
        if o.neighbors
            .get(&(iface, rid))
            .is_none_or(|n| n.last != heard)
        {
            return;
        }
        o.neighbors.remove(&(iface, rid));
        if let Some(f) = self.ospf_hello_frame(dev, iface) {
            let args = vec![rid.to_string(), self.iface_name(dev, iface)];
            self.trace_if(dev, iface, Direction::Drop, &f, "ospf-dead-timer", args);
        }
        self.ospf_originate(dev);
        self.ospf_spf(dev, Some(iface));
    }

    pub(crate) fn on_ospf_hello(&mut self, dev: &str, generation: u64) {
        let Some(o) = self.devices.get(dev).and_then(|d| d.ospf.as_ref()) else {
            return;
        };
        if o.generation != generation {
            return;
        }
        let ifaces: Vec<usize> = o.active.iter().map(|(i, _)| *i).collect();
        for i in ifaces {
            self.ospf_send_hello(dev, i);
        }
        self.sched.schedule_in(
            OSPF_HELLO,
            Priority::Network,
            Ev::OspfHello {
                dev: dev.to_owned(),
                generation,
            },
        );
    }

    /// DR y BDR del segmento (solo informativo): mayor router-id.
    fn ospf_dr(&self, dev: &str, iface: usize) -> (Ipv4Addr, Ipv4Addr) {
        let Some(d) = self.devices.get(dev) else {
            return (Ipv4Addr::UNSPECIFIED, Ipv4Addr::UNSPECIFIED);
        };
        let (Some(o), Some(x)) = (d.ospf.as_ref(), d.l3.get(iface)) else {
            return (Ipv4Addr::UNSPECIFIED, Ipv4Addr::UNSPECIFIED);
        };
        if x.p2p {
            return (Ipv4Addr::UNSPECIFIED, Ipv4Addr::UNSPECIFIED);
        }
        let mut cands: Vec<(Ipv4Addr, Ipv4Addr)> = o
            .neighbors
            .iter()
            .filter(|((i, _), n)| *i == iface && n.state == NeighborState::Full)
            .map(|((_, rid), n)| (*rid, n.ip))
            .collect();
        if let Some(a) = x.addr {
            cands.push((o.router_id, a.ip));
        }
        cands.sort_by_key(|c| std::cmp::Reverse(c.0));
        let dr = cands.first().map_or(Ipv4Addr::UNSPECIFIED, |c| c.1);
        let bdr = cands.get(1).map_or(Ipv4Addr::UNSPECIFIED, |c| c.1);
        (dr, bdr)
    }

    fn ospf_packet(&self, dev: &str, iface: usize, body: OspfBody) -> Option<Frame> {
        let d = self.devices.get(dev)?;
        let o = d.ospf.as_ref()?;
        let addr = d.l3.get(iface)?.addr?;
        let pkt = Ipv4 {
            src: addr.ip,
            dst: IP_OSPF,
            ttl: 1,
            id: 0,
            payload: IpPayload::Ospf(Ospf {
                router_id: o.router_id,
                area: 0,
                body,
            }),
        };
        Some(self.mcast_frame(dev, iface, IP_OSPF, pkt))
    }

    fn ospf_hello_frame(&self, dev: &str, iface: usize) -> Option<Frame> {
        let d = self.devices.get(dev)?;
        let o = d.ospf.as_ref()?;
        let addr = d.l3.get(iface)?.addr?;
        let neighbors = o
            .neighbors
            .keys()
            .filter(|(i, _)| *i == iface)
            .map(|(_, rid)| *rid)
            .collect();
        let (dr, bdr) = self.ospf_dr(dev, iface);
        self.ospf_packet(
            dev,
            iface,
            OspfBody::Hello {
                mask_len: addr.len,
                hello_s: 10,
                dead_s: 40,
                priority: 1,
                dr,
                bdr,
                neighbors,
            },
        )
    }

    fn ospf_emit(
        &mut self,
        dev: &str,
        iface: usize,
        mut frame: Frame,
        code: &'static str,
        args: Vec<String>,
    ) {
        if let (Some(d), L3::Ipv4(ip)) = (self.devices.get_mut(dev), &mut frame.payload) {
            ip.id = d.alloc_ip_id();
        }
        self.trace_if(dev, iface, Direction::Out, &frame, code, args);
        let dst = frame.dst;
        self.l3_emit(dev, iface, dst, frame.payload);
    }

    fn ospf_send_hello(&mut self, dev: &str, iface: usize) {
        let name = self.iface_name(dev, iface);
        let is_passive = self
            .devices
            .get(dev)
            .and_then(|d| d.ospf.as_ref())
            .is_some_and(|o| passive(&o.passive, &name));
        if is_passive {
            return;
        }
        if let Some(f) = self.ospf_hello_frame(dev, iface) {
            self.ospf_emit(dev, iface, f, "ospf-hello-sent", vec![name]);
        }
    }

    fn ospf_send_lsas(&mut self, dev: &str, iface: usize, lsas: Vec<Lsa>) {
        if lsas.is_empty() {
            return;
        }
        let n = lsas.len().to_string();
        if let Some(f) = self.ospf_packet(dev, iface, OspfBody::Update { lsas }) {
            let name = self.iface_name(dev, iface);
            self.ospf_emit(dev, iface, f, "ospf-lsu-sent", vec![name, n]);
        }
    }

    /// Interfaces con al menos una adyacencia completa.
    fn ospf_flood_ifaces(&self, dev: &str, except: Option<usize>) -> Vec<usize> {
        let Some(o) = self.devices.get(dev).and_then(|d| d.ospf.as_ref()) else {
            return Vec::new();
        };
        let set: BTreeSet<usize> = o
            .neighbors
            .iter()
            .filter(|(_, n)| n.state == NeighborState::Full)
            .map(|((i, _), _)| *i)
            .filter(|i| Some(*i) != except)
            .collect();
        set.into_iter().collect()
    }

    /// Genera y difunde el LSA propio.
    fn ospf_originate(&mut self, dev: &str) {
        let Some(o) = self.devices.get(dev).and_then(|d| d.ospf.as_ref()) else {
            return;
        };
        let rid = o.router_id;
        let active = o.active.clone();
        let mut links = Vec::new();
        for (i, a) in &active {
            let cost = self.ospf_cost(dev, *i);
            links.push(LsaLink::Stub {
                prefix: a.prefix(),
                cost,
            });
            for ((j, nrid), n) in &o.neighbors {
                if j == i && n.state == NeighborState::Full {
                    links.push(LsaLink::Router { id: *nrid, cost });
                }
            }
        }
        links.sort();
        links.dedup();
        let Some(o) = self.devices.get_mut(dev).and_then(|d| d.ospf.as_mut()) else {
            return;
        };
        o.seq += 1;
        let lsa = Lsa {
            router: rid,
            seq: o.seq,
            links,
        };
        o.lsdb.insert(rid, lsa.clone());
        for i in self.ospf_flood_ifaces(dev, None) {
            self.ospf_send_lsas(dev, i, vec![lsa.clone()]);
        }
    }

    /// Dijkstra sobre la base de datos. `at` es la interfaz para la traza.
    fn ospf_spf(&mut self, dev: &str, at: Option<usize>) {
        let Some(o) = self.devices.get(dev).and_then(|d| d.ospf.as_ref()) else {
            return;
        };
        let me = o.router_id;
        let lsdb = o.lsdb.clone();
        let links_to = |a: Ipv4Addr, b: Ipv4Addr| {
            lsdb.get(&a).is_some_and(|l| {
                l.links
                    .iter()
                    .any(|k| matches!(k, LsaLink::Router { id, .. } if *id == b))
            })
        };
        // Primer salto hacia cada vecino directo: (coste, interfaz, IP).
        let mut direct: BTreeMap<Ipv4Addr, (u32, usize, Ipv4Addr)> = BTreeMap::new();
        for ((i, rid), n) in &o.neighbors {
            if n.state != NeighborState::Full || !links_to(*rid, me) {
                continue;
            }
            let c = self.ospf_cost(dev, *i);
            let cand = (c, *i, n.ip);
            if direct.get(rid).is_none_or(|d| cand < *d) {
                direct.insert(*rid, cand);
            }
        }
        // (coste, router) -> primer salto
        let mut dist: BTreeMap<Ipv4Addr, (u32, Option<(usize, Ipv4Addr)>)> = BTreeMap::new();
        let mut queue: BTreeSet<(u32, Ipv4Addr)> = BTreeSet::new();
        dist.insert(me, (0, None));
        queue.insert((0, me));
        let mut done = BTreeSet::new();
        while let Some((cost, u)) = queue.pop_first() {
            if !done.insert(u) {
                continue;
            }
            let fh_u = dist.get(&u).and_then(|d| d.1);
            let edges: Vec<(Ipv4Addr, u32, Option<Hop>)> = if u == me {
                direct
                    .iter()
                    .map(|(v, (c, i, ip))| (*v, *c, Some((*i, *ip))))
                    .collect()
            } else {
                lsdb.get(&u).map_or_default(|l| {
                    l.links
                        .iter()
                        .filter_map(|k| match k {
                            LsaLink::Router { id, cost } if links_to(*id, u) => {
                                Some((*id, *cost, fh_u))
                            }
                            _ => None,
                        })
                        .collect()
                })
            };
            for (v, c, fh) in edges {
                let nc = cost.saturating_add(c);
                if dist.get(&v).is_none_or(|d| nc < d.0) {
                    dist.insert(v, (nc, fh));
                    queue.insert((nc, v));
                }
            }
        }
        let mut best: BTreeMap<Prefix, (u32, usize, Ipv4Addr)> = BTreeMap::new();
        for (r, (cost, fh)) in &dist {
            let Some((iface, nh)) = fh else { continue };
            let Some(l) = lsdb.get(r) else { continue };
            for k in &l.links {
                if let LsaLink::Stub { prefix, cost: c } = k {
                    let total = cost.saturating_add(*c);
                    if best.get(prefix).is_none_or(|b| total < b.0) {
                        best.insert(*prefix, (total, *iface, *nh));
                    }
                }
            }
        }
        let routes: Vec<DynRoute> = best
            .into_iter()
            .filter(|(p, _)| !self.connected_prefix(dev, *p))
            .map(|(prefix, (metric, iface, next_hop))| DynRoute {
                source: RouteSource::Ospf,
                prefix,
                next_hop,
                iface,
                metric,
            })
            .collect();
        let Some(o) = self.devices.get_mut(dev).and_then(|d| d.ospf.as_mut()) else {
            return;
        };
        if o.routes == routes {
            return;
        }
        o.routes = routes;
        let n = o.routes.len().to_string();
        self.rebuild_dyn_routes(dev);
        if let Some(i) = at
            && let Some(f) = self.ospf_hello_frame(dev, i)
        {
            self.trace_if(dev, i, Direction::In, &f, "ospf-spf", vec![n]);
        }
    }

    /// Paquete OSPF recibido.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn on_ospf(
        &mut self,
        dev: &str,
        iface: usize,
        frame: &Frame,
        ip: &Ipv4,
        pkt: &Ospf,
    ) {
        let now = self.now();
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let Some(o) = d.ospf.as_ref() else {
            return;
        };
        let Some(&(_, addr)) = o.active.iter().find(|(i, _)| *i == iface) else {
            return;
        };
        let name = d.l3.get(iface).map_or_default(|x| x.name.clone());
        if passive(&o.passive, &name) {
            return;
        }
        let me = o.router_id;
        if pkt.area != 0 {
            let args = vec![pkt.area.to_string()];
            self.trace_if(
                dev,
                iface,
                Direction::Drop,
                frame,
                "ospf-area-mismatch",
                args,
            );
            return;
        }
        if pkt.router_id == me {
            let args = vec![me.to_string()];
            self.trace_if(
                dev,
                iface,
                Direction::Drop,
                frame,
                "ospf-duplicate-rid",
                args,
            );
            return;
        }
        match &pkt.body {
            OspfBody::Hello {
                mask_len,
                hello_s,
                dead_s,
                neighbors,
                ..
            } => {
                if *mask_len != addr.len || *hello_s != 10 || *dead_s != 40 {
                    let args = vec![ip.src.to_string()];
                    self.trace_if(
                        dev,
                        iface,
                        Direction::Drop,
                        frame,
                        "ospf-hello-mismatch",
                        args,
                    );
                    return;
                }
                let key = (iface, pkt.router_id);
                let sees_me = neighbors.contains(&me);
                let mut fresh = false;
                let mut full_now = false;
                let mut lost = false;
                if let Some(o) = self.devices.get_mut(dev).and_then(|d| d.ospf.as_mut()) {
                    let n = o.neighbors.entry(key).or_insert_with(|| {
                        fresh = true;
                        Neighbor {
                            ip: ip.src,
                            state: NeighborState::Init,
                            last: now,
                        }
                    });
                    n.last = now;
                    n.ip = ip.src;
                    match (sees_me, n.state) {
                        (true, NeighborState::Init) => {
                            n.state = NeighborState::Full;
                            full_now = true;
                        }
                        (false, NeighborState::Full) => {
                            n.state = NeighborState::Init;
                            lost = true;
                        }
                        _ => {}
                    }
                }
                self.sched.schedule_in(
                    OSPF_DEAD,
                    Priority::Network,
                    Ev::OspfDead {
                        dev: dev.to_owned(),
                        iface,
                        rid: pkt.router_id,
                        heard: now,
                    },
                );
                let rid = pkt.router_id.to_string();
                let code = if fresh {
                    "ospf-new-neighbor"
                } else {
                    "ospf-hello-received"
                };
                self.trace_if(
                    dev,
                    iface,
                    Direction::In,
                    frame,
                    code,
                    vec![rid.clone(), name.clone()],
                );
                if full_now {
                    self.trace_if(
                        dev,
                        iface,
                        Direction::In,
                        frame,
                        "ospf-full",
                        vec![rid, name],
                    );
                    let lsas: Vec<Lsa> = self
                        .devices
                        .get(dev)
                        .and_then(|d| d.ospf.as_ref())
                        .map_or_default(|o| o.lsdb.values().cloned().collect());
                    self.ospf_send_lsas(dev, iface, lsas);
                }
                if fresh || full_now {
                    // Respuesta inmediata para que el vecino nos vea sin esperar 10 s.
                    self.ospf_send_hello(dev, iface);
                }
                if full_now || lost {
                    self.ospf_originate(dev);
                    self.ospf_spf(dev, Some(iface));
                }
            }
            OspfBody::Update { lsas } => {
                let mut fresh = Vec::new();
                let mut reoriginate = false;
                if let Some(o) = self.devices.get_mut(dev).and_then(|d| d.ospf.as_mut()) {
                    for l in lsas {
                        if l.router == me {
                            if l.seq >= o.seq {
                                o.seq = l.seq;
                                reoriginate = true;
                            }
                            continue;
                        }
                        if o.lsdb.get(&l.router).is_none_or(|s| l.seq > s.seq) {
                            o.lsdb.insert(l.router, l.clone());
                            fresh.push(l.clone());
                        }
                    }
                }
                let args = vec![
                    ip.src.to_string(),
                    lsas.len().to_string(),
                    fresh.len().to_string(),
                ];
                self.trace_if(dev, iface, Direction::In, frame, "ospf-lsu-received", args);
                if !fresh.is_empty() {
                    for i in self.ospf_flood_ifaces(dev, Some(iface)) {
                        self.ospf_send_lsas(dev, i, fresh.clone());
                    }
                }
                if reoriginate {
                    self.ospf_originate(dev);
                }
                if !fresh.is_empty() || reoriginate {
                    self.ospf_spf(dev, Some(iface));
                }
            }
        }
    }

    pub(crate) fn ospf_table(&self, dev: &str) -> Option<OspfTable> {
        let d = self.devices.get(dev)?;
        let o = d.ospf.as_ref()?;
        let now = self.now();
        Some(OspfTable {
            process_id: o.process_id,
            router_id: o.router_id.to_string(),
            neighbors: o
                .neighbors
                .iter()
                .map(|((i, rid), n)| {
                    let (dr, bdr) = self.ospf_dr(dev, *i);
                    let p2p = d.l3.get(*i).is_some_and(|x| x.p2p);
                    let role = if p2p {
                        "-"
                    } else if n.ip == dr {
                        "DR"
                    } else if n.ip == bdr {
                        "BDR"
                    } else {
                        "DROTHER"
                    };
                    OspfNeighborRow {
                        router_id: rid.to_string(),
                        address: n.ip.to_string(),
                        iface: d.l3.get(*i).map_or_default(|x| x.name.clone()),
                        state: match n.state {
                            NeighborState::Init => "init",
                            NeighborState::Full => "full",
                        },
                        role,
                        dead_s: OSPF_DEAD
                            .saturating_sub(now.saturating_sub(n.last))
                            .as_nanos()
                            / 1_000_000_000,
                    }
                })
                .collect(),
            lsas: u32::try_from(o.lsdb.len()).unwrap_or(u32::MAX),
        })
    }
}
