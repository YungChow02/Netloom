//! OSPF de estado de enlace, compartido por OSPFv2 (IPv4) y OSPFv3 (IPv6), con varias áreas.
//!
//! - Saludos cada 10 s a `224.0.0.5` (v2) o `ff02::5` desde la dirección de enlace local (v3);
//!   un vecino que calla 40 s se da por perdido. Las dos interfaces deben estar en la misma
//!   área.
//! - Al verse mutuamente en los saludos, los dos routers pasan a adyacencia completa e
//!   intercambian la base de datos de esa área (sin las fases intermedias de la norma).
//! - Cada router anuncia en cada área un LSA de router con sus vecinos y redes de esa área.
//!   Dijkstra calcula las rutas del área comprobando que cada enlace exista en los dos
//!   sentidos.
//! - Un router con interfaces en el área 0 y en otra es frontera de área (ABR): anuncia en
//!   cada área un LSA de resumen con las redes de las demás (rutas «O IA»). Hacia el área 0
//!   solo resume las redes propias de las otras áreas; un ABR solo usa los resúmenes del
//!   área 0. Así no hay bucles entre áreas.
//! - DR y BDR se eligen solo para mostrarlos: todos los routers del segmento son
//!   adyacentes entre sí.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, Ipv4Addr};

use netsim_schema::{DeviceConfig, PortMedia};

use crate::addr::{MacAddr, parse_ipv4};
use crate::addr6::{ALL_OSPF6, NetPrefix, multicast_mac};
use crate::api::{Direction, OspfAreaRow, OspfNeighborRow, OspfTable};
use crate::core::{Core, Ev};
use crate::device::L3Kind;
use crate::packet::{Frame, IP_OSPF, IpPayload, Ipv4, L3, Lsa, LsaKind, LsaLink, Ospf, OspfBody};
use crate::packet5::{Ip6Payload, Ipv6};
use crate::{Priority, SimTime};

pub const OSPF_HELLO: SimTime = SimTime::from_secs(10);
pub const OSPF_DEAD: SimTime = SimTime::from_secs(40);
pub const AD_OSPF: u8 = 110;
/// Ancho de banda de referencia (Mbit/s).
const OSPF_REFERENCE_MBPS: u32 = 100;

/// Familia de direcciones del proceso.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fam {
    V4,
    V6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NeighborState {
    Init,
    Full,
}

#[derive(Clone, Debug)]
pub struct Neighbor {
    pub ip: IpAddr,
    pub state: NeighborState,
    pub last: SimTime,
}

/// Interfaz que participa en el proceso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OspfIf {
    pub iface: usize,
    pub area: u32,
    /// Origen de los paquetes: la IPv4 de la interfaz o su enlace local.
    pub src: IpAddr,
    /// Longitud de prefijo (solo v2; se comprueba en los saludos).
    pub mask_len: u8,
    pub prefixes: Vec<NetPrefix>,
}

/// Ruta calculada por el proceso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OspfRoute {
    pub prefix: NetPrefix,
    pub next_hop: IpAddr,
    pub iface: usize,
    pub metric: u32,
    /// Entre áreas («O IA»).
    pub inter: bool,
}

type Hop = (usize, IpAddr);
type LsKey = (LsaKind, Ipv4Addr);

#[derive(Clone, Debug)]
pub struct OspfRt {
    pub fam: Fam,
    pub process_id: u16,
    pub configured_id: Option<Ipv4Addr>,
    pub router_id: Ipv4Addr,
    /// (dirección, comodín, área) de cada `network` (solo v2).
    pub networks: Vec<(u32, u32, u32)>,
    pub passive: Vec<String>,
    pub active: Vec<OspfIf>,
    /// Vecinos por (interfaz, router-id).
    pub neighbors: BTreeMap<(usize, Ipv4Addr), Neighbor>,
    /// Base de datos por área.
    pub lsdb: BTreeMap<u32, BTreeMap<LsKey, Lsa>>,
    pub seq: u32,
    pub routes: Vec<OspfRoute>,
    /// Coste de las redes de cada área (intra-área y conectadas), para los resúmenes.
    pub intra: BTreeMap<u32, BTreeMap<NetPrefix, u32>>,
    /// Redes entre áreas aprendidas por el área 0.
    pub backbone_inter: BTreeMap<NetPrefix, u32>,
    pub generation: u64,
    pub started: bool,
}

