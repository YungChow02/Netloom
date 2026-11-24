//! Enrutamiento dinámico: `RIPv2` y la tabla de rutas aprendidas (OSPF está en `ospf.rs`).
//!
//! `RIPv2`:
//! - Actualizaciones completas cada 30 s a 224.0.0.9 y actualizaciones disparadas cuando
//!   cambia algo. Horizonte dividido. Métrica en saltos; 16 es inalcanzable.
//! - Una ruta sin refrescar 180 s queda inválida (16) y se borra 60 s después.
//! - `network` con clase; se comporta siempre como `no auto-summary`.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;

use netsim_schema::DeviceConfig;

use crate::addr::{IfaceAddr, MacAddr, Prefix, parse_ipv4};
use crate::addr6::NetPrefix;
use crate::api::Direction;
use crate::core::{Core, Ev};
use crate::ipv6::DynRoute6;
use crate::ospf::{AD_OSPF, Fam};
use crate::packet::{
    App, Frame, IP_RIP, IpPayload, Ipv4, L3, PORT_RIP, Rip, RipCommand, RipRoute, Udp,
};
use crate::{Priority, SimTime};

pub const RIP_UPDATE: SimTime = SimTime::from_secs(30);
pub const RIP_INVALID: SimTime = SimTime::from_secs(180);
/// Tiempo que una ruta inválida sigue anunciándose como inalcanzable antes de borrarse.
pub const RIP_GARBAGE: SimTime = SimTime::from_secs(60);
pub const RIP_INFINITY: u8 = 16;
pub const AD_RIP: u8 = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteSource {
    Rip,
    /// `inter`: ruta entre áreas.
    Ospf {
        inter: bool,
    },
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
            RouteSource::Ospf { .. } => AD_OSPF,
        }
    }

    pub fn code(&self) -> &'static str {
        match self.source {
            RouteSource::Rip => "R",
            RouteSource::Ospf { inter: false } => "O",
            RouteSource::Ospf { inter: true } => "O IA",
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

fn passive(list: &[String], name: &str) -> bool {
    list.iter().any(|p| p.eq_ignore_ascii_case(name))
}

impl Core {
    /// Arranca los protocolos de enrutamiento y les avisa de los cambios de interfaces.
    pub(crate) fn routing_refresh(&mut self) {
        let devs: Vec<String> = self
            .devices
            .values()
            .filter(|d| d.rip.is_some() || d.ospf.is_some() || d.ospf3.is_some())
            .map(|d| d.id.clone())
            .collect();
        for dev in devs {
            self.rip_refresh(&dev);
            self.ospf_refresh(&dev, Fam::V4);
            self.ospf_refresh(&dev, Fam::V6);
        }
    }

    /// Junta las rutas de los protocolos en la tabla del dispositivo.
    pub(crate) fn rebuild_dyn_routes(&mut self, dev: &str) {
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
            for r in &o.routes {
                if let (NetPrefix::V4(prefix), std::net::IpAddr::V4(next_hop)) =
                    (r.prefix, r.next_hop)
                {
                    routes.push(DynRoute {
                        source: RouteSource::Ospf { inter: r.inter },
                        prefix,
                        next_hop,
                        iface: r.iface,
                        metric: r.metric,
                    });
                }
            }
        }
        d.dyn_routes = routes;
        let mut routes6 = Vec::new();
        if let Some(o) = &d.ospf3 {
            for r in &o.routes {
                if let (NetPrefix::V6(prefix), std::net::IpAddr::V6(next_hop)) =
                    (r.prefix, r.next_hop)
                {
                    routes6.push(DynRoute6 {
                        prefix,
                        next_hop,
                        iface: r.iface,
                        metric: r.metric,
                        inter: r.inter,
                    });
                }
            }
        }
        d.dyn_routes6 = routes6;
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
}
