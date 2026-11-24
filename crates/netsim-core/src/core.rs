//! Núcleo de la simulación: topología en ejecución y procesamiento de eventos
//! (enlaces, conmutación con VLAN, ARP, IPv4, ICMP y ping). Los servicios de aplicación
//! (DHCP, DNS, HTTP sobre TCP) están en `services.rs`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use netsim_schema::{CableKind, Device, DeviceConfig, Link, Locale, PortMedia, ProjectFile};

use crate::addr::MacAddr;
use crate::api::{
    AclLine, AclView, ArpRow, Decision, DeviceTables, Direction, Hop, IfaceRow, LeaseRow, LinkInfo,
    LinkStatus, MacRow, Out, RouteRow, TraceEntry,
};
use crate::device::{
    ARP_TTL, ArpEntry, DeviceRt, L3Kind, MAC_TTL, MacEntry, Pending, PingJob, PingStyle, Role,
};
use crate::packet::{
    Arp, ArpOp, ECHO_DATA_BYTES, Frame, Icmp, IpPayload, Ipv4, L3, Quoted, Unreachable,
};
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
    DhcpStart {
        dev: String,
        iface: usize,
    },
    DhcpTimeout {
        dev: String,
        iface: usize,
        xid: u32,
        attempt: u8,
    },
    DnsTimeout {
        dev: String,
        id: u16,
    },
    TcpTimeout {
        dev: String,
        port: u16,
    },
    /// Saludo periódico del árbol de expansión.
    StpHello {
        dev: String,
        generation: u64,
    },
    /// Retardo de reenvío de un puerto del árbol.
    StpTimer {
        dev: String,
        port: usize,
        generation: u64,
    },
    /// Actualización periódica de RIP (y caducidad de rutas).
    RipUpdate {
        dev: String,
        generation: u64,
    },
    /// Saludo periódico de OSPF (y temporizador de vecino muerto).
    OspfHello {
        dev: String,
        generation: u64,
    },
    /// Temporizador de vecino muerto: vence si no se oyó nada desde `heard`.
    OspfDead {
        dev: String,
        /// OSPFv3.
        v3: bool,
        iface: usize,
        rid: Ipv4Addr,
        heard: SimTime,
    },
    /// Envío periódico de LACPDU.
    LacpTick {
        dev: String,
        generation: u64,
    },
    /// El vecino LACP de un puerto calló demasiado.
    LacpTimeout {
        dev: String,
        port: usize,
        heard: SimTime,
    },
    /// El cliente inalámbrico pide la asociación.
    WifiJoin {
        link: String,
        generation: u64,
    },
    /// Reintento de solicitud de vecino IPv6.
    NdTimeout {
        dev: String,
        ip: Ipv6Addr,
        attempt: u8,
    },
    /// Reintento de solicitud de router (SLAAC).
    RsTimeout {
        dev: String,
        iface: usize,
        attempt: u8,
    },
    /// Anuncio periódico de router IPv6.
    RaTick {
        dev: String,
        generation: u64,
    },
}

/// Estado de la asociación de un enlace de radio.
#[derive(Clone, Debug)]
pub(crate) struct WifiState {
    /// Huella de la configuración de los dos extremos: si cambia, se vuelve a asociar.
    pub key: String,
    pub anonce: u32,
    pub snonce: u32,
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
    /// Enlace de radio creado por el motor (no está en el documento).
    pub wifi: Option<WifiState>,
}

#[derive(Clone, Copy)]
pub(crate) enum PingOutcome {
    Reply {
        from: IpAddr,
        rtt_ns: u64,
        ttl: u8,
    },
    Timeout,
    Unreachable {
        from: IpAddr,
        /// Filtrado por una ACL.
        admin: bool,
    },
    TtlExpired {
        from: IpAddr,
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

    /// Estado de un enlace para la UI, con el estado del árbol en cada extremo.
    pub(crate) fn link_info(&self, l: &LinkRt) -> LinkInfo {
        let end = |(dev, port): &(String, usize)| {
            let b = self.devices.get(dev)?.stp.as_ref()?;
            // Un miembro de EtherChannel muestra el estado de su Port-channel.
            let p = self.logical_port(dev, *port);
            (l.state == LinkStatus::Up).then(|| b.state_name(p))
        };
        LinkInfo {
            link: l.id.clone(),
            state: l.state,
            reason: l.reason,
            stp_a: end(&l.a),
            stp_b: end(&l.b),
        }
    }

    pub(crate) fn link_info_at(&self, dev: &str, port: usize) -> Option<LinkInfo> {
        let id = self.port_links.get(&(dev.to_owned(), port))?;
        self.links.get(id).map(|l| self.link_info(l))
    }

    /// El otro extremo del cable conectado a un puerto.
    pub(crate) fn peer(&self, dev: &str, port: usize) -> Option<(String, usize)> {
        let id = self.port_links.get(&(dev.to_owned(), port))?;
        let l = self.links.get(id)?;
        Some(if l.a == (dev.to_owned(), port) {
            l.b.clone()
        } else {
            l.a.clone()
        })
    }

    pub(crate) fn peer_is_switch(&self, dev: &str, port: usize) -> bool {
        self.peer(dev, port)
            .and_then(|(d, _)| self.devices.get(&d))
            .is_some_and(|d| d.role.is_switch())
    }

    /// Identificador nuevo para una cadena de temporizadores periódicos.
    pub(crate) fn fresh_gen(&mut self) -> u64 {
        let g = self.next_job;
        self.next_job += 1;
        g
    }

    /// Arranca el árbol en los switches nuevos y le avisa de los enlaces que cambiaron.
    /// También avisa a los protocolos de enrutamiento.
    fn stp_refresh(&mut self) {
        self.lacp_refresh();
        let ports: Vec<(String, usize)> = self
            .devices
            .values()
            .filter(|d| d.stp.is_some())
            .flat_map(|d| (0..d.ports.len()).map(|i| (d.id.clone(), i)))
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        for (dev, port) in ports {
            if seen.insert(dev.clone()) {
                self.stp_start(&dev);
            }
            self.stp_link_changed(&dev, port);
        }
        self.routing_refresh();
        self.ipv6_refresh();
    }

    /// Un enlace pasó a activo: árbol, protocolos y DHCP.
    pub(crate) fn link_came_up(&mut self) {
        self.stp_refresh();
        self.kick_dhcp();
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
        self.reindex_links();
        self.recompute_links(false);
        self.stp_recompute(&d.id, None);
    }

    pub fn remove_device(&mut self, id: &str) {
        self.devices.remove(id);
        self.links.retain(|_, l| l.a.0 != id && l.b.0 != id);
        self.reindex_links();
        self.recompute_links(false);
    }

    pub fn upsert_link(&mut self, l: &Link) {
        self.links.remove(&l.id);
        self.insert_link(l);
        self.reindex_links();
        self.recompute_links(false);
    }

    pub fn remove_link(&mut self, id: &str) {
        if self.links.remove(id).is_some() {
            self.reindex_links();
            self.stp_refresh();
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
                wifi: None,
            },
        );
        self.reindex_links();
    }