impl OspfRt {
    fn empty(fam: Fam, process_id: u16, configured_id: Option<Ipv4Addr>) -> Self {
        Self {
            fam,
            process_id,
            configured_id,
            router_id: Ipv4Addr::UNSPECIFIED,
            networks: Vec::new(),
            passive: Vec::new(),
            active: Vec::new(),
            neighbors: BTreeMap::new(),
            lsdb: BTreeMap::new(),
            seq: 0,
            routes: Vec::new(),
            intra: BTreeMap::new(),
            backbone_inter: BTreeMap::new(),
            generation: 0,
            started: false,
        }
    }

    fn keep(mut self, prev: Option<Self>) -> Self {
        if let Some(p) = prev {
            self.generation = p.generation;
            self.started = p.started;
            self.seq = p.seq;
            if p.configured_id == self.configured_id && p.process_id == self.process_id {
                self.router_id = p.router_id;
                self.active = p.active;
                self.neighbors = p.neighbors;
                self.lsdb = p.lsdb;
                self.routes = p.routes;
                self.intra = p.intra;
                self.backbone_inter = p.backbone_inter;
            } else {
                // Cambió la identidad: el proceso arranca de cero (como `clear ip ospf`).
                self.started = false;
            }
        }
        self
    }

    pub fn from_v2_config(cfg: &DeviceConfig, prev: Option<Self>) -> Option<Self> {
        let oc = cfg.ospf.as_ref()?;
        let mut o = Self::empty(
            Fam::V4,
            oc.process_id,
            oc.router_id.as_deref().and_then(parse_ipv4),
        );
        o.networks = oc
            .networks
            .iter()
            .filter_map(|n| {
                let a = u32::from(parse_ipv4(&n.address)?);
                let w = u32::from(parse_ipv4(&n.wildcard)?);
                Some((a & !w, w, n.area))
            })
            .collect();
        o.passive.clone_from(&oc.passive_interfaces);
        Some(o.keep(prev))
    }

    pub fn from_v3_config(cfg: &DeviceConfig, prev: Option<Self>) -> Option<Self> {
        let oc = cfg.ospfv3.as_ref()?;
        let mut o = Self::empty(
            Fam::V6,
            oc.process_id,
            oc.router_id.as_deref().and_then(parse_ipv4),
        );
        o.passive.clone_from(&oc.passive_interfaces);
        Some(o.keep(prev))
    }

    /// Área de la sentencia `network` más específica que cubre `ip`.
    fn area_for(&self, ip: Ipv4Addr) -> Option<u32> {
        let ip = u32::from(ip);
        self.networks
            .iter()
            .filter(|&&(a, w, _)| ip & !w == a)
            .min_by_key(|&&(_, w, _)| w.count_ones())
            .map(|&(_, _, area)| area)
    }

    fn area_of(&self, iface: usize) -> Option<u32> {
        self.active
            .iter()
            .find(|a| a.iface == iface)
            .map(|a| a.area)
    }

    fn areas(&self) -> BTreeSet<u32> {
        self.active.iter().map(|a| a.area).collect()
    }

    /// Router frontera de área: interfaces en el área 0 y en alguna otra.
    pub fn is_abr(&self) -> bool {
        let a = self.areas();
        a.contains(&0) && a.len() > 1
    }
}

fn passive(list: &[String], name: &str) -> bool {
    list.iter().any(|p| p.eq_ignore_ascii_case(name))
}

impl Core {
    pub(crate) fn ospf_get(&self, dev: &str, fam: Fam) -> Option<&OspfRt> {
        let d = self.devices.get(dev)?;
        match fam {
            Fam::V4 => d.ospf.as_ref(),
            Fam::V6 => d.ospf3.as_ref(),
        }
    }

    fn ospf_mut(&mut self, dev: &str, fam: Fam) -> Option<&mut OspfRt> {
        let d = self.devices.get_mut(dev)?;
        match fam {
            Fam::V4 => d.ospf.as_mut(),
            Fam::V6 => d.ospf3.as_mut(),
        }
    }

    /// Coste de una interfaz: `ip ospf cost` o 100 Mbit/s entre el ancho de banda.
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

