//! Núcleo de la simulación: topología en ejecución y procesamiento de eventos
//! (enlaces, conmutación, ARP, IPv4, ICMP y ping).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::net::Ipv4Addr;

use netsim_schema::{CableKind, Device, DeviceConfig, Link, Locale, PortMedia, ProjectFile};

use crate::addr::MacAddr;
use crate::api::{
    ArpRow, Decision, DeviceTables, Direction, Hop, LinkInfo, LinkStatus, MacRow, Out, RouteRow,
    TraceEntry,
};
use crate::device::{
    ARP_TTL, ArpEntry, DeviceRt, MAC_TTL, MacEntry, Pending, PingJob, PingStyle, Role,
};
use crate::packet::{Arp, ArpOp, ECHO_DATA_BYTES, Frame, Icmp, Ipv4, L3, Quoted, Unreachable};
use crate::{Priority, Scheduler, SimRng, SimTime};

/// Retardo de cada cable (tiempo virtual).
pub const LINK_DELAY: SimTime = SimTime::from_millis(1);
/// Tiempo que un enlace pasa negociando antes de quedar activo.
pub const NEGOTIATION: SimTime = SimTime::from_millis(100);
pub const ARP_RETRY: SimTime = SimTime::from_secs(1);
pub const ARP_ATTEMPTS: u8 = 3;
pub const PING_INTERVAL: SimTime = SimTime::from_secs(1);
pub const PING_TIMEOUT: SimTime = SimTime::from_secs(2);