    pub(crate) fn reindex_links(&mut self) {
        self.port_links.clear();
        for l in self.links.values() {
            self.port_links.insert(l.a.clone(), l.id.clone());
            // La radio de un punto de acceso tiene muchos enlaces: se envía por cada uno.
            if l.wifi.is_none() {
                self.port_links.insert(l.b.clone(), l.id.clone());
            }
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
        // La radio no usa cables: los clientes se asocian solos al punto de acceso.
        if medium == PortMedia::Wireless {
            return Err("wireless-auto");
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
        self.wifi_refresh(initial);
        let ids: Vec<String> = self.links.keys().cloned().collect();
        for id in ids {
            let Some(link) = self.links.get(&id).filter(|l| l.wifi.is_none()) else {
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
                let info = self.link_info(l);
                self.emit(Out::LinkState(info));
            }
        }
        self.stp_refresh();
        self.kick_dhcp();
    }

    pub fn link_infos(&self) -> Vec<LinkInfo> {
        self.links.values().map(|l| self.link_info(l)).collect()
    }

    pub(crate) fn link_up(&self, dev: &str, port: usize) -> bool {
        self.port_links
            .get(&(dev.to_owned(), port))
            .and_then(|id| self.links.get(id))
            .is_some_and(|l| l.state == LinkStatus::Up)
    }

    /// Puerto físico utilizable: encendido y con enlace activo.
    pub(crate) fn port_up(&self, dev: &str, port: usize) -> bool {
        self.devices
            .get(dev)
            .is_some_and(|d| d.powered && d.ports.get(port).is_some_and(|p| !p.shutdown))
            && self.link_up(dev, port)
    }

    /// Interfaz de capa 3 utilizable para enviar y enrutar.
    pub(crate) fn iface_up(&self, dev: &str, iface: usize) -> bool {
        let Some(d) = self.devices.get(dev) else {
            return false;
        };
        let Some(x) = d.l3.get(iface) else {
            return false;
        };
        if x.shutdown {
            return false;
        }
        match x.kind {
            L3Kind::Phys(p) | L3Kind::Sub { port: p, .. } => self.port_up(dev, p),
            L3Kind::Svi(v) => {
                d.vlans.contains_key(&v)
                    && (0..d.ports.len()).any(|p| d.ports[p].sw.carries(v) && self.port_up(dev, p))
            }
        }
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
                    self.stp_refresh();
                    if let Some(l) = self.links.get(&link) {
                        let info = self.link_info(l);
                        self.emit(Out::LinkState(info));
                    }
                    self.kick_dhcp();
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
            Ev::DhcpStart { dev, iface } => {
                // Solo si sigue pendiente: un `ipconfig /renew` pudo adelantarse.
                let pending = self
                    .devices
                    .get(&dev)
                    .and_then(|d| d.dhcp_clients.get(&iface))
                    .is_some_and(|c| c.xid == 0);
                if pending {
                    self.dhcp_start(&dev, iface, false);
                }
            }
            Ev::DhcpTimeout {
                dev,
                iface,
                xid,
                attempt,
            } => {
                self.dhcp_timeout(&dev, iface, xid, attempt);
            }
            Ev::DnsTimeout { dev, id } => self.dns_timeout(&dev, id),
            Ev::TcpTimeout { dev, port } => self.tcp_timeout(&dev, port),
            Ev::StpHello { dev, generation } => self.on_stp_hello(&dev, generation),
            Ev::StpTimer {
                dev,
                port,
                generation,
            } => self.on_stp_timer(&dev, port, generation),
            Ev::RipUpdate { dev, generation } => self.on_rip_update(&dev, generation),
            Ev::OspfHello { dev, generation } => self.on_ospf_hello(&dev, generation),
            Ev::OspfDead {
                dev,
                v3,
                iface,
                rid,
                heard,
            } => self.on_ospf_dead(&dev, v3, iface, rid, heard),
            Ev::LacpTick { dev, generation } => self.on_lacp_tick(&dev, generation),
            Ev::LacpTimeout { dev, port, heard } => self.on_lacp_timeout(&dev, port, heard),
            Ev::WifiJoin { link, generation } => self.on_wifi_join(&link, generation),
            Ev::NdTimeout { dev, ip, attempt } => self.on_nd_timeout(&dev, ip, attempt),
            Ev::RsTimeout {
                dev,
                iface,
                attempt,
            } => self.on_rs_timeout(&dev, iface, attempt),
            Ev::RaTick { dev, generation } => self.on_ra_tick(&dev, generation),
        }
    }

    pub(crate) fn port_name(&self, dev: &str, port: usize) -> String {
        self.devices
            .get(dev)
            .and_then(|d| d.ports.get(port))
            .map_or_default(|p| p.name.clone())
    }

    pub(crate) fn iface_name(&self, dev: &str, iface: usize) -> String {
        self.devices
            .get(dev)
            .and_then(|d| d.l3.get(iface))
            .map_or_default(|x| x.name.clone())
    }

    pub(crate) fn trace(
        &mut self,
        dev: &str,
        port: Option<String>,
        direction: Direction,
        frame: &Frame,
        code: &'static str,
        args: Vec<String>,
    ) {
        if self.mute {
            return;
        }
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

    /// Traza sobre una interfaz de capa 3.
    pub(crate) fn trace_if(
        &mut self,
        dev: &str,
        iface: usize,
        direction: Direction,
        frame: &Frame,
        code: &'static str,
        args: Vec<String>,
    ) {
        let name = Some(self.iface_name(dev, iface));
        self.trace(dev, name, direction, frame, code, args);
    }

    /// Pone una trama en el cable. Si el enlace no está activo, devuelve la trama.
    pub(crate) fn send(&mut self, dev: &str, port: usize, frame: Frame) -> Result<(), Frame> {
        let Some(lid) = self.port_links.get(&(dev.to_owned(), port)).cloned() else {
            return Err(frame);
        };
        self.transmit(&lid, dev, port, frame)
    }

    /// Pone una trama en un enlace concreto (la radio de un punto de acceso tiene varios).
    /// Durante la asociación, un enlace de radio solo deja pasar la gestión de 802.11.
    pub(crate) fn transmit(
        &mut self,
        lid: &str,
        dev: &str,
        port: usize,
        frame: Frame,
    ) -> Result<(), Frame> {
        let lid = lid.to_owned();
        let Some(l) = self.links.get(&lid) else {
            return Err(frame);
        };
        let mgmt = l.wifi.is_some()
            && l.state == LinkStatus::Negotiating
            && matches!(frame.payload, L3::Wlan(_));
        if l.state != LinkStatus::Up && !mgmt {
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

    fn on_arrive(&mut self, dev: &str, port: usize, frame: Frame) {
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let role = d.role;
        let pname = Some(self.port_name(dev, port));
        let radio_ok = d.powered && d.ports.get(port).is_some_and(|p| !p.shutdown);
        let mgmt = matches!(frame.payload, L3::Wlan(_));
        let ok = if role == Role::Ap || mgmt {
            radio_ok
        } else {
            self.port_up(dev, port)
        };
        if !ok {
            self.trace(dev, pname, Direction::Drop, &frame, "port-down", vec![]);
            return;
        }
        match role {
            Role::Switch { .. } => self.on_switch(dev, port, frame),
            Role::Ap => self.on_ap(dev, port, frame),
            Role::Host if mgmt => {
                if let L3::Wlan(w) = &frame.payload {
                    let w = w.clone();
                    self.on_wlan_station(dev, port, &frame, &w);
                }
            }
            Role::Host | Role::Router => {
                if let Some(i) = d.l3_for_ingress(port, frame.vlan) {
                    self.l3_receive(dev, i, &frame);
                } else {
                    let code = if frame.vlan.is_some() {
                        "no-subif"
                    } else {
                        "frame-not-for-me"
                    };
                    let args = frame.vlan.map_or_default(|v| vec![v.to_string()]);
                    self.trace(dev, pname, Direction::Drop, &frame, code, args);
                }
            }
            Role::Inert => {
                self.trace(dev, pname, Direction::Drop, &frame, "unsupported", vec![]);
            }
        }
    }

    // ---------------------------------------------------------------- capa 2

    /// Entrada al switch por un miembro de EtherChannel: atiende LACP, descarta en los
    /// miembros suspendidos y devuelve el puerto lógico por el que sigue la trama.
    fn switch_ingress(&mut self, dev: &str, in_port: usize, frame: &Frame) -> Option<usize> {
        if let L3::Lacp(pdu) = &frame.payload {
            let pdu = pdu.clone();
            self.on_lacp(dev, in_port, frame, &pdu);
            return None;
        }
        if self.lacp_suspended(dev, in_port) {
            let pname = Some(self.port_name(dev, in_port));
            self.trace(
                dev,
                pname,
                Direction::Drop,
                frame,
                "lacp-suspended-drop",
                vec![],
            );
            return None;
        }
        Some(self.logical_port(dev, in_port))
    }

    fn on_switch(&mut self, dev: &str, in_port: usize, frame: Frame) {
        let now = self.now();
        let Some(in_port) = self.switch_ingress(dev, in_port, &frame) else {
            return;
        };
        if let L3::Bpdu(b) = &frame.payload {
            let b = b.clone();
            self.on_bpdu(dev, in_port, &frame, &b);
            return;
        }
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let (learning, forwarding) = d.stp.as_ref().map_or((true, true), |b| {
            (b.learning(in_port), b.forwarding(in_port))
        });
        if !learning {
            let pname = Some(self.port_name(dev, in_port));
            self.trace(dev, pname, Direction::Drop, &frame, "stp-blocked", vec![]);
            return;
        }
        let sw = d.ports[in_port].sw.clone();
        let pname = Some(self.port_name(dev, in_port));
        let vlan = match (sw.trunk, frame.vlan) {
            (true, Some(t)) if sw.carries(t) => t,
            (true, Some(t)) => {
                self.trace(
                    dev,
                    pname,
                    Direction::Drop,
                    &frame,
                    "vlan-not-allowed",
                    vec![t.to_string()],
                );
                return;
            }
            (true, None) => sw.native_vlan,
            (false, Some(t)) => {
                self.trace(
                    dev,
                    pname,
                    Direction::Drop,
                    &frame,
                    "tagged-on-access",
                    vec![t.to_string()],
                );
                return;
            }
            (false, None) => sw.access_vlan,
        };
        if !d.vlans.contains_key(&vlan) {
            self.trace(
                dev,
                pname,
                Direction::Drop,
                &frame,
                "vlan-missing",
                vec![vlan.to_string()],
            );
            return;
        }
        if let Some(d) = self.devices.get_mut(dev)
            && !frame.src.is_broadcast()
        {
            d.mac_table.insert(
                (vlan, frame.src),
                MacEntry {
                    port: in_port,
                    learned: now,
                },
            );
        }
        if !forwarding {
            let pname = Some(self.port_name(dev, in_port));
            self.trace(
                dev,
                pname,
                Direction::Drop,
                &frame,
                "stp-learning-drop",
                vec![],
            );
            return;
        }
        let mut untagged = frame;
        untagged.vlan = None;
        // La SVI de esta VLAN recibe lo que va a su MAC y las difusiones.
        if self.switch_to_svi(dev, vlan, &untagged) {
            return;
        }
        self.switch_forward(dev, vlan, untagged, Some(in_port));
    }

    /// Entrega a la SVI de la VLAN. Devuelve `true` si la trama era solo para ella.
    fn switch_to_svi(&mut self, dev: &str, vlan: u16, untagged: &Frame) -> bool {
        if let Some(svi) = self.devices.get(dev).and_then(|d| d.svi(vlan))
            && self.iface_up(dev, svi)
        {
            let svi_mac = self
                .devices
                .get(dev)
                .map_or(MacAddr::ZERO, |d| d.l3[svi].mac);
            if untagged.dst == svi_mac {
                self.l3_receive(dev, svi, untagged);
                return true;
            }
            if untagged.dst.is_multicast() {
                self.l3_receive(dev, svi, untagged);
            }
        }
        false
    }

    /// Reenvía una trama (sin etiqueta) dentro de la VLAN `vlan`. `from` es el puerto de
    /// entrada (None si la origina la propia SVI del switch).
    fn switch_forward(&mut self, dev: &str, vlan: u16, frame: Frame, from: Option<usize>) {
        let now = self.now();
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let target = if frame.dst.is_broadcast() {
            None
        } else {
            d.mac_table
                .get(&(vlan, frame.dst))
                .filter(|e| now.saturating_sub(e.learned) < MAC_TTL)
                .map(|e| e.port)
        };
        let nports = d.ports.len();
        let pname = from.map(|p| self.port_name(dev, p));
        match target {
            Some(p) if Some(p) == from => {
                self.trace(dev, pname, Direction::Drop, &frame, "sw-filter", vec![]);
            }
            Some(p) => {
                if from.is_some() {
                    let name = self.port_name(dev, p);
                    self.trace(
                        dev,
                        pname,
                        Direction::In,
                        &frame,
                        "sw-forward",
                        vec![frame.dst.to_string(), name],
                    );
                }
                self.egress(dev, p, vlan, frame);
            }
            None => {
                let outs: Vec<usize> = (0..nports)
                    .filter(|&p| Some(p) != from && self.stp_port_up(dev, p))
                    .filter(|&p| {
                        self.devices.get(dev).is_some_and(|d| {
                            d.ports[p].sw.carries(vlan)
                                && d.stp.as_ref().is_none_or(|b| b.forwarding(p))
                        })
                    })
                    .collect();
                if from.is_some() {
                    let code = if frame.dst.is_broadcast() {
                        "sw-flood-broadcast"
                    } else {
                        "sw-flood-unknown"
                    };
                    self.trace(
                        dev,
                        pname,
                        Direction::In,
                        &frame,
                        code,
                        vec![outs.len().to_string(), vlan.to_string()],
                    );
                }
                for p in outs {
                    self.egress(dev, p, vlan, frame.clone());
                }
            }
        }
    }

    /// Sale por un puerto de switch: con etiqueta si es trunk y no es la VLAN nativa.
    fn egress(&mut self, dev: &str, port: usize, vlan: u16, mut frame: Frame) {
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let sw = d.ports[port].sw.clone();
        if d.stp.as_ref().is_some_and(|b| !b.forwarding(port)) {
            let name = Some(self.port_name(dev, port));
            self.trace(dev, name, Direction::Drop, &frame, "stp-blocked", vec![]);
            return;
        }
        frame.vlan = (sw.trunk && vlan != sw.native_vlan).then_some(vlan);
        if let Err(f) = self.send_logical(dev, port, frame) {
            let name = Some(self.port_name(dev, port));
            self.trace(
                dev,
                name,
                Direction::Drop,
                &f,
                "link-down",
                vec![self.port_name(dev, port)],
            );
        }
    }

    // ---------------------------------------------------------------- capa 3

    /// Emite una trama desde una interfaz de capa 3.
    pub(crate) fn l3_emit(&mut self, dev: &str, iface: usize, dst: MacAddr, payload: L3) {
        let Some(x) = self.devices.get(dev).and_then(|d| d.l3.get(iface)).cloned() else {
            return;
        };
        let mut frame = Frame {
            src: x.mac,
            dst,
            vlan: None,
            payload,
        };
        let port = match x.kind {
            L3Kind::Phys(p) => p,
            L3Kind::Sub { port, vlan } => {
                frame.vlan = Some(vlan);
                port
            }
            L3Kind::Svi(v) => {
                self.switch_forward(dev, v, frame, None);
                return;
            }
        };
        if let Err(f) = self.send(dev, port, frame) {
            self.trace_if(dev, iface, Direction::Drop, &f, "link-down", vec![x.name]);
        }
    }

    fn l3_receive(&mut self, dev: &str, iface: usize, frame: &Frame) {
        let Some(x) = self.devices.get(dev).and_then(|d| d.l3.get(iface)).cloned() else {
            return;
        };
        if x.shutdown {
            self.trace_if(dev, iface, Direction::Drop, frame, "port-down", vec![]);
            return;
        }
        if frame.dst != x.mac && !frame.dst.is_multicast() {
            self.trace_if(
                dev,
                iface,
                Direction::Drop,
                frame,
                "frame-not-for-me",
                vec![],
            );
            return;
        }
        match frame.payload.clone() {
            // Los equipos que no son switches no participan en el árbol ni en LACP.
            L3::Bpdu(_) | L3::Lacp(_) | L3::Wlan(_) => {}
            L3::Ipv6(ip) => self.l3_receive6(dev, iface, frame, &ip),
            L3::Arp(a) => self.on_arp(dev, iface, frame, &a, x.mac, x.addr.map(|a| a.ip)),
            L3::Ipv4(ip) if ip.dst.is_multicast() => {
                // Solo se atienden los grupos de los protocolos que el equipo ejecuta.
                let joined = self.devices.get(dev).is_some_and(|d| {
                    (ip.dst == crate::packet::IP_RIP && d.rip.is_some())
                        || (ip.dst == crate::packet::IP_OSPF && d.ospf.is_some())
                });
                if joined && x.addr.is_some() {
                    self.deliver_local(dev, iface, frame, &ip);
                }
            }
            L3::Ipv4(ip) => {
                let (mine, routing) = self
                    .devices
                    .get(dev)
                    .map_or((false, false), |d| (d.owns_ip(ip.dst), d.ip_routing));
                let bcast = ip.dst == Ipv4Addr::BROADCAST
                    || x.addr
                        .is_some_and(|a| a.len < 31 && a.prefix().broadcast() == ip.dst);
                // Un cliente DHCP aún sin dirección acepta las respuestas de DHCP.
                let dhcp_reply = x.dhcp && crate::services::is_dhcp_to_client(&ip);
                if x.addr.is_none() && !dhcp_reply && !(bcast && x.helper.is_some()) {
                    if !bcast {
                        self.trace_if(dev, iface, Direction::Drop, frame, "no-ip", vec![]);
                    }
                    return;
                }
                let mut ip = ip;
                let mut mine = mine;
                if !bcast && !dhcp_reply {
                    if !self.acl_allows(dev, iface, iface, frame, &ip, true) {
                        return;
                    }
                    if x.nat == Some(netsim_schema::NatSide::Outside) {
                        let before = ip.clone();
                        let (t, done) = self.nat_inbound(dev, ip);
                        ip = t;
                        if done {
                            self.nat_trace(dev, iface, frame, &before, &ip, true);
                            mine = self.devices.get(dev).is_some_and(|d| d.owns_ip(ip.dst));
                        }
                    }
                }
                if mine || bcast || dhcp_reply {
                    self.deliver_local(dev, iface, frame, &ip);
                } else if routing {
                    self.forward(dev, iface, frame, ip);
                } else {
                    self.trace_if(
                        dev,
                        iface,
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
        iface: usize,
        frame: &Frame,
        a: &Arp,
        my_mac: MacAddr,
        my_ip: Option<Ipv4Addr>,
    ) {
        let now = self.now();
        let Some(my_ip) = my_ip else {
            self.trace_if(dev, iface, Direction::Drop, frame, "arp-no-ip", vec![]);
            return;
        };
        // En la interfaz exterior, el router también responde por las direcciones globales.
        let my_ip = if a.target_ip != my_ip && self.nat_owns(dev, iface, a.target_ip) {
            a.target_ip
        } else {
            my_ip
        };
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        if a.target_ip != my_ip {
            // Solo refresca una entrada existente; no aprende de ARP ajenos.
            if let Some(e) = d.arp.get_mut(&a.sender_ip) {
                *e = ArpEntry {
                    mac: a.sender_mac,
                    iface,
                    learned: now,
                };
            }
            self.trace_if(
                dev,
                iface,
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
                iface,
                learned: now,
            },
        );
        match a.op {
            ArpOp::Request => {
                self.trace_if(
                    dev,
                    iface,
                    Direction::In,
                    frame,
                    "arp-reply-sent",
                    vec![my_ip.to_string(), a.sender_ip.to_string()],
                );
                let reply = L3::Arp(Arp {
                    op: ArpOp::Reply,
                    sender_mac: my_mac,
                    sender_ip: my_ip,
                    target_mac: a.sender_mac,
                    target_ip: a.sender_ip,
                });
                self.l3_emit(dev, iface, a.sender_mac, reply);
            }
            ArpOp::Reply => {
                self.trace_if(
                    dev,
                    iface,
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
        for pkt in p.packets {
            self.l3_emit(dev, p.iface, mac, L3::Ipv4(pkt));
        }
    }

    fn send_arp_request(&mut self, dev: &str, iface: usize, target: Ipv4Addr, attempt: u8) {
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(x) = d.l3.get(iface) else {
            return;
        };
        let Some(my) = x.addr else {
            return;
        };
        let mac = x.mac;
        if let Some(pe) = d.pending.get_mut(&target) {
            pe.attempts = attempt;
        }
        let payload = L3::Arp(Arp {
            op: ArpOp::Request,
            sender_mac: mac,
            sender_ip: my.ip,
            target_mac: MacAddr::ZERO,
            target_ip: target,
        });
        let preview = Frame {
            src: mac,
            dst: MacAddr::BROADCAST,
            vlan: None,
            payload: payload.clone(),
        };
        self.trace_if(
            dev,
            iface,
            Direction::Out,
            &preview,
            "arp-request-sent",
            vec![target.to_string()],
        );
        self.l3_emit(dev, iface, MacAddr::BROADCAST, payload);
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
        let Some(p) = d.pending.get(&ip) else {
            return;
        };
        if p.attempts != attempt {
            return;
        }
        if attempt < ARP_ATTEMPTS {
            let iface = p.iface;
            self.send_arp_request(dev, iface, ip, attempt + 1);
            return;
        }
        let Some(p) = d.pending.remove(&ip) else {
            return;
        };
        let routing = d.ip_routing;
        let src_mac = d.l3.get(p.iface).map_or(MacAddr::ZERO, |x| x.mac);
        let local: Vec<bool> = p.packets.iter().map(|k| d.owns_ip(k.src)).collect();
        if let Some(first) = p.packets.first() {
            let f = Frame {
                src: src_mac,
                dst: MacAddr::ZERO,
                vlan: None,
                payload: L3::Ipv4(first.clone()),
            };
            self.trace_if(
                dev,
                p.iface,
                Direction::Drop,
                &f,
                "arp-failed",
                vec![ip.to_string()],
            );
        }
        if routing {
            for (pkt, is_local) in p.packets.into_iter().zip(local) {
                if !is_local {
                    self.icmp_error(dev, p.iface, &pkt, |quoted| Icmp::DestUnreachable {
                        code: Unreachable::Host,
                        quoted,
                    });
                }
            }
        }
    }

    /// Ruta hacia `dst`: (interfaz de salida, siguiente salto).
    pub(crate) fn route(&self, dev: &str, dst: Ipv4Addr) -> Option<(usize, Ipv4Addr)> {
        let d = self.devices.get(dev)?;
        if d.ip_routing {
            return self.router_lookup(d, dst);
        }
        // Equipo final (o switch gestionado): su red y, si no, la puerta de enlace.
        let gw = d.gateway();
        let candidates: Vec<(usize, crate::addr::IfaceAddr)> =
            d.l3.iter()
                .enumerate()
                .filter_map(|(i, x)| x.addr.map(|a| (i, a)))
                .collect();
        if let Some(&(i, _)) = candidates
            .iter()
            .find(|(i, a)| a.prefix().contains(dst) && self.iface_up(dev, *i))
            .or_else(|| candidates.iter().find(|(_, a)| a.prefix().contains(dst)))
        {
            return Some((i, dst));
        }
        let gw = gw?;
        candidates
            .iter()
            .find(|(_, a)| a.prefix().contains(gw))
            .map(|&(i, _)| (i, gw))
    }

    /// Red conectada (en una interfaz activa) que contiene `ip`.
    fn connected_iface(&self, d: &DeviceRt, ip: Ipv4Addr) -> Option<usize> {
        d.l3.iter()
            .enumerate()
            .filter(|(i, _)| self.iface_up(&d.id, *i))
            .filter_map(|(i, x)| x.addr.map(|a| (i, a)))
            .filter(|(_, a)| a.prefix().contains(ip))
            .max_by_key(|(_, a)| a.len)
            .map(|(i, _)| i)
    }

    /// Coincidencia más larga; a igual longitud gana la menor distancia administrativa.
    fn router_lookup(&self, d: &DeviceRt, dst: Ipv4Addr) -> Option<(usize, Ipv4Addr)> {
        // (longitud, distancia, interfaz, siguiente salto)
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
        for (i, x) in d.l3.iter().enumerate() {
            if let Some(a) = x.addr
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
                (Some(i), nh) => self.iface_up(&d.id, i).then(|| (i, nh.unwrap_or(dst))),
                (None, Some(nh)) => self.connected_iface(d, nh).map(|i| (i, nh)),
                (None, None) => None,
            };
            if let Some((i, nh)) = resolved {
                consider((r.prefix.len, r.distance, i, nh));
            }
        }
        for r in &d.dyn_routes {
            if r.prefix.contains(dst) && self.iface_up(&d.id, r.iface) {
                consider((r.prefix.len, r.distance(), r.iface, r.next_hop));
            }
        }
        best.map(|(_, _, i, nh)| (i, nh))
    }

    /// Envía un paquete IP originado o reenviado por el dispositivo, resolviendo con ARP.
    pub(crate) fn resolve_and_send(
        &mut self,
        dev: &str,
        iface: usize,
        next_hop: Ipv4Addr,
        pkt: Ipv4,
    ) {
        let now = self.now();
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(x) = d.l3.get(iface) else {
            return;
        };
        // Difusión o enlace punto a punto: no hace falta ARP.
        let bcast = pkt.dst == Ipv4Addr::BROADCAST
            || x.addr
                .is_some_and(|a| a.len < 31 && a.prefix().broadcast() == pkt.dst);
        if x.p2p || bcast {
            self.l3_emit(dev, iface, MacAddr::BROADCAST, L3::Ipv4(pkt));
            return;
        }
        if let Some(e) = d
            .arp
            .get(&next_hop)
            .filter(|e| now.saturating_sub(e.learned) < ARP_TTL)
            .copied()
        {
            self.l3_emit(dev, iface, e.mac, L3::Ipv4(pkt));
            return;
        }
        let first = !d.pending.contains_key(&next_hop);
        d.pending
            .entry(next_hop)
            .or_insert(Pending {
                iface,
                packets: Vec::new(),
                attempts: 0,
            })
            .packets
            .push(pkt);
        if first {
            self.send_arp_request(dev, iface, next_hop, 1);
        }
    }

    pub(crate) fn ip_send(&mut self, dev: &str, pkt: Ipv4) -> bool {
        match self.route(dev, pkt.dst) {
            Some((iface, nh)) => {
                self.resolve_and_send(dev, iface, nh, pkt);
                true
            }
            None => false,
        }
    }

    /// IP de origen para enviar a `dst`: la de la interfaz de salida.
    pub(crate) fn source_for(
        &self,
        dev: &str,
        dst: Ipv4Addr,
    ) -> Option<(usize, Ipv4Addr, Ipv4Addr)> {
        let (iface, nh) = self.route(dev, dst)?;
        let src = self.devices.get(dev)?.l3.get(iface)?.addr?.ip;
        Some((iface, nh, src))
    }

    fn icmp_error(
        &mut self,
        dev: &str,
        in_iface: usize,
        orig: &Ipv4,
        make: impl Fn(Quoted) -> Icmp,
    ) {
        // Nunca se genera un error ICMP a causa de otro error ICMP.
        if let IpPayload::Icmp(i) = &orig.payload
            && i.is_error()
        {
            return;
        }
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let Some(src) = d.l3.get(in_iface).and_then(|x| x.addr).map(|a| a.ip) else {
            return;
        };
        let (ident, seq) = match orig.payload {
            IpPayload::Icmp(Icmp::EchoRequest { ident, seq } | Icmp::EchoReply { ident, seq }) => {
                (ident, seq)
            }
            // De un segmento TCP se citan los puertos: el cliente reconoce así su conexión.
            IpPayload::Tcp(ref t) => (t.src_port, t.dst_port),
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
            payload: IpPayload::Icmp(make(quoted)),
        };
        self.ip_send(dev, pkt);
    }

    fn forward(&mut self, dev: &str, in_iface: usize, frame: &Frame, ip: Ipv4) {
        if ip.ttl <= 1 {
            self.trace_if(
                dev,
                in_iface,
                Direction::Drop,
                frame,
                "ttl-expired",
                vec![ip.src.to_string()],
            );
            self.icmp_error(dev, in_iface, &ip, |quoted| Icmp::TimeExceeded { quoted });
            return;
        }
        match self.route(dev, ip.dst) {
            None => {
                self.trace_if(
                    dev,
                    in_iface,
                    Direction::Drop,
                    frame,
                    "no-route",
                    vec![ip.dst.to_string()],
                );
                self.icmp_error(dev, in_iface, &ip, |quoted| Icmp::DestUnreachable {
                    code: Unreachable::Net,
                    quoted,
                });
            }
            Some((iface, nh)) => {
                let name = self.iface_name(dev, iface);
                let (code, args) = if nh == ip.dst {
                    ("ip-forward-direct", vec![ip.dst.to_string(), name])
                } else {
                    ("ip-forward", vec![ip.dst.to_string(), nh.to_string(), name])
                };
                self.trace_if(dev, in_iface, Direction::In, frame, code, args);
                let orig = ip.clone();
                let mut ip = ip;
                let sides = self.devices.get(dev).map(|d| {
                    (
                        d.l3.get(in_iface).and_then(|x| x.nat),
                        d.l3.get(iface).and_then(|x| x.nat),
                    )
                });
                if sides
                    == Some((
                        Some(netsim_schema::NatSide::Inside),
                        Some(netsim_schema::NatSide::Outside),
                    ))
                {
                    match self.nat_outbound(dev, iface, ip) {
                        crate::nat::Outbound::Untouched(p) => ip = p,
                        crate::nat::Outbound::Translated(p) => {
                            ip = p;
                            self.nat_trace(dev, iface, frame, &orig, &ip, false);
                        }
                        crate::nat::Outbound::Exhausted => {
                            let args = vec![orig.src.to_string()];
                            self.trace_if(
                                dev,
                                iface,
                                Direction::Drop,
                                frame,
                                "nat-exhausted",
                                args,
                            );
                            self.icmp_error(dev, in_iface, &orig, |quoted| Icmp::DestUnreachable {
                                code: Unreachable::Host,
                                quoted,
                            });
                            return;
                        }
                    }
                }
                if !self.acl_allows(dev, iface, in_iface, frame, &ip, false) {
                    return;
                }
                ip.ttl -= 1;
                self.resolve_and_send(dev, iface, nh, ip);
            }
        }
    }

    /// Aplica la ACL de entrada o salida de `acl_iface`. Si deniega, lo traza, envía un
    /// ICMP "prohibido por administración" por `err_iface` y devuelve `false`.
    fn acl_allows(
        &mut self,
        dev: &str,
        acl_iface: usize,
        err_iface: usize,
        frame: &Frame,
        ip: &Ipv4,
        inbound: bool,
    ) -> bool {
        let Some(d) = self.devices.get_mut(dev) else {
            return true;
        };
        let Some(name) = d.l3.get(acl_iface).and_then(|x| {
            if inbound {
                x.acl_in.clone()
            } else {
                x.acl_out.clone()
            }
        }) else {
            return true;
        };
        let Some(acl) = d.acls.get_mut(&name) else {
            return true;
        };
        let (idx, permit) = acl.evaluate(ip);
        if let Some(h) = acl.hits.get_mut(idx) {
            *h += 1;
        }
        let line = acl
            .entries
            .get(idx)
            .map_or_else(|| "deny any (implícita)".to_owned(), |e| e.text.clone());
        let dir = if inbound { "in" } else { "out" };
        let iface_name = self.iface_name(dev, acl_iface);
        if permit {
            let args = vec![name, dir.to_owned(), iface_name, line];
            self.trace_if(dev, acl_iface, Direction::In, frame, "acl-permitted", args);
            return true;
        }
        let args = vec![name, dir.to_owned(), iface_name, line];
        self.trace_if(dev, acl_iface, Direction::Drop, frame, "acl-denied", args);
        self.icmp_error(dev, err_iface, ip, |quoted| Icmp::DestUnreachable {
            code: Unreachable::Admin,
            quoted,
        });
        false
    }

    fn deliver_local(&mut self, dev: &str, iface: usize, frame: &Frame, ip: &Ipv4) {
        match &ip.payload {
            IpPayload::Icmp(icmp) => self.deliver_icmp(dev, iface, frame, ip, icmp),
            IpPayload::Udp(u) => self.on_udp(dev, iface, frame, ip, u),
            IpPayload::Tcp(t) => self.on_tcp(dev, iface, frame, ip, t),
            IpPayload::Ospf(o) => self.on_ospf(dev, iface, frame, IpAddr::V4(ip.src), o),
        }
    }

    #[allow(clippy::too_many_lines)]
    fn deliver_icmp(&mut self, dev: &str, iface: usize, frame: &Frame, ip: &Ipv4, icmp: &Icmp) {
        match *icmp {
            Icmp::EchoRequest { ident, seq } => {
                self.trace_if(
                    dev,
                    iface,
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
                // Si el eco iba a una difusión, responde con su propia dirección.
                let src = if d.owns_ip(ip.dst) {
                    ip.dst
                } else {
                    d.l3.get(iface)
                        .and_then(|x| x.addr)
                        .map_or(ip.dst, |a| a.ip)
                };
                let reply = Ipv4 {
                    src,
                    dst: ip.src,
                    ttl,
                    id,
                    payload: IpPayload::Icmp(Icmp::EchoReply { ident, seq }),
                };
                if !self.ip_send(dev, reply) {
                    self.trace_if(
                        dev,
                        iface,
                        Direction::Drop,
                        frame,
                        "no-route-back",
                        vec![ip.src.to_string()],
                    );
                }
            }
            Icmp::EchoReply { ident, seq } => {
                self.trace_if(
                    dev,
                    iface,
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
                            from: IpAddr::V4(ip.src),
                            rtt_ns,
                            ttl: ip.ttl,
                        },
                    );
                }
            }
            Icmp::DestUnreachable { quoted, .. } | Icmp::TimeExceeded { quoted } => {
                let ttl = matches!(icmp, Icmp::TimeExceeded { .. });
                let code = if ttl {
                    "ttl-exceeded-received"
                } else {
                    "unreachable-received"
                };
                self.trace_if(
                    dev,
                    iface,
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
                let admin = matches!(
                    icmp,
                    Icmp::DestUnreachable {
                        code: Unreachable::Admin,
                        ..
                    }
                );
                if !matches_job && admin {
                    self.tcp_prohibited(dev, quoted.ident);
                }
                if matches_job {
                    let from = IpAddr::V4(ip.src);
                    let outcome = if ttl {
                        PingOutcome::TtlExpired { from }
                    } else {
                        PingOutcome::Unreachable { from, admin }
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
        target: IpAddr,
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
        let has_ip = match target {
            IpAddr::V4(_) => d.l3.iter().any(|x| x.addr.is_some()),
            IpAddr::V6(_) => d.l3.iter().any(|x| x.v6_on),
        };
        if !has_ip {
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
                if target.is_ipv6() {
                    tr(lang, "ecos ICMPv6 a", "ICMPv6 echoes to")
                } else {
                    tr(lang, "ecos ICMP a", "ICMP echoes to")
                },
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
        let target = match target {
            IpAddr::V4(t) => t,
            IpAddr::V6(t) => {
                if let Some(j) = self.devices.get_mut(dev).and_then(|d| d.ping.as_mut()) {
                    j.outstanding.insert(seq, now);
                }
                if !self.ping6_send(dev, seq, ident, t) {
                    self.ping_resolved(dev, seq, PingOutcome::NoRoute);
                    return;
                }
                self.sched.schedule_in(
                    PING_TIMEOUT,
                    Priority::Application,
                    Ev::PingTimeout {
                        dev: dev.to_owned(),
                        job,
                        seq,
                    },
                );
                return;
            }
        };
        let Some((iface, nh, src)) = self.source_for(dev, target) else {
            self.ping_resolved(dev, seq, PingOutcome::NoRoute);
            return;
        };
        let Some(d) = self.devices.get_mut(dev) else {
            return;
        };
        let pkt = Ipv4 {
            src,
            dst: target,
            ttl: d.role.default_ttl(),
            id: d.alloc_ip_id(),
            payload: IpPayload::Icmp(Icmp::EchoRequest { ident, seq }),
        };
        let mac = d.l3[iface].mac;
        if let Some(j) = d.ping.as_mut() {
            j.outstanding.insert(seq, now);
        }
        let preview = Frame {
            src: mac,
            dst: MacAddr::ZERO,
            vlan: None,
            payload: L3::Ipv4(pkt.clone()),
        };
        self.trace_if(
            dev,
            iface,
            Direction::Out,
            &preview,
            "echo-request-sent",
            vec![target.to_string(), seq.to_string()],
        );
        self.resolve_and_send(dev, iface, nh, pkt);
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

    pub(crate) fn ping_resolved(&mut self, dev: &str, seq: u16, outcome: PingOutcome) {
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
                PingOutcome::Reply { from, rtt_ns, ttl } if from.is_ipv4() => format!(
                    "{} {from}: bytes={ECHO_DATA_BYTES} {}={} TTL={ttl}\n",
                    tr(lang, "Respuesta de", "Reply from"),
                    tr(lang, "tiempo", "time"),
                    ms_text(rtt_ns),
                ),
                PingOutcome::Reply { from, rtt_ns, .. } => format!(
                    "{} {from}: {}={}\n",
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
                PingOutcome::Unreachable { from, admin } => format!(
                    "{} {from}: {}\n",
                    tr(lang, "Respuesta de", "Reply from"),
                    if admin {
                        tr(
                            lang,
                            "destino inaccesible (prohibido por una ACL).",
                            "destination unreachable (administratively prohibited).",
                        )
                    } else {
                        tr(lang, "destino inaccesible.", "destination unreachable.")
                    },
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

    /// Prompt y estado de ocupado de la consola (ocupada durante un ping, una resolución
    /// DNS o un `ipconfig /renew`).
    pub(crate) fn emit_prompt(&mut self, dev: &str) {
        let Some(d) = self.devices.get(dev) else {
            return;
        };
        let prompt = match d.role {
            Role::Host | Role::Ap | Role::Inert => "C:\\>".to_owned(),
            Role::Switch { .. } | Role::Router => crate::cli::prompt(d),
        };
        // Las cargas del navegador no ocupan la consola.
        let busy = d.ping.is_some()
            || d.resolves
                .values()
                .any(|r| !matches!(r.then, crate::device::AfterResolve::Browse { .. }))
            || d.dhcp_clients.values().any(|c| c.notify);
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
            config: Box::new(cfg),
        });
    }

    // ---------------------------------------------------------------- consultas

    pub(crate) fn route_rows(&self, dev: &str) -> Vec<RouteRow> {
        let Some(d) = self.devices.get(dev) else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        if !d.ip_routing {
            return rows;
        }
        for (i, x) in d.l3.iter().enumerate() {
            if let Some(a) = x.addr
                && self.iface_up(dev, i)
            {
                rows.push(RouteRow {
                    code: "C",
                    prefix: a.prefix().to_string(),
                    next_hop: None,
                    port: Some(x.name.clone()),
                    distance: None,
                    metric: None,
                });
            }
        }
        for r in &d.routes {
            let installed = match (r.exit, r.next_hop) {
                (Some(i), _) => self.iface_up(dev, i),
                (None, Some(nh)) => self.connected_iface(d, nh).is_some(),
                (None, None) => false,
            };
            if installed {
                rows.push(RouteRow {
                    code: "S",
                    prefix: r.prefix.to_string(),
                    next_hop: r.next_hop.map(|n| n.to_string()),
                    port: r.exit.map(|i| d.l3[i].name.clone()),
                    distance: Some(r.distance),
                    metric: Some(0),
                });
            }
        }
        // Rutas dinámicas: solo la de menor distancia administrativa de cada prefijo.
        for r in &d.dyn_routes {
            if !self.iface_up(dev, r.iface) {
                continue;
            }
            let p = r.prefix.to_string();
            let beaten = rows
                .iter()
                .any(|x| x.prefix == p && x.distance.unwrap_or(0) <= r.distance())
                || d.dyn_routes
                    .iter()
                    .any(|o| o.prefix == r.prefix && o.distance() < r.distance());
            if !beaten {
                rows.push(RouteRow {
                    code: r.code(),
                    prefix: p,
                    next_hop: Some(r.next_hop.to_string()),
                    port: Some(d.l3[r.iface].name.clone()),
                    distance: Some(r.distance()),
                    metric: Some(r.metric),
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
                .map(|((vlan, m), e)| MacRow {
                    vlan: *vlan,
                    mac: m.to_string(),
                    port: self.port_display(dev, e.port),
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
                    port: d.l3.get(e.iface).map_or_default(|x| x.name.clone()),
                    age_s: age(e.learned),
                })
                .collect(),
            routes: self.route_rows(dev),
            interfaces: d
                .l3
                .iter()
                .enumerate()
                .map(|(i, x)| IfaceRow {
                    name: x.name.clone(),
                    ip: x.addr.map(|a| a.ip.to_string()),
                    prefix_len: x.addr.map(|a| a.len),
                    dhcp: x.dhcp,
                    up: self.iface_up(dev, i),
                })
                .collect(),
            gateway: d.gateway().map(|g| g.to_string()),
            dns: d.dns_server().map(|g| g.to_string()),
            leases: d
                .leases
                .iter()
                .map(|(mac, l)| LeaseRow {
                    ip: l.ip.to_string(),
                    mac: mac.to_string(),
                    pool: l.pool.clone(),
                })
                .collect(),
            stp: self.stp_table(dev),
            ospf: self.ospf_table(dev, crate::ospf::Fam::V4),
            ospf3: self.ospf_table(dev, crate::ospf::Fam::V6),
            ipv6: self.iface6_rows(dev),
            gateway6: d.gateway6().map(|g| g.to_string()),
            routes6: self.route6_rows(dev),
            neighbors6: self.nd_rows(dev),
            channels: self.channel_rows(dev),
            wireless: self.wireless_view(dev),
            acls: d
                .acls
                .values()
                .map(|a| AclView {
                    name: a.name.clone(),
                    extended: a.kind == netsim_schema::AclKind::Extended,
                    entries: a
                        .entries
                        .iter()
                        .zip(&a.hits)
                        .map(|(e, h)| AclLine {
                            text: e.text.clone(),
                            matches: *h,
                        })
                        .collect(),
                    implicit_matches: a.hits.last().copied().unwrap_or(0),
                })
                .collect(),
            nat: self.nat_rows(dev),
        })
    }
}