    /// Interfaces que participan ahora en el proceso.
    fn ospf_current(&self, dev: &str, o: &OspfRt) -> Vec<OspfIf> {
        let Some(d) = self.devices.get(dev) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for (i, x) in d.l3.iter().enumerate() {
            if !self.iface_up(dev, i) {
                continue;
            }
            match o.fam {
                Fam::V4 => {
                    let Some(a) = x.addr else { continue };
                    let Some(area) = o.area_for(a.ip) else {
                        continue;
                    };
                    out.push(OspfIf {
                        iface: i,
                        area,
                        src: IpAddr::V4(a.ip),
                        mask_len: a.len,
                        prefixes: vec![NetPrefix::V4(a.prefix())],
                    });
                }
                Fam::V6 => {
                    let (Some(area), Some(ll), true) = (x.ospf6_area, x.link_local(), x.v6_on)
                    else {
                        continue;
                    };
                    let mut prefixes: Vec<NetPrefix> =
                        x.globals6().map(|a| NetPrefix::V6(a.prefix())).collect();
                    prefixes.sort();
                    prefixes.dedup();
                    out.push(OspfIf {
                        iface: i,
                        area,
                        src: IpAddr::V6(ll),
                        mask_len: 0,
                        prefixes,
                    });
                }
            }
        }
        out
    }