/// Elige el texto según el idioma de la sesión.
pub(crate) fn tr(lang: Locale, es: &'static str, en: &'static str) -> &'static str {
    match lang {
        Locale::Es => es,
        Locale::En => en,
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Ev {
    Arrive {
        dev: String,
        port: usize,
        frame: Frame,
        hop: u64,
    },
    LinkReady {
        link: String,
        generation: u64,
    },
    ArpTimeout {
        dev: String,
        ip: Ipv4Addr,
        attempt: u8,
    },
    PingSend {
        dev: String,
        job: u64,
    },
    PingTimeout {
        dev: String,
        job: u64,
        seq: u16,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct LinkRt {
    pub id: String,
    pub a: (String, usize),
    pub b: (String, usize),
    pub cable: CableKind,
    pub state: LinkStatus,
    pub reason: Option<&'static str>,
    pub generation: u64,
}

impl LinkRt {
    fn info(&self) -> LinkInfo {
        LinkInfo {
            link: self.id.clone(),
            state: self.state,
            reason: self.reason,
        }
    }
}

#[derive(Clone, Copy)]
enum PingOutcome {
    Reply {
        from: Ipv4Addr,
        rtt_ns: u64,
        ttl: u8,
    },
    Timeout,
    Unreachable {
        from: Ipv4Addr,
    },
    TtlExpired {
        from: Ipv4Addr,
    },
    NoRoute,
}

#[derive(Clone, Debug)]
pub(crate) struct Core {
    pub sched: Scheduler<Ev>,
    pub rng: SimRng,
    pub devices: BTreeMap<String, DeviceRt>,
    pub links: BTreeMap<String, LinkRt>,
    port_links: BTreeMap<(String, usize), String>,
    pub lang: Locale,
    pub outbox: Vec<Out>,
    pub processed: u64,
    next_hop: u64,
    next_job: u64,
    pub inflight: BTreeMap<u64, Hop>,
    /// Durante la re-simulación (retroceder) no se emiten eventos hacia la UI.
    pub mute: bool,
}

fn cable_medium(c: CableKind) -> PortMedia {
    match c {
        CableKind::CopperStraight | CableKind::CopperCross => PortMedia::Copper,
        CableKind::Fiber => PortMedia::Fiber,
        CableKind::SerialDceDte => PortMedia::Serial,
        CableKind::Wireless => PortMedia::Wireless,
    }
}

fn ms_text(ns: u64) -> String {
    if ns < 1_000_000 {
        "<1 ms".to_owned()
    } else {
        format!("{} ms", ns / 1_000_000)
    }
}

impl Core {
    pub fn new(seed: &str) -> Self {
        Self {
            sched: Scheduler::new(),
            rng: SimRng::from_seed_str(seed),
            devices: BTreeMap::new(),
            links: BTreeMap::new(),
            port_links: BTreeMap::new(),
            lang: Locale::Es,
            outbox: Vec::new(),
            processed: 0,
            next_hop: 1,
            next_job: 1,
            inflight: BTreeMap::new(),
            mute: false,
        }
    }

    pub fn from_project(p: &ProjectFile) -> Self {
        let mut c = Self::new(&p.sim.seed);
        c.lang = p.meta.locale;
        for d in p.devices.values() {
            c.devices
                .insert(d.id.clone(), DeviceRt::from_schema(d, None));
        }
        for l in p.links.values() {
            c.insert_link(l);
        }
        c.recompute_links(true);
        c
    }

    pub fn now(&self) -> SimTime {
        self.sched.now()
    }

    pub(crate) fn emit(&mut self, o: Out) {
        if !self.mute {
            self.outbox.push(o);
        }
    }

    pub(crate) fn out(&mut self, dev: &str, text: impl Into<String>) {
        if !self.mute {
            self.outbox.push(Out::Terminal {
                device: dev.to_owned(),
                text: text.into(),
            });
        }
    }

    // ---------------------------------------------------------------- topología

    pub fn upsert_device(&mut self, d: &Device) {
        let prev = self.devices.remove(&d.id);
        self.devices
            .insert(d.id.clone(), DeviceRt::from_schema(d, prev));
        self.reindex();
        self.recompute_links(false);
    }

    pub fn remove_device(&mut self, id: &str) {
        self.devices.remove(id);
        self.links.retain(|_, l| l.a.0 != id && l.b.0 != id);
        self.reindex();
        self.recompute_links(false);
    }

    pub fn upsert_link(&mut self, l: &Link) {
        self.links.remove(&l.id);
        self.insert_link(l);
        self.reindex();
        self.recompute_links(false);
    }

    pub fn remove_link(&mut self, id: &str) {
        if self.links.remove(id).is_some() {
            self.reindex();
        }
    }

    fn insert_link(&mut self, l: &Link) {
        let resolve = |dev: &str, port: &str| {
            self.devices
                .get(dev)
                .and_then(|d| d.port_index.get(port).copied())
        };
        let (Some(pa), Some(pb)) = (
            resolve(&l.a.device, &l.a.port),
            resolve(&l.b.device, &l.b.port),
        ) else {
            return;
        };
        self.links.insert(
            l.id.clone(),
            LinkRt {
                id: l.id.clone(),
                a: (l.a.device.clone(), pa),
                b: (l.b.device.clone(), pb),
                cable: l.cable,
                state: LinkStatus::Down,
                reason: Some("pending"),
                generation: 0,
            },
        );
        self.reindex();
    }

    fn reindex(&mut self) {
        self.port_links.clear();
        for l in self.links.values() {
            self.port_links.insert(l.a.clone(), l.id.clone());
            self.port_links.insert(l.b.clone(), l.id.clone());
        }
    }

    fn eligibility(&self, l: &LinkRt) -> Result<(), &'static str> {
        let (Some(a), Some(b)) = (self.devices.get(&l.a.0), self.devices.get(&l.b.0)) else {
            return Err("missing-device");
        };
        let (Some(pa), Some(pb)) = (a.ports.get(l.a.1), b.ports.get(l.b.1)) else {
            return Err("missing-device");
        };
        if !a.powered || !b.powered {
            return Err("powered-off");
        }
        let medium = cable_medium(l.cable);
        if pa.media != medium || pb.media != medium {
            return Err("media-mismatch");
        }
        if medium == PortMedia::Copper {
            let same_class = a.role.is_mdix() == b.role.is_mdix();
            let ok = match l.cable {
                CableKind::CopperStraight => !same_class,
                _ => same_class,
            };
            if !ok {
                return Err("wrong-cable");
            }
        }
        if pa.shutdown || pb.shutdown {
            return Err("admin-down");
        }
        Ok(())
    }

    /// Recalcula el estado de todos los enlaces. Con `initial`, los enlaces válidos quedan
    /// activos de inmediato (al abrir un archivo); si no, pasan por "negociando".
    pub fn recompute_links(&mut self, initial: bool) {
        let ids: Vec<String> = self.links.keys().cloned().collect();
        for id in ids {
            let Some(link) = self.links.get(&id) else {
                continue;
            };
            let elig = self.eligibility(link);
            let (state, reason) = match elig {
                Err(r) => (LinkStatus::Down, Some(r)),
                Ok(()) => match link.state {
                    LinkStatus::Down if initial => (LinkStatus::Up, None),
                    LinkStatus::Down => (LinkStatus::Negotiating, None),
                    current => (current, None),
                },
            };
            let changed = link.state != state || link.reason != reason;
            if !changed && !initial {
                continue;
            }
            let ends = [link.a.clone(), link.b.clone()];
            let was = link.state;
            let mut schedule = None;
            if let Some(l) = self.links.get_mut(&id) {
                l.state = state;
                l.reason = reason;
                if state == LinkStatus::Negotiating && was != LinkStatus::Negotiating {
                    l.generation += 1;
                    schedule = Some(l.generation);
                }
            }
            if let Some(generation) = schedule {
                self.sched.schedule_in(
                    NEGOTIATION,
                    Priority::Physical,
                    Ev::LinkReady {
                        link: id.clone(),
                        generation,
                    },
                );
            }
            if state == LinkStatus::Down {
                for (dev, port) in ends {
                    if let Some(d) = self.devices.get_mut(&dev) {
                        d.mac_table.retain(|_, e| e.port != port);
                    }
                }
            }
            if let Some(l) = self.links.get(&id) {
                let info = l.info();
                self.emit(Out::LinkState(info));
            }
        }
    }

    pub fn link_infos(&self) -> Vec<LinkInfo> {
        self.links.values().map(LinkRt::info).collect()
    }

    fn link_up(&self, dev: &str, port: usize) -> bool {
        self.port_links
            .get(&(dev.to_owned(), port))
            .and_then(|id| self.links.get(id))
            .is_some_and(|l| l.state == LinkStatus::Up)
    }

    /// Interfaz utilizable para enrutar: encendida y con enlace activo.
    pub(crate) fn iface_up(&self, dev: &str, port: usize) -> bool {
        self.devices
            .get(dev)
            .is_some_and(|d| d.ports.get(port).is_some_and(|p| !p.shutdown))
            && self.link_up(dev, port)
    }

    // ---------------------------------------------------------------- eventos

    pub fn step(&mut self) -> bool {
        let Some(ev) = self.sched.pop() else {
            return false;
        };
        self.processed += 1;
        self.handle(ev.event);
        true
    }

    fn handle(&mut self, ev: Ev) {
        match ev {
            Ev::Arrive {
                dev,
                port,
                frame,
                hop,
            } => {
                self.inflight.remove(&hop);
                self.on_arrive(&dev, port, frame);
            }
            Ev::LinkReady { link, generation } => {
                let ok = self.links.get(&link).is_some_and(|l| {
                    l.generation == generation && l.state == LinkStatus::Negotiating
                });
                if ok && let Some(l) = self.links.get_mut(&link) {
                    l.state = LinkStatus::Up;
                    let info = l.info();
                    self.emit(Out::LinkState(info));
                }
            }
            Ev::ArpTimeout { dev, ip, attempt } => self.on_arp_timeout(&dev, ip, attempt),
            Ev::PingSend { dev, job } => self.on_ping_send(&dev, job),
            Ev::PingTimeout { dev, job, seq } => {
                let live = self
                    .devices
                    .get(&dev)
                    .and_then(|d| d.ping.as_ref())
                    .is_some_and(|j| j.job == job && j.outstanding.contains_key(&seq));
                if live {
                    self.ping_resolved(&dev, seq, PingOutcome::Timeout);
                }
            }
        }
    }

    fn port_name(&self, dev: &str, port: usize) -> String {
        self.devices
            .get(dev)
            .and_then(|d| d.ports.get(port))
            .map_or_default(|p| p.name.clone())
    }

    fn trace(
        &mut self,
        dev: &str,
        port: Option<usize>,
        direction: Direction,
        frame: &Frame,
        code: &'static str,
        args: Vec<String>,
    ) {
        if self.mute {
            return;
        }
        let port = port.map(|p| self.port_name(dev, p));
        let entry = TraceEntry {
            step: self.processed,
            time_ns: self.now().as_nanos(),
            device: dev.to_owned(),
            port,
            direction,
            protocol: frame.protocol(),
            layers: frame.layers(),
            decision: Decision { code, args },
        };
        self.outbox.push(Out::Trace(entry));
    }

    /// Pone una trama en el cable. Si el enlace no está activo, devuelve la trama.
    fn send(&mut self, dev: &str, port: usize, frame: Frame) -> Result<(), Frame> {
        let Some(lid) = self.port_links.get(&(dev.to_owned(), port)).cloned() else {
            return Err(frame);
        };
        let Some(l) = self.links.get(&lid) else {
            return Err(frame);
        };
        if l.state != LinkStatus::Up {
            return Err(frame);
        }
        let (odev, oport) = if l.a == (dev.to_owned(), port) {
            l.b.clone()
        } else {
            l.a.clone()
        };
        let hop_id = self.next_hop;
        self.next_hop += 1;
        let start = self.now();
        let end = start + LINK_DELAY;
        let hop = Hop {
            hop: hop_id,
            link: lid,
            from: dev.to_owned(),
            to: odev.clone(),
            start_ns: start.as_nanos(),
            end_ns: end.as_nanos(),
            protocol: frame.protocol(),
            step: self.processed,
        };
        self.inflight.insert(hop_id, hop.clone());
        self.emit(Out::PacketHop(hop));
        self.sched.schedule_at(
            end,
            Priority::Link,
            Ev::Arrive {
                dev: odev,
                port: oport,
                frame,
                hop: hop_id,
            },
        );
        Ok(())
    }

    fn send_or_trace(&mut self, dev: &str, port: usize, frame: Frame) {
        if let Err(frame) = self.send(dev, port, frame) {
            let name = self.port_name(dev, port);
            self.trace(
                dev,
                Some(port),
                Direction::Drop,
                &frame,
                "link-down",
                vec![name],
            );
        }
    }

    fn on_arrive(&mut self, dev: &str, port: usize, frame: Frame) {
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let port_ok = d.powered && d.ports.get(port).is_some_and(|p| !p.shutdown);
        let role = d.role;
        if !port_ok || !self.link_up(dev, port) {
            self.trace(
                dev,
                Some(port),
                Direction::Drop,
                &frame,
                "port-down",
                vec![],
            );
            return;
        }
        match role {
            Role::Switch => self.on_switch(dev, port, frame),
            Role::Host | Role::Router => self.on_l3(dev, port, &frame),
            Role::Inert => {
                self.trace(
                    dev,
                    Some(port),
                    Direction::Drop,
                    &frame,
                    "unsupported",
                    vec![],
                );
            }
        }
    }

    // ---------------------------------------------------------------- capa 2

    fn on_switch(&mut self, dev: &str, port: usize, frame: Frame) {
        let now = self.now();
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        if !frame.src.is_broadcast() {
            d.mac_table
                .insert(frame.src, MacEntry { port, learned: now });
        }
        let target = if frame.dst.is_broadcast() {
            None
        } else {
            d.mac_table
                .get(&frame.dst)
                .filter(|e| now.saturating_sub(e.learned) < MAC_TTL)
                .map(|e| e.port)
        };
        let nports = d.ports.len();
        match target {
            Some(p) if p == port => {
                self.trace(
                    dev,
                    Some(port),
                    Direction::Drop,
                    &frame,
                    "sw-filter",
                    vec![],
                );
            }
            Some(p) => {
                let name = self.port_name(dev, p);
                self.trace(
                    dev,
                    Some(port),
                    Direction::In,
                    &frame,
                    "sw-forward",
                    vec![frame.dst.to_string(), name],
                );
                self.send_or_trace(dev, p, frame);
            }
            None => {
                let outs: Vec<usize> = (0..nports)
                    .filter(|&p| p != port && self.iface_up(dev, p))
                    .collect();
                let code = if frame.dst.is_broadcast() {
                    "sw-flood-broadcast"
                } else {
                    "sw-flood-unknown"
                };
                self.trace(
                    dev,
                    Some(port),
                    Direction::In,
                    &frame,
                    code,
                    vec![outs.len().to_string()],
                );
                for p in outs {
                    // Los puertos ya se filtraron por enlace activo.
                    let _ = self.send(dev, p, frame.clone());
                }
            }
        }
    }

    // ---------------------------------------------------------------- capa 3

    fn on_l3(&mut self, dev: &str, port: usize, frame: &Frame) {
        let Some(p) = self.devices.get(dev).and_then(|d| d.ports.get(port)) else {
            return;
        };
        let (pmac, paddr) = (p.mac, p.addr);
        if frame.dst != pmac && !frame.dst.is_broadcast() {
            self.trace(
                dev,
                Some(port),
                Direction::Drop,
                frame,
                "frame-not-for-me",
                vec![],
            );
            return;
        }
        match frame.payload.clone() {
            L3::Arp(a) => self.on_arp(dev, port, frame, &a, pmac, paddr.map(|x| x.ip)),
            L3::Ipv4(ip) => {
                if paddr.is_none() {
                    self.trace(dev, Some(port), Direction::Drop, frame, "no-ip", vec![]);
                    return;
                }
                let (mine, router) = self.devices.get(dev).map_or((false, false), |d| {
                    (d.owns_ip(ip.dst), d.role == Role::Router)
                });
                if mine {
                    self.deliver_local(dev, port, frame, &ip);
                } else if router {
                    self.forward(dev, port, frame, ip);
                } else {
                    self.trace(
                        dev,
                        Some(port),
                        Direction::Drop,
                        frame,
                        "ip-not-for-me",
                        vec![ip.dst.to_string()],
                    );
                }
            }
        }
    }

    fn on_arp(
        &mut self,
        dev: &str,
        port: usize,
        frame: &Frame,
        a: &Arp,
        pmac: MacAddr,
        my_ip: Option<Ipv4Addr>,
    ) {
        let now = self.now();
        let Some(my_ip) = my_ip else {
            self.trace(dev, Some(port), Direction::Drop, frame, "arp-no-ip", vec![]);
            return;
        };
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        if a.target_ip != my_ip {
            // Solo refresca una entrada existente; no aprende de ARP ajenos.
            if let Some(e) = d.arp.get_mut(&a.sender_ip) {
                *e = ArpEntry {
                    mac: a.sender_mac,
                    port,
                    learned: now,
                };
            }
            self.trace(
                dev,
                Some(port),
                Direction::Drop,
                frame,
                "arp-not-for-me",
                vec![a.target_ip.to_string()],
            );
            return;
        }
        d.arp.insert(
            a.sender_ip,
            ArpEntry {
                mac: a.sender_mac,
                port,
                learned: now,
            },
        );
        match a.op {
            ArpOp::Request => {
                self.trace(
                    dev,
                    Some(port),
                    Direction::In,
                    frame,
                    "arp-reply-sent",
                    vec![my_ip.to_string(), a.sender_ip.to_string()],
                );
                let reply = Frame {
                    src: pmac,
                    dst: a.sender_mac,
                    payload: L3::Arp(Arp {
                        op: ArpOp::Reply,
                        sender_mac: pmac,
                        sender_ip: my_ip,
                        target_mac: a.sender_mac,
                        target_ip: a.sender_ip,
                    }),
                };
                self.send_or_trace(dev, port, reply);
            }
            ArpOp::Reply => {
                self.trace(
                    dev,
                    Some(port),
                    Direction::In,
                    frame,
                    "arp-learned",
                    vec![a.sender_ip.to_string(), a.sender_mac.to_string()],
                );
            }
        }
        self.flush_pending(dev, a.sender_ip);
    }

    fn flush_pending(&mut self, dev: &str, ip: Ipv4Addr) {
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(mac) = d.arp.get(&ip).map(|e| e.mac) else {
            return;
        };
        let Some(p) = d.pending.remove(&ip) else {
            return;
        };
        let src = d.ports[p.port].mac;
        for pkt in p.packets {
            self.send_or_trace(
                dev,
                p.port,
                Frame {
                    src,
                    dst: mac,
                    payload: L3::Ipv4(pkt),
                },
            );
        }
    }

    fn send_arp_request(&mut self, dev: &str, port: usize, target: Ipv4Addr, attempt: u8) {
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(p) = d.ports.get(port) else { return };
        let Some(my) = p.addr else { return };
        let frame = Frame {
            src: p.mac,
            dst: MacAddr::BROADCAST,
            payload: L3::Arp(Arp {
                op: ArpOp::Request,
                sender_mac: p.mac,
                sender_ip: my.ip,
                target_mac: MacAddr::ZERO,
                target_ip: target,
            }),
        };
        if let Some(pe) = d.pending.get_mut(&target) {
            pe.attempts = attempt;
        }
        self.trace(
            dev,
            Some(port),
            Direction::Out,
            &frame,
            "arp-request-sent",
            vec![target.to_string()],
        );
        self.send_or_trace(dev, port, frame);
        self.sched.schedule_in(
            ARP_RETRY,
            Priority::Network,
            Ev::ArpTimeout {
                dev: dev.to_owned(),
                ip: target,
                attempt,
            },
        );
    }

    fn on_arp_timeout(&mut self, dev: &str, ip: Ipv4Addr, attempt: u8) {
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(p) = d.pending.get(&ip) else { return };
        if p.attempts != attempt {
            return;
        }
        if attempt < ARP_ATTEMPTS {
            let port = p.port;
            self.send_arp_request(dev, port, ip, attempt + 1);
            return;
        }
        let Some(p) = d.pending.remove(&ip) else {
            return;
        };
        let router = d.role == Role::Router;
        let src_mac = d.ports[p.port].mac;
        let local: Vec<bool> = p.packets.iter().map(|k| d.owns_ip(k.src)).collect();
        if let Some(first) = p.packets.first() {
            let f = Frame {
                src: src_mac,
                dst: MacAddr::ZERO,
                payload: L3::Ipv4(first.clone()),
            };
            self.trace(
                dev,
                Some(p.port),
                Direction::Drop,
                &f,
                "arp-failed",
                vec![ip.to_string()],
            );
        }
        if router {
            for (pkt, is_local) in p.packets.into_iter().zip(local) {
                if !is_local {
                    self.icmp_error(dev, p.port, &pkt, |quoted| Icmp::DestUnreachable {
                        code: Unreachable::Host,
                        quoted,
                    });
                }
            }
        }
    }

    /// Ruta hacia `dst`: (puerto de salida, siguiente salto).
    pub(crate) fn route(&self, dev: &str, dst: Ipv4Addr) -> Option<(usize, Ipv4Addr)> {
        let d = self.devices.get(dev)?;
        match d.role {
            Role::Host => {
                let (i, a) = d
                    .ports
                    .iter()
                    .enumerate()
                    .find_map(|(i, p)| p.addr.map(|a| (i, a)))?;
                if a.prefix().contains(dst) {
                    Some((i, dst))
                } else {
                    let gw = d.gateway?;
                    a.prefix().contains(gw).then_some((i, gw))
                }
            }
            Role::Router => self.router_lookup(d, dst),
            Role::Switch | Role::Inert => None,
        }
    }

    /// Red conectada (en una interfaz activa) que contiene `ip`.
    fn connected_port(&self, d: &DeviceRt, ip: Ipv4Addr) -> Option<usize> {
        d.ports
            .iter()
            .enumerate()
            .filter(|(i, _)| self.iface_up(&d.id, *i))
            .filter_map(|(i, p)| p.addr.map(|a| (i, a)))
            .filter(|(_, a)| a.prefix().contains(ip))
            .max_by_key(|(_, a)| a.len)
            .map(|(i, _)| i)
    }

    /// Coincidencia más larga; a igual longitud gana la menor distancia administrativa.
    fn router_lookup(&self, d: &DeviceRt, dst: Ipv4Addr) -> Option<(usize, Ipv4Addr)> {
        // (longitud, distancia, puerto, siguiente salto)
        let mut best: Option<(u8, u8, usize, Ipv4Addr)> = None;
        let mut consider = |cand: (u8, u8, usize, Ipv4Addr)| {
            let better = match best {
                None => true,
                Some(b) => cand.0 > b.0 || (cand.0 == b.0 && cand.1 < b.1),
            };
            if better {
                best = Some(cand);
            }
        };
        for (i, p) in d.ports.iter().enumerate() {
            if let Some(a) = p.addr
                && a.prefix().contains(dst)
                && self.iface_up(&d.id, i)
            {
                consider((a.len, 0, i, dst));
            }
        }
        for r in &d.routes {
            if !r.prefix.contains(dst) {
                continue;
            }
            let resolved = match (r.exit, r.next_hop) {
                (Some(port), nh) => self
                    .iface_up(&d.id, port)
                    .then(|| (port, nh.unwrap_or(dst))),
                (None, Some(nh)) => self.connected_port(d, nh).map(|port| (port, nh)),
                (None, None) => None,
            };
            if let Some((port, nh)) = resolved {
                consider((r.prefix.len, r.distance, port, nh));
            }
        }
        best.map(|(_, _, port, nh)| (port, nh))
    }

    /// Envía un paquete IP originado o reenviado por el dispositivo, resolviendo con ARP.
    fn resolve_and_send(&mut self, dev: &str, port: usize, next_hop: Ipv4Addr, pkt: Ipv4) {
        let now = self.now();
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(src) = d.ports.get(port).map(|p| p.mac) else {
            return;
        };
        if let Some(e) = d
            .arp
            .get(&next_hop)
            .filter(|e| now.saturating_sub(e.learned) < ARP_TTL)
            .copied()
        {
            self.send_or_trace(
                dev,
                port,
                Frame {
                    src,
                    dst: e.mac,
                    payload: L3::Ipv4(pkt),
                },
            );
            return;
        }
        let first = !d.pending.contains_key(&next_hop);
        d.pending
            .entry(next_hop)
            .or_insert(Pending {
                port,
                packets: Vec::new(),
                attempts: 0,
            })
            .packets
            .push(pkt);
        if first {
            self.send_arp_request(dev, port, next_hop, 1);
        }
    }

    fn ip_send(&mut self, dev: &str, pkt: Ipv4) -> bool {
        match self.route(dev, pkt.dst) {
            Some((port, nh)) => {
                self.resolve_and_send(dev, port, nh, pkt);
                true
            }
            None => false,
        }
    }

    fn icmp_error(
        &mut self,
        dev: &str,
        in_port: usize,
        orig: &Ipv4,
        make: impl Fn(Quoted) -> Icmp,
    ) {
        // Nunca se genera un error ICMP a causa de otro error ICMP.
        if matches!(
            orig.icmp,
            Icmp::DestUnreachable { .. } | Icmp::TimeExceeded { .. }
        ) {
            return;
        }
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(src) = d.ports.get(in_port).and_then(|p| p.addr).map(|a| a.ip) else {
            return;
        };
        let (ident, seq) = match orig.icmp {
            Icmp::EchoRequest { ident, seq } | Icmp::EchoReply { ident, seq } => (ident, seq),
            _ => (0, 0),
        };
        let quoted = Quoted {
            src: orig.src,
            dst: orig.dst,
            ident,
            seq,
        };
        let id = d.alloc_ip_id();
        let pkt = Ipv4 {
            src,
            dst: orig.src,
            ttl: 255,
            id,
            icmp: make(quoted),
        };
        self.ip_send(dev, pkt);
    }

    fn forward(&mut self, dev: &str, in_port: usize, frame: &Frame, ip: Ipv4) {
        if ip.ttl <= 1 {
            self.trace(
                dev,
                Some(in_port),
                Direction::Drop,
                frame,
                "ttl-expired",
                vec![ip.src.to_string()],
            );
            self.icmp_error(dev, in_port, &ip, |quoted| Icmp::TimeExceeded { quoted });
            return;
        }
        match self.route(dev, ip.dst) {
            None => {
                self.trace(
                    dev,
                    Some(in_port),
                    Direction::Drop,
                    frame,
                    "no-route",
                    vec![ip.dst.to_string()],
                );
                self.icmp_error(dev, in_port, &ip, |quoted| Icmp::DestUnreachable {
                    code: Unreachable::Net,
                    quoted,
                });
            }
            Some((port, nh)) => {
                let name = self.port_name(dev, port);
                let (code, args) = if nh == ip.dst {
                    ("ip-forward-direct", vec![ip.dst.to_string(), name])
                } else {
                    ("ip-forward", vec![ip.dst.to_string(), nh.to_string(), name])
                };
                self.trace(dev, Some(in_port), Direction::In, frame, code, args);
                let mut ip = ip;
                ip.ttl -= 1;
                self.resolve_and_send(dev, port, nh, ip);
            }
        }
    }

    fn deliver_local(&mut self, dev: &str, port: usize, frame: &Frame, ip: &Ipv4) {
        match ip.icmp {
            Icmp::EchoRequest { ident, seq } => {
                self.trace(
                    dev,
                    Some(port),
                    Direction::In,
                    frame,
                    "echo-request-received",
                    vec![ip.src.to_string()],
                );
                let Some(d) = self.devices.get_mut(dev) else {
                    return;
                };
                let ttl = d.role.default_ttl();
                let id = d.alloc_ip_id();
                let reply = Ipv4 {
                    src: ip.dst,
                    dst: ip.src,
                    ttl,
                    id,
                    icmp: Icmp::EchoReply { ident, seq },
                };
                if !self.ip_send(dev, reply) {
                    self.trace(
                        dev,
                        Some(port),
                        Direction::Drop,
                        frame,
                        "no-route-back",
                        vec![ip.src.to_string()],
                    );
                }
            }
            Icmp::EchoReply { ident, seq } => {
                self.trace(
                    dev,
                    Some(port),
                    Direction::In,
                    frame,
                    "echo-reply-received",
                    vec![ip.src.to_string()],
                );
                let rtt = self
                    .devices
                    .get(dev)
                    .and_then(|d| d.ping.as_ref())
                    .and_then(|j| {
                        (j.ident == ident)
                            .then(|| j.outstanding.get(&seq).copied())
                            .flatten()
                    });
                if let Some(sent) = rtt {
                    let rtt_ns = self.now().saturating_sub(sent).as_nanos();
                    self.ping_resolved(
                        dev,
                        seq,
                        PingOutcome::Reply {
                            from: ip.src,
                            rtt_ns,
                            ttl: ip.ttl,
                        },
                    );
                }
            }
            Icmp::DestUnreachable { quoted, .. } | Icmp::TimeExceeded { quoted } => {
                let ttl = matches!(ip.icmp, Icmp::TimeExceeded { .. });
                let code = if ttl {
                    "ttl-exceeded-received"
                } else {
                    "unreachable-received"
                };
                self.trace(
                    dev,
                    Some(port),
                    Direction::In,
                    frame,
                    code,
                    vec![ip.src.to_string()],
                );
                let matches_job = self
                    .devices
                    .get(dev)
                    .and_then(|d| d.ping.as_ref())
                    .is_some_and(|j| {
                        j.ident == quoted.ident && j.outstanding.contains_key(&quoted.seq)
                    });
                if matches_job {
                    let outcome = if ttl {
                        PingOutcome::TtlExpired { from: ip.src }
                    } else {
                        PingOutcome::Unreachable { from: ip.src }
                    };
                    self.ping_resolved(dev, quoted.seq, outcome);
                }
            }
        }
    }

    // ---------------------------------------------------------------- ping

    /// Inicia un ping. Devuelve un código de error si no puede empezar.
    pub(crate) fn start_ping(
        &mut self,
        dev: &str,
        target: Ipv4Addr,
        count: u16,
        style: PingStyle,
    ) -> Result<(), &'static str> {
        let job = self.next_job;
        let Some(d) = self.devices.get_mut(dev) else {
            return Err("no-device");
        };
        if d.ping.is_some() {
            return Err("busy");
        }
        if !d.ports.iter().any(|p| p.addr.is_some()) {
            return Err("no-ip");
        }
        self.next_job += 1;
        let ident = d.alloc_ident();
        d.ping = Some(PingJob {
            job,
            style,
            target,
            ident,
            count: count.max(1),
            next_seq: 0,
            received: 0,
            rtts_ns: Vec::new(),
            outstanding: BTreeMap::new(),
        });
        let lang = self.lang;
        let header = match style {
            PingStyle::Host => format!(
                "\n{} {target} {} {ECHO_DATA_BYTES} {}:\n",
                tr(lang, "Haciendo ping a", "Pinging"),
                tr(lang, "con", "with"),
                tr(lang, "bytes de datos", "bytes of data"),
            ),
            PingStyle::Router => format!(
                "{} {count} {} {target}, {}:\n",
                tr(lang, "Enviando", "Sending"),
                tr(lang, "ecos ICMP a", "ICMP echoes to"),
                tr(lang, "tiempo de espera 2 s", "timeout 2 s"),
            ),
        };
        self.out(dev, header);
        self.sched.schedule_in(
            SimTime::ZERO,
            Priority::Application,
            Ev::PingSend {
                dev: dev.to_owned(),
                job,
            },
        );
        Ok(())
    }

    fn on_ping_send(&mut self, dev: &str, job: u64) {
        let now = self.now();
        let Some(j) = self
            .devices
            .get(dev)
            .and_then(|d| d.ping.as_ref())
            .filter(|j| j.job == job)
        else {
            return;
        };
        if j.next_seq >= j.count {
            return;
        }
        let (seq, target, ident, style, count) = (j.next_seq, j.target, j.ident, j.style, j.count);
        if let Some(j) = self.devices.get_mut(dev).and_then(|d| d.ping.as_mut()) {
            j.next_seq += 1;
        }
        if style == PingStyle::Host && seq + 1 < count {
            self.sched.schedule_in(
                PING_INTERVAL,
                Priority::Application,
                Ev::PingSend {
                    dev: dev.to_owned(),
                    job,
                },
            );
        }
        let Some((port, nh)) = self.route(dev, target) else {
            self.ping_resolved(dev, seq, PingOutcome::NoRoute);
            return;
        };
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(src) = d.ports.get(port).and_then(|p| p.addr).map(|a| a.ip) else {
            return;
        };
        let pkt = Ipv4 {
            src,
            dst: target,
            ttl: d.role.default_ttl(),
            id: d.alloc_ip_id(),
            icmp: Icmp::EchoRequest { ident, seq },
        };
        let mac = d.ports[port].mac;
        if let Some(j) = d.ping.as_mut() {
            j.outstanding.insert(seq, now);
        }
        let preview = Frame {
            src: mac,
            dst: MacAddr::ZERO,
            payload: L3::Ipv4(pkt.clone()),
        };
        self.trace(
            dev,
            Some(port),
            Direction::Out,
            &preview,
            "echo-request-sent",
            vec![target.to_string(), seq.to_string()],
        );
        self.resolve_and_send(dev, port, nh, pkt);
        self.sched.schedule_in(
            PING_TIMEOUT,
            Priority::Application,
            Ev::PingTimeout {
                dev: dev.to_owned(),
                job,
                seq,
            },
        );
    }

    fn ping_resolved(&mut self, dev: &str, seq: u16, outcome: PingOutcome) {
        let lang = self.lang;
        let Some(j) = self.devices.get_mut(dev).and_then(|d| d.ping.as_mut()) else {
            return;
        };
        j.outstanding.remove(&seq);
        let style = j.style;
        let target = j.target;
        if let PingOutcome::Reply { rtt_ns, .. } = outcome {
            j.received += 1;
            j.rtts_ns.push(rtt_ns);
        }
        let job = j.job;
        let more = j.next_seq < j.count;
        let done = !more && j.outstanding.is_empty();
        let text = match style {
            PingStyle::Host => match outcome {
                PingOutcome::Reply { from, rtt_ns, ttl } => format!(
                    "{} {from}: bytes={ECHO_DATA_BYTES} {}={} TTL={ttl}\n",
                    tr(lang, "Respuesta de", "Reply from"),
                    tr(lang, "tiempo", "time"),
                    ms_text(rtt_ns),
                ),
                PingOutcome::Timeout => tr(
                    lang,
                    "Sin respuesta (tiempo agotado).\n",
                    "No reply (timed out).\n",
                )
                .to_owned(),
                PingOutcome::Unreachable { from } => format!(
                    "{} {from}: {}\n",
                    tr(lang, "Respuesta de", "Reply from"),
                    tr(lang, "destino inaccesible.", "destination unreachable."),
                ),
                PingOutcome::TtlExpired { from } => format!(
                    "{} {from}: {}\n",
                    tr(lang, "Respuesta de", "Reply from"),
                    tr(lang, "TTL agotado en tránsito.", "TTL expired in transit."),
                ),
                PingOutcome::NoRoute => format!(
                    "{} {target}.\n",
                    tr(
                        lang,
                        "Error de envío: no hay ruta ni puerta de enlace hacia",
                        "Send failed: no route or gateway to"
                    ),
                ),
            },
            PingStyle::Router => match outcome {
                PingOutcome::Reply { .. } => "!".to_owned(),
                PingOutcome::Timeout | PingOutcome::NoRoute => ".".to_owned(),
                PingOutcome::Unreachable { .. } => "U".to_owned(),
                PingOutcome::TtlExpired { .. } => "T".to_owned(),
            },
        };
        self.out(dev, text);
        if style == PingStyle::Router && more {
            self.sched.schedule_in(
                SimTime::ZERO,
                Priority::Application,
                Ev::PingSend {
                    dev: dev.to_owned(),
                    job,
                },
            );
        }
        if done {
            self.finish_ping(dev, false);
        }
    }

    /// Imprime el resumen y libera la consola.
    pub(crate) fn finish_ping(&mut self, dev: &str, interrupted: bool) {
        let lang = self.lang;
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(j) = d.ping.take() else { return };
        let sent = u32::from(j.next_seq);
        let recv = u32::from(j.received);
        let lost = sent.saturating_sub(recv);
        let pct = (lost * 100).checked_div(sent).unwrap_or(0);
        let stats = (!j.rtts_ns.is_empty()).then(|| {
            let min = j.rtts_ns.iter().min().copied().unwrap_or(0) / 1_000_000;
            let max = j.rtts_ns.iter().max().copied().unwrap_or(0) / 1_000_000;
            let avg = j.rtts_ns.iter().sum::<u64>() / j.rtts_ns.len() as u64 / 1_000_000;
            (min, max, avg)
        });
        let mut text = String::new();
        if interrupted {
            text.push_str("^C\n");
        }
        match j.style {
            PingStyle::Host => {
                let _ = write!(
                    text,
                    "\n{} {}:\n    {sent} {}, {recv} {}, {lost} {} ({pct} % {})\n",
                    tr(lang, "Resumen de ping para", "Ping summary for"),
                    j.target,
                    tr(lang, "enviados", "sent"),
                    tr(lang, "recibidos", "received"),
                    tr(lang, "perdidos", "lost"),
                    tr(lang, "de pérdida", "loss"),
                );
                if let Some((min, max, avg)) = stats {
                    let _ = writeln!(
                        text,
                        "    {}: {min} / {max} / {avg} ms",
                        tr(
                            lang,
                            "Ida y vuelta mín / máx / media",
                            "Round trip min / max / avg"
                        ),
                    );
                }
            }
            PingStyle::Router => {
                let success = 100 - pct;
                let _ = write!(
                    text,
                    "\n{} {success} % ({recv}/{sent})",
                    tr(lang, "Tasa de éxito:", "Success rate:"),
                );
                if let Some((min, max, avg)) = stats {
                    let _ = write!(
                        text,
                        ", {} = {min}/{avg}/{max} ms",
                        tr(lang, "ida y vuelta mín/media/máx", "round trip min/avg/max"),
                    );
                }
                text.push('\n');
            }
        }
        self.out(dev, text);
        self.emit_prompt(dev);
    }

    pub(crate) fn emit_prompt(&mut self, dev: &str) {
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let prompt = match d.role {
            Role::Host | Role::Inert => "C:\\>".to_owned(),
            Role::Switch | Role::Router => crate::cli::prompt(d),
        };
        let busy = d.ping.is_some();
        self.emit(Out::TerminalState {
            device: dev.to_owned(),
            prompt,
            busy,
        });
    }

    /// Aplica una configuración nueva (desde la CLI) y avisa a la UI.
    pub(crate) fn apply_config(&mut self, dev: &str, cfg: DeviceConfig) {
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let mut schema = d.schema.clone();
        schema.config = cfg.clone();
        self.upsert_device(&schema);
        self.emit(Out::ConfigChanged {
            device: dev.to_owned(),
            config: cfg,
        });
    }

    // ---------------------------------------------------------------- consultas

    pub(crate) fn route_rows(&self, dev: &str) -> Vec<RouteRow> {
        let Some(d) = self.devices.get(dev) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        if d.role != Role::Router {
            return rows;
        }
        for (i, p) in d.ports.iter().enumerate() {
            if let Some(a) = p.addr
                && self.iface_up(dev, i)
            {
                rows.push(RouteRow {
                    code: "C",
                    prefix: a.prefix().to_string(),
                    next_hop: None,
                    port: Some(p.name.clone()),
                });
            }
        }
        for r in &d.routes {
            let installed = match (r.exit, r.next_hop) {
                (Some(port), _) => self.iface_up(dev, port),
                (None, Some(nh)) => self.connected_port(d, nh).is_some(),
                (None, None) => false,
            };
            if installed {
                rows.push(RouteRow {
                    code: "S",
                    prefix: r.prefix.to_string(),
                    next_hop: r.next_hop.map(|n| n.to_string()),
                    port: r.exit.map(|p| d.ports[p].name.clone()),
                });
            }
        }
        rows
    }

    pub fn tables(&self, dev: &str) -> Option<DeviceTables> {
        let d = self.devices.get(dev)?;
        let now = self.now();
        let age = |t: SimTime| now.saturating_sub(t).as_nanos() / 1_000_000_000;
        Some(DeviceTables {
            mac_table: d
                .mac_table
                .iter()
                .filter(|(_, e)| now.saturating_sub(e.learned) < MAC_TTL)
                .map(|(m, e)| MacRow {
                    mac: m.to_string(),
                    port: d.ports[e.port].name.clone(),
                    age_s: age(e.learned),
                })
                .collect(),
            arp: d
                .arp
                .iter()
                .filter(|(_, e)| now.saturating_sub(e.learned) < ARP_TTL)
                .map(|(ip, e)| ArpRow {
                    ip: ip.to_string(),
                    mac: e.mac.to_string(),
                    port: d.ports[e.port].name.clone(),
                    age_s: age(e.learned),
                })
                .collect(),
            routes: self.route_rows(dev),
        })
    }
}