    pub(crate) fn ospf_refresh(&mut self, dev: &str, fam: Fam) {
        let Some(o) = self.ospf_get(dev, fam) else {
            return;
        };
        let started = o.started;
        let old = o.active.clone();
        let probe = o.clone();
        let cur = self.ospf_current(dev, &probe);
        if !started {
            let rid = probe.configured_id.unwrap_or_else(|| {
                self.devices
                    .get(dev)
                    .and_then(|d| d.l3.iter().filter_map(|x| x.addr.map(|a| a.ip)).max())
                    .unwrap_or(Ipv4Addr::UNSPECIFIED)
            });
            // OSPFv3 necesita un router-id: sin IPv4 en el router, hay que fijarlo a mano.
            if rid.is_unspecified() {
                return;
            }
            let generation = self.fresh_gen();
            if let Some(o) = self.ospf_mut(dev, fam) {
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
        // Se pierde la adyacencia si la interfaz sale o cambia de área.
        let keep = |i: usize| {
            cur.iter()
                .any(|c| c.iface == i && old.iter().any(|p| p.iface == i && p.area == c.area))
                || (cur.iter().any(|c| c.iface == i) && !old.iter().any(|p| p.iface == i))
        };
        // Los saludos de despedida se construyen antes de cambiar las interfaces activas.
        let dropped: Vec<(usize, Ipv4Addr, Option<Frame>)> = probe
            .neighbors
            .keys()
            .filter(|(i, _)| !keep(*i))
            .map(|(i, rid)| (*i, *rid, self.ospf_hello_frame(dev, fam, *i)))
            .collect();
        if let Some(o) = self.ospf_mut(dev, fam) {
            o.neighbors.retain(|(i, _), _| keep(*i));
            o.active.clone_from(&cur);
            let areas: BTreeSet<u32> = cur.iter().map(|a| a.area).collect();
            o.lsdb.retain(|a, _| areas.contains(a));
            o.intra.retain(|a, _| areas.contains(a));
        }
        for (i, rid, frame) in dropped {
            if let Some(f) = frame {
                let name = self.iface_name(dev, i);
                self.trace_if(
                    dev,
                    i,
                    Direction::Drop,
                    &f,
                    "ospf-neighbor-down",
                    vec![rid.to_string(), name],
                );
            }
        }
        self.ospf_originate(dev, fam);
        self.ospf_spf(dev, fam, cur.first().map(|a| a.iface));
        if started {
            for c in &cur {
                if !old.iter().any(|p| p.iface == c.iface) {
                    self.ospf_send_hello(dev, fam, c.iface);
                }
            }
        }
    }

    fn ospf_fam_by_gen(&self, dev: &str, generation: u64) -> Option<Fam> {
        [Fam::V4, Fam::V6].into_iter().find(|f| {
            self.ospf_get(dev, *f)
                .is_some_and(|o| o.generation == generation)
        })
    }

    pub(crate) fn on_ospf_dead(
        &mut self,
        dev: &str,
        v3: bool,
        iface: usize,
        rid: Ipv4Addr,
        heard: SimTime,
    ) {
        let fam = if v3 { Fam::V6 } else { Fam::V4 };
        let Some(o) = self.ospf_mut(dev, fam) else {
            return;
        };
        if o.neighbors
            .get(&(iface, rid))
            .is_none_or(|n| n.last != heard)
        {
            return;
        }
        o.neighbors.remove(&(iface, rid));
        if let Some(f) = self.ospf_hello_frame(dev, fam, iface) {
            let args = vec![rid.to_string(), self.iface_name(dev, iface)];
            self.trace_if(dev, iface, Direction::Drop, &f, "ospf-dead-timer", args);
        }
        self.ospf_originate(dev, fam);
        self.ospf_spf(dev, fam, Some(iface));
    }

    pub(crate) fn on_ospf_hello(&mut self, dev: &str, generation: u64) {
        let Some(fam) = self.ospf_fam_by_gen(dev, generation) else {
            return;
        };
        let ifaces: Vec<usize> = self
            .ospf_get(dev, fam)
            .map_or_default(|o| o.active.iter().map(|a| a.iface).collect());
        for i in ifaces {
            self.ospf_send_hello(dev, fam, i);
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

    /// DR y BDR del segmento (solo informativo): mayor router-id. En v2 se muestran por su
    /// dirección; en v3, por su router-id.
    fn ospf_dr(&self, dev: &str, fam: Fam, iface: usize) -> (Ipv4Addr, Ipv4Addr) {
        let none = (Ipv4Addr::UNSPECIFIED, Ipv4Addr::UNSPECIFIED);
        let Some(d) = self.devices.get(dev) else {
            return none;
        };
        let (Some(o), Some(x)) = (self.ospf_get(dev, fam), d.l3.get(iface)) else {
            return none;
        };
        if x.p2p {
            return none;
        }
        let shown = |rid: Ipv4Addr, ip: IpAddr| match (fam, ip) {
            (Fam::V4, IpAddr::V4(a)) => a,
            _ => rid,
        };
        let mut cands: Vec<(Ipv4Addr, Ipv4Addr)> = o
            .neighbors
            .iter()
            .filter(|((i, _), n)| *i == iface && n.state == NeighborState::Full)
            .map(|((_, rid), n)| (*rid, shown(*rid, n.ip)))
            .collect();
        if let Some(a) = o.active.iter().find(|a| a.iface == iface) {
            cands.push((o.router_id, shown(o.router_id, a.src)));
        }
        cands.sort_by_key(|c| std::cmp::Reverse(c.0));
        let dr = cands.first().map_or(Ipv4Addr::UNSPECIFIED, |c| c.1);
        let bdr = cands.get(1).map_or(Ipv4Addr::UNSPECIFIED, |c| c.1);
        (dr, bdr)
    }

    fn ospf_packet(&self, dev: &str, fam: Fam, iface: usize, body: OspfBody) -> Option<Frame> {
        let o = self.ospf_get(dev, fam)?;
        let a = o.active.iter().find(|a| a.iface == iface)?;
        let mac = self
            .devices
            .get(dev)
            .and_then(|d| d.l3.get(iface))
            .map_or(MacAddr::ZERO, |x| x.mac);
        let ospf = Ospf {
            v3: fam == Fam::V6,
            router_id: o.router_id,
            area: a.area,
            body,
        };
        let (dst, payload) = match a.src {
            IpAddr::V4(src) => (
                MacAddr::for_multicast(IP_OSPF),
                L3::Ipv4(Ipv4 {
                    src,
                    dst: IP_OSPF,
                    ttl: 1,
                    id: 0,
                    payload: IpPayload::Ospf(ospf),
                }),
            ),
            IpAddr::V6(src) => (
                multicast_mac(ALL_OSPF6),
                L3::Ipv6(Ipv6 {
                    src,
                    dst: ALL_OSPF6,
                    hop_limit: 1,
                    payload: Ip6Payload::Ospf(ospf),
                }),
            ),
        };
        Some(Frame {
            src: mac,
            dst,
            vlan: None,
            payload,
        })
    }

    fn ospf_hello_frame(&self, dev: &str, fam: Fam, iface: usize) -> Option<Frame> {
        let o = self.ospf_get(dev, fam)?;
        let a = o.active.iter().find(|a| a.iface == iface)?;
        let neighbors = o
            .neighbors
            .keys()
            .filter(|(i, _)| *i == iface)
            .map(|(_, rid)| *rid)
            .collect();
        let (dr, bdr) = self.ospf_dr(dev, fam, iface);
        self.ospf_packet(
            dev,
            fam,
            iface,
            OspfBody::Hello {
                mask_len: a.mask_len,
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

    fn ospf_send_hello(&mut self, dev: &str, fam: Fam, iface: usize) {
        let name = self.iface_name(dev, iface);
        let is_passive = self
            .ospf_get(dev, fam)
            .is_some_and(|o| passive(&o.passive, &name));
        if is_passive {
            return;
        }
        if let Some(f) = self.ospf_hello_frame(dev, fam, iface) {
            self.ospf_emit(dev, iface, f, "ospf-hello-sent", vec![name]);
        }
    }

    fn ospf_send_lsas(&mut self, dev: &str, fam: Fam, iface: usize, lsas: Vec<Lsa>) {
        if lsas.is_empty() {
            return;
        }
        let n = lsas.len().to_string();
        if let Some(f) = self.ospf_packet(dev, fam, iface, OspfBody::Update { lsas }) {
            let name = self.iface_name(dev, iface);
            self.ospf_emit(dev, iface, f, "ospf-lsu-sent", vec![name, n]);
        }
    }

    /// Interfaces del área con al menos una adyacencia completa.
    fn ospf_flood_ifaces(
        &self,
        dev: &str,
        fam: Fam,
        area: u32,
        except: Option<usize>,
    ) -> Vec<usize> {
        let Some(o) = self.ospf_get(dev, fam) else {
            return Vec::new();
        };
        let set: BTreeSet<usize> = o
            .neighbors
            .iter()
            .filter(|(_, n)| n.state == NeighborState::Full)
            .map(|((i, _), _)| *i)
            .filter(|i| Some(*i) != except && o.area_of(*i) == Some(area))
            .collect();
        set.into_iter().collect()
    }

    /// Instala un LSA propio en el área y lo difunde si cambió.
    fn ospf_install_own(
        &mut self,
        dev: &str,
        fam: Fam,
        area: u32,
        kind: LsaKind,
        links: Vec<LsaLink>,
    ) {
        let Some(o) = self.ospf_mut(dev, fam) else {
            return;
        };
        let rid = o.router_id;
        let db = o.lsdb.entry(area).or_default();
        if db.get(&(kind, rid)).is_some_and(|l| l.links == links) {
            return;
        }
        if kind == LsaKind::Summary && links.is_empty() && !db.contains_key(&(kind, rid)) {
            return;
        }
        o.seq += 1;
        let lsa = Lsa {
            kind,
            router: rid,
            seq: o.seq,
            links,
        };
        db.insert((kind, rid), lsa.clone());
        for i in self.ospf_flood_ifaces(dev, fam, area, None) {
            self.ospf_send_lsas(dev, fam, i, vec![lsa.clone()]);
        }
    }

    /// Genera y difunde los LSA de router propios, uno por área.
    fn ospf_originate(&mut self, dev: &str, fam: Fam) {
        let Some(o) = self.ospf_get(dev, fam) else {
            return;
        };
        let o = o.clone();
        for area in o.areas() {
            let mut links = Vec::new();
            for a in o.active.iter().filter(|a| a.area == area) {
                let cost = self.ospf_cost(dev, a.iface);
                for p in &a.prefixes {
                    links.push(LsaLink::Stub { prefix: *p, cost });
                }
                for ((j, nrid), n) in &o.neighbors {
                    if *j == a.iface && n.state == NeighborState::Full {
                        links.push(LsaLink::Router { id: *nrid, cost });
                    }
                }
            }
            links.sort();
            links.dedup();
            self.ospf_install_own(dev, fam, area, LsaKind::Router, links);
        }
    }

    /// Un ABR anuncia en cada área las redes de las demás.
    fn ospf_summaries(&mut self, dev: &str, fam: Fam) {
        let Some(o) = self.ospf_get(dev, fam) else {
            return;
        };
        let o = o.clone();
        let abr = o.is_abr();
        for area in o.areas() {
            let mut sum: BTreeMap<NetPrefix, u32> = BTreeMap::new();
            if abr {
                for (b, nets) in &o.intra {
                    if *b == area {
                        continue;
                    }
                    for (p, c) in nets {
                        let e = sum.entry(*p).or_insert(*c);
                        *e = (*e).min(*c);
                    }
                }
                if area != 0 {
                    for (p, c) in &o.backbone_inter {
                        let e = sum.entry(*p).or_insert(*c);
                        *e = (*e).min(*c);
                    }
                }
                if let Some(own) = o.intra.get(&area) {
                    sum.retain(|p, _| !own.contains_key(p));
                }
            }
            let links = sum
                .into_iter()
                .map(|(prefix, cost)| LsaLink::Stub { prefix, cost })
                .collect();
            self.ospf_install_own(dev, fam, area, LsaKind::Summary, links);
        }
    }

    /// Dijkstra de un área: coste y primer salto hacia cada router.
    fn ospf_area_spf(
        &self,
        dev: &str,
        o: &OspfRt,
        area: u32,
    ) -> BTreeMap<Ipv4Addr, (u32, Option<Hop>)> {
        let me = o.router_id;
        let empty = BTreeMap::new();
        let db = o.lsdb.get(&area).unwrap_or(&empty);
        let router = |r: Ipv4Addr| db.get(&(LsaKind::Router, r));
        let links_to = |a: Ipv4Addr, b: Ipv4Addr| {
            router(a).is_some_and(|l| {
                l.links
                    .iter()
                    .any(|k| matches!(k, LsaLink::Router { id, .. } if *id == b))
            })
        };
        let mut direct: BTreeMap<Ipv4Addr, (u32, usize, IpAddr)> = BTreeMap::new();
        for ((i, rid), n) in &o.neighbors {
            if n.state != NeighborState::Full || o.area_of(*i) != Some(area) || !links_to(*rid, me)
            {
                continue;
            }
            let cand = (self.ospf_cost(dev, *i), *i, n.ip);
            if direct.get(rid).is_none_or(|d| cand < *d) {
                direct.insert(*rid, cand);
            }
        }
        let mut dist: BTreeMap<Ipv4Addr, (u32, Option<Hop>)> = BTreeMap::new();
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
                router(u).map_or_default(|l| {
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
        dist
    }

    /// Calcula las rutas (intra y entre áreas). `at` es la interfaz para la traza.
    fn ospf_spf(&mut self, dev: &str, fam: Fam, at: Option<usize>) {
        let Some(o) = self.ospf_get(dev, fam) else {
            return;
        };
        let o = o.clone();
        let me = o.router_id;
        let abr = o.is_abr();
        // prefijo -> (inter, coste, interfaz, siguiente salto); intra gana a inter.
        let mut best: BTreeMap<NetPrefix, (bool, u32, usize, IpAddr)> = BTreeMap::new();
        let offer = |best: &mut BTreeMap<NetPrefix, (bool, u32, usize, IpAddr)>,
                     p: NetPrefix,
                     cand: (bool, u32, usize, IpAddr)| {
            if best.get(&p).is_none_or(|b| (cand.0, cand.1) < (b.0, b.1)) {
                best.insert(p, cand);
            }
        };
        let mut intra: BTreeMap<u32, BTreeMap<NetPrefix, u32>> = BTreeMap::new();
        let mut backbone_inter = BTreeMap::new();
        for area in o.areas() {
            let dist = self.ospf_area_spf(dev, &o, area);
            let nets = intra.entry(area).or_default();
            for a in o.active.iter().filter(|a| a.area == area) {
                let c = self.ospf_cost(dev, a.iface);
                for p in &a.prefixes {
                    let e = nets.entry(*p).or_insert(c);
                    *e = (*e).min(c);
                }
            }
            let empty = BTreeMap::new();
            let db = o.lsdb.get(&area).unwrap_or(&empty);
            for ((kind, r), l) in db {
                let Some(&(cost, fh)) = dist.get(r) else {
                    continue;
                };
                let summary = *kind == LsaKind::Summary;
                // Un ABR solo usa los resúmenes del área 0.
                if summary && (*r == me || (abr && area != 0)) {
                    continue;
                }
                for k in &l.links {
                    let LsaLink::Stub { prefix, cost: c } = k else {
                        continue;
                    };
                    let total = cost.saturating_add(*c);
                    if !summary {
                        let e = nets.entry(*prefix).or_insert(total);
                        *e = (*e).min(total);
                    } else if area == 0 {
                        let e = backbone_inter.entry(*prefix).or_insert(total);
                        *e = (*e).min(total);
                    }
                    if let Some((iface, nh)) = fh {
                        offer(&mut best, *prefix, (summary, total, iface, nh));
                    }
                }
            }
        }
        let routes: Vec<OspfRoute> = best
            .into_iter()
            .filter(|(p, _)| !self.connected_net(dev, *p))
            .map(|(prefix, (inter, metric, iface, next_hop))| OspfRoute {
                prefix,
                next_hop,
                iface,
                metric,
                inter,
            })
            .collect();
        let Some(om) = self.ospf_mut(dev, fam) else {
            return;
        };
        om.intra = intra;
        om.backbone_inter = backbone_inter;
        let changed = om.routes != routes;
        om.routes = routes;
        let n = om.routes.len().to_string();
        if changed {
            self.rebuild_dyn_routes(dev);
            if let Some(i) = at
                && let Some(f) = self.ospf_hello_frame(dev, fam, i)
            {
                self.trace_if(dev, i, Direction::In, &f, "ospf-spf", vec![n]);
            }
        }
        self.ospf_summaries(dev, fam);
    }

    fn connected_net(&self, dev: &str, p: NetPrefix) -> bool {
        let Some(d) = self.devices.get(dev) else {
            return false;
        };
        d.l3.iter().enumerate().any(|(i, x)| {
            self.iface_up(dev, i)
                && match p {
                    NetPrefix::V4(p) => x.addr.is_some_and(|a| a.prefix() == p),
                    NetPrefix::V6(p) => x.v6_on && x.globals6().any(|a| a.prefix() == p),
                }
        })
    }

    /// Paquete OSPF recibido por una interfaz (v2 o v3).
    pub(crate) fn on_ospf(
        &mut self,
        dev: &str,
        iface: usize,
        frame: &Frame,
        src: IpAddr,
        pkt: &Ospf,
    ) {
        let fam = if pkt.v3 { Fam::V6 } else { Fam::V4 };
        let Some(o) = self.ospf_get(dev, fam) else {
            return;
        };
        let Some(a) = o.active.iter().find(|a| a.iface == iface).cloned() else {
            return;
        };
        let name = self.iface_name(dev, iface);
        if passive(&o.passive, &name) {
            return;
        }
        let me = o.router_id;
        if pkt.area != a.area {
            let args = vec![pkt.area.to_string(), a.area.to_string()];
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
                let mask_bad = fam == Fam::V4 && *mask_len != a.mask_len;
                if mask_bad || *hello_s != 10 || *dead_s != 40 {
                    let args = vec![src.to_string()];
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
                let sees_me = neighbors.contains(&me);
                self.ospf_hello_in(dev, fam, iface, frame, src, pkt.router_id, sees_me);
            }
            OspfBody::Update { lsas } => {
                self.ospf_update_in(dev, fam, iface, frame, src, a.area, lsas);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ospf_hello_in(
        &mut self,
        dev: &str,
        fam: Fam,
        iface: usize,
        frame: &Frame,
        src: IpAddr,
        rid: Ipv4Addr,
        sees_me: bool,
    ) {
        let now = self.now();
        let name = self.iface_name(dev, iface);
        let mut fresh = false;
        let mut full_now = false;
        let mut lost = false;
        if let Some(o) = self.ospf_mut(dev, fam) {
            let n = o.neighbors.entry((iface, rid)).or_insert_with(|| {
                fresh = true;
                Neighbor {
                    ip: src,
                    state: NeighborState::Init,
                    last: now,
                }
            });
            n.last = now;
            n.ip = src;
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
                v3: fam == Fam::V6,
                iface,
                rid,
                heard: now,
            },
        );
        let rid_s = rid.to_string();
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
            vec![rid_s.clone(), name.clone()],
        );
        if full_now {
            self.trace_if(
                dev,
                iface,
                Direction::In,
                frame,
                "ospf-full",
                vec![rid_s, name],
            );
            let area = self.ospf_get(dev, fam).and_then(|o| o.area_of(iface));
            let lsas: Vec<Lsa> = self
                .ospf_get(dev, fam)
                .and_then(|o| o.lsdb.get(&area?))
                .map_or_default(|db| db.values().cloned().collect());
            self.ospf_send_lsas(dev, fam, iface, lsas);
        }
        if fresh || full_now {
            // Respuesta inmediata para que el vecino nos vea sin esperar 10 s.
            self.ospf_send_hello(dev, fam, iface);
        }
        if full_now || lost {
            self.ospf_originate(dev, fam);
            self.ospf_spf(dev, fam, Some(iface));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ospf_update_in(
        &mut self,
        dev: &str,
        fam: Fam,
        iface: usize,
        frame: &Frame,
        src: IpAddr,
        area: u32,
        lsas: &[Lsa],
    ) {
        let mut fresh = Vec::new();
        let mut reoriginate = false;
        if let Some(o) = self.ospf_mut(dev, fam) {
            let me = o.router_id;
            let seq = &mut o.seq;
            let db = o.lsdb.entry(area).or_default();
            for l in lsas {
                if l.router == me {
                    // Una copia antigua de un LSA propio: se reanuncia con un número mayor.
                    if l.seq >= *seq {
                        *seq = l.seq;
                        reoriginate = true;
                    }
                    continue;
                }
                if db.get(&(l.kind, l.router)).is_none_or(|s| l.seq > s.seq) {
                    db.insert((l.kind, l.router), l.clone());
                    fresh.push(l.clone());
                }
            }
        }
        let args = vec![
            src.to_string(),
            lsas.len().to_string(),
            fresh.len().to_string(),
        ];
        self.trace_if(dev, iface, Direction::In, frame, "ospf-lsu-received", args);
        if !fresh.is_empty() {
            for i in self.ospf_flood_ifaces(dev, fam, area, Some(iface)) {
                self.ospf_send_lsas(dev, fam, i, fresh.clone());
            }
        }
        if reoriginate {
            // Fuerza un número de secuencia nuevo en los LSA propios del área.
            if let Some(o) = self.ospf_mut(dev, fam)
                && let Some(db) = o.lsdb.get_mut(&area)
            {
                let me = o.router_id;
                db.retain(|(_, r), _| *r != me);
            }
            self.ospf_originate(dev, fam);
        }
        if !fresh.is_empty() || reoriginate {
            self.ospf_spf(dev, fam, Some(iface));
        }
    }

    pub(crate) fn ospf_table(&self, dev: &str, fam: Fam) -> Option<OspfTable> {
        let d = self.devices.get(dev)?;
        let o = self.ospf_get(dev, fam)?;
        let now = self.now();
        Some(OspfTable {
            process_id: o.process_id,
            router_id: o.router_id.to_string(),
            abr: o.is_abr(),
            neighbors: o
                .neighbors
                .iter()
                .map(|((i, rid), n)| {
                    let (dr, _) = self.ospf_dr(dev, fam, *i);
                    let (_, bdr) = self.ospf_dr(dev, fam, *i);
                    let shown = match (fam, n.ip) {
                        (Fam::V4, IpAddr::V4(a)) => a,
                        _ => *rid,
                    };
                    let p2p = d.l3.get(*i).is_some_and(|x| x.p2p);
                    let role = if p2p {
                        "-"
                    } else if shown == dr {
                        "DR"
                    } else if shown == bdr {
                        "BDR"
                    } else {
                        "DROTHER"
                    };
                    OspfNeighborRow {
                        router_id: rid.to_string(),
                        address: n.ip.to_string(),
                        iface: d.l3.get(*i).map_or_default(|x| x.name.clone()),
                        area: o.area_of(*i).unwrap_or(0),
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
            lsas: u32::try_from(o.lsdb.values().map(BTreeMap::len).sum::<usize>())
                .unwrap_or(u32::MAX),
            areas: o
                .lsdb
                .iter()
                .map(|(area, db)| OspfAreaRow {
                    area: *area,
                    router_lsas: u32::try_from(
                        db.keys().filter(|k| k.0 == LsaKind::Router).count(),
                    )
                    .unwrap_or(u32::MAX),
                    summary_lsas: u32::try_from(
                        db.iter()
                            .filter(|(k, l)| k.0 == LsaKind::Summary && !l.links.is_empty())
                            .count(),
                    )
                    .unwrap_or(u32::MAX),
                })
                .collect(),
        })
    }
}
